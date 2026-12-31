use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "calliope-user-dictionary-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn dictionary(&self) -> PathBuf {
        for index in 0..10 {
            fs::write(self.0.join(format!("dictionary{index:02}.txt")), "").unwrap();
        }
        fs::write(self.0.join("dictionary00.txt"), "あい\t1\t1\t0\t愛\n").unwrap();
        fs::write(self.0.join("emoji_data.tsv"), "").unwrap();
        fs::write(
            self.0.join("connection_single_column.txt"),
            "2\n0\n0\n0\n0\n",
        )
        .unwrap();
        fs::write(
            self.0.join("id.def"),
            "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n",
        )
        .unwrap();
        let path = self.0.join("system.dict");
        calliope_dict::build(&self.0, &path).unwrap();
        path
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Server {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

#[test]
fn sync_arguments_start_sync_without_using_user_git_configuration() {
    let directory = TestDirectory::new();
    let dictionary = directory.dictionary();
    let user = directory.0.join("user.tsv");
    fs::write(&user, "あい\t同期する語\n").unwrap();
    let home = directory.0.join("home");
    fs::create_dir(&home).unwrap();
    let config = home.join("config");
    fs::write(
        &config,
        "[user]\nname = Test\nemail = test@example.invalid\n",
    )
    .unwrap();
    let isolated = |program: &Path| {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", &config)
            .env("GIT_ALLOW_PROTOCOL", "file")
            .current_dir("/");
        command
    };
    let remote = directory.0.join("remote.git");
    let git = [
        "/opt/homebrew/bin/git",
        "/usr/local/bin/git",
        "/usr/bin/git",
    ]
    .into_iter()
    .map(Path::new)
    .find(|path| path.is_file())
    .unwrap();
    assert!(
        isolated(git)
            .args(["init", "--bare", "--template=", "--initial-branch=main"])
            .arg(&remote)
            .output()
            .unwrap()
            .status
            .success()
    );
    let state = directory.0.join("state");
    let mut child = isolated(Path::new(env!("CARGO_BIN_EXE_calliope-server")))
        .arg(dictionary)
        .arg(&user)
        .arg("--sync-remote")
        .arg(&remote)
        .arg("--sync-state")
        .arg(&state)
        .arg("--zenz-model")
        .arg(directory.0.join("秘密のモデル.gguf"))
        .arg("--sync-approved")
        .arg(&remote)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut server = Server {
        input: child.stdin.take(),
        output: BufReader::new(child.stdout.take().unwrap()),
        child,
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let result = server.request("list_user_words");
        if result["sync"]["running"] == false && result["sync"]["last"].is_object() {
            assert_eq!(result["sync"]["last"]["error"], Value::Null);
            break;
        }
        assert!(Instant::now() < deadline, "起動時に同期しません");
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = isolated(git)
        .arg("--git-dir")
        .arg(remote)
        .args(["show", "HEAD:user-dictionary.tsv"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, "あい\t同期する語\n".as_bytes());
    assert!(state.is_dir());
    assert_eq!(server.finish(), "event=reranker_model_missing\n");
}

impl Server {
    fn new(dictionary: &Path, user_dictionary: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_calliope-server"))
            .arg(dictionary)
            .arg(user_dictionary)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }

    fn request(&mut self, method: &str) -> Value {
        let input = self.input.as_mut().unwrap();
        writeln!(
            input,
            "{}",
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {"reading": "あい"}})
        )
        .unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        assert_ne!(self.output.read_line(&mut line).unwrap(), 0);
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        let input = self.input.as_mut().unwrap();
        writeln!(
            input,
            "{}",
            json!({"jsonrpc": "2.0", "id": 2, "method": method, "params": params})
        )
        .unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        assert_ne!(self.output.read_line(&mut line).unwrap(), 0);
        serde_json::from_str(&line).unwrap()
    }

    fn convert(&mut self) -> Value {
        self.request("convert")
    }

    fn finish(mut self) -> String {
        drop(self.input.take());
        assert!(self.child.wait().unwrap().success());
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        stderr
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write_dictionary(path: &Path, text: &str, modified: SystemTime) {
    fs::write(path, text).unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
}

#[test]
fn reloads_created_modified_renamed_and_deleted_files_over_stdio() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    let mut server = Server::new(&directory.dictionary(), &path);
    let baseline = server.convert();
    assert_eq!(baseline["candidates"][0], "愛");
    let lookup = server.request("lookup");

    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    write_dictionary(&path, "あい\t登録甲\n", modified);
    assert_eq!(server.convert()["candidates"][0], "登録甲");
    assert_eq!(server.request("lookup"), lookup);
    assert_eq!(server.request("ping"), json!({}));

    let first = fs::metadata(&path).unwrap();
    // 更新日時が同じでも、書き換えれば読み直す。
    write_dictionary(&path, "あい\t登録甲乙\n", modified);
    let second = fs::metadata(&path).unwrap();
    assert_eq!(first.modified().unwrap(), second.modified().unwrap());
    assert_ne!(first.len(), second.len());
    assert_eq!(server.convert()["candidates"][0], "登録甲乙");

    // 大きさが同じでも、書き換えれば読み直す。
    write_dictionary(&path, "あい\t登録乙甲\n", modified + Duration::from_secs(1));
    let third = fs::metadata(&path).unwrap();
    assert_eq!(second.len(), third.len());
    assert_ne!(second.modified().unwrap(), third.modified().unwrap());
    assert_eq!(server.convert()["candidates"][0], "登録乙甲");

    let replacement = directory.0.join("replacement.tsv");
    write_dictionary(
        &replacement,
        "あい\t置換表記\n",
        modified + Duration::from_secs(2),
    );
    fs::rename(replacement, &path).unwrap();
    assert_eq!(server.convert()["candidates"][0], "置換表記");
    fs::remove_file(&path).unwrap();
    assert_eq!(server.convert(), baseline);
    assert!(server.finish().is_empty());
}

#[test]
fn reloads_renamed_file_with_unchanged_size_and_modification_time() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    let replacement = directory.0.join("replacement.tsv");
    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    write_dictionary(&path, "あい\t登録甲\n", modified);
    write_dictionary(&replacement, "あい\t登録乙\n", modified);
    let mut server = Server::new(&directory.dictionary(), &path);
    assert_eq!(server.convert()["candidates"][0], "登録甲");
    let before = fs::metadata(&path).unwrap();
    fs::rename(replacement, &path).unwrap();
    let after = fs::metadata(&path).unwrap();
    assert_eq!(before.len(), after.len());
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());
    assert_eq!(server.convert()["candidates"][0], "登録乙");
    assert!(server.finish().is_empty());
}

#[test]
fn reloads_retargeted_symlink_with_unchanged_size_and_modification_time() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    let first = directory.0.join("first.tsv");
    let second = directory.0.join("second.tsv");
    let replacement = directory.0.join("replacement.tsv");
    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    write_dictionary(&first, "あい\t登録甲\n", modified);
    write_dictionary(&second, "あい\t登録乙\n", modified);
    std::os::unix::fs::symlink(&first, &path).unwrap();
    let mut server = Server::new(&directory.dictionary(), &path);
    assert_eq!(server.convert()["candidates"][0], "登録甲");
    let before = fs::metadata(&path).unwrap();
    std::os::unix::fs::symlink(&second, &replacement).unwrap();
    fs::rename(replacement, &path).unwrap();
    let after = fs::metadata(&path).unwrap();
    assert_eq!(before.len(), after.len());
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());
    assert_eq!(server.convert()["candidates"][0], "登録乙");
    assert!(server.finish().is_empty());
}

#[test]
fn unreadable_directory_keeps_last_dictionary_and_logs_once_per_failure_episode() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    fs::create_dir(&path).unwrap();
    let mut server = Server::new(&directory.dictionary(), &path);
    for _ in 0..3 {
        assert_eq!(server.convert()["candidates"][0], "愛");
    }
    fs::remove_dir(&path).unwrap();
    fs::write(&path, "あい\t秘密の登録語\n").unwrap();
    let registered = server.convert();
    assert_eq!(registered["candidates"][0], "秘密の登録語");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    for _ in 0..3 {
        assert_eq!(server.convert(), registered);
    }
    fs::remove_dir(&path).unwrap();
    assert_eq!(server.convert()["candidates"][0], "愛");
    fs::write(&path, "あい\t復旧後の登録語\n").unwrap();
    assert_eq!(server.convert()["candidates"][0], "復旧後の登録語");
    let stderr = server.finish();
    assert_eq!(stderr.lines().count(), 2, "{stderr}");
    assert!(
        stderr
            .lines()
            .all(|line| line == "event=user_dictionary_load_failed reason=IsADirectory"),
        "{stderr}"
    );
    assert!(!stderr.contains("秘密の登録語"));
    assert!(!stderr.contains("復旧後の登録語"));
    assert!(!stderr.contains("あい"));
    assert!(!stderr.contains(path.to_str().unwrap()));
}

#[test]
fn lookup_and_ping_do_not_read_user_dictionary() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    fs::create_dir(&path).unwrap();
    let mut server = Server::new(&directory.dictionary(), &path);
    assert_eq!(server.request("lookup")["entries"][0]["surface"], "愛");
    assert_eq!(server.request("ping"), json!({}));
    assert!(server.finish().is_empty());
}

#[test]
fn invalid_utf8_lines_do_not_discard_other_registered_words() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    let mut bytes = b"\xff\n".to_vec();
    bytes.extend_from_slice("あい\t登録語\n".as_bytes());
    bytes.extend_from_slice(b"\xe3\x81\n");
    fs::write(&path, bytes).unwrap();
    let mut server = Server::new(&directory.dictionary(), &path);
    assert_eq!(server.convert()["candidates"][0], "登録語");
    assert!(server.finish().is_empty());
}

#[test]
fn symlink_follows_changes_and_absence_of_its_target() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    let target = directory.0.join("target.tsv");
    std::os::unix::fs::symlink(&target, &path).unwrap();
    let mut server = Server::new(&directory.dictionary(), &path);
    let baseline = server.convert();
    fs::write(&target, "あい\tリンク先の登録語\n").unwrap();
    assert_eq!(server.convert()["candidates"][0], "リンク先の登録語");
    fs::write(&target, "あい\t更新後の登録語\n").unwrap();
    assert_eq!(server.convert()["candidates"][0], "更新後の登録語");
    fs::remove_file(&target).unwrap();
    assert_eq!(server.convert(), baseline);
    assert!(server.finish().is_empty());
}

#[test]
fn word_rpcs_read_current_bytes_keep_order_and_remove_all_duplicates() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    let original = [
        b"\xef\xbb\xbf".as_slice(),
        "さとう\t左藤\r\nあい\t愛\nさとう\t左藤\n".as_bytes(),
        b"\xff\r\n",
        "読めない行".as_bytes(),
    ]
    .concat();
    fs::write(&path, &original).unwrap();
    let mut server = Server::new(&directory.dictionary(), &path);
    let listed = server.rpc("list_user_words", json!({}));
    assert_eq!(
        listed["result"],
        json!({"entries": [{"reading":"さとう","surface":"左藤"},{"reading":"あい","surface":"愛"}], "invalid_line_count":2,"sync":null})
    );
    let duplicate = server.rpc(
        "register_user_word",
        json!({"reading":"さとう","surface":"左藤"}),
    );
    assert_eq!(
        duplicate["error"],
        json!({"code":-32003,"message":"もう登録されています。"})
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    let registered = server.rpc(
        "register_user_word",
        json!({"reading":"みっじー","surface":"mizzy"}),
    );
    assert_eq!(
        registered["result"]["entries"][2],
        json!({"reading":"みっじー","surface":"mizzy"})
    );
    let mut appended = original.clone();
    appended.extend_from_slice("\nみっじー\tmizzy\n".as_bytes());
    assert_eq!(fs::read(&path).unwrap(), appended);
    let deleted = server.rpc(
        "delete_user_word",
        json!({"reading":"さとう","surface":"左藤"}),
    );
    assert_eq!(
        deleted["result"],
        json!({"entries":[{"reading":"あい","surface":"愛"},{"reading":"みっじー","surface":"mizzy"}],"invalid_line_count":2,"sync":null})
    );
    let expected = [
        b"\xef\xbb\xbf".as_slice(),
        "あい\t愛\n".as_bytes(),
        b"\xff\r\n",
        "読めない行\nみっじー\tmizzy\n".as_bytes(),
    ]
    .concat();
    assert_eq!(fs::read(&path).unwrap(), expected);
    assert_eq!(
        server.rpc(
            "delete_user_word",
            json!({"reading":"さとう","surface":"左藤"})
        ),
        deleted
    );
    assert!(server.finish().is_empty());
}

#[test]
fn word_rpcs_round_trip_surfaces_without_trimming_or_unicode_normalization() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    let mut server = Server::new(&directory.dictionary(), &path);
    for surface in ["　", " 前後　 ", "\t\n\\", "か゛", "が", "か\u{3099}"] {
        let reply = server.rpc(
            "register_user_word",
            json!({"reading":"よみ","surface":surface}),
        );
        assert_eq!(
            reply["result"]["entries"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()["surface"],
            surface
        );
    }
    assert_eq!(
        server.rpc("list_user_words", json!({}))["result"]["entries"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    let duplicate = server.rpc(
        "register_user_word",
        json!({"reading":"よみ","surface":"\t\n\\"}),
    );
    assert_eq!(duplicate["error"]["message"], "もう登録されています。");
    let duplicate = server.rpc(
        "register_user_word",
        json!({"reading":"よみ","surface":"　"}),
    );
    assert_eq!(duplicate["error"]["message"], "もう登録されています。");
    for surface in ["　", " 前後　 ", "\t\n\\", "か゛", "が", "か\u{3099}"] {
        let reply = server.rpc(
            "delete_user_word",
            json!({"reading":"よみ","surface":surface}),
        );
        assert!(reply.get("error").is_none(), "{reply}");
    }
    assert_eq!(fs::read(&path).unwrap(), b"");
    assert!(server.finish().is_empty());
}

#[test]
fn mutations_refresh_conversion_cache_and_observe_external_edits() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user-dictionary.tsv");
    let mut server = Server::new(&directory.dictionary(), &path);
    let baseline = server.convert();
    let params = json!({"reading":"あい","surface":"秘密の登録語"});
    assert_eq!(
        server.rpc("register_user_word", params.clone())["result"]["entries"][0],
        params
    );
    assert_eq!(server.convert()["candidates"][0], "秘密の登録語");
    assert_eq!(
        server.rpc("delete_user_word", params)["result"]["entries"],
        json!([])
    );
    assert_eq!(server.convert(), baseline);
    fs::write(&path, "さとう\t外で登録した語\n").unwrap();
    let reply = server.rpc(
        "register_user_word",
        json!({"reading":"あい","surface":"別の登録語"}),
    );
    assert_eq!(reply["result"]["entries"][0]["surface"], "外で登録した語");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "さとう\t外で登録した語\nあい\t別の登録語\n"
    );
    assert!(server.finish().is_empty());
}

#[test]
fn register_creates_parents_and_preserves_empty_bom_and_unterminated_files() {
    let directory = TestDirectory::new();
    let system = directory.dictionary();
    for (index, initial) in [b"".as_slice(), b"\xef\xbb\xbf", "さとう\t左藤".as_bytes()]
        .into_iter()
        .enumerate()
    {
        let path = directory.0.join(index.to_string()).join("sub/user.tsv");
        if index > 0 {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, initial).unwrap();
        }
        let mut server = Server::new(&system, &path);
        let reply = server.rpc(
            "register_user_word",
            json!({"reading":"あい","surface":"登録語"}),
        );
        assert!(reply.get("error").is_none(), "{reply}");
        let mut expected = initial.to_vec();
        if index == 2 {
            expected.push(b'\n');
        }
        expected.extend_from_slice("あい\t登録語\n".as_bytes());
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_eq!(reply["result"]["invalid_line_count"], 0);
        assert!(server.finish().is_empty());
    }
}

#[test]
fn mutations_follow_symlinks_and_deletion_preserves_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let directory = TestDirectory::new();
    let path = directory.0.join("user.tsv");
    let target = directory.0.join("target.tsv");
    fs::write(&target, "\u{feff}さとう\t左藤\r\n").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
    symlink("target.tsv", &path).unwrap();
    let mut server = Server::new(&directory.dictionary(), &path);
    assert!(
        server
            .rpc(
                "register_user_word",
                json!({"reading":"あい","surface":"登録語"})
            )
            .get("error")
            .is_none()
    );
    assert!(
        server
            .rpc(
                "delete_user_word",
                json!({"reading":"さとう","surface":"左藤"})
            )
            .get("error")
            .is_none()
    );
    assert!(
        fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read(&target).unwrap(),
        "\u{feff}あい\t登録語\n".as_bytes()
    );
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(
        fs::read_dir(&directory.0)
            .unwrap()
            .filter(|entry| entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
            .count(),
        0
    );
    assert!(server.finish().is_empty());
}

#[test]
fn word_rpcs_reject_invalid_params_and_readings_without_logging_words() {
    let directory = TestDirectory::new();
    let path = directory.0.join("user.tsv");
    let mut server = Server::new(&directory.dictionary(), &path);
    for method in ["register_user_word", "delete_user_word"] {
        for params in [
            json!({}),
            json!({"reading": 1,"surface":"秘密"}),
            json!({"reading":"よみ","surface":null}),
        ] {
            let reply = server.rpc(method, params);
            assert_eq!(reply["error"]["code"], -32602, "{reply}");
            assert_eq!(
                reply["error"]["message"],
                "読みと表記を文字列で指定してください。"
            );
        }
        for (reading, surface, code, message) in [
            ("", "秘密", -32001, "読みを入力してください。"),
            ("よみ", "", -32002, "表記を入力してください。"),
            (
                "サ",
                "秘密",
                -32001,
                "読みに「サ」は使えません。使えるのは、ひらがなと「ー」だけです。",
            ),
            (
                "\t",
                "秘密",
                -32001,
                "読みにU+0009は使えません。使えるのは、ひらがなと「ー」だけです。",
            ),
        ] {
            assert_eq!(
                server.rpc(method, json!({"reading":reading,"surface":surface}))["error"],
                json!({"code":code,"message":message})
            );
        }
    }
    assert!(!path.exists());
    assert!(server.finish().is_empty());
}

#[test]
fn list_and_mutations_report_io_errors_without_reusing_cached_dictionary() {
    use std::os::unix::fs::PermissionsExt;
    let directory = TestDirectory::new();
    let path = directory.0.join("user.tsv");
    fs::write(&path, "あい\t秘密の登録語\n").unwrap();
    let mut server = Server::new(&directory.dictionary(), &path);
    assert_eq!(server.convert()["candidates"][0], "秘密の登録語");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    for method in ["list_user_words", "register_user_word", "delete_user_word"] {
        let reply = server.rpc(method, json!({"reading":"あい","surface":"秘密の登録語"}));
        assert_eq!(reply["error"]["code"], -32004, "{reply}");
        let prefix = if method == "list_user_words" {
            "ユーザー辞書を読み込めませんでした。"
        } else {
            "保存できませんでした。"
        };
        assert_eq!(
            reply["error"]["message"],
            format!("{prefix}（権限がありません）")
        );
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    assert_eq!(
        server.rpc("list_user_words", json!({}))["result"]["entries"][0]["surface"],
        "秘密の登録語"
    );
    for method in ["register_user_word", "delete_user_word"] {
        let surface = if method == "register_user_word" {
            "別の秘密"
        } else {
            "秘密の登録語"
        };
        assert_eq!(
            server.rpc(method, json!({"reading":"あい","surface":surface}))["error"]["code"],
            -32004
        );
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "あい\t秘密の登録語\n");
    assert_eq!(server.request("ping"), json!({}));
    assert!(server.finish().is_empty());
}

#[test]
fn word_rpcs_refuse_directories_and_fifos_and_keep_serving() {
    let directory = TestDirectory::new();
    let system = directory.dictionary();
    for kind in ["directory", "fifo"] {
        let path = directory.0.join(kind);
        if kind == "directory" {
            fs::create_dir(&path).unwrap();
        } else {
            assert!(
                Command::new("/usr/bin/mkfifo")
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let mut server = Server::new(&system, &path);
        for method in ["list_user_words", "register_user_word", "delete_user_word"] {
            let reply = server.rpc(method, json!({"reading":"よみ","surface":"秘密"}));
            assert_eq!(reply["error"]["code"], -32004, "{reply}");
            if kind == "directory" {
                assert!(
                    reply["error"]["message"]
                        .as_str()
                        .unwrap()
                        .contains("ディレクトリになっています")
                );
            }
        }
        assert_eq!(server.request("ping"), json!({}));
        assert!(server.finish().is_empty());
    }
}

#[test]
fn unwritable_parent_does_not_replace_or_damage_dictionary() {
    use std::os::unix::fs::PermissionsExt;
    let directory = TestDirectory::new();
    let parent = directory.0.join("readonly");
    fs::create_dir(&parent).unwrap();
    let path = parent.join("user.tsv");
    let original = "よみ\t秘密の登録語\r\n";
    fs::write(&path, original).unwrap();
    let mut server = Server::new(&directory.dictionary(), &path);
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();
    let deleted = server.rpc(
        "delete_user_word",
        json!({"reading":"よみ","surface":"秘密の登録語"}),
    );
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(deleted["error"]["code"], -32004);
    assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    assert_eq!(server.request("ping"), json!({}));
    assert!(server.finish().is_empty());
}

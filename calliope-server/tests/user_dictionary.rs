use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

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
    // 更新日時を固定し、大きさだけが変わった場合も読み直す。
    write_dictionary(&path, "あい\t登録甲乙\n", modified);
    let second = fs::metadata(&path).unwrap();
    assert_eq!(first.modified().unwrap(), second.modified().unwrap());
    assert_ne!(first.len(), second.len());
    assert_eq!(server.convert()["candidates"][0], "登録甲乙");

    // 同じ大きさでも、更新日時が変われば読み直す。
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
#[cfg(unix)]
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
        stderr.lines().all(|line| line.contains("directory")),
        "{stderr}"
    );
    assert!(!stderr.contains("秘密の登録語"));
    assert!(!stderr.contains("復旧後の登録語"));
    assert!(!stderr.contains("あい"));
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
#[cfg(unix)]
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

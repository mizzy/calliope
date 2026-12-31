use super::*;
use serde_json::json;
use std::sync::mpsc;

fn wait_for(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !ready() {
        assert!(Instant::now() < deadline, "状態が変わりません");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn optional_arguments_and_invalid_addresses_do_not_stop_the_server() {
    assert!(configuration(vec![], Some("user.tsv".into())).is_none());
    assert!(
        configuration(
            ["--sync-state", "/tmp/state"].map(Into::into).to_vec(),
            Some("user.tsv".into())
        )
        .is_none()
    );
    assert_eq!(cache_parent(&[]), None);
    let args = [
        "--sync-approved",
        "/tmp/remote.git",
        "--sync-state",
        "/tmp/state",
        "--sync-remote",
        "/tmp/remote.git",
    ];
    let config = configuration(args.map(Into::into).to_vec(), Some("user.tsv".into()))
        .unwrap()
        .unwrap();
    assert_eq!(
        cache_parent(&args.map(Into::into)),
        Some(PathBuf::from("/tmp/state"))
    );
    assert_eq!(config.remote.as_str(), "/tmp/remote.git");
    assert_eq!(config.approved_remote.as_deref(), Some("/tmp/remote.git"));
    assert_eq!(config.cache_parent, PathBuf::from("/tmp/state"));
    assert_eq!(config.dictionary_path, PathBuf::from("user.tsv"));
    for args in [
        vec!["--sync-remote", "bad address", "--sync-state", "/tmp/state"],
        vec!["--sync-remote", "/tmp/remote.git"],
    ] {
        assert!(
            configuration(
                args.into_iter().map(Into::into).collect(),
                Some("user.tsv".into())
            )
            .unwrap()
            .is_err()
        );
    }
    assert_eq!(
        cache_parent(
            &["--sync-remote", "bad address", "--sync-state", "/tmp/state"].map(Into::into)
        ),
        Some(PathBuf::from("/tmp/state"))
    );
    assert_eq!(Timing::default().debounce, Duration::from_secs(5));
    assert_eq!(Timing::default().interval, Duration::from_secs(600));
}

#[test]
fn running_preserves_last_result_and_identical_failures_are_logged_once() {
    let (started, attempts) = mpsc::channel();
    let (finish, results) = mpsc::channel();
    let logs = Arc::new(Mutex::new(Vec::new()));
    let logged = logs.clone();
    let (worker, thread) = SyncWorker::spawn(
        Timing {
            debounce: Duration::ZERO,
            interval: Duration::from_secs(10),
        },
        move || {
            started.send(()).unwrap();
            results.recv().unwrap()
        },
        move |event| logged.lock().unwrap().push(event),
    );
    attempts.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(worker.status(), json!({"running":true,"last":null}));
    finish.send(Err(SyncError::Connection)).unwrap();
    wait_for(|| worker.status()["running"] == false);
    let failed = worker.status()["last"].clone();
    assert_eq!(failed["error"], "同期先につながりません。");
    assert!(failed["at"].as_u64().unwrap() > 0);
    worker.changed();
    attempts.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(worker.status(), json!({"running":true,"last":failed}));
    finish.send(Err(SyncError::Connection)).unwrap();
    wait_for(|| worker.status()["running"] == false);
    assert_eq!(
        *logs.lock().unwrap(),
        [ServerEvent::SyncFailed(SyncError::Connection)]
    );
    worker.changed();
    attempts.recv_timeout(Duration::from_secs(1)).unwrap();
    finish.send(Ok(())).unwrap();
    wait_for(|| worker.status()["running"] == false);
    assert_eq!(worker.status()["last"]["error"], Value::Null);
    drop(worker);
    thread.join().unwrap();
}

#[test]
fn dictionary_failures_hide_private_text_and_log_only_message_changes() {
    let (started, attempts) = mpsc::channel();
    let (finish, results) = mpsc::channel();
    let logs = Arc::new(Mutex::new(Vec::new()));
    let logged = logs.clone();
    let (worker, thread) = SyncWorker::spawn(
        Timing {
            debounce: Duration::ZERO,
            interval: Duration::from_secs(60),
        },
        move || {
            started.send(()).unwrap();
            results.recv().unwrap()
        },
        move |event| logged.lock().unwrap().push(event),
    );
    let first = "秘密の登録語 /Users/private/user.tsv https://secret.example/repo.git\n\r\x1b";
    let second = "別の秘密の語\n/Users/another/user.tsv";
    for (message, expected_count) in [(first, 1), (first, 1), (second, 2)] {
        attempts.recv_timeout(Duration::from_secs(1)).unwrap();
        finish
            .send(Err(SyncError::Dictionary(message.to_owned())))
            .unwrap();
        wait_for(|| worker.status()["running"] == false);
        assert_eq!(worker.status()["last"]["error"], message);
        let logs = logs.lock().unwrap();
        assert_eq!(logs.len(), expected_count);
        assert!(logs.iter().all(|event| {
            matches!(event, ServerEvent::SyncFailed(SyncError::Dictionary(_)))
                && event.to_string() == "event=sync_failed reason=Dictionary"
        }));
        worker.changed();
    }
    attempts.recv_timeout(Duration::from_secs(1)).unwrap();
    drop(worker);
    finish.send(Ok(())).unwrap();
    thread.join().unwrap();
}

#[test]
fn consecutive_changes_are_debounced_and_periodic_sync_needs_no_changes() {
    let fixture = Fixture::new();
    let file = Mutex::new(UserDictionaryFile::new(
        Some(fixture.root.join("user.tsv")),
        None,
    ));
    let (changes, notices) = mpsc::channel();
    let worker = SyncWorker {
        changes,
        status: Arc::new(Mutex::new(Status::default())),
    };
    let start = Instant::now();
    let timing = Timing::default();
    let mut schedule = Schedule::new(start, timing);
    for (index, surface) in ["亜", "伊", "宇"].into_iter().enumerate() {
        let request = json!({"jsonrpc":"2.0","id":1,"method":"register_user_word","params":{"reading":"あ","surface":surface}});
        let response: Value = serde_json::from_str(
            &crate::handle_line(
                request.to_string().as_bytes(),
                None,
                &file,
                Some(&worker),
                None,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(response.get("error").is_none());
        notices.try_recv().unwrap();
        assert!(notices.try_recv().is_err());
        let at = start + Duration::from_secs(index as u64 * 4);
        schedule.changed(at);
        assert_eq!(schedule.deadline(), at + timing.debounce);
    }
    assert_eq!(schedule.deadline(), start + Duration::from_secs(13));
    schedule.changed(start + timing.interval - Duration::from_secs(1));
    assert_eq!(schedule.deadline(), start + timing.interval);
    assert_eq!(
        Schedule::new(start, timing).deadline(),
        start + timing.interval
    );
    drop(worker);

    let (sent, attempts) = mpsc::channel();
    let (release, proceed) = mpsc::channel();
    let (worker, thread) = SyncWorker::spawn(
        Timing {
            interval: Duration::ZERO,
            ..timing
        },
        move || {
            sent.send(()).unwrap();
            proceed.recv().unwrap();
            Ok(())
        },
        |_| {},
    );
    attempts.recv_timeout(Duration::from_secs(60)).unwrap();
    release.send(()).unwrap();
    attempts.recv_timeout(Duration::from_secs(60)).unwrap();
    drop(worker);
    release.send(()).unwrap();
    thread.join().unwrap();
}

#[test]
fn sync_stdio_child() {
    let Some(root) = std::env::var_os("CALLIOPE_TEST_SYNC_ROOT").map(PathBuf::from) else {
        return;
    };
    let mac = std::env::var("CALLIOPE_TEST_MAC").unwrap();
    let user_path = root.join(format!("{mac}.tsv"));
    let remote = std::env::var("CALLIOPE_TEST_REMOTE").unwrap();
    let mut arguments = vec![
        "--sync-state".into(),
        root.join(format!("state-{mac}")).into(),
    ];
    if std::env::var_os("CALLIOPE_TEST_NO_SYNC").is_none() {
        arguments.extend([
            "--sync-remote".into(),
            remote.clone().into(),
            "--sync-approved".into(),
            remote.into(),
        ]);
    }
    let config = configuration(arguments, Some(user_path.clone()));
    let file = Arc::new(Mutex::new(UserDictionaryFile::new(
        Some(user_path),
        Some(root.join(format!("state-{mac}"))),
    )));
    let shared = file.clone();
    let worker = config.map(|config| {
        SyncWorker::spawn(
            Timing {
                debounce: Duration::from_millis(200),
                interval: Duration::from_millis(400),
            },
            move || {
                let config = config.as_ref().map_err(Clone::clone)?;
                calliope_sync::sync_with_test_git(
                    config,
                    |update, commit| {
                        UserDictionaryFile::sync_store(
                            &shared,
                            update,
                            commit,
                            Stability {
                                quiet: Duration::from_millis(200),
                                maximum_wait: Duration::from_secs(2),
                            },
                        )?;
                        let pause = root.join(format!("pause-after-store-{mac}"));
                        if pause.exists() {
                            fs::write(root.join(format!("stored-{mac}")), "").unwrap();
                            while pause.exists() {
                                std::thread::sleep(Duration::from_millis(5));
                            }
                        }
                        Ok(())
                    },
                    root.join("git"),
                    root.join("home"),
                )
                .map(|_| ())
            },
            ServerEvent::write,
        )
        .0
    });
    let dictionary =
        crate::Dictionary::load(std::env::var_os("CALLIOPE_TEST_DICTIONARY").unwrap()).unwrap();
    crate::serve(
        Some(&dictionary),
        &file,
        worker.as_ref(),
        None,
        &mut crate::LearningFile::new(None, 0),
    )
    .unwrap();
    std::process::exit(0);
}

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "calliope-server-sync-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("home")).unwrap();
        fs::write(
            root.join("home/config"),
            "[user]\nname = Test\nemail = test@example.invalid\n",
        )
        .unwrap();
        let git = [
            "/opt/homebrew/bin/git",
            "/usr/local/bin/git",
            "/usr/bin/git",
        ]
        .into_iter()
        .find(|path| std::path::Path::new(path).is_file())
        .unwrap();
        let mut command = Command::new(git);
        command
            .env_clear()
            .env("HOME", root.join("home"))
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("home/config"))
            .env("GIT_ALLOW_PROTOCOL", "file")
            .current_dir("/");
        let output = command
            .args(["init", "--bare", "--template=", "--initial-branch=main"])
            .arg(root.join("sensitive-remote.git"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let quoted = root.to_str().unwrap().replace('\'', "'\\''");
        fs::write(root.join("git"), format!("#!/bin/sh\nfor arg do\nif [ \"$arg\" = push ] && [ -f '{quoted}/slow-push' ]; then : > '{quoted}/push-entered'; while [ -f '{quoted}/slow-push' ]; do /bin/sleep 0.02; done; exit 128; fi\nif [ \"$arg\" = ls-remote ]; then\nif [ -f '{quoted}/fail' ]; then echo 'fatal: Could not resolve host: secret-address 非公開の登録語' >&2; exit 128; fi\nif [ -f '{quoted}/slow' ]; then : > '{quoted}/entered'; while [ -f '{quoted}/slow' ]; do /bin/sleep 0.02; done; fi\nfi\ndone\nexec '{git}' \"$@\"\n")).unwrap();
        fs::set_permissions(root.join("git"), fs::Permissions::from_mode(0o700)).unwrap();
        for index in 0..10 {
            fs::write(root.join(format!("dictionary{index:02}.txt")), "").unwrap();
        }
        fs::write(root.join("emoji_data.tsv"), "").unwrap();
        fs::write(root.join("dictionary00.txt"), "あい\t1\t1\t0\t愛\n").unwrap();
        fs::write(root.join("connection_single_column.txt"), "2\n0\n0\n0\n0\n").unwrap();
        fs::write(
            root.join("id.def"),
            "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n",
        )
        .unwrap();
        calliope_dict::build(&root, root.join("system.dict")).unwrap();
        Self { root }
    }

    fn server(&self, mac: &str, remote: Option<&str>) -> Server {
        Server::spawn(self.server_command(mac, remote))
    }

    fn server_without_sync(&self, mac: &str) -> Server {
        let mut command = self.server_command(mac, None);
        command.env("CALLIOPE_TEST_NO_SYNC", "1");
        Server::spawn(command)
    }

    fn server_command(&self, mac: &str, remote: Option<&str>) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "sync_worker::tests::sync_stdio_child",
                "--nocapture",
            ])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("CALLIOPE_TEST_SYNC_ROOT", &self.root)
            .env("CALLIOPE_TEST_MAC", mac)
            .env(
                "CALLIOPE_TEST_REMOTE",
                remote.map(str::to_owned).unwrap_or_else(|| {
                    self.root
                        .join("sensitive-remote.git")
                        .to_str()
                        .unwrap()
                        .to_owned()
                }),
            )
            .env("CALLIOPE_TEST_DICTIONARY", self.root.join("system.dict"));
        command
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct Server {
    child: Child,
    input: Option<ChildStdin>,
    replies: mpsc::Receiver<Value>,
}

impl Server {
    fn spawn(mut command: Command) -> Self {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let output = child.stdout.take().unwrap();
        let (sent, replies) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                if line.starts_with('{')
                    && let Ok(reply) = serde_json::from_str(&line)
                {
                    let _ = sent.send(reply);
                }
            }
        });
        Self {
            input: child.stdin.take(),
            child,
            replies,
        }
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        writeln!(
            self.input.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
        )
        .unwrap();
        let reply = self
            .replies
            .recv_timeout(Duration::from_secs(3))
            .expect("サーバーの応答が遅れています");
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    }

    fn list(&mut self) -> Value {
        self.rpc("list_user_words", json!({}))
    }

    fn register(&mut self, reading: &str, surface: &str) -> Value {
        self.rpc(
            "register_user_word",
            json!({"reading":reading,"surface":surface}),
        )
    }

    fn convert(&mut self, reading: &str) -> Value {
        self.rpc("convert", json!({"reading":reading}))
    }

    fn finish(mut self) -> String {
        self.input.take();
        // 偽のgitは目印のファイルがある間は終わらないため、10秒でもgitを待って終了しない不具合を検出できる。
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(Instant::now() < deadline, "標準入力を閉じても終了しません");
            std::thread::sleep(Duration::from_millis(5));
        }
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

#[test]
fn two_servers_exchange_registration_deletion_and_recreated_files() {
    let fixture = Fixture::new();
    let mut a = fixture.server("a", None);
    let mut b = fixture.server("b", None);
    let registered = a.register("あい", "非公開の登録語");
    assert!(registered["sync"].is_object());
    wait_for(|| b.convert("あい")["candidates"][0] == "非公開の登録語");
    a.register("い", "残す語");
    wait_for(|| b.convert("い")["candidates"][0] == "残す語");
    a.rpc(
        "delete_user_word",
        json!({"reading":"あい","surface":"非公開の登録語"}),
    );
    wait_for(|| b.convert("あい")["candidates"][0] == "愛");
    fs::remove_file(fixture.root.join("a.tsv")).unwrap();
    assert_ne!(a.convert("い")["candidates"][0], "残す語");
    a.register("う", "新しい語");
    wait_for(|| a.convert("い")["candidates"][0] == "残す語");
    wait_for(|| b.convert("う")["candidates"][0] == "新しい語");
    let before = fs::read(fixture.root.join("a.tsv")).unwrap();
    fs::write(fixture.root.join("slow"), "").unwrap();
    wait_for(|| fixture.root.join("entered").exists());
    fs::write(fixture.root.join("a.tsv"), "").unwrap();
    fs::remove_file(fixture.root.join("slow")).unwrap();
    std::thread::sleep(Duration::from_millis(120));
    fs::write(fixture.root.join("a.tsv"), before).unwrap();
    wait_for(|| !a.list()["sync"]["last"].is_null() && a.list()["sync"]["running"] == false);
    assert_eq!(b.convert("い")["candidates"][0], "残す語");
    let logs = format!("{}{}", a.finish(), b.finish());
    assert!(!logs.contains("非公開の登録語"));
    assert!(!logs.contains(fixture.root.to_str().unwrap()));
    assert!(logs.is_empty(), "{logs}");
}

#[test]
fn restart_after_offline_recreation_preserves_all_words_on_both_servers() {
    let fixture = Fixture::new();
    let mut a = fixture.server("a", None);
    let mut b = fixture.server("b", None);
    a.register("あ", "亜");
    a.register("い", "伊");
    wait_for(|| b.list()["entries"].as_array().unwrap().len() == 2);
    wait_for(|| a.list()["sync"]["last"].is_object() && a.list()["sync"]["running"] == false);
    fs::write(fixture.root.join("fail"), "").unwrap();
    wait_for(|| a.list()["sync"]["last"]["error"].is_string());
    wait_for(|| b.list()["sync"]["last"]["error"].is_string());
    fs::remove_file(fixture.root.join("a.tsv")).unwrap();
    a.register("う", "宇");
    assert_eq!(a.list()["entries"].as_array().unwrap().len(), 1);
    assert_eq!(a.finish(), "event=sync_failed reason=Connection\n");
    fs::remove_file(fixture.root.join("fail")).unwrap();
    let mut a = fixture.server("a", None);
    wait_for(|| a.list()["sync"]["last"].is_object() && a.list()["sync"]["running"] == false);
    wait_for(|| b.convert("う")["candidates"][0] == "宇");
    for server in [&mut a, &mut b] {
        for (reading, surface) in [("あ", "亜"), ("い", "伊"), ("う", "宇")] {
            assert_eq!(server.convert(reading)["candidates"][0], surface);
        }
        assert_eq!(server.list()["entries"].as_array().unwrap().len(), 3);
    }
    assert!(a.finish().is_empty());
    assert_eq!(b.finish(), "event=sync_failed reason=Connection\n");
}

#[test]
fn disabled_sync_reports_null_and_does_not_create_the_state_directory() {
    let fixture = Fixture::new();
    let mut server = fixture.server_without_sync("a");
    assert_eq!(server.list()["sync"], Value::Null);
    assert_eq!(server.register("あ", "亜")["sync"], Value::Null);
    assert!(!fixture.root.join("state-a").exists());
    assert!(server.finish().is_empty());
}

#[test]
fn restarting_after_recreation_while_sync_is_disabled_preserves_three_words() {
    let fixture = Fixture::new();
    let mut a = fixture.server("a", None);
    let mut b = fixture.server("b", None);
    a.register("あ", "亜");
    a.register("い", "伊");
    wait_for(|| b.list()["entries"].as_array().unwrap().len() == 2);
    wait_for(|| a.list()["sync"]["last"].is_object() && a.list()["sync"]["running"] == false);
    assert!(a.finish().is_empty());
    let mut a = fixture.server_without_sync("a");
    assert_eq!(a.list()["sync"], Value::Null);
    fs::remove_file(fixture.root.join("a.tsv")).unwrap();
    a.register("う", "宇");
    assert!(a.finish().is_empty());
    let mut a = fixture.server("a", None);
    wait_for(|| a.list()["sync"]["last"].is_object() && a.list()["sync"]["running"] == false);
    wait_for(|| b.convert("う")["candidates"][0] == "宇");
    for server in [&mut a, &mut b] {
        assert_eq!(server.list()["entries"].as_array().unwrap().len(), 3);
        for (reading, surface) in [("あ", "亜"), ("い", "伊"), ("う", "宇")] {
            assert_eq!(server.convert(reading)["candidates"][0], surface);
        }
    }
    assert!(a.finish().is_empty());
    assert!(b.finish().is_empty());
}

#[test]
fn exit_during_push_after_import_and_recreation_keeps_remote_words() {
    let fixture = Fixture::new();
    let mut seed = fixture.server("seed", None);
    seed.register("あ", "亜");
    seed.register("い", "伊");
    let mut witness = fixture.server("witness", None);
    wait_for(|| witness.list()["entries"].as_array().unwrap().len() == 2);
    wait_for(|| seed.list()["sync"]["last"].is_object() && seed.list()["sync"]["running"] == false);
    assert!(seed.finish().is_empty());
    assert!(witness.finish().is_empty());
    fs::write(fixture.root.join("a.tsv"), "う\t宇\n").unwrap();
    let pause = fixture.root.join("pause-after-store-a");
    fs::write(&pause, "").unwrap();
    fs::write(fixture.root.join("slow-push"), "").unwrap();
    let mut a = fixture.server("a", None);
    wait_for(|| fixture.root.join("stored-a").exists());
    assert_eq!(a.list()["entries"].as_array().unwrap().len(), 3);
    fs::remove_file(fixture.root.join("a.tsv")).unwrap();
    a.register("え", "絵");
    fs::remove_file(pause).unwrap();
    wait_for(|| fixture.root.join("push-entered").exists());
    assert!(a.finish().is_empty());
    fs::remove_file(fixture.root.join("slow-push")).unwrap();
    let mut a = fixture.server("a", None);
    wait_for(|| a.list()["sync"]["last"].is_object() && a.list()["sync"]["running"] == false);
    assert_eq!(a.list()["entries"].as_array().unwrap().len(), 3);
    let mut b = fixture.server("b", None);
    wait_for(|| b.list()["entries"].as_array().unwrap().len() == 3);
    for server in [&mut a, &mut b] {
        for (reading, surface) in [("あ", "亜"), ("い", "伊"), ("え", "絵")] {
            assert_eq!(server.convert(reading)["candidates"][0], surface);
        }
    }
    assert!(a.finish().is_empty());
    assert!(b.finish().is_empty());
}

#[test]
fn committing_base_holds_dictionary_lock_and_follows_dictionary_confirmation() {
    for fail in [false, true] {
        let fixture = Fixture::new();
        let path = fixture.root.join("a.tsv");
        let parent = fixture.root.join("state-a");
        let file = Mutex::new(UserDictionaryFile::new(
            Some(path.clone()),
            Some(parent.clone()),
        ));
        fs::write(&path, "あ\t亜\n").unwrap();
        fs::create_dir_all(parent.join("remote")).unwrap();
        let base = parent.join("remote/base.tsv");
        let mut commits = 0;
        let stability = Stability {
            quiet: Duration::ZERO,
            maximum_wait: Duration::from_secs(1),
        };
        let result = UserDictionaryFile::sync_store(
            &file,
            &mut |local| {
                assert!(matches!(
                    local,
                    calliope_sync::LocalDictionary::Recreated(_)
                ));
                Some("あ\t亜\nい\t伊\n".as_bytes().to_vec())
            },
            &mut || {
                commits += 1;
                assert!(file.try_lock().is_err());
                assert_eq!(fs::read(&path).unwrap(), "あ\t亜\nい\t伊\n".as_bytes());
                fs::write(&base, "あ\t亜\n").unwrap();
                if fail {
                    Err("基準を書けません。".to_owned())
                } else {
                    Ok(())
                }
            },
            stability,
        );
        assert_eq!(commits, 1);
        assert_eq!(result.is_err(), fail);
        UserDictionaryFile::sync_store(
            &file,
            &mut |local| {
                assert!(matches!(local, calliope_sync::LocalDictionary::Present(_)));
                None
            },
            &mut || Ok(()),
            stability,
        )
        .unwrap();
    }
}

#[test]
fn slow_git_does_not_block_requests_or_exit_on_stdin_close() {
    let fixture = Fixture::new();
    fs::write(fixture.root.join("slow"), "").unwrap();
    let mut server = fixture.server("a", None);
    wait_for(|| fixture.root.join("entered").exists());
    let start = Instant::now();
    assert_eq!(server.convert("あい")["candidates"][0], "愛");
    server.register("あい", "非公開の登録語");
    assert_eq!(server.convert("あい")["candidates"][0], "非公開の登録語");
    let listed = server.list();
    assert_eq!(listed["sync"], json!({"running":true,"last":null}));
    server.rpc(
        "delete_user_word",
        json!({"reading":"あい","surface":"非公開の登録語"}),
    );
    // 負荷による遅延を許容するため5秒とし、偽のgitは目印のファイルがある間は終了しないのでgit待ちの不具合も検出できる。
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(server.finish().is_empty());
    fs::remove_file(fixture.root.join("slow")).unwrap();
}

#[test]
fn failure_is_visible_without_disclosing_words_or_addresses_and_recovers() {
    let fixture = Fixture::new();
    fs::write(fixture.root.join("fail"), "").unwrap();
    let mut server = fixture.server("a", None);
    wait_for(|| server.list()["sync"]["last"]["error"].is_string());
    assert_eq!(
        server.list()["sync"]["last"]["error"],
        "同期先につながりません。"
    );
    server.register("あい", "非公開の登録語");
    assert_eq!(server.convert("あい")["candidates"][0], "非公開の登録語");
    std::thread::sleep(Duration::from_millis(600));
    fs::remove_file(fixture.root.join("fail")).unwrap();
    wait_for(|| {
        server.list()["sync"]["last"].is_object()
            && server.list()["sync"]["last"]["error"].is_null()
    });
    assert_eq!(server.finish(), "event=sync_failed reason=Connection\n");
    let mut invalid = fixture.server("invalid", Some("secret-address invalid"));
    wait_for(|| invalid.list()["sync"]["last"]["error"].is_string());
    invalid.register("あい", "非公開の登録語");
    assert_eq!(invalid.convert("あい")["candidates"][0], "非公開の登録語");
    assert_eq!(invalid.finish(), "event=sync_failed reason=InvalidRemote\n");
}

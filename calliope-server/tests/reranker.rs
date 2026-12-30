use serde_json::{Value, json};
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "calliope-reranker-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        for index in 0..10 {
            fs::write(path.join(format!("dictionary{index:02}.txt")), "").unwrap();
        }
        fs::write(
            path.join("dictionary00.txt"),
            "あ\t1\t1\t1\t亜\nい\t1\t1\t2\t伊\nあい\t1\t1\t0\t愛\n",
        )
        .unwrap();
        fs::write(path.join("emoji_data.tsv"), "").unwrap();
        fs::write(path.join("connection_single_column.txt"), "2\n0\n0\n0\n0\n").unwrap();
        fs::write(
            path.join("id.def"),
            "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n",
        )
        .unwrap();
        calliope_dict::build(&path, path.join("system.dict")).unwrap();
        Self(path)
    }

    fn exchange(&self, arguments: &[OsString], wait_for_event: bool) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_calliope-server"))
            .arg(self.0.join("system.dict"))
            .arg(self.0.join("user.tsv"))
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take().unwrap();
        let (logged, events) = mpsc::channel();
        let logs = std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut output = Vec::new();
            loop {
                let mut line = Vec::new();
                if reader.read_until(b'\n', &mut line).unwrap() == 0 {
                    break;
                }
                output.extend(line);
                let _ = logged.send(());
            }
            output
        });
        let requests = [
            json!({"reading": "あい", "context": "秘密の文脈", "limit": 2}),
            json!({"reading": "あい", "boundaries": [1], "limit": 2}),
            json!({"reading": "あい", "boundaries": [1], "resegment_tail": true, "limit": 2}),
        ]
        .iter()
        .enumerate()
        .map(|(id, params)| {
            format!(
                "{}\n",
                json!({"jsonrpc": "2.0", "id": id, "method": "convert", "params": params})
            )
        })
        .collect::<String>();
        let mut input = child.stdin.take().unwrap();
        input.write_all(requests.as_bytes()).unwrap();
        input.flush().unwrap();
        if wait_for_event {
            // 読み込みの記録を待ってから再度変換し、失敗後も辞書だけで動くことを確かめる。
            let _ = events.recv_timeout(Duration::from_secs(5));
        }
        input.write_all(requests.as_bytes()).unwrap();
        drop(input);
        let mut output = child.wait_with_output().unwrap();
        output.stderr = logs.join().unwrap();
        assert!(output.status.success());
        output
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn assert_dictionary_results(output: &Output) {
    let replies: Vec<Value> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let automatic = json!({
        "candidates": ["愛", "亜伊"],
        "segments": [{"reading": "あい", "candidates": ["愛", "あい"], "emoji": []}]
    });
    let forced = json!({
        "candidates": ["亜伊", "亜い"],
        "segments": [
            {"reading": "あ", "candidates": ["亜", "あ"], "emoji": []},
            {"reading": "い", "candidates": ["伊", "い"], "emoji": []}
        ]
    });
    let expected: Vec<_> = [&automatic, &forced, &forced]
        .iter()
        .enumerate()
        .map(|(id, result)| json!({"jsonrpc": "2.0", "id": id, "result": result}))
        .collect();
    assert_eq!(replies.len(), 6);
    for batch in replies.chunks(3) {
        assert_eq!(batch, expected.as_slice());
    }
}

#[test]
fn absent_or_incomplete_model_argument_keeps_dictionary_order_without_logging() {
    let directory = TestDirectory::new();
    for arguments in [vec![], vec!["--zenz-model"], vec!["--zenz-model", ""]] {
        let arguments: Vec<_> = arguments.into_iter().map(OsString::from).collect();
        let output = directory.exchange(&arguments, false);
        assert_dictionary_results(&output);
        assert!(output.stderr.is_empty(), "{:?}", output.stderr);
    }
}

#[test]
fn missing_model_logs_once_without_path_and_keeps_dictionary_order() {
    let directory = TestDirectory::new();
    let model = directory.0.join("秘密のモデル\n\x1b.gguf");
    let output = directory.exchange(&["--zenz-model".into(), model.into_os_string()], true);
    assert_dictionary_results(&output);
    assert_eq!(output.stderr, b"event=reranker_model_missing\n");
}

#[test]
fn corrupt_model_logs_only_error_kind_and_keeps_dictionary_order() {
    let directory = TestDirectory::new();
    let model = directory.0.join("秘密のモデル\n\x1b.gguf");
    fs::write(&model, b"invalid private model").unwrap();
    let output = directory.exchange(&["--zenz-model".into(), model.into_os_string()], true);
    assert_dictionary_results(&output);
    assert_eq!(
        output.stderr,
        b"event=reranker_load_failed reason=InvalidData\n"
    );
}

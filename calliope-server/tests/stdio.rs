use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn exchange(dictionary: Option<&Path>, requests: &[u8]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_calliope-server"));
    if let Some(path) = dictionary {
        command.arg(path);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(requests).unwrap();
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    output
}

fn replies(output: &Output) -> Vec<Value> {
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn invalid_utf8_does_not_stop_server() {
    let output = exchange(
        None,
        b"\xff\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n",
    );
    let replies = replies(&output);
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["id"], Value::Null);
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert_eq!(replies[1], json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
}

fn assert_dictionary_unavailable(path: Option<&Path>) -> Output {
    let requests = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"lookup\",\"params\":{\"reading\":\"あい\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
    );
    let output = exchange(path, requests.as_bytes());
    let replies = replies(&output);
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["error"]["code"], -32000);
    assert_eq!(replies[1], json!({"jsonrpc": "2.0", "id": 2, "result": {}}));
    output
}

#[test]
fn missing_dictionary_argument_logs_reason_and_keeps_serving() {
    let output = assert_dictionary_unavailable(None);
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("Dictionary path was not provided")
    );
}

#[test]
fn missing_dictionary_file_logs_path_and_exits() {
    let path = std::env::temp_dir().join(format!("calliope-missing-{}.dict", std::process::id()));
    let output = Command::new(env!("CARGO_BIN_EXE_calliope-server"))
        .arg(&path)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains(path.to_str().unwrap())
    );
}

#[test]
fn corrupt_dictionary_logs_reason_and_exits() {
    let path = std::env::temp_dir().join(format!("calliope-corrupt-{}.dict", std::process::id()));
    std::fs::write(&path, b"invalid dictionary").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_calliope-server"))
        .arg(&path)
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("Invalid dictionary magic")
    );
}

#[test]
fn real_dictionary_lookup_and_ping() {
    let Some(path) = std::env::var_os("CALLIOPE_DICTIONARY_PATH") else {
        let _ = writeln!(
            std::io::stderr(),
            "CALLIOPE_DICTIONARY_PATHが未設定のため実辞書テストをスキップします。make testで実行できます。"
        );
        return;
    };
    let requests = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"lookup\",\"params\":{\"reading\":\"にほんご\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
    );
    let output = exchange(Some(Path::new(&path)), requests.as_bytes());
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let replies = replies(&output);
    assert_eq!(replies.len(), 2);
    assert!(
        replies[0]["result"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["surface"] == "日本語")
    );
    assert_eq!(replies[1], json!({"jsonrpc": "2.0", "id": 2, "result": {}}));
}

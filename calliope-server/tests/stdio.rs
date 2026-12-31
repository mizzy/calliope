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

#[test]
fn missing_dictionary_argument_logs_reason_and_keeps_serving() {
    let requests = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"lookup\",\"params\":{\"reading\":\"あい\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
    );
    let output = exchange(None, requests.as_bytes());
    let replies = replies(&output);
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["error"]["code"], -32000);
    assert_eq!(replies[1], json!({"jsonrpc": "2.0", "id": 2, "result": {}}));
    assert_eq!(output.stderr, b"event=dictionary_missing\n");
}

#[test]
fn missing_dictionary_file_hides_path_and_exits() {
    let path = std::env::temp_dir().join(format!(
        "calliope-missing-秘密の登録語-{}\n\x1b.dict",
        std::process::id()
    ));
    let output = Command::new(env!("CARGO_BIN_EXE_calliope-server"))
        .arg(&path)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        b"event=dictionary_load_failed reason=NotFound\n"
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
    assert_eq!(
        output.stderr,
        b"event=dictionary_load_failed reason=InvalidData\n"
    );
}

#[test]
fn convert_over_stdio_supports_nbest_forced_boundaries_and_validation() {
    let dir = std::env::temp_dir().join(format!("calliope-stdio-convert-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("emoji_data.tsv"), "").unwrap();
    for index in 0..10 {
        std::fs::write(dir.join(format!("dictionary{index:02}.txt")), "").unwrap();
    }
    std::fs::write(
        dir.join("dictionary00.txt"),
        "あ\t1\t1\t1\t亜\nい\t1\t1\t2\t伊\nあい\t1\t1\t0\t愛\n",
    )
    .unwrap();
    std::fs::write(dir.join("connection_single_column.txt"), "2\n0\n0\n0\n0\n").unwrap();
    std::fs::write(
        dir.join("id.def"),
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n",
    )
    .unwrap();
    let path = dir.join("test.dict");
    calliope_dict::build(&dir, &path).unwrap();
    let requests = [
        json!({"jsonrpc": "2.0", "id": "best", "method": "convert", "params": {"reading": "あい", "limit": 2}}),
        json!({"jsonrpc": "2.0", "id": "forced", "method": "convert", "params": {"reading": "あい", "boundaries": [1], "limit": 2}}),
        json!({"jsonrpc": "2.0", "id": "bad", "method": "convert", "params": {"reading": "あい", "boundaries": [2]}}),
        json!({"jsonrpc": "2.0", "method": "convert", "params": {"reading": "あい"}}),
        json!({"jsonrpc": "2.0", "id": "empty", "method": "convert", "params": {"reading": ""}}),
        json!({"jsonrpc": "2.0", "id": "ping", "method": "ping"}),
        json!({"jsonrpc": "2.0", "id": "symbol", "method": "convert", "params": {"reading": "#", "limit": 2}}),
        json!({"jsonrpc": "2.0", "id": "full-width-symbol", "method": "convert", "params": {"reading": "＃", "limit": 2}}),
    ].iter().map(|request| format!("{request}\n")).collect::<String>();
    let output = exchange(Some(&path), requests.as_bytes());
    std::fs::remove_dir_all(dir).unwrap();
    assert!(output.stderr.is_empty());
    let replies = replies(&output);
    assert_eq!(replies.len(), 7);
    assert_eq!(
        replies[0]["result"],
        json!({"candidates": ["愛", "亜伊"], "segments": [{"reading": "あい", "candidates": ["愛", "あい"], "emoji": []}]})
    );
    assert_eq!(
        replies[1]["result"],
        json!({"candidates": ["亜伊", "亜い"], "segments": [
            {"reading": "あ", "candidates": ["亜", "あ"], "emoji": []},
            {"reading": "い", "candidates": ["伊", "い"], "emoji": []}
        ]})
    );
    assert_eq!(replies[2]["error"]["code"], -32602);
    assert_eq!(
        replies[3]["result"],
        json!({"candidates": [], "segments": []})
    );
    assert_eq!(replies[4]["result"], json!({}));
    assert_eq!(
        replies[5],
        json!({"jsonrpc": "2.0", "id": "symbol", "result": {
            "candidates": ["＃", "#"],
            "segments": [{"reading": "#", "candidates": ["＃", "#"], "emoji": []}]
        }})
    );
    assert_eq!(
        replies[6],
        json!({"jsonrpc": "2.0", "id": "full-width-symbol", "result": {
            "candidates": ["＃", "#"],
            "segments": [{"reading": "＃", "candidates": ["＃", "#"], "emoji": []}]
        }})
    );
}

#[test]
fn resegment_tail_keeps_forced_prefix_and_automatically_splits_only_the_tail() {
    let dir = std::env::temp_dir().join(format!("calliope-stdio-tail-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("emoji_data.tsv"), "").unwrap();
    for index in 0..10 {
        std::fs::write(dir.join(format!("dictionary{index:02}.txt")), "").unwrap();
    }
    std::fs::write(
        dir.join("dictionary00.txt"),
        "あ\t2\t2\t0\t亜\nい\t2\t2\t0\t伊\nう\t2\t2\t0\t宇\nえ\t2\t2\t0\t絵\nお\t2\t2\t0\t尾\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("connection_single_column.txt"),
        "3\n0\n0\n0\n0\n0\n0\n0\n0\n0\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("id.def"),
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n2 動詞,自立,*,*,*,*,*\n",
    )
    .unwrap();
    let path = dir.join("test.dict");
    calliope_dict::build(&dir, &path).unwrap();
    let requests = [
        json!({"reading": "あいうえお", "boundaries": [1, 3], "resegment_tail": true}),
        json!({"reading": "あいうえお", "boundaries": [1, 3], "resegment_tail": false}),
        json!({"reading": "あいうえお", "boundaries": [1, 3]}),
        json!({"reading": "あいうえお", "boundaries": [], "resegment_tail": true}),
        json!({"reading": "あいうえお", "boundaries": []}),
        json!({"reading": "あいうえお", "boundaries": [], "resegment_tail": false}),
        json!({"reading": "あいうえお"}),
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
    let output = exchange(Some(&path), requests.as_bytes());
    std::fs::remove_dir_all(dir).unwrap();
    assert!(output.stderr.is_empty());
    let replies = replies(&output);
    assert_eq!(replies.len(), 7);
    for (reply, expected) in replies.iter().zip([
        vec!["あ", "いう", "え", "お"],
        vec!["あ", "いう", "えお"],
        vec!["あ", "いう", "えお"],
        vec!["あ", "い", "う", "え", "お"],
        vec!["あいうえお"],
        vec!["あいうえお"],
        vec!["あ", "い", "う", "え", "お"],
    ]) {
        assert_eq!(
            reply["result"]["segments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|segment| segment["reading"].as_str().unwrap())
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn resegment_tail_rejects_missing_boundaries_and_non_boolean_values() {
    let params = [
        json!({"reading": "あい", "resegment_tail": true}),
        json!({"reading": "あい", "boundaries": [1], "resegment_tail": null}),
        json!({"reading": "あい", "boundaries": [1], "resegment_tail": 1}),
        json!({"reading": "あい", "boundaries": [1], "resegment_tail": "true"}),
        json!({"reading": "あい", "boundaries": [1], "resegment_tail": []}),
        json!({"reading": "あい", "boundaries": [1], "resegment_tail": {}}),
    ];
    let requests = params
        .iter()
        .enumerate()
        .map(|(id, params)| {
            format!(
                "{}\n",
                json!({"jsonrpc": "2.0", "id": id, "method": "convert", "params": params})
            )
        })
        .collect::<String>();
    let output = exchange(None, requests.as_bytes());
    let replies = replies(&output);
    assert_eq!(replies.len(), params.len());
    for reply in replies {
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_lookup_convert_and_ping() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let requests = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"lookup\",\"params\":{\"reading\":\"にほんご\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"convert\",\"params\":{\"reading\":\"にほんごをにゅうりょくする\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n",
    );
    let output = exchange(Some(Path::new(&path)), requests.as_bytes());
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let replies = replies(&output);
    assert_eq!(replies.len(), 3);
    assert!(
        replies[0]["result"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["surface"] == "日本語")
    );
    assert_eq!(replies[1]["result"]["candidates"][0], "日本語を入力する");
    assert_eq!(replies[2], json!({"jsonrpc": "2.0", "id": 3, "result": {}}));
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_convert_returns_emoji_separately_from_candidates() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let requests = ["convert", "lookup"]
        .iter()
        .enumerate()
        .map(|(id, method)| {
            format!(
                "{}\n",
                json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {"reading": "すし"}})
            )
        })
        .collect::<String>();
    let output = exchange(Some(Path::new(&path)), requests.as_bytes());
    assert!(output.stderr.is_empty());
    let replies = replies(&output);
    assert_eq!(replies.len(), 2);
    let result = &replies[0]["result"];
    assert_eq!(result["segments"].as_array().unwrap().len(), 1);
    assert_eq!(result["segments"][0]["reading"], "すし");
    assert_eq!(result["segments"][0]["emoji"], json!(["🍣"]));
    assert!(
        !result["segments"][0]["candidates"]
            .as_array()
            .unwrap()
            .contains(&json!("🍣"))
    );
    assert_eq!(result["candidates"][0], "寿司");
    assert!(
        !result["candidates"]
            .as_array()
            .unwrap()
            .contains(&json!("🍣"))
    );
    assert!(
        replies[1]["result"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["surface"] != "🍣")
    );
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn typo_correction_does_not_write_input_or_readings_to_stderr() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH").expect("make testで実行してください。");
    let requests = [
        ("おねぎあします", "おねがいします"),
        ("ありgたおう", "ありがとう"),
    ].iter().map(|(reading, corrected)| {
        format!("{}\n", json!({"jsonrpc": "2.0", "id": 1, "method": "convert", "params": {
            "reading": reading, "context": "秘密の入力", "alternatives": {"swaps": [corrected], "others": []},
        }}))
    }).collect::<String>();
    let output = exchange(Some(Path::new(&path)), requests.as_bytes());
    assert!(output.stderr.is_empty());
    let replies = replies(&output);
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["result"]["corrected_reading"], "おねがいします");
    assert_eq!(replies[1]["result"]["corrected_reading"], "ありがとう");
}

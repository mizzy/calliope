use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "calliope-learning-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        for index in 0..10 {
            fs::write(path.join(format!("dictionary{index:02}.txt")), "").unwrap();
        }
        fs::write(
            path.join("dictionary00.txt"),
            "あい\t1\t1\t0\t試作甲\nあい\t1\t1\t100\t試作乙\n",
        )
        .unwrap();
        fs::write(path.join("emoji_data.tsv"), "").unwrap();
        fs::write(
            path.join("id.def"),
            "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n",
        )
        .unwrap();
        fs::write(path.join("connection_single_column.txt"), "2\n0\n0\n0\n0\n").unwrap();
        calliope_dict::build(&path, path.join("system.dict")).unwrap();
        Self(path)
    }

    fn exchange(&self, configured: bool, requests: &[(&str, Value)]) -> (Vec<Value>, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_calliope-server"));
        command
            .arg(self.0.join("system.dict"))
            .arg(self.0.join("user.tsv"));
        if configured {
            command.arg("--learning").arg(self.0.join("秘密の学習.tsv"));
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        for (id, (method, params)) in requests.iter().enumerate() {
            writeln!(
                input,
                "{}",
                json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
            )
            .unwrap();
        }
        drop(input);
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let replies = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (replies, String::from_utf8(output.stderr).unwrap())
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn learn_params() -> Value {
    json!({"reading": "あい", "segments": [{"reading": "あい", "surface": "試作乙", "changed": true}]})
}

fn typo_learn_params() -> Value {
    json!({"reading": "あいうえ", "segments": [
        {"reading": "あい", "surface": "試作乙", "changed": true},
        {"reading": "うえ", "surface": "うえ", "changed": false},
    ]})
}

fn typo_convert_params() -> Value {
    json!({"reading": "あいうえ", "learning": true, "alternatives": {"swaps": ["あい"], "others": []}})
}

#[test]
fn typo_correction_preserves_the_whole_learned_reading_and_surface() {
    let dir = TestDirectory::new();
    let (replies, log) = dir.exchange(
        true,
        &[
            ("learn", typo_learn_params()),
            ("convert", typo_convert_params()),
        ],
    );
    assert_eq!(replies[0]["result"], json!({}));
    assert!(replies[1]["result"].get("corrected_reading").is_none());
    assert_eq!(replies[1]["result"]["candidates"][0], "試作乙うえ");
    assert!(log.is_empty());
}

#[test]
fn typo_correction_still_applies_when_only_another_reading_is_learned() {
    let dir = TestDirectory::new();
    let (replies, log) = dir.exchange(
        true,
        &[
            ("convert", typo_convert_params()),
            ("learn", learn_params()),
            ("convert", typo_convert_params()),
        ],
    );
    assert_eq!(replies[1]["result"], json!({}));
    for index in [0, 2] {
        assert_eq!(replies[index]["result"]["corrected_reading"], "あい");
    }
    assert_eq!(replies[0]["result"]["candidates"][0], "試作甲");
    assert_eq!(replies[2]["result"]["candidates"][0], "試作乙");
    assert!(log.is_empty());
}

#[test]
fn typo_correction_still_applies_to_learned_readings_when_learning_is_disabled() {
    let dir = TestDirectory::new();
    let mut disabled = typo_convert_params();
    disabled["learning"] = json!(false);
    let mut omitted = typo_convert_params();
    omitted.as_object_mut().unwrap().remove("learning");
    let (replies, log) = dir.exchange(
        true,
        &[
            ("learn", typo_learn_params()),
            ("convert", disabled),
            ("convert", omitted),
        ],
    );
    assert_eq!(replies[0]["result"], json!({}));
    for reply in &replies[1..] {
        assert_eq!(reply["result"]["corrected_reading"], "あい");
        assert_eq!(reply["result"]["candidates"][0], "試作甲");
    }
    assert!(log.is_empty());
}

#[test]
fn typo_correction_resumes_after_forgetting_or_clearing_whole_learning() {
    let dir = TestDirectory::new();
    let (replies, log) = dir.exchange(
        true,
        &[
            ("learn", typo_learn_params()),
            ("convert", typo_convert_params()),
            (
                "forget",
                json!({"reading": "あいうえ", "segment_reading": "あい", "surface": "試作乙"}),
            ),
            ("convert", typo_convert_params()),
            ("learn", typo_learn_params()),
            ("convert", typo_convert_params()),
            ("clear_learning", json!({})),
            ("convert", typo_convert_params()),
        ],
    );
    for index in [0, 2, 4, 6] {
        assert_eq!(replies[index]["result"], json!({}));
    }
    for index in [1, 5] {
        assert!(replies[index]["result"].get("corrected_reading").is_none());
        assert_eq!(replies[index]["result"]["candidates"][0], "試作乙うえ");
    }
    for index in [3, 7] {
        assert_eq!(replies[index]["result"]["corrected_reading"], "あい");
        assert_eq!(replies[index]["result"]["candidates"][0], "試作甲");
    }
    assert!(log.is_empty());
}

#[test]
fn typo_correction_still_applies_when_only_word_learning_exists() {
    let dir = TestDirectory::new();
    fs::write(
        dir.0.join("秘密の学習.tsv"),
        "word\tあいうえ\t試作乙うえ\t1\t1\n",
    )
    .unwrap();
    let (replies, log) = dir.exchange(true, &[("convert", typo_convert_params())]);
    assert_eq!(replies[0]["result"]["corrected_reading"], "あい");
    assert_eq!(replies[0]["result"]["candidates"][0], "試作甲");
    assert!(log.is_empty());
}

#[test]
fn learn_increments_the_whole_count_for_unchanged_segments() {
    let dir = TestDirectory::new();
    let mut unchanged = learn_params();
    unchanged["segments"][0]["changed"] = json!(false);
    let (replies, log) = dir.exchange(
        true,
        &[
            ("learn", learn_params()),
            ("learn", unchanged.clone()),
            ("learn", unchanged),
        ],
    );
    assert!(replies.iter().all(|reply| reply["result"] == json!({})));
    assert!(log.is_empty());
    let saved = fs::read_to_string(dir.0.join("秘密の学習.tsv")).unwrap();
    let whole = saved
        .lines()
        .find(|line| line.starts_with("whole\t"))
        .unwrap();
    assert_eq!(
        whole.split('\t').take(4).collect::<Vec<_>>(),
        ["whole", "あい", "試作乙", "3"]
    );
}

#[test]
fn unchanged_later_surface_keeps_the_previously_selected_surface() {
    let dir = TestDirectory::new();
    let conversion = json!({"reading": "あい", "learning": true, "boundaries": [], "limit": 1});
    let (replies, log) = dir.exchange(
        true,
        &[
            ("learn", learn_params()),
            ("convert", conversion.clone()),
            (
                "learn",
                json!({"reading": "あい", "segments": [{"reading": "あい", "surface": "試作甲", "changed": false}]}),
            ),
            ("convert", conversion.clone()),
            (
                "convert",
                json!({"reading": "あい", "learning": false, "boundaries": [], "limit": 1}),
            ),
        ],
    );
    assert_eq!(replies.len(), 5);
    for index in [0, 2] {
        assert_eq!(replies[index]["result"], json!({}));
    }
    for index in [1, 3] {
        assert_eq!(replies[index]["result"]["candidates"], json!(["試作乙"]));
        assert_eq!(
            replies[index]["result"]["segments"][0]["candidates"],
            json!(["試作乙"])
        );
    }
    assert_eq!(replies[4]["result"]["candidates"], json!(["試作甲"]));
    assert!(log.is_empty());
    let saved = fs::read_to_string(dir.0.join("秘密の学習.tsv")).unwrap();
    let whole = saved
        .lines()
        .find(|line| line.starts_with("whole\tあい\t"))
        .unwrap();
    assert_eq!(whole.split('\t').nth(2), Some("試作乙"));
    let (reloaded, log) = dir.exchange(true, &[("convert", conversion)]);
    assert_eq!(reloaded[0]["result"]["candidates"], json!(["試作乙"]));
    assert!(log.is_empty());
}

#[test]
fn segmented_conversion_uses_whole_learning_only_when_enabled_and_configured() {
    let dir = TestDirectory::new();
    dir.exchange(true, &[("learn", learn_params())]);
    for configured in [false, true] {
        for tail in [false, true] {
            let (replies, log) = dir.exchange(configured, &[
                ("convert", json!({"reading": "あい", "boundaries": [], "resegment_tail": tail, "learning": true, "limit": 1})),
                ("convert", json!({"reading": "あい", "boundaries": [], "resegment_tail": tail, "learning": false, "limit": 1})),
                ("convert", json!({"reading": "あい", "boundaries": [], "resegment_tail": tail, "limit": 1})),
            ]);
            assert!(log.is_empty());
            assert_eq!(replies[1]["result"], replies[2]["result"]);
            assert_eq!(replies[1]["result"]["candidates"][0], "試作甲");
            if configured {
                assert_eq!(replies[0]["result"]["candidates"], json!(["試作乙"]));
                assert_eq!(
                    replies[0]["result"]["segments"][0]["candidates"],
                    json!(["試作乙"])
                );
            } else {
                assert_eq!(replies[0]["result"], replies[1]["result"]);
            }
        }
    }
}

#[test]
fn forget_updates_the_saved_file_before_the_server_exits() {
    let dir = TestDirectory::new();
    dir.exchange(true, &[("learn", learn_params())]);
    let path = dir.0.join("秘密の学習.tsv");
    assert!(fs::metadata(&path).unwrap().len() > 0);
    let mut child = Command::new(env!("CARGO_BIN_EXE_calliope-server"))
        .arg(dir.0.join("system.dict"))
        .arg(dir.0.join("user.tsv"))
        .arg("--learning")
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "forget", "params": {"reading": "あい", "segment_reading": "あい", "surface": "試作乙"}})).unwrap();
    input.flush().unwrap();
    let mut reply = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut reply)
        .unwrap();
    let saved = fs::read(&path).unwrap();
    child.kill().unwrap();
    let output = child.wait_with_output().unwrap();
    let reply: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(reply["result"], json!({}));
    assert!(saved.is_empty());
    assert!(output.stderr.is_empty());
}

#[test]
fn clear_reports_temporary_file_errors_without_exposing_the_path() {
    let dir = TestDirectory::new();
    fs::create_dir(dir.0.join("秘密の学習.tsv.tmp")).unwrap();
    let (replies, log) = dir.exchange(true, &[("clear_learning", json!({}))]);
    assert_eq!(replies[0]["error"]["code"], -32004);
    assert_eq!(replies[0]["error"]["message"], "学習を消せませんでした。");
    let reason = fs::remove_file(dir.0.join("秘密の学習.tsv.tmp"))
        .unwrap_err()
        .kind();
    assert_eq!(
        log,
        format!("event=learning_write_failed reason={reason:?}\n")
    );
}

#[test]
fn learning_rpc_applies_only_when_enabled_and_flushes_at_eof() {
    let dir = TestDirectory::new();
    let (replies, log) = dir.exchange(
        true,
        &[
            ("learn", learn_params()),
            ("convert", json!({"reading": "あい"})),
            ("convert", json!({"reading": "あい", "learning": false})),
            ("convert", json!({"reading": "あい", "learning": true})),
            (
                "convert",
                json!({"reading": "あい", "learning": true, "boundaries": []}),
            ),
            ("convert", json!({"reading": "あいうえ", "learning": true, "alternatives": {"swaps": ["あい"], "others": []}})),
        ],
    );
    assert_eq!(replies[0]["result"], json!({}));
    for index in [1, 2] {
        assert_eq!(replies[index]["result"]["candidates"][0], "試作甲");
    }
    assert_eq!(replies[3]["result"]["candidates"][0], "試作乙");
    assert_eq!(replies[4]["result"]["candidates"][0], "試作乙");
    assert_eq!(replies[5]["result"]["candidates"][0], "試作乙");
    assert_eq!(replies[5]["result"]["corrected_reading"], "あい");
    assert!(log.is_empty());
    assert!(fs::metadata(dir.0.join("秘密の学習.tsv")).unwrap().len() > 0);
    let (replies, log) = dir.exchange(
        true,
        &[("convert", json!({"reading": "あい", "learning": true}))],
    );
    assert_eq!(replies[0]["result"]["candidates"][0], "試作乙");
    assert!(log.is_empty());
    let (replies, _) = dir.exchange(
        true,
        &[
            (
                "forget",
                json!({"reading": "あい", "segment_reading": "あい", "surface": "試作乙"}),
            ),
            ("convert", json!({"reading": "あい", "learning": true})),
            ("learn", learn_params()),
            ("clear_learning", json!({})),
            ("convert", json!({"reading": "あい", "learning": true})),
        ],
    );
    assert_eq!(replies[0]["result"], json!({}));
    assert_eq!(replies[1]["result"]["candidates"][0], "試作甲");
    assert_eq!(replies[3]["result"], json!({}));
    assert_eq!(replies[4]["result"]["candidates"][0], "試作甲");
    assert!(!dir.0.join("秘密の学習.tsv").exists());
}

#[test]
fn learning_methods_succeed_without_a_configured_file() {
    let dir = TestDirectory::new();
    let (replies, log) = dir.exchange(
        false,
        &[
            ("learn", learn_params()),
            (
                "forget",
                json!({"reading": "あい", "segment_reading": "あい", "surface": "試作乙"}),
            ),
            ("clear_learning", json!({})),
            ("convert", json!({"reading": "あい", "learning": true})),
        ],
    );
    for reply in &replies[..3] {
        assert_eq!(reply["result"], json!({}));
    }
    assert_eq!(replies[3]["result"]["candidates"][0], "試作甲");
    assert!(log.is_empty());
    assert!(!dir.0.join("秘密の学習.tsv").exists());
}

#[test]
fn learning_rpc_validates_shapes_even_when_disabled() {
    let dir = TestDirectory::new();
    let mut requests = vec![];
    for method in ["learn", "forget", "clear_learning"] {
        for params in [Value::Null, json!(true), json!(0), json!("秘密")] {
            requests.push((method, params));
        }
    }
    for learning in [Value::Null, json!(0), json!("true"), json!([])] {
        requests.push(("convert", json!({"reading": "あい", "learning": learning})));
    }
    for params in [
        json!({}),
        json!([]),
        json!({"reading": "あい", "segments": []}),
        json!({"reading": "あい", "segments": [{"reading": "あ", "surface": "亜", "changed": true}]}),
        json!({"reading": "あい", "segments": [{"reading": "あい", "surface": "試作乙"}]}),
        json!({"reading": "あい", "segments": [{"reading": "あい", "surface": "試作乙", "changed": 1}]}),
        json!({"reading": "あい", "segments": [{"reading": "あい", "surface": "", "changed": true}]}),
        json!({"reading": "あい", "segments": [{"reading": "あい", "surface": "秘密\t表記", "changed": true}]}),
    ] {
        requests.push(("learn", params));
    }
    for params in [
        json!({}),
        json!([]),
        json!({"reading": "あい", "surface": "試作乙"}),
        json!({"reading": "あい", "segment_reading": 0, "surface": "試作乙"}),
    ] {
        requests.push(("forget", params));
    }
    requests.push(("clear_learning", json!([])));
    for configured in [false, true] {
        let (replies, log) = dir.exchange(configured, &requests);
        assert_eq!(replies.len(), requests.len());
        for (reply, (_, params)) in replies.iter().zip(&requests) {
            let code = if params.is_object() || params.is_array() {
                -32602
            } else {
                -32600
            };
            assert_eq!(reply["error"]["code"], code);
        }
        assert!(log.is_empty());
    }
}

#[test]
fn learning_io_failures_log_only_fixed_events_and_error_kinds() {
    let dir = TestDirectory::new();
    fs::create_dir(dir.0.join("秘密の学習.tsv")).unwrap();
    let (replies, log) = dir.exchange(
        true,
        &[("learn", learn_params()), ("clear_learning", json!({}))],
    );
    assert_eq!(replies[1]["error"]["code"], -32004);
    assert_eq!(replies[1]["error"]["message"], "学習を消せませんでした。");
    let reason = fs::remove_file(dir.0.join("秘密の学習.tsv"))
        .unwrap_err()
        .kind();
    assert_eq!(
        log,
        format!(
            "event=learning_load_failed reason=IsADirectory\nevent=learning_write_failed reason={reason:?}\n"
        )
    );
}

#[test]
fn learning_is_saved_when_stdout_is_closed_before_a_learn_response() {
    let dir = TestDirectory::new();
    let path = dir.0.join("learning.tsv");
    let mut child = Command::new(env!("CARGO_BIN_EXE_calliope-server"))
        .arg(dir.0.join("system.dict"))
        .arg(dir.0.join("user.tsv"))
        .arg("--learning")
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let mut input = child.stdin.take().unwrap();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc": "2.0", "id": 1, "method": "learn", "params": learn_params()})
    )
    .unwrap();
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    assert_eq!(output.stderr, b"event=io_failed reason=BrokenPipe\n");
    assert!(fs::metadata(&path).unwrap().len() > 0);
}

#[test]
fn learning_rpc_rejects_surfaces_over_one_thousand_scalars() {
    let dir = TestDirectory::new();
    let large = "漢".repeat(1001);
    let (replies, log) = dir.exchange(true, &[
        ("learn", json!({"reading": "あい", "segments": [{"reading": "あい", "surface": large, "changed": true}]})),
        ("forget", json!({"reading": "あい", "segment_reading": "あい", "surface": large})),
        ("learn", json!({"reading": "あい", "segments": [{"reading": "あ", "surface": "漢".repeat(600), "changed": true}, {"reading": "い", "surface": "字".repeat(600), "changed": true}]})),
    ]);
    for reply in replies {
        assert_eq!(reply["error"]["code"], -32602);
    }
    assert!(log.is_empty());
}

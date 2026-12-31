use super::*;

fn response(params: Value, dictionary: &Dictionary) -> Value {
    serde_json::from_str(&raw_response(params, Some(dictionary))).unwrap()
}

fn raw_response(params: Value, dictionary: Option<&Dictionary>) -> String {
    handle_line(
        json!({"jsonrpc": "2.0", "id": 1, "method": "convert", "params": params})
            .to_string()
            .as_bytes(),
        dictionary,
        &Mutex::new(UserDictionaryFile::new(None, None)),
        None,
        None,
    )
    .unwrap()
}

#[test]
fn typo_correction_returns_selected_reading_and_converts_it() {
    let dictionary = tests::dictionary();
    let corrected = response(
        json!({"reading": "あいうえ", "alternatives": {"swaps": ["あい"], "others": []}}),
        &dictionary,
    );
    let original = response(json!({"reading": "あい"}), &dictionary);
    assert_eq!(corrected["result"]["corrected_reading"], "あい");
    assert_eq!(
        corrected["result"]["segments"],
        original["result"]["segments"]
    );
    assert_eq!(
        corrected["result"]["candidates"],
        original["result"]["candidates"]
    );
}

#[test]
fn typo_invalid_alternatives_are_invalid_params_even_without_dictionary() {
    let dictionary = tests::dictionary();
    let mut invalid = vec![
        Value::Null,
        json!([]),
        json!(true),
        json!("かな"),
        json!({}),
        json!({"swaps": []}),
        json!({"others": []}),
        json!({"swaps": "かな", "others": []}),
        json!({"swaps": [], "others": [1]}),
        json!({"swaps": [null], "others": []}),
        json!({"swaps": [""], "others": []}),
        json!({"swaps": [], "others": ["あ".repeat(201)]}),
    ];
    invalid.push(json!({"swaps": vec!["あ"; 750], "others": vec!["い"; 751]}));
    for alternatives in invalid {
        for dictionary in [None, Some(&dictionary)] {
            let reply: Value = serde_json::from_str(&raw_response(
                json!({"reading": "あいうえ", "alternatives": alternatives}),
                dictionary,
            ))
            .unwrap();
            assert_eq!(reply["error"]["code"], -32602);
        }
    }
    for resegment_tail in [false, true] {
        let reply = response(
            json!({
                "reading": "あいうえ", "boundaries": [], "resegment_tail": resegment_tail,
                "alternatives": {"swaps": [], "others": []},
            }),
            &dictionary,
        );
        assert_eq!(reply["error"]["code"], -32602);
    }
}

#[test]
fn typo_absent_or_unused_alternatives_preserve_response_bytes() {
    let dictionary = tests::dictionary();
    let original = raw_response(json!({"reading": "あい"}), Some(&dictionary));
    assert_eq!(
        original,
        r#"{"id":1,"jsonrpc":"2.0","result":{"candidates":["試作甲","試作乙","あい"],"segments":[{"candidates":["試作甲","試作乙","あい"],"emoji":[],"reading":"あい"}]}}"#
    );
    for alternatives in [
        json!({"swaps": [], "others": []}),
        json!({"swaps": ["うえ"], "others": ["かき"]}),
    ] {
        assert_eq!(
            raw_response(
                json!({"reading": "あい", "alternatives": alternatives}),
                Some(&dictionary)
            ),
            original
        );
    }
}

fn dictionary(words: &str) -> Dictionary {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "calliope-typo-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed),
    ));
    std::fs::create_dir(&dir).unwrap();
    for index in 0..10 {
        std::fs::write(dir.join(format!("dictionary{index:02}.txt")), "").unwrap();
    }
    std::fs::write(dir.join("dictionary00.txt"), words).unwrap();
    std::fs::write(dir.join("emoji_data.tsv"), "").unwrap();
    std::fs::write(dir.join("connection_single_column.txt"), "2\n0\n0\n0\n0\n").unwrap();
    std::fs::write(
        dir.join("id.def"),
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n",
    )
    .unwrap();
    let path = dir.join("test.dict");
    calliope_dict::build(&dir, &path).unwrap();
    let dictionary = Dictionary::load(path).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    dictionary
}

#[test]
fn typo_threshold_and_penalty_boundaries() {
    for (original, swap, other, expected) in [
        (4799, -100, -100, None),
        (4800, 1299, 10000, Some("かきくけ")),
        (4800, 1300, 10000, None),
        (4800, 1301, 10000, None),
        (7000, 10000, 1499, Some("さしすせ")),
        (7000, 10000, 1500, None),
        (7000, 10000, 1501, None),
        (7000, 2000, 1, Some("かきくけ")),
        (7000, 2000, -1, Some("さしすせ")),
        (7000, 2000, 0, Some("かきくけ")),
    ] {
        let dictionary = dictionary(&format!(
            "あいうえ\t1\t1\t{original}\t原文\nかきくけ\t1\t1\t{swap}\t入替\nさしすせ\t1\t1\t{other}\t他\n"
        ));
        let reply = response(
            json!({
                "reading": "あいうえ", "alternatives": {"swaps": ["かきくけ"], "others": ["さしすせ"]},
            }),
            &dictionary,
        );
        assert_eq!(reply["result"]["corrected_reading"].as_str(), expected);
    }
}

#[test]
fn typo_ascii_uses_raw_cost_even_when_original_is_cheaper() {
    let dictionary = dictionary(
        "ありg\t1\t1\t-100\t元\nあいうえ\t1\t1\t9001\t入替\nかきくけ\t1\t1\t9000\t他\nさしすせ\t1\t1\t9000\t同点\n",
    );
    let reply = response(
        json!({
            "reading": "ありg", "alternatives": {"swaps": ["あいうえ"], "others": ["かきくけ"]},
        }),
        &dictionary,
    );
    assert!(reply["result"].get("corrected_reading").is_none());
    for swaps in [json!(["あいうえ"]), json!(["あいうえ", "かきくけ"])] {
        let reply = response(
            json!({
                "reading": "ありgた", "alternatives": {"swaps": swaps, "others": ["かきくけ", "さしすせ"]},
            }),
            &dictionary,
        );
        assert_eq!(reply["result"]["corrected_reading"], "かきくけ");
    }
    let reply = response(
        json!({
            "reading": "ありg", "alternatives": {"swaps": [], "others": []},
        }),
        &dictionary,
    );
    assert!(reply["result"].get("corrected_reading").is_none());
}

#[test]
fn typo_ascii_ignores_threshold_and_penalties_and_ties_keep_input_order() {
    let dictionary = dictionary(
        "ありgた\t1\t1\t-100\t元\nあいうえ\t1\t1\t9000\t入替\nかきくけ\t1\t1\t9000\t他\nさしすせ\t1\t1\t9000\t同点\n",
    );
    for reading in ["ありgた", "ありGた"] {
        let reply = response(
            json!({
                "reading": reading, "alternatives": {"swaps": ["あいうえ"], "others": ["かきくけ", "さしすせ"]},
            }),
            &dictionary,
        );
        assert_eq!(reply["result"]["corrected_reading"], "あいうえ");
    }
    let reply = response(
        json!({
            "reading": "ありgた", "alternatives": {"swaps": [], "others": ["さしすせ", "かきくけ"]},
        }),
        &dictionary,
    );
    assert_eq!(reply["result"]["corrected_reading"], "さしすせ");
}

#[test]
fn typo_user_readings_are_protected_and_user_nodes_affect_alternative_costs() {
    let dictionary = dictionary("");
    let path = std::env::temp_dir().join(format!("calliope-typo-user-{}.tsv", std::process::id()));
    std::fs::write(&path, "あいうえ\t登録語\nかきくけ\t登録語\n").unwrap();
    let user = Mutex::new(UserDictionaryFile::new(Some(path.clone()), None));
    for (reading, expected) in [
        ("あいうえ", None),
        ("あいうえお", None),
        ("あいうえg", Some("かきくけ")),
    ] {
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "convert", "params": {
            "reading": reading, "alternatives": {"swaps": [], "others": ["かきくけ", "さしすせ"]},
        }});
        let reply: Value = serde_json::from_str(
            &handle_line(
                request.to_string().as_bytes(),
                Some(&dictionary),
                &user,
                None,
                None,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(reply["result"]["corrected_reading"].as_str(), expected);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn typo_user_word_followed_by_ha_is_protected_but_ascii_can_be_corrected() {
    let dictionary = dictionary("は\t1\t1\t300\tは\nあいは\t1\t1\t0\t別の語\n");
    let path =
        std::env::temp_dir().join(format!("calliope-typo-user-ha-{}.tsv", std::process::id()));
    std::fs::write(&path, "あいう\t登録語\n").unwrap();
    let user = Mutex::new(UserDictionaryFile::new(Some(path.clone()), None));
    for (reading, expected) in [("あいうは", None), ("あいうはg", Some("あいは"))] {
        let params =
            json!({"reading": reading, "alternatives": {"swaps": ["あいは"], "others": []}});
        assert_eq!(
            response(params.clone(), &dictionary)["result"]["corrected_reading"],
            "あいは"
        );
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "convert", "params": params});
        let reply: Value = serde_json::from_str(
            &handle_line(
                request.to_string().as_bytes(),
                Some(&dictionary),
                &user,
                None,
                None,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(reply["result"]["corrected_reading"].as_str(), expected);
        if expected.is_none() {
            assert_eq!(reply["result"]["candidates"][0], "登録語は");
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn typo_whole_user_reading_stays_protected_when_its_node_is_not_cheapest() {
    let dictionary = dictionary("あいうえ\t0\t0\t5000\t通常\nかきくけ\t1\t1\t0\t別の語\n");
    let path = std::env::temp_dir().join(format!(
        "calliope-typo-whole-user-{}.tsv",
        std::process::id()
    ));
    std::fs::write(&path, "あいうえ\t登録語\n").unwrap();
    let user = Mutex::new(UserDictionaryFile::new(Some(path.clone()), None));
    let local = user.lock().unwrap().dictionary();
    assert!(
        !calliope_convert::best_cost(&dictionary, &local, "あいうえ")
            .unwrap()
            .uses_user
    );
    let params =
        json!({"reading": "あいうえ", "alternatives": {"swaps": ["かきくけ"], "others": []}});
    assert_eq!(
        response(params.clone(), &dictionary)["result"]["corrected_reading"],
        "かきくけ"
    );
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": "convert", "params": params});
    let reply: Value = serde_json::from_str(
        &handle_line(
            request.to_string().as_bytes(),
            Some(&dictionary),
            &user,
            None,
            None,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(reply["result"].get("corrected_reading").is_none());
    assert_eq!(reply["result"]["candidates"][0], "登録語");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn typo_accepts_maximum_count_and_scalar_length() {
    let dictionary = tests::dictionary();
    let reply = response(
        json!({
            "reading": "あい", "alternatives": {"swaps": vec!["あ".repeat(200); 750], "others": vec!["い"; 750]},
        }),
        &dictionary,
    );
    assert!(reply.get("result").is_some());
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn typo_real_dictionary_corrects_typos_and_preserves_correct_sentences() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH").expect("make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
    for (reading, swaps, expected) in [
        (
            "おねぎあします",
            vec!["おねがいします"],
            Some("おねがいします"),
        ),
        ("ありgたおう", vec!["ありがとう"], Some("ありがとう")),
        (
            "おはようございます",
            vec!["おはおうございます", "おはようごあいます"],
            None,
        ),
        (
            "しりょうをおくります",
            vec!["しりょうをおくりまう", "しりょうおおくります"],
            None,
        ),
    ] {
        let reply = response(
            json!({"reading": reading, "alternatives": {"swaps": swaps, "others": ["ありがとう"]}}),
            &dictionary,
        );
        assert_eq!(reply["result"]["corrected_reading"].as_str(), expected);
    }
    for reading in [
        "10ぷんまってください",
        "かいぎは15じからです",
        "2026ねん12がつ31にち",
    ] {
        let reply = response(json!({"reading": reading}), &dictionary);
        assert!(reply["result"].get("corrected_reading").is_none());
        let segments = reply["result"]["segments"].as_array().unwrap();
        assert_eq!(
            segments
                .iter()
                .map(|segment| segment["reading"].as_str().unwrap())
                .collect::<String>(),
            reading
        );
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn typo_real_dictionary_preserves_common_verbs_with_competing_readings() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH").expect("make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
    let mut corrected = Vec::new();
    for (reading, swaps, others) in [
        ("じかんがたりません", vec![], vec!["じかんがありません"]),
        ("おかねはたりますか", vec![], vec!["おかねはありますか"]),
        ("なんでもくえます", vec!["なんでもうけます"], vec![]),
        (
            "みずもはりません",
            vec![],
            vec!["みずもありません", "みずもはいりません"],
        ),
        ("こっぷはわりません", vec![], vec!["こっぷはありません"]),
    ] {
        let reply = response(
            json!({
                "reading": reading, "alternatives": {"swaps": swaps, "others": others},
            }),
            &dictionary,
        );
        let result = reply.get("result").unwrap();
        if let Some(correction) = result.get("corrected_reading") {
            corrected.push((reading, correction.clone()));
        }
    }
    assert!(corrected.is_empty(), "正しい入力への補正: {corrected:?}");
}

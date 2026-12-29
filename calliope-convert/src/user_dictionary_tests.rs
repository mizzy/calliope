use super::*;
use calliope_dict::user_dict::UserDictionary;

#[path = "../tests/common/examples.rs"]
mod examples;

use examples::{EXAMPLES, KNOWN_MISSES, KNOWN_SEGMENT_MISSES, SEGMENT_EXAMPLES};

const EXTRA_READINGS: &[&str] = &[
    "わたしはともだちのいえにいきます",
    "ねこがにわのきのしたにいます",
    "あしたはあめかゆきになるでしょう",
    "ほんをよむのはたのしいです",
    "かれはがっこうにはいかない",
    "このはしをわたるとえきにでます",
    "はしでさかなをたべます",
    "わたしのはははにわにいます",
    "それがないのでこまります",
    "まいにちべんきょうするのはたいへんです",
    "きみにもかれにもはなしました",
    "つくえのうえにはほんがあります",
    "あのひとはだれですか",
    "くるまではなくでんしゃでいきます",
    "はながさくのをまっています",
    "これはわたしのものではありません",
    "かぜがつよいからそとにはでない",
    "にほんのともだちからてがみがきました",
    "あさにはとりがにわでなく",
    "かいぎにさんかするひとはいますか",
];
const SHORT_WORDS: &[(&str, &str)] = &[
    ("か", "蚊"),
    ("は", "歯"),
    ("の", "野"),
    ("に", "荷"),
    ("が", "蛾"),
    ("する", "駿"),
    ("ない", "内"),
];
const USEFUL_CASES: &[(&str, &[&str])] = &[
    ("かりおぺ", &["Calliope"]),
    ("みっじー", &["mizzy"]),
    ("ぴくしす", &["pyxis"]),
    ("きょう", &["京"]),
    ("かりおぺをつかう", &["Calliopeを"]),
    ("みっじーにあう", &["mizzyに"]),
    ("ぴくしすでかく", &["pyxisで"]),
    ("きょうはかりおぺでかく", &["京はCalliopeで"]),
    ("わたしはかりおぺをつかう", &["Calliopeを"]),
    ("わたしはみっじーにあう", &["mizzyに"]),
    ("わたしはぴくしすでかく", &["pyxisで"]),
];

fn real_dictionary() -> Dictionary {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    Dictionary::load(path).unwrap()
}

fn run(
    dictionary: &Dictionary,
    user: &UserDictionary,
    reading: &str,
    segmentation: Segmentation<'_>,
    limit: usize,
) -> Conversion {
    convert(
        (dictionary, user),
        &ConversionRequest::new(reading, segmentation, limit).unwrap(),
    )
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn registered_words_work_alone_and_inside_sentences() {
    let dictionary = real_dictionary();
    let user =
        UserDictionary::parse("かりおぺ\tCalliope\nみっじー\tmizzy\nぴくしす\tpyxis\nきょう\t京\n");
    for &(reading, expected) in USEFUL_CASES {
        let result = run(
            &dictionary,
            &user,
            reading,
            Segmentation::Automatic,
            DEFAULT_LIMIT,
        );
        assert!(
            expected
                .iter()
                .all(|surface| result.candidates[0].contains(surface)),
            "{reading}: {:?}",
            result.candidates
        );
        assert_eq!(
            result
                .segments
                .iter()
                .map(|segment| segment.candidates[0].as_str())
                .collect::<String>(),
            result.candidates[0]
        );
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn twelve_registered_surfaces_keep_system_candidates_and_reading() {
    let dictionary = real_dictionary();
    let registered: Vec<_> = (0..12).map(|index| format!("登録{index}")).collect();
    let text: String = registered
        .iter()
        .map(|surface| format!("かお\t{surface}\n"))
        .collect();
    let user = UserDictionary::parse(&text);
    for segmentation in [
        Segmentation::Automatic,
        Segmentation::Exact(&[]),
        Segmentation::ResegmentTail(&[]),
    ] {
        let result = run(&dictionary, &user, "かお", segmentation, DEFAULT_LIMIT);
        for candidates in [&result.candidates, &result.segments[0].candidates] {
            assert_eq!(
                candidates.iter().take(12).collect::<Vec<_>>(),
                registered.iter().collect::<Vec<_>>()
            );
            assert!(candidates[12..].contains(&"顔".to_owned()));
            assert!(candidates[12..].contains(&"かお".to_owned()));
            assert_eq!(
                candidates.iter().collect::<HashSet<_>>().len(),
                candidates.len()
            );
        }
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn rare_system_noun_does_not_weaken_registered_words_inside_sentences() {
    let dictionary = real_dictionary();
    let user = words(&[("たからなし", "Q")]);
    assert_eq!(
        user_word_cost(&dictionary, &Reading::new("たからなし").unwrap()),
        7820
    );
    let result = run(
        &dictionary,
        &user,
        "わたしはたからなしにあう",
        Segmentation::Automatic,
        DEFAULT_LIMIT,
    );
    assert!(
        result.candidates[0].contains('Q'),
        "{:?}",
        result.candidates
    );
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn exact_user_candidates_keep_file_order_and_deduplicate_system_candidates() {
    let dictionary = real_dictionary();
    let user = UserDictionary::parse(
        "きょう\t京\nきょう\t京都特別表記\nきょう\t今日\nきょう\t京\nかりおぺ\tCalliope\n",
    );
    for segmentation in [
        Segmentation::Automatic,
        Segmentation::Exact(&[]),
        Segmentation::ResegmentTail(&[]),
    ] {
        for limit in [1, 2, 3, 4, 10, 100] {
            let result = run(&dictionary, &user, "きょう", segmentation, limit);
            let segment = &result.segments[0];
            let expected = ["京", "京都特別表記", "今日"];
            let preferred = if limit == 1 { 1 } else { expected.len() };
            assert_eq!(&segment.candidates[..preferred], &expected[..preferred]);
            assert_eq!(&result.candidates[..preferred], &expected[..preferred]);
            assert_eq!(
                segment.candidates.iter().collect::<HashSet<_>>().len(),
                segment.candidates.len()
            );
            let maximum = if limit == 1 {
                1
            } else {
                limit + expected.len()
            };
            assert!(segment.candidates.len() <= maximum);
            assert!(result.candidates.len() <= maximum);
            if limit > 1 {
                assert!(segment.candidates.contains(&"きょう".to_owned()));
                assert!(result.candidates.contains(&"きょう".to_owned()));
            }
        }
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn exact_registered_readings_use_one_automatic_segment() {
    let dictionary = real_dictionary();
    for reading in ["このあと", "ゆめをみる", "すきなひと", "にゅうりょくできる"]
    {
        let user = words(&[(reading, "登録表記")]);
        for segmentation in [Segmentation::Automatic, Segmentation::ResegmentTail(&[])] {
            for limit in [1, 2, 10] {
                let result = run(&dictionary, &user, reading, segmentation, limit);
                assert_eq!(
                    result.candidates[0], "登録表記",
                    "{reading}, {segmentation:?}, limit={limit}"
                );
                assert_eq!(result.segments.len(), 1);
                assert_eq!(result.segments[0].reading, reading);
                assert_eq!(result.segments[0].candidates[0], "登録表記");
                let maximum = if limit == 1 { 1 } else { limit + 1 };
                assert!(result.candidates.len() <= maximum);
                assert!(result.segments[0].candidates.len() <= maximum);
            }
        }
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn exact_registered_readings_preserve_explicit_cuts() {
    let dictionary = real_dictionary();
    for reading in ["このあと", "ゆめをみる", "すきなひと", "にゅうりょくできる"]
    {
        let user = words(&[(reading, "登録表記")]);
        let first_reading: String = reading.chars().take(2).collect();
        for segmentation in [Segmentation::Exact(&[2]), Segmentation::ResegmentTail(&[2])] {
            for limit in [1, 2, 10] {
                let request = ConversionRequest::new(reading, segmentation, limit).unwrap();
                let result = convert((&dictionary, &user), &request);
                assert_eq!(result.segments[0].reading, first_reading);
                assert_eq!(result, convert(&dictionary, &request));
            }
        }
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn sentence_segments_keep_lattice_best_before_registered_surfaces() {
    let dictionary = real_dictionary();
    let user = UserDictionary::parse("この\t湖野\nこの\t此乃\nこの\t湖野\nこの\tこの\n");
    for segmentation in [
        Segmentation::Automatic,
        Segmentation::Exact(&[2]),
        Segmentation::ResegmentTail(&[2]),
    ] {
        for limit in [1, 2, 3, 10] {
            let result = run(&dictionary, &user, "このほんをよむ", segmentation, limit);
            assert_eq!(result.candidates[0], "この本を読む");
            let segment = &result.segments[0];
            assert_eq!(segment.reading, "この");
            let expected = ["この", "湖野", "此乃"];
            let preferred = if limit == 1 { 1 } else { expected.len() };
            assert_eq!(&segment.candidates[..preferred], &expected[..preferred]);
            let maximum = if limit == 1 {
                1
            } else {
                limit + expected.len()
            };
            assert!(segment.candidates.len() <= maximum);
            assert_eq!(
                segment.candidates.iter().collect::<HashSet<_>>().len(),
                segment.candidates.len()
            );
            assert_eq!(
                result
                    .segments
                    .iter()
                    .map(|part| part.candidates[0].as_str())
                    .collect::<String>(),
                result.candidates[0]
            );
        }
    }
    let single = run(&dictionary, &user, "この", Segmentation::Automatic, 2);
    assert_eq!(&single.candidates[..3], ["湖野", "此乃", "この"]);
    assert_eq!(single.segments[0].candidates, single.candidates);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn user_nodes_respect_forced_cuts_and_preserve_unmodified_surfaces() {
    let dictionary = real_dictionary();
    let user = UserDictionary::parse(
        "かりおぺ\t  Calliope　 \nみっじー\t　\nぴくしす\t前\\t中\\n後\\\\\n",
    );
    for (reading, surface) in [
        ("かりおぺ", "  Calliope　 "),
        ("みっじー", "　"),
        ("ぴくしす", "前\t中\n後\\"),
    ] {
        let result = run(
            &dictionary,
            &user,
            reading,
            Segmentation::Exact(&[]),
            DEFAULT_LIMIT,
        );
        assert_eq!(result.candidates[0], surface);
        assert_eq!(result.segments[0].candidates[0], surface);
    }
    let result = run(
        &dictionary,
        &user,
        "かりおぺ",
        Segmentation::Exact(&[2]),
        DEFAULT_LIMIT,
    );
    assert!(
        !result
            .candidates
            .iter()
            .any(|candidate| candidate.contains("Calliope"))
    );
    let invalid = UserDictionary::parse("かりおぺ\t\nカリオペ\tCalliope\n");
    let request =
        ConversionRequest::new("かりおぺ", Segmentation::Automatic, DEFAULT_LIMIT).unwrap();
    assert_eq!(
        convert((&dictionary, &invalid), &request),
        convert(&dictionary, &request)
    );
}

fn regression_readings() -> Vec<String> {
    // 例文・既知の不一致・文節例を共通データから集め、絵文字の確認に使う読みを加える。
    let mut readings: Vec<_> = EXAMPLES
        .iter()
        .map(|&(reading, _)| reading)
        .chain(KNOWN_MISSES.iter().map(|&(reading, _, _)| reading))
        .chain(SEGMENT_EXAMPLES.iter().map(|&(reading, _)| reading))
        .chain(KNOWN_SEGMENT_MISSES.iter().map(|&(reading, _, _)| reading))
        .chain([
            "すし",
            "わらい",
            "かお",
            "て",
            "おんな",
            "おとこ",
            "すしをたべた",
        ])
        .map(str::to_owned)
        .collect();
    for symbol in ('!'..='~').filter(char::is_ascii_punctuation) {
        readings.push(symbol.to_string());
        readings.push(
            if symbol == '~' {
                '〜'
            } else {
                char::from_u32(u32::from(symbol) + 0xfee0).unwrap()
            }
            .to_string(),
        );
    }
    readings.sort();
    readings.dedup();
    readings.extend(EXTRA_READINGS.iter().map(|reading| reading.to_string()));
    readings
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn empty_user_dictionary_preserves_every_candidate_segment_and_emoji() {
    let dictionary = real_dictionary();
    let user = UserDictionary::default();
    for reading in regression_readings().iter().map(String::as_str).chain([
        "",
        "未知😀",
        "すし",
        "すしをたべた",
    ]) {
        for segmentation in [
            Segmentation::Automatic,
            Segmentation::Exact(&[]),
            Segmentation::ResegmentTail(&[]),
        ] {
            for limit in [1, DEFAULT_LIMIT, 100] {
                let request = ConversionRequest::new(reading, segmentation, limit).unwrap();
                assert_eq!(
                    convert((&dictionary, &user), &request),
                    convert(&dictionary, &request),
                    "{reading}, {segmentation:?}, limit={limit}"
                );
            }
        }
    }
}

fn words(entries: &[(&str, &str)]) -> UserDictionary {
    UserDictionary::new(entries.iter().map(|&(reading, surface)| {
        calliope_dict::user_dict::UserEntry::new(reading, surface).unwrap()
    }))
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn seven_function_word_readings_preserve_all_148_top_candidates() {
    let dictionary = real_dictionary();
    let user = words(SHORT_WORDS);
    let mut misses = Vec::new();
    let readings = regression_readings();
    assert_eq!(readings.len(), 148);
    assert_eq!(SHORT_WORDS.len(), 7);
    for reading in readings {
        let request =
            ConversionRequest::new(&reading, Segmentation::Automatic, DEFAULT_LIMIT).unwrap();
        let before = convert(&dictionary, &request);
        let after = convert((&dictionary, &user), &request);
        if before.candidates[0] != after.candidates[0] {
            misses.push((
                reading,
                before.candidates[0].clone(),
                after.candidates[0].clone(),
            ));
        }
    }
    assert!(misses.is_empty(), "登録後に1位が変わった読み: {misses:#?}");
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn single_character_user_words_preserve_top_candidates_in_other_readings() {
    let dictionary = real_dictionary();
    let mut misses = Vec::new();
    for (reading, surface, sentences) in [
        ("し", "詩", &["はし", "はしでさかなをたべます"][..]),
        (
            "こ",
            "子",
            &["このはしをわたるとえきにでます", "ことし"][..],
        ),
        ("き", "木", &["きかいかする"][..]),
    ] {
        for surface in [surface, "Q"] {
            let user = words(&[(reading, surface)]);
            for limit in [1, 2, 10] {
                for &sentence in sentences {
                    let request =
                        ConversionRequest::new(sentence, Segmentation::Automatic, limit).unwrap();
                    let before = convert(&dictionary, &request);
                    let after = convert((&dictionary, &user), &request);
                    if before.candidates[0] != after.candidates[0] {
                        misses.push((
                            reading,
                            surface,
                            sentence,
                            limit,
                            before.candidates[0].clone(),
                            after.candidates[0].clone(),
                        ));
                    }
                }
                let single = run(&dictionary, &user, reading, Segmentation::Automatic, limit);
                assert_eq!(single.candidates[0], surface);
                assert_eq!(single.segments[0].candidates[0], surface);
            }
        }
    }
    assert!(misses.is_empty(), "登録後に1位が変わった読み: {misses:#?}");
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn registered_noun_wins_over_system_nouns_and_keeps_bridge_as_a_candidate() {
    let dictionary = real_dictionary();
    let user = words(&[("はし", "波師")]);
    let request = ConversionRequest::new(
        "はしでさかなをたべます",
        Segmentation::Automatic,
        DEFAULT_LIMIT,
    )
    .unwrap();
    let before = convert(&dictionary, &request);
    let after = convert((&dictionary, &user), &request);
    assert_eq!(before.candidates[0], "橋で魚を食べます");
    assert_eq!(after.candidates[0], "波師で魚を食べます");
    assert_eq!(after.segments[0].reading, "はしで");
    assert_eq!(after.segments[0].candidates[0], "波師で");
    assert!(after.segments[0].candidates.contains(&"橋で".to_owned()));
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn user_word_cost_uses_registered_names_inside_sentences() {
    let dictionary = real_dictionary();
    let mut misses = Vec::new();
    for (reading, surface) in [
        ("ゆい", "優依"),
        ("りく", "凜空"),
        ("あべ", "安陪"),
        ("みさき", "美沙姫"),
        ("さとう", "左藤"),
        ("かりおぺ", "Calliope"),
    ] {
        let user = words(&[(reading, surface)]);
        for sentence in [
            format!("{reading}とあう"),
            format!("{reading}にでんわする"),
            format!("わたしは{reading}とあう"),
        ] {
            let result = run(
                &dictionary,
                &user,
                &sentence,
                Segmentation::Automatic,
                DEFAULT_LIMIT,
            );
            if !result.candidates[0].contains(surface) {
                misses.push((sentence, surface, result.candidates[0].clone()));
            }
        }
    }
    assert!(misses.is_empty(), "登録表記を含まない候補: {misses:#?}");
}

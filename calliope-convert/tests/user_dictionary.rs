mod common;

use calliope_convert::Segmentation::Automatic;
use calliope_convert::{Conversion, ConversionRequest, DEFAULT_LIMIT, Segmentation, convert};
use calliope_dict::Dictionary;
use calliope_dict::user_dict::{UserDictionary, UserEntry};
use common::{assertions::assert_whole_path, real_dictionary};
use std::collections::HashSet;
use std::time::{Duration, Instant};

fn assert_system_candidates_preserved(
    dictionary: &Dictionary,
    user: &UserDictionary,
    reading: &str,
    result: &Conversion,
    limit: usize,
) {
    let mut offset = 0;
    let boundaries: Vec<_> = result
        .segments
        .iter()
        .take(result.segments.len() - 1)
        .map(|segment| {
            offset += segment.reading.chars().count();
            offset
        })
        .collect();
    let baseline = run(
        dictionary,
        &UserDictionary::default(),
        reading,
        Segmentation::Exact(&boundaries),
        limit,
    );
    assert_eq!(baseline.segments.len(), result.segments.len());
    for (before, after) in baseline.segments.iter().zip(&result.segments) {
        assert_eq!(before.reading, after.reading);
        for surface in &before.candidates {
            assert!(
                after.candidates.contains(surface),
                "{reading}の{}: {surface}が消えた: {:?}",
                after.reading,
                after.candidates
            );
        }
        let preferred: HashSet<_> = std::iter::once(after.candidates[0].as_str())
            .chain(
                user.lookup(&after.reading)
                    .map(|entry| entry.surface().as_str()),
            )
            .collect();
        let expected: Vec<_> = before
            .candidates
            .iter()
            .filter(|surface| !preferred.contains(surface.as_str()))
            .collect();
        let actual: Vec<_> = after
            .candidates
            .iter()
            .filter(|surface| expected.contains(surface))
            .collect();
        assert_eq!(actual, expected, "{reading}の{}", after.reading);
        assert_eq!(
            after.candidates.iter().collect::<HashSet<_>>().len(),
            after.candidates.len(),
            "{reading}の{}: {:?}",
            after.reading,
            after.candidates
        );
    }
    assert_eq!(
        result.candidates.iter().collect::<HashSet<_>>().len(),
        result.candidates.len()
    );
    assert_whole_path(result);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn registered_words_preserve_symbol_and_contextual_system_candidates() {
    let dictionary = real_dictionary();
    for (word, surface, reading, segmentation, segment_reading, preserved) in [
        (
            "さとう",
            "佐東",
            "さとう！",
            Segmentation::Exact(&[]),
            "さとう！",
            "砂糖!",
        ),
        (
            "きょう",
            "橋",
            "いくたべるへこきょう）",
            Automatic,
            "こきょう",
            "こ鏡",
        ),
        (
            "あした",
            "葦田",
            "しこへあしたしこーひー",
            Automatic,
            "あしたし",
            "明日誌",
        ),
    ] {
        let user = words(&[(word, surface)]);
        let result = run(&dictionary, &user, reading, segmentation, DEFAULT_LIMIT);
        let segment = result
            .segments
            .iter()
            .find(|part| part.reading == segment_reading)
            .unwrap();
        assert!(
            segment.candidates.contains(&preserved.to_owned()),
            "{reading}: {:?}",
            segment.candidates
        );
        let registered: Vec<_> = segment
            .candidates
            .iter()
            .filter(|candidate| candidate.contains(surface))
            .collect();
        assert_eq!(registered.len(), 1, "{reading}: {registered:?}");
        assert_system_candidates_preserved(&dictionary, &user, reading, &result, DEFAULT_LIMIT);
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn registering_a_system_surface_does_not_add_another_normal_candidate() {
    let dictionary = real_dictionary();
    let user = words(&[("しりょう", "資料")]);
    let before = run(
        &dictionary,
        &UserDictionary::default(),
        "しりょう",
        Automatic,
        DEFAULT_LIMIT,
    );
    let after = run(&dictionary, &user, "しりょう", Automatic, DEFAULT_LIMIT);
    assert_eq!(after.segments, before.segments);
    assert_eq!(after.candidates, after.segments[0].candidates);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn registered_words_preserve_system_candidates_across_readings_and_boundaries() {
    let dictionary = real_dictionary();
    let readings = [
        "さとう！",
        "いくたべるへこきょう）",
        "しこへあしたしこーひー",
        "しりょう",
        "しりょうをよむ",
        "わたしはしりょうをよむ",
        "さとうは",
        "さとうとあう",
        "きょうのしりょう",
        "きょうはあしたのしりょうをよむ",
        "こーひーをのむ",
        "はしでさかなをたべます",
        "このほんをよむ",
        "このあと",
        "ゆめをみる",
        "すきなひと",
        "にゅうりょくできる",
        "わたしはかりおぺをつかう",
        "きょうはかりおぺでかく",
        "さとうとさとうにあう",
        "あしたしりょう！",
        "きょう？あした！",
        "きょうあしたきょう",
        "こきょう",
    ];
    for entries in [
        vec![("さとう", "佐東")],
        vec![("きょう", "橋")],
        vec![("あした", "葦田")],
        vec![("しりょう", "資料")],
        vec![("はし", "波師")],
        vec![("この", "湖野")],
        vec![("かりおぺ", "Calliope")],
        vec![("し", "詩")],
        vec![("こ", "子")],
        vec![("さとう", "佐東"), ("さとう", "佐藤"), ("さとう", "佐東")],
        vec![("きょう", "橋"), ("きょう", "今日"), ("あした", "葦田")],
        vec![("しりょう", "資料"), ("この", "湖野"), ("こーひー", "珈琲")],
    ] {
        let user = words(&entries);
        for (index, reading) in readings.iter().enumerate() {
            let segmentation = match index % 3 {
                0 => Automatic,
                1 => Segmentation::Exact(&[2]),
                _ => Segmentation::ResegmentTail(&[2]),
            };
            let result = run(&dictionary, &user, reading, segmentation, DEFAULT_LIMIT);
            assert_system_candidates_preserved(&dictionary, &user, reading, &result, DEFAULT_LIMIT);
        }
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn every_registered_surface_gets_its_particle_form_in_file_order() {
    let dictionary = real_dictionary();
    let surfaces: Vec<_> = (0..200).map(|index| format!("登録{index}")).collect();
    let user = UserDictionary::new(
        surfaces
            .iter()
            .map(|surface| UserEntry::new("さとう", surface).unwrap()),
    );
    let result = run(&dictionary, &user, "さとうは", Automatic, DEFAULT_LIMIT);
    let forms: Vec<_> = result.segments[0]
        .candidates
        .iter()
        .filter(|candidate| candidate.starts_with("登録"))
        .cloned()
        .collect();
    assert_eq!(
        forms,
        surfaces
            .iter()
            .map(|surface| format!("{surface}は"))
            .collect::<Vec<_>>()
    );
    assert_system_candidates_preserved(&dictionary, &user, "さとうは", &result, DEFAULT_LIMIT);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn registered_forms_survive_matching_system_surfaces_in_either_file_order() {
    let dictionary = real_dictionary();
    let mut missing = Vec::new();
    for (word, surface, suffix) in [
        ("みる", "見る", "が"),
        ("おくる", "送る", "が"),
        ("はやい", "早い", "が"),
        ("とても", "とても", "が"),
        ("し", "し", "も"),
    ] {
        let reading = format!("{word}{suffix}");
        for reversed in [false, true] {
            let mut entries = [(word, surface), (word, "登X")];
            if reversed {
                entries.reverse();
            }
            let user = words(&entries);
            let result = run(
                &dictionary,
                &user,
                &reading,
                Segmentation::Exact(&[]),
                DEFAULT_LIMIT,
            );
            assert_eq!(result.segments.len(), 1);
            for expected in [format!("{surface}{suffix}"), format!("登X{suffix}")] {
                if !result.segments[0].candidates.contains(&expected) {
                    missing.push((reading.clone(), reversed, expected));
                }
            }
            assert_system_candidates_preserved(
                &dictionary,
                &user,
                &reading,
                &result,
                DEFAULT_LIMIT,
            );
        }
    }
    assert!(missing.is_empty(), "登録語の形がない: {missing:?}");
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn registered_forms_include_each_subset_despite_many_normal_variants() {
    let dictionary = real_dictionary();
    let user = words(&[("さとう", "佐東"), ("とうきょう", "東狂")]);
    let reading = "さとうとうきょうのは";
    let result = run(
        &dictionary,
        &user,
        reading,
        Segmentation::Exact(&[]),
        DEFAULT_LIMIT,
    );
    assert_eq!(result.segments.len(), 1);
    for expected in ["佐東東京のは", "佐藤東狂のは", "佐東東狂のは"] {
        assert!(
            result.segments[0].candidates.contains(&expected.to_owned()),
            "{expected}がない: {:?}",
            result.segments[0].candidates
        );
    }
    assert_system_candidates_preserved(&dictionary, &user, reading, &result, DEFAULT_LIMIT);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn thousand_surfaces_repeated_to_two_hundred_characters_bound_segment_candidates() {
    let dictionary = real_dictionary();
    let user = UserDictionary::new(
        (0..1000).map(|index| UserEntry::new("ぬゆ", &format!("登録{index}")).unwrap()),
    );
    let reading = "ぬゆ".repeat(100);
    assert_eq!(reading.chars().count(), 200);
    let result = run(
        &dictionary,
        &user,
        &reading,
        Segmentation::Exact(&[]),
        DEFAULT_LIMIT,
    );
    assert_eq!(result.segments.len(), 1);
    let candidates = &result.segments[0].candidates;
    assert!(candidates.len() <= 1011, "文節候補が{}件", candidates.len());
    assert!(candidates.contains(&"登録0".repeat(100)));
    assert!(candidates.contains(&format!("登録999{}", "登録0".repeat(99))));
    assert_eq!(
        candidates.iter().collect::<HashSet<_>>().len(),
        candidates.len()
    );
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn registered_forms_replace_each_occurrence_and_distinguish_readings_with_the_same_surface() {
    let dictionary = real_dictionary();
    for (reading, entries) in [
        (
            "さとうさとうは",
            vec![("さとう", "登録"), ("さとう", "別表記")],
        ),
        (
            "さとうきょうは",
            vec![
                ("さとう", "登録"),
                ("きょう", "登録"),
                ("さとう", "別表記"),
                ("きょう", "別表記"),
            ],
        ),
    ] {
        let user = words(&entries);
        let result = run(
            &dictionary,
            &user,
            reading,
            Segmentation::Exact(&[]),
            DEFAULT_LIMIT,
        );
        let candidates = &result.segments[0].candidates;
        for expected in ["登録登録は", "別表記登録は", "登録別表記は"] {
            assert!(
                candidates.contains(&expected.to_owned()),
                "{reading}: {candidates:?}"
            );
        }
        assert!(
            !candidates.contains(&"別表記別表記は".to_owned()),
            "{reading}: {candidates:?}"
        );
        assert_system_candidates_preserved(&dictionary, &user, reading, &result, DEFAULT_LIMIT);
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn many_surfaces_for_one_reading_convert_a_long_sentence_within_one_second() {
    let dictionary = real_dictionary();
    let user = UserDictionary::new(
        (0..64).map(|index| UserEntry::new("さとう", &format!("登録{index}")).unwrap()),
    );
    let reading = format!("{}さと", "さとう".repeat(66));
    assert_eq!(reading.chars().count(), 200);
    let start = Instant::now();
    let result = run(&dictionary, &user, &reading, Automatic, DEFAULT_LIMIT);
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(1),
        "変換に{elapsed:?}かかった"
    );
    assert_eq!(result.candidates.len(), DEFAULT_LIMIT);
    assert_whole_path(&result);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn repeated_registered_readings_bound_segment_candidates() {
    let dictionary = real_dictionary();
    let readings = [
        "あい", "いえ", "うみ", "えき", "おか", "かき", "きく", "くに", "こえ", "さけ",
    ];
    let user = UserDictionary::new(readings.iter().flat_map(|reading| {
        (0..50).map(move |index| UserEntry::new(reading, &format!("登録{reading}{index}")).unwrap())
    }));
    let reading = readings.concat().repeat(10);
    assert_eq!(reading.chars().count(), 200);
    let result = run(&dictionary, &user, &reading, Segmentation::Exact(&[]), 100);
    assert_eq!(result.segments.len(), 1);
    assert!(
        result.segments[0].candidates.len() <= 1100,
        "文節候補が{}件",
        result.segments[0].candidates.len()
    );
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn registered_paths_preserve_system_candidates_and_keep_only_the_cheapest_suffix() {
    let dictionary = real_dictionary();
    let surfaces: Vec<_> = std::iter::once("左藤".to_owned())
        .chain((1..50).map(|index| format!("登録{index}")))
        .collect();
    for count in [1, 8, 12, 50] {
        let user = UserDictionary::new(
            surfaces[..count]
                .iter()
                .map(|surface| UserEntry::new("さとう", surface).unwrap()),
        );
        for (reading, suffix, segment_count) in [("さとうは", "は", 1), ("さとうとあう", "と", 2)]
        {
            let request = ConversionRequest::new(reading, Automatic, DEFAULT_LIMIT).unwrap();
            let baseline = convert(&dictionary, &UserDictionary::default(), &request);
            let result = convert(&dictionary, &user, &request);
            assert_eq!(result.segments.len(), segment_count);
            for before in &baseline.segments {
                let after = result
                    .segments
                    .iter()
                    .find(|part| part.reading == before.reading)
                    .unwrap();
                for surface in &before.candidates {
                    assert!(
                        after.candidates.contains(surface),
                        "{count}語、{reading}: {surface}が消えた: {:?}",
                        after.candidates
                    );
                }
                assert_eq!(
                    after.candidates.iter().collect::<HashSet<_>>().len(),
                    after.candidates.len()
                );
            }
            let candidates = &result.segments[0].candidates;
            for surface in &surfaces[..count] {
                assert!(
                    candidates.contains(&format!("{surface}{suffix}")),
                    "{count}語、{reading}: {surface}{suffix}がない: {candidates:?}"
                );
                assert!(!candidates.contains(&format!("{surface}派")));
            }
            assert!(
                result.candidates.len() <= DEFAULT_LIMIT,
                "{count}語、{reading}: 全文候補が{}件",
                result.candidates.len()
            );
            assert_whole_path(&result);
            for limit in [1, 2, 3, 100] {
                let result = run(&dictionary, &user, reading, Automatic, limit);
                assert!(result.candidates.len() <= limit);
                if limit == 1 {
                    assert!(
                        result
                            .segments
                            .iter()
                            .all(|part| part.candidates.len() == 1)
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn long_sentence_with_fourteen_registered_words_keeps_the_whole_candidate_limit() {
    let dictionary = real_dictionary();
    let entries = [
        ("きょう", "京"),
        ("あさ", "阿佐"),
        ("わたし", "和多志"),
        ("ともだち", "友達"),
        ("さとう", "左藤"),
        ("えき", "驛"),
        ("あう", "逢う"),
        ("でんしゃ", "電車"),
        ("のる", "乗る"),
        ("とうきょう", "東京"),
        ("かいしゃ", "會社"),
        ("しごと", "志事"),
        ("よる", "夜"),
        ("いえ", "家"),
    ];
    let reading = "きょうのあさわたしはともだちのさとうとえきであうでんしゃにのるとうきょうのかいしゃでしごとをしてよるはいえにかえるそのあとはほんをよんでゆっくりとねます";
    assert_eq!(reading.chars().count(), 76);
    assert!(entries.iter().all(|&(word, _)| reading.contains(word)));
    let user = words(&entries);
    let result = run(&dictionary, &user, reading, Automatic, DEFAULT_LIMIT);
    assert_eq!(result.candidates.len(), DEFAULT_LIMIT);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn single_character_user_path_preserves_the_top_candidate() {
    let dictionary = real_dictionary();
    let user = UserDictionary::parse("し\t詩\n");
    let request = ConversionRequest::new("はしで", Automatic, DEFAULT_LIMIT).unwrap();
    let baseline = convert(&dictionary, &UserDictionary::default(), &request);
    let result = convert(&dictionary, &user, &request);
    assert_eq!(
        result.segments[0].candidates[0],
        baseline.segments[0].candidates[0]
    );
}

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

fn run(
    dictionary: &Dictionary,
    user: &UserDictionary,
    reading: &str,
    segmentation: Segmentation<'_>,
    limit: usize,
) -> Conversion {
    convert(
        dictionary,
        user,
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
        let result = run(&dictionary, &user, reading, Automatic, DEFAULT_LIMIT);
        assert!(
            expected
                .iter()
                .all(|surface| result.candidates[0].contains(surface)),
            "{reading}: {:?}",
            result.candidates
        );
        assert_whole_path(&result);
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn rare_system_noun_does_not_weaken_registered_words_inside_sentences() {
    let dictionary = real_dictionary();
    let user = words(&[("たからなし", "Q")]);
    let result = run(
        &dictionary,
        &user,
        "わたしはたからなしにあう",
        Automatic,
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
        Automatic,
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
        for segmentation in [Automatic, Segmentation::ResegmentTail(&[])] {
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
                let result = convert(&dictionary, &user, &request);
                assert_eq!(result.segments[0].reading, first_reading);
                assert_eq!(
                    result,
                    convert(&dictionary, &UserDictionary::default(), &request)
                );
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
        Automatic,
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
            assert_whole_path(&result);
        }
    }
    let single = run(&dictionary, &user, "この", Automatic, 2);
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
    let request = ConversionRequest::new("かりおぺ", Automatic, DEFAULT_LIMIT).unwrap();
    assert_eq!(
        convert(&dictionary, &invalid, &request),
        convert(&dictionary, &UserDictionary::default(), &request)
    );
}

fn words(entries: &[(&str, &str)]) -> UserDictionary {
    UserDictionary::new(entries.iter().map(|&(reading, surface)| {
        calliope_dict::user_dict::UserEntry::new(reading, surface).unwrap()
    }))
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
                    let request = ConversionRequest::new(sentence, Automatic, limit).unwrap();
                    let before = convert(&dictionary, &UserDictionary::default(), &request);
                    let after = convert(&dictionary, &user, &request);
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
                let single = run(&dictionary, &user, reading, Automatic, limit);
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
    let request =
        ConversionRequest::new("はしでさかなをたべます", Automatic, DEFAULT_LIMIT).unwrap();
    let before = convert(&dictionary, &UserDictionary::default(), &request);
    let after = convert(&dictionary, &user, &request);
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
            let result = run(&dictionary, &user, &sentence, Automatic, DEFAULT_LIMIT);
            if !result.candidates[0].contains(surface) {
                misses.push((sentence, surface, result.candidates[0].clone()));
            }
        }
    }
    assert!(misses.is_empty(), "登録表記を含まない候補: {misses:#?}");
}

mod common;

use calliope_convert::Segmentation::Automatic;
use calliope_convert::{
    Conversion, ConversionRequest, MAX_READING_SCALARS, Segmentation, best_cost, convert,
    convert_with,
};
use calliope_convert::{LearnSegment, Learning, convert_with_learning, segment_words};
use calliope_dict::Dictionary;
use calliope_dict::user_dict::UserDictionary;
use common::{assertions::assert_whole_path, real_dictionary};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

fn learned_segment(reading: &str, surface: &str, changed: bool) -> LearnSegment {
    LearnSegment {
        reading: reading.into(),
        surface: surface.into(),
        changed,
    }
}

#[test]
fn whole_learning_ignores_unselected_surface_changes_only_for_the_same_segmentation() {
    let dict = dictionary(
        "はし\t1\t1\t0\t橋\nを\t5\t5\t0\tを\nすこし\t3\t3\t0\t少し\nだけ\t5\t5\t0\tだけ\nみる\t3\t3\t0\t見る\n",
        &[],
    );
    let user = UserDictionary::default();
    let reading = "はしをすこしだけみる";
    for (segments, expected_change) in [
        (
            vec![
                learned_segment("はしを", "はしを", false),
                learned_segment("すこしだけみる", "少しだけ見る", false),
            ],
            false,
        ),
        (
            vec![
                learned_segment("はしを", "はしを", true),
                learned_segment("すこしだけみる", "少しだけ見る", false),
            ],
            true,
        ),
        (
            vec![
                learned_segment("はしを", "はしを", false),
                learned_segment("すこしだけみる", "少しだけ見る", true),
            ],
            true,
        ),
        (
            vec![
                learned_segment("はしを", "はしを", false),
                learned_segment("すこしだけ", "少しだけ", false),
                learned_segment("みる", "見る", false),
            ],
            true,
        ),
    ] {
        let mut learning = Learning::default();
        for now in [10, 11] {
            learning.learn(
                &dict,
                &user,
                reading,
                &[
                    learned_segment("はしを", "橋を", true),
                    learned_segment("すこしだけみる", "少しだけ見る", false),
                ],
                now,
            );
        }
        let saved = learning.whole[reading].clone();
        let words = learning.words.clone();
        assert_eq!(
            learning.learn(&dict, &user, reading, &segments, 20),
            expected_change
        );
        if expected_change {
            let entry = &learning.whole[reading];
            assert_eq!(entry.surface, "はしを少しだけ見る");
            assert_eq!(entry.count, 1);
            assert_eq!(entry.last_selected, 20);
            assert_eq!(
                entry.segments,
                segments
                    .iter()
                    .map(|segment| (segment.reading.clone(), segment.surface.clone()))
                    .collect::<Vec<_>>()
            );
        } else {
            assert_eq!(learning.whole[reading], saved);
            assert_eq!(learning.words, words);
        }
    }
}

#[test]
fn forced_segmentation_restores_whole_learning_only_for_matching_readings() {
    let dict = dictionary(
        "あ\t3\t3\t0\tA\nい\t3\t3\t0\tB\nあい\t1\t1\t10\tY\nあい\t1\t1\t1000\tX\n",
        &[],
    );
    let user = UserDictionary::default();
    let automatic = convert(
        &dict,
        &user,
        &ConversionRequest::new("あい", Automatic, 10).unwrap(),
    );
    assert_eq!(
        automatic
            .segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .collect::<Vec<_>>(),
        ["あ", "い"]
    );
    let mut learning = Learning::default();
    learning.learn(
        &dict,
        &user,
        "あい",
        &[learned_segment("あい", "X", true)],
        1,
    );
    for limit in [1, 2, 10] {
        for segmentation in [
            Segmentation::Exact(&[]),
            Segmentation::Exact(&[1]),
            Segmentation::ResegmentTail(&[]),
            Segmentation::ResegmentTail(&[1]),
        ] {
            let request = ConversionRequest::new("あい", segmentation, limit).unwrap();
            for prefer_joined in [false, true] {
                let mut before_scores = None;
                let before = convert_with(&dict, &user, &request, |candidates| {
                    before_scores =
                        Some(candidates.iter().map(|s| s.to_string()).collect::<Vec<_>>());
                    prefer_joined
                        .then(|| candidates.iter().position(|&s| s == "Y"))
                        .flatten()
                });
                let scores = |candidates: &[&str]| {
                    prefer_joined.then(|| {
                        candidates
                            .iter()
                            .map(|&s| match s {
                                "Y" => 100.0,
                                "X" => -100.0,
                                _ => 0.0,
                            })
                            .collect()
                    })
                };
                let mut after_scores = None;
                let after = convert_with_learning(
                    &dict,
                    &user,
                    &request,
                    Some(&learning),
                    "",
                    |candidates| {
                        after_scores =
                            Some(candidates.iter().map(|s| s.to_string()).collect::<Vec<_>>());
                        scores(candidates)
                    },
                );
                assert_eq!(after_scores, before_scores);
                if before
                    .segments
                    .iter()
                    .map(|segment| segment.reading.as_str())
                    .eq(["あい"])
                {
                    assert_eq!(after.candidates[0], "X");
                    assert_eq!(after.segments.len(), 1);
                    assert_eq!(after.segments[0].reading, "あい");
                    assert_eq!(after.segments[0].candidates[0], "X");
                    if limit > 1 {
                        assert!(
                            before.segments[0]
                                .candidates
                                .iter()
                                .all(|surface| after.segments[0].candidates.contains(surface))
                        );
                    }
                } else {
                    assert_eq!(after, before);
                }
                if limit == 1 {
                    assert_eq!(after.candidates.len(), 1);
                    assert!(
                        after
                            .segments
                            .iter()
                            .all(|segment| segment.candidates.len() == 1)
                    );
                }
                assert_eq!(
                    convert_with_learning(&dict, &user, &request, None, "", scores),
                    before
                );
            }
        }
    }
}

#[test]
fn resegmented_tail_restores_every_saved_segment_without_changing_its_boundaries() {
    let dict = dictionary(
        "あ\t3\t3\t0\tA\nい\t3\t3\t0\tB\nう\t3\t3\t0\tC\nえ\t3\t3\t0\tD\n",
        &[],
    );
    let user = UserDictionary::default();
    let mut learning = Learning::default();
    learning.learn(
        &dict,
        &user,
        "あいうえ",
        &[
            learned_segment("あい", "X", false),
            learned_segment("う", "U", false),
            learned_segment("え", "V", false),
        ],
        1,
    );
    for limit in [1, 2] {
        let request =
            ConversionRequest::new("あいうえ", Segmentation::ResegmentTail(&[2]), limit).unwrap();
        let before = convert(&dict, &user, &request);
        let after =
            convert_with_learning(&dict, &user, &request, Some(&learning), "", |candidates| {
                assert!(!candidates.contains(&"XUV"));
                None
            });
        assert_eq!(after.candidates[0], "XUV");
        assert_eq!(
            after
                .segments
                .iter()
                .map(|segment| segment.reading.as_str())
                .collect::<Vec<_>>(),
            ["あい", "う", "え"]
        );
        assert_eq!(
            after
                .segments
                .iter()
                .map(|segment| segment.candidates[0].as_str())
                .collect::<Vec<_>>(),
            ["X", "U", "V"]
        );
        for (before, after) in before.segments.iter().zip(&after.segments) {
            if limit == 1 {
                assert_eq!(after.candidates.len(), 1);
            } else {
                assert!(
                    before
                        .candidates
                        .iter()
                        .all(|surface| after.candidates.contains(surface))
                );
            }
        }
        let different =
            ConversionRequest::new("あいうえ", Segmentation::ResegmentTail(&[1]), limit).unwrap();
        assert_eq!(
            convert_with_learning(&dict, &user, &different, Some(&learning), "", |_| None),
            convert(&dict, &user, &different)
        );
    }
}

#[test]
fn forced_whole_learning_respects_full_and_partial_user_dictionary_words() {
    use calliope_dict::user_dict::UserEntry;
    let dict = dictionary("あ\t3\t3\t20000\tA\nい\t5\t5\t0\tB\n", &[]);
    for full in [false, true] {
        let user =
            UserDictionary::new(
                [UserEntry::new(if full { "あい" } else { "あ" }, "登録").unwrap()],
            );
        let mut learning = Learning::default();
        learning.learn(
            &dict,
            &user,
            "あい",
            &[learned_segment("あい", "X", false)],
            1,
        );
        for segmentation in [Segmentation::Exact(&[]), Segmentation::ResegmentTail(&[])] {
            let request = ConversionRequest::new("あい", segmentation, 10).unwrap();
            let before = convert(&dict, &user, &request);
            assert!(before.candidates[0].contains("登録"));
            assert_eq!(
                convert_with_learning(&dict, &user, &request, Some(&learning), "", |_| None),
                before
            );
        }
        if full {
            learning.learn(
                &dict,
                &user,
                "あい",
                &[
                    learned_segment("あ", "X", false),
                    learned_segment("い", "Z", false),
                ],
                2,
            );
            for segmentation in [Segmentation::Exact(&[1]), Segmentation::ResegmentTail(&[1])] {
                let request = ConversionRequest::new("あい", segmentation, 10).unwrap();
                assert_eq!(
                    convert_with_learning(&dict, &user, &request, Some(&learning), "", |_| None),
                    convert(&dict, &user, &request)
                );
            }
        }
    }
}

#[test]
fn one_word_learned_once_is_promoted_without_context_despite_a_larger_score_gap() {
    let dict = dictionary("せいかく\t1\t1\t0\t正確\nせいかく\t1\t1\t100\t精確\n", &[]);
    let user = UserDictionary::default();
    let request = ConversionRequest::new("せいかく", Automatic, 2).unwrap();
    assert_eq!(convert(&dict, &user, &request).candidates, ["正確", "精確"]);
    let mut learning = Learning::default();
    learning.learn(
        &dict,
        &user,
        "せいかく",
        &[learned_segment("せいかく", "精確", true)],
        1,
    );
    assert_eq!(learning.whole["せいかく"].count, 1);
    assert_eq!(learning.words["せいかく"].surface, "精確");
    for gap in [5.0, 100.0] {
        for (context, expected) in [("", "精確"), ("文脈", "正確")] {
            let result = convert_with_learning(
                &dict,
                &user,
                &request,
                Some(&learning),
                context,
                |candidates| {
                    assert_eq!(candidates, ["正確", "精確"]);
                    Some(vec![0.0, -gap])
                },
            );
            assert_eq!(result.candidates[0], expected);
            assert_eq!(result.segments[0].candidates[0], expected);
        }
    }
}

#[test]
fn whole_learning_takes_precedence_over_an_isolated_multi_word_candidate() {
    let dict = dictionary("あ\t1\t1\t0\tA\nい\t1\t1\t0\tB\n", &[]);
    let user = UserDictionary::default();
    let mut learning = Learning::default();
    learning.learn(
        &dict,
        &user,
        "あい",
        &[learned_segment("あい", "AB", true)],
        1,
    );
    for now in 2..=4 {
        learning.learn(
            &dict,
            &user,
            "あい",
            &[learned_segment("あい", "Aい", true)],
            now,
        );
    }
    assert_eq!(learning.whole["あい"].count, 3);
    assert_eq!(learning.words["あ"].surface, "A");
    assert_eq!(learning.words["い"].surface, "B");
    let request = ConversionRequest::new("あい", Automatic, 10).unwrap();
    let result = convert_with_learning(&dict, &user, &request, Some(&learning), "", |candidates| {
        Some(vec![0.0; candidates.len()])
    });
    assert_eq!(result.candidates[0], "Aい");
    assert_eq!(result.segments[0].candidates[0], "Aい");
}

#[test]
fn later_word_learning_does_not_override_a_remembered_whole_reading() {
    let dict = dictionary(
        "とうきょう\t1\t1\t0\t東京\nえき\t1\t1\t0\t駅\nえき\t1\t1\t100\t液\n",
        &[],
    );
    let user = UserDictionary::default();
    let mut learning = Learning::default();
    for now in 1..=3 {
        learning.learn(
            &dict,
            &user,
            "とうきょうえき",
            &[learned_segment("とうきょうえき", "東京駅", true)],
            now,
        );
    }
    learning.learn(
        &dict,
        &user,
        "えき",
        &[learned_segment("えき", "液", true)],
        4,
    );
    learning.learn(
        &dict,
        &user,
        "とうきょう",
        &[learned_segment("とうきょう", "東京", true)],
        5,
    );
    assert_eq!(learning.words["えき"].surface, "液");
    assert_eq!(learning.whole["とうきょうえき"].count, 3);
    let request = ConversionRequest::new("とうきょうえき", Automatic, 10).unwrap();
    let result = convert_with_learning(&dict, &user, &request, Some(&learning), "", |candidates| {
        Some(vec![0.0; candidates.len()])
    });
    assert_eq!(result.candidates[0], "東京駅");
}

#[test]
fn learned_half_width_forms_use_the_original_path_cost() {
    let dict = dictionary("#\t6\t6\t0\t#\n", &[]);
    let user = UserDictionary::default();
    let mut learning = Learning::default();
    learning.learn(&dict, &user, "#", &[learned_segment("#", "#", true)], 1);
    let request = ConversionRequest::new("#", Automatic, 1).unwrap();
    let result = convert_with_learning(&dict, &user, &request, Some(&learning), "文脈", |_| None);
    assert_eq!(result.candidates[0], "#");
    assert_eq!(result.segments[0].candidates[0], "#");
    assert_eq!(result.candidates.len(), 1);
    assert_eq!(result.segments[0].candidates.len(), 1);
}

#[test]
fn whole_learning_preserves_all_segment_candidates_with_registered_words() {
    use calliope_dict::user_dict::UserEntry;
    use std::collections::BTreeSet;

    let mut words: String = [
        "この", "此の", "個の", "孤の", "呼の", "弧の", "戸の", "粉の", "子の", "小の",
    ]
    .iter()
    .enumerate()
    .map(|(index, surface)| format!("この\t3\t3\t{}\t{surface}\n", index * 100))
    .collect();
    words.push_str("ほん\t1\t1\t0\t本\nほん\t1\t1\t10\t奔\nを\t5\t5\t0\tを\nよむ\t3\t3\t0\t読む\n");
    let dict = dictionary(&words, &[]);
    let user = UserDictionary::new(
        ["湖野", "古野", "木野"].map(|surface| UserEntry::new("この", surface).unwrap()),
    );
    for limit in [2, 10] {
        let request = ConversionRequest::new("このほんをよむ", Automatic, limit).unwrap();
        let before = convert(&dict, &user, &request);
        assert_eq!(
            before
                .segments
                .iter()
                .map(|segment| segment.reading.as_str())
                .collect::<Vec<_>>(),
            ["この", "ほんを", "よむ"]
        );
        assert_eq!(before.segments[0].candidates.len(), limit + 3);
        let selected = &before.segments[1].candidates[1];
        let segments: Vec<_> = before
            .segments
            .iter()
            .enumerate()
            .map(|(index, segment)| {
                learned_segment(
                    &segment.reading,
                    if index == 1 {
                        selected
                    } else {
                        &segment.candidates[0]
                    },
                    index == 1,
                )
            })
            .collect();
        let mut learning = Learning::default();
        learning.learn(&dict, &user, "このほんをよむ", &segments, 1);
        let surface = &learning.whole["このほんをよむ"].surface;
        let after = convert_with_learning(
            &dict,
            &user,
            &request,
            Some(&learning),
            "文脈",
            |candidates| {
                assert!(candidates.contains(&surface.as_str()));
                Some(vec![0.0; candidates.len()])
            },
        );
        assert_eq!(&after.candidates[0], surface);
        assert_eq!(&after.segments[1].candidates[0], selected);
        assert_eq!(after.segments.len(), before.segments.len());
        for (before, after) in before.segments.iter().zip(&after.segments) {
            assert_eq!(after.reading, before.reading);
            assert_eq!(
                after.candidates.iter().collect::<BTreeSet<_>>(),
                before.candidates.iter().collect::<BTreeSet<_>>()
            );
        }
    }
}

#[test]
fn changed_segment_discards_a_stale_whole_word_even_without_a_new_single_word() {
    let dict = dictionary(
        "はし\t1\t1\t0\t橋\nは\t1\t1\t100\t葉\nし\t1\t1\t100\t市\n",
        &[],
    );
    let user = UserDictionary::default();
    let request = ConversionRequest::new("はし", Automatic, 10).unwrap();
    for surface in ["はし", "葉市", "辞書にない表記"] {
        let mut learning = Learning::default();
        learning.learn(
            &dict,
            &user,
            "はし",
            &[learned_segment("はし", "橋", true)],
            1,
        );
        learning.learn(
            &dict,
            &user,
            "はし",
            &[learned_segment("はし", surface, true)],
            2,
        );
        assert_eq!(learning.whole["はし"].surface, surface);
        let result =
            convert_with_learning(&dict, &user, &request, Some(&learning), "", |candidates| {
                Some(vec![0.0; candidates.len()])
            });
        assert_eq!(result.candidates[0], surface);
        assert!(!learning.words.contains_key("はし"));
    }
}

#[test]
fn disabled_learning_matches_convert_with_including_candidates_sent_to_the_scorer() {
    use calliope_dict::user_dict::UserEntry;
    let dict = dictionary(
        "あい\t1\t1\t0\t愛\nあ\t3\t3\t10\t亜\nい\t3\t3\t10\t居\n",
        &[],
    );
    let users = [
        UserDictionary::default(),
        UserDictionary::new([UserEntry::new("あい", "登録").unwrap()]),
        UserDictionary::new([UserEntry::new("あ", "登録").unwrap()]),
    ];
    for user in &users {
        for limit in [1, 2, 10] {
            for segmentation in [
                Automatic,
                Segmentation::Exact(&[]),
                Segmentation::Exact(&[1]),
                Segmentation::ResegmentTail(&[1]),
            ] {
                let request = ConversionRequest::new("あい", segmentation, limit).unwrap();
                for available in [false, true] {
                    let mut old_candidates = None;
                    let old = convert_with(&dict, user, &request, |candidates| {
                        old_candidates =
                            Some(candidates.iter().map(|s| s.to_string()).collect::<Vec<_>>());
                        available.then_some(candidates.len() - 1)
                    });
                    let mut new_candidates = None;
                    let new =
                        convert_with_learning(&dict, user, &request, None, "", |candidates| {
                            new_candidates =
                                Some(candidates.iter().map(|s| s.to_string()).collect::<Vec<_>>());
                            available
                                .then(|| (0..candidates.len()).map(|index| index as f64).collect())
                        });
                    assert_eq!(new, old);
                    assert_eq!(new_candidates, old_candidates);
                }
            }
        }
    }
}

#[test]
fn each_remembered_word_adds_a_bonus_and_saved_cuts_apply_to_dictionary_first() {
    let dict = dictionary(
        "はし\t1\t1\t0\t橋\nはし\t1\t1\t100\t箸\nかう\t3\t3\t0\t買う\nかう\t3\t3\t100\t飼う\n",
        &[],
    );
    let user = UserDictionary::default();
    let mut learning = Learning::default();
    learning.learn(
        &dict,
        &user,
        "はしかう",
        &[
            learned_segment("はし", "箸", true),
            learned_segment("かう", "飼う", true),
        ],
        1,
    );
    learning.whole.clear();
    let request = ConversionRequest::new("はしかう", Automatic, 4).unwrap();
    for (gap, expected) in [(0.9, "箸飼う"), (1.1, "橋買う")] {
        let result = convert_with_learning(
            &dict,
            &user,
            &request,
            Some(&learning),
            "文脈",
            |candidates| {
                Some(
                    candidates
                        .iter()
                        .map(|&s| match s {
                            "橋買う" => 0.0,
                            "箸飼う" => -gap,
                            _ => -10.0,
                        })
                        .collect(),
                )
            },
        );
        assert_eq!(result.candidates[0], expected);
    }
    learning.learn(
        &dict,
        &user,
        "はしかう",
        &[learned_segment("はしかう", "橋買う", false)],
        2,
    );
    let result = convert_with_learning(&dict, &user, &request, Some(&learning), "文脈", |_| None);
    assert_eq!(result.segments.len(), 1);
    assert_eq!(result.segments[0].candidates[0], "橋買う");
}

#[test]
fn learning_remembers_only_changed_segment_words_and_replaces_the_same_reading() {
    let dict = dictionary(
        "はし\t1\t1\t0\t橋\nはし\t1\t1\t100\t箸\nを\t5\t5\t0\tを\nかう\t3\t3\t0\t買う\n",
        &[],
    );
    let user = UserDictionary::default();
    let mut learning = Learning::default();
    let segments = [
        learned_segment("はしを", "箸を", true),
        learned_segment("かう", "買う", false),
    ];
    learning.learn(&dict, &user, "はしをかう", &segments, 10);
    assert_eq!(learning.whole["はしをかう"].surface, "箸を買う");
    assert_eq!(
        learning.whole["はしをかう"].segments,
        [
            ("はしを".into(), "箸を".into()),
            ("かう".into(), "買う".into())
        ]
    );
    assert_eq!(learning.words.len(), 1);
    assert_eq!(learning.words["はし"].surface, "箸");
    for now in 11..15 {
        learning.learn(&dict, &user, "はしをかう", &segments, now);
    }
    assert_eq!(learning.whole["はしをかう"].count, 3);
    assert_eq!(learning.whole["はしをかう"].last_selected, 14);
    learning.learn(
        &dict,
        &user,
        "はしをかう",
        &[learned_segment("はしをかう", "橋を買う", true)],
        20,
    );
    assert_eq!(learning.whole["はしをかう"].surface, "橋を買う");
    assert_eq!(learning.whole["はしをかう"].count, 1);
    assert_eq!(learning.words["はし"].surface, "橋");
    assert!(segment_words(&dict, &user, "はしを", "存在しない表記").is_empty());
    assert!(learning.forget(&dict, &user, "はしをかう", "はしを", "橋を"));
    assert!(learning.whole.is_empty());
    assert_eq!(learning.words.len(), 1);
    assert_eq!(learning.words["かう"].surface, "買う");
    assert!(!learning.forget(&dict, &user, "はしをかう", "はしを", "橋を"));
}

#[test]
fn whole_learning_adds_scores_and_restores_saved_boundaries_even_outside_limit() {
    let dict = dictionary(
        "あい\t1\t1\t0\t愛\nあ\t3\t3\t100\t亜\nい\t3\t3\t100\t居\n",
        &[],
    );
    let user = UserDictionary::default();
    let mut learning = Learning::default();
    learning.learn(
        &dict,
        &user,
        "あい",
        &[
            learned_segment("あ", "亜", false),
            learned_segment("い", "居", false),
        ],
        1,
    );
    let request = ConversionRequest::new("あい", Automatic, 1).unwrap();
    for (gap, expected) in [(3.0, "亜居"), (5.0, "愛")] {
        let result = convert_with_learning(
            &dict,
            &user,
            &request,
            Some(&learning),
            "文脈",
            |candidates| {
                assert_eq!(candidates, ["愛", "亜居"]);
                Some(vec![0.0, -gap])
            },
        );
        assert_eq!(result.candidates[0], expected);
        if expected == "亜居" {
            assert_eq!(
                result
                    .segments
                    .iter()
                    .map(|s| s.reading.as_str())
                    .collect::<Vec<_>>(),
                ["あ", "い"]
            );
            assert_eq!(
                result
                    .segments
                    .iter()
                    .map(|s| s.candidates[0].as_str())
                    .collect::<Vec<_>>(),
                ["亜", "居"]
            );
        }
    }
    learning.learn(
        &dict,
        &user,
        "あい",
        &[
            learned_segment("あ", "亜", false),
            learned_segment("い", "居", false),
        ],
        2,
    );
    assert_eq!(
        convert_with_learning(&dict, &user, &request, Some(&learning), "文脈", |_| Some(
            vec![0.0, -7.0]
        ))
        .candidates[0],
        "亜居"
    );
    assert_eq!(
        convert_with_learning(&dict, &user, &request, None, "文脈", |c| {
            assert_eq!(c, ["愛"]);
            None
        })
        .candidates[0],
        "愛"
    );
}

#[test]
fn fallback_converts_bonus_to_dictionary_cost_and_does_not_always_promote_learning() {
    let dict = dictionary(
        "あい\t1\t1\t0\t愛\nあい\t1\t1\t1900\t藍\nあい\t1\t1\t2500\t相\n",
        &[],
    );
    let user = UserDictionary::default();
    let request = ConversionRequest::new("あい", Automatic, 3).unwrap();
    for (surface, expected) in [("藍", "藍"), ("相", "愛")] {
        let mut learning = Learning::default();
        learning.learn(
            &dict,
            &user,
            "あい",
            &[learned_segment("あい", surface, false)],
            1,
        );
        assert_eq!(
            convert_with_learning(&dict, &user, &request, Some(&learning), "文脈", |_| None)
                .candidates[0],
            expected
        );
    }
}

#[test]
fn word_bonus_is_small_but_an_isolated_remembered_word_overrides_scores() {
    let dict = dictionary(
        "はし\t1\t1\t0\t橋\nはし\t1\t1\t100\t箸\nを\t5\t5\t0\tを\n",
        &[],
    );
    let user = UserDictionary::default();
    let mut learning = Learning::default();
    learning.learn(
        &dict,
        &user,
        "はしを",
        &[learned_segment("はしを", "箸を", true)],
        1,
    );
    learning.whole.clear();
    let request = ConversionRequest::new("はし", Automatic, 2).unwrap();
    for (context, gap, expected) in [("文脈", 0.4, "箸"), ("文脈", 0.6, "橋"), ("", 100.0, "箸")]
    {
        let result =
            convert_with_learning(&dict, &user, &request, Some(&learning), context, |_| {
                Some(vec![0.0, -gap])
            });
        assert_eq!(result.candidates[0], expected);
        assert_eq!(result.segments[0].candidates[0], expected);
    }
    assert_eq!(
        convert_with_learning(&dict, &user, &request, Some(&learning), "文脈", |_| None).candidates
            [0],
        "箸"
    );
    let phrase = ConversionRequest::new("はしを", Automatic, 2).unwrap();
    assert_eq!(
        convert_with_learning(&dict, &user, &phrase, Some(&learning), "", |_| Some(vec![
            0.0, -100.0
        ]))
        .candidates[0],
        "橋を"
    );
    for segmentation in [Segmentation::Exact(&[]), Segmentation::ResegmentTail(&[])] {
        let request = ConversionRequest::new("はし", segmentation, 2).unwrap();
        assert_eq!(
            convert_with_learning(&dict, &user, &request, Some(&learning), "", |_| Some(vec![
                0.0, -0.1
            ]))
            .candidates[0],
            "橋"
        );
    }
}

#[test]
fn learning_respects_whole_user_words_and_required_user_nodes() {
    use calliope_dict::user_dict::UserEntry;
    let dict = dictionary(
        "はし\t1\t1\t0\t橋\nはし\t1\t1\t100\t箸\nかう\t3\t3\t0\t買う\nかう\t3\t3\t100\t飼う\n",
        &[],
    );
    let empty = UserDictionary::default();
    let mut learning = Learning::default();
    learning.learn(
        &dict,
        &empty,
        "はしかう",
        &[
            learned_segment("はし", "箸", true),
            learned_segment("かう", "飼う", true),
        ],
        1,
    );
    learning.learn(
        &dict,
        &empty,
        "はし",
        &[learned_segment("はし", "箸", true)],
        2,
    );
    let user = UserDictionary::new([UserEntry::new("はし", "登録").unwrap()]);
    let request = ConversionRequest::new("はし", Automatic, 10).unwrap();
    assert_eq!(
        convert_with_learning(&dict, &user, &request, Some(&learning), "", |_| panic!(
            "登録語全体は採点しない"
        ))
        .candidates[0],
        "登録"
    );
    let request = ConversionRequest::new("はしかう", Automatic, 10).unwrap();
    let result = convert_with_learning(
        &dict,
        &user,
        &request,
        Some(&learning),
        "文脈",
        |candidates| {
            assert!(candidates.iter().all(|s| s.starts_with("登録")));
            Some(
                candidates
                    .iter()
                    .map(|s| if *s == "登録飼う" { -0.4 } else { 0.0 })
                    .collect(),
            )
        },
    );
    assert_eq!(result.candidates[0], "登録飼う");
}

fn dictionary(words: &str, costs: &[(usize, usize, i16)]) -> Dictionary {
    dictionary_with_emoji(words, costs, "")
}

fn dictionary_with_emoji(words: &str, costs: &[(usize, usize, i16)], emoji: &str) -> Dictionary {
    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "calliope-convert-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).unwrap();
    for index in 0..10 {
        fs::write(dir.join(format!("dictionary{index:02}.txt")), "").unwrap();
    }
    fs::write(dir.join("dictionary00.txt"), words).unwrap();
    fs::write(dir.join("emoji_data.tsv"), emoji).unwrap();
    fs::write(
        dir.join("id.def"),
        concat!(
            "0 BOS/EOS,*,*,*,*,*,*\n",
            "1 名詞,一般,*,*,*,*,*\n",
            "2 名詞,固有名詞,*,*,*,*,*\n",
            "3 動詞,自立,*,*,*,*,*\n",
            "4 接頭詞,名詞接続,*,*,*,*,*\n",
            "5 助詞,格助詞,*,*,*,*,*\n",
            "6 記号,一般,*,*,*,*,*\n",
            "7 名詞,サ変接続,*,*,*,*,*\n",
            "8 動詞,自立,*,*,サ変・スル,基本形,*\n",
            "9 名詞,接尾,サ変接続,*,*,*,化\n",
        ),
    )
    .unwrap();
    let mut matrix = [0_i16; 100];
    for &(rid, lid, cost) in costs {
        matrix[rid * 10 + lid] = cost;
    }
    fs::write(
        dir.join("connection_single_column.txt"),
        format!(
            "10\n{}",
            matrix
                .iter()
                .map(|cost| format!("{cost}\n"))
                .collect::<String>()
        ),
    )
    .unwrap();
    let output = dir.join("test.dict");
    calliope_dict::build(&dir, &output).unwrap();
    let dict = Dictionary::load(output).unwrap();
    fs::remove_dir_all(dir).unwrap();
    dict
}

fn run(dict: &Dictionary, reading: &str, boundaries: Option<&[usize]>, limit: usize) -> Conversion {
    convert(
        dict,
        &UserDictionary::default(),
        &ConversionRequest::new(
            reading,
            boundaries.map_or(Automatic, Segmentation::Exact),
            limit,
        )
        .unwrap(),
    )
}

#[test]
fn best_cost_includes_word_connections_bos_eos_and_user_nodes() {
    let dict = dictionary(
        "あ\t1\t2\t100\t亜\nい\t3\t1\t200\t伊\nあい\t1\t1\t500\t愛\n",
        &[(0, 1, 10), (2, 3, -40), (1, 0, 20)],
    );
    let empty = UserDictionary::default();
    let best = best_cost(&dict, &empty, "あい").unwrap();
    assert_eq!(best.cost, 290);
    assert!(!best.uses_user);
    assert_eq!(best_cost(&dict, &empty, "う").unwrap().cost, 1_000_030);
    let best = best_cost(&dict, &empty, "").unwrap();
    assert_eq!(best.cost, 0);
    assert!(!best.uses_user);
    assert!(best_cost(&dict, &empty, &"あ".repeat(201)).is_err());
    let user =
        UserDictionary::new([calliope_dict::user_dict::UserEntry::new("あい", "私語").unwrap()]);
    let best = best_cost(&dict, &user, "あい").unwrap();
    assert_eq!(best.cost, 30);
    assert!(best.uses_user);
}

#[test]
fn best_cost_uses_the_same_tied_path_as_conversion() {
    let user =
        UserDictionary::new([calliope_dict::user_dict::UserEntry::new("あい", "登録語").unwrap()]);
    for (words, expected, uses_user) in [
        (
            "あいうえ\t1\t1\t9000\t通常\nうえ\t1\t1\t1180\t末尾\n",
            "通常",
            false,
        ),
        (
            "あいう\t1\t1\t9000\t通常\nうえ\t1\t1\t1180\t末尾\nえ\t1\t1\t0\t尾\n",
            "登録語末尾",
            true,
        ),
    ] {
        let dictionary = dictionary(words, &[]);
        let conversion = convert(
            &dictionary,
            &user,
            &ConversionRequest::new("あいうえ", Automatic, 10).unwrap(),
        );
        assert_eq!(conversion.candidates[0], expected);
        let best = best_cost(&dictionary, &user, "あいうえ").unwrap();
        assert_eq!(best.cost, 9000);
        assert_eq!(best.uses_user, uses_user);
    }
}

#[test]
fn chosen_path_controls_segmentation_and_first_candidates() {
    let dict = dictionary(
        "あい\t1\t1\t0\t愛\nあい\t1\t1\t30\t藍\nあ\t3\t3\t10\t亜\nい\t3\t3\t10\t居\n",
        &[],
    );
    let user = UserDictionary::default();
    let request = ConversionRequest::new("あい", Automatic, 10).unwrap();
    let baseline = convert(&dict, &user, &request);
    assert_eq!(baseline.segments.len(), 1);
    let chosen = convert_with(&dict, &user, &request, |candidates| {
        assert_eq!(&candidates[..3], ["愛", "亜居", "藍"]);
        candidates.iter().position(|&candidate| candidate == "亜居")
    });
    assert_eq!(
        chosen
            .segments
            .iter()
            .map(|s| s.reading.as_str())
            .collect::<Vec<_>>(),
        ["あ", "い"]
    );
    assert_eq!(
        chosen
            .segments
            .iter()
            .map(|s| s.candidates[0].as_str())
            .collect::<Vec<_>>(),
        ["亜", "居"]
    );
    assert_whole_path(&chosen);
    assert_eq!(
        chosen.candidates,
        std::iter::once("亜居".to_owned())
            .chain(baseline.candidates.into_iter().filter(|s| s != "亜居"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn chosen_segment_outside_the_local_limit_keeps_the_reading_fallback() {
    let dict = dictionary(
        "あ\t1\t1\t10\t甲\nあ\t2\t2\t0\t乙\nあ\t7\t7\t20\t丙\nい\t3\t3\t0\t伊\n",
        &[(1, 3, -100), (7, 3, -70)],
    );
    let request = ConversionRequest::new("あい", Automatic, 2).unwrap();
    let result = convert_with(&dict, &UserDictionary::default(), &request, |candidates| {
        assert_eq!(candidates, ["甲伊", "丙伊"]);
        Some(1)
    });
    assert_eq!(result.segments[0].candidates, ["丙", "甲", "あ"]);
    assert_eq!(result.candidates, ["丙伊", "甲伊"]);
    assert_whole_path(&result);
}

#[test]
fn choosing_moves_only_the_first_surface_and_preserves_the_rest_in_order() {
    let dict = dictionary(
        "あ\t3\t3\t0\t亜\nあ\t3\t3\t1\t阿\nあ\t3\t3\t2\t唖\nい\t3\t3\t0\t伊\nい\t3\t3\t1\t井\n",
        &[],
    );
    let request = ConversionRequest::new("あい", Automatic, 10).unwrap();
    let user = UserDictionary::default();
    let baseline = convert(&dict, &user, &request);
    let chosen = convert_with(&dict, &user, &request, |candidates| {
        candidates.iter().position(|&s| s == "唖井")
    });
    for (before, after, selected) in baseline
        .segments
        .iter()
        .zip(&chosen.segments)
        .map(|(before, after)| (before, after, after.candidates[0].as_str()))
    {
        assert_eq!(after.reading, before.reading);
        assert_eq!(
            after.candidates.iter().skip(1).collect::<Vec<_>>(),
            before
                .candidates
                .iter()
                .filter(|s| s.as_str() != selected)
                .collect::<Vec<_>>()
        );
    }
    assert_eq!(chosen.candidates[0], "唖井");
    assert_eq!(
        chosen.candidates.iter().skip(1).collect::<Vec<_>>(),
        baseline
            .candidates
            .iter()
            .filter(|s| s.as_str() != "唖井")
            .collect::<Vec<_>>()
    );
    assert_whole_path(&chosen);
}

#[test]
fn chosen_user_path_preserves_exact_segment_candidates() {
    let dict = dictionary(
        "あい\t1\t1\t1000\t愛\nう\t5\t5\t0\t宇\nう\t5\t5\t1000\t羽\n",
        &[],
    );
    let user = UserDictionary::parse("あい\t登録甲\nあい\t登録乙\n");
    let request = ConversionRequest::new("あいう", Automatic, 10).unwrap();
    let result = convert_with(&dict, &user, &request, |candidates| {
        candidates.iter().position(|&s| s == "登録甲羽")
    });
    assert_eq!(result.segments.len(), 1);
    assert_eq!(result.segments[0].candidates[0], "登録甲羽");
    assert_eq!(
        result.segments[0].candidates,
        [
            "登録甲羽",
            "登録甲宇",
            "登録乙宇",
            "愛宇",
            "愛羽",
            "愛う",
            "あい宇",
            "あい羽",
            "あいう"
        ]
    );
    assert_whole_path(&result);
}

#[test]
fn chosen_paths_preserve_first_candidates_uniqueness_limits_and_readings() {
    use calliope_dict::user_dict::UserEntry;
    let dict = dictionary(
        "あい\t1\t1\t1000\t愛\nあい\t1\t1\t1100\t藍\nえお\t1\t1\t1000\t絵尾\nう\t3\t3\t0\t宇\nう\t3\t3\t1000\t羽\n!\t6\t6\t0\t!\n%\t6\t6\t0\t%\n",
        &[],
    );
    for entries in [
        vec![],
        vec![("あい", "登録甲"), ("あい", "登録乙")],
        vec![("あい", "登録甲"), ("えお", "登録乙")],
        vec![("あいえおう", "登録全文")],
    ] {
        let user = UserDictionary::new(
            entries
                .iter()
                .map(|&(reading, surface)| UserEntry::new(reading, surface).unwrap()),
        );
        for segmentation in [
            Automatic,
            Segmentation::Exact(&[]),
            Segmentation::Exact(&[2]),
            Segmentation::ResegmentTail(&[2]),
        ] {
            for limit in [1, 2, 3, 10] {
                for reading in [
                    "あいう",
                    "あいえお",
                    "あいえおう",
                    "あいう!",
                    "あいえお%",
                    "あいえおう！",
                    "あいえおう!%",
                ] {
                    check_all_choices(&dict, &user, reading, segmentation, limit);
                }
            }
        }
    }
}

#[test]
fn chosen_segment_keeps_the_exact_candidates_with_or_without_user_nodes() {
    let dict = dictionary(
        "あ\t1\t1\t10\t甲\nあ\t2\t2\t0\t乙\nあ\t7\t7\t20\t丙\nい\t3\t3\t0\t伊\n",
        &[(1, 3, -100), (7, 3, -70)],
    );
    let limit = 2;
    for user in [
        UserDictionary::default(),
        UserDictionary::parse("あ\t登録語\n"),
    ] {
        for segmentation in [
            Automatic,
            Segmentation::Exact(&[1]),
            Segmentation::ResegmentTail(&[1]),
        ] {
            let request = ConversionRequest::new("あい", segmentation, limit).unwrap();
            let result = convert_with(&dict, &user, &request, |candidates| {
                assert_eq!(candidates, ["甲伊", "丙伊"]);
                Some(1)
            });
            assert_eq!(result.candidates, ["丙伊", "甲伊"]);
            assert_exact_candidates(&dict, &user, &result, limit);
            check_all_choices(&dict, &user, "あい", segmentation, limit);
        }
    }
}

fn assert_exact_candidates(
    dict: &Dictionary,
    user: &UserDictionary,
    result: &Conversion,
    limit: usize,
) {
    assert_whole_path(result);
    let reading = result
        .segments
        .iter()
        .map(|segment| segment.reading.as_str())
        .collect::<String>();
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
    let exact = convert(
        dict,
        user,
        &ConversionRequest::new(&reading, Segmentation::Exact(&boundaries), limit).unwrap(),
    );
    assert_eq!(result.segments.len(), exact.segments.len());
    for (actual, baseline) in result.segments.iter().zip(&exact.segments) {
        assert_eq!(actual.reading, baseline.reading);
        let first = preferred_forms(&actual.candidates[0]);
        let expected: Vec<_> = first
            .iter()
            .chain(
                baseline
                    .candidates
                    .iter()
                    .filter(|candidate| !first.contains(candidate)),
            )
            .cloned()
            .collect();
        assert_eq!(
            actual.candidates, expected,
            "読み={reading}, 文節={}",
            actual.reading
        );
        assert_eq!(actual.emoji, baseline.emoji);
        assert!(actual.candidates.contains(&actual.reading));
    }
}

fn preferred_forms(surface: &str) -> Vec<String> {
    // 総当たりで使う記号は、単文字ノードの！と％に限定する。
    let half_width = surface.replace('！', "!").replace('％', "%");
    let mut forms = vec![surface.to_owned()];
    if half_width != surface {
        forms.push(half_width);
    }
    forms
}

fn check_all_choices(
    dict: &Dictionary,
    user: &UserDictionary,
    reading: &str,
    segmentation: Segmentation<'_>,
    limit: usize,
) {
    let request = ConversionRequest::new(reading, segmentation, limit).unwrap();
    let baseline = convert(dict, user, &request);
    assert_candidate_invariants(&baseline, user, limit);
    let mut submitted = Vec::new();
    assert_eq!(
        convert_with(dict, user, &request, |candidates| {
            submitted = candidates.iter().map(|s| (*s).to_owned()).collect();
            None
        }),
        baseline
    );
    for choice in [Some(0), Some(usize::MAX)] {
        assert_eq!(convert_with(dict, user, &request, |_| choice), baseline);
    }
    for (index, surface) in submitted.iter().enumerate().skip(1) {
        let result = convert_with(dict, user, &request, |_| Some(index));
        let first = preferred_forms(surface);
        let expected: Vec<_> = first
            .iter()
            .chain(
                baseline
                    .candidates
                    .iter()
                    .filter(|candidate| !first.contains(candidate)),
            )
            .cloned()
            .collect();
        assert_eq!(result.candidates, expected);
        assert_candidate_invariants(&result, user, limit + 2);
        assert_exact_candidates(dict, user, &result, limit);
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_preserves_exact_candidates_for_all_choices() {
    let dict = real_dictionary();
    for (reading, user) in [
        ("はし", UserDictionary::default()),
        ("はしをわすれました", UserDictionary::default()),
        ("こうか10%", UserDictionary::default()),
        ("はし!", UserDictionary::default()),
        ("はし！", UserDictionary::default()),
        (
            "かりおぺがいしゃにいく",
            UserDictionary::parse("かりおぺ\tCalliope\n"),
        ),
        (
            "かりおぺがいしゃにいく",
            UserDictionary::parse("かりおぺ\tCalliope\nかりおぺ\tカリオペ\n"),
        ),
        (
            "きょうはかりおぺでかく",
            UserDictionary::parse("きょう\t今日子\nかりおぺ\tCalliope\n"),
        ),
        ("かりおぺ", UserDictionary::parse("かりおぺ\tCalliope\n")),
        (
            "かりおぺがいしゃにいく!",
            UserDictionary::parse("かりおぺ\tCalliope\n"),
        ),
        (
            "かりおぺ10%!",
            UserDictionary::parse("かりおぺ\tCalliope\n"),
        ),
    ] {
        let mut boundaries = vec![1, reading.chars().count() - 1];
        boundaries.dedup();
        for segmentation in [
            Automatic,
            Segmentation::Exact(&[]),
            Segmentation::Exact(&boundaries),
            Segmentation::ResegmentTail(&[]),
            Segmentation::ResegmentTail(&boundaries),
        ] {
            for limit in [2, 5, 10] {
                check_all_choices(&dict, &user, reading, segmentation, limit);
            }
        }
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_chosen_symbol_percent_keeps_half_width_form() {
    let dict = real_dictionary();
    let user = UserDictionary::default();
    let request = ConversionRequest::new("こうか10%", Automatic, 10).unwrap();
    let result = convert_with(&dict, &user, &request, |candidates| {
        let index = candidates
            .iter()
            .position(|&candidate| candidate == "高架10％")
            .unwrap();
        assert_ne!(index, 0);
        Some(index)
    });
    assert_eq!(&result.candidates[..2], ["高架10％", "高架10%"]);
    assert_exact_candidates(&dict, &user, &result, 10);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_chosen_symbol_exclamation_keeps_half_width_form() {
    let dict = real_dictionary();
    let user = UserDictionary::default();
    let request = ConversionRequest::new("はし!", Segmentation::Exact(&[]), 10).unwrap();
    let result = convert_with(&dict, &user, &request, |candidates| {
        let index = candidates
            .iter()
            .position(|&candidate| candidate == "箸！")
            .unwrap();
        assert_ne!(index, 0);
        Some(index)
    });
    assert_eq!(&result.candidates[..2], ["箸！", "箸!"]);
    assert_eq!(&result.segments[0].candidates[..2], ["箸！", "箸!"]);
    assert_exact_candidates(&dict, &user, &result, 10);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_chosen_user_path_keeps_calliope_company() {
    let dict = real_dictionary();
    let user = UserDictionary::parse("かりおぺ\tCalliope\n");
    let request = ConversionRequest::new("かりおぺがいしゃにいく", Automatic, 10).unwrap();
    let result = convert_with(&dict, &user, &request, |candidates| {
        Some(
            candidates
                .iter()
                .position(|&candidate| candidate == "Calliope外車に行く")
                .unwrap(),
        )
    });
    assert_eq!(result.candidates[0], "Calliope外車に行く");
    assert!(
        result
            .segments
            .iter()
            .any(|segment| segment.candidates.contains(&"Calliope会社に".to_owned()))
    );
    assert_exact_candidates(&dict, &user, &result, 10);
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_chosen_hashi_path_keeps_paper() {
    let dict = real_dictionary();
    let user = UserDictionary::default();
    let request = ConversionRequest::new("はし", Segmentation::ResegmentTail(&[]), 10).unwrap();
    let result = convert_with(&dict, &user, &request, |candidates| {
        Some(
            candidates
                .iter()
                .position(|&candidate| candidate == "は詩")
                .unwrap(),
        )
    });
    assert_eq!(result.candidates[0], "は詩");
    let segment = result
        .segments
        .iter()
        .find(|segment| segment.reading == "し")
        .unwrap();
    assert!(segment.candidates.contains(&"紙".to_owned()));
    assert_exact_candidates(&dict, &user, &result, 10);
}

fn assert_candidate_invariants(result: &Conversion, user: &UserDictionary, limit: usize) {
    use std::collections::HashSet;
    assert_whole_path(result);
    for candidates in std::iter::once(&result.candidates)
        .chain(result.segments.iter().map(|segment| &segment.candidates))
    {
        assert_eq!(
            candidates.iter().collect::<HashSet<_>>().len(),
            candidates.len()
        );
        // このテストの登録表記は実語と重ならないため、登録語を含む追加分を除いて数える。
        let normal_count = candidates
            .iter()
            .filter(|candidate| {
                !user
                    .entries()
                    .any(|entry| candidate.contains(entry.surface().as_str()))
            })
            .count();
        assert!(
            normal_count <= limit,
            "通常候補が上限{limit}件を超えた: {candidates:?}"
        );
    }
    for segment in &result.segments {
        if limit >= 2 {
            assert!(segment.candidates.contains(&segment.reading));
        }
    }
}

#[test]
fn no_choice_and_invalid_choice_are_identical_to_convert() {
    let dict = dictionary("あい\t1\t1\t0\t愛\nあい\t1\t1\t1\t藍\n", &[]);
    for segmentation in [
        Automatic,
        Segmentation::Exact(&[1]),
        Segmentation::ResegmentTail(&[1]),
    ] {
        let request = ConversionRequest::new("あい", segmentation, 10).unwrap();
        let user = UserDictionary::default();
        let baseline = convert(&dict, &user, &request);
        for choice in [None, Some(usize::MAX)] {
            assert_eq!(convert_with(&dict, &user, &request, |_| choice), baseline);
        }
    }
}

#[test]
fn chooser_receives_only_paths_without_added_half_width_forms() {
    let dict = dictionary("!\t6\t6\t0\t!\n!\t6\t6\t1\t驚\n", &[]);
    let request = ConversionRequest::new("!", Automatic, 10).unwrap();
    let result = convert_with(&dict, &UserDictionary::default(), &request, |candidates| {
        assert_eq!(candidates, ["！", "驚"]);
        Some(1)
    });
    assert_eq!(result.candidates, ["驚", "！", "!"]);
    assert_eq!(result.segments[0].candidates, ["驚", "！", "!"]);
}

#[test]
fn chooser_preserves_every_user_node_and_maps_filtered_indices() {
    use calliope_dict::user_dict::UserEntry;
    let dict = dictionary(
        "あい\t1\t1\t1000\t愛\nえお\t1\t1\t1000\t絵尾\nう\t3\t3\t0\t宇\nう\t3\t3\t1000\t羽\n",
        &[],
    );
    for entries in [
        vec![("あい", "登録甲")],
        vec![("あい", "登録甲"), ("えお", "登録乙")],
    ] {
        let user = UserDictionary::new(entries.iter().map(|&(r, s)| UserEntry::new(r, s).unwrap()));
        let reading = if entries.len() == 1 {
            "あいう"
        } else {
            "あいえおう"
        };
        let prefix = entries.iter().map(|&(_, s)| s).collect::<String>();
        for segmentation in [
            Automatic,
            Segmentation::Exact(&[2]),
            Segmentation::ResegmentTail(&[2]),
        ] {
            let request = ConversionRequest::new(reading, segmentation, 10).unwrap();
            let result = convert_with(&dict, &user, &request, |candidates| {
                assert!(candidates.len() >= 2);
                assert!(
                    candidates
                        .iter()
                        .all(|candidate| candidate.starts_with(&prefix))
                );
                candidates
                    .iter()
                    .position(|candidate| **candidate == format!("{prefix}羽"))
            });
            assert_eq!(result.candidates[0], format!("{prefix}羽"));
            assert_whole_path(&result);
            for choice in [None, Some(usize::MAX)] {
                assert_eq!(
                    convert_with(&dict, &user, &request, |_| choice),
                    convert(&dict, &user, &request)
                );
            }
        }
    }
}

#[test]
fn chooser_is_skipped_when_only_one_path_preserves_the_user_nodes() {
    let dict = dictionary("あい\t1\t1\t1000\t愛\nう\t3\t3\t0\t宇\n", &[]);
    let user = UserDictionary::parse("あい\t登録語\n");
    let request = ConversionRequest::new("あいう", Automatic, 2).unwrap();
    let baseline = convert(&dict, &user, &request);
    assert_eq!(baseline.candidates, ["登録語宇", "愛宇"]);
    assert_eq!(
        convert_with(&dict, &user, &request, |_| panic!("比較できる候補がない")),
        baseline
    );
}

#[test]
fn chooser_is_skipped_for_whole_user_readings_and_fewer_than_two_paths() {
    use calliope_dict::user_dict::UserEntry;
    let dict = dictionary("あい\t1\t1\t0\t愛\nあい\t1\t1\t1\t藍\n", &[]);
    let user = UserDictionary::new([UserEntry::new("あい", "登録語").unwrap()]);
    for (reading, user, limit) in [
        ("あい", &user, 10),
        ("あい", &UserDictionary::default(), 1),
        ("", &user, 10),
        ("う", &UserDictionary::default(), 10),
    ] {
        let request = ConversionRequest::new(reading, Automatic, limit).unwrap();
        assert_eq!(
            convert_with(&dict, user, &request, |_| panic!("選択してはいけない")),
            convert(&dict, user, &request)
        );
    }
}

#[test]
fn chosen_paths_follow_exact_and_resegment_tail_boundaries() {
    let dict = dictionary(
        "あ\t3\t3\t0\t亜\nい\t3\t3\t0\t居\nい\t3\t3\t1\t伊\nう\t3\t3\t0\t宇\n",
        &[],
    );
    for segmentation in [Segmentation::Exact(&[1]), Segmentation::ResegmentTail(&[1])] {
        let request = ConversionRequest::new("あいう", segmentation, 10).unwrap();
        let result = convert_with(&dict, &UserDictionary::default(), &request, |candidates| {
            candidates.iter().position(|&s| s == "亜伊宇")
        });
        let expected: &[&str] = if matches!(segmentation, Segmentation::Exact(_)) {
            &["あ", "いう"]
        } else {
            &["あ", "い", "う"]
        };
        assert_eq!(
            result
                .segments
                .iter()
                .map(|s| s.reading.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(result.candidates[0], "亜伊宇");
        assert_whole_path(&result);
    }
}

#[test]
fn emoji_are_separate_from_unchanged_candidates_in_every_segmentation_mode() {
    let words = (0..12)
        .map(|index| format!("すし\t1\t1\t{index}\t寿司{index}\n"))
        .collect::<String>();
    let baseline_dict = dictionary(&words, &[]);
    let dict = dictionary_with_emoji(&words, &[], "1F363\t🍣\tすし\t\t寿司\t\tE0.6\n");
    for segmentation in [
        Automatic,
        Segmentation::Exact(&[]),
        Segmentation::ResegmentTail(&[]),
    ] {
        for limit in [1, 2, 10, 100] {
            let request = ConversionRequest::new("すし", segmentation, limit).unwrap();
            let baseline = convert(&baseline_dict, &UserDictionary::default(), &request);
            let actual = convert(&dict, &UserDictionary::default(), &request);
            assert_eq!(actual.candidates, baseline.candidates);
            assert_eq!(actual.segments.len(), 1);
            let expected = &baseline.segments[0].candidates;
            if limit >= 2 {
                assert!(expected.contains(&"すし".to_owned()));
                assert_eq!(actual.segments[0].emoji, ["🍣"]);
            } else {
                assert!(actual.segments[0].emoji.is_empty());
            }
            assert_eq!(&actual.segments[0].candidates, expected);
            assert!(!actual.segments[0].candidates.contains(&"🍣".to_owned()));
            if limit <= 10 {
                assert_eq!(baseline.segments[0].candidates.len(), limit);
            }
        }
    }
}

#[test]
fn emoji_require_exact_segment_readings_and_follow_forced_boundaries() {
    let words = "すし\t1\t1\t0\t寿司\nを\t5\t5\t0\tを\nたべた\t3\t3\t0\t食べた\n";
    let baseline_dict = dictionary(words, &[]);
    let dict = dictionary_with_emoji(words, &[], "1F363\t🍣\tすし\t\t寿司\t\tE0.6\n");
    let automatic = run(&dict, "すしをたべた", None, 10);
    assert_eq!(automatic, run(&baseline_dict, "すしをたべた", None, 10));
    assert!(
        automatic
            .segments
            .iter()
            .all(|segment| segment.emoji.is_empty())
    );
    assert_eq!(
        automatic
            .segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .collect::<Vec<_>>(),
        ["すしを", "たべた"]
    );
    for segmentation in [Segmentation::Exact(&[2]), Segmentation::ResegmentTail(&[2])] {
        for limit in [1, 10] {
            let request = ConversionRequest::new("すしをたべた", segmentation, limit).unwrap();
            let baseline = convert(&baseline_dict, &UserDictionary::default(), &request);
            let actual = convert(&dict, &UserDictionary::default(), &request);
            assert_eq!(actual.candidates, baseline.candidates);
            assert_eq!(actual.segments[0].reading, "すし");
            for (segment, mut expected) in actual.segments.iter().zip(baseline.segments) {
                if segment.reading == "すし" && limit >= 2 {
                    expected.emoji.push("🍣".to_owned());
                }
                assert_eq!(segment, &expected);
            }
        }
    }
}

#[test]
fn emoji_apply_to_each_segment_including_an_automatically_resegmented_tail() {
    let words = "あ\t3\t3\t0\t亜\nわらい\t3\t3\t0\t笑い\nすし\t1\t1\t0\t寿司\n";
    let dict = dictionary_with_emoji(
        words,
        &[],
        concat!(
            "1F601\t😁\tわらい\t\t笑顔\t\tE0.6\n",
            "1F602\t😂\tわらい\t\t笑顔\t\tE0.6\n",
            "1F363\t🍣\tすし\t\t寿司\t\tE0.6\n",
        ),
    );
    for segmentation in [
        Automatic,
        Segmentation::Exact(&[1, 4]),
        Segmentation::ResegmentTail(&[1]),
    ] {
        let result = convert(
            &dict,
            &UserDictionary::default(),
            &ConversionRequest::new("あわらいすし", segmentation, 10).unwrap(),
        );
        assert_eq!(
            result
                .segments
                .iter()
                .map(|segment| segment.reading.as_str())
                .collect::<Vec<_>>(),
            ["あ", "わらい", "すし"]
        );
        assert!(result.segments[0].emoji.is_empty());
        assert_eq!(result.segments[1].emoji, ["😁", "😂"]);
        assert_eq!(result.segments[2].emoji, ["🍣"]);
        assert!(result.segments.iter().all(|segment| {
            segment
                .candidates
                .iter()
                .all(|candidate| !candidate.contains(['😁', '😂', '🍣']))
        }));
        assert!(
            result
                .candidates
                .iter()
                .all(|candidate| !candidate.contains(['😁', '😂', '🍣']))
        );
    }
}

#[test]
fn emoji_preserve_all_rows_and_duplicates_with_candidates() {
    let emojis = (0..200)
        .map(|index| char::from_u32(0x1f600 + index as u32).unwrap().to_string())
        .collect::<Vec<_>>();
    let source = emojis
        .iter()
        .enumerate()
        .map(|(index, emoji)| format!("{index:X}\t{emoji}\tかお\t\t顔\t\tE0.6\n").repeat(2))
        .collect::<String>();
    let words = format!("かお\t1\t1\t0\t{}\nかお\t1\t1\t1\t顔\n", emojis[0]);
    let baseline = run(&dictionary(&words, &[]), "かお", None, 10);
    let dict = dictionary_with_emoji(&words, &[], &source);
    assert_eq!(dict.emoji("かお").count(), emojis.len() * 2);
    let actual = run(&dict, "かお", None, 10);
    let expected = emojis
        .into_iter()
        .flat_map(|emoji| [emoji.clone(), emoji])
        .collect::<Vec<_>>();
    assert_eq!(
        actual.segments[0].candidates,
        baseline.segments[0].candidates
    );
    assert_eq!(actual.segments[0].emoji, expected);
    assert_eq!(actual.candidates, baseline.candidates);
}

#[test]
fn emoji_can_match_a_reading_without_any_lexical_entry() {
    let dict = dictionary_with_emoji("", &[], "1F363\t🍣\tすし\t\t寿司\t\tE0.6\n");
    let actual = run(&dict, "すし", None, 10);
    assert_eq!(actual.candidates, ["すし"]);
    assert_eq!(actual.segments[0].candidates, ["すし"]);
    assert_eq!(actual.segments[0].emoji, ["🍣"]);
    for reading in ["す", "し", "すしを"] {
        let actual = run(&dict, reading, None, 10);
        assert_eq!(actual.candidates, [reading]);
        assert_eq!(actual.segments[0].candidates, [reading]);
        assert!(actual.segments[0].emoji.is_empty());
    }
}

#[test]
fn connection_cost_can_outweigh_word_cost() {
    let dict = dictionary(
        "あ\t1\t2\t0\t甲\nあ\t3\t3\t20\t乙\nい\t5\t5\t0\t伊\nあい\t1\t1\t1\t丙\n",
        &[(2, 5, 100), (3, 5, -40)],
    );
    assert_eq!(
        run(&dict, "あい", None, 3).candidates,
        ["乙伊", "丙", "甲伊"]
    );
}

#[test]
fn bos_and_eos_both_contribute_in_the_correct_direction() {
    let dict = dictionary(
        "あ\t1\t1\t0\t甲\nあ\t2\t2\t5\t乙\n",
        &[(0, 1, 20), (2, 0, -20)],
    );
    assert_eq!(run(&dict, "あ", None, 2).candidates, ["乙", "甲"]);
}

#[test]
fn nbest_is_ordered_and_deduplicates_entries_and_segmentations() {
    let dict = dictionary(
        "あ\t1\t1\t0\t甲\nい\t1\t1\t0\t乙\nあい\t1\t1\t0\t甲乙\nあい\t2\t2\t1\t甲乙\nあい\t1\t1\t2\t丙\nあい\t1\t1\t3\t丁\n",
        &[],
    );
    assert_eq!(run(&dict, "あい", None, 3).candidates, ["甲乙", "丙", "丁"]);
    let first = run(&dict, "あい", None, 100);
    for _ in 0..3 {
        assert_eq!(run(&dict, "あい", None, 100), first);
    }
    let unique: std::collections::HashSet<_> = first.candidates.iter().collect();
    assert_eq!(unique.len(), first.candidates.len());
}

#[test]
fn ties_are_stable_and_keep_dictionary_input_order() {
    let dict = dictionary("あ\t1\t1\t1\t乙\nあ\t1\t1\t1\t甲\n", &[]);
    assert_eq!(run(&dict, "あ", None, 2).candidates, ["乙", "甲"]);
}

#[test]
fn unknown_scalars_pass_through_even_next_to_dictionary_words() {
    let dict = dictionary("あい\t1\t1\t0\t愛\n", &[]);
    assert_eq!(run(&dict, "あいう😀", None, 1).candidates, ["愛う😀"]);
    assert_eq!(run(&dict, "😀う", None, 10).candidates, ["😀う"]);
    let empty_dict = dictionary("", &[]);
    assert_eq!(run(&empty_dict, "あいう", None, 10).candidates, ["あいう"]);
}

#[test]
fn dictionary_symbol_candidates_prefer_full_width_and_deduplicate_fallback() {
    let dict = dictionary("?\t6\t6\t-32768\t?\n", &[(0, 6, 100), (6, 0, -50)]);
    assert_eq!(run(&dict, "?", None, 10).candidates, ["？", "?"]);
    assert_eq!(run(&dict, "?", None, 1).candidates, ["？"]);
}

#[test]
fn digits_and_letters_do_not_get_width_variants() {
    let dict = dictionary("7\t6\t6\t0\t7\nA\t6\t6\t0\tA\n", &[]);
    for reading in ["7", "A", "0", "z"] {
        assert_eq!(run(&dict, reading, None, 10).candidates, [reading]);
    }
}

#[test]
fn symbol_width_variants_keep_connection_costs_and_segment_structure() {
    let dict = dictionary(
        "あ\t3\t5\t0\t亜\n?\t6\t5\t0\t?\nい\t1\t1\t0\t伊\n",
        &[(5, 6, 100), (5, 1, -100), (0, 6, 50), (5, 0, 10)],
    );
    for boundaries in [None, Some(&[1, 2][..])] {
        let result = run(&dict, "あ?い", boundaries, 10);
        assert_eq!(&result.candidates[..2], ["亜？伊", "亜?伊"]);
        assert_eq!(
            result
                .segments
                .iter()
                .map(|segment| segment.reading.as_str())
                .collect::<Vec<_>>(),
            ["あ", "?", "い"]
        );
        assert_eq!(result.segments[1].candidates, ["？", "?"]);
        assert_whole_path(&result);
    }
}

#[test]
fn fallback_symbol_width_variants_keep_general_noun_segmentation() {
    let dict = dictionary("あ\t1\t1\t0\t亜\n", &[]);
    let result = run(&dict, "#あ", None, 10);
    assert_eq!(&result.candidates[..2], ["＃亜", "#亜"]);
    assert_eq!(result.segments.len(), 1);
    assert_eq!(result.segments[0].reading, "#あ");
    assert_eq!(result.segments[0].candidates[0], result.candidates[0]);
}

#[test]
fn symbol_normalization_does_not_change_other_readings_or_multi_character_nodes() {
    let dict = dictionary(
        "あい\t6\t6\t-10\t!\nう\t6\t6\t0\t!?\n?あ\t6\t6\t-10\t?\n?い\t6\t6\t-10\t？\n",
        &[],
    );
    assert_eq!(run(&dict, "あい", None, 1).candidates, ["!"]);
    assert_eq!(run(&dict, "う", None, 1).candidates, ["!?"]);
    assert_eq!(run(&dict, "?あ", None, 1).candidates, ["?"]);
    assert_eq!(run(&dict, "?い", None, 1).candidates, ["？"]);
}

#[test]
fn non_symbol_readings_keep_ascii_symbol_surfaces_without_width_variants() {
    for (reading, surface) in [("あ", "?"), ("7", "!"), ("A", "~"), ("Ａ", "?")] {
        let dict = dictionary(&format!("{reading}\t6\t6\t0\t{surface}\n"), &[]);
        let result = run(&dict, reading, None, 10);
        assert_eq!(result.candidates, [surface, reading]);
        assert_eq!(result.segments[0].candidates, [surface, reading]);
    }
}

#[test]
fn ascii_and_full_width_readings_share_symbol_entries_costs_and_segments() {
    let dict = dictionary(
        "あ\t1\t1\t0\t甲\nあ\t3\t5\t20\t乙\n?\t6\t5\t-100\t?\n~\t6\t5\t-100\t~\nい\t1\t1\t0\t伊\n",
        &[(1, 6, 100), (5, 6, -100), (5, 1, -20)],
    );
    for (half_width, full_width) in [("?", "？"), ("~", "〜")] {
        for boundaries in [None, Some(&[1, 2][..])] {
            for limit in [1, 2, 10] {
                let ascii_reading = format!("あ{half_width}い");
                let full_width_reading = format!("あ{full_width}い");
                let ascii = run(&dict, &ascii_reading, boundaries, limit);
                let full = run(&dict, &full_width_reading, boundaries, limit);
                assert_eq!(ascii.candidates[0], format!("乙{full_width}伊"));
                assert_eq!(full.candidates, ascii.candidates);
                assert_eq!(
                    full.segments
                        .iter()
                        .map(|segment| segment.reading.as_str())
                        .collect::<Vec<_>>(),
                    ["あ", full_width, "い"]
                );
                assert_eq!(
                    ascii
                        .segments
                        .iter()
                        .map(|segment| segment.reading.as_str())
                        .collect::<Vec<_>>(),
                    ["あ", half_width, "い"]
                );
                assert_eq!(
                    full.segments
                        .iter()
                        .map(|segment| &segment.candidates)
                        .collect::<Vec<_>>(),
                    ascii
                        .segments
                        .iter()
                        .map(|segment| &segment.candidates)
                        .collect::<Vec<_>>()
                );
                assert_whole_path(&full);
            }
        }
    }
}

#[test]
fn symbol_lookup_keeps_multi_character_words_and_forced_scalar_boundaries() {
    let dict = dictionary(
        "?\t6\t6\t0\t?\n？\t1\t1\t-32768\t誤\nあ\t1\t1\t0\t亜\n?あ\t1\t1\t-5000\t半角語\n？あ\t1\t1\t-5000\t全角語\n",
        &[],
    );
    for (reading, expected, symbol) in [("?あ", "半角語", "?"), ("？あ", "全角語", "？")]
    {
        assert_eq!(run(&dict, reading, None, 1).candidates, [expected]);
        let forced = run(&dict, reading, Some(&[1]), 10);
        assert_eq!(&forced.candidates[..2], ["？亜", "?亜"]);
        assert_eq!(forced.segments[0].reading, symbol);
        assert_eq!(forced.segments[0].candidates, ["？", "?"]);
        assert_eq!(forced.segments[1].reading, "あ");
    }
}

#[test]
fn typed_symbols_with_full_width_dictionary_entries_keep_half_width_candidates() {
    let dict = dictionary(
        "あ\t1\t1\t0\t亜\n?\t6\t6\t-10\t？\n?\t6\t6\t0\t?\n~\t6\t6\t-10\t〜\n~\t6\t6\t0\t~\n",
        &[],
    );
    for (reading, expected) in [
        ("?", ["？", "?"]),
        ("？", ["？", "?"]),
        ("~", ["〜", "~"]),
        ("〜", ["〜", "~"]),
        ("あ?~", ["亜？〜", "亜?~"]),
        ("あ？〜", ["亜？〜", "亜?~"]),
    ] {
        let result = run(&dict, reading, None, 10);
        assert!(result.candidates.len() >= 2, "reading={reading}");
        assert_eq!(&result.candidates[..2], expected);
        if reading.chars().count() == 1 {
            assert_eq!(result.candidates, expected);
            assert_eq!(result.segments[0].candidates, expected);
        }
        assert_whole_path(&result);
        assert_eq!(run(&dict, reading, None, 1).candidates, [expected[0]]);
    }
}

#[test]
fn typed_symbol_with_different_best_surface_has_no_half_width_sentence_variant() {
    for surface in ["!", "！", "疑問", "!?"] {
        let dict = dictionary(&format!("?\t6\t6\t0\t{surface}\n"), &[]);
        let result = run(&dict, "?", None, 10);
        assert_eq!(result.candidates, [surface, "？"]);
        assert_eq!(result.segments[0].candidates, [surface, "？", "?"]);
    }
}

#[test]
fn four_symbols_preserve_kanji_alternatives_and_only_one_half_width_variant() {
    let alternatives = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬"];
    let mut words = alternatives
        .iter()
        .enumerate()
        .map(|(index, surface)| format!("あ\t1\t1\t{}\t{surface}\n", index * 10))
        .collect::<String>();
    words.push_str("!\t6\t6\t0\t!\n?\t6\t6\t0\t?\n");
    let dict = dictionary(&words, &[]);
    let mut expected = vec!["甲！？＃〜".to_owned(), "甲!?#~".to_owned()];
    expected.extend(
        alternatives[1..]
            .iter()
            .map(|surface| format!("{surface}！？＃〜")),
    );
    for boundaries in [None, Some(&[][..])] {
        let result = run(&dict, "あ!?#~", boundaries, 10);
        assert_eq!(result.candidates, expected);
        assert_eq!(
            result
                .candidates
                .iter()
                .filter(|surface| surface.chars().any(|ch| ch.is_ascii_punctuation()))
                .count(),
            1
        );
        let kanji: std::collections::HashSet<_> = result
            .candidates
            .iter()
            .map(|surface| surface.chars().next().unwrap())
            .collect();
        assert_eq!(kanji.len(), 9);
        assert_whole_path(&result);
        if boundaries.is_some() {
            let mut segment_expected = expected[..9].to_vec();
            segment_expected.push("あ!?#~".to_owned());
            assert_eq!(result.segments[0].candidates, segment_expected);
        }
    }
}

#[test]
fn half_width_rendering_is_deduplicated_against_search_results() {
    let dict = dictionary(
        "あ\t1\t1\t0\t甲\n?\t6\t6\t0\t?\nあ?\t1\t1\t1\t甲?\nあ?\t1\t1\t2\t乙？\n",
        &[],
    );
    assert_eq!(
        run(&dict, "あ?", None, 4).candidates,
        ["甲？", "甲?", "乙？", "あ？"]
    );
}

#[test]
fn segment_symbol_candidates_keep_the_whole_path_half_width_variant_second() {
    let dict = dictionary(
        "?\t6\t6\t0\t?\nあ\t1\t1\t0\t甲\nあ\t2\t2\t10\t乙\nい\t3\t3\t0\t伊\n",
        &[(1, 3, 100), (2, 3, -100)],
    );
    let result = run(&dict, "?あい", Some(&[2]), 4);
    assert_eq!(&result.candidates[..3], ["？乙伊", "?乙伊", "？甲伊"]);
    assert_eq!(result.segments[0].reading, "?あ");
    assert_eq!(
        result.segments[0].candidates,
        ["？乙", "?乙", "？甲", "?あ"]
    );
    assert_whole_path(&result);
}

#[test]
fn symbol_candidates_respect_limits_and_keep_the_segment_reading_without_duplicates() {
    let dict = dictionary("", &[]);
    for (reading, full_width, half_width) in [
        ("#", "＃", "#"),
        ("＃", "＃", "#"),
        ("~", "〜", "~"),
        ("〜", "〜", "~"),
        ("!?#~", "！？＃〜", "!?#~"),
        ("！？＃〜", "！？＃〜", "!?#~"),
    ] {
        for limit in [1, 2, 3, 10] {
            let result = run(&dict, reading, None, limit);
            let candidates = if limit == 1 {
                vec![full_width]
            } else {
                vec![full_width, half_width]
            };
            assert_eq!(result.candidates, candidates);
            assert_eq!(result.segments[0].candidates, candidates);
        }
    }

    for (limit, segment_expected) in [
        (1, vec!["？？〜〜"]),
        (2, vec!["？？〜〜", "？?〜~"]),
        (3, vec!["？？〜〜", "??~~", "？?〜~"]),
        (10, vec!["？？〜〜", "??~~", "？?〜~"]),
    ] {
        let result = run(&dict, "？?〜~", None, limit);
        let expected = if limit == 1 {
            vec!["？？〜〜"]
        } else {
            vec!["？？〜〜", "??~~"]
        };
        assert_eq!(result.candidates, expected);
        assert_eq!(result.segments[0].candidates, segment_expected);
    }

    let dict = dictionary("あ\t1\t1\t0\t甲\n", &[]);
    for (limit, segment_expected) in [
        (1, vec!["甲！？"]),
        (2, vec!["甲！？", "あ!?"]),
        (3, vec!["甲！？", "甲!?", "あ!?"]),
    ] {
        let result = run(&dict, "あ!?", Some(&[]), limit);
        assert_eq!(result.candidates[0], "甲！？");
        if limit >= 2 {
            assert_eq!(result.candidates[1], "甲!?");
        }
        assert_eq!(result.segments[0].candidates, segment_expected);
    }
}

#[test]
fn empty_reading_has_neither_candidates_nor_segments() {
    let dict = dictionary("", &[]);
    let result = run(&dict, "", Some(&[]), 10);
    assert!(result.candidates.is_empty());
    assert!(result.segments.is_empty());
}

#[test]
fn forced_scalar_boundaries_exclude_crossing_words_and_split_exactly() {
    let dict = dictionary(
        "あ😀い\t1\t1\t-100\t全部\nあ😀\t1\t1\t0\t前半\nあ\t1\t1\t1\t亜\n😀\t1\t1\t1\t絵\nい\t1\t1\t1\t伊\n",
        &[],
    );
    assert_eq!(run(&dict, "あ😀い", None, 1).candidates, ["全部"]);
    let forced = run(&dict, "あ😀い", Some(&[1]), 10);
    assert_eq!(forced.candidates[0], "亜絵伊");
    assert_whole_path(&forced);
    assert_eq!(
        forced
            .segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .collect::<String>(),
        "あ😀い"
    );
    assert!(
        !forced
            .candidates
            .iter()
            .any(|surface| surface.contains("全部") || surface.contains("前半"))
    );
    assert_eq!(
        forced
            .segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .collect::<Vec<_>>(),
        ["あ", "😀い"]
    );
    assert_eq!(run(&dict, "あ😀い", Some(&[]), 10).segments.len(), 1);
    assert_eq!(run(&dict, "あ😀い", Some(&[1, 2]), 10).segments.len(), 3);
}

#[test]
fn fallback_is_available_where_forced_boundaries_remove_all_real_words() {
    let dict = dictionary("あい\t1\t1\t-100\t愛\n", &[]);
    let result = run(&dict, "あい", Some(&[1]), 10);
    assert_eq!(result.candidates, ["あい"]);
    assert_eq!(result.segments.len(), 2);
    assert_eq!(result.segments[0].reading, "あ");
    assert_eq!(result.segments[0].candidates, ["あ"]);
    assert_eq!(result.segments[1].reading, "い");
    assert_eq!(result.segments[1].candidates, ["い"]);
}

#[test]
fn resegment_tail_preserves_exact_prefix_cuts_and_uses_scalar_offsets() {
    let dict = dictionary(
        "あ\t3\t3\t0\t亜\nい\t3\t3\t0\t伊\nう\t3\t3\t0\t宇\nえ\t3\t3\t0\t絵\nお\t3\t3\t0\t尾\nあい😀うえお\t1\t1\t-100\t全部\n",
        &[],
    );
    let request =
        ConversionRequest::new("あい😀うえお", Segmentation::ResegmentTail(&[1, 4]), 10).unwrap();
    let result = convert(&dict, &UserDictionary::default(), &request);
    assert_eq!(
        result
            .segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .collect::<Vec<_>>(),
        ["あ", "い😀う", "え", "お"]
    );
    assert_whole_path(&result);
    assert!(
        !result
            .candidates
            .iter()
            .any(|candidate| candidate.contains("全部"))
    );
    for segment in &result.segments {
        assert!(segment.candidates.contains(&segment.reading));
    }
}

#[test]
fn resegment_tail_uses_normal_bunsetsu_rules_including_particle_attachment() {
    let dict = dictionary(
        "あ\t3\t3\t0\t亜\nい\t3\t3\t0\t伊\nにほん\t2\t2\t0\t日本\nご\t1\t1\t0\t語\nを\t5\t5\t0\tを\nよむ\t3\t3\t0\t読む\n。\t6\t6\t0\t。\n",
        &[],
    );
    let reading = "あいにほんごをよむ。";
    let result = convert(
        &dict,
        &UserDictionary::default(),
        &ConversionRequest::new(reading, Segmentation::ResegmentTail(&[2]), 10).unwrap(),
    );
    assert_eq!(
        result
            .segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .collect::<Vec<_>>(),
        ["あい", "にほんごを", "よむ", "。"]
    );
    assert_eq!(run(&dict, reading, Some(&[2]), 10).segments.len(), 2);
    assert_eq!(
        convert(
            &dict,
            &UserDictionary::default(),
            &ConversionRequest::new(reading, Segmentation::ResegmentTail(&[]), 10).unwrap()
        ),
        run(&dict, reading, None, 10)
    );
}

#[test]
fn segmentation_modes_distinguish_empty_exact_boundaries_from_automatic() {
    let dict = dictionary(
        "あ\t3\t3\t0\t亜\nい\t3\t3\t0\t伊\nう\t3\t3\t0\t宇\nえ\t3\t3\t0\t絵\n",
        &[],
    );
    for (segmentation, expected) in [
        (Automatic, vec!["あ", "い", "う", "え"]),
        (Segmentation::Exact(&[]), vec!["あいうえ"]),
        (Segmentation::Exact(&[2]), vec!["あい", "うえ"]),
        (
            Segmentation::ResegmentTail(&[]),
            vec!["あ", "い", "う", "え"],
        ),
        (Segmentation::ResegmentTail(&[2]), vec!["あい", "う", "え"]),
    ] {
        let result = convert(
            &dict,
            &UserDictionary::default(),
            &ConversionRequest::new("あいうえ", segmentation, 10).unwrap(),
        );
        assert_eq!(
            result
                .segments
                .iter()
                .map(|segment| segment.reading.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn resegment_tail_validates_boundaries_at_construction() {
    for reading in ["", "あい"] {
        assert!(ConversionRequest::new(reading, Segmentation::ResegmentTail(&[]), 10).is_ok());
    }
    for boundaries in [&[0][..], &[2], &[1, 1], &[usize::MAX]] {
        assert!(
            ConversionRequest::new("あい", Segmentation::ResegmentTail(boundaries), 10).is_err()
        );
    }
}

#[test]
fn bunsetsu_attaches_prefixes_compound_nouns_and_particles() {
    let dict = dictionary(
        "お\t4\t4\t0\tお\nにほん\t2\t2\t0\t日本\nご\t1\t1\t0\t語\nを\t5\t5\t0\tを\nよむ\t3\t3\t0\t読む\n。\t6\t6\t0\t。\n",
        &[],
    );
    let result = run(&dict, "おにほんごをよむ。", None, 10);
    assert_eq!(result.candidates[0], "お日本語を読む。");
    assert_eq!(
        result
            .segments
            .iter()
            .map(|segment| (segment.reading.as_str(), segment.candidates[0].as_str()))
            .collect::<Vec<_>>(),
        [
            ("おにほんごを", "お日本語を"),
            ("よむ", "読む"),
            ("。", "。"),
        ]
    );
}

#[test]
fn bunsetsu_splits_after_a_noun_entry_ending_as_a_particle() {
    let dict = dictionary("わたしの\t1\t5\t0\t私の\nともだち\t1\t1\t0\t友達\n", &[]);
    let result = run(&dict, "わたしのともだち", None, 10);
    assert_eq!(result.candidates[0], "私の友達");
    assert_eq!(
        result
            .segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .collect::<Vec<_>>(),
        ["わたしの", "ともだち"]
    );
}

#[test]
fn bunsetsu_splits_after_a_prefix_entry_ending_as_a_noun() {
    let dict = dictionary("おちゃ\t4\t1\t0\tお茶\nのむ\t3\t3\t0\t飲む\n", &[]);
    let result = run(&dict, "おちゃのむ", None, 10);
    assert_eq!(result.candidates[0], "お茶飲む");
    assert_eq!(
        result
            .segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .collect::<Vec<_>>(),
        ["おちゃ", "のむ"]
    );
}

#[test]
fn bunsetsu_joins_sahen_nouns_only_with_suru_verbs() {
    for (words, reading, expected) in [
        (
            "にゅうりょく\t1\t7\t0\t入力\nする\t8\t3\t0\tする\n",
            "にゅうりょくする",
            vec!["にゅうりょくする"],
        ),
        (
            "ほん\t1\t1\t0\t本\nする\t8\t3\t0\tする\n",
            "ほんする",
            vec!["ほん", "する"],
        ),
        (
            "にゅうりょく\t1\t7\t0\t入力\nよむ\t3\t3\t0\t読む\n",
            "にゅうりょくよむ",
            vec!["にゅうりょく", "よむ"],
        ),
    ] {
        let result = run(&dictionary(words, &[]), reading, None, 10);
        assert_eq!(
            result
                .segments
                .iter()
                .map(|segment| segment.reading.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn sahen_suffix_attaches_to_the_noun_and_joins_suru() {
    for (suffix_id, expected) in [(9, vec!["きかいかする"]), (5, vec!["きかいか", "する"])]
    {
        let words = format!(
            "きかい\t1\t1\t0\t機械\nか\t{suffix_id}\t{suffix_id}\t0\t化\nする\t8\t3\t0\tする\n"
        );
        let result = run(&dictionary(&words, &[]), "きかいかする", None, 10);
        assert_eq!(result.candidates[0], "機械化する");
        assert_eq!(
            result
                .segments
                .iter()
                .map(|segment| segment.reading.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn bunsetsu_rule_handles_all_class_transitions() {
    for (ids, expected) in [
        (vec![1, 2, 1], vec!["あいう"]),
        (vec![1, 3, 1], vec!["あ", "い", "う"]),
        (vec![3, 3, 5], vec!["あ", "いう"]),
        (vec![1, 4, 3], vec!["あ", "いう"]),
        (vec![4, 6, 1], vec!["あい", "う"]),
        (vec![5, 1, 6], vec!["あ", "い", "う"]),
        (vec![7, 1, 2], vec!["あいう"]),
        (vec![1, 7, 2], vec!["あいう"]),
        (vec![3, 7, 8], vec!["あ", "いう"]),
        (vec![7, 8, 5], vec!["あいう"]),
        (vec![1, 8, 5], vec!["あ", "いう"]),
        (vec![7, 3, 5], vec!["あ", "いう"]),
        (vec![8, 3, 1], vec!["あ", "い", "う"]),
        (vec![1, 9, 8], vec!["あいう"]),
        (vec![1, 5, 8], vec!["あい", "う"]),
        (vec![9, 1, 5], vec!["あ", "いう"]),
    ] {
        let words = "あいう"
            .chars()
            .zip(ids)
            .map(|(ch, id)| format!("{ch}\t{id}\t{id}\t0\t{ch}\n"))
            .collect::<String>();
        let result = run(&dictionary(&words, &[]), "あいう", None, 10);
        assert_eq!(
            result
                .segments
                .iter()
                .map(|segment| segment.reading.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn segment_candidates_keep_whole_path_first_and_reserve_reading_fallback() {
    let dict = dictionary(
        "あ\t1\t1\t10\t甲\nあ\t2\t2\t0\t乙\nい\t3\t3\t0\t伊\n",
        &[(1, 3, -100)],
    );
    let result = run(&dict, "あい", None, 3);
    assert_eq!(result.candidates[0], "甲伊");
    assert_eq!(result.segments[0].candidates, ["甲", "乙", "あ"]);
    assert_eq!(
        run(&dict, "あい", None, 2).segments[0].candidates,
        ["甲", "あ"]
    );
    let single = run(&dict, "あい", None, 1);
    assert_eq!(single.candidates, ["甲伊"]);
    assert_eq!(single.segments[0].candidates, ["甲"]);
    assert_eq!(single.segments[1].candidates, ["伊"]);
}

#[test]
fn matching_user_surfaces_do_not_use_the_system_candidate_limit() {
    let system_words: String = (0..15)
        .map(|index| {
            let surface = if index == 0 {
                "顔".to_owned()
            } else {
                format!("顔{index}")
            };
            format!("かお\t1\t1\t{}\t{surface}\n", 1000 + index)
        })
        .collect();
    let dict = dictionary(
        &format!("{system_words}まえ\t5\t5\t0\t前\nみる\t3\t3\t0\t見る\n"),
        &[],
    );
    let registered: Vec<_> = (0..12).map(|index| format!("登録{index}")).collect();
    let text: String = registered
        .iter()
        .map(|surface| format!("かお\t{surface}\n"))
        .chain(["かお\t登録0\n".to_owned()])
        .collect();
    let user = UserDictionary::parse(&text);
    for limit in [1, 2, 3, 10, 100] {
        let expected = if limit == 1 {
            vec![registered[0].clone()]
        } else {
            let mut expected = registered.clone();
            expected.extend(
                run(&dict, "かお", None, limit)
                    .segments
                    .remove(0)
                    .candidates,
            );
            expected
        };
        for segmentation in [
            Automatic,
            Segmentation::Exact(&[]),
            Segmentation::ResegmentTail(&[]),
        ] {
            let request = ConversionRequest::new("かお", segmentation, limit).unwrap();
            let result = convert(&dict, &user, &request);
            assert_eq!(
                result.candidates, expected,
                "{segmentation:?}, limit={limit}"
            );
            assert_eq!(result.segments[0].candidates, expected);
        }
        for segmentation in [
            Automatic,
            Segmentation::Exact(&[2, 4]),
            Segmentation::ResegmentTail(&[2, 4]),
        ] {
            let request = ConversionRequest::new("まえかおみる", segmentation, limit).unwrap();
            let result = convert(&dict, &user, &request);
            let segment = result
                .segments
                .iter()
                .find(|part| part.reading == "かお")
                .unwrap();
            assert_eq!(
                segment.candidates, expected,
                "{segmentation:?}, limit={limit}"
            );
            assert!(result.candidates.len() <= limit);
        }
    }
}

#[test]
fn user_candidates_keep_the_whole_path_first_inside_sentences_and_respect_limits() {
    let dict = dictionary(
        "あ\t5\t5\t0\t亜\nあ\t1\t1\t1000\t阿\nい\t3\t3\t0\t伊\n",
        &[],
    );
    // 1位と同じ登録表記も重複させず、残りの登録表記を行順に続ける。
    for text in [
        "あ\t甲\nあ\t亜\nあ\t乙\nあ\t甲\n",
        "あ\t甲\nあ\t乙\nあ\t甲\n",
    ] {
        let user = UserDictionary::parse(text);
        for segmentation in [
            Automatic,
            Segmentation::Exact(&[1]),
            Segmentation::ResegmentTail(&[1]),
        ] {
            for (limit, expected) in [
                (1, vec!["亜"]),
                (2, vec!["亜", "甲", "乙", "あ"]),
                (3, vec!["亜", "甲", "乙", "阿", "あ"]),
                (4, vec!["亜", "甲", "乙", "阿", "あ"]),
            ] {
                let request = ConversionRequest::new("あい", segmentation, limit).unwrap();
                let result = convert(&dict, &user, &request);
                assert_eq!(result.candidates[0], "亜伊");
                assert_eq!(result.segments[0].reading, "あ");
                assert_eq!(result.segments[0].candidates, expected);
                assert!(result.candidates.len() <= limit);
            }
        }
    }
}

#[test]
fn exact_user_candidates_leave_the_system_limit_for_system_surfaces_and_reading() {
    let dict = dictionary("あ\t5\t5\t0\t亜\n", &[]);
    let user = UserDictionary::parse("あ\t甲\nあ\t乙\nあ\t甲\n");
    for segmentation in [
        Automatic,
        Segmentation::Exact(&[]),
        Segmentation::ResegmentTail(&[]),
    ] {
        for (limit, expected) in [
            (1, vec!["甲"]),
            (2, vec!["甲", "乙", "亜", "あ"]),
            (3, vec!["甲", "乙", "亜", "あ"]),
            (4, vec!["甲", "乙", "亜", "あ"]),
        ] {
            let request = ConversionRequest::new("あ", segmentation, limit).unwrap();
            let result = convert(&dict, &user, &request);
            assert_eq!(result.candidates, expected);
            assert_eq!(result.segments[0].candidates, expected);
        }
    }
}

#[test]
fn registered_reading_is_not_duplicated_or_promoted_past_the_lattice_best_in_sentences() {
    let dict = dictionary("あ\t5\t5\t0\t亜\nい\t3\t3\t0\t伊\n", &[]);
    let user = UserDictionary::parse("あ\tあ\nあ\t甲\nあ\tあ\n");
    for (reading, expected) in [
        ("あ", vec!["あ", "甲", "亜"]),
        ("あい", vec!["亜", "あ", "甲"]),
    ] {
        let request = ConversionRequest::new(reading, Automatic, 3).unwrap();
        let result = convert(&dict, &user, &request);
        assert_eq!(result.segments[0].candidates, expected);
    }
}

#[test]
fn segment_reading_keeps_its_nbest_rank_when_already_within_limit() {
    let dict = dictionary("あ\t1\t1\t0\tあ\nあ\t1\t1\t1\t亜\nあ\t1\t1\t2\t阿\n", &[]);
    assert_eq!(run(&dict, "あ", None, 1).segments[0].candidates, ["あ"]);
    assert_eq!(
        run(&dict, "あ", None, 2).segments[0].candidates,
        ["あ", "亜"]
    );

    let dict = dictionary(
        "あ\t1\t1\t10\t甲\nあ\t2\t2\t0\tあ\nあ\t2\t2\t1\t乙\nい\t3\t3\t0\t伊\n",
        &[(1, 3, -100)],
    );
    assert_eq!(
        run(&dict, "あい", None, 3).segments[0].candidates,
        ["甲", "あ", "乙"]
    );
}

#[test]
fn invalid_boundaries_and_limits_are_rejected_once_at_construction() {
    for boundaries in [&[0][..], &[3], &[4], &[2, 1], &[1, 1], &[usize::MAX]] {
        assert!(ConversionRequest::new("あ😀い", Segmentation::Exact(boundaries), 10).is_err());
    }
    assert!(ConversionRequest::new("", Segmentation::Exact(&[1]), 10).is_err());
    for limit in [0, 101, usize::MAX] {
        assert!(ConversionRequest::new("あ", Automatic, limit).is_err());
    }
    assert!(ConversionRequest::new(&"あ".repeat(MAX_READING_SCALARS + 1), Automatic, 10).is_err());
    assert!(ConversionRequest::new(&"😀".repeat(MAX_READING_SCALARS), Automatic, 100).is_ok());
}

#[test]
fn duplicate_paths_do_not_require_exponential_enumeration() {
    let dict = dictionary(
        "あ\t1\t1\t0\tあ\nあ\t1\t1\t0\tあ\nああ\t1\t1\t0\tああ\nあああ\t1\t1\t0\tあああ\n",
        &[],
    );
    let reading = "あ".repeat(MAX_READING_SCALARS);
    assert_eq!(run(&dict, &reading, None, 100).candidates, [reading]);
}

#[test]
fn registered_paths_respect_the_last_normal_cost_only_when_the_normal_limit_is_full() {
    let dict = dictionary(
        "さとう\t2\t2\t1000\t佐藤\nは\t5\t5\t0\tは\nさとうは\t1\t1\t1400\t砂糖葉\n",
        &[(1, 5, 1000)],
    );
    let user = UserDictionary::parse("さとう\t左藤\n");
    for (limit, expected) in [
        (2, vec!["佐藤は", "さとうは"]),
        (3, vec!["佐藤は", "砂糖葉", "左藤は", "さとうは"]),
    ] {
        let request = ConversionRequest::new("さとうは", Segmentation::Exact(&[]), limit).unwrap();
        assert_eq!(
            convert(&dict, &user, &request).segments[0].candidates,
            expected
        );
    }

    let dict = dictionary("あい\t5\t5\t0\tあい\nは\t5\t5\t0\tは\n", &[]);
    let user = UserDictionary::parse("あい\t甲\n");
    let request = ConversionRequest::new("あいは", Segmentation::Exact(&[]), 2).unwrap();
    assert_eq!(
        convert(&dict, &user, &request).segments[0].candidates,
        ["あいは", "甲は"]
    );
}

#[test]
fn many_registered_sequences_return_exactly_the_requested_whole_candidates() {
    let dict = dictionary("ああ\t1\t1\t0\t甲\n", &[]);
    let user = UserDictionary::parse("ああ\t乙\nああ\t丙\n");
    let reading = "ああ".repeat(100);
    let request = ConversionRequest::new(&reading, Automatic, 10).unwrap();
    let result = convert(&dict, &user, &request);
    assert_eq!(result.candidates[0], "乙".repeat(100));
    assert_eq!(result.candidates.len(), 10);
}

#[test]
fn tied_paths_at_every_position_return_exactly_the_requested_distinct_candidates() {
    let dict = dictionary("あ\t1\t1\t0\t甲\nあ\t1\t1\t0\t乙\n", &[]);
    let reading = "あ".repeat(200);
    let result = run(&dict, &reading, None, 100);
    assert_eq!(result.candidates.len(), 100);
    let distinct: std::collections::HashSet<_> = result.candidates.iter().collect();
    assert_eq!(distinct.len(), 100);
    assert!(
        result
            .candidates
            .iter()
            .all(|surface| surface.chars().count() == 200
                && surface.chars().all(|ch| matches!(ch, '甲' | '乙')))
    );
}

#[test]
fn nbest_costs_match_exhaustive_enumeration_with_negative_edges() {
    use std::collections::BTreeMap;
    // 短い入力の全経路を独立に列挙し、表記ごとの最安コストとN-bestの順位を照合する。
    let words = [
        ("あ", "甲", 1, 2, -7),
        ("あ", "あ", 2, 3, 9),
        ("い", "乙", 3, 1, -3),
        ("い", "乙", 1, 2, 5),
        ("う", "丙", 2, 1, 11),
        ("う", "う", 1, 3, -5),
        ("え", "丁", 3, 2, 2),
        ("あい", "甲乙", 1, 3, 6),
        ("いう", "中", 2, 3, -9),
        ("うえ", "丙丁", 3, 1, -1),
        ("あいう", "前半", 1, 2, 3),
        ("あいうえ", "全体", 2, 3, 15),
    ];
    let source = words
        .iter()
        .map(|(reading, surface, lid, rid, cost)| {
            format!("{reading}\t{lid}\t{rid}\t{cost}\t{surface}\n")
        })
        .collect::<String>();
    for seed in 0..4 {
        let costs: Vec<_> = (0..7)
            .flat_map(|rid| {
                (0..7).map(move |lid| {
                    (
                        rid,
                        lid,
                        ((rid * 17 + lid * 13 + seed * 7) % 31) as i16 - 15,
                    )
                })
            })
            .collect();
        let dict = dictionary(&source, &costs);
        for boundaries in [None, Some(&[1, 3][..])] {
            // 状態は読みの文字位置、直前のrid、表記、そこまでのコスト。
            let mut stack = vec![(0, 0, String::new(), 0_i64)];
            let mut all = BTreeMap::<String, i64>::new();
            while let Some((position, previous, surface, cost)) = stack.pop() {
                if position == 4 {
                    let cost = cost + i64::from(dict.connection_cost(previous, 0).unwrap());
                    all.entry(surface)
                        .and_modify(|best| *best = (*best).min(cost))
                        .or_insert(cost);
                    continue;
                }
                let remaining = &"あいうえ"[position * 3..];
                for &(reading, next_surface, lid, rid, word_cost) in &words {
                    let end = position + reading.chars().count();
                    if remaining.starts_with(reading)
                        && !boundaries
                            .is_some_and(|cuts| cuts.iter().any(|&cut| position < cut && cut < end))
                    {
                        stack.push((
                            end,
                            rid,
                            format!("{surface}{next_surface}"),
                            cost + i64::from(word_cost)
                                + i64::from(dict.connection_cost(previous, lid).unwrap()),
                        ));
                    }
                }
                let next = remaining.chars().next().unwrap();
                stack.push((
                    position + 1,
                    1,
                    format!("{surface}{next}"),
                    cost + calliope_convert::UNKNOWN_WORD_COST
                        + i64::from(dict.connection_cost(previous, 1).unwrap()),
                ));
            }
            let mut ranked: Vec<_> = all.values().copied().collect();
            ranked.sort();
            for limit in [1, 2, 3, 10, 100] {
                let result = run(&dict, "あいうえ", boundaries, limit);
                assert_eq!(
                    result
                        .segments
                        .iter()
                        .map(|segment| segment.candidates[0].as_str())
                        .collect::<String>(),
                    result.candidates[0],
                    "seed={seed}, boundaries={boundaries:?}, limit={limit}"
                );
                assert_eq!(
                    result
                        .segments
                        .iter()
                        .map(|segment| segment.reading.as_str())
                        .collect::<String>(),
                    "あいうえ",
                    "seed={seed}, boundaries={boundaries:?}, limit={limit}"
                );
                let actual: Vec<_> = result
                    .candidates
                    .iter()
                    .map(|surface| all[surface])
                    .collect();
                assert_eq!(
                    actual,
                    ranked[..ranked.len().min(limit)],
                    "seed={seed}, boundaries={boundaries:?}, limit={limit}"
                );
            }
        }
    }
}

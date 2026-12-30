mod common;

use calliope_convert::Segmentation::Automatic;
use calliope_convert::{Conversion, ConversionRequest, DEFAULT_LIMIT, Segmentation, convert};
use calliope_dict::Dictionary;
use calliope_dict::user_dict::{UserDictionary, UserEntry};
use common::{assertions::assert_whole_path, real_dictionary};

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_can_choose_chopsticks_instead_of_bridge() {
    let dictionary = real_dictionary();
    let user = UserDictionary::default();
    let request = ConversionRequest::new("はしをわすれました", Automatic, DEFAULT_LIMIT).unwrap();
    assert_eq!(
        convert(&dictionary, &user, &request).candidates[0],
        "橋を忘れました"
    );
    let result = calliope_convert::convert_with(&dictionary, &user, &request, |candidates| {
        Some(
            candidates
                .iter()
                .position(|&s| s == "箸を忘れました")
                .unwrap(),
        )
    });
    assert_eq!(result.candidates[0], "箸を忘れました");
    assert_whole_path(&result);
}

fn run(dictionary: &Dictionary, reading: &str) -> Conversion {
    convert(
        dictionary,
        &UserDictionary::default(),
        &ConversionRequest::new(reading, Automatic, DEFAULT_LIMIT).unwrap(),
    )
}

const EXAMPLES: &[(&str, &str)] = &[
    ("わたしのなまえはなかのです", "私の名前は中野です"),
    ("きょうはいいてんきですね", "今日はいい天気ですね"),
    ("きょうはいいてんきですか?", "今日はいい天気ですか？"),
    ("きょうはいいてんきですか？", "今日はいい天気ですか？"),
    ("?", "？"),
    ("？", "？"),
    ("!", "！"),
    ("(", "（"),
    ("ほんとう!?", "本当！？"),
    ("にほんごをにゅうりょくする", "日本語を入力する"),
    ("おはようございます", "おはようございます"),
    ("ありがとうございます", "ありがとうございます"),
    ("あしたはやすみです", "明日は休みです"),
    ("きょうはげつようびです", "今日は月曜日です"),
    ("でんしゃにのります", "電車に乗ります"),
    ("えきまであるきます", "駅まで歩きます"),
    ("とうきょうにすんでいます", "東京に住んでいます"),
    ("みずをのみます", "水を飲みます"),
    ("ほんをよみます", "本を読みます"),
    ("おんがくをききます", "音楽を聞きます"),
    ("がっこうにいきます", "学校に行きます"),
    ("かいしゃではたらいています", "会社で働いています"),
    ("でんわをかけます", "電話をかけます"),
    ("しごとがおわりました", "仕事が終わりました"),
    ("じかんがありません", "時間がありません"),
    ("すこしまってください", "少し待ってください"),
    ("もういちどおねがいします", "もう一度お願いします"),
    ("にほんごのべんきょうをします", "日本語の勉強をします"),
    (
        "あたらしいぱそこんをかいました",
        "新しいパソコンを買いました",
    ),
    ("あしたのてんきをしらべます", "明日の天気を調べます"),
    ("としょかんでほんをかります", "図書館で本を借ります"),
    ("かいものにいきます", "買い物に行きます"),
    ("どうぞよろしく", "どうぞよろしく"),
    ("おなかがすきました", "お腹が空きました"),
    (
        "きょうのよていをおしえてください",
        "今日の予定を教えてください",
    ),
    ("ちかくのこうえんをさんぽします", "近くの公園を散歩します"),
    ("にちようびにえいがをみます", "日曜日に映画を見ます"),
    ("ゆうびんきょくにいきます", "郵便局に行きます"),
    ("わたしはがくせいです", "私は学生です"),
    ("ともだちとあそびます", "友達と遊びます"),
    ("きょうもいちにちがんばります", "今日も一日頑張ります"),
    (
        "きょうはいいてんきなのでさんぽにいきます",
        "今日はいい天気なので散歩に行きます",
    ),
];

// 最良候補が期待から外れる例も、期待・実際を分けて固定する。
const KNOWN_MISSES: &[(&str, &str, &str)] = &[
    ("きかいかこうじょう", "機械化工場", "機械加工上"),
    (
        "よろしくおねがいします",
        "よろしくお願いします",
        "よろしくおねがいします",
    ),
    (
        "あさごはんをたべます",
        "朝ご飯を食べます",
        "朝ごはんを食べます",
    ),
    ("きのうはあめでした", "昨日は雨でした", "機能は雨でした"),
    ("しゃしんをとります", "写真を撮ります", "写真を取ります"),
    (
        "かんじにへんかんします",
        "漢字に変換します",
        "感じに変換します",
    ),
    (
        "おいしいりょうりをつくります",
        "おいしい料理を作ります",
        "美味しい料理を作ります",
    ),
    (
        "きょうはいいてんきなのでさんぽにいきますこうえんでともだちといっしょにあそびますかえりにほんやであたらしいほんをかいます",
        "今日はいい天気なので散歩に行きます公園で友達と一緒に遊びます帰りに本屋で新しい本を買います",
        "今日はいい天気なので散歩に行きます公演で友達と一緒に遊びます帰りに本屋で新しい本を買います",
    ),
];

const SEGMENT_EXAMPLES: &[(&str, &[&str])] = &[
    (
        "わたしのなまえはなかのです",
        &["わたしの", "なまえは", "なかのです"],
    ),
    (
        "にほんごをにゅうりょくする",
        &["にほんごを", "にゅうりょくする"],
    ),
    ("でんしゃにのります", &["でんしゃに", "のります"]),
    ("わたしはがくせいです", &["わたしは", "がくせいです"]),
    ("すんでいます", &["すんでいます"]),
    ("たべてくる", &["たべてくる"]),
    ("まってください", &["まってください"]),
    ("たべそうです", &["たべそうです"]),
    ("きかいかする", &["きかいかする"]),
    ("みてごらん", &["みてごらん"]),
    (
        "さんさつのほんをかいました",
        &["さんさつの", "ほんを", "かいました"],
    ),
    ("おちゃをのみます", &["おちゃを", "のみます"]),
    ("とうきょうとちじ", &["とうきょうとちじ"]),
    ("きかいかこうじょう", &["きかいかこうじょう"]),
    (
        "にほんごがっこうにいきます",
        &["にほんごがっこうに", "いきます"],
    ),
];

// 期待する区切りと実際の区切りを分け、簡易規則の限界も固定する。
const KNOWN_SEGMENT_MISSES: &[(&str, &[&str], &[&str])] = &[
    (
        "きょうはいいてんきですね",
        &["きょうは", "いい", "てんきですね"],
        &["きょうは", "いいてんきですね"],
    ),
    (
        "にゅうりょくできる",
        &["にゅうりょくできる"],
        &["にゅうりょく", "できる"],
    ),
];

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_sushi_returns_emoji_separately() {
    let dictionary = real_dictionary();
    let result = run(&dictionary, "すし");
    let expected = [
        "寿司", "すし", "鮨", "寿し", "スシ", "鮓", "す氏", "巣し", "す師", "酢し",
    ];
    assert_eq!(result.candidates, expected);
    assert_eq!(result.segments.len(), 1);
    assert_eq!(result.segments[0].reading, "すし");
    assert_eq!(result.segments[0].candidates, expected);
    assert_eq!(result.segments[0].emoji, ["🍣"]);
    for segmentation in [
        Automatic,
        Segmentation::Exact(&[]),
        Segmentation::ResegmentTail(&[]),
    ] {
        let result = convert(
            &dictionary,
            &UserDictionary::default(),
            &ConversionRequest::new("すし", segmentation, 1).unwrap(),
        );
        assert_eq!(result.candidates, ["寿司"]);
        assert_eq!(result.segments[0].candidates, ["寿司"]);
        assert!(result.segments[0].emoji.is_empty());
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_emoji_preserve_all_rows_in_order() {
    let dictionary = real_dictionary();
    let examples: &[(&str, &[&str])] = &[
        (
            "わらい",
            &[
                "笑い",
                "咲い",
                "わらい",
                "嗤い",
                "笑異",
                "笑居",
                "笑胃",
                "笑意",
                "笑李",
                "嘲笑い",
            ],
        ),
        (
            "かお",
            &[
                "顔", "買お", "かお", "カオ", "飼お", "か御", "花緒", "加尾", "家お", "華緒",
            ],
        ),
    ];
    assert_eq!(dictionary.emoji("わらい").collect::<Vec<_>>(), ["😁", "😂"]);
    assert_eq!(dictionary.emoji("かお").count(), 200);
    assert_eq!(
        dictionary.emoji("かお").take(10).collect::<Vec<_>>(),
        ["☠️", "☹️", "☺️", "🌚", "🌛", "🌜️", "🌝", "🌞", "🌬️", "🎅"]
    );
    for &(reading, expected) in examples {
        let result = run(&dictionary, reading);
        assert_eq!(result.candidates, expected);
        assert_eq!(result.segments.len(), 1);
        let segment = &result.segments[0];
        if reading == "かお" {
            assert_eq!(segment.emoji.len(), 200);
        }
        assert_eq!(segment.candidates, expected);
        assert_eq!(segment.emoji, dictionary.emoji(reading).collect::<Vec<_>>());
        let result = convert(
            &dictionary,
            &UserDictionary::default(),
            &ConversionRequest::new(reading, Automatic, 1).unwrap(),
        );
        assert_eq!(result.segments[0].candidates, [expected[0]]);
        assert!(result.segments[0].emoji.is_empty());
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_emoji_have_no_skin_tone_modifiers() {
    let dictionary = real_dictionary();
    for reading in ["て", "かお", "おんな", "おとこ"] {
        let emojis = dictionary.emoji(reading).collect::<Vec<_>>();
        assert!(
            !emojis.is_empty(),
            "読み「{reading}」の絵文字がありません。"
        );
        for emoji in emojis {
            assert!(
                !emoji
                    .chars()
                    .any(|c| ('\u{1f3fb}'..='\u{1f3ff}').contains(&c)),
                "読み「{reading}」の絵文字「{emoji}」に肌の色の修飾が含まれています。"
            );
        }
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_emoji_require_exact_bunsetsu_readings() {
    let dictionary = real_dictionary();
    let automatic = run(&dictionary, "すしをたべた");
    assert_eq!(automatic.segments.len(), 2);
    let expected: &[(&str, &[&str])] = &[
        (
            "すしを",
            &[
                "寿司を",
                "すしを",
                "鮨を",
                "寿しを",
                "スシを",
                "鮓を",
                "す師を",
                "す士を",
                "す氏を",
                "巣師を",
            ],
        ),
        (
            "たべた",
            &[
                "食べた",
                "たべた",
                "たベタ",
                "多部田",
                "給田",
                "多辺田",
                "他ベタ",
                "食べ他",
                "多ベタ",
                "田部田",
            ],
        ),
    ];
    for (segment, &(reading, candidates)) in automatic.segments.iter().zip(expected) {
        assert_eq!(segment.reading, reading);
        assert_eq!(segment.candidates, candidates);
        assert!(segment.emoji.is_empty());
    }
    for segmentation in [Segmentation::Exact(&[2]), Segmentation::ResegmentTail(&[2])] {
        let result = convert(
            &dictionary,
            &UserDictionary::default(),
            &ConversionRequest::new("すしをたべた", segmentation, DEFAULT_LIMIT).unwrap(),
        );
        assert_eq!(result.candidates, automatic.candidates);
        assert_eq!(result.segments[0].reading, "すし");
        assert_eq!(result.segments[0].emoji, ["🍣"]);
        assert!(!result.segments[0].candidates.contains(&"🍣".to_owned()));
        assert_eq!(result.segments[0].candidates.len(), DEFAULT_LIMIT);
        assert!(
            result.segments[1..].iter().all(
                |segment| segment.emoji.is_empty() && segment.candidates.len() <= DEFAULT_LIMIT
            )
        );
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_bunsetsu_readings() {
    let dictionary = real_dictionary();
    let mut misses = Vec::new();
    for &(reading, expected) in SEGMENT_EXAMPLES {
        let result = run(&dictionary, reading);
        let actual: Vec<_> = result
            .segments
            .into_iter()
            .map(|segment| segment.reading)
            .collect();
        if actual != expected {
            misses.push((reading, expected, actual));
        }
    }
    assert!(misses.is_empty(), "期待と異なる文節: {misses:#?}");
    for &(reading, expected, actual) in KNOWN_SEGMENT_MISSES {
        assert_ne!(expected, actual);
        let result = run(&dictionary, reading);
        assert_eq!(
            result
                .segments
                .iter()
                .map(|segment| segment.reading.as_str())
                .collect::<Vec<_>>(),
            actual,
            "reading={reading}, expected={expected:?}"
        );
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_sentence_ending_question_mark_segment_candidates() {
    let dictionary = real_dictionary();
    let result = convert(
        &dictionary,
        &UserDictionary::default(),
        &ConversionRequest::new("きょうはいいてんきですか？", Automatic, DEFAULT_LIMIT).unwrap(),
    );
    let segment = result.segments.last().unwrap();
    assert_eq!(segment.reading, "？");
    let expected = ["？".to_string(), "?".to_string()];
    assert_eq!(segment.candidates.get(..2), Some(expected.as_slice()));
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_examples_and_known_misses() {
    let dictionary = real_dictionary();
    assert!(EXAMPLES.len() >= 15);
    let mut misses = Vec::new();
    for &(reading, expected) in EXAMPLES {
        let result = run(&dictionary, reading);
        if result.candidates[0] != expected {
            misses.push((reading, expected, result.candidates[0].clone()));
        }
        assert_whole_path(&result);
        for segment in result.segments {
            assert!(segment.candidates.contains(&segment.reading));
            assert!(segment.candidates.len() <= DEFAULT_LIMIT);
        }
    }
    assert!(misses.is_empty(), "期待と異なる例: {misses:#?}");
    for &(reading, expected, actual) in KNOWN_MISSES {
        assert_ne!(expected, actual);
        let result = run(&dictionary, reading);
        assert_eq!(
            result.candidates[0], actual,
            "reading={reading}, expected={expected}"
        );
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_symbol_candidates_prefer_full_width_then_half_width() {
    let dictionary = real_dictionary();
    let symbols: Vec<_> = ('!'..='~').filter(char::is_ascii_punctuation).collect();
    assert_eq!(symbols.len(), 32);
    let mut misses = Vec::new();
    for symbol in symbols {
        let full_width = if symbol == '~' {
            '\u{301C}'
        } else {
            char::from_u32(u32::from(symbol) + 0xFEE0).unwrap()
        };
        let expected = [full_width.to_string(), symbol.to_string()];
        for reading in [&expected[1], &expected[0]] {
            let result = run(&dictionary, reading);
            if result.candidates.get(..2) != Some(expected.as_slice()) {
                misses.push((reading.clone(), expected.clone(), result.candidates));
            }
        }
    }
    assert!(misses.is_empty(), "期待と異なる記号候補: {misses:#?}");
    let examples: &[(&str, &[&str])] = &[
        (
            "きょうはいいてんきですか?",
            &[
                "今日はいい天気ですか？",
                "今日はいい天気ですか?",
                "今日は良い天気ですか？",
                "きょうはいい天気ですか？",
            ],
        ),
        (
            "きょうはいいてんきですか？",
            &[
                "今日はいい天気ですか？",
                "今日はいい天気ですか?",
                "今日は良い天気ですか？",
                "きょうはいい天気ですか？",
            ],
        ),
        ("?", &["？", "?"]),
        ("？", &["？", "?"]),
        ("!", &["！", "!"]),
        ("(", &["（", "("]),
        (
            "ほんとう!?",
            &["本当！？", "本当!?", "ほんとう！？", "本島！？"],
        ),
    ];
    for &(reading, expected) in examples {
        let result = run(&dictionary, reading);
        assert!(
            result.candidates.len() >= expected.len(),
            "reading={reading}"
        );
        assert_eq!(
            &result.candidates[..expected.len()],
            expected,
            "reading={reading}"
        );
        if reading.len() == 1 {
            assert_eq!(result.candidates, expected, "reading={reading}");
        }
    }
}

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

fn regression_readings() -> Vec<String> {
    // 例文・既知の不一致・文節例に、絵文字の確認に使う読みを加える。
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
fn function_word_readings_preserve_top_candidates() {
    let dictionary = real_dictionary();
    let user = UserDictionary::new(
        SHORT_WORDS
            .iter()
            .map(|&(reading, surface)| UserEntry::new(reading, surface).unwrap()),
    );
    let mut misses = Vec::new();
    let readings = regression_readings();
    for reading in readings {
        let request = ConversionRequest::new(&reading, Automatic, DEFAULT_LIMIT).unwrap();
        let before = convert(&dictionary, &UserDictionary::default(), &request);
        let after = convert(&dictionary, &user, &request);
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

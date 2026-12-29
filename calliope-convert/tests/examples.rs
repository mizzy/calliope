use calliope_convert::{
    ConversionRequest, DEFAULT_LIMIT, MAX_EMOJI_PER_READING, Segmentation, convert,
};
use calliope_dict::Dictionary;

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_sushi_appends_emoji_after_all_existing_candidates() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
    let result = convert(
        &dictionary,
        &ConversionRequest::new("すし", Segmentation::Automatic, DEFAULT_LIMIT).unwrap(),
    );
    let expected = [
        "寿司", "すし", "鮨", "寿し", "スシ", "鮓", "す氏", "巣し", "す師", "酢し",
    ];
    assert_eq!(result.candidates, expected);
    assert_eq!(result.segments.len(), 1);
    assert_eq!(result.segments[0].reading, "すし");
    assert_eq!(result.segments[0].candidates.last().unwrap(), "🍣");
    assert_eq!(&result.segments[0].candidates[..expected.len()], expected);
    assert_eq!(result.segments[0].candidates.len(), expected.len() + 1);
    for segmentation in [
        Segmentation::Automatic,
        Segmentation::Exact(&[]),
        Segmentation::ResegmentTail(&[]),
    ] {
        let result = convert(
            &dictionary,
            &ConversionRequest::new("すし", segmentation, 1).unwrap(),
        );
        assert_eq!(result.candidates, ["寿司"]);
        assert_eq!(result.segments[0].candidates, ["寿司"]);
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_emoji_order_and_limit() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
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
        let result = convert(
            &dictionary,
            &ConversionRequest::new(reading, Segmentation::Automatic, DEFAULT_LIMIT).unwrap(),
        );
        assert_eq!(result.candidates, expected);
        assert_eq!(result.segments.len(), 1);
        let candidates = &result.segments[0].candidates;
        if reading == "かお" {
            // READMEの「10個まで」を固定するため、通常候補10件と絵文字10個の合計を検証する。
            assert_eq!(candidates.len(), 20);
        }
        assert_eq!(&candidates[..DEFAULT_LIMIT], expected);
        let emoji = dictionary
            .emoji(reading)
            .take(MAX_EMOJI_PER_READING)
            .collect::<Vec<_>>();
        assert_eq!(&candidates[DEFAULT_LIMIT..], emoji);
        let result = convert(
            &dictionary,
            &ConversionRequest::new(reading, Segmentation::Automatic, 1).unwrap(),
        );
        assert_eq!(result.segments[0].candidates, [expected[0]]);
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_emoji_have_no_skin_tone_modifiers() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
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
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
    let automatic = convert(
        &dictionary,
        &ConversionRequest::new("すしをたべた", Segmentation::Automatic, DEFAULT_LIMIT).unwrap(),
    );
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
    }
    for segmentation in [Segmentation::Exact(&[2]), Segmentation::ResegmentTail(&[2])] {
        let result = convert(
            &dictionary,
            &ConversionRequest::new("すしをたべた", segmentation, DEFAULT_LIMIT).unwrap(),
        );
        assert_eq!(result.candidates, automatic.candidates);
        assert_eq!(result.segments[0].reading, "すし");
        assert_eq!(result.segments[0].candidates.last().unwrap(), "🍣");
        assert_eq!(result.segments[0].candidates.len(), DEFAULT_LIMIT + 1);
        assert!(
            result.segments[1..]
                .iter()
                .all(|segment| segment.candidates.len() <= DEFAULT_LIMIT)
        );
    }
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
fn real_dictionary_bunsetsu_readings() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
    let mut misses = Vec::new();
    for &(reading, expected) in SEGMENT_EXAMPLES {
        let result = convert(
            &dictionary,
            &ConversionRequest::new(reading, Segmentation::Automatic, DEFAULT_LIMIT).unwrap(),
        );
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
        let result = convert(
            &dictionary,
            &ConversionRequest::new(reading, Segmentation::Automatic, DEFAULT_LIMIT).unwrap(),
        );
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
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
    let result = convert(
        &dictionary,
        &ConversionRequest::new(
            "きょうはいいてんきですか？",
            Segmentation::Automatic,
            DEFAULT_LIMIT,
        )
        .unwrap(),
    );
    let segment = result.segments.last().unwrap();
    assert_eq!(segment.reading, "？");
    let expected = ["？".to_string(), "?".to_string()];
    assert_eq!(segment.candidates.get(..2), Some(expected.as_slice()));
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_examples_and_known_misses() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
    assert!(EXAMPLES.len() >= 15);
    let mut misses = Vec::new();
    for &(reading, expected) in EXAMPLES {
        let result = convert(
            &dictionary,
            &ConversionRequest::new(reading, Segmentation::Automatic, DEFAULT_LIMIT).unwrap(),
        );
        if result.candidates[0] != expected {
            misses.push((reading, expected, result.candidates[0].clone()));
        }
        assert_eq!(
            result
                .segments
                .iter()
                .map(|segment| segment.candidates[0].as_str())
                .collect::<String>(),
            result.candidates[0]
        );
        for segment in result.segments {
            assert!(segment.candidates.contains(&segment.reading));
            let emoji = dictionary.emoji(&segment.reading).collect::<Vec<_>>();
            // 絵文字は通常候補とは別枠で読みごとの上限まで追加できる。
            assert!(
                segment.candidates.len() <= DEFAULT_LIMIT + emoji.len().min(MAX_EMOJI_PER_READING)
            );
            // 先頭から絵文字が現れるまでの通常候補はDEFAULT_LIMIT件以内に収める。
            assert!(
                segment
                    .candidates
                    .iter()
                    .take_while(|candidate| !emoji.contains(&candidate.as_str()))
                    .count()
                    <= DEFAULT_LIMIT
            );
        }
    }
    assert!(misses.is_empty(), "期待と異なる例: {misses:#?}");
    for &(reading, expected, actual) in KNOWN_MISSES {
        assert_ne!(expected, actual);
        let result = convert(
            &dictionary,
            &ConversionRequest::new(reading, Segmentation::Automatic, DEFAULT_LIMIT).unwrap(),
        );
        assert_eq!(
            result.candidates[0], actual,
            "reading={reading}, expected={expected}"
        );
    }
}

#[test]
#[ignore = "実辞書が必要です。make testで実行してください。"]
fn real_dictionary_symbol_candidates_prefer_full_width_then_half_width() {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    let dictionary = Dictionary::load(path).unwrap();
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
            let result = convert(
                &dictionary,
                &ConversionRequest::new(reading, Segmentation::Automatic, DEFAULT_LIMIT).unwrap(),
            );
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
        let result = convert(
            &dictionary,
            &ConversionRequest::new(reading, Segmentation::Automatic, DEFAULT_LIMIT).unwrap(),
        );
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

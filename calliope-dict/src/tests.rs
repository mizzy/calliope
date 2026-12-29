use super::{Dictionary, ENTRY_SIZE, Entry, HEADER_SIZE, READING_SIZE, build};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "calliope-dict-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let fixture = Self(path);
        for index in 0..10 {
            fixture.write(&format!("dictionary{index:02}.txt"), "");
        }
        fixture.write(
            "dictionary00.txt",
            "あい\t1\t0\t-12\t試作甲\nあ\t0\t1\t20\t試作乙\nあいう\t0\t0\t30\t試作丙\na\t1\t1\t40\t試作丁\n😀\t1\t1\t50\t試作戊\n",
        );
        fixture.write("dictionary09.txt", "あい\t0\t1\t15\t試作己\n");
        fixture.write("connection_single_column.txt", "2\n0\n-7\n13\n32767\n");
        fixture.write("id.def", "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n");
        fixture.write("emoji_data.tsv", "");
        fixture
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }

    fn output(&self) -> PathBuf {
        self.0.join("test.dict")
    }

    fn bytes(&self) -> Vec<u8> {
        build(&self.0, self.output()).unwrap();
        fs::read(self.output()).unwrap()
    }

    fn load(&self) -> Dictionary {
        self.bytes();
        Dictionary::load(self.output()).unwrap()
    }

    fn reject(&self, bytes: &[u8]) {
        fs::write(self.output(), bytes).unwrap();
        assert!(Dictionary::load(self.output()).is_err());
    }

    fn source_error(&self, file: &str, line: usize) {
        let error = build(&self.0, self.output()).unwrap_err().to_string();
        assert!(error.contains(&format!("{file}:{line}")), "{error}");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn number(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

fn set_number(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn v3_layout_matches_golden_bytes() {
    let fixture = Fixture::new();
    fixture.write(
        "dictionary00.txt",
        "うえ\t1\t0\t33\tUV\nい\t0\t1\t22\t試作\na\t1\t0\t-4660\txy\na\t0\t1\t257\tZ\n",
    );
    fixture.write("dictionary09.txt", "");
    fixture.write(
        "connection_single_column.txt",
        &format!("5\n0\n-7\n13\n32767\n{}", "0\n".repeat(21)),
    );
    fixture.write(
        "id.def",
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n2 名詞,サ変接続,*,*,*,*,*\n3 動詞,自立,*,*,サ変・スル,基本形,*\n4 名詞,接尾,サ変接続,*,*,*,化\n",
    );
    let bytes = fixture.bytes();

    // v3の仕様を固定するため、サイズと期待値を実装側の定数から導出しない。
    let header: [u8; 52] = [
        b'C', b'L', b'P', b'E', b'D', b'I', b'C', b'T', 3, 0, 0, 0, // バージョン
        3, 0, 0, 0, // 読み数
        4, 0, 0, 0, // 候補数
        10, 0, 0, 0, // 読み文字列のバイト数
        11, 0, 0, 0, // 表記文字列のバイト数
        5, 0, 0, 0, // 品詞数
        6, 0, 0, 0, // 最長読みのバイト数
        0, 0, 0, 0, // 絵文字の読み数
        0, 0, 0, 0, // 絵文字数
        0, 0, 0, 0, // 絵文字の読み文字列のバイト数
        0, 0, 0, 0, // 絵文字文字列のバイト数
    ];
    assert_eq!(&bytes[..52], &header);

    // 最初の読みはaで、候補は2件。
    let reading: [u8; 16] = [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0];
    assert_eq!(&bytes[52..68], &reading);

    // 読み索引3件の直後。表記xy、lid=1、rid=0、cost=-4660。
    let entry: [u8; 14] = [0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0xcc, 0xed];
    assert_eq!(&bytes[100..114], &entry);
    assert_eq!(bytes.len(), 232);
    assert_eq!(&bytes[177..185], &[0, 0, 0xf9, 0xff, 13, 0, 0xff, 0x7f]);
    assert_eq!(&bytes[185..227], &[0; 42]);
    // 行列の直後。0=BOS/EOS、1=一般名詞、7=サ変名詞、8=する動詞、9=サ変接尾辞。
    assert_eq!(&bytes[227..], &[0, 1, 7, 8, 9]);
}

#[test]
fn emoji_readings_accept_only_hiragana_and_prolonged_sound_marks() {
    let fixture = Fixture::new();
    fixture.write(
        "emoji_data.tsv",
        concat!(
            "# コメントは列数を検証しない\n",
            "1F363\t🍣\t  すし すーし ぁゖー ok ! ＯＫ １２ スシ すし! ゝ ゞ ゟ ゗ \u{3040} か\u{3099}\t\t寿司\t\tE0.6\n",
        ),
    );
    let dict = fixture.load();
    for reading in ["すし", "すーし", "ぁゖー"] {
        assert_eq!(dict.emoji(reading).collect::<Vec<_>>(), ["🍣"]);
    }
    for reading in [
        "",
        "す",
        "し",
        "すしを",
        "ok",
        "!",
        "ＯＫ",
        "１２",
        "スシ",
        "すし!",
        "ゝ",
        "ゞ",
        "ゟ",
        "゗",
        "\u{3040}",
        "か\u{3099}",
    ] {
        assert_eq!(dict.emoji(reading).count(), 0, "{reading}");
    }
    assert_eq!(dict.lookup("すし").count(), 0);
    assert_eq!(dict.common_prefixes("すし").count(), 0);
}

#[test]
fn emoji_preserve_utf8_source_order_duplicates_and_all_entries() {
    let fixture = Fixture::new();
    let expected = [
        "🍣",
        "☠️",
        "👩‍💻",
        "😁",
        "😂",
        "😀",
        "🤣",
        "😃",
        "😄",
        "😅",
        "😆",
        "😇",
        "🍣",
    ];
    fixture.write(
        "emoji_data.tsv",
        &expected
            .iter()
            .enumerate()
            .map(|(index, emoji)| format!("{index:X}\t{emoji}\t かお えがお\t\t名前\t説明\tE0.6\n"))
            .collect::<String>(),
    );
    let dict = fixture.load();
    for reading in ["かお", "えがお"] {
        assert_eq!(dict.emoji(reading).collect::<Vec<_>>(), expected);
    }
    assert_eq!(dict.emoji("ないよみ").count(), 0);
    let bytes = fs::read(fixture.output()).unwrap();
    build(&fixture.0, fixture.output()).unwrap();
    assert_eq!(fs::read(fixture.output()).unwrap(), bytes);
}

#[test]
fn emoji_skin_tone_variants_are_skipped_without_removing_other_matches() {
    let fixture = Fixture::new();
    fixture.write(
        "emoji_data.tsv",
        concat!(
            "1F44D\t👍\tて\t\t手\t\tE0.6\n",
            "1F44D 1F3FB\t👍🏻\tて\t\t手\t\tE1.0\n",
            "1F44D 1F3FC\t👍🏼\tて\t\t手\t\tE1.0\n",
            "1F44D 1F3FD\t👍🏽\tて\t\t手\t\tE1.0\n",
            "1F44D 1F3FE\t👍🏾\tて\t\t手\t\tE1.0\n",
            "1F44D 1F3FF\t👍🏿\tて\t\t手\t\tE1.0\n",
            "1F469 1F3FD 200D 1F4BB\t👩🏽‍💻\tて\t\t手\t\tE4.0\n",
            "1F44B\t👋\tて\t\t手\t\tE0.6\n",
        ),
    );
    assert_eq!(fixture.load().emoji("て").collect::<Vec<_>>(), ["👍", "👋"]);
}

#[test]
fn empty_emoji_readings_do_not_use_other_columns_as_readings() {
    let fixture = Fixture::new();
    fixture.write("emoji_data.tsv", "1F363\t🍣\t  \t\tすし\tすし\tE0.6\n");
    assert_eq!(fixture.load().emoji("すし").count(), 0);
    fixture.write("emoji_data.tsv", "");
    assert_eq!(fixture.load().emoji("すし").count(), 0);
}

fn emoji_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write("dictionary00.txt", "");
    fixture.write("dictionary09.txt", "");
    fixture.write(
        "emoji_data.tsv",
        "1F600\t😀\tい あ\t\t笑顔\t\tE1.0\n263A FE0F\t☺️\tあ\t\t笑顔\t\tE0.6\n",
    );
    fixture
}

#[test]
fn emoji_sections_match_golden_bytes() {
    let fixture = emoji_fixture();
    let bytes = fixture.bytes();
    assert_eq!(
        &bytes[36..52],
        &[2, 0, 0, 0, 3, 0, 0, 0, 6, 0, 0, 0, 14, 0, 0, 0]
    );
    // ヘッダー52バイト、接続行列8バイト、品詞分類2バイトの直後。
    assert_eq!(
        &bytes[62..94],
        &[
            0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 1,
            0, 0, 0,
        ]
    );
    assert_eq!(
        &bytes[94..118],
        &[
            0, 0, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0, 6, 0, 0, 0, 10, 0, 0, 0, 4, 0, 0, 0,
        ]
    );
    assert_eq!(&bytes[118..], "あい😀☺️😀".as_bytes());
    let dict = Dictionary::load(fixture.output()).unwrap();
    assert_eq!(dict.emoji("あ").collect::<Vec<_>>(), ["😀", "☺️"]);
    assert_eq!(dict.emoji("い").collect::<Vec<_>>(), ["😀"]);
}

#[test]
fn corrupt_emoji_sections_are_rejected() {
    let fixture = emoji_fixture();
    let bytes = fixture.bytes();
    for offset in [36, 40, 44, 48] {
        for value in [0, u32::MAX] {
            let mut corrupt = bytes.clone();
            set_number(&mut corrupt, offset, value);
            fixture.reject(&corrupt);
        }
    }
    for (offset, value) in [
        (62, 1),
        (62, u32::MAX),
        (66, 0),
        (66, 2),
        (66, u32::MAX),
        (70, 1),
        (70, u32::MAX),
        (74, 0),
        (74, u32::MAX),
        (78, 0),
        (86, 0),
        (94, 1),
        (94, u32::MAX),
        (98, 0),
        (98, 3),
        (98, u32::MAX),
        (102, 0),
    ] {
        let mut corrupt = bytes.clone();
        set_number(&mut corrupt, offset, value);
        fixture.reject(&corrupt);
    }
    for offset in [118, 124] {
        let mut corrupt = bytes.clone();
        corrupt[offset] = 0xff;
        fixture.reject(&corrupt);
    }
    for readings in ["いあ", "ああ", "アイ"] {
        let mut corrupt = bytes.clone();
        corrupt[118..124].copy_from_slice(readings.as_bytes());
        fs::write(fixture.output(), &corrupt).unwrap();
        let error = Dictionary::load(fixture.output())
            .err()
            .unwrap()
            .to_string();
        if readings == "アイ" {
            assert_eq!(error, "Invalid emoji reading characters");
        }
    }
    for end in 62..bytes.len() {
        fixture.reject(&bytes[..end]);
    }
    let mut corrupt = bytes;
    corrupt.push(0);
    fixture.reject(&corrupt);
}

#[test]
fn invalid_utf8_emoji_source_names_file_and_line() {
    let fixture = Fixture::new();
    fs::write(fixture.0.join("emoji_data.tsv"), b"#\n\xff\n").unwrap();
    fixture.source_error("emoji_data.tsv", 2);
}

#[test]
fn sahen_and_suru_classes_use_subcategory_and_conjugation_type() {
    let fixture = Fixture::new();
    let categories = [
        ("BOS/EOS,*,*,*,*,*,*", 0, false),
        ("名詞,一般,*,*,*,*,*", 1, true),
        ("名詞,サ変接続,*,*,*,*,*", 7, true),
        ("名詞,サ変接続,*,*,*,*,入力", 7, true),
        ("動詞,自立,*,*,サ変・スル,基本形,*", 8, false),
        ("動詞,自立,*,*,サ変・スル,連用形,する", 8, false),
        ("動詞,自立,*,*,サ変・ズル,基本形,*", 3, false),
        ("動詞,非自立,*,*,サ変・スル,基本形,*", 5, false),
        ("動詞,接尾,*,*,サ変・スル,基本形,*", 5, false),
        ("形容詞,自立,*,*,サ変・スル,基本形,*", 3, false),
        ("名詞,一般,*,*,サ変・スル,*,*", 2, true),
        ("名詞,接尾,サ変接続,*,*,*,化", 9, false),
        ("名詞,接尾,一般,*,*,*,たち", 5, false),
    ];
    let dimension = categories.len();
    fixture.write(
        "connection_single_column.txt",
        &format!("{dimension}\n{}", "0\n".repeat(dimension * dimension)),
    );
    fixture.write(
        "id.def",
        &categories
            .iter()
            .enumerate()
            .map(|(id, (category, _, _))| format!("{id} {category}\n"))
            .collect::<String>(),
    );
    let dict = fixture.load();
    for (id, (_, expected, noun)) in categories.iter().enumerate() {
        let class = dict.pos_class(id as u16).unwrap();
        assert_eq!(class as u8, *expected);
        assert_eq!(class.is_noun(), *noun);
    }
}

#[test]
fn pos_classes_round_trip_and_invalid_ids_are_rejected() {
    use super::PosClass;
    let fixture = Fixture::new();
    let dict = fixture.load();
    assert_eq!(dict.pos_class(0).unwrap(), PosClass::BosEos);
    assert_eq!(dict.pos_class(1).unwrap(), PosClass::GeneralNoun);
    assert_eq!(dict.general_noun_id(), 1);
    assert!(dict.pos_class(2).is_err());
    assert!(dict.pos_class(u16::MAX).is_err());
}

#[test]
fn pos_lexeme_can_contain_a_quoted_comma_as_in_mozc() {
    let fixture = Fixture::new();
    fixture.write(
        "connection_single_column.txt",
        &format!("3\n{}", "0\n".repeat(9)),
    );
    fixture.write(
        "id.def",
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n2 記号,読点,*,*,*,*,\",\"\n",
    );
    assert_eq!(
        fixture.load().pos_class(2).unwrap(),
        super::PosClass::Symbol
    );
}

#[test]
fn general_noun_id_uses_only_the_plain_category_even_after_lexicalised_ids() {
    use super::PosClass;
    let fixture = Fixture::new();
    fixture.write(
        "connection_single_column.txt",
        &format!("3\n{}", "0\n".repeat(9)),
    );
    for lexicalised in [
        "名詞,一般,*,*,*,*,あと",
        "名詞,一般,*,*,*,*,\",\"",
        "名詞,一般,特殊,*,*,*,*",
        "名詞,一般,*,特殊,*,*,*",
        "名詞,一般,*,*,特殊,*,*",
        "名詞,一般,*,*,*,特殊,*",
    ] {
        fixture.write(
            "id.def",
            &format!("0 BOS/EOS,*,*,*,*,*,*\n1 {lexicalised}\n2 名詞,一般,*,*,*,*,*\n"),
        );
        let dict = fixture.load();
        assert_eq!(dict.general_noun_id(), 2, "{lexicalised}");
        assert_eq!(dict.pos_class(1).unwrap(), PosClass::ContentNoun);
        assert_eq!(dict.pos_class(2).unwrap(), PosClass::GeneralNoun);
    }
}

#[test]
fn builder_requires_exactly_one_plain_general_noun_with_file_and_line() {
    let fixture = Fixture::new();
    fixture.write(
        "connection_single_column.txt",
        &format!("3\n{}", "0\n".repeat(9)),
    );
    fixture.write(
        "id.def",
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n2 名詞,一般,*,*,*,*,*\n",
    );
    fixture.source_error("id.def", 3);
    fixture.write(
        "id.def",
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,あと\n2 名詞,固有名詞,*,*,*,*,*\n",
    );
    fixture.source_error("id.def", 4);
}

#[test]
fn loader_requires_exactly_one_general_noun_class() {
    let fixture = Fixture::new();
    fixture.write(
        "connection_single_column.txt",
        &format!("3\n{}", "0\n".repeat(9)),
    );
    fixture.write(
        "id.def",
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n2 名詞,固有名詞,*,*,*,*,*\n",
    );
    let bytes = fixture.bytes();
    for classes in [[0, 2, 2], [0, 1, 1]] {
        let mut corrupt = bytes.clone();
        let start = corrupt.len() - 3;
        corrupt[start..].copy_from_slice(&classes);
        fixture.reject(&corrupt);
    }
}

#[test]
fn every_supported_pos_category_is_classified() {
    use super::PosClass;
    let fixture = Fixture::new();
    let categories = [
        ("BOS/EOS,*", PosClass::BosEos),
        ("名詞,一般", PosClass::GeneralNoun),
        ("名詞,サ変接続", PosClass::SahenNoun),
        ("名詞,固有名詞", PosClass::ContentNoun),
        ("名詞,数", PosClass::ContentNoun),
        ("名詞,代名詞", PosClass::ContentNoun),
        ("名詞,副詞可能", PosClass::ContentNoun),
        ("名詞,形容動詞語幹", PosClass::ContentNoun),
        ("名詞,接尾可能", PosClass::ContentNoun),
        ("名詞,ナイ形容詞語幹", PosClass::ContentNoun),
        ("名詞,引用文字列", PosClass::ContentNoun),
        ("名詞,接続詞的", PosClass::ContentNoun),
        ("名詞,動詞非自立的", PosClass::Functional),
        ("名詞,特殊", PosClass::Functional),
        ("動詞,自立", PosClass::ContentOther),
        ("形容詞,自立", PosClass::ContentOther),
        ("副詞,一般", PosClass::ContentOther),
        ("連体詞,*", PosClass::ContentOther),
        ("接続詞,*", PosClass::ContentOther),
        ("感動詞,*", PosClass::ContentOther),
        ("フィラー,*", PosClass::ContentOther),
        ("その他,間投", PosClass::ContentOther),
        ("接頭詞,名詞接続", PosClass::Prefix),
        ("助詞,格助詞", PosClass::Functional),
        ("助動詞,*", PosClass::Functional),
        ("動詞,非自立", PosClass::Functional),
        ("動詞,接尾", PosClass::Functional),
        ("形容詞,非自立", PosClass::Functional),
        ("形容詞,接尾", PosClass::Functional),
        ("名詞,非自立", PosClass::Functional),
        ("名詞,接尾", PosClass::Functional),
        ("記号,一般", PosClass::Symbol),
    ];
    let dimension = categories.len();
    fixture.write(
        "connection_single_column.txt",
        &format!("{dimension}\n{}", "0\n".repeat(dimension * dimension)),
    );
    fixture.write(
        "id.def",
        &categories
            .iter()
            .enumerate()
            .map(|(id, (text, _))| format!("{id} {text},*,*,*,*,*\n"))
            .collect::<String>(),
    );
    let dict = fixture.load();
    for (id, (_, expected)) in categories.iter().enumerate() {
        assert_eq!(dict.pos_class(id as u16).unwrap(), *expected);
    }
}

#[test]
fn unknown_noun_subcategory_is_rejected_with_file_line_and_category_error() {
    let fixture = Fixture::new();
    fixture.write(
        "connection_single_column.txt",
        &format!("3\n{}", "0\n".repeat(9)),
    );
    for subcategory in ["未定義", "*"] {
        fixture.write(
            "id.def",
            &format!(
                "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n2 名詞,{subcategory},*,*,*,*,*\n"
            ),
        );
        let error = build(&fixture.0, fixture.output()).unwrap_err().to_string();
        assert!(error.contains("id.def:3"), "{error}");
        assert!(error.contains("Unclassified POS category"), "{error}");
    }
}

#[test]
fn malformed_missing_and_duplicate_pos_ids_name_file_and_line() {
    let fixture = Fixture::new();
    for text in [
        "1 不明,一般,*,*,*,*,*",
        "1 動詞,不明,*,*,*,*,*",
        "1 形容詞,不明,*,*,*,*,*",
        "1 名詞",
        "x 名詞,一般,*,*,*,*,*",
        "2 名詞,一般,*,*,*,*,*",
        "0 名詞,一般,*,*,*,*,*",
        "1 BOS/EOS,*,*,*,*,*,*",
        "1 名詞,一般,*,*,*,*,* extra",
        "",
    ] {
        fixture.write("id.def", &format!("0 BOS/EOS,*,*,*,*,*,*\n{text}\n"));
        fixture.source_error("id.def", 2);
    }
    fixture.write("id.def", "0 BOS/EOS,*,*,*,*,*,*\n");
    fixture.source_error("id.def", 2);
    fixture.write(
        "id.def",
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n",
    );
    fixture.source_error("id.def", 3);
    fixture.write("id.def", "0 BOS/EOS,*,*,*,*,*,*\n1 助詞,格助詞,*,*,*,*,*\n");
    fixture.source_error("id.def", 3);
}

#[test]
fn invalid_pos_class_bytes_and_missing_general_noun_are_rejected() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    for (offset, value) in [
        (bytes.len() - 1, 255),
        (bytes.len() - 2, 1),
        (bytes.len() - 1, 0),
        (bytes.len() - 1, 5),
    ] {
        let mut corrupt = bytes.clone();
        corrupt[offset] = value;
        fixture.reject(&corrupt);
    }
}

#[test]
fn round_trip_preserves_entries_and_exact_matching() {
    let fixture = Fixture::new();
    let dict = fixture.load();
    assert_eq!(
        dict.lookup("あい").collect::<Vec<_>>(),
        [
            Entry {
                surface: "試作甲",
                lid: 1,
                rid: 0,
                cost: -12
            },
            Entry {
                surface: "試作己",
                lid: 0,
                rid: 1,
                cost: 15
            },
        ]
    );
    assert_eq!(dict.lookup("あ").count(), 1);
    assert_eq!(dict.lookup("あいう").count(), 1);
    assert_eq!(dict.lookup("a").count(), 1);
    assert_eq!(dict.lookup("😀").count(), 1);
    for reading in ["", "い", "あいうえ", "あいx"] {
        assert_eq!(dict.lookup(reading).count(), 0);
    }
}

#[test]
fn prefixes_include_all_entries_at_character_boundaries() {
    let fixture = Fixture::new();
    let dict = fixture.load();
    let matches: Vec<_> = dict
        .common_prefixes("あいうえ")
        .map(|(len, entry)| (len, entry.surface))
        .collect();
    assert_eq!(
        matches,
        [(3, "試作乙"), (6, "試作甲"), (6, "試作己"), (9, "試作丙")]
    );
    assert_eq!(dict.common_prefixes("😀あ").next().unwrap().0, 4);
    assert_eq!(dict.common_prefixes("aあ").next().unwrap().0, 1);
    assert_eq!(dict.common_prefixes("").count(), 0);
    assert_eq!(dict.common_prefixes("いあ").count(), 0);
    assert_eq!(
        dict.common_prefixes(&format!("あいう{}", "え".repeat(100)))
            .count(),
        4
    );
}

#[test]
fn connections_use_right_id_rows_and_reject_invalid_ids() {
    let fixture = Fixture::new();
    let dict = fixture.load();
    assert_eq!(dict.connection_cost(0, 0).unwrap(), 0);
    assert_eq!(dict.connection_cost(0, 1).unwrap(), -7);
    assert_eq!(dict.connection_cost(1, 0).unwrap(), 13);
    assert_eq!(dict.connection_cost(1, 1).unwrap(), i16::MAX);
    for (right, left) in [(2, 0), (0, 2), (u16::MAX, u16::MAX)] {
        assert!(dict.connection_cost(right, left).is_err());
    }
}

#[test]
fn empty_dictionary_has_no_matches() {
    let fixture = Fixture::new();
    fixture.write("dictionary00.txt", "");
    fixture.write("dictionary09.txt", "");
    let dict = fixture.load();
    assert_eq!(dict.lookup("").count(), 0);
    assert_eq!(dict.common_prefixes("あ").count(), 0);
    assert_eq!(dict.connection_cost(1, 0).unwrap(), 13);
}

#[test]
fn duplicate_entries_are_not_deduplicated() {
    let fixture = Fixture::new();
    fixture.write("dictionary01.txt", "あい\t1\t0\t-12\t試作甲\n");
    assert_eq!(fixture.load().lookup("あい").count(), 3);
}

#[test]
fn same_input_produces_identical_bytes() {
    let fixture = Fixture::new();
    let first = fixture.bytes();
    let other = fixture.0.join("other.dict");
    build(&fixture.0, &other).unwrap();
    assert_eq!(first, fs::read(other).unwrap());
}

#[test]
fn spelling_correction_entries_are_skipped() {
    let fixture = Fixture::new();
    fixture.write(
        "dictionary01.txt",
        "あい\t0\t1\t42\t試作補正\tSPELLING_CORRECTION\nあいえ\t0\t1\t43\t試作補正専用\tSPELLING_CORRECTION\n",
    );
    let dict = fixture.load();
    assert_eq!(dict.lookup("あい").count(), 2);
    assert_eq!(dict.lookup("あいえ").count(), 0);
    assert!(dict.lookup("あい").all(|entry| entry.surface != "試作補正"));
}

#[test]
fn unknown_sixth_field_is_rejected_with_file_and_line() {
    let fixture = Fixture::new();
    for annotation in [
        "UNKNOWN_FLAG",
        "",
        "spelling_correction",
        "SPELLING_CORRECTION\textra",
    ] {
        fixture.write(
            "dictionary02.txt",
            &format!("う\t0\t1\t2\t試作庚\nあい\t0\t1\t42\t試作補正\t{annotation}\n"),
        );
        fixture.source_error("dictionary02.txt", 2);
    }
}

#[test]
fn bad_magic_and_version_are_rejected() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    for offset in [0, 7, 8, 11] {
        let mut corrupt = bytes.clone();
        corrupt[offset] ^= 0xff;
        fixture.reject(&corrupt);
    }
}

#[test]
fn every_truncation_and_trailing_bytes_are_rejected() {
    let fixture = Fixture::new();
    let mut bytes = fixture.bytes();
    for end in 0..bytes.len() {
        fixture.reject(&bytes[..end]);
    }
    bytes.push(0);
    fixture.reject(&bytes);
}

#[test]
fn corrupt_section_sizes_and_maximum_reading_are_rejected() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    for offset in [12, 16, 20, 24, 28, 32] {
        for value in [0, u32::MAX] {
            let mut corrupt = bytes.clone();
            set_number(&mut corrupt, offset, value);
            fixture.reject(&corrupt);
        }
    }
}

#[test]
fn reading_offsets_and_entry_ranges_are_validated() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    for offset in [
        HEADER_SIZE,
        HEADER_SIZE + 4,
        HEADER_SIZE + 8,
        HEADER_SIZE + 12,
    ] {
        let mut corrupt = bytes.clone();
        set_number(&mut corrupt, offset, u32::MAX);
        fixture.reject(&corrupt);
    }
    let mut corrupt = bytes.clone();
    set_number(&mut corrupt, HEADER_SIZE + 12, 0);
    fixture.reject(&corrupt);
}

#[test]
fn surface_offsets_and_pos_ids_are_validated() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    let entries_start = HEADER_SIZE + number(&bytes, 12) * READING_SIZE;
    for offset in [entries_start, entries_start + 4] {
        let mut corrupt = bytes.clone();
        set_number(&mut corrupt, offset, u32::MAX);
        fixture.reject(&corrupt);
    }
    for offset in [entries_start + 8, entries_start + 10] {
        let mut corrupt = bytes.clone();
        corrupt[offset..offset + 2].copy_from_slice(&2_u16.to_le_bytes());
        fixture.reject(&corrupt);
    }
}

#[test]
fn invalid_utf8_and_partial_characters_are_rejected() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    let strings_start =
        HEADER_SIZE + number(&bytes, 12) * READING_SIZE + number(&bytes, 16) * ENTRY_SIZE;
    for offset in [strings_start, strings_start + number(&bytes, 20)] {
        let mut corrupt = bytes.clone();
        corrupt[offset] = 0xff;
        fixture.reject(&corrupt);
    }
    let mut corrupt = bytes.clone();
    set_number(&mut corrupt, HEADER_SIZE + READING_SIZE + 4, 2);
    fixture.reject(&corrupt);
    let mut corrupt = bytes.clone();
    let entries_start = HEADER_SIZE + number(&bytes, 12) * READING_SIZE;
    set_number(&mut corrupt, entries_start + 4, 2);
    fixture.reject(&corrupt);
}

#[test]
fn unsorted_readings_and_uncovered_strings_are_rejected() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    let strings_start =
        HEADER_SIZE + number(&bytes, 12) * READING_SIZE + number(&bytes, 16) * ENTRY_SIZE;
    let mut corrupt = bytes.clone();
    // 領域のサイズと文字境界を保ったまま、読みの並びを壊す。
    corrupt[strings_start + 1..strings_start + 4].copy_from_slice("ん".as_bytes());
    fixture.reject(&corrupt);
    let mut corrupt = bytes.clone();
    set_number(&mut corrupt, HEADER_SIZE + READING_SIZE, 0);
    fixture.reject(&corrupt);
}

#[test]
fn equal_adjacent_readings_are_rejected() {
    let fixture = Fixture::new();
    fixture.write("dictionary00.txt", "あ\t0\t1\t10\tX\nい\t1\t0\t20\tY\n");
    fixture.write("dictionary09.txt", "");
    let mut bytes = fixture.bytes();
    assert!(Dictionary::load(fixture.output()).is_ok());
    let strings_start =
        HEADER_SIZE + number(&bytes, 12) * READING_SIZE + number(&bytes, 16) * ENTRY_SIZE;
    assert_eq!(&bytes[strings_start..strings_start + 6], "あい".as_bytes());
    // 索引範囲、文字列領域の長さ、文字境界を維持し、隣接する読みだけを同じにする。
    bytes[strings_start + 3..strings_start + 6].copy_from_slice("あ".as_bytes());
    fixture.reject(&bytes);
}

#[test]
fn malformed_dictionary_lines_name_file_and_line() {
    let fixture = Fixture::new();
    for malformed in [
        "",
        "あ\t0\t0\t1",
        "あ\t0\t0\t1\t試作\textra",
        "あ\tx\t0\t1\t試作",
        "あ\t0\t-1\t1\t試作",
        "あ\t65536\t0\t1\t試作",
        "あ\t2\t0\t1\t試作",
        "あ\t0\t0\t32768\t試作",
        "あ\t0\t0\t-32769\t試作",
        "\t0\t0\t1\t試作",
        "あ\t0\t0\t1\t",
        "あ\t0\t0\t1\t試作\tSPELLING_CORRECTION\textra",
    ] {
        fixture.write(
            "dictionary03.txt",
            &format!("う\t0\t1\t2\t試作庚\n{malformed}\n"),
        );
        fixture.source_error("dictionary03.txt", 2);
    }
}

#[test]
fn malformed_emoji_lines_name_file_and_line() {
    let fixture = Fixture::new();
    for malformed in [
        "",
        "1F363",
        "1F363\t🍣",
        "1F363\t🍣\tすし",
        "1F363\t🍣\tすし\t\t寿司\t",
        "1F363\t\tすし\t\t寿司\t\tE0.6",
        "1F363\t🍣\tすし\t\t寿司\t\tE0.6\textra",
    ] {
        fixture.write("emoji_data.tsv", &format!("# コメント\n{malformed}\n"));
        fixture.source_error("emoji_data.tsv", 2);
    }
}

#[test]
fn missing_emoji_source_returns_an_error_with_file_name() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.0.join("emoji_data.tsv")).unwrap();
    assert!(
        build(&fixture.0, fixture.output())
            .unwrap_err()
            .to_string()
            .contains("emoji_data.tsv")
    );
}

#[test]
fn invalid_utf8_source_names_file_and_line() {
    let fixture = Fixture::new();
    fs::write(fixture.0.join("dictionary03.txt"), b"a\t0\t0\t1\tX\n\xff\n").unwrap();
    fixture.source_error("dictionary03.txt", 2);
}

#[test]
fn malformed_matrix_names_file_and_line() {
    let fixture = Fixture::new();
    for text in ["", "0\n", "65537\n", "-1\n", "x\n"] {
        fixture.write("connection_single_column.txt", text);
        fixture.source_error("connection_single_column.txt", 1);
    }
    for cost in ["32768", "-32769", "x", "", "1\t2"] {
        fixture.write(
            "connection_single_column.txt",
            &format!("2\n0\n{cost}\n0\n0\n"),
        );
        fixture.source_error("connection_single_column.txt", 3);
    }
    fixture.write("connection_single_column.txt", "2\n0\n0\n0\n");
    fixture.source_error("connection_single_column.txt", 5);
    fixture.write("connection_single_column.txt", "2\n0\n0\n0\n0\n0\n");
    fixture.source_error("connection_single_column.txt", 6);
}

#[test]
fn missing_source_and_dictionary_files_return_errors() {
    let fixture = Fixture::new();
    assert!(Dictionary::load(fixture.output()).is_err());
    fs::remove_file(fixture.0.join("dictionary04.txt")).unwrap();
    assert!(
        build(&fixture.0, fixture.output())
            .unwrap_err()
            .to_string()
            .contains("dictionary04.txt")
    );
}

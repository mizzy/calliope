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
fn v1_layout_matches_golden_bytes() {
    let fixture = Fixture::new();
    fixture.write(
        "dictionary00.txt",
        "うえ\t1\t0\t33\tUV\nい\t0\t1\t22\t試作\na\t1\t0\t-4660\txy\na\t0\t1\t257\tZ\n",
    );
    fixture.write("dictionary09.txt", "");
    let bytes = fixture.bytes();

    // v1の仕様を固定するため、サイズと期待値を実装側の定数から導出しない。
    let header: [u8; 36] = [
        b'C', b'L', b'P', b'E', b'D', b'I', b'C', b'T', 1, 0, 0, 0, // バージョン
        3, 0, 0, 0, // 読み数
        4, 0, 0, 0, // 候補数
        10, 0, 0, 0, // 読み文字列のバイト数
        11, 0, 0, 0, // 表記文字列のバイト数
        2, 0, 0, 0, // 品詞数
        6, 0, 0, 0, // 最長読みのバイト数
    ];
    assert_eq!(&bytes[..36], &header);

    // 最初の読みはaで、候補は2件。
    let reading: [u8; 16] = [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0];
    assert_eq!(&bytes[36..52], &reading);

    // 読み索引3件の直後。表記xy、lid=1、rid=0、cost=-4660。
    let entry: [u8; 14] = [0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0xcc, 0xed];
    assert_eq!(&bytes[84..98], &entry);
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

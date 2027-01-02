use crate::learning::{LearningFile, valid_reading, valid_text};
use calliope_convert::{ConversionRequest, LearnSegment, Segmentation, convert};
use calliope_dict::{
    Dictionary, build,
    user_dict::{UserDictionary, UserEntry, append_entry, remove_entry},
};
use proptest::{
    collection::vec,
    prelude::*,
    sample,
    test_runner::{FileFailurePersistence, RngAlgorithm, RngSeed, TestCaseResult, TestRunner},
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

fn random_config() -> ProptestConfig {
    let cases = match std::env::var_os("CALLIOPE_RANDOM_CASES") {
        Some(value) => value
            .to_str()
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|&value| value > 0)
            .unwrap_or_else(|| panic!("CALLIOPE_RANDOM_CASESには正の整数が必要: {value:?}")),
        None => 200,
    };
    ProptestConfig {
        cases,
        source_file: Some(file!()),
        rng_algorithm: RngAlgorithm::ChaCha,
        rng_seed: RngSeed::Fixed(0x4341_4C4C_494F_5045),
        failure_persistence: Some(Box::new(FileFailurePersistence::default())),
        max_shrink_time: 0,
        // u32::MAXは回数の4倍で打ち切るため、自動の上限を使わず最後まで縮める。
        max_shrink_iters: u32::MAX - 1,
        ..ProptestConfig::default()
    }
}

// proptest!は環境変数で設定を上書きするため、TestRunnerへ直接渡す。
fn check_random_inputs<S: Strategy>(strategy: S, property: impl Fn(S::Value) -> TestCaseResult) {
    let mut runner = TestRunner::new(random_config());
    if let Err(error) = runner.run(&strategy, property) {
        panic!("{error}");
    }
}

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "calliope-random-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn reading(maximum: usize) -> impl Strategy<Value = String> {
    vec(
        sample::select("あいうかがきしはんっゔー".chars().collect::<Vec<_>>()),
        1..=maximum,
    )
    .prop_map(|characters| characters.into_iter().collect())
}

fn surface(maximum: usize) -> impl Strategy<Value = String> {
    let character = prop_oneof![
        1 => sample::select(
            " /;\\\"#\t\n\r\u{3000}\u{a0}\u{2028}\u{85}\u{feff}\u{200d}\u{fe0f}\0\u{7f}"
                .chars()
                .collect::<Vec<_>>()
        ),
        1 => any::<char>(),
        1 => sample::select("\u{3099}👨👩🍣🇯🇵é".chars().collect::<Vec<_>>()),
        1 => sample::select("ABCxyz0189".chars().collect::<Vec<_>>()),
        2 => sample::select("漢字記者箸橋東京が".chars().collect::<Vec<_>>()),
    ];
    vec(character, 1..=maximum).prop_map(|characters| characters.into_iter().collect())
}

#[derive(Clone, Debug)]
struct DictionaryRow {
    reading: String,
    left_id: u16,
    right_id: u16,
    cost: i16,
    surface: String,
}

#[derive(Clone, Debug)]
struct DictionarySource {
    rows: Vec<DictionaryRow>,
    connections: [[i16; 3]; 3],
    emoji: Vec<(String, String)>,
}

fn dictionary_source() -> impl Strategy<Value = DictionarySource> {
    let row = (reading(3), 0u16..3, 0u16..3, any::<i16>(), surface(4)).prop_map(
        |(reading, left_id, right_id, cost, surface)| {
            let surface: String = surface
                .chars()
                .filter(|character| !matches!(character, '\t' | '\n' | '\r'))
                .collect();
            DictionaryRow {
                reading,
                left_id,
                right_id,
                cost,
                surface: if surface.is_empty() {
                    "字".into()
                } else {
                    surface
                },
            }
        },
    );
    (
        vec(row, 1..=30),
        any::<[[i16; 3]; 3]>(),
        vec(
            (reading(2), sample::select(&["🍣", "🍥", "🎌", "🌸"])),
            0..6,
        ),
    )
        .prop_map(|(rows, connections, emoji)| DictionarySource {
            rows,
            connections,
            emoji: emoji
                .into_iter()
                .map(|(reading, emoji)| (reading, emoji.to_owned()))
                .collect(),
        })
}

fn write_dictionary(directory: &Path, source: &DictionarySource) -> PathBuf {
    let mut files = vec![String::new(); 10];
    // ファイルをまたいだ順を保つため、行を順に10個へ分ける。
    for (index, row) in source.rows.iter().enumerate() {
        files[index * 10 / source.rows.len()] += &format!(
            "{}\t{}\t{}\t{}\t{}\n",
            row.reading, row.left_id, row.right_id, row.cost, row.surface
        );
    }
    for (index, text) in files.iter().enumerate() {
        fs::write(directory.join(format!("dictionary{index:02}.txt")), text).unwrap();
    }
    let costs: String = source
        .connections
        .iter()
        .flatten()
        .map(|cost| format!("{cost}\n"))
        .collect();
    fs::write(
        directory.join("connection_single_column.txt"),
        format!("3\n{costs}"),
    )
    .unwrap();
    fs::write(
        directory.join("id.def"),
        "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n2 名詞,サ変接続,*,*,*,*,*\n",
    )
    .unwrap();
    let emoji: String = source
        .emoji
        .iter()
        .map(|(reading, emoji)| format!("x\t{emoji}\t{reading}\t\t\t\t\n"))
        .collect();
    fs::write(directory.join("emoji_data.tsv"), emoji).unwrap();
    let path = directory.join("test.dict");
    build(directory, &path).unwrap();
    path
}

#[derive(Clone, Debug)]
enum LearningWord {
    Dictionary(sample::Index),
    Generated {
        reading: String,
        surface: String,
        changed: bool,
        user_entry: bool,
    },
}

fn learning_input() -> impl Strategy<Value = (DictionarySource, Vec<Vec<LearningWord>>)> {
    let word = prop_oneof![
        any::<sample::Index>().prop_map(LearningWord::Dictionary),
        (reading(4), surface(6), any::<bool>(), any::<bool>()).prop_map(
            |(reading, surface, changed, user_entry)| LearningWord::Generated {
                reading,
                surface,
                changed,
                user_entry,
            },
        ),
    ];
    (dictionary_source(), vec(vec(word, 1..=3), 1..=5))
}

#[derive(Clone, Debug)]
enum ByteEdit {
    Replace(usize, u8),
    Insert(usize, u8),
    Remove(usize),
    Truncate(usize),
}

fn byte_edit() -> impl Strategy<Value = ByteEdit> {
    prop_oneof![
        byte_replacement(),
        (any::<usize>(), any::<u8>()).prop_map(|(offset, byte)| ByteEdit::Insert(offset, byte)),
        any::<usize>().prop_map(ByteEdit::Remove),
        any::<usize>().prop_map(ByteEdit::Truncate),
    ]
}

fn byte_replacement() -> impl Strategy<Value = ByteEdit> {
    (any::<usize>(), any::<u8>()).prop_map(|(offset, byte)| ByteEdit::Replace(offset, byte))
}

fn apply_edits(original: &[u8], edits: &[ByteEdit]) -> Vec<u8> {
    let mut bytes = original.to_vec();
    for edit in edits {
        match *edit {
            ByteEdit::Replace(offset, byte) if !bytes.is_empty() => {
                let offset = offset % bytes.len();
                bytes[offset] = byte;
            }
            ByteEdit::Insert(offset, byte) => bytes.insert(offset % (bytes.len() + 1), byte),
            ByteEdit::Remove(offset) if !bytes.is_empty() => {
                bytes.remove(offset % bytes.len());
            }
            ByteEdit::Truncate(length) => bytes.truncate(length % (bytes.len() + 1)),
            _ => {}
        }
    }
    bytes
}

#[test]
fn learning_round_trip() {
    check_random_inputs(learning_input(), |(source, operations)| {
        let directory = Directory::new();
        let dictionary = Dictionary::load(write_dictionary(&directory.0, &source)).unwrap();
        let path = directory.0.join("learning.tsv");
        let mut file = LearningFile::new(Some(path.clone()), 0);
        let user = UserDictionary::new(operations.iter().flatten().filter_map(|word| match word {
            LearningWord::Generated {
                reading,
                surface,
                user_entry: true,
                ..
            } => Some(UserEntry::new(reading, surface).unwrap()),
            _ => None,
        }));
        let mut accepted = false;
        for (index, words) in operations.iter().enumerate() {
            let segments: Vec<_> = words
                .iter()
                .map(|word| match word {
                    LearningWord::Dictionary(index) => {
                        let row = index.get(&source.rows);
                        LearnSegment {
                            reading: row.reading.clone(),
                            surface: row.surface.clone(),
                            changed: true,
                        }
                    }
                    LearningWord::Generated {
                        reading,
                        surface,
                        changed,
                        ..
                    } => LearnSegment {
                        reading: reading.clone(),
                        surface: surface.clone(),
                        changed: *changed,
                    },
                })
                .collect();
            // サーバーの入口で弾く操作だけを飛ばし、残りは学習する。
            if !segments
                .iter()
                .all(|word| valid_reading(&word.reading) && valid_text(&word.surface))
            {
                continue;
            }
            accepted = true;
            let reading: String = segments.iter().map(|word| word.reading.as_str()).collect();
            file.data
                .learn(&dictionary, &user, &reading, &segments, index as u64 + 1);
        }
        prop_assert!(
            !accepted || !file.data.whole.is_empty() || !file.data.words.is_empty(),
            "受け付けた操作があるのに学習データが空のまま"
        );
        file.changed(1000, true);
        prop_assert!(path.is_file(), "学習データが保存されていない");
        let again = LearningFile::new(Some(path), 1001);
        prop_assert_eq!(again.data, file.data, "読み直すと学習データが変わる");
        Ok(())
    });
}

#[test]
fn user_dictionary_round_trip_and_removal() {
    let entries = vec(
        (reading(3), surface(6))
            .prop_map(|(reading, surface)| UserEntry::new(&reading, &surface).unwrap()),
        1..=6,
    );
    check_random_inputs((entries, 0usize..6), |(entries, removal_index)| {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        let mut bytes = Vec::new();
        for entry in &entries {
            let appended = append_entry(&bytes, entry);
            bytes.extend(appended);
        }
        fs::write(&path, &bytes).unwrap();
        let dictionary = UserDictionary::load(&path).unwrap();
        prop_assert_eq!(
            dictionary.invalid_line_count(),
            0,
            "保存した語が不正な行になる"
        );
        prop_assert_eq!(
            dictionary.entries().collect::<Vec<_>>(),
            entries.iter().collect::<Vec<_>>(),
            "読み直すと語や順序が変わる"
        );
        let removed = &entries[removal_index % entries.len()];
        let remaining = UserDictionary::read(&remove_entry(&bytes, removed).unwrap());
        prop_assert_eq!(
            remaining.invalid_line_count(),
            0,
            "削除すると不正な行ができる"
        );
        prop_assert_eq!(
            remaining.entries().collect::<Vec<_>>(),
            entries
                .iter()
                .filter(|entry| *entry != removed)
                .collect::<Vec<_>>(),
            "選んだ語以外も消えるか、選んだ語が残る"
        );
        for entry in &entries {
            prop_assert_eq!(
                dictionary
                    .lookup(entry.reading().as_str())
                    .collect::<Vec<_>>(),
                entries
                    .iter()
                    .filter(|other| other.reading() == entry.reading())
                    .collect::<Vec<_>>(),
                "ユーザー辞書の索引で語や順序が変わる"
            );
        }
        Ok(())
    });
}

#[test]
fn dictionary_indexes() {
    check_random_inputs(
        (dictionary_source(), vec(reading(4), 20)),
        |(source, mut queries)| {
            let directory = Directory::new();
            let dictionary = Dictionary::load(write_dictionary(&directory.0, &source)).unwrap();
            let expected = |reading: &str| {
                source
                    .rows
                    .iter()
                    .filter(|row| row.reading == reading)
                    .map(|row| (row.surface.clone(), row.left_id, row.right_id, row.cost))
                    .collect::<Vec<_>>()
            };
            queries.extend(source.rows.iter().map(|row| row.reading.clone()));
            queries.extend(source.emoji.iter().map(|(reading, _)| reading.clone()));
            for reading in &queries {
                let actual: Vec<_> = dictionary
                    .lookup(reading)
                    .map(|entry| (entry.surface.to_owned(), entry.lid, entry.rid, entry.cost))
                    .collect();
                prop_assert_eq!(
                    actual,
                    expected(reading),
                    "辞書の索引で候補や品詞、コスト、順序が変わる: {:?}",
                    reading
                );
                let emoji: Vec<_> = dictionary.emoji(reading).collect();
                let expected_emoji: Vec<_> = source
                    .emoji
                    .iter()
                    .filter(|entry| entry.0 == *reading)
                    .map(|entry| entry.1.as_str())
                    .collect();
                prop_assert_eq!(
                    emoji,
                    expected_emoji,
                    "絵文字の索引で候補や順序が変わる: {:?}",
                    reading
                );
                let prefixes: Vec<_> = dictionary
                    .common_prefixes(reading)
                    .map(|(length, entry)| (length, entry.surface.to_owned()))
                    .collect();
                let expected_prefixes: Vec<_> = reading
                    .char_indices()
                    .map(|(start, character)| start + character.len_utf8())
                    .flat_map(|length| {
                        expected(&reading[..length])
                            .into_iter()
                            .map(move |entry| (length, entry.0))
                    })
                    .collect();
                prop_assert_eq!(
                    prefixes,
                    expected_prefixes,
                    "共通接頭辞の索引で候補や順序が変わる: {:?}",
                    reading
                );
            }
            for (right_id, row) in source.connections.iter().enumerate() {
                for (left_id, &cost) in row.iter().enumerate() {
                    prop_assert_eq!(
                        dictionary
                            .connection_cost(right_id as u16, left_id as u16)
                            .unwrap(),
                        cost,
                        "接続コストが変わる"
                    );
                }
            }
            Ok(())
        },
    );
}

#[test]
fn corrupted_dictionary() {
    let edits = prop_oneof![
        (Just(true), vec(byte_replacement(), 1..=4)),
        (Just(false), vec(byte_edit(), 1..=4)),
    ];
    check_random_inputs(
        (dictionary_source(), edits),
        |(source, (costs_only, mut edits))| {
            let directory = Directory::new();
            let path = write_dictionary(&directory.0, &source);
            let original = fs::read(&path).unwrap();
            if costs_only {
                // ヘッダー52バイトと読み索引のあとにある候補のコストだけを置き換える。
                let reading_count =
                    u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
                let entries_start = 52 + reading_count * 16;
                for edit in &mut edits {
                    if let ByteEdit::Replace(offset, _) = edit {
                        *offset = entries_start
                            + (*offset / 2 % source.rows.len()) * 14
                            + 12
                            + *offset % 2;
                    }
                }
            }
            let bytes = apply_edits(&original, &edits);
            fs::write(&path, bytes).unwrap();
            if let Ok(dictionary) = Dictionary::load(&path) {
                for row in &source.rows {
                    dictionary.lookup(&row.reading).count();
                    dictionary.emoji(&row.reading).count();
                    dictionary.common_prefixes(&row.reading).count();
                }
                let request =
                    ConversionRequest::new("あいうかきー", Segmentation::Automatic, 10).unwrap();
                std::hint::black_box(convert(&dictionary, &UserDictionary::default(), &request));
            }
            Ok(())
        },
    );
}

#[test]
fn corrupted_learning_and_user_dictionary_lines() {
    check_random_inputs(vec(byte_edit(), 1..=6), |edits| {
        let original = "whole\tあい\tAB\t2\t5\tあ\tA\tい\tB\nword\tあ\tA\t1\t5\nあ\tx\\ty\n";
        let bytes = apply_edits(original.as_bytes(), &edits);
        let directory = Directory::new();
        let path = directory.0.join("bad.tsv");
        fs::write(&path, &bytes).unwrap();
        let mut file = LearningFile::new(Some(path.clone()), 0);
        file.changed(1000, true);
        let again = LearningFile::new(Some(path), 1001);
        prop_assert_eq!(
            file.data,
            again.data,
            "壊れた学習データの読めた内容が保存で変わる"
        );
        let user = UserDictionary::read(&bytes);
        let mut saved = Vec::new();
        for entry in user.entries() {
            let appended = append_entry(&saved, entry);
            saved.extend(appended);
        }
        let user_path = directory.0.join("user.tsv");
        fs::write(&user_path, saved).unwrap();
        let user_again = UserDictionary::load(&user_path).unwrap();
        prop_assert_eq!(
            user_again.invalid_line_count(),
            0,
            "書き直したユーザー辞書に不正な行がある"
        );
        prop_assert_eq!(
            user.entries().collect::<Vec<_>>(),
            user_again.entries().collect::<Vec<_>>(),
            "壊れたユーザー辞書の読めた語が保存で変わる"
        );
        Ok(())
    });
}

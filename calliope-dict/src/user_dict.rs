//! ユーザー辞書の検証済みの語と、読み込み用のテキスト形式。
//! 行はLFまたはCRLFで区切り、行末のCRは1つだけ取り除く。空白はそのまま保持する。
//! 表記中のタブ・改行・復帰文字・バックスラッシュは`\t`・`\n`・`\r`・`\\`で表す。
//! 行末以外に生の復帰文字がある行は不正とする。
//! 先頭のBOMは1つだけ読み飛ばす。不正なUTF-8の行と空行は、読めない行に数える。

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationError {
    EmptyReading,
    InvalidReadingCharacter(char),
    EmptySurface,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyReading => f.write_str("読みを入力してください。"),
            Self::InvalidReadingCharacter(character) => {
                let display = if matches!(character, ' ' | '　') {
                    "スペース".to_owned()
                } else if character.is_control()
                    || character.escape_debug().to_string().starts_with("\\u{")
                {
                    format!("U+{:04X}", *character as u32)
                } else {
                    format!("「{character}」")
                };
                write!(
                    f,
                    "読みに{display}は使えません。使えるのは、ひらがなと「ー」だけです。"
                )
            }
            Self::EmptySurface => f.write_str("表記を入力してください。"),
        }
    }
}

impl std::error::Error for ValidationError {}

/// 空でなく、ひらがなと長音だけからなる読み。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Reading(String);

impl Reading {
    pub fn new(text: &str) -> Result<Self, ValidationError> {
        if text.is_empty() {
            return Err(ValidationError::EmptyReading);
        }
        if let Some(character) = text.chars().find(|&ch| !super::is_reading_character(ch)) {
            return Err(ValidationError::InvalidReadingCharacter(character));
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 空でない表記。前後を含め、空白を一切削らない。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Surface(String);

impl Surface {
    pub fn new(text: &str) -> Result<Self, ValidationError> {
        if text.is_empty() {
            return Err(ValidationError::EmptySurface);
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 必ず検証済みの読みと表記を持つ語。
///
/// ```compile_fail
/// use calliope_dict::user_dict::{Reading, Surface, UserEntry};
/// let entry = UserEntry {
///     reading: Reading::new("よみ").unwrap(),
///     surface: Surface::new("表記").unwrap(),
/// };
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UserEntry {
    reading: Reading,
    surface: Surface,
}

impl UserEntry {
    pub fn new(reading: &str, surface: &str) -> Result<Self, ValidationError> {
        Ok(Self {
            reading: Reading::new(reading)?,
            surface: Surface::new(surface)?,
        })
    }

    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    /// 行末のLFを含めず、読みと表記をエスケープして返す。
    pub fn to_line(&self) -> String {
        format!(
            "{}\t{}",
            encode_field(self.reading.as_str()),
            encode_field(self.surface.as_str())
        )
    }
}

#[derive(Debug, Default)]
pub struct UserDictionary {
    entries: Vec<UserEntry>,
    by_reading: BTreeMap<String, Vec<usize>>,
    max_reading_bytes: usize,
    invalid_line_count: usize,
}

impl UserDictionary {
    pub fn new(entries: impl IntoIterator<Item = UserEntry>) -> Self {
        let mut dictionary = Self::default();
        for entry in entries {
            let reading = entry.reading.as_str();
            dictionary.max_reading_bytes = dictionary.max_reading_bytes.max(reading.len());
            dictionary
                .by_reading
                .entry(reading.to_owned())
                .or_default()
                .push(dictionary.entries.len());
            dictionary.entries.push(entry);
        }
        dictionary
    }

    /// 不正な行は1行につき1件と数え、残りの行を読み込む。
    pub fn parse(text: &str) -> Self {
        Self::read(text.as_bytes())
    }

    pub fn read(bytes: &[u8]) -> Self {
        let mut invalid_line_count = 0;
        let mut entries = Vec::new();
        for (_, entry) in dictionary_lines(bytes).1 {
            match entry {
                Some(entry) => entries.push(entry),
                None => invalid_line_count += 1,
            }
        }
        let mut dictionary = Self::new(entries);
        dictionary.invalid_line_count = invalid_line_count;
        dictionary
    }

    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self::read(&fs::read(path)?))
    }

    pub fn invalid_line_count(&self) -> usize {
        self.invalid_line_count
    }

    pub fn entries(&self) -> impl Iterator<Item = &UserEntry> {
        self.entries.iter()
    }

    /// 同じ読みの語をファイルの行順で返す。
    pub fn lookup<'a>(&'a self, reading: &str) -> impl Iterator<Item = &'a UserEntry> + use<'a> {
        self.by_reading
            .get(reading)
            .into_iter()
            .flatten()
            .map(|&index| &self.entries[index])
    }

    pub fn common_prefixes<'a>(
        &'a self,
        text: &'a str,
    ) -> impl Iterator<Item = (usize, &'a UserEntry)> {
        text.char_indices()
            .map(|(start, ch)| start + ch.len_utf8())
            .take_while(|&len| len <= self.max_reading_bytes)
            .flat_map(move |len| self.lookup(&text[..len]).map(move |entry| (len, entry)))
    }
}

pub fn append_entry(bytes: &[u8], entry: &UserEntry) -> Vec<u8> {
    append_entries(bytes, std::iter::once(entry))
}

pub(crate) fn append_entries<'a>(
    bytes: &[u8],
    entries: impl IntoIterator<Item = &'a UserEntry>,
) -> Vec<u8> {
    let (bom, _) = dictionary_lines(bytes);
    let mut appended = Vec::new();
    for entry in entries {
        if appended.is_empty() && bytes.len() > bom.len() && !bytes.ends_with(b"\n") {
            appended.push(b'\n');
        }
        appended.extend_from_slice(entry.to_line().as_bytes());
        appended.push(b'\n');
    }
    appended
}

pub fn remove_entry(bytes: &[u8], entry: &UserEntry) -> Option<Vec<u8>> {
    retain_entries(bytes, |parsed| parsed != entry)
}

pub(crate) fn retain_entries(
    bytes: &[u8],
    mut retain: impl FnMut(&UserEntry) -> bool,
) -> Option<Vec<u8>> {
    let (bom, lines) = dictionary_lines(bytes);
    let mut remaining = bom.to_vec();
    let mut removed = false;
    for (line, parsed) in lines {
        if parsed.as_ref().is_some_and(|entry| !retain(entry)) {
            removed = true;
        } else {
            remaining.extend_from_slice(line);
        }
    }
    removed.then_some(remaining)
}

pub(crate) fn dictionary_lines(
    bytes: &[u8],
) -> (&[u8], impl Iterator<Item = (&[u8], Option<UserEntry>)>) {
    let body = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let bom = &bytes[..bytes.len() - body.len()];
    let lines = body.split_inclusive(|&byte| byte == b'\n').map(|line| {
        let content = line.strip_suffix(b"\n").unwrap_or(line);
        (line, std::str::from_utf8(content).ok().and_then(parse_line))
    });
    (bom, lines)
}

fn parse_line(line: &str) -> Option<UserEntry> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.contains('\r') {
        return None;
    }
    let (reading, surface) = line.split_once('\t')?;
    if surface.contains('\t') {
        return None;
    }
    UserEntry::new(&decode_field(reading)?, &decode_field(surface)?).ok()
}

fn decode_field(text: &str) -> Option<String> {
    let mut decoded = String::new();
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        decoded.push(if character == '\\' {
            match characters.next()? {
                't' => '\t',
                'n' => '\n',
                'r' => '\r',
                '\\' => '\\',
                _ => return None,
            }
        } else {
            character
        });
    }
    Some(decoded)
}

fn encode_field(text: &str) -> String {
    let mut encoded = String::new();
    for character in text.chars() {
        match character {
            '\t' => encoded.push_str("\\t"),
            '\n' => encoded.push_str("\\n"),
            '\r' => encoded.push_str("\\r"),
            '\\' => encoded.push_str("\\\\"),
            _ => encoded.push(character),
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_accept_all_romaji_input_hiragana_and_prolonged_marks() {
        for text in [
            "ゔ",
            "ぁぃぅぇぉ",
            "っ",
            "ゃゅょ",
            "ゎ",
            "ゐゑ",
            "ー",
            "ぁゖー",
            "みっじー",
        ] {
            assert_eq!(Reading::new(text).unwrap().as_str(), text);
        }
    }

    #[test]
    fn validation_errors_distinguish_empty_fields_and_invalid_reading_characters() {
        assert_eq!(Reading::new(""), Err(ValidationError::EmptyReading));
        assert_eq!(Surface::new(""), Err(ValidationError::EmptySurface));
        for character in [
            'カ', 'a', '1', '字', '😀', ' ', '　', '\t', '\n', '\\', '\r', 'ゝ', 'ゞ', 'ゟ', '゗',
            '\u{3040}', '\u{3099}',
        ] {
            assert_eq!(
                Reading::new(&character.to_string()),
                Err(ValidationError::InvalidReadingCharacter(character))
            );
        }
        assert_eq!(
            UserEntry::new("", "表記"),
            Err(ValidationError::EmptyReading)
        );
        assert_eq!(
            UserEntry::new("よみ", ""),
            Err(ValidationError::EmptySurface)
        );
        assert_eq!(
            UserEntry::new("カナ", "表記"),
            Err(ValidationError::InvalidReadingCharacter('カ'))
        );
    }

    #[test]
    fn surfaces_preserve_every_character_including_whitespace() {
        for text in ["　", " ", "  表記　 ", "\t\n\\", "\r"] {
            assert_eq!(Surface::new(text).unwrap().as_str(), text);
            assert_eq!(
                UserEntry::new("よみ", text).unwrap().surface().as_str(),
                text
            );
        }
        let dictionary = UserDictionary::parse("あ\t　\nい\t  表記　 \n");
        assert_eq!(
            dictionary.lookup("あ").next().unwrap().surface().as_str(),
            "　"
        );
        assert_eq!(
            dictionary.lookup("い").next().unwrap().surface().as_str(),
            "  表記　 "
        );
        assert_eq!(dictionary.invalid_line_count(), 0);
    }

    #[test]
    fn escaped_fields_and_entries_round_trip_without_losing_characters() {
        assert_eq!(
            UserEntry::new("よみ", "前\r中\r").unwrap().to_line(),
            "よみ\t前\\r中\\r"
        );
        assert_eq!(decode_field("前\\r中").as_deref(), Some("前\r中"));
        for text in [
            "",
            "よみ",
            "\t\n\r\\",
            "\\t\\n\\r",
            "前\t中\n後\r\\",
            "\r",
            "　 ",
        ] {
            assert_eq!(decode_field(&encode_field(text)).as_deref(), Some(text));
        }
        for surface in [
            "\t\n\r\\",
            "\\t\\n\\r",
            "前\t中\n後\r\\",
            "\r",
            "末尾\r",
            "　",
            "  表記　 ",
        ] {
            let entry = UserEntry::new("よみ", surface).unwrap();
            for ending in ["", "\n", "\r\n"] {
                let dictionary = UserDictionary::parse(&format!("{}{ending}", entry.to_line()));
                assert_eq!(dictionary.invalid_line_count(), 0);
                assert_eq!(dictionary.lookup("よみ").collect::<Vec<_>>(), [&entry]);
            }
        }
        for reading in ["よ\tみ", "よ\nみ", "よ\\み", "よ\rみ"] {
            let text = format!("{}\t表記", encode_field(reading));
            assert_eq!(UserDictionary::parse(&text).invalid_line_count(), 1);
        }
    }

    #[test]
    fn invalid_lines_are_counted_once_and_valid_lines_still_load() {
        let invalid = [
            "",
            "区切りなし",
            "よみ\t表記\t余分",
            "\t表記",
            "よみ\t",
            "カナ\t表記",
            " よみ\t表記",
            "よみ \t表記",
            "よみ\t不正\\q",
            "よみ\t末尾\\",
            "よ\\qみ\t表記",
            "よ\rみ\t表記",
            "よみ\r\t表記",
            "よみ\t表\r記",
            "よみ\t表記\r\r",
            "よみ\t\r\r",
            "よみ\t\\0",
        ];
        let text = format!("あ\t有効\n{}\nい\t有効\n", invalid.join("\n"));
        let dictionary = UserDictionary::parse(&text);
        assert_eq!(dictionary.invalid_line_count(), invalid.len());
        assert_eq!(dictionary.lookup("あ").count(), 1);
        assert_eq!(dictionary.lookup("い").count(), 1);
        assert_eq!(dictionary.lookup("よみ").count(), 0);
    }

    #[test]
    fn line_endings_do_not_add_an_invalid_line() {
        for (text, invalid, entries) in [
            ("", 0, 0),
            ("\n", 1, 0),
            ("\n\n", 2, 0),
            ("\r\n", 1, 0),
            ("\r\n\r\n", 2, 0),
            ("あ\t亜", 0, 1),
            ("あ\t亜\n", 0, 1),
            ("あ\t亜\n\n", 1, 1),
            ("あ\t亜\r", 0, 1),
            ("あ\t亜\r\n", 0, 1),
            ("あ\t亜\r\n\r\n", 1, 1),
            ("あ\t\r\n", 1, 0),
        ] {
            let dictionary = UserDictionary::parse(text);
            assert_eq!(dictionary.invalid_line_count(), invalid, "{text:?}");
            assert_eq!(dictionary.lookup("あ").count(), entries, "{text:?}");
        }
    }

    #[test]
    fn crlf_removes_one_carriage_return_from_each_line_ending() {
        for text in ["あ\t亜\r\nい\t伊\nう\t宇\r", "あ\t亜\nい\t伊\r\nう\t宇\r\n"] {
            let dictionary = UserDictionary::parse(text);
            assert_eq!(dictionary.invalid_line_count(), 0);
            for (reading, surface) in [("あ", "亜"), ("い", "伊"), ("う", "宇")] {
                assert_eq!(
                    dictionary
                        .lookup(reading)
                        .next()
                        .unwrap()
                        .surface()
                        .as_str(),
                    surface
                );
            }
        }
    }

    #[test]
    fn leading_utf8_bom_does_not_hide_the_first_entry() {
        for ending in ["", "\n", "\r\n"] {
            let dictionary = UserDictionary::parse(&format!("\u{feff}あ\t亜{ending}"));
            assert_eq!(dictionary.invalid_line_count(), 0);
            assert_eq!(
                dictionary
                    .lookup("あ")
                    .map(|entry| entry.surface().as_str())
                    .collect::<Vec<_>>(),
                ["亜"]
            );
        }
        assert_eq!(UserDictionary::parse("\u{feff}").invalid_line_count(), 0);
        assert_eq!(UserDictionary::parse("\u{feff}\n").invalid_line_count(), 1);
    }

    #[test]
    fn utf8_bom_is_skipped_only_once_at_the_start() {
        let dictionary = UserDictionary::parse(
            "\u{feff}\u{feff}あ\t亜\n\u{feff}い\t伊\nう\u{feff}\t宇\nえ\t\u{feff}絵\n",
        );
        assert_eq!(dictionary.invalid_line_count(), 3);
        for reading in ["あ", "い", "う"] {
            assert_eq!(dictionary.lookup(reading).count(), 0);
        }
        assert_eq!(
            dictionary.lookup("え").next().unwrap().surface().as_str(),
            "\u{feff}絵"
        );
    }

    #[test]
    fn lookups_and_prefixes_keep_file_order_for_each_reading() {
        let dictionary = UserDictionary::parse("あい\t愛\nあ\t亜\nあい\t藍\nあい\t愛\n");
        let entries: Vec<_> = dictionary
            .common_prefixes("あいう")
            .map(|(length, entry)| (length, entry.surface().as_str()))
            .collect();
        assert_eq!(entries, [(3, "亜"), (6, "愛"), (6, "藍"), (6, "愛")]);
        assert_eq!(dictionary.lookup("い").count(), 0);
        assert_eq!(UserDictionary::default().common_prefixes("あ").count(), 0);
        let entry = UserEntry::new("よみ", "表記").unwrap();
        assert_eq!(entry.reading().as_str(), "よみ");
        assert_eq!(UserDictionary::new([entry]).lookup("よみ").count(), 1);
    }

    #[test]
    fn loading_skips_invalid_utf8_lines_and_propagates_file_errors() {
        struct TestDirectory(std::path::PathBuf);
        impl Drop for TestDirectory {
            fn drop(&mut self) {
                std::fs::remove_dir_all(&self.0).unwrap();
            }
        }
        let directory = TestDirectory(
            std::env::temp_dir().join(format!("calliope-user-dict-{}", std::process::id())),
        );
        std::fs::create_dir(&directory.0).unwrap();
        let path = directory.0.join("user-dictionary.tsv");
        std::fs::write(&path, "あ\t亜\n読めない行\n").unwrap();
        let dictionary = UserDictionary::load(&path).unwrap();
        assert_eq!(dictionary.invalid_line_count(), 1);
        assert_eq!(dictionary.lookup("あ").count(), 1);
        std::fs::write(&path, "\u{feff}あ\t亜\n").unwrap();
        let dictionary = UserDictionary::load(&path).unwrap();
        assert_eq!(dictionary.invalid_line_count(), 0);
        assert_eq!(dictionary.lookup("あ").count(), 1);
        let mut bytes = b"\xff\n".to_vec();
        bytes.extend_from_slice("あ\t亜\r\nい\t伊".as_bytes());
        bytes.extend_from_slice(b"\xff\r\n");
        bytes.extend_from_slice("う\t宇\n".as_bytes());
        bytes.extend_from_slice(b"\xe3\x81");
        std::fs::write(&path, bytes).unwrap();
        let dictionary = UserDictionary::load(&path).unwrap();
        assert_eq!(dictionary.invalid_line_count(), 3);
        for (reading, expected) in [("あ", vec!["亜"]), ("い", vec![]), ("う", vec!["宇"])] {
            assert_eq!(
                dictionary
                    .lookup(reading)
                    .map(|entry| entry.surface().as_str())
                    .collect::<Vec<_>>(),
                expected
            );
        }
        std::fs::write(&path, []).unwrap();
        assert_eq!(UserDictionary::load(&path).unwrap().invalid_line_count(), 0);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            UserDictionary::load(&path).err().unwrap().kind(),
            std::io::ErrorKind::NotFound
        );
    }

    #[test]
    fn entries_keep_order_across_readings_and_keep_handwritten_duplicates() {
        let dictionary =
            UserDictionary::parse("さとう\t左藤\nあい\t愛\nさとう\t左藤\nさとう\t佐藤\n");
        assert_eq!(
            dictionary
                .entries()
                .map(|entry| (entry.reading().as_str(), entry.surface().as_str()))
                .collect::<Vec<_>>(),
            [
                ("さとう", "左藤"),
                ("あい", "愛"),
                ("さとう", "左藤"),
                ("さとう", "佐藤")
            ]
        );
    }

    #[test]
    fn appending_preserves_all_bytes_and_separates_only_nonempty_unterminated_content() {
        let entry = UserEntry::new("よみ", "  表記　\t\n\\ ").unwrap();
        for original in [
            b"".as_slice(),
            b"\xef\xbb\xbf",
            b"\xff",
            b"\xff\r\n",
            "\u{feff}あ\t亜\r\n読めない行".as_bytes(),
        ] {
            let mut expected = original.to_vec();
            if !original.is_empty() && original != b"\xef\xbb\xbf" && !original.ends_with(b"\n") {
                expected.push(b'\n');
            }
            expected.extend_from_slice(
                b"\xe3\x82\x88\xe3\x81\xbf\t  \xe8\xa1\xa8\xe8\xa8\x98\xe3\x80\x80\\t\\n\\\\ \n",
            );
            let appended = append_entry(original, &entry);
            let mut actual = original.to_vec();
            actual.extend_from_slice(&appended);
            assert_eq!(actual, expected);
            let dictionary = UserDictionary::read(&actual);
            assert_eq!(dictionary.lookup("よみ").collect::<Vec<_>>(), [&entry]);
            assert_eq!(
                remove_entry(&actual, &entry).unwrap(),
                if original.is_empty() || original == b"\xef\xbb\xbf" || original.ends_with(b"\n") {
                    original.to_vec()
                } else {
                    [original, b"\n"].concat()
                }
            );
        }
    }

    #[test]
    fn removing_all_matching_lines_preserves_bom_crlf_invalid_utf8_and_order() {
        let original = [
            b"\xef\xbb\xbf".as_slice(),
            "よみ\t表記\r\nあ\t亜\r\n".as_bytes(),
            b"\xff\r\n",
            "よみ\t表記\n読めない行\r\nよみ\t別の表記".as_bytes(),
        ]
        .concat();
        let entry = UserEntry::new("よみ", "表記").unwrap();
        let expected = [
            b"\xef\xbb\xbf".as_slice(),
            "あ\t亜\r\n".as_bytes(),
            b"\xff\r\n",
            "読めない行\r\nよみ\t別の表記".as_bytes(),
        ]
        .concat();
        let remaining = remove_entry(&original, &entry).unwrap();
        assert_eq!(remaining, expected);
        assert_eq!(
            UserDictionary::read(&original).invalid_line_count(),
            UserDictionary::read(&remaining).invalid_line_count()
        );
        assert!(remove_entry(&remaining, &entry).is_none());
        assert_eq!(
            remove_entry("\u{feff}よみ\t表記".as_bytes(), &entry).unwrap(),
            b"\xef\xbb\xbf"
        );
    }

    #[test]
    fn deleting_compares_exact_scalar_sequences_and_escaped_surface_values() {
        for surface in ["　", "  表記　 ", "\t\n\\", "か\u{3099}", "が", "か゛"] {
            let entry = UserEntry::new("よみ", surface).unwrap();
            let bytes = append_entry(b"", &entry);
            assert_eq!(
                UserDictionary::read(&bytes).entries().collect::<Vec<_>>(),
                [&entry]
            );
            assert_eq!(remove_entry(&bytes, &entry), Some(vec![]));
        }
        assert!(
            remove_entry(
                "よみ\tが\n".as_bytes(),
                &UserEntry::new("よみ", "か\u{3099}").unwrap()
            )
            .is_none()
        );
        assert!(
            remove_entry(
                "よみ\tが\n".as_bytes(),
                &UserEntry::new("よみ", "か゛").unwrap()
            )
            .is_none()
        );
    }

    #[test]
    fn validation_messages_can_be_displayed_without_hiding_invalid_characters() {
        assert_eq!(
            ValidationError::EmptyReading.to_string(),
            "読みを入力してください。"
        );
        assert_eq!(
            ValidationError::EmptySurface.to_string(),
            "表記を入力してください。"
        );
        for (character, display) in [
            ('サ', "「サ」"),
            (' ', "スペース"),
            ('　', "スペース"),
            ('\t', "U+0009"),
            ('\n', "U+000A"),
            ('\u{3099}', "U+3099"),
            ('\u{200b}', "U+200B"),
            ('\u{feff}', "U+FEFF"),
        ] {
            assert_eq!(
                ValidationError::InvalidReadingCharacter(character).to_string(),
                format!("読みに{display}は使えません。使えるのは、ひらがなと「ー」だけです。")
            );
        }
    }

    #[test]
    fn lookups_and_prefixes_refer_to_the_single_ordered_entry_storage() {
        let dictionary =
            UserDictionary::parse("さとう\t左藤\nあい\t愛\nさとう\t佐藤\nさとう\t左藤\n");
        let entries: Vec<_> = dictionary.entries().collect();
        let found: Vec<_> = dictionary.lookup("さとう").collect();
        for (entry, indexed) in [entries[0], entries[2], entries[3]].into_iter().zip(found) {
            assert!(std::ptr::eq(entry, indexed));
        }
        let (_, prefix) = dictionary.common_prefixes("あいう").next().unwrap();
        assert!(std::ptr::eq(entries[1], prefix));
    }
}

//! ユーザー辞書を語の集合として3者で合わせる。

use crate::user_dict::{UserEntry, append_entries, dictionary_lines, retain_entries};
use std::collections::HashSet;

/// 変更がない側はNone。
#[derive(Debug, PartialEq, Eq)]
pub struct MergeResult {
    pub local: Option<Vec<u8>>,
    pub remote: Option<Vec<u8>>,
}

/// baseがない初回は、削除せず和集合にする。
pub fn merge(base: Option<&[u8]>, local: &[u8], remote: &[u8]) -> MergeResult {
    let base: HashSet<_> = base.into_iter().flat_map(entries).collect();
    let local_entries: Vec<_> = entries(local).collect();
    let remote_entries: Vec<_> = entries(remote).collect();
    let local_set = local_entries.iter().collect();
    let remote_set = remote_entries.iter().collect();
    MergeResult {
        local: merge_side(local, &base, &local_set, &remote_entries, &remote_set),
        remote: merge_side(remote, &base, &remote_set, &local_entries, &local_set),
    }
}

fn entries(bytes: &[u8]) -> impl Iterator<Item = UserEntry> {
    dictionary_lines(bytes).1.filter_map(|(_, entry)| entry)
}

fn merge_side(
    bytes: &[u8],
    base: &HashSet<UserEntry>,
    own: &HashSet<&UserEntry>,
    other_entries: &[UserEntry],
    other: &HashSet<&UserEntry>,
) -> Option<Vec<u8>> {
    let mut updated = retain_entries(bytes, |entry| {
        !base.contains(entry) || other.contains(entry)
    });
    let mut added = HashSet::new();
    let appended = append_entries(
        updated.as_deref().unwrap_or(bytes),
        other_entries.iter().filter(|entry| {
            !base.contains(*entry) && !own.contains(*entry) && added.insert(*entry)
        }),
    );
    if !appended.is_empty() {
        updated
            .get_or_insert_with(|| bytes.to_vec())
            .extend_from_slice(&appended);
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_dict::UserDictionary;
    use std::collections::BTreeSet;

    fn words(bytes: &[u8]) -> BTreeSet<(String, String)> {
        UserDictionary::read(bytes)
            .entries()
            .map(|entry| {
                (
                    entry.reading().as_str().to_owned(),
                    entry.surface().as_str().to_owned(),
                )
            })
            .collect()
    }

    fn check(
        base: Option<&[u8]>,
        local: &[u8],
        remote: &[u8],
        expected_local: &[u8],
        expected_remote: &[u8],
    ) {
        let result = merge(base, local, remote);
        assert_eq!(
            result.local.as_deref(),
            (local != expected_local).then_some(expected_local)
        );
        assert_eq!(
            result.remote.as_deref(),
            (remote != expected_remote).then_some(expected_remote)
        );
        assert_eq!(words(expected_local), words(expected_remote));
        assert_eq!(
            merge(base, remote, local),
            MergeResult {
                local: result.remote,
                remote: result.local,
            }
        );
        assert_eq!(
            merge(Some(expected_remote), expected_local, expected_remote),
            MergeResult {
                local: None,
                remote: None,
            }
        );
    }

    #[test]
    fn merges_additions_deletions_and_independent_rewrites() {
        for (base, local, remote, expected_local, expected_remote) in [
            (
                "あ\t亜\nい\t伊\n",
                "あ\t亜\n",
                "あ\t亜\nい\t伊\nう\t宇\n",
                "あ\t亜\nう\t宇\n",
                "あ\t亜\nう\t宇\n",
            ),
            ("", "あ\t亜\n", "あ\t亜\n", "あ\t亜\n", "あ\t亜\n"),
            ("あ\t亜\n", "", "あ\t亜\n", "", ""),
            ("あ\t亜\n", "", "", "", ""),
            (
                "よみ\t元\n",
                "よみ\t手元\n",
                "よみ\t相手\n",
                "よみ\t手元\nよみ\t相手\n",
                "よみ\t相手\nよみ\t手元\n",
            ),
            (
                "あ\t亜\nい\t伊\n",
                "あ\t亜\nう\t宇\n",
                "い\t伊\nえ\t絵\n",
                "う\t宇\nえ\t絵\n",
                "え\t絵\nう\t宇\n",
            ),
        ] {
            check(
                Some(base.as_bytes()),
                local.as_bytes(),
                remote.as_bytes(),
                expected_local.as_bytes(),
                expected_remote.as_bytes(),
            );
        }
    }

    #[test]
    fn first_sync_keeps_union_and_source_order_without_adding_duplicates() {
        for base in [None, Some(b"".as_slice())] {
            check(
                base,
                "\u{feff}い\t伊\r\nあ\t亜".as_bytes(),
                "う\t宇\r\nえ\t絵\nう\t宇\n".as_bytes(),
                "\u{feff}い\t伊\r\nあ\t亜\nう\t宇\nえ\t絵\n".as_bytes(),
                "う\t宇\r\nえ\t絵\nう\t宇\nい\t伊\nあ\t亜\n".as_bytes(),
            );
        }
    }

    #[test]
    fn deleting_removes_all_copies_but_removing_one_copy_keeps_the_word() {
        let once = "あ\t亜\n".as_bytes();
        let twice = "あ\t亜\r\nあ\t亜".as_bytes();
        check(Some(twice), b"", twice, b"", b"");
        check(Some(once), twice, b"", b"", b"");
        check(Some(twice), once, twice, once, twice);
    }

    #[test]
    fn unrelated_bytes_stay_on_their_original_side() {
        let base = [b"\xfd\n".as_slice(), "あ\t消\nい\t残\nう\t削\n".as_bytes()].concat();
        let local_prefix = [
            b"\xef\xbb\xbf\xff\r\n".as_slice(),
            "い\t残\r\n読めない行\r\nよみ\t不正\\q\n\n".as_bytes(),
        ]
        .concat();
        let local = [
            b"\xef\xbb\xbf\xff\r\n".as_slice(),
            "あ\t消\r\nい\t残\r\n読めない行\r\nよみ\t不正\\q\n\nえ\t手元".as_bytes(),
        ]
        .concat();
        let remote = [
            "相手の読めない行\r\n".as_bytes(),
            b"\xfe\n",
            "う\t削\r\nい\t残\nお\t相手".as_bytes(),
        ]
        .concat();
        let expected_local = [local_prefix.as_slice(), "え\t手元\nお\t相手\n".as_bytes()].concat();
        let expected_remote = [
            "相手の読めない行\r\n".as_bytes(),
            b"\xfe\n",
            "い\t残\nお\t相手\nえ\t手元\n".as_bytes(),
        ]
        .concat();
        check(
            Some(&base),
            &local,
            &remote,
            &expected_local,
            &expected_remote,
        );
    }

    #[test]
    fn appending_handles_empty_bom_and_unterminated_invalid_files() {
        let source = "よみ\t前\\t中\\n後\\r\\\\\r\n".as_bytes();
        let appended = "よみ\t前\\t中\\n後\\r\\\\\n".as_bytes();
        for (original, prefix) in [
            (b"".as_slice(), b"".as_slice()),
            (b"\xef\xbb\xbf", b"\xef\xbb\xbf"),
            (b"\xff", b"\xff\n"),
            (b"\xef\xbb\xbf\xff\r", b"\xef\xbb\xbf\xff\r\n"),
            (b"\xff\r\n", b"\xff\r\n"),
        ] {
            check(None, original, source, &[prefix, appended].concat(), source);
        }
        check(
            Some("あ\t亜\n".as_bytes()),
            "\u{feff}あ\t亜".as_bytes(),
            "い\t伊\r\n".as_bytes(),
            "\u{feff}い\t伊\n".as_bytes(),
            "い\t伊\r\n".as_bytes(),
        );
    }

    #[test]
    fn compares_decoded_fields_exactly_without_normalizing() {
        check(
            Some("よみ\t前\\t中\\n後\\r\\\\\r\n".as_bytes()),
            "よみ\t前\\t中\\n後\\r\\\\".as_bytes(),
            b"",
            b"",
            b"",
        );
        check(
            Some("よみ\tが\nあ\t同じ\n".as_bytes()),
            "よみ\tか\u{3099}\nあ\t同じ\nよみ\t 表記 \n".as_bytes(),
            "よみ\tが\r\nい\t同じ\nよみ\t表記\n".as_bytes(),
            "よみ\tか\u{3099}\nよみ\t 表記 \nい\t同じ\nよみ\t表記\n".as_bytes(),
            "い\t同じ\nよみ\t表記\nよみ\tか\u{3099}\nよみ\t 表記 \n".as_bytes(),
        );
    }

    #[test]
    fn unchanged_sets_keep_bytes_despite_different_order_and_duplicates() {
        let base = "あ\t亜\nい\t伊\n".as_bytes();
        let local = [
            "\u{feff}あ\t亜\r\nい\t伊\n".as_bytes(),
            b"\xff\n",
            "あ\t亜".as_bytes(),
        ]
        .concat();
        let remote = "い\t伊\r\nあ\t亜\n相手の読めない行".as_bytes();
        for base in [None, Some(base)] {
            check(base, &local, remote, &local, remote);
        }
        for bytes in [b"".as_slice(), b"\xef\xbb\xbf", b"\xff\r\n"] {
            check(Some(base), bytes, bytes, bytes, bytes);
        }
    }

    struct Random(u64);

    impl Random {
        fn index(&mut self, limit: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 32) as usize % limit
        }

        fn shuffle<T>(&mut self, items: &mut [T]) {
            for index in (1..items.len()).rev() {
                items.swap(index, self.index(index + 1));
            }
        }

        fn dictionary(&mut self, label: &str) -> Vec<u8> {
            let mut entries = Vec::new();
            for (reading, surface) in [
                ("あ", "亜"),
                ("あ", "阿"),
                ("い", "同じ"),
                ("う", "同じ"),
                ("よみ", "が"),
                ("よみ", "か\u{3099}"),
                ("よみ", "か゛"),
                ("よみ", " 前後 "),
                ("よみ", "\t\n\r\\"),
                ("みっじー", "mizzy"),
                ("ゔ", "ヴ"),
                ("ー", "　"),
            ] {
                if self.index(2) == 0 {
                    let entry = UserEntry::new(reading, surface).unwrap();
                    if self.index(3) == 0 {
                        entries.push(entry.clone());
                    }
                    entries.push(entry);
                }
            }
            self.shuffle(&mut entries);
            let mut bytes = Vec::new();
            // 途中のBOMが先頭へ移る場合は集合則の例外なので、BOMは先頭だけに置く。
            if self.index(2) == 0 {
                bytes.extend_from_slice(b"\xef\xbb\xbf");
            }
            bytes.extend_from_slice(format!("# {label}\r\n").as_bytes());
            bytes.extend_from_slice(b"\xff\r\n\n");
            for entry in &entries {
                bytes.extend_from_slice(entry.to_line().as_bytes());
                bytes.extend_from_slice(if self.index(2) == 0 { b"\r\n" } else { b"\n" });
            }
            if !entries.is_empty() && self.index(2) == 0 {
                bytes.pop();
            }
            bytes
        }
    }

    fn invalid_lines(bytes: &[u8]) -> Vec<&[u8]> {
        let body = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        body.split_inclusive(|&byte| byte == b'\n')
            .filter(|line| UserDictionary::read(line).invalid_line_count() > 0)
            .collect()
    }

    #[test]
    fn generated_merges_follow_the_set_equation_and_preserve_invalid_lines() {
        let mut random = Random(0x17_ca11_10be);
        for index in 0..512 {
            let base = random.dictionary("base");
            let base = (index % 4 != 0).then_some(base.as_slice());
            let local = random.dictionary("local");
            let remote = random.dictionary("remote");
            let base_words = base.map(words).unwrap_or_default();
            let local_words = words(&local);
            let remote_words = words(&remote);
            let expected: BTreeSet<_> = base_words
                .intersection(&local_words)
                .filter(|entry| remote_words.contains(*entry))
                .chain(local_words.difference(&base_words))
                .chain(remote_words.difference(&base_words))
                .cloned()
                .collect();
            let result = merge(base, &local, &remote);
            let new_local = result.local.as_deref().unwrap_or(&local);
            let new_remote = result.remote.as_deref().unwrap_or(&remote);
            assert_eq!(words(new_local), expected, "case {index}");
            assert_eq!(words(new_remote), expected, "case {index}");
            assert_eq!(invalid_lines(new_local), invalid_lines(&local));
            assert_eq!(invalid_lines(new_remote), invalid_lines(&remote));
            assert_eq!(
                merge(Some(new_remote), new_local, new_remote),
                MergeResult {
                    local: None,
                    remote: None,
                }
            );
        }
    }

    #[test]
    fn three_macs_converge_in_every_sync_order() {
        let mut random = Random(0x3_ca11_10be);
        for index in 0..64 {
            let initial_remote = random.dictionary("remote");
            let initial_base = (index % 2 == 0).then_some(initial_remote.as_slice());
            let initial_locals: [_; 3] = std::array::from_fn(|_| random.dictionary("local"));
            let base_words = initial_base.map(words).unwrap_or_default();
            let local_words = initial_locals.each_ref().map(|bytes| words(bytes));
            let mut expected = words(&initial_remote);
            for entries in &local_words {
                expected.extend(entries.iter().cloned());
            }
            expected.retain(|entry| {
                !base_words.contains(entry) || local_words.iter().all(|words| words.contains(entry))
            });

            for mut order in [
                [0, 1, 2],
                [0, 2, 1],
                [1, 0, 2],
                [1, 2, 0],
                [2, 0, 1],
                [2, 1, 0],
            ] {
                let mut remote = initial_remote.clone();
                let mut locals = initial_locals.clone();
                let mut bases: [_; 3] = std::array::from_fn(|_| initial_base.map(<[u8]>::to_vec));
                for _ in 0..2 {
                    for &mac in &order {
                        let result = merge(bases[mac].as_deref(), &locals[mac], &remote);
                        if let Some(bytes) = result.local {
                            locals[mac] = bytes;
                        }
                        if let Some(bytes) = result.remote {
                            remote = bytes;
                        }
                        bases[mac] = Some(remote.clone());
                    }
                    random.shuffle(&mut order);
                }
                assert_eq!(words(&remote), expected);
                for mac in 0..3 {
                    assert_eq!(words(&locals[mac]), expected);
                    assert_eq!(
                        merge(bases[mac].as_deref(), &locals[mac], &remote),
                        MergeResult {
                            local: None,
                            remote: None,
                        }
                    );
                }
            }
        }
    }
}

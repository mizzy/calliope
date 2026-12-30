use super::*;

#[test]
fn unreadable_remote_content_is_not_a_deletion() {
    for invalid in [
        "あ\t亜\nい\t伊\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
        "あ\t亜\rい\t伊\r".as_bytes().to_vec(),
        "あ 亜\nい 伊\n".as_bytes().to_vec(),
    ] {
        let fixture = Fixture::new("main");
        let config = fixture.config("a");
        fs::write(&config.dictionary_path, "あ\t亜\nい\t伊\n").unwrap();
        fixture.run(&config).unwrap();
        let before = fs::read(&config.dictionary_path).unwrap();
        fixture.commit(&[("user-dictionary.tsv", "100644", &invalid)]);
        assert!(fixture.run(&config).unwrap().sent);
        assert_eq!(fs::read(&config.dictionary_path).unwrap(), before);
        assert_eq!(words(&fixture.remote_dictionary()), words(&before));
        assert!(fixture.remote_dictionary().starts_with(&invalid));
    }
}

#[test]
fn unreadable_local_content_is_restored_by_union() {
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&config).unwrap();
    let invalid = b"\xff\r\n";
    fs::write(&config.dictionary_path, invalid).unwrap();
    assert!(fixture.run(&config).unwrap().imported);
    let restored = fs::read(&config.dictionary_path).unwrap();
    assert!(restored.starts_with(invalid));
    assert_eq!(words(&restored), words("あ\t亜\n".as_bytes()));
    assert_eq!(fixture.remote_dictionary(), "あ\t亜\n".as_bytes());
}

#[test]
fn empty_and_bom_only_files_can_delete_all_words() {
    for empty in [b"".as_slice(), b"\xef\xbb\xbf"] {
        for local in [false, true] {
            let fixture = Fixture::new("main");
            let config = fixture.config("a");
            fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
            fixture.run(&config).unwrap();
            if local {
                fs::write(&config.dictionary_path, empty).unwrap();
            } else {
                fixture.commit(&[("user-dictionary.tsv", "100644", empty)]);
            }
            fixture.run(&config).unwrap();
            assert!(words(&fixture.remote_dictionary()).is_empty());
            assert!(words(&fs::read(&config.dictionary_path).unwrap()).is_empty());
        }
    }
}

#[test]
fn union_fallback_uses_only_the_last_store_callback() {
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    let valid = "あ\t亜\n".as_bytes();
    fs::write(&config.dictionary_path, valid).unwrap();
    fixture.run(&config).unwrap();
    assert_eq!(
        sync_with(
            &config,
            &mut |update, commit| {
                assert!(update(LocalDictionary::Present(b"\xff")).is_some());
                assert_eq!(update(LocalDictionary::Present(valid)), None);
                commit()
            },
            &fixture.git,
            &mut |_| Ok(())
        )
        .unwrap(),
        SyncReport::default()
    );
    assert!(
        sync_with(
            &config,
            &mut |update, commit| {
                update(LocalDictionary::Present("あ\t亜\nい\t伊\n".as_bytes()));
                let restored = update(LocalDictionary::Present(b"\xff")).unwrap();
                fs::write(&config.dictionary_path, restored).unwrap();
                commit()
            },
            &fixture.git,
            &mut |_| Ok(())
        )
        .unwrap()
        .imported
    );
    assert_eq!(fixture.remote_dictionary(), valid);
}
#[test]
fn deleting_all_words_with_leftover_blank_or_comment_lines_converges() {
    for junk in ["\n", "  \r\n", "# memo\n"] {
        let fixture = Fixture::new("main");
        let a = fixture.config("a");
        let b = fixture.config("b");
        fs::write(&a.dictionary_path, format!("{junk}あ\t亜\n")).unwrap();
        fixture.run(&a).unwrap();
        fixture.run(&b).unwrap();
        fixture.commit(&[(
            "user-dictionary.tsv",
            "100644",
            format!("{junk}あ\t亜\n").as_bytes(),
        )]);
        fixture.run(&a).unwrap();
        fixture.run(&b).unwrap();
        fs::write(&a.dictionary_path, junk).unwrap();
        fixture.run(&a).unwrap();
        fixture.run(&b).unwrap();
        assert!(words(&fixture.remote_dictionary()).is_empty());
        assert!(words(&fs::read(&b.dictionary_path).unwrap()).is_empty());
        fs::write(&b.dictionary_path, "い\t伊\n").unwrap();
        fixture.run(&b).unwrap();
        fixture.run(&a).unwrap();
        assert_eq!(
            words(&fs::read(&a.dictionary_path).unwrap()),
            words("い\t伊\n".as_bytes())
        );
    }
}

#[test]
fn missing_restores_but_present_empty_propagates_deletion() {
    let fixture = Fixture::new("main");
    let a = fixture.config("a");
    let b = fixture.config("b");
    fs::write(&a.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&a).unwrap();
    fixture.run(&b).unwrap();
    fs::remove_file(&b.dictionary_path).unwrap();
    assert!(fixture.run(&b).unwrap().imported);
    assert_eq!(fs::read(&b.dictionary_path).unwrap(), "あ\t亜\n".as_bytes());
    fs::write(&b.dictionary_path, b"").unwrap();
    fixture.run(&b).unwrap();
    fixture.run(&a).unwrap();
    assert!(words(&fs::read(&a.dictionary_path).unwrap()).is_empty());
    assert!(words(&fixture.remote_dictionary()).is_empty());
}

#[test]
fn fixed_seed_registration_deletion_sync_and_failures_match_the_expected_set() {
    use calliope_dict::user_dict::{UserEntry, append_entry, remove_entry};
    struct Random(u64);
    impl Random {
        fn index(&mut self, size: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % size
        }
    }
    let mut fixture = Fixture::new("main");
    let mode = fixture.directory.0.join("fault");
    let mode_arg = quote(mode.to_str().unwrap());
    intercept(
        &mut fixture,
        &format!(
            "for arg do if [ \"$arg\" = push ]; then\nmode=$(cat {mode_arg} 2>/dev/null)\ncase $mode in\ndrop) exit 0;;\nnoreply) \"$real\" \"$@\" || exit $?; echo 'broken pipe' >&2; exit 128;;\nesac\nfi; done"
        ),
    );
    let configs = [
        fixture.config("a"),
        fixture.config("b"),
        fixture.config("c"),
    ];
    let mut random = Random(0x17_2030);
    let mut expected = BTreeSet::new();
    let mut pending = [false; 3];
    let mut next = 0;
    let mut register = |mac: usize, expected: &mut BTreeSet<(String, String)>| {
        next += 1;
        let entry = UserEntry::new("あ", &format!("語{next}")).unwrap();
        let mut bytes = fs::read(&configs[mac].dictionary_path).unwrap_or_default();
        bytes.extend(append_entry(&bytes, &entry));
        fs::write(&configs[mac].dictionary_path, bytes).unwrap();
        expected.insert(("あ".to_owned(), entry.surface().as_str().to_owned()));
    };
    for round in 0..2 {
        let mac = random.index(3);
        register(mac, &mut expected);
        fixture.run(&configs[mac]).unwrap();
        assert!(!pending.iter().any(|pending| *pending));
        let bytes = fs::read(&configs[mac].dictionary_path).unwrap();
        let dictionary = UserDictionary::read(&bytes);
        let entries: Vec<_> = dictionary.entries().collect();
        let removed = entries[random.index(entries.len())];
        fs::write(
            &configs[mac].dictionary_path,
            remove_entry(&bytes, removed).unwrap(),
        )
        .unwrap();
        expected.remove(&(
            removed.reading().as_str().to_owned(),
            removed.surface().as_str().to_owned(),
        ));
        fixture.run(&configs[mac]).unwrap();
        register(mac, &mut expected);
        fs::write(&mode, ["drop", "noreply"][round]).unwrap();
        let result = retry_busy(|| {
            sync_with(
                &configs[mac],
                &mut |update, commit| store(&configs[mac].dictionary_path, update, commit),
                &fixture.git,
                &mut |_| Ok(()),
            )
        });
        assert!(result.is_err());
        pending[mac] = true;
        fs::write(&mode, "").unwrap();
        let other = (mac + 1 + random.index(2)) % 3;
        register(other, &mut expected);
        fixture.run(&configs[other]).unwrap();
        fixture.run(&configs[mac]).unwrap();
        pending[mac] = false;
    }
    let head = fixture.output(&["rev-parse", "HEAD"]);
    for config in &configs {
        assert!(!fixture.run(config).unwrap().sent);
    }
    assert_eq!(words(&fixture.remote_dictionary()), expected);
    for config in &configs {
        assert_eq!(words(&fs::read(&config.dictionary_path).unwrap()), expected);
    }
    assert_eq!(fixture.output(&["rev-parse", "HEAD"]), head);
}

use super::*;

#[test]
fn known_host_aliases_cannot_bypass_the_public_probe() {
    for url in [
        "git@www.github.com:owner/repo",
        "git@github.com.:owner/repo",
        "ssh://git@ssh.github.com:443/owner/repo",
        "ssh://git@altssh.gitlab.com:443/owner/repo",
        "ssh://git@altssh.bitbucket.org:443/owner/repo",
    ] {
        let mut fixture = Fixture::new("main");
        let mut config = fixture.config("a");
        config.remote = RemoteUrl::new(url).unwrap();
        config.approved_remote = Some(url.to_owned());
        fs::write(&config.dictionary_path, "ひみつ\t登録語\n").unwrap();
        let marker = mock_https(&mut fixture, "exit 0");
        assert_eq!(fixture.run(&config), Err(SyncError::PublicRepository));
        assert!(!marker.exists());
    }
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
fn changing_instead_of_destination_starts_without_a_base() {
    let fixture = Fixture::new("main");
    fixture.commit(&[(
        "user-dictionary.tsv",
        "100644",
        "あ\t亜\nい\t伊\n".as_bytes(),
    )]);
    let config = fixture.config("a");
    fixture.run(&config).unwrap();
    let other = Fixture::new("main");
    other.commit(&[("user-dictionary.tsv", "100644", "う\t宇\n".as_bytes())]);
    add_config(
        &fixture,
        &format!(
            "[url \"{}\"]\ninsteadOf = {}\n",
            other.remote.display(),
            fixture.remote.display()
        ),
    );
    fixture.run(&config).unwrap();
    let expected = words("あ\t亜\nい\t伊\nう\t宇\n".as_bytes());
    assert_eq!(words(&fs::read(&config.dictionary_path).unwrap()), expected);
    assert_eq!(words(&other.remote_dictionary()), expected);
}

#[test]
fn rewritten_invalid_addresses_have_a_distinct_error() {
    let fixture = Fixture::new("main");
    add_config(
        &fixture,
        &format!(
            "[url \"ssh://git@github.com/git/git%2Egit\"]\ninsteadOf = {}\n",
            fixture.remote.display()
        ),
    );
    assert_eq!(
        fixture.run(&fixture.config("a")).unwrap_err().to_string(),
        "gitの設定（insteadOf）で書き換わった同期先を使えません。"
    );
}

#[test]
fn unchanged_sync_does_not_fetch_or_redefine_the_remote() {
    let mut fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&config).unwrap();
    intercept(
        &mut fixture,
        "for arg do case \"$arg\" in fetch|config|-s) echo 'unexpected command' >&2; exit 1;; esac; done",
    );
    assert_eq!(fixture.run(&config).unwrap(), SyncReport::default());
}

#[test]
fn remote_policy_rejections_are_not_generic_git_errors() {
    for reason in [
        "[remote rejected]",
        "pre-receive hook declined",
        "GH007",
        "protected branch",
    ] {
        let mut fixture = Fixture::new("main");
        let config = fixture.config("a");
        fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
        intercept(
            &mut fixture,
            &format!(
                "for arg do if [ \"$arg\" = push ]; then printf '%s\\n' {} >&2; exit 1; fi; done",
                quote(reason)
            ),
        );
        assert_eq!(
            fixture.run(&config).unwrap_err().to_string(),
            "同期先に断られました。メールアドレスの公開設定か、ブランチの保護を確かめてください。"
        );
    }
}

#[test]
fn generic_git_errors_report_only_a_fixed_subcommand() {
    let mut fixture = Fixture::new("main");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    let config = fixture.config("a");
    intercept(
        &mut fixture,
        "for arg do if [ \"$arg\" = fetch ]; then echo 'secret-address secret-word' >&2; exit 1; fi; done",
    );
    assert_eq!(
        fixture.run(&config).unwrap_err().to_string(),
        "gitの処理に失敗しました（fetch）。"
    );

    let mut fixture = Fixture::new("main");
    let config = fixture.config("a");
    let state = open_state(&config);
    repository::ensure_repo(&fixture.git, &state, "sha1").unwrap();
    intercept(
        &mut fixture,
        "for arg do if [ \"$arg\" = --get-urlmatch ]; then echo 'secret-address secret-word' >&2; exit 128; fi; done",
    );
    assert_eq!(
        repository::visibility(
            &fixture.git,
            &state,
            &RemoteUrl::new("https://github.com/owner/repo").unwrap(),
        )
        .unwrap_err()
        .to_string(),
        "gitの処理に失敗しました（config）。"
    );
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
                &mut |update| store(&configs[mac].dictionary_path, update),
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

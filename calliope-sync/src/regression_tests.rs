use super::*;

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn add_config(fixture: &Fixture, extra: &str) {
    let path = fixture.git.home.as_ref().unwrap().join("config");
    let contents = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{contents}{extra}")).unwrap();
}

fn intercept(fixture: &mut Fixture, body: &str) -> PathBuf {
    let real = fixture.git.executable.clone();
    fixture.git.executable = fixture.directory.script(
        "git-wrapper",
        &format!(
            "real={}\n{body}\nexec \"$real\" \"$@\"",
            quote(real.to_str().unwrap())
        ),
    );
    real
}

#[test]
fn successful_push_is_verified_before_advancing_base() {
    let mut fixture = Fixture::new("main");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    let config = fixture.config("a");
    fixture.run(&config).unwrap();
    fs::write(&config.dictionary_path, "あ\t亜\nい\t伊\n").unwrap();
    let attempts = fixture.directory.0.join("pushes");
    let real = intercept(
        &mut fixture,
        &format!(
            "for arg do\nif [ \"$arg\" = push ]; then printf x >> {}; exit 0; fi\ndone",
            quote(attempts.to_str().unwrap())
        ),
    );
    assert_eq!(fixture.run(&config), Err(SyncError::Git));
    assert_eq!(fs::read(attempts).unwrap(), b"xxx");
    assert_eq!(
        fs::read(&config.dictionary_path).unwrap(),
        "あ\t亜\nい\t伊\n".as_bytes()
    );
    assert_eq!(
        State::open(&config).unwrap().base().unwrap().unwrap(),
        "あ\t亜\n".as_bytes()
    );
    fixture.git.executable = real;
    fixture.run(&config).unwrap();
    assert_eq!(
        words(&fixture.remote_dictionary()),
        words("あ\t亜\nい\t伊\n".as_bytes())
    );
}

#[test]
fn a_successful_third_push_is_also_verified() {
    let mut fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    let attempts = quote(fixture.directory.0.join("pushes").to_str().unwrap());
    intercept(
        &mut fixture,
        &format!(
            "for arg do\nif [ \"$arg\" = push ]; then\nprintf x >> {attempts}\nif [ $(wc -c < {attempts}) -lt 3 ]; then printf '%s\\n' '[rejected] (fetch first)' >&2; exit 1; fi\nfi\ndone"
        ),
    );
    let mut reads = 0;
    let report = sync_with(
        &config,
        &mut |update| {
            reads += 1;
            store(&config.dictionary_path, update)
        },
        &fixture.git,
        &mut |_| Ok(()),
    )
    .unwrap();
    assert!(report.sent);
    assert_eq!(reads, 4);
    assert_eq!(
        State::open(&config).unwrap().base().unwrap().unwrap(),
        fixture.remote_dictionary()
    );
}

#[test]
fn push_options_cannot_skip_the_dictionary_or_request_extra_actions() {
    for settings in [
        "[push]\nrecurseSubmodules = only\n",
        "[push]\ngpgSign = true\n",
        "[push]\npushOption = forbidden\n",
    ] {
        let fixture = Fixture::new("main");
        fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
        add_config(&fixture, settings);
        let config = fixture.config("a");
        fs::write(&config.dictionary_path, "い\t伊\n").unwrap();
        assert!(fixture.run(&config).unwrap().sent);
        assert_eq!(
            words(&fixture.remote_dictionary()),
            words("あ\t亜\nい\t伊\n".as_bytes())
        );
    }
}

#[test]
fn unborn_head_uses_main_without_losing_later_updates() {
    let fixture = Fixture::new("master");
    let a = fixture.config("a");
    let b = fixture.config("b");
    fs::write(&a.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&a).unwrap();
    let main = fixture.output(&["rev-parse", "refs/heads/main"]);
    fixture
        .git
        .checked(
            Some(&fixture.remote),
            &[
                "update-ref",
                "refs/heads/topic",
                std::str::from_utf8(&main).unwrap().trim(),
            ],
            None,
            None,
            false,
        )
        .unwrap();
    fs::write(&b.dictionary_path, "い\t伊\n").unwrap();
    fixture.run(&b).unwrap();
    fixture.run(&a).unwrap();
    fs::write(&a.dictionary_path, "い\t伊\n").unwrap();
    fixture.run(&a).unwrap();
    fixture.run(&b).unwrap();
    assert_eq!(
        fixture.output(&["show", "refs/heads/main:user-dictionary.tsv"]),
        "い\t伊\n".as_bytes()
    );
    assert_eq!(fs::read(&b.dictionary_path).unwrap(), "い\t伊\n".as_bytes());
    assert_eq!(
        fixture.output(&["symbolic-ref", "HEAD"]),
        b"refs/heads/master\n"
    );
}

#[test]
fn missing_head_with_only_other_branches_stops_before_store() {
    let fixture = Fixture::new("topic");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    fixture
        .git
        .checked(
            Some(&fixture.remote),
            &["symbolic-ref", "HEAD", "refs/heads/missing"],
            None,
            None,
            false,
        )
        .unwrap();
    let config = fixture.config("a");
    let mut called = false;
    let result = sync_with(
        &config,
        &mut |update| {
            called = true;
            update(None);
            Ok(())
        },
        &fixture.git,
        &mut |_| Ok(()),
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "リモートの既定のブランチがわかりません。"
    );
    assert!(!called);
}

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
        let base = State::open(&config).unwrap().base().unwrap();
        fixture.commit(&[("user-dictionary.tsv", "100644", &invalid)]);
        assert_eq!(
            fixture.run(&config).unwrap_err().to_string(),
            "リモートの辞書に、読める語がありません。"
        );
        assert_eq!(fs::read(&config.dictionary_path).unwrap(), before);
        assert_eq!(fixture.remote_dictionary(), invalid);
        assert_eq!(State::open(&config).unwrap().base().unwrap(), base);
    }
}

#[test]
fn unreadable_local_content_returns_none_to_store() {
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&config).unwrap();
    let base = State::open(&config).unwrap().base().unwrap();
    let invalid = b"\xff\r\n";
    fs::write(&config.dictionary_path, invalid).unwrap();
    let result = sync_with(
        &config,
        &mut |update| {
            assert_eq!(update(Some(invalid)), None);
            Ok(())
        },
        &fixture.git,
        &mut |_| Ok(()),
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "辞書のファイルに、読める語がありません。"
    );
    assert_eq!(fs::read(&config.dictionary_path).unwrap(), invalid);
    assert_eq!(fixture.remote_dictionary(), "あ\t亜\n".as_bytes());
    assert_eq!(State::open(&config).unwrap().base().unwrap(), base);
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
fn cache_object_format_follows_the_remote() {
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    for format in ["sha256", "sha1"] {
        fs::remove_dir_all(&fixture.remote).unwrap();
        let _ = fs::remove_file(fixture.directory.0.join("seed-index"));
        fixture
            .git
            .checked(
                None,
                &[
                    "init",
                    "--bare",
                    "--template=",
                    "--initial-branch=main",
                    &format!("--object-format={format}"),
                    fixture.remote.to_str().unwrap(),
                ],
                None,
                None,
                false,
            )
            .unwrap();
        fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
        fixture.run(&config).unwrap();
        let state = State::open(&config).unwrap();
        assert_eq!(
            fixture
                .git
                .checked(
                    Some(&state.repo),
                    &["rev-parse", "--show-object-format"],
                    None,
                    None,
                    false
                )
                .unwrap(),
            format!("{format}\n").as_bytes()
        );
    }
}

fn mock_https(fixture: &mut Fixture, anonymous: &str) -> PathBuf {
    let marker = fixture.directory.0.join("push-called");
    let local = quote(fixture.remote.to_str().unwrap());
    intercept(
        fixture,
        &format!(
            "operation=\nfor arg do\ncase \"$arg\" in ls-remote|fetch|push) operation=$arg;; esac\ndone\n\
         if [ \"$GIT_CONFIG_GLOBAL\" = /dev/null ] && [ \"$operation\" = ls-remote ]; then\n{anonymous}\nfi\n\
         if [ \"$operation\" = push ]; then touch {}; fi\n\
         if [ -n \"$operation\" ]; then\nfor item do\narg=$1; shift\ncase \"$arg\" in\n\
         remote.*.url=*) arg=\"${{arg%%=*}}=\"{local};;\nhttps://*|ssh://*) arg={local};;\nesac\n\
         set -- \"$@\" \"$arg\"\ndone\nfi",
            quote(marker.to_str().unwrap())
        ),
    );
    marker
}

#[test]
fn anonymous_success_prevents_push_even_with_approval() {
    let mut fixture = Fixture::new("main");
    let mut config = fixture.config("a");
    config.remote = RemoteUrl::new("https://github.com/owner/repo").unwrap();
    config.approved_remote = Some(config.remote.as_str().to_owned());
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    let marker = mock_https(&mut fixture, "exit 0");
    assert_eq!(fixture.run(&config), Err(SyncError::PublicRepository));
    assert!(!marker.exists());
}

#[test]
fn known_host_timeouts_and_unknown_responses_never_use_approval() {
    for host in ["github.com", "gitlab.com", "bitbucket.org", "other.example"] {
        for timeout in [false, true] {
            let mut fixture = Fixture::new("main");
            let mut config = fixture.config("a");
            config.remote = RemoteUrl::new(format!("https://{host}/owner/repo")).unwrap();
            config.approved_remote = Some(config.remote.as_str().to_owned());
            fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
            let marker = mock_https(
                &mut fixture,
                if timeout {
                    "echo 'Operation timed out' >&2; exit 128"
                } else {
                    "echo 'Unrecognized response' >&2; exit 128"
                },
            );
            let result = fixture.run(&config);
            if host == "other.example" && !timeout {
                assert!(result.unwrap().sent);
                assert!(marker.exists());
            } else {
                assert_eq!(
                    result,
                    Err(if timeout {
                        SyncError::Connection
                    } else {
                        SyncError::PrivacyUnknown
                    })
                );
                assert!(!marker.exists());
            }
        }
    }
}

#[test]
fn rewrite_to_a_different_push_repository_stops_before_store() {
    let fixture = Fixture::new("main");
    let other = Fixture::new("main");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    add_config(
        &fixture,
        &format!(
            "[url \"{}\"]\npushInsteadOf = {}\n",
            other.remote.display(),
            fixture.remote.display()
        ),
    );
    let config = fixture.config("a");
    let mut called = false;
    let result = sync_with(
        &config,
        &mut |update| {
            called = true;
            update(None);
            Ok(())
        },
        &fixture.git,
        &mut |_| Ok(()),
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "gitの設定で、取り込む先と送る先が違います。"
    );
    assert!(!called);
    assert!(other.output(&["for-each-ref"]).is_empty());
}

#[test]
fn rewritten_addresses_are_validated_before_contact() {
    for target in [
        "http://example.invalid/repo",
        "ext::forbidden",
        "https://user@example.invalid/repo",
    ] {
        let fixture = Fixture::new("main");
        add_config(
            &fixture,
            &format!(
                "[url \"{target}\"]\ninsteadOf = {}\n",
                fixture.remote.display()
            ),
        );
        assert_eq!(
            fixture.run(&fixture.config("a")),
            Err(SyncError::InvalidRemote)
        );
    }
}

#[test]
fn public_check_uses_the_rewritten_push_address() {
    let mut fixture = Fixture::new("main");
    let mut config = fixture.config("a");
    let effective = "https://other.example/owner/repo";
    config.remote = RemoteUrl::new("https://github.com/owner/repo").unwrap();
    config.approved_remote = Some(config.remote.as_str().to_owned());
    add_config(
        &fixture,
        &format!(
            "[url \"{effective}\"]\ninsteadOf = {}\n",
            config.remote.as_str()
        ),
    );
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    let observed = fixture.directory.0.join("observed-address");
    let marker = mock_https(
        &mut fixture,
        &format!(
            "for arg do case \"$arg\" in https://*) printf '%s' \"$arg\" > {};; esac; done\necho 'Unrecognized response' >&2; exit 128",
            quote(observed.to_str().unwrap())
        ),
    );
    assert_eq!(fixture.run(&config), Err(SyncError::PrivacyUnknown));
    assert_eq!(fs::read_to_string(observed).unwrap(), effective);
    assert!(!marker.exists());
}

#[test]
fn private_probe_can_send_without_approval() {
    let mut fixture = Fixture::new("main");
    let mut config = fixture.config("a");
    config.remote = RemoteUrl::new("https://github.com/owner/repo").unwrap();
    config.approved_remote = None;
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    let marker = mock_https(&mut fixture, "echo 'Authentication failed' >&2; exit 128");
    assert!(fixture.run(&config).unwrap().sent);
    assert!(marker.exists());
}

#[test]
fn remote_alias_does_not_inherit_user_remote_settings_and_rewrites_once() {
    let fixture = Fixture::new("main");
    let other = Fixture::new("main");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    other.commit(&[("user-dictionary.tsv", "100644", "う\t宇\n".as_bytes())]);
    let mut config = fixture.config("a");
    let original = fixture.directory.0.join("alias.git");
    config.remote = RemoteUrl::new(original.to_str().unwrap()).unwrap();
    config.approved_remote = Some(config.remote.as_str().to_owned());
    add_config(
        &fixture,
        &format!(
            "[remote \"calliope\"]\nurl = {}\npushurl = {}\nmirror = true\n[url \"{}\"]\ninsteadOf = {}\n[url \"{}\"]\ninsteadOf = {}\n",
            other.remote.display(),
            other.remote.display(),
            fixture.remote.display(),
            original.display(),
            other.remote.display(),
            fixture.remote.display()
        ),
    );
    fs::write(&config.dictionary_path, "い\t伊\n").unwrap();
    fixture.run(&config).unwrap();
    assert_eq!(
        words(&fixture.remote_dictionary()),
        words("あ\t亜\nい\t伊\n".as_bytes())
    );
    assert_eq!(other.remote_dictionary(), "う\t宇\n".as_bytes());
}

#[test]
fn anonymous_probe_inherits_only_proxy_configuration() {
    if std::env::var_os("CALLIOPE_PROXY_TEST").is_none() {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .env_clear()
            .env("CALLIOPE_PROXY_TEST", "1")
            .env("CALLIOPE_ANONYMOUS_SECRET", "must-not-be-inherited")
            .args([
                "--exact",
                "tests::regressions::anonymous_probe_inherits_only_proxy_configuration",
            ]);
        for key in [
            "http_proxy",
            "https_proxy",
            "all_proxy",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
        ] {
            command.env(key, "http://environment-proxy.invalid:8080");
        }
        for key in ["no_proxy", "NO_PROXY"] {
            command.env(key, "localhost,127.0.0.1");
        }
        assert!(
            command.output().unwrap().status.success(),
            "匿名確認の設定検査に失敗"
        );
        return;
    }
    let mut fixture = Fixture::new("main");
    let mut config = fixture.config("a");
    config.remote = RemoteUrl::new("https://github.com/owner/repo").unwrap();
    config.approved_remote = None;
    add_config(
        &fixture,
        "[http]\nproxy = http://wrong-proxy.invalid\nextraHeader = Authorization: must-not-be-inherited\n[http \"https://github.com/\"]\nproxy = http://configured-proxy.invalid:8080\n[credential]\nhelper = must-not-be-used\n",
    );
    fs::write(
        fixture.git.home.as_ref().unwrap().join(".netrc"),
        "machine test login fake password fake\n",
    )
    .unwrap();
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    let marker = mock_https(
        &mut fixture,
        r#"
        [ "$GIT_CONFIG_NOSYSTEM" = 1 ] || exit 90
        [ "$LC_ALL" = C ] || exit 90
        [ ! -f "$HOME/.netrc" ] || exit 90
        [ -z "$CALLIOPE_ANONYMOUS_SECRET" ] || exit 90
        [ "$http_proxy" = http://environment-proxy.invalid:8080 ] || exit 90
        [ "$https_proxy" = http://environment-proxy.invalid:8080 ] || exit 90
        [ "$all_proxy" = http://environment-proxy.invalid:8080 ] || exit 90
        [ "$HTTP_PROXY" = http://environment-proxy.invalid:8080 ] || exit 90
        [ "$HTTPS_PROXY" = http://environment-proxy.invalid:8080 ] || exit 90
        [ "$ALL_PROXY" = http://environment-proxy.invalid:8080 ] || exit 90
        [ "$no_proxy" = localhost,127.0.0.1 ] || exit 90
        [ "$NO_PROXY" = localhost,127.0.0.1 ] || exit 90
        proxy= helper=
        for arg do
            case "$arg" in
                http.proxy=http://configured-proxy.invalid:8080) proxy=1;;
                credential.helper=) helper=1;;
                remote.*|http.extraHeader=*) exit 90;;
            esac
        done
        [ "$proxy" = 1 ] && [ "$helper" = 1 ] || exit 90
        if "$real" config --get http.extraHeader >/dev/null 2>&1; then exit 90; fi
        if "$real" config --get credential.helper >/dev/null 2>&1; then exit 90; fi
        echo 'Authentication failed' >&2
        exit 128
    "#,
    );
    assert!(fixture.run(&config).unwrap().sent);
    assert!(marker.exists());
}

#[test]
fn concurrent_syncs_for_the_same_cache_are_serialized() {
    use std::sync::mpsc;
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    let directory = config
        .cache_parent
        .join(crate::state::directory_name(&config));
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (started_tx, started_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let config = &config;
        let git = &fixture.git;
        let first = scope.spawn(move || {
            let mut initial = true;
            sync_with(
                config,
                &mut |update| {
                    if initial {
                        initial = false;
                        entered_tx.send(()).unwrap();
                        release_rx.recv().unwrap();
                    }
                    store(&config.dictionary_path, update)
                },
                git,
                &mut |_| Ok(()),
            )
        });
        entered_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let second = scope.spawn(move || {
            started_tx.send(()).unwrap();
            sync_with(
                config,
                &mut |update| store(&config.dictionary_path, update),
                git,
                &mut |_| Ok(()),
            )
        });
        started_rx.recv().unwrap();
        let locked = fs::File::open(directory).unwrap().try_lock().is_err();
        release_tx.send(()).unwrap();
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();
        assert!(locked, "同じ控えの同期中はディレクトリをロックする");
    });
    assert_eq!(fixture.remote_dictionary(), "あ\t亜\n".as_bytes());
    assert_eq!(
        fs::read(&config.dictionary_path).unwrap(),
        fixture.remote_dictionary()
    );
}

#[test]
fn ext_rewrites_cannot_start_a_remote_helper() {
    let fixture = Fixture::new("main");
    let marker = fixture.directory.0.join("ext-ran");
    let helper = fixture.directory.script(
        "ext-helper",
        &format!("touch {}\nexit 1", quote(marker.to_str().unwrap())),
    );
    add_config(
        &fixture,
        &format!(
            "[protocol \"ext\"]\nallow = always\n[url \"ext::{}\"]\ninsteadOf = {}\n",
            helper.display(),
            fixture.remote.display()
        ),
    );
    assert_eq!(
        fixture.run(&fixture.config("a")),
        Err(SyncError::InvalidRemote)
    );
    let output = fixture
        .git
        .run(
            None,
            &["ls-remote", fixture.remote.to_str().unwrap()],
            None,
            None,
            true,
        )
        .unwrap();
    assert!(!output.status.success());
    assert!(!marker.exists());
}

#[test]
fn six_macs_exchange_fifteen_rounds_without_git_errors() {
    let fixture = Fixture::new("main");
    let configs: Vec<_> = (0..6)
        .map(|index| fixture.config(&format!("mac{index}")))
        .collect();
    for round in 0..15 {
        for (index, config) in configs.iter().enumerate() {
            let mut bytes = fs::read(&config.dictionary_path).unwrap_or_default();
            bytes.extend_from_slice(format!("あ\t語{round}-{index}\n").as_bytes());
            fs::write(&config.dictionary_path, bytes).unwrap();
        }
        std::thread::scope(|scope| {
            let handles: Vec<_> = configs
                .iter()
                .map(|config| {
                    let git = &fixture.git;
                    scope.spawn(move || {
                        sync_with(
                            config,
                            &mut |update| store(&config.dictionary_path, update),
                            git,
                            &mut |_| Ok(()),
                        )
                    })
                })
                .collect();
            for handle in handles {
                if let Err(error) = handle.join().unwrap() {
                    assert_eq!(error, SyncError::ConcurrentUpdates);
                }
            }
        });
    }
    for _ in 0..2 {
        for config in &configs {
            fixture.run(config).unwrap();
        }
    }
    let expected = words(&fixture.remote_dictionary());
    assert_eq!(expected.len(), 90);
    for config in &configs {
        assert_eq!(words(&fs::read(&config.dictionary_path).unwrap()), expected);
    }
}

#[test]
fn push_does_not_follow_annotated_tags() {
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&config).unwrap();
    let state = State::open(&config).unwrap();
    fixture
        .git
        .checked(
            Some(&state.repo),
            &[
                "tag",
                "-a",
                "private-tag",
                "refs/calliope/remote",
                "-m",
                "tag",
            ],
            None,
            None,
            false,
        )
        .unwrap();
    drop(state);
    add_config(&fixture, "[push]\nfollowTags = true\n");
    fs::write(&config.dictionary_path, "あ\t亜\nい\t伊\n").unwrap();
    fixture.run(&config).unwrap();
    assert!(fixture.output(&["for-each-ref", "refs/tags/"]).is_empty());
}

#[test]
fn unreadable_guard_uses_only_the_last_store_callback() {
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    let valid = "あ\t亜\n".as_bytes();
    fs::write(&config.dictionary_path, valid).unwrap();
    fixture.run(&config).unwrap();
    assert_eq!(
        sync_with(
            &config,
            &mut |update| {
                assert_eq!(update(Some(b"\xff")), None);
                assert_eq!(update(Some(valid)), None);
                Ok(())
            },
            &fixture.git,
            &mut |_| Ok(())
        )
        .unwrap(),
        SyncReport::default()
    );
    assert_eq!(
        sync_with(
            &config,
            &mut |update| {
                update(Some("あ\t亜\nい\t伊\n".as_bytes()));
                assert_eq!(update(Some(b"\xff")), None);
                Ok(())
            },
            &fixture.git,
            &mut |_| Ok(())
        ),
        Err(SyncError::LocalUnreadable)
    );
    assert_eq!(fixture.remote_dictionary(), valid);
}

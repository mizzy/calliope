use super::*;

#[path = "convergence_tests.rs"]
mod convergence;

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
    assert_eq!(fixture.run(&config), Err(SyncError::ConcurrentUpdates));
    assert_eq!(fs::read(attempts).unwrap(), b"xxx");
    assert_eq!(
        fs::read(&config.dictionary_path).unwrap(),
        "あ\t亜\nい\t伊\n".as_bytes()
    );
    assert_eq!(
        open_state(&config).base().unwrap().unwrap(),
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
        &mut |update, commit| {
            reads += 1;
            store(&config.dictionary_path, update, commit)
        },
        &fixture.git,
        &mut |_| Ok(()),
    )
    .unwrap();
    assert!(report.sent);
    assert_eq!(reads, 4);
    assert_eq!(
        open_state(&config).base().unwrap().unwrap(),
        fixture.remote_dictionary()
    );
}

#[test]
fn concurrent_updates_after_three_successful_pushes_keep_the_cache() {
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&config).unwrap();
    let marker = open_state(&config).repo.join("keep");
    fs::write(&marker, "keep").unwrap();
    fs::write(&config.dictionary_path, "あ\t亜\nい\t伊\n").unwrap();
    let mut pushes = 0;
    let result = sync_with(
        &config,
        &mut |update, commit| store(&config.dictionary_path, update, commit),
        &fixture.git,
        &mut |phase| {
            if phase == Phase::AfterPush {
                pushes += 1;
                let mut local = fs::read(&config.dictionary_path).unwrap();
                local.extend_from_slice(format!("え\t絵{pushes}\n").as_bytes());
                fs::write(&config.dictionary_path, local).unwrap();
                let mut remote = fixture.remote_dictionary();
                remote.extend_from_slice(format!("う\t宇{pushes}\n").as_bytes());
                fixture.commit(&[("user-dictionary.tsv", "100644", &remote)]);
            }
            Ok(())
        },
    );
    assert_eq!(result, Err(SyncError::ConcurrentUpdates));
    assert_eq!(pushes, 3);
    assert_eq!(fs::read(marker).unwrap(), b"keep");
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
        &mut |update, commit| {
            called = true;
            update(LocalDictionary::Missing);
            commit()
        },
        &fixture.git,
        &mut |_| Ok(()),
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "同期先の既定のブランチがわかりません。"
    );
    assert!(!called);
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
        let state = open_state(&config);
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
            "operation=\nfor arg do\ncase \"$arg\" in ls-remote|fetch|push) operation=$arg;; --get-url) operation=;; esac\ndone\n\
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
        &mut |update, commit| {
            called = true;
            update(LocalDictionary::Missing);
            commit()
        },
        &fixture.git,
        &mut |_| Ok(()),
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "gitの設定（insteadOf、pushInsteadOf）で、取り込む先と送る先が違います。"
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
            Err(SyncError::RemoteRewrite)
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
                "tests::git_sync::anonymous_probe_inherits_only_proxy_configuration",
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
fn concurrent_sync_for_the_same_cache_returns_busy_without_waiting() {
    use std::sync::mpsc;
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let config = &config;
        let git = &fixture.git;
        let first = scope.spawn(move || {
            let mut initial = true;
            sync_with(
                config,
                &mut |update, commit| {
                    if initial {
                        initial = false;
                        entered_tx.send(()).unwrap();
                        release_rx.recv().unwrap();
                    }
                    store(&config.dictionary_path, update, commit)
                },
                git,
                &mut |_| Ok(()),
            )
        });
        entered_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let second = scope.spawn(move || {
            let result = sync_with(
                config,
                &mut |update, commit| store(&config.dictionary_path, update, commit),
                git,
                &mut |_| Ok(()),
            );
            done_tx.send(result.clone()).unwrap();
            result
        });
        let completed = done_rx.recv_timeout(std::time::Duration::from_secs(10));
        release_tx.send(()).unwrap();
        first.join().unwrap().unwrap();
        assert_eq!(second.join().unwrap(), Err(SyncError::Busy));
        assert_eq!(completed.unwrap(), Err(SyncError::Busy));
    });
    assert_eq!(fixture.remote_dictionary(), "あ\t亜\n".as_bytes());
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
        Err(SyncError::RemoteRewrite)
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
fn three_macs_exchange_five_rounds_without_git_errors() {
    let fixture = Fixture::new("main");
    let configs: Vec<_> = (0..3)
        .map(|index| fixture.config(&format!("mac{index}")))
        .collect();
    for round in 0..5 {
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
                            &mut |update, commit| store(&config.dictionary_path, update, commit),
                            git,
                            &mut |_| Ok(()),
                        )
                    })
                })
                .collect();
            for handle in handles {
                if let Err(error) = handle.join().unwrap() {
                    assert!(matches!(
                        error,
                        SyncError::ConcurrentUpdates | SyncError::Busy
                    ));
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
    assert_eq!(expected.len(), 15);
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
    let state = open_state(&config);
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
fn push_access_denials_have_a_distinct_error() {
    for reason in [
        "Authentication failed for secret",
        "Write access to repository not granted.",
    ] {
        let mut fixture = Fixture::new("main");
        let config = fixture.config("a");
        fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
        intercept(
            &mut fixture,
            &format!(
                "for arg do if [ \"$arg\" = push ]; then printf '%s\\n' {} >&2; exit 128; fi; done",
                quote(reason),
            ),
        );
        assert_eq!(fixture.run(&config), Err(SyncError::PushPermissionDenied));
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

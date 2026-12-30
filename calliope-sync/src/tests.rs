use super::*;
use crate::git::Git;
use crate::state::State;
use crate::test_support::TestDirectory;
use calliope_dict::user_dict::UserDictionary;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[path = "git_sync_tests.rs"]
mod git_sync;

#[test]
fn messages_explain_remote_failures_without_disclosing_addresses() {
    for (error, message) in [
        (
            SyncError::PublicRepository,
            "公開のリポジトリなので、送っていません。リポジトリを非公開にしてください。",
        ),
        (
            SyncError::RepositoryUnavailable,
            "同期先のリポジトリが見つからないか、見る権限がありません。アドレスと権限を確かめてください。",
        ),
        (
            SyncError::InvalidRemote,
            "同期先のアドレスの書き方が正しくありません。使える書き方は、READMEの「別のMacと合わせる」にあります。",
        ),
        (
            SyncError::RemoteMismatch,
            "gitの設定（insteadOf、pushInsteadOf）で、取り込む先と送る先が違います。",
        ),
        (
            SyncError::RemoteNotFile,
            "同期先の辞書がふつうのファイルではありません。",
        ),
        (
            SyncError::DefaultBranchUnknown,
            "同期先の既定のブランチがわかりません。",
        ),
    ] {
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn discard_bases_removes_only_immediate_directory_bases_without_following_links() {
    use std::os::unix::fs::symlink;
    let directory = TestDirectory::new();
    let parent = directory.0.join("cache");
    for name in ["a", "b"] {
        let cache = parent.join(name);
        fs::create_dir_all(cache.join("repo.git")).unwrap();
        fs::write(cache.join("base.tsv"), "あ\t亜\n").unwrap();
        fs::write(cache.join("keep"), "keep").unwrap();
        fs::write(cache.join("repo.git/base.tsv"), "keep").unwrap();
    }
    let outside = directory.0.join("outside");
    fs::create_dir_all(outside.join("nested")).unwrap();
    fs::write(outside.join("base.tsv"), "keep").unwrap();
    fs::write(outside.join("nested/base.tsv"), "keep").unwrap();
    symlink(&outside, parent.join("directory-link")).unwrap();
    fs::create_dir(parent.join("file-link")).unwrap();
    symlink(outside.join("base.tsv"), parent.join("file-link/base.tsv")).unwrap();
    fs::write(parent.join("base.tsv"), "keep").unwrap();
    discard_bases(&parent);
    for name in ["a", "b"] {
        assert!(!parent.join(name).join("base.tsv").exists());
        assert_eq!(fs::read(parent.join(name).join("keep")).unwrap(), b"keep");
        assert!(parent.join(name).join("repo.git/base.tsv").exists());
    }
    assert!(fs::symlink_metadata(parent.join("file-link/base.tsv")).is_err());
    assert_eq!(fs::read(outside.join("base.tsv")).unwrap(), b"keep");
    assert_eq!(fs::read(parent.join("base.tsv")).unwrap(), b"keep");
    let linked_parent = directory.0.join("linked-parent");
    symlink(&outside, &linked_parent).unwrap();
    discard_bases(&linked_parent);
    assert!(!outside.join("nested/base.tsv").exists());
}

#[test]
fn discard_bases_ignores_missing_paths_and_continues_after_failure() {
    use std::os::unix::fs::PermissionsExt;
    let directory = TestDirectory::new();
    let missing = directory.0.join("missing");
    discard_bases(&missing);
    assert!(!missing.exists());
    let parent = directory.0.join("cache");
    let denied = parent.join("denied");
    let other = parent.join("other");
    for cache in [&denied, &other] {
        fs::create_dir_all(cache).unwrap();
        fs::write(cache.join("base.tsv"), "あ\t亜\n").unwrap();
    }
    fs::set_permissions(&denied, fs::Permissions::from_mode(0o500)).unwrap();
    discard_bases(&parent);
    fs::set_permissions(&denied, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(denied.join("base.tsv").exists());
    assert!(!other.join("base.tsv").exists());
    discard_bases(&denied.join("base.tsv"));
    assert!(denied.join("base.tsv").exists());
}

fn retry_busy<T>(mut run: impl FnMut() -> Result<T, SyncError>) -> Result<T, SyncError> {
    // 並行テストのforkが一時的に継承したロックの解放だけを待つ。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match run() {
            Err(SyncError::Busy) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(5))
            }
            result => return result,
        }
    }
}

fn open_state(config: &SyncConfig) -> State {
    retry_busy(|| State::open(config, &config.remote)).unwrap()
}

struct Fixture {
    directory: TestDirectory,
    git: Git,
    remote: PathBuf,
}

impl Fixture {
    fn new(branch: &str) -> Self {
        let directory = TestDirectory::new();
        let git = directory.git();
        let remote = directory.0.join("remote.git");
        git.checked(
            None,
            &[
                "init",
                "--bare",
                "--template=",
                "--initial-branch",
                branch,
                remote.to_str().unwrap(),
            ],
            None,
            None,
            false,
        )
        .unwrap();
        git.checked(
            Some(&remote),
            &["config", "core.hooksPath", "/dev/null"],
            None,
            None,
            false,
        )
        .unwrap();
        Self {
            directory,
            git,
            remote,
        }
    }

    fn config(&self, mac: &str) -> SyncConfig {
        let remote = self.remote.to_str().unwrap().to_owned();
        SyncConfig {
            remote: RemoteUrl::new(remote.clone()).unwrap(),
            approved_remote: Some(remote),
            cache_parent: self.directory.0.join(mac),
            dictionary_path: self.directory.0.join(format!("{mac}.tsv")),
        }
    }

    fn run(&self, config: &SyncConfig) -> Result<SyncReport, SyncError> {
        retry_busy(|| {
            sync_with(
                config,
                &mut |update, commit| store(&config.dictionary_path, update, commit),
                &self.git,
                &mut |_| Ok(()),
            )
        })
    }

    fn output(&self, args: &[&str]) -> Vec<u8> {
        self.git
            .checked(Some(&self.remote), args, None, None, false)
            .unwrap()
    }

    fn remote_dictionary(&self) -> Vec<u8> {
        self.output(&["show", "HEAD:user-dictionary.tsv"])
    }

    fn commit(&self, files: &[(&str, &str, &[u8])]) -> String {
        let index = self.directory.0.join("seed-index");
        let head = self
            .git
            .run(
                Some(&self.remote),
                &["rev-parse", "--verify", "HEAD"],
                None,
                None,
                false,
            )
            .unwrap();
        let parent = head
            .status
            .success()
            .then(|| String::from_utf8(head.stdout).unwrap().trim().to_owned());
        self.git
            .checked(
                Some(&self.remote),
                if parent.is_some() {
                    &["read-tree", "HEAD"]
                } else {
                    &["read-tree", "--empty"]
                },
                None,
                Some(&index),
                false,
            )
            .unwrap();
        for &(path, mode, bytes) in files {
            if mode == "remove" {
                self.git
                    .checked(
                        Some(&self.remote),
                        &["update-index", "--index-info"],
                        Some(format!("0 {}\t{path}\n", "0".repeat(40)).as_bytes()),
                        Some(&index),
                        false,
                    )
                    .unwrap();
            } else {
                let oid = String::from_utf8(
                    self.git
                        .checked(
                            Some(&self.remote),
                            &["hash-object", "-w", "--no-filters", "--stdin"],
                            Some(bytes),
                            None,
                            false,
                        )
                        .unwrap(),
                )
                .unwrap();
                self.git
                    .checked(
                        Some(&self.remote),
                        &[
                            "update-index",
                            "--add",
                            "--cacheinfo",
                            &format!("{mode},{},{path}", oid.trim()),
                        ],
                        None,
                        Some(&index),
                        false,
                    )
                    .unwrap();
            }
        }
        let tree = String::from_utf8(
            self.git
                .checked(
                    Some(&self.remote),
                    &["write-tree"],
                    None,
                    Some(&index),
                    false,
                )
                .unwrap(),
        )
        .unwrap();
        let mut args = vec!["commit-tree", tree.trim(), "-m", "seed"];
        if let Some(parent) = &parent {
            args.extend(["-p", parent]);
        }
        let oid = String::from_utf8(
            self.git
                .checked(Some(&self.remote), &args, None, None, false)
                .unwrap(),
        )
        .unwrap()
        .trim()
        .to_owned();
        self.git
            .checked(
                Some(&self.remote),
                &["update-ref", "HEAD", &oid],
                None,
                None,
                false,
            )
            .unwrap();
        oid
    }
}

fn store(
    path: &Path,
    update: &mut DictionaryUpdate<'_>,
    commit: &mut DictionaryCommit<'_>,
) -> Result<(), String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err("読めません。".to_owned()),
    };
    if let Some(updated) = update(
        bytes
            .as_deref()
            .map_or(LocalDictionary::Missing, LocalDictionary::Present),
    ) {
        fs::write(path, updated).map_err(|_| "書けません。".to_owned())?;
    }
    commit()
}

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

#[test]
fn synchronizes_an_empty_remote_and_creates_no_repeated_commits() {
    let fixture = Fixture::new("main");
    let a = fixture.config("a");
    fs::write(&a.dictionary_path, "あ\t亜\n").unwrap();
    assert_eq!(
        fixture.run(&a).unwrap(),
        SyncReport {
            imported: false,
            sent: true
        }
    );
    let head = fixture.output(&["rev-parse", "HEAD"]);
    assert_eq!(fixture.remote_dictionary(), "あ\t亜\n".as_bytes());
    for _ in 0..10 {
        assert_eq!(fixture.run(&a).unwrap(), SyncReport::default());
    }
    assert_eq!(fixture.output(&["rev-parse", "HEAD"]), head);
}

#[test]
fn preserves_other_files_default_branch_parent_and_message() {
    let fixture = Fixture::new("dictionary");
    let parent = fixture.commit(&[
        ("notes.txt", "100644", b"untouched"),
        ("nested/file", "100755", b"also untouched"),
    ]);
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&config).unwrap();
    assert_eq!(fixture.output(&["show", "HEAD:notes.txt"]), b"untouched");
    assert_eq!(
        fixture.output(&["show", "HEAD:nested/file"]),
        b"also untouched"
    );
    assert_eq!(
        fixture.output(&["log", "-1", "--format=%P"]),
        format!("{parent}\n").as_bytes()
    );
    assert_eq!(
        fixture.output(&["log", "-1", "--format=%s"]),
        "ユーザー辞書を更新\n".as_bytes()
    );
    assert_eq!(
        fixture.output(&["diff-tree", "--no-commit-id", "--name-only", "-r", "HEAD"]),
        b"user-dictionary.tsv\n"
    );
    assert_eq!(
        fixture.output(&["symbolic-ref", "HEAD"]),
        b"refs/heads/dictionary\n"
    );
}

#[test]
fn three_macs_exchange_additions_deletions_and_simultaneous_changes() {
    let fixture = Fixture::new("main");
    let configs = [
        fixture.config("a"),
        fixture.config("b"),
        fixture.config("c"),
    ];
    for config in &configs {
        fs::write(&config.dictionary_path, "あ\t亜\nい\t伊\n").unwrap();
        fixture.run(config).unwrap();
    }
    fs::write(&configs[0].dictionary_path, "あ\t亜\nう\t宇\n").unwrap();
    fs::write(&configs[1].dictionary_path, "い\t伊\nえ\t絵\n").unwrap();
    fs::write(&configs[2].dictionary_path, "あ\t亜\nい\t伊\nお\t尾\n").unwrap();
    for mac in [2, 0, 1, 2, 1, 0] {
        fixture.run(&configs[mac]).unwrap();
    }
    let expected = words("う\t宇\nえ\t絵\nお\t尾\n".as_bytes());
    assert_eq!(words(&fixture.remote_dictionary()), expected);
    for config in &configs {
        assert_eq!(words(&fs::read(&config.dictionary_path).unwrap()), expected);
    }
}

#[test]
fn recovers_a_missing_local_or_remote_file_as_a_union() {
    let fixture = Fixture::new("main");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    let config = fixture.config("a");
    assert!(fixture.run(&config).unwrap().imported);
    fs::remove_file(&config.dictionary_path).unwrap();
    assert!(fixture.run(&config).unwrap().imported);
    assert_eq!(
        fs::read(&config.dictionary_path).unwrap(),
        "あ\t亜\n".as_bytes()
    );
    fixture.commit(&[("user-dictionary.tsv", "remove", b"")]);
    assert!(fixture.run(&config).unwrap().sent);
    assert_eq!(fixture.remote_dictionary(), "あ\t亜\n".as_bytes());
}

#[test]
fn unknown_remotes_require_an_exact_approval_after_importing() {
    let fixture = Fixture::new("main");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    let mut config = fixture.config("a");
    fs::write(&config.dictionary_path, "い\t伊\n".as_bytes()).unwrap();
    for approval in [None, Some("different".to_owned())] {
        config.approved_remote = approval;
        assert_eq!(
            fixture.run(&config),
            Err(SyncError::PrivacyUnknownApprovable)
        );
        assert_eq!(
            words(&fs::read(&config.dictionary_path).unwrap()),
            words("あ\t亜\nい\t伊\n".as_bytes())
        );
        assert_eq!(fixture.remote_dictionary(), "あ\t亜\n".as_bytes());
    }
    config.approved_remote = Some(config.remote.as_str().to_owned());
    assert!(fixture.run(&config).unwrap().sent);
}

#[test]
fn recreated_dictionary_keeps_new_words_and_restores_words_from_the_base() {
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\nい\t伊\n").unwrap();
    fixture.run(&config).unwrap();
    fs::write(&config.dictionary_path, "う\t宇\n").unwrap();
    let mut recreated = true;
    sync_with(
        &config,
        &mut |update, commit| {
            let bytes = fs::read(&config.dictionary_path).unwrap();
            let local = if recreated {
                LocalDictionary::Recreated(&bytes)
            } else {
                LocalDictionary::Present(&bytes)
            };
            if let Some(bytes) = update(local) {
                fs::write(&config.dictionary_path, bytes).unwrap();
            }
            recreated = false;
            commit()
        },
        &fixture.git,
        &mut |_| Ok(()),
    )
    .unwrap();
    assert_eq!(
        words(&fixture.remote_dictionary()),
        words("あ\t亜\nい\t伊\nう\t宇\n".as_bytes())
    );
}

#[test]
fn privacy_messages_explain_only_applicable_approval() {
    assert_eq!(
        SyncError::PrivacyUnknownApprovable.to_string(),
        "公開かどうか確かめられないので、送っていません。送ってよければ、設定UserDictionarySyncApprovedRemoteで認めてください。"
    );
    assert_eq!(
        SyncError::PrivacyUnknown.to_string(),
        "公開かどうか確かめられなかったので、送っていません。"
    );
}

#[test]
fn cache_identity_permissions_and_base_are_separate_from_the_repo() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new("main");
    let mut config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&config).unwrap();
    let state = open_state(&config);
    let mut contents: Vec<_> = fs::read_dir(&state.directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    contents.sort();
    assert_eq!(contents, ["base.tsv", "repo.git"]);
    assert_eq!(
        fs::metadata(&state.directory).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&state.repo).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(state.directory.join("base.tsv"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(state.base().unwrap().unwrap(), fixture.remote_dictionary());
    let first = state.directory.clone();
    drop(state);
    config.dictionary_path = fixture.directory.0.join("different.tsv");
    let state = open_state(&config);
    assert_ne!(state.directory, first);
    assert_eq!(state.base().unwrap(), None);
    drop(state);
    config.dictionary_path = fixture.directory.0.join("a.tsv");
    config.remote = RemoteUrl::new("/another/repo").unwrap();
    assert_ne!(open_state(&config).directory, first);
}

#[test]
fn the_public_entry_point_uses_the_child_process_environment() {
    if let Some(root) = std::env::var_os("CALLIOPE_SYNC_TEST_ROOT") {
        let root = PathBuf::from(root);
        let remote = root.join("remote.git").to_str().unwrap().to_owned();
        let config = SyncConfig {
            remote: RemoteUrl::new(remote.clone()).unwrap(),
            approved_remote: Some(remote),
            cache_parent: root.join("public-cache"),
            dictionary_path: root.join("public.tsv"),
        };
        let git = Git::user().unwrap();
        assert_eq!(
            git.command(None, None)
                .get_envs()
                .find(|(key, _)| *key == "GIT_DEFAULT_HASH")
                .unwrap()
                .1,
            None
        );
        if std::env::var_os("PATH").is_none() {
            let command = git.command(None, None);
            let path = command
                .get_envs()
                .find(|(key, _)| *key == "PATH")
                .unwrap()
                .1;
            assert_eq!(
                path,
                Some(std::ffi::OsStr::new(
                    "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin"
                ))
            );
        }
        assert_eq!(
            git.ssh,
            std::env::var_os("GIT_SSH_COMMAND").unwrap_or_else(|| "custom-ssh -v".into())
        );
        sync(&config, |update, commit| {
            store(&config.dictionary_path, update, commit)
        })
        .unwrap();
        return;
    }
    let fixture = Fixture::new("main");
    let home = fixture.git.home.as_ref().unwrap();
    let config = home.join("config");
    let contents = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        format!("{contents}[core]\nsshCommand = custom-ssh -v\n"),
    )
    .unwrap();
    fs::write(fixture.directory.0.join("public.tsv"), "あ\t亜\n").unwrap();
    for ssh in [None, Some("environment-ssh -v")] {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .env_clear()
            .env("HOME", home)
            .env("GIT_CONFIG_GLOBAL", &config)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_DEFAULT_HASH", "sha256")
            .env("CALLIOPE_SYNC_TEST_ROOT", &fixture.directory.0)
            .env("GIT_DIR", fixture.directory.0.join("wrong-repository"))
            .env("GIT_WORK_TREE", fixture.directory.0.join("wrong-work-tree"))
            .env("GIT_INDEX_FILE", fixture.directory.0.join("wrong-index"))
            .env(
                "GIT_OBJECT_DIRECTORY",
                fixture.directory.0.join("wrong-objects"),
            )
            .args([
                "--exact",
                "tests::the_public_entry_point_uses_the_child_process_environment",
            ]);
        if let Some(ssh) = ssh {
            command.env("GIT_SSH_COMMAND", ssh);
        } else {
            command.env("PATH", "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin");
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "公開関数の子プロセス検査に失敗");
    }
    assert_eq!(fixture.remote_dictionary(), "あ\t亜\n".as_bytes());
}

#[test]
fn retries_a_push_race_started_inside_store() {
    let fixture = Fixture::new("main");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    let a = fixture.config("a");
    let b = fixture.config("b");
    fixture.run(&a).unwrap();
    fixture.run(&b).unwrap();
    fs::write(&a.dictionary_path, "あ\t亜\nい\t伊\n").unwrap();
    let mut calls = 0;
    let report = sync_with(
        &a,
        &mut |update, commit| {
            calls += 1;
            store(&a.dictionary_path, update, commit)?;
            if calls == 1 {
                fs::write(&b.dictionary_path, "あ\t亜\nう\t宇\n").unwrap();
                fixture.run(&b).unwrap();
            }
            Ok(())
        },
        &fixture.git,
        &mut |_| Ok(()),
    )
    .unwrap();
    assert_eq!(calls, 3);
    assert_eq!(
        report,
        SyncReport {
            imported: true,
            sent: true
        }
    );
    fixture.run(&b).unwrap();
    assert_eq!(
        words(&fixture.remote_dictionary()),
        words("あ\t亜\nい\t伊\nう\t宇\n".as_bytes())
    );
    assert_eq!(
        words(&fs::read(&a.dictionary_path).unwrap()),
        words(&fs::read(&b.dictionary_path).unwrap())
    );
}

#[test]
fn stops_after_three_push_races() {
    let fixture = Fixture::new("main");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    let a = fixture.config("a");
    let b = fixture.config("b");
    fixture.run(&a).unwrap();
    fixture.run(&b).unwrap();
    fs::write(&a.dictionary_path, "あ\t亜\nい\t伊\n").unwrap();
    let mut calls = 0;
    let result = sync_with(
        &a,
        &mut |update, commit| {
            calls += 1;
            store(&a.dictionary_path, update, commit)?;
            let mut bytes = fs::read(&b.dictionary_path).unwrap();
            bytes.extend_from_slice(format!("う\t宇{calls}\n").as_bytes());
            fs::write(&b.dictionary_path, bytes).unwrap();
            fixture.run(&b).unwrap();
            Ok(())
        },
        &fixture.git,
        &mut |_| Ok(()),
    );
    assert_eq!(result, Err(SyncError::ConcurrentUpdates));
    assert_eq!(calls, 3);
}

#[test]
fn only_the_last_store_callback_controls_the_outgoing_content() {
    let fixture = Fixture::new("main");
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    let config = fixture.config("a");
    let mut first = true;
    let report = sync_with(
        &config,
        &mut |update, commit| {
            if !first {
                return store(&config.dictionary_path, update, commit);
            }
            first = false;
            assert!(update(LocalDictionary::Present("い\t捨てた結果\n".as_bytes())).is_some());
            let bytes = "う\t最後の結果\n".as_bytes();
            fs::write(
                &config.dictionary_path,
                update(LocalDictionary::Present(bytes)).unwrap_or_else(|| bytes.to_vec()),
            )
            .unwrap();
            commit()
        },
        &fixture.git,
        &mut |_| Ok(()),
    )
    .unwrap();
    assert!(report.sent);
    assert_eq!(
        words(&fixture.remote_dictionary()),
        words("あ\t亜\nう\t最後の結果\n".as_bytes())
    );
}

#[test]
fn deletion_after_an_interrupted_send_does_not_resurrect_imported_words() {
    for stop in [Phase::AfterBase, Phase::BeforePush] {
        let fixture = Fixture::new("main");
        fixture.commit(&[(
            "user-dictionary.tsv",
            "100644",
            "あ\t取り込む語\n".as_bytes(),
        )]);
        let config = fixture.config("a");
        fs::write(&config.dictionary_path, "い\t手元の語\n").unwrap();
        assert_eq!(
            sync_with(
                &config,
                &mut |update, commit| store(&config.dictionary_path, update, commit),
                &fixture.git,
                &mut |phase| {
                    if phase == stop {
                        Err(SyncError::Git("git"))
                    } else {
                        Ok(())
                    }
                }
            ),
            Err(SyncError::Git("git"))
        );
        assert_eq!(
            words(&fs::read(&config.dictionary_path).unwrap()),
            words("あ\t取り込む語\nい\t手元の語\n".as_bytes())
        );
        fs::write(&config.dictionary_path, "い\t手元の語\n").unwrap();
        fixture.run(&config).unwrap();
        assert_eq!(fixture.remote_dictionary(), "い\t手元の語\n".as_bytes());
    }
}

#[test]
fn interrupted_syncs_converge_without_an_intervening_edit() {
    for stop in [
        Phase::AfterStore,
        Phase::AfterBase,
        Phase::BeforePush,
        Phase::AfterPush,
    ] {
        let fixture = Fixture::new("main");
        fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
        let config = fixture.config("a");
        fs::write(&config.dictionary_path, "い\t伊\n").unwrap();
        assert_eq!(
            sync_with(
                &config,
                &mut |update, commit| store(&config.dictionary_path, update, commit),
                &fixture.git,
                &mut |phase| if phase == stop {
                    Err(SyncError::Git("git"))
                } else {
                    Ok(())
                },
            ),
            Err(SyncError::Git("git"))
        );
        fixture.run(&config).unwrap();
        let expected = words("あ\t亜\nい\t伊\n".as_bytes());
        assert_eq!(words(&fixture.remote_dictionary()), expected);
        assert_eq!(words(&fs::read(&config.dictionary_path).unwrap()), expected);
        assert_eq!(fixture.run(&config).unwrap(), SyncReport::default());
    }
}

#[test]
fn corrupt_repositories_and_leftover_git_locks_are_discarded() {
    for corrupt_file in [None, Some("shallow.lock")] {
        let fixture = Fixture::new("main");
        let config = fixture.config("a");
        fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
        fixture.run(&config).unwrap();
        let state = open_state(&config);
        let repo = state.repo.clone();
        let base = state.base().unwrap();
        if let Some(file) = corrupt_file {
            fs::write(repo.join(file), b"stale").unwrap();
        } else {
            fs::remove_dir_all(&repo).unwrap();
            fs::write(&repo, b"corrupt").unwrap();
        }
        drop(state);
        fixture.commit(&[(
            "user-dictionary.tsv",
            "100644",
            "あ\t亜\nい\t伊\n".as_bytes(),
        )]);
        assert!(matches!(fixture.run(&config), Err(SyncError::Git(_))));
        assert!(!repo.exists());
        assert_eq!(open_state(&config).base().unwrap(), base);
        fixture.run(&config).unwrap();
        assert_eq!(
            words(&fs::read(&config.dictionary_path).unwrap()),
            words(&fixture.remote_dictionary())
        );
    }
}

#[test]
fn symlinks_directories_and_oversized_dictionaries_are_rejected_before_store() {
    for (path, mode, bytes, expected) in [
        (
            "user-dictionary.tsv",
            "120000",
            b"target".to_vec(),
            SyncError::RemoteNotFile,
        ),
        (
            "user-dictionary.tsv/child",
            "100644",
            b"child".to_vec(),
            SyncError::RemoteNotFile,
        ),
        (
            "user-dictionary.tsv",
            "100644",
            vec![b'x'; repository::MAX_DICTIONARY_BYTES + 1],
            SyncError::DictionaryTooLarge,
        ),
    ] {
        let fixture = Fixture::new("main");
        fixture.commit(&[(path, mode, &bytes)]);
        let config = fixture.config("a");
        assert_eq!(
            sync_with(
                &config,
                &mut |_, _| panic!("storeを呼ばない"),
                &fixture.git,
                &mut |_| Ok(())
            ),
            Err(expected)
        );
    }
}

#[test]
fn hooks_do_not_run_and_missing_identity_is_reported_without_stderr() {
    let fixture = Fixture::new("main");
    let hooks = fixture.directory.0.join("hooks");
    fs::create_dir(&hooks).unwrap();
    let marker = fixture.directory.0.join("hook-ran");
    for name in [
        "pre-push",
        "pre-commit",
        "post-commit",
        "pre-auto-gc",
        "pre-receive",
        "post-receive",
        "update",
    ] {
        let script = fixture
            .directory
            .script(name, &format!("touch '{}'\nexit 1", marker.display()));
        fs::rename(script, hooks.join(name)).unwrap();
    }
    let home = fixture.git.home.as_ref().unwrap();
    let user_config = home.join("config");
    let initial = fs::read_to_string(&user_config).unwrap();
    fs::write(
        &user_config,
        format!(
            "{initial}[core]\nhooksPath = {}\n[commit]\ngpgSign = true\n",
            hooks.display()
        ),
    )
    .unwrap();
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t秘密の語\n").unwrap();
    fixture.run(&config).unwrap();
    assert!(!marker.exists());
    fs::write(&user_config, "[user]\nuseConfigOnly = true\n").unwrap();
    fs::write(&config.dictionary_path, "あ\t秘密の語\nい\t別の語\n").unwrap();
    let error = fixture.run(&config).unwrap_err();
    assert_eq!(error, SyncError::IdentityMissing);
    assert!(!error.to_string().contains("秘密"));
    assert!(!error.to_string().contains(fixture.remote.to_str().unwrap()));
}

#[test]
fn public_repositories_are_never_approved_and_unchanged_files_need_no_approval() {
    let fixture = Fixture::new("main");
    let mut config = fixture.config("a");
    assert_eq!(
        allow_sending(git::Visibility::Public, &config, &config.remote),
        Err(SyncError::PublicRepository)
    );
    assert_eq!(
        allow_sending(git::Visibility::Private, &config, &config.remote),
        Ok(())
    );
    fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    config.approved_remote = None;
    assert_eq!(
        fixture.run(&config).unwrap(),
        SyncReport {
            imported: true,
            sent: false
        }
    );
}

#[test]
fn dictionary_errors_preserve_the_callers_message() {
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    let error = sync_with(
        &config,
        &mut |_, _| Err("辞書を保存できません。".to_owned()),
        &fixture.git,
        &mut |_| Ok(()),
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "辞書を保存できません。");
}

#[test]
fn store_requires_update_and_one_commit() {
    for mode in ["no update", "no commit", "twice", "before update"] {
        let fixture = Fixture::new("main");
        let config = fixture.config("a");
        let result = sync_with(
            &config,
            &mut |update, commit| {
                if mode == "before update" {
                    return commit();
                }
                if mode != "no update" {
                    update(LocalDictionary::Missing);
                }
                if mode == "twice" {
                    commit()?;
                    let _ = commit();
                }
                Ok(())
            },
            &fixture.git,
            &mut |_| Ok(()),
        );
        assert!(matches!(result, Err(SyncError::Dictionary(_))), "{mode}");
        if mode != "twice" {
            assert!(open_state(&config).base().unwrap().is_none());
        }
    }
}

#[test]
fn base_write_errors_are_not_hidden_even_if_store_ignores_them() {
    for ignore in [false, true] {
        let fixture = Fixture::new("main");
        let config = fixture.config("a");
        let base = config
            .cache_parent
            .join(state::directory_name(&config, &config.remote))
            .join("base.tsv");
        let result = sync_with(
            &config,
            &mut |update, commit| {
                update(LocalDictionary::Missing);
                fs::create_dir(&base).unwrap();
                let result = commit();
                if ignore { Ok(()) } else { result }
            },
            &fixture.git,
            &mut |_| Ok(()),
        );
        assert_eq!(result, Err(SyncError::State));
    }
}

fn rejects_missing_identity(settings: &str) {
    let fixture = Fixture::new("main");
    let parent = fixture.commit(&[("user-dictionary.tsv", "100644", "あ\t亜\n".as_bytes())]);
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "い\t伊\n").unwrap();
    fs::write(
        fixture.git.home.as_ref().unwrap().join("config"),
        format!("[user]\nuseConfigOnly = false\n{settings}"),
    )
    .unwrap();
    assert_eq!(fixture.run(&config), Err(SyncError::IdentityMissing));
    assert_eq!(
        fixture.output(&["rev-parse", "HEAD"]),
        format!("{parent}\n").as_bytes()
    );
}

#[test]
fn rejects_identity_when_both_name_and_email_are_missing() {
    rejects_missing_identity("");
}

#[test]
fn rejects_identity_when_only_email_is_missing() {
    rejects_missing_identity("name = Calliope Test\n");
}

#[test]
fn rejects_identity_when_only_name_is_missing() {
    rejects_missing_identity("email = calliope@example.invalid\n");
}

#[test]
fn explicit_author_and_committer_environment_overrides_are_respected() {
    if let Some(root) = std::env::var_os("CALLIOPE_SYNC_IDENTITY_ROOT") {
        let root = PathBuf::from(root);
        let remote = root.join("remote.git").to_str().unwrap().to_owned();
        let config = SyncConfig {
            remote: RemoteUrl::new(remote.clone()).unwrap(),
            approved_remote: Some(remote),
            cache_parent: root.join("a"),
            dictionary_path: root.join("a.tsv"),
        };
        let result = sync(&config, |update, commit| {
            store(&config.dictionary_path, update, commit)
        });
        if std::env::var("CALLIOPE_SYNC_EXPECT_SEND").unwrap() == "1" {
            assert!(result.unwrap().sent);
        } else {
            assert_eq!(result, Err(SyncError::IdentityMissing));
        }
        return;
    }
    for (settings, values, expected) in [
        (
            "",
            [
                Some("Author"),
                Some("author@example.invalid"),
                Some("Committer"),
                Some("committer@example.invalid"),
            ],
            Some("Author|author@example.invalid|Committer|committer@example.invalid\n"),
        ),
        (
            "name = Configured\n",
            [
                None,
                Some("author@example.invalid"),
                None,
                Some("committer@example.invalid"),
            ],
            Some("Configured|author@example.invalid|Configured|committer@example.invalid\n"),
        ),
        (
            "email = configured@example.invalid\n",
            [Some("Author"), None, Some("Committer"), None],
            Some("Author|configured@example.invalid|Committer|configured@example.invalid\n"),
        ),
        (
            "",
            [Some("Author"), Some("author@example.invalid"), None, None],
            None,
        ),
        (
            "",
            [
                None,
                None,
                Some("Committer"),
                Some("committer@example.invalid"),
            ],
            None,
        ),
        (
            "",
            [
                None,
                Some("author@example.invalid"),
                None,
                Some("committer@example.invalid"),
            ],
            None,
        ),
        (
            "",
            [
                Some("Author"),
                Some("author@example.invalid"),
                None,
                Some("committer@example.invalid"),
            ],
            None,
        ),
        (
            "",
            [
                None,
                Some("author@example.invalid"),
                Some("Committer"),
                Some("committer@example.invalid"),
            ],
            None,
        ),
    ] {
        let fixture = Fixture::new("main");
        let home = fixture.git.home.as_ref().unwrap();
        let config = home.join("config");
        fs::write(
            &config,
            format!("[user]\nuseConfigOnly = false\n{settings}"),
        )
        .unwrap();
        fs::write(fixture.directory.0.join("a.tsv"), "あ\t亜\n").unwrap();
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .env_clear()
            .env("HOME", home)
            .env("GIT_CONFIG_GLOBAL", &config)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin")
            .env("CALLIOPE_SYNC_IDENTITY_ROOT", &fixture.directory.0)
            .env(
                "CALLIOPE_SYNC_EXPECT_SEND",
                if expected.is_some() { "1" } else { "0" },
            )
            .args([
                "--exact",
                "tests::explicit_author_and_committer_environment_overrides_are_respected",
            ]);
        for (key, value) in [
            "GIT_AUTHOR_NAME",
            "GIT_AUTHOR_EMAIL",
            "GIT_COMMITTER_NAME",
            "GIT_COMMITTER_EMAIL",
        ]
        .into_iter()
        .zip(values)
        {
            if let Some(value) = value {
                command.env(key, value);
            }
        }
        assert!(
            command.output().unwrap().status.success(),
            "明示されたIDの子プロセス検査に失敗"
        );
        if let Some(expected) = expected {
            assert_eq!(
                fixture.output(&["log", "-1", "--format=%an|%ae|%cn|%ce"]),
                expected.as_bytes()
            );
        } else {
            assert!(
                !fixture
                    .git
                    .run(
                        Some(&fixture.remote),
                        &["rev-parse", "--verify", "HEAD"],
                        None,
                        None,
                        false
                    )
                    .unwrap()
                    .status
                    .success()
            );
        }
    }
}

#[test]
fn classified_access_failures_preserve_the_repository() {
    let mut fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&config).unwrap();
    let state = open_state(&config);
    let repo = state.repo.clone();
    let base = state.base().unwrap();
    fs::write(repo.join("preserve"), b"keep").unwrap();
    drop(state);
    for (stderr, expected) in [
        (
            "Repository not found.",
            "同期先のリポジトリが見つからないか、見る権限がありません。アドレスと権限を確かめてください。",
        ),
        (
            "Host key verification failed.",
            "同期先に認証できません。ターミナルで「git ls-remote」が通るか確かめてください。",
        ),
        ("Operation timed out", "同期先につながりません。"),
    ] {
        fixture.git.executable = fixture.directory.script(
            "git-failure",
            &format!("printf '%s\\n' '{stderr}' >&2\nexit 1"),
        );
        assert_eq!(fixture.run(&config).unwrap_err().to_string(), expected);
        assert_eq!(fs::read(repo.join("preserve")).unwrap(), b"keep");
        assert_eq!(open_state(&config).base().unwrap(), base);
    }
}

#[test]
fn unchanged_base_is_not_rewritten_but_changed_content_is_saved() {
    use std::os::unix::fs::MetadataExt;
    let fixture = Fixture::new("main");
    let config = fixture.config("a");
    fs::write(&config.dictionary_path, "あ\t亜\n").unwrap();
    fixture.run(&config).unwrap();
    let state = open_state(&config);
    let base = state.directory.join("base.tsv");
    drop(state);
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(123456789);
    fs::File::open(&base)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(time))
        .unwrap();
    let before = fs::metadata(&base).unwrap();
    for _ in 0..10 {
        assert_eq!(fixture.run(&config).unwrap(), SyncReport::default());
    }
    let after = fs::metadata(&base).unwrap();
    assert_eq!(after.ino(), before.ino());
    assert_eq!(after.modified().unwrap(), time);
    fs::write(&config.dictionary_path, "あ\t亜\nい\t伊\n").unwrap();
    assert!(fixture.run(&config).unwrap().sent);
    assert_eq!(fs::read(&base).unwrap(), fixture.remote_dictionary());
    assert_ne!(fs::metadata(&base).unwrap().modified().unwrap(), time);
}

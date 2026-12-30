use crate::SyncError;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct Git {
    pub(crate) executable: PathBuf,
    pub(crate) home: Option<PathBuf>,
    pub(crate) anonymous: bool,
    pub(crate) ssh: OsString,
    configuration: Vec<OsString>,
}

impl Git {
    pub(crate) fn user() -> Result<Self, SyncError> {
        let mut git = Self {
            executable: find_git()?,
            home: None,
            anonymous: false,
            ssh: "ssh".into(),
            configuration: Vec::new(),
        };
        if let Some(command) = std::env::var_os("GIT_SSH_COMMAND") {
            git.ssh = command;
        } else {
            let output = git.run(
                None,
                &["config", "--get", "core.sshCommand"],
                None,
                None,
                false,
            )?;
            if output.status.success() {
                use std::os::unix::ffi::OsStringExt;
                git.ssh = OsString::from_vec(
                    output
                        .stdout
                        .strip_suffix(b"\n")
                        .unwrap_or(&output.stdout)
                        .to_vec(),
                );
            } else if output.status.code() != Some(1) {
                return Err(classify_failure(&output.stderr).for_command("config"));
            }
        }
        Ok(git)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn isolated(home: PathBuf) -> Result<Self, SyncError> {
        Ok(Self {
            executable: find_git()?,
            home: Some(home),
            anonymous: false,
            ssh: "ssh".into(),
            configuration: Vec::new(),
        })
    }

    pub(crate) fn anonymous(&self, home: PathBuf) -> Self {
        // 利用者の認証や設定が混ざると、公開と非公開を逆に判定するため分ける。
        Self {
            executable: self.executable.clone(),
            home: Some(home),
            anonymous: true,
            ssh: "ssh".into(),
            configuration: Vec::new(),
        }
    }

    pub(crate) fn with_config(&self, key: &str, value: &std::ffi::OsStr) -> Self {
        let mut git = self.clone();
        let mut assignment = OsString::from(key);
        assignment.push("=");
        assignment.push(value);
        git.configuration.extend(["-c".into(), assignment]);
        git
    }

    pub(crate) fn command(&self, repo: Option<&Path>, index: Option<&Path>) -> Command {
        let mut command = Command::new(&self.executable);
        command.current_dir("/");
        if let Some(home) = &self.home {
            command
                .env_clear()
                .env("HOME", home)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env(
                    "GIT_CONFIG_GLOBAL",
                    if self.anonymous {
                        PathBuf::from("/dev/null")
                    } else {
                        home.join("config")
                    },
                );
        }
        for key in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "GIT_CONFIG",
            "GIT_DEFAULT_HASH",
            "GIT_INDEX_FILE",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_QUARANTINE_PATH",
            "GIT_SHALLOW_FILE",
            "GIT_NAMESPACE",
            "GIT_PREFIX",
            "GIT_CEILING_DIRECTORIES",
            "GIT_DISCOVERY_ACROSS_FILESYSTEM",
        ] {
            command.env_remove(key);
        }
        let mut path = if self.home.is_none() {
            std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into())
        } else {
            OsString::from("/usr/bin:/bin")
        };
        path.push(":/opt/homebrew/bin:/usr/local/bin");
        let mut ssh = self.ssh.clone();
        ssh.push(" -oBatchMode=yes -oConnectTimeout=15");
        command
            .env("PATH", path)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "/usr/bin/false")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env("GCM_INTERACTIVE", "never")
            .env("LC_ALL", "C")
            .env("GIT_SSH_COMMAND", ssh)
            .env(
                "GIT_ALLOW_PROTOCOL",
                if self.home.is_some() && !self.anonymous {
                    "file"
                } else {
                    "https:ssh:file"
                },
            )
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "gc.auto=0",
                "-c",
                "maintenance.auto=false",
                "-c",
                "commit.gpgSign=false",
                "-c",
                "user.useConfigOnly=true",
                "-c",
                "push.pushOption=",
            ]);
        if self.anonymous {
            command.args(["-c", "credential.helper="]);
            for key in [
                "http_proxy",
                "https_proxy",
                "all_proxy",
                "no_proxy",
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "ALL_PROXY",
                "NO_PROXY",
            ] {
                if let Some(value) = std::env::var_os(key) {
                    command.env(key, value);
                }
            }
        }
        command.args(&self.configuration);
        if let Some(repo) = repo {
            command.arg("--git-dir").arg(repo);
        }
        if let Some(index) = index {
            command.env("GIT_INDEX_FILE", index);
        }
        command
    }

    pub(crate) fn run<S: AsRef<std::ffi::OsStr>>(
        &self,
        repo: Option<&Path>,
        args: &[S],
        input: Option<&[u8]>,
        index: Option<&Path>,
        network: bool,
    ) -> Result<Output, SyncError> {
        let mut command = self.command(repo, index);
        command.args(args);
        run_process(
            command,
            input,
            Duration::from_secs(if network { 60 } else { 20 }),
        )
        .map_err(|error| error.for_command(command_name(args)))
    }

    pub(crate) fn checked<S: AsRef<std::ffi::OsStr>>(
        &self,
        repo: Option<&Path>,
        args: &[S],
        input: Option<&[u8]>,
        index: Option<&Path>,
        network: bool,
    ) -> Result<Vec<u8>, SyncError> {
        let output = self.run(repo, args, input, index, network)?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(classify_failure(&output.stderr).for_command(command_name(args)))
        }
    }
}

fn command_name<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> &'static str {
    const NAMES: &[&str] = &[
        "config",
        "init",
        "remote",
        "ls-remote",
        "fetch",
        "rev-parse",
        "ls-tree",
        "cat-file",
        "hash-object",
        "read-tree",
        "update-index",
        "write-tree",
        "commit-tree",
        "push",
        "check-ref-format",
    ];
    args.first()
        .and_then(|first| {
            NAMES
                .iter()
                .copied()
                .find(|name| first.as_ref() == std::ffi::OsStr::new(name))
        })
        .unwrap_or("git")
}

fn find_git() -> Result<PathBuf, SyncError> {
    for candidate in ["/opt/homebrew/bin/git", "/usr/local/bin/git"] {
        if Path::new(candidate).is_file() {
            return Ok(candidate.into());
        }
    }
    let mut command = Command::new("/usr/bin/xcode-select");
    command.arg("-p");
    if Path::new("/usr/bin/git").is_file()
        && run_process(command, None, Duration::from_secs(20))
            .is_ok_and(|output| output.status.success())
    {
        return Ok("/usr/bin/git".into());
    }
    Err(SyncError::GitNotFound)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Visibility {
    Public,
    Private,
    Connection,
    Unknown,
}

pub(crate) fn classify_visibility(success: bool, stderr: &[u8]) -> Visibility {
    if success {
        Visibility::Public
    } else if String::from_utf8_lossy(stderr).contains("could not read Username")
        || String::from_utf8_lossy(stderr).contains("Authentication failed")
    {
        Visibility::Private
    } else if classify_failure(stderr) == SyncError::Connection {
        Visibility::Connection
    } else {
        Visibility::Unknown
    }
}

pub(crate) fn classify_failure(stderr: &[u8]) -> SyncError {
    let text = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    if text.contains("non-fast-forward") || text.contains("(fetch first)") {
        SyncError::ConcurrentUpdates
    } else if [
        "repository not found",
        "does not appear to be a git repository",
        "returned error: 404",
    ]
    .iter()
    .any(|pattern| text.contains(pattern))
    {
        SyncError::RepositoryUnavailable
    } else if [
        "authentication failed",
        "could not read username",
        "permission denied (publickey",
        "permission denied, please try again",
        "host key verification failed",
        "returned error: 401",
        "returned error: 403",
    ]
    .iter()
    .any(|pattern| text.contains(pattern))
        || (text.contains("permission to ") && text.contains(" denied"))
    {
        SyncError::Authentication
    } else if [
        "could not resolve host",
        "could not resolve hostname",
        "could not resolve proxy",
        "failed to connect",
        "connection refused",
        "connection timed out",
        "network is unreachable",
        "operation timed out",
        "connection reset",
        "connection closed by",
        "closed by remote host",
        "broken pipe",
        "no route to host",
        "network is down",
        "returned error: 5",
    ]
    .iter()
    .any(|pattern| text.contains(pattern))
    {
        SyncError::Connection
    } else if [
        "identity unknown",
        "unable to auto-detect email address",
        "no email was given",
        "no name was given",
        "empty ident name",
    ]
    .iter()
    .any(|pattern| text.contains(pattern))
    {
        SyncError::IdentityMissing
    } else {
        SyncError::Git("git")
    }
}

pub(crate) fn rejected(stderr: &[u8]) -> bool {
    let text = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    classify_failure(stderr) == SyncError::ConcurrentUpdates
        || [
            "cannot lock ref",
            "incorrect old value",
            "reference already exists",
            "failed to update ref",
            "unable to migrate objects to permanent storage",
        ]
        .iter()
        .any(|pattern| text.contains(pattern))
}

pub(crate) fn push_failure(stdout: &[u8], stderr: &[u8]) -> SyncError {
    if rejected(stdout) || rejected(stderr) {
        return SyncError::ConcurrentUpdates;
    }
    if [stdout, stderr].into_iter().any(|bytes| {
        let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
        classify_failure(bytes) == SyncError::Authentication
            || [
                "permission denied",
                "write access to repository not granted",
                "not allowed to push",
            ]
            .iter()
            .any(|pattern| text.contains(pattern))
    }) {
        return SyncError::PushPermissionDenied;
    }
    if [stdout, stderr].into_iter().any(|bytes| {
        let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
        [
            "[remote rejected]",
            "pre-receive hook declined",
            "gh007",
            "protected branch",
        ]
        .iter()
        .any(|pattern| text.contains(pattern))
    }) {
        return SyncError::PushRejected;
    }
    classify_failure(stderr).for_command("push")
}

fn read_pipe(mut pipe: impl std::io::Read, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    let mut overflow = false;
    loop {
        let read = pipe.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(bytes.len());
        bytes.extend_from_slice(&buffer[..read.min(remaining)]);
        overflow |= read > remaining;
    }
    if overflow {
        Err(std::io::Error::other("出力が大きすぎます。"))
    } else {
        Ok(bytes)
    }
}

fn stop_group(child: &mut std::process::Child) {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    // 親が終了していても、出力を開いたままの子孫を止める。
    unsafe {
        kill(-(child.id() as i32), 9);
    }
    let _ = child.kill();
}

fn run_process(
    command: Command,
    input: Option<&[u8]>,
    timeout: Duration,
) -> Result<Output, SyncError> {
    let started = std::time::Instant::now();
    let child = spawn_process(command, input.is_some())?;
    wait_process(child, input, timeout, started)
}

fn spawn_process(mut command: Command, input: bool) -> Result<std::process::Child, SyncError> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    command
        .stdin(if input { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.process_group(0);
    command.spawn().map_err(|_| SyncError::GitNotFound)
}

fn wait_process(
    mut child: std::process::Child,
    input: Option<&[u8]>,
    timeout: Duration,
    started: std::time::Instant,
) -> Result<Output, SyncError> {
    use std::io::Write;
    use std::thread;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let stdout = thread::spawn(move || read_pipe(stdout, 17 * 1024 * 1024));
    let stderr = thread::spawn(move || read_pipe(stderr, 1024 * 1024));
    let writer = input.map(|input| {
        let input = input.to_vec();
        let mut stdin = child.stdin.take().unwrap();
        thread::spawn(move || stdin.write_all(&input))
    });
    let mut timed_out = false;
    let mut wait_failed = false;
    loop {
        let exited = match child.try_wait() {
            Ok(status) => status.is_some(),
            Err(_) => {
                wait_failed = true;
                stop_group(&mut child);
                break;
            }
        };
        if exited
            && stdout.is_finished()
            && stderr.is_finished()
            && writer.as_ref().is_none_or(|writer| writer.is_finished())
        {
            break;
        }
        if started.elapsed() >= timeout {
            timed_out = true;
            stop_group(&mut child);
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    let status = child.wait();
    if timed_out {
        return Err(SyncError::Timeout);
    }
    if wait_failed {
        return Err(SyncError::Git("git"));
    }
    let stdout = stdout.join();
    let stderr = stderr.join();
    let written = writer.map(|writer| writer.join());
    let output = Output {
        status: status.map_err(|_| SyncError::Git("git"))?,
        stdout: stdout
            .map_err(|_| SyncError::Git("git"))?
            .map_err(|_| SyncError::Git("git"))?,
        stderr: stderr
            .map_err(|_| SyncError::Git("git"))?
            .map_err(|_| SyncError::Git("git"))?,
    };
    if output.status.success() && written.is_some_and(|result| !matches!(result, Ok(Ok(())))) {
        return Err(SyncError::Git("git"));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDirectory;
    use std::fs;
    use std::time::Instant;

    #[test]
    fn command_name_ignores_private_arguments_and_unknown_names() {
        let secret = "/Users/private/秘密の登録語 https://secret.example/repo.git\n\r\x1b";
        for name in ["push", "fetch", "rev-parse", "check-ref-format"] {
            assert_eq!(command_name(&[name, secret]), name);
        }
        assert_eq!(command_name(&[secret, "push"]), "git");
        assert_eq!(command_name::<&str>(&[]), "git");
    }

    #[test]
    fn push_permission_errors_explain_write_access() {
        for stderr in [
            "Authentication failed for 'secret'",
            "Permission to secret/repo denied to user.",
            "The requested URL returned error: 403",
            "remote: Write access to repository not granted.",
            "remote: You are not allowed to push code to this project.",
            "[remote rejected] permission denied",
        ] {
            assert_eq!(
                push_failure(b"", stderr.as_bytes()).to_string(),
                "同期先に書き込めません。書き込む権限があるか確かめてください。"
            );
        }
        assert_eq!(
            classify_failure(b"Authentication failed for 'secret'"),
            SyncError::Authentication
        );
    }

    #[test]
    fn classifies_failures_without_exposing_raw_stderr() {
        for (stderr, expected) in [
            (
                "fatal: Authentication failed for 'secret'",
                SyncError::Authentication,
            ),
            (
                "git@secret: Permission denied (publickey).",
                SyncError::Authentication,
            ),
            (
                "fatal: could not read Username for 'secret'",
                SyncError::Authentication,
            ),
            ("Host key verification failed.", SyncError::Authentication),
            (
                "The requested URL returned error: 401",
                SyncError::Authentication,
            ),
            (
                "The requested URL returned error: 403",
                SyncError::Authentication,
            ),
            (
                "Permission to secret/repo denied to user.",
                SyncError::Authentication,
            ),
            (
                "fatal: unable to access 'secret': Could not resolve host: secret",
                SyncError::Connection,
            ),
            (
                "ssh: connect to host secret: Connection refused",
                SyncError::Connection,
            ),
            ("Operation timed out", SyncError::Connection),
            ("Connection reset by peer", SyncError::Connection),
            ("Connection closed by secret port 22", SyncError::Connection),
            ("closed by remote host", SyncError::Connection),
            ("broken pipe", SyncError::Connection),
            ("no route to host", SyncError::Connection),
            ("network is down", SyncError::Connection),
            ("returned error: 503", SyncError::Connection),
            ("Author identity unknown", SyncError::IdentityMissing),
            (
                "fatal: unable to auto-detect email address",
                SyncError::IdentityMissing,
            ),
            ("arbitrary secret dictionary word", SyncError::Git("git")),
        ] {
            let error = classify_failure(stderr.as_bytes());
            assert_eq!(error, expected);
            assert!(!error.to_string().contains("secret"));
        }
        assert!(rejected(b"! [rejected] main -> main (fetch first)"));
        assert!(rejected(b"! [rejected] main -> main (non-fast-forward)"));
        assert!(!rejected(b"remote rejected: permission denied"));
    }

    #[test]
    fn classifies_missing_or_inaccessible_repositories() {
        for stderr in [
            "Repository not found.",
            "secret does not appear to be a git repository",
            "The requested URL returned error: 404",
        ] {
            assert_eq!(
                classify_failure(stderr.as_bytes()).to_string(),
                "同期先のリポジトリが見つからないか、見る権限がありません。アドレスと権限を確かめてください。"
            );
        }
    }

    #[test]
    fn commands_disable_prompts_hooks_and_repository_redirection() {
        let directory = TestDirectory::new();
        let git = directory.git();
        let command = git.command(None, None);
        let values: std::collections::BTreeMap<_, _> = command.get_envs().collect();
        assert_eq!(
            values[std::ffi::OsStr::new("GIT_TERMINAL_PROMPT")],
            Some(std::ffi::OsStr::new("0"))
        );
        assert_eq!(
            values
                .get(std::ffi::OsStr::new("GIT_DIR"))
                .copied()
                .flatten(),
            None
        );
        assert_eq!(
            values
                .get(std::ffi::OsStr::new("GIT_INDEX_FILE"))
                .copied()
                .flatten(),
            None
        );
        assert_eq!(
            values[std::ffi::OsStr::new("HOME")],
            Some(directory.0.join("home").as_os_str())
        );
        let ssh = values[std::ffi::OsStr::new("GIT_SSH_COMMAND")]
            .unwrap()
            .to_str()
            .unwrap();
        assert!(ssh.ends_with(" -oBatchMode=yes -oConnectTimeout=15"));
        let args: Vec<_> = command.get_args().collect();
        assert!(args.contains(&std::ffi::OsStr::new("core.hooksPath=/dev/null")));
        assert!(args.contains(&std::ffi::OsStr::new("user.useConfigOnly=true")));
        let anonymous = git.anonymous(directory.0.clone()).command(None, None);
        let values: std::collections::BTreeMap<_, _> = anonymous.get_envs().collect();
        assert_eq!(
            values[std::ffi::OsStr::new("GIT_CONFIG_GLOBAL")],
            Some(std::ffi::OsStr::new("/dev/null"))
        );
        assert!(anonymous.get_args().any(|arg| arg == "credential.helper="));
    }

    #[test]
    fn timeout_kills_descendants_even_after_the_parent_exits() {
        let directory = TestDirectory::new();
        let pid_file = directory.0.join("child.pid");
        let script = directory.script(
            "background",
            "sleep 30 &\necho $! > \"$1.tmp\"\n/bin/mv \"$1.tmp\" \"$1\"\nexit 0",
        );
        let mut command = Command::new(script);
        command.arg(&pid_file);
        let child = spawn_process(command, false).unwrap();
        let pid = wait_for_pid(&pid_file);
        let started = Instant::now();
        assert_eq!(
            wait_process(child, None, Duration::from_secs(2), started).unwrap_err(),
            SyncError::Timeout
        );
        assert!(started.elapsed() < Duration::from_secs(6));
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while unsafe { kill(pid, 0) } == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_ne!(unsafe { kill(pid, 0) }, 0);
    }

    #[test]
    fn drains_stdout_stderr_and_stdin_concurrently() {
        let directory = TestDirectory::new();
        let script = directory.script("pipes", "dd if=/dev/zero bs=65536 count=4 2>/dev/null\ndd if=/dev/zero bs=65536 count=4 1>&2 2>/dev/null\ncat >/dev/null");
        let output = run_process(
            Command::new(script),
            Some(&vec![1; 512 * 1024]),
            Duration::from_secs(10),
        )
        .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.len(), 256 * 1024);
        assert_eq!(output.stderr.len(), 256 * 1024);
    }

    #[test]
    fn ref_update_races_are_rejected_only_for_push() {
        for stderr in [
            "cannot lock ref",
            "incorrect old value",
            "reference already exists",
            "failed to update ref",
            "unable to migrate objects to permanent storage",
        ] {
            assert!(rejected(stderr.as_bytes()));
            assert_eq!(classify_failure(stderr.as_bytes()), SyncError::Git("git"));
        }
    }

    #[test]
    fn timeout_does_not_join_detached_descendants() {
        if let Some(path) = std::env::var_os("CALLIOPE_ESCAPED_PID") {
            unsafe extern "C" {
                fn fork() -> i32;
                fn setsid() -> i32;
                fn sleep(seconds: u32) -> u32;
                fn _exit(status: i32) -> !;
                fn write(fd: i32, buffer: *const u8, count: usize) -> isize;
            }
            use std::io::Read;
            use std::os::fd::AsRawFd;
            let (signal, mut ready) = std::os::unix::net::UnixStream::pair().unwrap();
            let pid = unsafe { fork() };
            assert!(pid >= 0);
            if pid == 0 {
                unsafe {
                    setsid();
                    write(signal.as_raw_fd(), b"x".as_ptr(), 1);
                    sleep(30);
                    _exit(0);
                }
            }
            ready.read_exact(&mut [0]).unwrap();
            let path = std::path::PathBuf::from(path);
            fs::write(path.with_extension("tmp"), pid.to_string()).unwrap();
            fs::rename(path.with_extension("tmp"), path).unwrap();
            return;
        }
        let directory = TestDirectory::new();
        let path = directory.0.join("detached.pid");
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .env_clear()
            .env("CALLIOPE_ESCAPED_PID", &path)
            .args([
                "--exact",
                "git::tests::timeout_does_not_join_detached_descendants",
            ]);
        let child = spawn_process(command, false).unwrap();
        let pid = wait_for_pid(&path);
        let started = Instant::now();
        let result = wait_process(child, None, Duration::from_secs(2), started);
        let elapsed = started.elapsed();
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        unsafe {
            kill(pid, 9);
        }
        assert_eq!(result.unwrap_err(), SyncError::Timeout);
        assert!(elapsed < Duration::from_secs(6));
    }

    fn wait_for_pid(path: &Path) -> i32 {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(text) = fs::read_to_string(path)
                && let Ok(pid) = text.trim().parse()
            {
                return pid;
            }
            assert!(Instant::now() < deadline, "子プロセスの準備が終わらない");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

use calliope_sync::SyncError;
use std::fmt;
use std::io::{self, Write};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ServerEvent {
    DictionaryMissing,
    DictionaryLoadFailed(io::ErrorKind),
    UserDictionaryLoadFailed(io::ErrorKind),
    SyncFailed(SyncFailure),
    IoFailed(io::ErrorKind),
    Panic(PanicLocation),
}

impl ServerEvent {
    pub(super) fn write(self) {
        let _ = writeln!(io::stderr().lock(), "{self}");
    }
}

impl fmt::Display for ServerEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DictionaryMissing => f.write_str("event=dictionary_missing"),
            Self::DictionaryLoadFailed(reason) => {
                write!(f, "event=dictionary_load_failed reason={reason:?}")
            }
            Self::UserDictionaryLoadFailed(reason) => {
                write!(f, "event=user_dictionary_load_failed reason={reason:?}")
            }
            Self::SyncFailed(SyncFailure::Git(command)) => {
                write!(f, "event=sync_failed reason=Git command={}", command.0)
            }
            Self::SyncFailed(reason) => write!(f, "event=sync_failed reason={reason:?}"),
            Self::IoFailed(reason) => write!(f, "event=io_failed reason={reason:?}"),
            Self::Panic(location) => {
                write!(
                    f,
                    "event=panic location={}:{}",
                    location.file, location.line
                )
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum SyncFailure {
    GitNotFound,
    InvalidRemote,
    Authentication,
    Connection,
    RepositoryUnavailable,
    RemoteMismatch,
    RemoteRewrite,
    Busy,
    PushRejected,
    PushPermissionDenied,
    Timeout,
    PublicRepository,
    PrivacyUnknown,
    PrivacyUnknownApprovable,
    IdentityMissing,
    RemoteNotFile,
    DefaultBranchUnknown,
    DictionaryTooLarge,
    Dictionary,
    State,
    ConcurrentUpdates,
    Git(GitCommand),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct GitCommand(&'static str);

impl GitCommand {
    fn new(command: &'static str) -> Self {
        match command {
            "config" | "init" | "remote" | "ls-remote" | "fetch" | "rev-parse" | "ls-tree"
            | "cat-file" | "hash-object" | "read-tree" | "update-index" | "write-tree"
            | "commit-tree" | "push" | "check-ref-format" => Self(command),
            _ => Self("git"),
        }
    }
}

impl From<&SyncError> for SyncFailure {
    fn from(error: &SyncError) -> Self {
        match error {
            SyncError::GitNotFound => Self::GitNotFound,
            SyncError::InvalidRemote => Self::InvalidRemote,
            SyncError::Authentication => Self::Authentication,
            SyncError::Connection => Self::Connection,
            SyncError::RepositoryUnavailable => Self::RepositoryUnavailable,
            SyncError::RemoteMismatch => Self::RemoteMismatch,
            SyncError::RemoteRewrite => Self::RemoteRewrite,
            SyncError::Busy => Self::Busy,
            SyncError::PushRejected => Self::PushRejected,
            SyncError::PushPermissionDenied => Self::PushPermissionDenied,
            SyncError::Timeout => Self::Timeout,
            SyncError::PublicRepository => Self::PublicRepository,
            SyncError::PrivacyUnknown => Self::PrivacyUnknown,
            SyncError::PrivacyUnknownApprovable => Self::PrivacyUnknownApprovable,
            SyncError::IdentityMissing => Self::IdentityMissing,
            SyncError::RemoteNotFile => Self::RemoteNotFile,
            SyncError::DefaultBranchUnknown => Self::DefaultBranchUnknown,
            SyncError::DictionaryTooLarge => Self::DictionaryTooLarge,
            SyncError::Dictionary(_) => Self::Dictionary,
            SyncError::State => Self::State,
            SyncError::ConcurrentUpdates => Self::ConcurrentUpdates,
            SyncError::Git(command) => Self::Git(GitCommand::new(command)),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct PanicLocation {
    file: String,
    line: u32,
}

impl PanicLocation {
    fn new(file: &str, line: u32) -> Self {
        let file = Path::new(file)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("unknown")
            .escape_debug()
            .to_string();
        Self { file, line }
    }
}

pub(super) fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map_or_else(
            || PanicLocation::new("unknown", 0),
            |location| PanicLocation::new(location.file(), location.line()),
        );
        ServerEvent::Panic(location).write();
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const PANIC_LINE: u32 = line!() + 2;
    fn panic_with_private_text() {
        panic!("秘密の登録語 /Users/private/user.tsv https://secret.example/repo.git");
    }

    #[test]
    fn panic_child() {
        let Ok(mode) = std::env::var("CALLIOPE_TEST_PANIC") else {
            return;
        };
        super::install_panic_hook();
        if mode == "thread" {
            assert!(std::thread::spawn(panic_with_private_text).join().is_err());
        } else {
            panic_with_private_text();
        }
    }

    #[test]
    fn panic_logs_only_basename_and_line_on_any_thread() {
        for mode in ["main", "thread"] {
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "server_event::tests::panic_child", "--nocapture"])
                .env("CALLIOPE_TEST_PANIC", mode)
                .env("RUST_BACKTRACE", "1")
                .output()
                .unwrap();
            assert_eq!(output.status.success(), mode == "thread");
            assert_eq!(
                String::from_utf8(output.stderr).unwrap(),
                format!("event=panic location=server_event.rs:{PANIC_LINE}\n")
            );
        }
    }

    #[test]
    fn git_failures_keep_only_fixed_command_names() {
        for command in ["git", "push", "fetch", "rev-parse", "check-ref-format"] {
            let event = ServerEvent::SyncFailed((&SyncError::Git(command)).into());
            assert_eq!(
                event.to_string(),
                format!("event=sync_failed reason=Git command={command}")
            );
        }
        for command in [
            "push /Users/private/秘密の登録語",
            "https://secret.example/repo.git\n\r\x1b",
        ] {
            let event = ServerEvent::SyncFailed((&SyncError::Git(command)).into());
            assert_eq!(
                event.to_string(),
                "event=sync_failed reason=Git command=git"
            );
        }
    }

    #[test]
    fn failure_reasons_never_contain_error_payloads() {
        let message =
            "秘密の登録語 /Users/private/user.tsv https://secret.example/repo.git\n\r\x1b";
        let error = io::Error::other(message);
        for event in [
            ServerEvent::DictionaryLoadFailed(error.kind()),
            ServerEvent::UserDictionaryLoadFailed(error.kind()),
            ServerEvent::IoFailed(error.kind()),
            ServerEvent::SyncFailed((&SyncError::Dictionary(message.to_owned())).into()),
            ServerEvent::SyncFailed((&SyncError::Git(message)).into()),
        ] {
            let line = event.to_string();
            assert!(line.starts_with("event="));
            assert!(!line.chars().any(char::is_control));
            for secret in ["秘密", "/Users/", "secret.example"] {
                assert!(!line.contains(secret), "{line}");
            }
        }
    }

    #[test]
    fn panic_location_discards_parent_paths_and_escapes_controls() {
        let event = ServerEvent::Panic(PanicLocation::new(
            "/Users/private/.cargo/registry/dependency/src/lib\n\r\x1b.rs",
            42,
        ));
        assert_eq!(
            event.to_string(),
            "event=panic location=lib\\n\\r\\u{1b}.rs:42"
        );
    }
}

use crate::reranker::{LoadError, ScoreError};
use calliope_sync::SyncError;
use std::fmt;
use std::io::{self, Write};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ServerEvent {
    DictionaryMissing,
    DictionaryLoadFailed(io::ErrorKind),
    UserDictionaryLoadFailed(io::ErrorKind),
    LearningLoadFailed(io::ErrorKind),
    LearningWriteFailed(io::ErrorKind),
    SyncFailed(SyncError),
    IoFailed(io::ErrorKind),
    Panic(PanicLocation),
    RerankerLoaded,
    RerankerModelMissing,
    RerankerLoadFailed(LoadError),
    RerankerScoreFailed(ScoreError),
    RerankerTimeout,
}

impl ServerEvent {
    pub(super) fn write(self) {
        let _ = self.write_to(&mut io::stderr().lock());
    }

    fn write_to(self, output: &mut impl Write) -> io::Result<()> {
        let line = format!("{self}\n");
        output.write_all(line.as_bytes())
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
            Self::LearningLoadFailed(reason) => {
                write!(f, "event=learning_load_failed reason={reason:?}")
            }
            Self::LearningWriteFailed(reason) => {
                write!(f, "event=learning_write_failed reason={reason:?}")
            }
            Self::SyncFailed(error) => {
                write!(f, "event=sync_failed reason={}", sync_reason(error))?;
                if let SyncError::Git(command) = error {
                    write!(f, " command={command}")?;
                }
                Ok(())
            }
            Self::IoFailed(reason) => write!(f, "event=io_failed reason={reason:?}"),
            Self::RerankerLoaded => f.write_str("event=reranker_loaded"),
            Self::RerankerModelMissing => f.write_str("event=reranker_model_missing"),
            Self::RerankerLoadFailed(LoadError::Failed(reason)) => {
                write!(f, "event=reranker_load_failed reason={reason:?}")
            }
            Self::RerankerLoadFailed(LoadError::MetalUnavailable) => {
                f.write_str("event=reranker_load_failed reason=MetalUnavailable")
            }
            Self::RerankerScoreFailed(ScoreError::Failed(reason)) => {
                write!(f, "event=reranker_score_failed reason={reason:?}")
            }
            Self::RerankerScoreFailed(reason) => {
                write!(f, "event=reranker_score_failed reason={reason:?}")
            }
            Self::RerankerTimeout => f.write_str("event=reranker_timeout"),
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

fn sync_reason(error: &SyncError) -> &'static str {
    match error {
        SyncError::GitNotFound => "GitNotFound",
        SyncError::InvalidRemote => "InvalidRemote",
        SyncError::Authentication => "Authentication",
        SyncError::Connection => "Connection",
        SyncError::RepositoryUnavailable => "RepositoryUnavailable",
        SyncError::RemoteMismatch => "RemoteMismatch",
        SyncError::RemoteRewrite => "RemoteRewrite",
        SyncError::Busy => "Busy",
        SyncError::PushRejected => "PushRejected",
        SyncError::PushPermissionDenied => "PushPermissionDenied",
        SyncError::Timeout => "Timeout",
        SyncError::PublicRepository => "PublicRepository",
        SyncError::PrivacyUnknown => "PrivacyUnknown",
        SyncError::PrivacyUnknownApprovable => "PrivacyUnknownApprovable",
        SyncError::IdentityMissing => "IdentityMissing",
        SyncError::RemoteNotFile => "RemoteNotFile",
        SyncError::DefaultBranchUnknown => "DefaultBranchUnknown",
        SyncError::DictionaryTooLarge => "DictionaryTooLarge",
        SyncError::Dictionary(_) => "Dictionary",
        SyncError::State => "State",
        SyncError::ConcurrentUpdates => "ConcurrentUpdates",
        SyncError::Git(_) => "Git",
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
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || "_.:-".contains(character) {
                    character
                } else {
                    '_'
                }
            })
            .collect();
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
        if mode == "thread" {
            super::install_panic_hook();
            assert!(std::thread::spawn(panic_with_private_text).join().is_err());
        } else {
            crate::main();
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
            let stderr = String::from_utf8(output.stderr).unwrap();
            if mode == "thread" {
                assert_eq!(
                    stderr,
                    format!("event=panic location=server_event.rs:{PANIC_LINE}\n")
                );
            } else {
                let line = stderr
                    .strip_prefix("event=panic location=main.rs:")
                    .and_then(|line| line.strip_suffix('\n'))
                    .expect("mainのpanicは場所だけを出す");
                assert!(line.parse::<u32>().unwrap() > 0);
            }
        }
    }

    #[test]
    fn git_failures_preserve_command_names() {
        for command in [
            "git",
            "push",
            "fetch",
            "rev-parse",
            "check-ref-format",
            "status",
        ] {
            let event = ServerEvent::SyncFailed(SyncError::Git(command));
            assert_eq!(
                event.to_string(),
                format!("event=sync_failed reason=Git command={command}")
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
            ServerEvent::LearningLoadFailed(error.kind()),
            ServerEvent::LearningWriteFailed(error.kind()),
            ServerEvent::IoFailed(error.kind()),
            ServerEvent::SyncFailed(SyncError::Dictionary(message.to_owned())),
            ServerEvent::RerankerLoadFailed(LoadError::Failed(error.kind())),
            ServerEvent::RerankerScoreFailed(ScoreError::Failed(error.kind())),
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
    fn reranker_failures_display_only_fixed_reasons() {
        for reason in [
            io::ErrorKind::InvalidInput,
            io::ErrorKind::InvalidData,
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::Other,
        ] {
            assert_eq!(
                ServerEvent::RerankerLoadFailed(LoadError::Failed(reason)).to_string(),
                format!("event=reranker_load_failed reason={reason:?}")
            );
            assert_eq!(
                ServerEvent::RerankerScoreFailed(ScoreError::Failed(reason)).to_string(),
                format!("event=reranker_score_failed reason={reason:?}")
            );
        }
        assert_eq!(
            ServerEvent::RerankerModelMissing.to_string(),
            "event=reranker_model_missing"
        );
        assert_eq!(
            ServerEvent::RerankerLoadFailed(LoadError::MetalUnavailable).to_string(),
            "event=reranker_load_failed reason=MetalUnavailable"
        );
    }

    #[test]
    fn panic_location_discards_parent_paths_and_replaces_disallowed_characters() {
        for (file, expected) in [
            ("lib\n\r\x1b.rs", "lib___.rs"),
            ("日本語@%.rs", "_____.rs"),
            ("A_z-0.1:2.rs", "A_z-0.1:2.rs"),
        ] {
            let event = ServerEvent::Panic(PanicLocation::new(
                &format!("/Users/private/.cargo/registry/dependency/src/{file}"),
                42,
            ));
            assert_eq!(
                event.to_string(),
                format!("event=panic location={expected}:42")
            );
        }
    }

    #[test]
    fn write_sends_the_complete_line_in_one_write() {
        #[derive(Default)]
        struct Recorder(Vec<Vec<u8>>);

        impl Write for Recorder {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.push(bytes.to_vec());
                Ok(bytes.len())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let mut output = Recorder::default();
        ServerEvent::SyncFailed(SyncError::Git("push"))
            .write_to(&mut output)
            .unwrap();
        assert_eq!(
            output.0,
            [b"event=sync_failed reason=Git command=push\n".to_vec()]
        );
    }
}

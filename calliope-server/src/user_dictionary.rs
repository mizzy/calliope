use calliope_dict::user_dict::UserDictionary;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::SystemTime;

pub(super) struct UserDictionaryFile {
    path: Option<PathBuf>,
    dictionary: UserDictionary,
    signature: Option<FileSignature>,
    last_error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileSignature {
    modified: SystemTime,
    size: u64,
    device: u64,
    inode: u64,
    changed: i64,
    changed_nsec: i64,
}

impl UserDictionaryFile {
    pub(super) fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            dictionary: UserDictionary::default(),
            signature: None,
            last_error: None,
        }
    }

    pub(super) fn dictionary(&mut self) -> &UserDictionary {
        match self.reload() {
            Ok(()) => self.last_error = None,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.dictionary = UserDictionary::default();
                self.signature = None;
                self.last_error = None;
            }
            Err(error) => {
                let reason = error.to_string();
                if self.last_error.as_ref() != Some(&reason) {
                    eprintln!("ユーザー辞書を読み込めません: {reason}");
                    self.last_error = Some(reason);
                }
            }
        }
        &self.dictionary
    }

    fn reload(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        // metadataはリンク先を見る。読み込み前の情報を使い、途中の更新も次回に検知する。
        let metadata = fs::metadata(path)?;
        if metadata.is_dir() {
            return Err(io::Error::from(io::ErrorKind::IsADirectory));
        }
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "通常のファイルではありません",
            ));
        }
        let signature = FileSignature {
            modified: metadata.modified()?,
            size: metadata.len(),
            device: metadata.dev(),
            inode: metadata.ino(),
            changed: metadata.ctime(),
            changed_nsec: metadata.ctime_nsec(),
        };
        if self.signature != Some(signature) || self.last_error.is_some() {
            self.dictionary = UserDictionary::load(path)?;
            self.signature = Some(signature);
        }
        Ok(())
    }
}

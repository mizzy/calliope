use calliope_dict::user_dict::{
    UserDictionary, UserEntry, ValidationError, append_entry, remove_entry,
};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

const MAX_WRITE_ATTEMPTS: usize = 3;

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

impl FileSignature {
    fn from_metadata(metadata: &Metadata) -> io::Result<Self> {
        Ok(Self {
            modified: metadata.modified()?,
            size: metadata.len(),
            device: metadata.dev(),
            inode: metadata.ino(),
            changed: metadata.ctime(),
            changed_nsec: metadata.ctime_nsec(),
        })
    }

    fn at_path(path: &Path) -> io::Result<Option<Self>> {
        match regular_metadata(path) {
            Ok(metadata) => Self::from_metadata(&metadata).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[derive(Debug)]
pub(super) struct RpcError {
    pub(super) code: i32,
    pub(super) message: String,
}

impl RpcError {
    fn io(error: io::Error, reading: bool) -> Self {
        let reason = match error.kind() {
            io::ErrorKind::PermissionDenied => "権限がありません".to_owned(),
            io::ErrorKind::ReadOnlyFilesystem => "書き込めない場所です".to_owned(),
            io::ErrorKind::StorageFull => "空き容量がありません".to_owned(),
            io::ErrorKind::IsADirectory => "ディレクトリになっています".to_owned(),
            _ => error.to_string(),
        };
        let action = if reading {
            "ユーザー辞書を読み込めませんでした。"
        } else {
            "保存できませんでした。"
        };
        Self {
            code: -32004,
            message: format!("{action}（{reason}）"),
        }
    }
}

impl From<io::Error> for RpcError {
    fn from(error: io::Error) -> Self {
        Self::io(error, false)
    }
}

struct Snapshot {
    bytes: Vec<u8>,
    signature: Option<FileSignature>,
    permissions: Option<Permissions>,
}

impl Snapshot {
    fn read(path: &Path) -> io::Result<Self> {
        let metadata = match regular_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    bytes: vec![],
                    signature: None,
                    permissions: None,
                });
            }
            Err(error) => return Err(error),
        };
        Ok(Self {
            signature: Some(FileSignature::from_metadata(&metadata)?),
            permissions: Some(metadata.permissions()),
            bytes: fs::read(path)?,
        })
    }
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

    pub(super) fn list(&mut self) -> Result<Value, RpcError> {
        self.read_current()
            .map_err(|error| RpcError::io(error, true))
    }

    pub(super) fn register(&mut self, reading: &str, surface: &str) -> Result<Value, RpcError> {
        let entry = validated_entry(reading, surface)?;
        let path = self.configured_path()?.to_owned();
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let snapshot = Snapshot::read(&path)?;
            let dictionary = UserDictionary::read(&snapshot.bytes);
            if dictionary
                .lookup(reading)
                .any(|existing| existing == &entry)
            {
                return Err(RpcError {
                    code: -32003,
                    message: "もう登録されています。".to_owned(),
                });
            }
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent)?;
            }
            let mut file = OpenOptions::new().append(true).create(true).open(&path)?;
            let metadata = file.metadata()?;
            check_regular(&metadata)?;
            if metadata.permissions().readonly() {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
            }
            let signature = FileSignature::from_metadata(&metadata)?;
            if snapshot
                .signature
                .is_some_and(|previous| previous != signature)
                || (snapshot.signature.is_none() && metadata.len() != 0)
            {
                continue;
            }
            let appended = append_entry(&snapshot.bytes, &entry);
            append_transaction(&mut file, |file| {
                file.write_all(&appended)?;
                file.sync_all()
            })?;
            let mut bytes = snapshot.bytes;
            bytes.extend_from_slice(&appended);
            self.cache(&bytes, None);
            return Ok(self.read_current()?);
        }
        Err(concurrent_change().into())
    }

    pub(super) fn delete(&mut self, reading: &str, surface: &str) -> Result<Value, RpcError> {
        let entry = validated_entry(reading, surface)?;
        self.delete_with(&entry, |_| {})
    }

    fn delete_with(
        &mut self,
        entry: &UserEntry,
        mut before_rename: impl FnMut(&Path),
    ) -> Result<Value, RpcError> {
        let path = self.configured_path()?.to_owned();
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let snapshot = Snapshot::read(&path)?;
            let Some(remaining) = remove_entry(&snapshot.bytes, entry) else {
                self.cache(&snapshot.bytes, snapshot.signature);
                return Ok(self.entries_response());
            };
            let resolved = match fs::canonicalize(&path) {
                Ok(resolved) => resolved,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            // renameだけでは読み取り専用のファイルも置換できるため、先に書き込み権限を確かめる。
            let writable = OpenOptions::new().write(true).open(&resolved)?;
            let metadata = writable.metadata()?;
            check_regular(&metadata)?;
            if metadata.permissions().readonly() {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
            }
            if Some(FileSignature::from_metadata(&metadata)?) != snapshot.signature {
                continue;
            }
            let mut temporary =
                TemporaryFile::new(resolved.parent().expect("絶対パスには親がある"))?;
            temporary.file.write_all(&remaining)?;
            temporary
                .file
                .set_permissions(snapshot.permissions.expect("既存のファイルには権限がある"))?;
            temporary.file.sync_all()?;
            before_rename(&temporary.path);
            if FileSignature::at_path(&path)? != snapshot.signature
                || fs::canonicalize(&path)? != resolved
            {
                continue;
            }
            fs::rename(&temporary.path, &resolved)?;
            self.cache(&remaining, None);
            return Ok(self.read_current()?);
        }
        Err(concurrent_change().into())
    }

    fn configured_path(&self) -> io::Result<&Path> {
        self.path
            .as_deref()
            .ok_or_else(|| io::Error::other("ユーザー辞書の保存先が設定されていません"))
    }

    fn read_current(&mut self) -> io::Result<Value> {
        let snapshot = Snapshot::read(self.configured_path()?)?;
        self.cache(&snapshot.bytes, snapshot.signature);
        Ok(self.entries_response())
    }

    fn cache(&mut self, bytes: &[u8], signature: Option<FileSignature>) {
        self.dictionary = UserDictionary::read(bytes);
        self.signature = signature;
        self.last_error = None;
    }

    fn entries_response(&self) -> Value {
        let mut seen = HashSet::new();
        let entries: Vec<_> = self
            .dictionary
            .entries()
            .filter_map(|entry| {
                let reading = entry.reading().as_str();
                let surface = entry.surface().as_str();
                seen.insert((reading, surface))
                    .then(|| json!({"reading": reading, "surface": surface}))
            })
            .collect();
        json!({"entries": entries, "invalid_line_count": self.dictionary.invalid_line_count()})
    }

    fn reload(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        // metadataはリンク先を見る。読み込み前の情報を使い、途中の更新も次回に検知する。
        let signature = FileSignature::from_metadata(&regular_metadata(path)?)?;
        if self.signature != Some(signature) {
            self.dictionary = UserDictionary::load(path)?;
            self.signature = Some(signature);
        }
        Ok(())
    }
}

fn validated_entry(reading: &str, surface: &str) -> Result<UserEntry, RpcError> {
    UserEntry::new(reading, surface).map_err(|error| RpcError {
        code: if error == ValidationError::EmptySurface {
            -32002
        } else {
            -32001
        },
        message: error.to_string(),
    })
}

fn regular_metadata(path: &Path) -> io::Result<Metadata> {
    let metadata = fs::metadata(path)?;
    check_regular(&metadata)?;
    Ok(metadata)
}

fn check_regular(metadata: &Metadata) -> io::Result<()> {
    if metadata.is_dir() {
        return Err(io::Error::from(io::ErrorKind::IsADirectory));
    }
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "通常のファイルではありません",
        ));
    }
    Ok(())
}

fn concurrent_change() -> io::Error {
    io::Error::other("ファイルが外部で更新され続けています")
}

fn append_transaction(
    file: &mut File,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let original_length = file.metadata()?.len();
    if let Err(error) = write(file) {
        let _ = file.set_len(original_length).and_then(|()| file.sync_all());
        return Err(error);
    }
    Ok(())
}

struct TemporaryFile {
    path: PathBuf,
    file: File,
}

impl TemporaryFile {
    fn new(parent: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..32 {
            let path = parent.join(format!(
                ".calliope-user-dictionary-{}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
            {
                Ok(file) => return Ok(Self { path, file }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "一時ファイルを作成できません",
        ))
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calliope_dict::user_dict::UserEntry;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "calliope-user-write-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn partial_append_and_failed_sync_restore_original_length_and_bytes() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        let original = b"\xef\xbb\xbf\xff\r\n";
        for failure_after_write in [false, true] {
            fs::write(&path, original).unwrap();
            let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
            let error = append_transaction(&mut file, |file| {
                file.write_all(if failure_after_write {
                    b"complete line\n"
                } else {
                    b"part"
                })?;
                Err(io::Error::from(io::ErrorKind::StorageFull))
            })
            .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::StorageFull);
            assert_eq!(fs::read(&path).unwrap(), original);
        }
    }

    #[test]
    fn deletion_retries_from_current_file_when_it_changes_before_rename() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        fs::write(&path, "よみ\t削除する語\n").unwrap();
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()));
        let entry = UserEntry::new("よみ", "削除する語").unwrap();
        let mut attempts = 0;
        let result = dictionary
            .delete_with(&entry, |_| {
                attempts += 1;
                if attempts == 1 {
                    fs::write(&path, "よみ\t削除する語\nあい\t外で追加した語\r\n").unwrap();
                }
            })
            .unwrap();
        assert_eq!(attempts, 2);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "あい\t外で追加した語\r\n"
        );
        assert_eq!(result["entries"][0]["surface"], "外で追加した語");
        assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
    }

    #[test]
    fn deletion_stops_after_bounded_retries_without_replacing_external_changes() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        fs::write(&path, "よみ\t削除する語\n").unwrap();
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()));
        let entry = UserEntry::new("よみ", "削除する語").unwrap();
        let mut attempts = 0;
        let result = dictionary.delete_with(&entry, |_| {
            attempts += 1;
            fs::write(
                &path,
                format!("よみ\t削除する語\nあい\t外の更新{attempts}\n"),
            )
            .unwrap();
        });
        assert_eq!(result.unwrap_err().code, -32004);
        assert!((2..=10).contains(&attempts));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("よみ\t削除する語\nあい\t外の更新{attempts}\n")
        );
        assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
    }

    #[test]
    fn io_error_reasons_are_short_japanese_messages() {
        for (kind, reason) in [
            (io::ErrorKind::PermissionDenied, "権限がありません"),
            (io::ErrorKind::ReadOnlyFilesystem, "書き込めない場所です"),
            (io::ErrorKind::StorageFull, "空き容量がありません"),
            (io::ErrorKind::IsADirectory, "ディレクトリになっています"),
        ] {
            assert_eq!(
                RpcError::io(io::Error::from(kind), false).message,
                format!("保存できませんでした。（{reason}）")
            );
            assert_eq!(
                RpcError::io(io::Error::from(kind), true).message,
                format!("ユーザー辞書を読み込めませんでした。（{reason}）")
            );
        }
        assert_eq!(
            RpcError::io(io::Error::other("OSの理由"), false).message,
            "保存できませんでした。（OSの理由）"
        );
    }

    #[test]
    fn failed_rename_removes_temporary_file_and_preserves_original() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        let original = "\u{feff}よみ\t削除する語\r\n読めない行\n";
        fs::write(&path, original).unwrap();
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()));
        let entry = UserEntry::new("よみ", "削除する語").unwrap();
        let result =
            dictionary.delete_with(&entry, |temporary| fs::remove_file(temporary).unwrap());
        assert_eq!(result.unwrap_err().code, -32004);
        assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
        assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
    }

    #[test]
    fn word_rpcs_work_without_a_system_dictionary_path() {
        let directory = Directory::new();
        let mut dictionary = UserDictionaryFile::new(Some(directory.0.join("user.tsv")));
        for (method, expected) in [
            ("list_user_words", json!([])),
            (
                "register_user_word",
                json!([{"reading":"よみ","surface":"登録語"}]),
            ),
            ("delete_user_word", json!([])),
        ] {
            let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"reading":"よみ","surface":"登録語"}});
            let response =
                crate::handle_line(request.to_string().as_bytes(), None, &mut dictionary).unwrap();
            let response: Value = serde_json::from_str(&response).unwrap();
            assert_eq!(
                response["result"],
                json!({"entries":expected,"invalid_line_count":0})
            );
        }
    }
}

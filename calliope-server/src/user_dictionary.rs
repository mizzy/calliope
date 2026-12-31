use crate::server_event::ServerEvent;
use calliope_dict::user_dict::{
    UserDictionary, UserEntry, ValidationError, append_entry, remove_entry,
};
use calliope_sync::{DictionaryCommit, DictionaryUpdate, LocalDictionary};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const MAX_WRITE_ATTEMPTS: usize = 3;

#[derive(Clone, Copy)]
pub(super) struct Stability {
    pub(super) quiet: Duration,
    pub(super) maximum_wait: Duration,
}

impl Default for Stability {
    fn default() -> Self {
        Self {
            quiet: Duration::from_secs(2),
            maximum_wait: Duration::from_secs(10),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WriteStage {
    AfterRead,
    BeforeAppend,
    BeforeRename,
    AfterWrite,
}

pub(super) struct UserDictionaryFile {
    path: Option<PathBuf>,
    dictionary: Arc<UserDictionary>,
    signature: Option<FileSignature>,
    last_error: Option<String>,
    missing_seen: bool,
    sync_state: Option<PathBuf>,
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
    fn read(error: io::Error) -> Self {
        Self::io(error, true)
    }

    fn io(error: io::Error, reading: bool) -> Self {
        let reason = match error.kind() {
            io::ErrorKind::PermissionDenied => "権限がありません".to_owned(),
            io::ErrorKind::ReadOnlyFilesystem => "書き込めない場所です".to_owned(),
            io::ErrorKind::StorageFull => "空き容量がありません".to_owned(),
            io::ErrorKind::IsADirectory => "ディレクトリになっています".to_owned(),
            io::ErrorKind::InvalidInput => "ファイルの指定が正しくありません".to_owned(),
            io::ErrorKind::NotFound if reading => "ファイルが見つかりません".to_owned(),
            io::ErrorKind::NotFound => "保存する場所が見つかりません".to_owned(),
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
    pub(super) fn new(path: Option<PathBuf>, sync_state: Option<PathBuf>) -> Self {
        let mut file = Self {
            path,
            dictionary: Arc::new(UserDictionary::default()),
            signature: None,
            last_error: None,
            missing_seen: false,
            sync_state,
        };
        if file
            .path
            .as_ref()
            .is_some_and(|path| matches!(FileSignature::at_path(path), Ok(None)))
        {
            file.mark_missing();
        }
        file
    }

    fn mark_missing(&mut self) {
        if !self.missing_seen {
            self.missing_seen = true;
            if let Some(parent) = &self.sync_state {
                calliope_sync::discard_bases(parent);
            }
        }
    }

    pub(super) fn dictionary(&mut self) -> Arc<UserDictionary> {
        match self.reload() {
            Ok(()) => self.last_error = None,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.dictionary = Arc::new(UserDictionary::default());
                self.signature = None;
                self.last_error = None;
                self.mark_missing();
            }
            Err(error) => {
                let reason = error.to_string();
                if self.last_error.as_ref() != Some(&reason) {
                    ServerEvent::UserDictionaryLoadFailed(error.kind()).write();
                    self.last_error = Some(reason);
                }
            }
        }
        self.dictionary.clone()
    }

    pub(super) fn list(&mut self) -> Result<Value, RpcError> {
        self.read_current()
            .map_err(|error| RpcError::io(error, true))
    }

    pub(super) fn register(&mut self, reading: &str, surface: &str) -> Result<Value, RpcError> {
        let entry = validated_entry(reading, surface)?;
        self.register_with(&entry, |_, _| {})
    }

    fn register_with(
        &mut self,
        entry: &UserEntry,
        mut checkpoint: impl FnMut(WriteStage, &Path),
    ) -> Result<Value, RpcError> {
        let path = self.configured_path()?.to_owned();
        let mut wrote_entry = false;
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let snapshot = self.snapshot(&path)?;
            checkpoint(WriteStage::AfterRead, &path);
            let dictionary = UserDictionary::read(&snapshot.bytes);
            if dictionary
                .lookup(entry.reading().as_str())
                .any(|existing| existing == entry)
            {
                if wrote_entry {
                    self.cache(&snapshot.bytes, snapshot.signature);
                    return Ok(self.entries_response());
                }
                return Err(RpcError {
                    code: -32003,
                    message: "もう登録されています。".to_owned(),
                });
            }
            let opened = if snapshot.signature.is_some() {
                OpenOptions::new().append(true).open(&path)
            } else {
                if let Some(parent) = path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                {
                    fs::create_dir_all(parent)?;
                }
                let target = resolve_target(&path, 0)?;
                OpenOptions::new()
                    .append(true)
                    .create_new(true)
                    .open(target)
            };
            let mut file = match opened {
                Ok(file) => file,
                Err(error)
                    if snapshot.signature.is_some() && error.kind() == io::ErrorKind::NotFound =>
                {
                    self.mark_missing();
                    continue;
                }
                Err(error)
                    if snapshot.signature.is_none()
                        && error.kind() == io::ErrorKind::AlreadyExists =>
                {
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            let metadata = file.metadata()?;
            check_regular(&metadata)?;
            let signature = FileSignature::from_metadata(&metadata)?;
            if snapshot
                .signature
                .is_some_and(|previous| previous != signature)
                || (snapshot.signature.is_none() && metadata.len() != 0)
            {
                continue;
            }
            checkpoint(WriteStage::BeforeAppend, &path);
            let appended = append_entry(&snapshot.bytes, entry);
            append_transaction(&mut file, |file| {
                file.write_all(&appended)?;
                file.sync_all()
            })?;
            wrote_entry = true;
            let mut bytes = snapshot.bytes;
            bytes.extend_from_slice(&appended);
            self.cache(&bytes, None);
            checkpoint(WriteStage::AfterWrite, &path);
            match self.read_current() {
                Ok(response) => {
                    if self
                        .dictionary
                        .lookup(entry.reading().as_str())
                        .any(|existing| existing == entry)
                    {
                        return Ok(response);
                    }
                }
                Err(_) => return Ok(self.entries_response()),
            }
        }
        Err(concurrent_change().into())
    }

    pub(super) fn delete(&mut self, reading: &str, surface: &str) -> Result<Value, RpcError> {
        let entry = validated_entry(reading, surface)?;
        self.delete_with(&entry, |_, _| {})
    }

    fn delete_with(
        &mut self,
        entry: &UserEntry,
        checkpoint: impl FnMut(WriteStage, &Path),
    ) -> Result<Value, RpcError> {
        self.rewrite_with(
            &mut |local| {
                let bytes = match local {
                    LocalDictionary::Missing => b"".as_slice(),
                    LocalDictionary::Present(bytes) | LocalDictionary::Recreated(bytes) => bytes,
                };
                remove_entry(bytes, entry)
            },
            Duration::ZERO,
            RpcError::from,
            checkpoint,
            sync_directory,
        )
        .map(|response| response.expect("削除は待機しない"))
    }

    pub(super) fn sync_store(
        shared: &Mutex<Self>,
        update: &mut DictionaryUpdate<'_>,
        commit: &mut DictionaryCommit<'_>,
        stability: Stability,
    ) -> Result<(), String> {
        let deadline = Instant::now() + stability.maximum_wait;
        loop {
            {
                let mut file = shared.lock().unwrap();
                let result = file
                    .rewrite_with(
                        update,
                        stability.quiet,
                        RpcError::read,
                        |_, _| {},
                        sync_directory,
                    )
                    .map_err(|error| error.message)?;
                if result.is_some() {
                    file.missing_seen = false;
                    return commit();
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("辞書のファイルが書き換えられ続けています。".to_owned());
            }
            std::thread::sleep(remaining.min(Duration::from_millis(100)));
        }
    }

    fn snapshot(&mut self, path: &Path) -> io::Result<Snapshot> {
        let result = Snapshot::read(path);
        if result
            .as_ref()
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        {
            self.mark_missing();
        }
        let snapshot = result?;
        if snapshot.signature.is_none() {
            self.mark_missing();
        }
        Ok(snapshot)
    }

    fn path_signature(&mut self, path: &Path) -> io::Result<Option<FileSignature>> {
        let signature = FileSignature::at_path(path)?;
        if signature.is_none() {
            self.mark_missing();
        }
        Ok(signature)
    }

    fn rewrite_with(
        &mut self,
        make_bytes: &mut DictionaryUpdate<'_>,
        quiet: Duration,
        read_error: fn(io::Error) -> RpcError,
        mut checkpoint: impl FnMut(WriteStage, &Path),
        mut sync_parent: impl FnMut(&Path) -> io::Result<()>,
    ) -> Result<Option<Value>, RpcError> {
        let path = self.configured_path()?.to_owned();
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let signature = self.path_signature(&path).map_err(read_error)?;
            if signature.is_some_and(|signature| {
                SystemTime::now()
                    .duration_since(signature.modified)
                    .is_ok_and(|age| age < quiet)
            }) {
                return Ok(None);
            }
            let snapshot = self.snapshot(&path).map_err(read_error)?;
            if snapshot.signature != signature {
                continue;
            }
            let resolved = resolve_target(&path, 0).map_err(read_error)?;
            let parent = resolved
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            cleanup_old_temporary_files(parent, SystemTime::now());
            let local = if snapshot.signature.is_none() {
                LocalDictionary::Missing
            } else if self.missing_seen {
                LocalDictionary::Recreated(&snapshot.bytes)
            } else {
                LocalDictionary::Present(&snapshot.bytes)
            };
            let Some(remaining) = make_bytes(local) else {
                if self.path_signature(&path).map_err(read_error)? != snapshot.signature {
                    continue;
                }
                self.cache(&snapshot.bytes, snapshot.signature);
                return Ok(Some(self.entries_response()));
            };
            // renameだけでは読み取り専用のファイルも置換できるため、先に書き込み権限を確かめる。
            if snapshot.signature.is_some() {
                let writable = OpenOptions::new().write(true).open(&resolved)?;
                let metadata = writable.metadata()?;
                check_regular(&metadata)?;
                if Some(FileSignature::from_metadata(&metadata)?) != snapshot.signature {
                    continue;
                }
            } else {
                fs::create_dir_all(parent)?;
            }
            let mode = if snapshot.permissions.is_some() {
                0o600
            } else {
                0o666
            };
            let mut temporary = TemporaryFile::new(parent, mode)?;
            temporary.file.write_all(&remaining)?;
            if let Some(permissions) = snapshot.permissions {
                temporary.file.set_permissions(permissions)?;
            }
            temporary.file.sync_all()?;
            checkpoint(WriteStage::BeforeRename, &temporary.path);
            if self.path_signature(&path)? != snapshot.signature
                || resolve_target(&path, 0)? != resolved
            {
                continue;
            }
            fs::rename(&temporary.path, &resolved)?;
            // 控えの基準だけが残ると、電源断後に取り込んだ語を削除とみなす。
            // 辞書のrenameも先に永続化する。
            let _ = sync_parent(parent);
            let committed = FileSignature::from_metadata(&temporary.file.metadata()?)?;
            self.cache(&remaining, None);
            checkpoint(WriteStage::AfterWrite, &path);
            match self.read_current() {
                Ok(response) if self.signature == Some(committed) => return Ok(Some(response)),
                Ok(_) => continue,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return Ok(Some(self.entries_response())),
            }
        }
        Err(concurrent_change().into())
    }

    fn configured_path(&self) -> io::Result<&Path> {
        self.path
            .as_deref()
            .ok_or_else(|| io::Error::other("ユーザー辞書の保存先が設定されていません"))
    }

    fn read_current(&mut self) -> io::Result<Value> {
        let path = self.configured_path()?.to_owned();
        let snapshot = self.snapshot(&path)?;
        self.cache(&snapshot.bytes, snapshot.signature);
        Ok(self.entries_response())
    }

    fn cache(&mut self, bytes: &[u8], signature: Option<FileSignature>) {
        self.dictionary = Arc::new(UserDictionary::read(bytes));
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
            self.dictionary = Arc::new(UserDictionary::load(path)?);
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

fn resolve_target(path: &Path, depth: usize) -> io::Result<PathBuf> {
    if depth >= 40 {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    match fs::canonicalize(path) {
        Ok(resolved) => Ok(resolved),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
                let target = fs::read_link(path)?;
                resolve_target(
                    &path.parent().unwrap_or(Path::new(".")).join(target),
                    depth + 1,
                )
            } else {
                std::path::absolute(path)
            }
        }
        Err(error) => Err(error),
    }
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

fn sync_directory(parent: &Path) -> io::Result<()> {
    File::open(parent)?.sync_all()
}

fn cleanup_old_temporary_files(parent: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some((pid, sequence)) = name
            .to_str()
            .and_then(|name| name.strip_prefix(".calliope-user-dictionary-"))
            .and_then(|name| name.strip_suffix(".tmp"))
            .and_then(|name| name.split_once('-'))
        else {
            continue;
        };
        if ![pid, sequence]
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        {
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if now
            .duration_since(modified)
            .is_ok_and(|age| age >= Duration::from_secs(60))
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

struct TemporaryFile {
    path: PathBuf,
    file: File,
}

impl TemporaryFile {
    fn new(parent: &Path, mode: u32) -> io::Result<Self> {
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
                .mode(mode)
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
    fn sync_store(
        shared: &Mutex<UserDictionaryFile>,
        update: &mut DictionaryUpdate<'_>,
        stability: Stability,
    ) -> Result<(), String> {
        UserDictionaryFile::sync_store(shared, update, &mut || Ok(()), stability)
    }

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

    fn immediate() -> Stability {
        Stability {
            quiet: Duration::ZERO,
            maximum_wait: Duration::from_secs(1),
        }
    }

    #[test]
    fn sync_creates_parent_and_uses_registration_permissions() {
        let directory = Directory::new();
        let registered = directory.0.join("registered.tsv");
        UserDictionaryFile::new(Some(registered.clone()), None)
            .register("あ", "亜")
            .unwrap();
        let path = directory.0.join("new/user.tsv");
        let file = std::sync::Mutex::new(UserDictionaryFile::new(Some(path.clone()), None));
        sync_store(
            &file,
            &mut |local| {
                assert!(matches!(local, calliope_sync::LocalDictionary::Missing));
                Some("い\t伊\n".as_bytes().to_vec())
            },
            immediate(),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "い\t伊\n");
        assert_eq!(
            fs::metadata(&path).unwrap().mode() & 0o777,
            fs::metadata(registered).unwrap().mode() & 0o777
        );
    }

    #[test]
    fn sync_distinguishes_read_errors_without_changing_mutation_errors() {
        use std::os::unix::fs::PermissionsExt;
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        fs::write(&path, "あ\t亜\n").unwrap();
        let file = Mutex::new(UserDictionaryFile::new(Some(path.clone()), None));
        for (mode, expected) in [
            (
                0o000,
                "ユーザー辞書を読み込めませんでした。（権限がありません）",
            ),
            (0o444, "保存できませんでした。（権限がありません）"),
        ] {
            fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
            let sync = sync_store(&file, &mut |_| Some(vec![]), immediate());
            let registered = file.lock().unwrap().register("い", "伊");
            let deleted = file.lock().unwrap().delete("あ", "亜");
            fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
            assert_eq!(sync.unwrap_err(), expected);
            for result in [registered, deleted] {
                assert_eq!(
                    result.unwrap_err().message,
                    "保存できませんでした。（権限がありません）"
                );
            }
        }
    }

    #[test]
    fn sync_leaves_recreated_unchanged_bytes_untouched_and_forgets_absence() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        let file = Mutex::new(UserDictionaryFile::new(Some(path.clone()), None));
        fs::write(&path, "あ\t亜\n").unwrap();
        let signature = FileSignature::at_path(&path).unwrap();
        sync_store(
            &file,
            &mut |local| {
                assert!(matches!(local, LocalDictionary::Recreated(_)));
                None
            },
            immediate(),
        )
        .unwrap();
        assert!(FileSignature::at_path(&path).unwrap() == signature);
        sync_store(
            &file,
            &mut |local| {
                assert!(matches!(local, LocalDictionary::Present(_)));
                None
            },
            immediate(),
        )
        .unwrap();
    }

    #[test]
    fn sync_does_not_create_a_missing_file_when_there_is_no_update() {
        let directory = Directory::new();
        let path = directory.0.join("new/user.tsv");
        let file = Mutex::new(UserDictionaryFile::new(Some(path.clone()), None));
        sync_store(
            &file,
            &mut |local| {
                assert!(matches!(local, LocalDictionary::Missing));
                None
            },
            immediate(),
        )
        .unwrap();
        assert!(!path.parent().unwrap().exists());
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(&path, "あ\t亜\n").unwrap();
        sync_store(
            &file,
            &mut |local| {
                assert!(matches!(local, LocalDictionary::Present(_)));
                None
            },
            immediate(),
        )
        .unwrap();
    }

    #[test]
    fn every_absence_discards_bases_only_when_the_missing_flag_is_set() {
        for observation in ["startup", "convert", "list", "register", "sync"] {
            let directory = Directory::new();
            let path = directory.0.join("user.tsv");
            let parent = directory.0.join("state");
            let base = parent.join("remote/base.tsv");
            fs::create_dir_all(base.parent().unwrap()).unwrap();
            fs::write(&base, "あ\t亜\n").unwrap();
            if observation != "startup" {
                fs::write(&path, "あ\t亜\n").unwrap();
            }
            let mut file = UserDictionaryFile::new(Some(path.clone()), Some(parent));
            if observation != "startup" {
                fs::remove_file(&path).unwrap();
            }
            match observation {
                "convert" => {
                    file.dictionary();
                }
                "list" => {
                    file.list().unwrap();
                }
                "register" => {
                    file.register("い", "伊").unwrap();
                }
                "sync" => {
                    let shared = Mutex::new(file);
                    assert!(
                        sync_store(
                            &shared,
                            &mut |local| {
                                assert!(matches!(local, LocalDictionary::Missing));
                                fs::create_dir(&path).unwrap();
                                Some(vec![])
                            },
                            immediate()
                        )
                        .is_err()
                    );
                    file = shared.into_inner().unwrap();
                    fs::remove_dir(&path).unwrap();
                }
                _ => {}
            }
            assert!(!base.exists(), "{observation}");
            if path.exists() {
                fs::remove_file(&path).unwrap();
            }
            fs::write(&base, "あ\t亜\n").unwrap();
            file.list().unwrap();
            assert!(base.exists());
            let shared = Mutex::new(file);
            sync_store(&shared, &mut |_| None, immediate()).unwrap();
            shared.lock().unwrap().dictionary();
            assert!(!base.exists());
        }
    }

    #[test]
    fn absent_or_unusable_sync_state_does_not_interrupt_registration() {
        let directory = Directory::new();
        let base = directory.0.join("state/remote/base.tsv");
        fs::create_dir_all(base.parent().unwrap()).unwrap();
        fs::write(&base, "あ\t亜\n").unwrap();
        let unusable = directory.0.join("unusable");
        fs::write(&unusable, "").unwrap();
        for state in [None, Some(unusable)] {
            let path = directory.0.join("user.tsv");
            let mut file = UserDictionaryFile::new(Some(path.clone()), state);
            file.register("い", "伊").unwrap();
            assert!(base.exists());
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn sync_writes_through_existing_and_dangling_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let directory = Directory::new();
        for present in [false, true] {
            let target = directory.0.join(format!("target-{present}/user.tsv"));
            let link = directory.0.join(format!("link-{present}"));
            if present {
                fs::create_dir_all(target.parent().unwrap()).unwrap();
                fs::write(&target, "あ\t亜\n").unwrap();
                fs::set_permissions(&target, Permissions::from_mode(0o640)).unwrap();
            }
            symlink(&target, &link).unwrap();
            let file = std::sync::Mutex::new(UserDictionaryFile::new(Some(link.clone()), None));
            sync_store(
                &file,
                &mut |_| Some("い\t伊\n".as_bytes().to_vec()),
                immediate(),
            )
            .unwrap();
            assert!(fs::symlink_metadata(link).unwrap().file_type().is_symlink());
            assert_eq!(fs::read_to_string(&target).unwrap(), "い\t伊\n");
            if present {
                assert_eq!(fs::metadata(target).unwrap().mode() & 0o777, 0o640);
            }
        }
    }

    #[test]
    fn every_observed_absence_survives_recreation_until_sync_store_succeeds() {
        for observation in ["startup", "convert", "list", "register", "sync"] {
            let directory = Directory::new();
            let path = directory.0.join("user.tsv");
            if observation != "startup" {
                fs::write(&path, "あ\t亜\n").unwrap();
            }
            let mut file = UserDictionaryFile::new(Some(path.clone()), None);
            if observation != "startup" {
                fs::remove_file(&path).unwrap();
            }
            match observation {
                "convert" => {
                    file.dictionary();
                }
                "list" => {
                    file.list().unwrap();
                }
                "register" => {
                    file.register("う", "宇").unwrap();
                }
                "sync" => {
                    let shared = std::sync::Mutex::new(file);
                    assert!(
                        sync_store(
                            &shared,
                            &mut |local| {
                                assert!(matches!(local, LocalDictionary::Missing));
                                fs::create_dir(&path).unwrap();
                                Some(vec![])
                            },
                            immediate()
                        )
                        .is_err()
                    );
                    file = shared.into_inner().unwrap();
                    fs::remove_dir(&path).unwrap();
                }
                _ => {}
            }
            fs::write(&path, "い\t伊\n").unwrap();
            let shared = std::sync::Mutex::new(file);
            // 保存に失敗しても消失の記録は残す。
            assert!(
                sync_store(
                    &shared,
                    &mut |local| {
                        assert!(matches!(
                            local,
                            calliope_sync::LocalDictionary::Recreated(_)
                        ));
                        fs::remove_file(&path).unwrap();
                        fs::create_dir(&path).unwrap();
                        Some(vec![])
                    },
                    immediate()
                )
                .is_err()
            );
            fs::remove_dir(&path).unwrap();
            fs::write(&path, "い\t伊\n").unwrap();
            sync_store(&shared, &mut |local| {
                assert!(matches!(local, calliope_sync::LocalDictionary::Recreated(bytes) if bytes == "い\t伊\n".as_bytes()));
                Some("あ\t亜\nい\t伊\n".as_bytes().to_vec())
            }, immediate()).unwrap();
            sync_store(
                &shared,
                &mut |local| {
                    assert!(matches!(local, calliope_sync::LocalDictionary::Present(_)));
                    None
                },
                immediate(),
            )
            .unwrap();
        }
    }

    #[test]
    fn sync_waits_without_holding_the_dictionary_lock_and_reads_settled_bytes() {
        use std::sync::{Arc, Mutex, mpsc};
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        fs::write(&path, "").unwrap();
        let shared = Arc::new(Mutex::new(UserDictionaryFile::new(
            Some(path.clone()),
            None,
        )));
        let worker_file = shared.clone();
        let (sent, received) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            sync_store(
                &worker_file,
                &mut |local| {
                    match local {
                        calliope_sync::LocalDictionary::Present(bytes) => {
                            sent.send(bytes.to_vec()).unwrap()
                        }
                        _ => panic!("既存のファイルが必要"),
                    }
                    None
                },
                Stability {
                    // 負荷でメインスレッドの書き換えが遅れても、空の内容を先に読まないよう静かな期間を長くする。
                    quiet: Duration::from_secs(2),
                    maximum_wait: Duration::from_secs(20),
                },
            )
            .unwrap();
        });
        assert!(received.recv_timeout(Duration::from_millis(60)).is_err());
        // 同期処理の短いロック取得との競合を待ち、偶然の失敗を避ける。
        // 待機中ずっとロックを保持する不具合は、取得時に受信済みになることで検出する。
        let guard = shared.lock().unwrap();
        assert!(matches!(
            received.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        fs::write(&path, "あ\t亜\n").unwrap();
        drop(guard);
        assert_eq!(
            received.recv_timeout(Duration::from_secs(30)).unwrap(),
            "あ\t亜\n".as_bytes()
        );
        worker.join().unwrap();
    }

    #[test]
    fn sync_bounds_the_wait_and_does_not_wait_for_future_timestamps() {
        use std::sync::{Arc, Mutex};
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        fs::write(&path, "").unwrap();
        let shared = Arc::new(Mutex::new(UserDictionaryFile::new(
            Some(path.clone()),
            None,
        )));
        let result = sync_store(
            &shared,
            &mut |_| panic!("落ち着く前に読まない"),
            Stability {
                quiet: Duration::from_secs(2),
                maximum_wait: Duration::from_millis(80),
            },
        );
        assert_eq!(
            result.unwrap_err(),
            "辞書のファイルが書き換えられ続けています。"
        );
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() + Duration::from_secs(60))
            .unwrap();
        sync_store(
            &shared,
            &mut |_| None,
            Stability {
                quiet: Duration::from_secs(2),
                maximum_wait: Duration::ZERO,
            },
        )
        .unwrap();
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
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
        let entry = UserEntry::new("よみ", "削除する語").unwrap();
        let mut attempts = 0;
        let result = dictionary
            .delete_with(&entry, |stage, _| {
                if stage != WriteStage::BeforeRename {
                    return;
                }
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
    fn rewrite_syncs_the_target_directory_after_rename_and_ignores_sync_failure() {
        use std::cell::Cell;
        use std::os::unix::fs::symlink;
        for fail in [false, true] {
            let directory = Directory::new();
            let target = directory.0.join("target/user.tsv");
            fs::create_dir(target.parent().unwrap()).unwrap();
            fs::write(&target, "あ\t亜\n").unwrap();
            let link = directory.0.join("user.tsv");
            symlink("target/user.tsv", &link).unwrap();
            let mut dictionary = UserDictionaryFile::new(Some(link.clone()), None);
            let synced = Cell::new(false);
            let response = dictionary
                .rewrite_with(
                    &mut |_| Some("い\t伊\n".as_bytes().to_vec()),
                    Duration::ZERO,
                    RpcError::from,
                    |stage, _| {
                        if stage == WriteStage::AfterWrite {
                            assert!(synced.get());
                        }
                    },
                    |parent| {
                        assert_eq!(parent, fs::canonicalize(target.parent().unwrap()).unwrap());
                        assert_eq!(fs::read(&target).unwrap(), "い\t伊\n".as_bytes());
                        assert!(
                            fs::symlink_metadata(&link)
                                .unwrap()
                                .file_type()
                                .is_symlink()
                        );
                        synced.set(true);
                        if fail {
                            Err(io::Error::from(io::ErrorKind::PermissionDenied))
                        } else {
                            sync_directory(parent)
                        }
                    },
                )
                .unwrap()
                .unwrap();
            assert!(synced.get());
            assert_eq!(
                response["entries"],
                json!([{"reading":"い","surface":"伊"}])
            );
        }
    }

    #[test]
    fn deletion_stops_after_bounded_retries_without_replacing_external_changes() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        fs::write(&path, "よみ\t削除する語\n").unwrap();
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
        let entry = UserEntry::new("よみ", "削除する語").unwrap();
        let mut attempts = 0;
        let result = dictionary.delete_with(&entry, |stage, _| {
            if stage != WriteStage::BeforeRename {
                return;
            }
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
            (
                io::ErrorKind::InvalidInput,
                "ファイルの指定が正しくありません",
            ),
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
            RpcError::io(io::Error::from(io::ErrorKind::NotFound), false).message,
            "保存できませんでした。（保存する場所が見つかりません）"
        );
        assert_eq!(
            RpcError::io(io::Error::from(io::ErrorKind::NotFound), true).message,
            "ユーザー辞書を読み込めませんでした。（ファイルが見つかりません）"
        );
        assert_eq!(
            RpcError::io(io::Error::from_raw_os_error(22), false).message,
            "保存できませんでした。（ファイルの指定が正しくありません）"
        );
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
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
        let entry = UserEntry::new("よみ", "削除する語").unwrap();
        let result = dictionary.delete_with(&entry, |stage, temporary| {
            if stage == WriteStage::BeforeRename {
                fs::remove_file(temporary).unwrap();
            }
        });
        assert_eq!(result.unwrap_err().code, -32004);
        assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
        assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
    }

    #[test]
    fn word_rpcs_work_without_a_system_dictionary_path() {
        let directory = Directory::new();
        let dictionary = Mutex::new(UserDictionaryFile::new(
            Some(directory.0.join("user.tsv")),
            None,
        ));
        for (method, expected) in [
            ("list_user_words", json!([])),
            (
                "register_user_word",
                json!([{"reading":"よみ","surface":"登録語"}]),
            ),
            ("delete_user_word", json!([])),
        ] {
            let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"reading":"よみ","surface":"登録語"}});
            let response = crate::handle_line(
                request.to_string().as_bytes(),
                None,
                &dictionary,
                None,
                None,
            )
            .unwrap();
            let response: Value = serde_json::from_str(&response).unwrap();
            assert_eq!(
                response["result"],
                json!({"entries":expected,"invalid_line_count":0,"sync":null})
            );
        }
    }

    #[test]
    fn registration_retries_if_an_existing_file_changes_after_read() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        let replacement = directory.0.join("replacement.tsv");
        fs::write(&path, "さとう\t最初の語\n").unwrap();
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
        let entry = UserEntry::new("よみ", "登録語").unwrap();
        let mut reads = 0;
        let result = dictionary
            .register_with(&entry, |stage, _| {
                if stage == WriteStage::AfterRead {
                    reads += 1;
                    if reads == 1 {
                        fs::write(&replacement, "あい\t外で追加した語").unwrap();
                        fs::rename(&replacement, &path).unwrap();
                    }
                }
            })
            .unwrap();
        assert_eq!(reads, 2);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "あい\t外で追加した語\nよみ\t登録語\n"
        );
        assert_eq!(
            result,
            json!({"entries":[{"reading":"あい","surface":"外で追加した語"},{"reading":"よみ","surface":"登録語"}],"invalid_line_count":0})
        );
    }

    #[test]
    fn registration_records_disappearance_between_snapshot_and_open() {
        use std::os::unix::fs::symlink;
        for linked in [false, true] {
            let directory = Directory::new();
            let target = directory.0.join("target/user.tsv");
            fs::create_dir(target.parent().unwrap()).unwrap();
            let original = "あ\t亜\nい\t伊\n".as_bytes();
            fs::write(&target, original).unwrap();
            let path = if linked {
                let link = directory.0.join("user.tsv");
                symlink("target/user.tsv", &link).unwrap();
                link
            } else {
                target.clone()
            };
            let parent = directory.0.join("state");
            let base = parent.join("remote/base.tsv");
            fs::create_dir_all(base.parent().unwrap()).unwrap();
            fs::write(&base, original).unwrap();
            let mut dictionary = UserDictionaryFile::new(Some(path.clone()), Some(parent));
            let entry = UserEntry::new("う", "宇").unwrap();
            let mut reads = 0;
            let result = dictionary
                .register_with(&entry, |stage, _| {
                    if stage == WriteStage::AfterRead {
                        reads += 1;
                        if reads == 1 {
                            fs::remove_file(&target).unwrap();
                        } else {
                            assert!(!base.exists());
                            assert!(!target.exists());
                        }
                    }
                })
                .unwrap();
            assert_eq!(reads, 2);
            assert_eq!(result["entries"], json!([{"reading":"う","surface":"宇"}]));
            assert_eq!(fs::read(&target).unwrap(), "う\t宇\n".as_bytes());
            if linked {
                assert!(
                    fs::symlink_metadata(&path)
                        .unwrap()
                        .file_type()
                        .is_symlink()
                );
            }
            let shared = Mutex::new(dictionary);
            sync_store(
                &shared,
                &mut |local| {
                    let LocalDictionary::Recreated(bytes) = local else {
                        panic!("消失の記録が必要")
                    };
                    calliope_dict::user_dict_merge::merge(None, bytes, original).local
                },
                immediate(),
            )
            .unwrap();
            assert_eq!(
                shared.lock().unwrap().list().unwrap()["entries"]
                    .as_array()
                    .unwrap()
                    .len(),
                3
            );
        }
    }

    #[test]
    fn registration_creates_symlink_targets_and_retries_even_for_new_empty_files() {
        use std::os::unix::fs::symlink;
        for linked in [false, true] {
            for interfered in [false, true] {
                let directory = Directory::new();
                let target = directory.0.join("target/user.tsv");
                fs::create_dir(target.parent().unwrap()).unwrap();
                let path = if linked {
                    let link = directory.0.join("user.tsv");
                    symlink("target/user.tsv", &link).unwrap();
                    link
                } else {
                    target.clone()
                };
                let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
                let entry = UserEntry::new("よみ", "登録語").unwrap();
                let mut reads = 0;
                dictionary
                    .register_with(&entry, |stage, _| {
                        if stage == WriteStage::AfterRead {
                            reads += 1;
                            if interfered && reads == 1 {
                                fs::write(&target, "").unwrap();
                            }
                        }
                    })
                    .unwrap();
                assert_eq!(reads, if interfered { 2 } else { 1 });
                assert_eq!(fs::read(&target).unwrap(), "よみ\t登録語\n".as_bytes());
                if linked {
                    assert!(
                        fs::symlink_metadata(&path)
                            .unwrap()
                            .file_type()
                            .is_symlink()
                    );
                }
            }
        }
    }

    #[test]
    fn registration_retries_if_a_nonempty_file_is_created_after_reading_absence() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
        let entry = UserEntry::new("よみ", "登録語").unwrap();
        let mut reads = 0;
        let result = dictionary
            .register_with(&entry, |stage, _| {
                if stage == WriteStage::AfterRead {
                    reads += 1;
                    if reads == 1 {
                        fs::write(&path, "あい\t外で追加した語").unwrap();
                    }
                }
            })
            .unwrap();
        assert_eq!(reads, 2);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "あい\t外で追加した語\nよみ\t登録語\n"
        );
        assert_eq!(result["entries"].as_array().unwrap().len(), 2);
        assert_eq!(result["invalid_line_count"], 0);
    }

    #[test]
    fn registration_retries_if_path_is_replaced_between_signature_check_and_append() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        let previous = directory.0.join("previous.tsv");
        fs::write(&path, "さとう\t前のファイル\n").unwrap();
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
        let entry = UserEntry::new("よみ", "登録語").unwrap();
        let mut appends = 0;
        let result = dictionary
            .register_with(&entry, |stage, _| {
                if stage == WriteStage::BeforeAppend {
                    appends += 1;
                    if appends == 1 {
                        fs::rename(&path, &previous).unwrap();
                        fs::write(&path, "あい\t新しいファイル\r\n").unwrap();
                    }
                }
            })
            .unwrap();
        assert_eq!(appends, 2);
        assert_eq!(
            fs::read_to_string(&previous).unwrap(),
            "さとう\t前のファイル\nよみ\t登録語\n"
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "あい\t新しいファイル\r\nよみ\t登録語\n"
        );
        assert_eq!(result["entries"][0]["surface"], "新しいファイル");
        assert_eq!(result["entries"][1]["surface"], "登録語");
        assert_eq!(dictionary.dictionary().lookup("よみ").count(), 1);
    }

    #[test]
    fn registration_stops_after_bounded_retries_when_replacements_keep_losing_the_append() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        let replacement = directory.0.join("replacement.tsv");
        fs::write(&path, "あい\t外部の語0\n").unwrap();
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
        let entry = UserEntry::new("よみ", "登録語").unwrap();
        let mut appends = 0;
        let result = dictionary.register_with(&entry, |stage, _| {
            if stage == WriteStage::BeforeAppend {
                appends += 1;
                fs::write(&replacement, format!("あい\t外部の語{appends}\n")).unwrap();
                fs::rename(&replacement, &path).unwrap();
            }
        });
        assert_eq!(result.unwrap_err().code, -32004);
        assert_eq!(appends, MAX_WRITE_ATTEMPTS);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("あい\t外部の語{appends}\n")
        );
        assert_eq!(dictionary.dictionary().lookup("よみ").count(), 0);
    }

    #[test]
    fn successful_writes_return_cached_entries_if_rereading_is_denied() {
        use std::os::unix::fs::PermissionsExt;
        for registering in [true, false] {
            let directory = Directory::new();
            let path = directory.0.join("user.tsv");
            let mut original = "\u{feff}あい\t既存の語\r\n".as_bytes().to_vec();
            original.extend_from_slice(b"\xff\r\n");
            if !registering {
                original.extend_from_slice("よみ\t登録語\n".as_bytes());
            }
            fs::write(&path, &original).unwrap();
            let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
            let entry = UserEntry::new("よみ", "登録語").unwrap();
            let mut writes = 0;
            let mut deny_reread = |stage, _: &Path| {
                if stage == WriteStage::AfterWrite {
                    writes += 1;
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
                }
            };
            let result = if registering {
                dictionary.register_with(&entry, &mut deny_reread)
            } else {
                dictionary.delete_with(&entry, &mut deny_reread)
            };
            let listed = dictionary.list();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(writes, 1);
            let result = result.unwrap();
            let mut entries = vec![json!({"reading":"あい","surface":"既存の語"})];
            if registering {
                entries.push(json!({"reading":"よみ","surface":"登録語"}));
            }
            assert_eq!(result, json!({"entries":entries,"invalid_line_count":1}));
            assert_eq!(listed.unwrap_err().code, -32004);
            let mut expected = "\u{feff}あい\t既存の語\r\n".as_bytes().to_vec();
            expected.extend_from_slice(b"\xff\r\n");
            if registering {
                expected.extend_from_slice("よみ\t登録語\n".as_bytes());
            }
            assert_eq!(fs::read(&path).unwrap(), expected);
        }
    }

    fn write_aged_file(path: &Path, modified: SystemTime) {
        fs::write(path, b"temporary bytes").unwrap();
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
    }

    #[test]
    fn temporary_cleanup_requires_the_exact_name_and_at_least_sixty_seconds() {
        use std::time::Duration;
        let directory = Directory::new();
        let now = SystemTime::now();
        let old = now - Duration::from_secs(60);
        let names = [
            (".calliope-user-dictionary-123-0.tmp", old, false),
            (
                ".calliope-user-dictionary-123-1.tmp",
                now - Duration::from_secs(59),
                true,
            ),
            (
                ".calliope-user-dictionary-123-2.tmp",
                now + Duration::from_secs(60),
                true,
            ),
            (".calliope-user-dictionary-other.tmp", old, true),
            (".calliope-user-dictionary-123-.tmp", old, true),
            (".calliope-user-dictionary--1.tmp", old, true),
            (".calliope-user-dictionary-123-a.tmp", old, true),
            (".calliope-user-dictionary-123-1-2.tmp", old, true),
            (".calliope-user-dictionary-123-3.tmp.bak", old, true),
            ("calliope-user-dictionary-123-4.tmp", old, true),
        ];
        for (name, modified, _) in names {
            write_aged_file(&directory.0.join(name), modified);
        }
        let matching_directory = directory.0.join(".calliope-user-dictionary-123-5.tmp");
        fs::create_dir(&matching_directory).unwrap();
        File::open(&matching_directory)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let link = directory.0.join(".calliope-user-dictionary-123-6.tmp");
        std::os::unix::fs::symlink(
            directory.0.join(".calliope-user-dictionary-other.tmp"),
            &link,
        )
        .unwrap();
        cleanup_old_temporary_files(&directory.0, now);
        for (name, _, keep) in names {
            assert_eq!(directory.0.join(name).exists(), keep, "{name}");
        }
        assert!(matching_directory.is_dir());
        assert!(fs::symlink_metadata(link).unwrap().file_type().is_symlink());
        cleanup_old_temporary_files(&directory.0.join("missing-directory"), now);
    }

    #[test]
    fn deletion_cleans_old_temporary_files_in_the_resolved_directory_even_for_absent_words() {
        use std::time::Duration;
        let directory = Directory::new();
        let target_directory = directory.0.join("target");
        fs::create_dir(&target_directory).unwrap();
        let target = target_directory.join("user.tsv");
        let link = directory.0.join("user.tsv");
        fs::write(&target, "よみ\t削除する語\n").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let stale = target_directory.join(".calliope-user-dictionary-123-0.tmp");
        let recent = target_directory.join(".calliope-user-dictionary-123-1.tmp");
        let elsewhere = directory.0.join(".calliope-user-dictionary-123-0.tmp");
        let old = SystemTime::now() - Duration::from_secs(120);
        write_aged_file(&recent, SystemTime::now());
        write_aged_file(&elsewhere, old);
        let mut dictionary = UserDictionaryFile::new(Some(link), None);
        for _ in 0..2 {
            write_aged_file(&stale, old);
            let result = dictionary.delete("よみ", "削除する語").unwrap();
            assert_eq!(result["entries"], json!([]));
            assert!(!stale.exists());
            assert!(recent.exists());
            assert!(elsewhere.exists());
        }
    }

    #[test]
    fn registration_retry_succeeds_when_a_completed_append_reappears_in_a_later_snapshot() {
        let directory = Directory::new();
        let path = directory.0.join("user.tsv");
        fs::write(&path, "\u{feff}あい\t既存の語\r\n").unwrap();
        let expected = "\u{feff}あい\t既存の語\r\nよみ\t登録語\n";
        let mut dictionary = UserDictionaryFile::new(Some(path.clone()), None);
        let entry = UserEntry::new("よみ", "登録語").unwrap();
        let mut reads = 0;
        let mut writes = 0;
        let result = dictionary.register_with(&entry, |stage, _| match stage {
            WriteStage::AfterRead => {
                reads += 1;
                if reads == 2 {
                    fs::write(&path, expected).unwrap();
                }
            }
            WriteStage::AfterWrite => {
                writes += 1;
                if writes == 1 {
                    assert_eq!(fs::read_to_string(&path).unwrap(), expected);
                    fs::write(&path, b"").unwrap();
                }
            }
            _ => {}
        });
        assert_eq!(reads, 3);
        assert_eq!(writes, 1);
        assert_eq!(
            result.unwrap(),
            json!({"entries":[{"reading":"あい","surface":"既存の語"},{"reading":"よみ","surface":"登録語"}],"invalid_line_count":0})
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(dictionary.dictionary().lookup("よみ").count(), 1);
        assert_eq!(
            dictionary.register("よみ", "登録語").unwrap_err().code,
            -32003
        );
    }
}

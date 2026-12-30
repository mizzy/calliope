use crate::{RemoteUrl, SyncConfig, SyncError};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// 別の同期先の基準も、和集合になるだけなので捨てても語は失われない。
pub fn discard_bases(parent: &Path) {
    if !parent
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir())
    {
        return;
    }
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = fs::remove_file(entry.path().join("base.tsv"));
        }
    }
}

pub(crate) struct State {
    pub(crate) directory: PathBuf,
    pub(crate) repo: PathBuf,
    pub(crate) remote_name: String,
    _lock: File,
}

impl State {
    pub(crate) fn open(config: &SyncConfig, fetch: &RemoteUrl) -> Result<Self, SyncError> {
        let hash = directory_name(config, fetch);
        let directory = config.cache_parent.join(&hash);
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&directory)
            .map_err(|_| SyncError::State)?;
        if fs::symlink_metadata(&directory)
            .map_err(|_| SyncError::State)?
            .file_type()
            .is_symlink()
        {
            return Err(SyncError::State);
        }
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
            .map_err(|_| SyncError::State)?;
        let lock = File::open(&directory).map_err(|_| SyncError::State)?;
        lock.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => SyncError::Busy,
            _ => SyncError::State,
        })?;
        Ok(Self {
            repo: directory.join("repo.git"),
            directory,
            // 利用者のremote.<名前>.*の設定を引き継がないよう、ハッシュを名前に含める。
            remote_name: format!("calliope-{hash}"),
            _lock: lock,
        })
    }

    pub(crate) fn base(&self) -> Result<Option<Vec<u8>>, SyncError> {
        read_optional(&self.directory.join("base.tsv"))
    }

    pub(crate) fn write_base(&self, bytes: &[u8]) -> Result<(), SyncError> {
        if self.base()?.as_deref() == Some(bytes) {
            return Ok(());
        }
        atomic_write(&self.directory, "base.tsv", bytes)
    }

    pub(crate) fn discard_repo(&self) {
        if self
            .repo
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.file_type().is_dir())
        {
            let _ = fs::remove_dir_all(&self.repo);
        } else {
            let _ = fs::remove_file(&self.repo);
        }
    }
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, SyncError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(SyncError::State),
    }
}

fn atomic_write(directory: &Path, name: &str, bytes: &[u8]) -> Result<(), SyncError> {
    let temporary = directory.join(format!(".{name}.tmp"));
    if temporary.symlink_metadata().is_ok() {
        fs::remove_file(&temporary).map_err(|_| SyncError::State)?;
    }
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temporary)
        .map_err(|_| SyncError::State)?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| SyncError::State)?;
    fs::rename(&temporary, directory.join(name)).map_err(|_| SyncError::State)?;
    File::open(directory)
        .and_then(|file| file.sync_all())
        .map_err(|_| SyncError::State)
}

pub(crate) fn directory_name(config: &SyncConfig, fetch: &RemoteUrl) -> String {
    // 長さ付きの2項目をFNV-1aでまとめ、版によらず同じ名前にする。
    let mut hash = 0x6c62272e07bb014262b821756295c58d_u128;
    for field in [
        fetch.as_str().as_bytes(),
        config.dictionary_path.as_os_str().as_bytes(),
    ] {
        for byte in (field.len() as u64).to_le_bytes().iter().chain(field) {
            hash ^= u128::from(*byte);
            hash = hash.wrapping_mul(0x0000000001000000000000000000013b);
        }
    }
    format!("{hash:032x}")
}

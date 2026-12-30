use crate::git::{Git, Visibility, classify_visibility};
use crate::state::State;
use crate::{RemoteUrl, SyncError};
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

pub(crate) const MAX_DICTIONARY_BYTES: usize = 16 * 1024 * 1024;
const REMOTE_REF: &str = "refs/calliope/remote";

pub(crate) struct Snapshot {
    pub(crate) branch: String,
    pub(crate) tip: Option<String>,
    pub(crate) bytes: Vec<u8>,
    pub(crate) file_present: bool,
    mode: String,
}

pub(crate) fn oid(bytes: Vec<u8>) -> Result<String, SyncError> {
    let value = String::from_utf8(bytes).map_err(|_| SyncError::Git)?;
    let value = value.trim();
    if !matches!(value.len(), 40 | 64) || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(SyncError::Git);
    }
    Ok(value.to_owned())
}

pub(crate) fn fetch(git: &Git, state: &State, remote: &RemoteUrl) -> Result<Snapshot, SyncError> {
    let refs = git.checked(
        None,
        &["ls-remote", "--symref", "--", remote.as_str(), "HEAD"],
        None,
        None,
        true,
    )?;
    let refs = std::str::from_utf8(&refs).map_err(|_| SyncError::Git)?;
    let mut branch = None;
    let mut tip = None;
    for line in refs.lines() {
        if let Some(reference) = line
            .strip_prefix("ref: ")
            .and_then(|line| line.strip_suffix("\tHEAD"))
        {
            branch = Some(
                reference
                    .strip_prefix("refs/heads/")
                    .ok_or(SyncError::Git)?
                    .to_owned(),
            );
        } else if let Some(value) = line.strip_suffix("\tHEAD") {
            tip = Some(oid(value.as_bytes().to_vec())?);
        }
    }
    let branch = match (branch, &tip) {
        (Some(branch), _) => branch,
        (None, None) => "main".to_owned(),
        _ => return Err(SyncError::Git),
    };
    git.checked(
        None,
        &["check-ref-format", &format!("refs/heads/{branch}")],
        None,
        None,
        false,
    )?;
    if !state.repo.exists() {
        git.checked(
            None,
            &[
                OsString::from("init"),
                OsString::from("--bare"),
                OsString::from("--template="),
                OsString::from("--shared=0600"),
                state.repo.as_os_str().to_owned(),
            ],
            None,
            None,
            false,
        )?;
    }
    fs::set_permissions(&state.repo, fs::Permissions::from_mode(0o700))
        .map_err(|_| SyncError::State)?;
    let mut snapshot = Snapshot {
        branch,
        tip,
        bytes: Vec::new(),
        file_present: false,
        mode: "100644".to_owned(),
    };
    if snapshot.tip.is_none() {
        return Ok(snapshot);
    }
    git.checked(
        Some(&state.repo),
        &[
            "fetch",
            "--depth=1",
            "--no-tags",
            "--no-recurse-submodules",
            "--",
            remote.as_str(),
            &format!("+refs/heads/{}:{REMOTE_REF}", snapshot.branch),
        ],
        None,
        None,
        true,
    )?;
    let tip = oid(git.checked(
        Some(&state.repo),
        &["rev-parse", "--verify", &format!("{REMOTE_REF}^{{commit}}")],
        None,
        None,
        false,
    )?)?;
    let tree = git.checked(
        Some(&state.repo),
        &["ls-tree", "-z", &tip, "--", "user-dictionary.tsv"],
        None,
        None,
        false,
    )?;
    snapshot.tip = Some(tip);
    if tree.is_empty() {
        return Ok(snapshot);
    }
    let line = std::str::from_utf8(&tree).map_err(|_| SyncError::Git)?;
    let (metadata, path) = line
        .strip_suffix('\0')
        .and_then(|line| line.split_once('\t'))
        .ok_or(SyncError::Git)?;
    let fields: Vec<_> = metadata.split(' ').collect();
    if fields.len() != 3 || path != "user-dictionary.tsv" {
        return Err(SyncError::Git);
    }
    if !matches!(fields[0], "100644" | "100755") || fields[1] != "blob" {
        return Err(SyncError::RemoteNotFile);
    }
    let blob = oid(fields[2].as_bytes().to_vec())?;
    let size = git.checked(
        Some(&state.repo),
        &["cat-file", "-s", &blob],
        None,
        None,
        false,
    )?;
    let size: usize = std::str::from_utf8(&size)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .ok_or(SyncError::Git)?;
    if size > MAX_DICTIONARY_BYTES {
        return Err(SyncError::DictionaryTooLarge);
    }
    snapshot.bytes = git.checked(
        Some(&state.repo),
        &["cat-file", "blob", &blob],
        None,
        None,
        false,
    )?;
    if snapshot.bytes.len() != size {
        return Err(SyncError::Git);
    }
    snapshot.file_present = true;
    snapshot.mode = fields[0].to_owned();
    Ok(snapshot)
}

pub(crate) fn commit(
    git: &Git,
    state: &State,
    remote: &Snapshot,
    bytes: &[u8],
) -> Result<String, SyncError> {
    let blob = oid(git.checked(
        Some(&state.repo),
        &["hash-object", "-w", "--no-filters", "--stdin"],
        Some(bytes),
        None,
        false,
    )?)?;
    let index = state.repo.join("calliope-index");
    if index.exists() {
        fs::remove_file(&index).map_err(|_| SyncError::Git)?;
    }
    git.checked(
        Some(&state.repo),
        &["read-tree", remote.tip.as_deref().unwrap_or("--empty")],
        None,
        Some(&index),
        false,
    )?;
    git.checked(
        Some(&state.repo),
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("{},{blob},user-dictionary.tsv", remote.mode),
        ],
        None,
        Some(&index),
        false,
    )?;
    let tree = oid(git.checked(
        Some(&state.repo),
        &["write-tree"],
        None,
        Some(&index),
        false,
    )?)?;
    let mut args = vec!["commit-tree", &tree, "-m", "ユーザー辞書を更新"];
    if let Some(tip) = &remote.tip {
        args.extend(["-p", tip]);
    }
    oid(git.checked(Some(&state.repo), &args, None, None, false)?)
}

pub(crate) fn visibility(
    git: &Git,
    state: &State,
    remote: &RemoteUrl,
) -> Result<Visibility, SyncError> {
    let Some(url) = remote.verification_url() else {
        return Ok(Visibility::Unknown);
    };
    let home = state.repo.join("anonymous");
    if home.exists() {
        fs::remove_dir_all(&home).map_err(|_| SyncError::State)?;
    }
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&home)
        .map_err(|_| SyncError::State)?;
    match git
        .anonymous(home)
        .run(None, &["ls-remote", "--", &url], None, None, true)
    {
        Ok(output) => Ok(classify_visibility(output.status.success(), &output.stderr)),
        Err(_) => Ok(Visibility::Unknown),
    }
}

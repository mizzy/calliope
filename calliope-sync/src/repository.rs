use crate::git::{Git, Visibility, classify_visibility};
use crate::state::State;
use crate::{RemoteUrl, SyncError};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const MAX_DICTIONARY_BYTES: usize = 16 * 1024 * 1024;
const REMOTE_REF: &str = "refs/calliope/remote";

pub(crate) struct Connection {
    pub(crate) git: Git,
    pub(crate) name: String,
    pub(crate) push: RemoteUrl,
}

pub(crate) fn connect(
    git: &Git,
    state: &State,
    original: &RemoteUrl,
) -> Result<Connection, SyncError> {
    if !state.repo.exists() {
        ensure_repo(git, state, "sha1")?;
    }
    let names = git.checked(Some(&state.repo), &["remote"], None, None, false)?;
    let names = String::from_utf8(names).map_err(|_| SyncError::Git)?;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut name = "calliope".to_owned();
    while names.lines().any(|existing| existing == name) {
        name = format!(
            "calliope-sync-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
    }
    let git = git.with_config(&format!("remote.{name}.url"), original.as_str().as_ref());
    // get-urlは控えに定義のある名前だけを受け付ける。URLは保存しない。
    git.checked(
        Some(&state.repo),
        &[
            "config",
            "--local",
            &format!("remote.{name}.skipDefaultUpdate"),
            "true",
        ],
        None,
        None,
        false,
    )?;
    let address = |push| -> Result<RemoteUrl, SyncError> {
        let args = if push {
            vec!["remote", "get-url", "--push", &name]
        } else {
            vec!["remote", "get-url", &name]
        };
        let bytes = git.checked(Some(&state.repo), &args, None, None, false)?;
        let text = String::from_utf8(bytes).map_err(|_| SyncError::InvalidRemote)?;
        RemoteUrl::new(text.strip_suffix('\n').unwrap_or(&text))
    };
    let addresses = (|| Ok::<_, SyncError>((address(false)?, address(true)?)))();
    let cleanup = git.checked(
        Some(&state.repo),
        &[
            "config",
            "--local",
            "--remove-section",
            &format!("remote.{name}"),
        ],
        None,
        None,
        false,
    );
    let (fetch, push) = addresses?;
    cleanup?;
    if !fetch.same_repository(&push) {
        return Err(SyncError::RemoteMismatch);
    }
    Ok(Connection { git, name, push })
}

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

pub(crate) fn fetch(git: &Git, state: &State, remote: &str) -> Result<Snapshot, SyncError> {
    let refs = git.checked(
        None,
        &[
            "ls-remote",
            "--symref",
            "--",
            remote,
            "HEAD",
            "refs/heads/*",
        ],
        None,
        None,
        true,
    )?;
    let refs = std::str::from_utf8(&refs).map_err(|_| SyncError::Git)?;
    let mut branch = None;
    let mut tip = None;
    let mut heads = BTreeMap::new();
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
        } else if let Some((value, reference)) = line.split_once('\t')
            && let Some(branch) = reference.strip_prefix("refs/heads/")
        {
            heads.insert(branch.to_owned(), oid(value.as_bytes().to_vec())?);
        }
    }
    let (branch, tip) = match (branch, tip) {
        (Some(branch), Some(tip)) => (branch, Some(tip)),
        (_, None) => match heads.remove("main") {
            Some(tip) => ("main".to_owned(), Some(tip)),
            None if heads.is_empty() => ("main".to_owned(), None),
            None => return Err(SyncError::DefaultBranchUnknown),
        },
        _ => return Err(SyncError::DefaultBranchUnknown),
    };
    git.checked(
        None,
        &["check-ref-format", &format!("refs/heads/{branch}")],
        None,
        None,
        false,
    )?;
    ensure_repo(
        git,
        state,
        if tip.as_ref().is_some_and(|tip| tip.len() == 64) {
            "sha256"
        } else {
            "sha1"
        },
    )?;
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
            remote,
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

pub(crate) fn ensure_repo(git: &Git, state: &State, format: &str) -> Result<(), SyncError> {
    if state.repo.exists() {
        let current = git.checked(
            Some(&state.repo),
            &["rev-parse", "--show-object-format"],
            None,
            None,
            false,
        )?;
        if current.strip_suffix(b"\n").unwrap_or(&current) == format.as_bytes() {
            return Ok(());
        }
        state.discard_repo();
    }
    git.checked(
        None,
        &[
            OsString::from("init"),
            OsString::from("--bare"),
            OsString::from("--template="),
            OsString::from("--shared=0600"),
            OsString::from(format!("--object-format={format}")),
            state.repo.as_os_str().to_owned(),
        ],
        None,
        None,
        false,
    )?;
    fs::set_permissions(&state.repo, fs::Permissions::from_mode(0o700))
        .map_err(|_| SyncError::State)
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
    let proxy = git.run(
        None,
        &["config", "--get-urlmatch", "http.proxy", &url],
        None,
        None,
        false,
    )?;
    let mut anonymous = git.anonymous(home);
    if proxy.status.success() {
        use std::os::unix::ffi::OsStringExt;
        let value = OsString::from_vec(
            proxy
                .stdout
                .strip_suffix(b"\n")
                .unwrap_or(&proxy.stdout)
                .to_vec(),
        );
        anonymous = anonymous.with_config("http.proxy", &value);
    } else if proxy.status.code() != Some(1) {
        return Err(crate::git::classify_failure(&proxy.stderr));
    }
    match anonymous.run(None, &["ls-remote", "--", &url], None, None, true) {
        Ok(output) => Ok(classify_visibility(output.status.success(), &output.stderr)),
        Err(SyncError::Timeout | SyncError::Connection) => Ok(Visibility::Connection),
        Err(_) => Ok(Visibility::Unknown),
    }
}

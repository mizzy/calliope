//! gitの控えを使ったユーザー辞書の同期。
//! 強制終了してもファイルとリモートを壊さず、次の同期で収束する。
//! 取り込みや送信の確定前の終了や応答の喪失では、次回までの削除・再登録や、失敗中の別のMacでの削除が戻りうる。

mod git;
mod remote;
mod repository;
mod state;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

pub use remote::RemoteUrl;
pub use state::discard_bases;

use std::cell::Cell;
use std::fmt;
use std::path::PathBuf;

pub struct SyncConfig {
    /// 同期先の元のアドレス。
    pub remote: RemoteUrl,
    /// 確認できない場合に送信を認めるアドレス。remoteに渡した文字列との完全一致で比べる。
    pub approved_remote: Option<String>,
    /// 同期の控えを置く親ディレクトリ。
    pub cache_parent: PathBuf,
    /// 控えの名前だけに使い、辞書の読み書きには使わない。
    /// 同じファイルには常に同じ書き方を渡す。違うと別の控えになり、消した語が戻りうる。
    pub dictionary_path: PathBuf,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SyncReport {
    pub imported: bool,
    pub sent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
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
    Dictionary(String),
    State,
    ConcurrentUpdates,
    Git(&'static str),
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::GitNotFound => "gitが見つかりません。ターミナルで「xcode-select --install」を実行してください。",
            Self::InvalidRemote => "同期先のアドレスの書き方が正しくありません。使える書き方は、READMEの「別のMacと合わせる」にあります。",
            Self::Authentication => "同期先に認証できません。ターミナルで「git ls-remote」が通るか確かめてください。",
            Self::Connection => "同期先につながりません。",
            Self::RepositoryUnavailable => "同期先のリポジトリが見つからないか、見る権限がありません。アドレスと権限を確かめてください。",
            Self::RemoteMismatch => "gitの設定（insteadOf、pushInsteadOf）で、取り込む先と送る先が違います。",
            Self::RemoteRewrite => "gitの設定（insteadOf）で書き換わった同期先を使えません。",
            Self::Busy => "前の同期がまだ終わっていません。",
            Self::PushRejected => "同期先に断られました。メールアドレスの公開設定か、ブランチの保護を確かめてください。",
            Self::PushPermissionDenied => "同期先に書き込めません。書き込む権限があるか確かめてください。",
            Self::Timeout => "同期の処理が時間切れになりました。",
            Self::PublicRepository => {
                "公開のリポジトリなので、送っていません。リポジトリを非公開にしてください。"
            }
            Self::PrivacyUnknown => {
                "公開かどうか確かめられなかったので、送っていません。"
            }
            Self::PrivacyUnknownApprovable => {
                "公開かどうか確かめられないので、送っていません。送ってよければ、設定UserDictionarySyncApprovedRemoteで認めてください。"
            }
            Self::IdentityMissing => "gitの名前とメールアドレス（user.name、user.email）を設定してください。",
            Self::RemoteNotFile => "同期先の辞書がふつうのファイルではありません。",
            Self::DefaultBranchUnknown => "同期先の既定のブランチがわかりません。",
            Self::DictionaryTooLarge => "同期する辞書が大きすぎます。",
            Self::Dictionary(message) => message,
            Self::State => "同期の控えを読み書きできません。",
            Self::ConcurrentUpdates => "ほかのMacの更新が続いたため同期できませんでした。",
            Self::Git(command) => return write!(f, "gitの処理に失敗しました（{command}）。"),
        })
    }
}

impl std::error::Error for SyncError {}

impl SyncError {
    pub(crate) fn for_command(self, command: &'static str) -> Self {
        match self {
            Self::Git(_) => Self::Git(command),
            other => other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    AfterStore,
    AfterBase,
    BeforePush,
    AfterPush,
}

/// Missingはリモートから復元する。同期済みのPresentの空の内容は全Macへ削除として伝える。
#[derive(Clone, Copy)]
pub enum LocalDictionary<'a> {
    Missing,
    Present(&'a [u8]),
    /// ファイルの消失後は、いまの内容を保って和集合で合わせる。
    Recreated(&'a [u8]),
}

/// ロック中の内容から、書き換える内容を返す。
pub type DictionaryUpdate<'a> = dyn FnMut(LocalDictionary<'_>) -> Option<Vec<u8>> + 'a;

/// 辞書の確定後、ロックを放す前に基準を保存する。
pub type DictionaryCommit<'a> = dyn FnMut() -> Result<(), String> + 'a;

/// storeはロック中に更新関数のSomeだけを書き込み、確定後にcommitを1回呼ぶ。
/// storeのエラー文はそのまま返すため、語やアドレスを含めない責任は呼び出し側にある。
pub fn sync(
    config: &SyncConfig,
    mut store: impl FnMut(&mut DictionaryUpdate<'_>, &mut DictionaryCommit<'_>) -> Result<(), String>,
) -> Result<SyncReport, SyncError> {
    sync_with(config, &mut store, &git::Git::user()?, &mut |_| Ok(()))
}

#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn sync_with_test_git(
    config: &SyncConfig,
    mut store: impl FnMut(&mut DictionaryUpdate<'_>, &mut DictionaryCommit<'_>) -> Result<(), String>,
    executable: PathBuf,
    home: PathBuf,
) -> Result<SyncReport, SyncError> {
    let mut git = git::Git::isolated(home)?;
    git.executable = executable;
    sync_with(config, &mut store, &git, &mut |_| Ok(()))
}

fn sync_with(
    config: &SyncConfig,
    store: &mut impl FnMut(&mut DictionaryUpdate<'_>, &mut DictionaryCommit<'_>) -> Result<(), String>,
    git: &git::Git,
    checkpoint: &mut impl FnMut(Phase) -> Result<(), SyncError>,
) -> Result<SyncReport, SyncError> {
    let fetch_address = repository::resolve_fetch(git, &config.remote)?;
    let state = state::State::open(config, &fetch_address)?;
    let result = (|| {
        let connection = repository::connect(git, &state, &config.remote, &fetch_address)?;
        let git = &connection.git;
        let mut report = SyncReport::default();
        let mut pushes = 0;
        let mut successful_push = false;
        loop {
            let remote = repository::fetch(git, &state, &connection.name)?;
            let base = state.base()?;
            let remote_needs_union = needs_union(&remote.bytes);
            let mut outgoing = None;
            let mut imported = false;
            let called = Cell::new(false);
            let mut committed = None;
            let stored = store(
                &mut |local| {
                    called.set(true);
                    let (local, missing) = match local {
                        LocalDictionary::Missing => (b"".as_slice(), true),
                        LocalDictionary::Present(bytes) => (bytes, false),
                        LocalDictionary::Recreated(bytes) => (bytes, true),
                    };
                    let base = if remote.file_present
                        && !missing
                        && !remote_needs_union
                        && !needs_union(local)
                    {
                        base.as_deref()
                    } else {
                        None
                    };
                    let result = calliope_dict::user_dict_merge::merge(base, local, &remote.bytes);
                    imported = result.local.is_some();
                    outgoing = result.remote;
                    result.local
                },
                &mut || {
                    let result = if !called.get() {
                        Err(SyncError::Dictionary(
                            "辞書の内容を受け取れませんでした。".to_owned(),
                        ))
                    } else if committed.is_some() {
                        Err(SyncError::Dictionary(
                            "辞書の確定が繰り返されました。".to_owned(),
                        ))
                    } else {
                        (|| {
                            checkpoint(Phase::AfterStore)?;
                            // 手元だけの語を、送信失敗後に同期先の削除と誤認しないよう、取り込んだ内容を基準にする。
                            state.write_base(&remote.bytes)
                        })()
                    };
                    committed = Some(result.clone());
                    result.map_err(|error| error.to_string())
                },
            );
            if let Some(Err(error)) = &committed {
                return Err(error.clone());
            }
            stored.map_err(SyncError::Dictionary)?;
            if !called.get() {
                return Err(SyncError::Dictionary(
                    "辞書の内容を受け取れませんでした。".to_owned(),
                ));
            }
            if committed.is_none() {
                return Err(SyncError::Dictionary(
                    "辞書の確定を受け取れませんでした。".to_owned(),
                ));
            }
            report.imported |= imported;
            checkpoint(Phase::AfterBase)?;
            let Some(outgoing) = outgoing else {
                report.sent = successful_push;
                return Ok(report);
            };
            if pushes == 3 {
                return Err(SyncError::ConcurrentUpdates);
            }
            if outgoing.len() > repository::MAX_DICTIONARY_BYTES {
                return Err(SyncError::DictionaryTooLarge);
            }
            let visibility = repository::visibility(git, &state, &connection.push)?;
            allow_sending(visibility, config, &connection.push)?;
            let commit = repository::commit(git, &state, &remote, &outgoing)?;
            checkpoint(Phase::BeforePush)?;
            let pushed = git.run(
                Some(&state.repo),
                &[
                    "push",
                    "--porcelain",
                    "--no-verify",
                    "--recurse-submodules=no",
                    "--no-signed",
                    "--no-follow-tags",
                    "--",
                    &connection.name,
                    &format!("{commit}:refs/heads/{}", remote.branch),
                ],
                None,
                None,
                true,
            )?;
            pushes += 1;
            if !pushed.status.success() {
                let error = git::push_failure(&pushed.stdout, &pushed.stderr);
                if error == SyncError::ConcurrentUpdates {
                    if pushes == 3 && !successful_push {
                        return Err(SyncError::ConcurrentUpdates);
                    }
                    continue;
                }
                return Err(error);
            }
            // 届いたことを次の取り込みで確かめる。未到達で基準を進めると手元の語が消える。
            successful_push = true;
            checkpoint(Phase::AfterPush)?;
        }
    })();
    if matches!(result, Err(SyncError::Git(_) | SyncError::Timeout)) {
        state.discard_repo();
    }
    result
}

fn has_words(bytes: &[u8]) -> bool {
    calliope_dict::user_dict::UserDictionary::read(bytes)
        .entries()
        .next()
        .is_some()
}

// 文字コードの違いなどによる読めない内容を、全削除とみなさない。
// 空行と#の行だけは、全削除後に残るふつうの形なので除く。
fn needs_union(bytes: &[u8]) -> bool {
    !has_words(bytes)
        && bytes
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(bytes)
            .split(|&byte| byte == b'\n')
            .any(|line| {
                !line.starts_with(b"#")
                    && std::str::from_utf8(line).map_or(true, |text| !text.trim().is_empty())
            })
}

fn allow_sending(
    visibility: git::Visibility,
    config: &SyncConfig,
    effective: &RemoteUrl,
) -> Result<(), SyncError> {
    match visibility {
        git::Visibility::Public => Err(SyncError::PublicRepository),
        git::Visibility::Private => Ok(()),
        git::Visibility::Connection => Err(SyncError::Connection),
        // 既知のホストは必ず確認できるため、判断できないときは承認があっても送らない。
        git::Visibility::Unknown
            if !effective.known_host()
                && (effective.same_repository(&config.remote)
                    || effective.verification_url().is_none()) =>
        {
            if config.approved_remote.as_deref() == Some(config.remote.as_str()) {
                Ok(())
            } else {
                Err(SyncError::PrivacyUnknownApprovable)
            }
        }
        git::Visibility::Unknown => Err(SyncError::PrivacyUnknown),
    }
}

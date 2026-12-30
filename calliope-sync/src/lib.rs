//! gitの控えを使ったユーザー辞書の同期。
//! 強制終了してもファイルとリモートを壊さず、次の同期で収束する。
//! store成功〜base確定やpush成功〜base確定の間の終了、または送信の応答を受け取れなかった場合、次回までの削除や再登録が取り消されうる。

mod git;
mod remote;
mod repository;
mod state;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

pub use remote::RemoteUrl;

use std::fmt;
use std::path::PathBuf;

pub struct SyncConfig {
    pub remote: RemoteUrl,
    pub approved_remote: Option<String>,
    pub cache_parent: PathBuf,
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
    Timeout,
    PublicRepository,
    PrivacyUnknown,
    IdentityMissing,
    RemoteNotFile,
    DefaultBranchUnknown,
    RemoteUnreadable,
    LocalUnreadable,
    DictionaryTooLarge,
    Dictionary(String),
    State,
    ConcurrentUpdates,
    Git,
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::GitNotFound => "gitが見つかりません。",
            Self::InvalidRemote => "同期先のアドレスが正しくありません。",
            Self::Authentication => "同期先に認証できません。",
            Self::Connection => "同期先につながりません。",
            Self::RepositoryUnavailable => "リポジトリが見つからないか、見る権限がありません。",
            Self::RemoteMismatch => "gitの設定で、取り込む先と送る先が違います。",
            Self::Timeout => "同期の処理が時間切れになりました。",
            Self::PublicRepository => {
                "公開のリポジトリなので送信しませんでした。辞書の取り込みは済んでいます。"
            }
            Self::PrivacyUnknown => {
                "公開かどうか確かめられず送信しませんでした。辞書の取り込みは済んでいます。"
            }
            Self::IdentityMissing => "gitの名前とメールアドレスを設定してください。",
            Self::RemoteNotFile => "リモートの辞書がふつうのファイルではありません。",
            Self::DefaultBranchUnknown => "リモートの既定のブランチがわかりません。",
            Self::RemoteUnreadable => "リモートの辞書に、読める語がありません。",
            Self::LocalUnreadable => "辞書のファイルに、読める語がありません。",
            Self::DictionaryTooLarge => "同期する辞書が大きすぎます。",
            Self::Dictionary(message) => message,
            Self::State => "同期の控えを読み書きできません。",
            Self::ConcurrentUpdates => "ほかのMacの更新が続いたため同期できませんでした。",
            Self::Git => "gitの処理に失敗しました。",
        })
    }
}

impl std::error::Error for SyncError {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    AfterStore,
    AfterBase,
    BeforePush,
    AfterPush,
}

/// ロック中の内容から、書き換える内容を返す。
pub type DictionaryUpdate<'a> = dyn FnMut(Option<&[u8]>) -> Option<Vec<u8>> + 'a;

/// storeは辞書をロックして更新関数を呼び、Someだけを書き込む。
/// storeのエラー文はそのまま返すため、語やアドレスを含めない責任は呼び出し側にある。
pub fn sync(
    config: &SyncConfig,
    mut store: impl FnMut(&mut DictionaryUpdate<'_>) -> Result<(), String>,
) -> Result<SyncReport, SyncError> {
    sync_with(config, &mut store, &git::Git::user()?, &mut |_| Ok(()))
}

fn sync_with(
    config: &SyncConfig,
    store: &mut impl FnMut(&mut DictionaryUpdate<'_>) -> Result<(), String>,
    git: &git::Git,
    checkpoint: &mut impl FnMut(Phase) -> Result<(), SyncError>,
) -> Result<SyncReport, SyncError> {
    let state = state::State::open(config)?;
    let result = (|| {
        let connection = repository::connect(git, &state, &config.remote)?;
        let git = &connection.git;
        let mut report = SyncReport::default();
        let mut pushes = 0;
        let mut successful_push = false;
        loop {
            let remote = repository::fetch(git, &state, &connection.name)?;
            let base = state.base()?;
            let base_has_words = base.as_deref().is_some_and(has_words);
            if base_has_words && is_unreadable(&remote.bytes) {
                return Err(SyncError::RemoteUnreadable);
            }
            let mut outgoing = None;
            let mut imported = false;
            let mut called = false;
            let mut local_unreadable = false;
            store(&mut |local| {
                called = true;
                local_unreadable = base_has_words && local.is_some_and(is_unreadable);
                if local_unreadable {
                    outgoing = None;
                    imported = false;
                    return None;
                }
                let base = if remote.file_present && local.is_some() {
                    base.as_deref()
                } else {
                    None
                };
                let result = calliope_dict::user_dict_merge::merge(
                    base,
                    local.unwrap_or_default(),
                    &remote.bytes,
                );
                imported = result.local.is_some();
                outgoing = result.remote;
                result.local
            })
            .map_err(SyncError::Dictionary)?;
            if !called {
                return Err(SyncError::Dictionary(
                    "辞書の内容を受け取れませんでした。".to_owned(),
                ));
            }
            if local_unreadable {
                return Err(SyncError::LocalUnreadable);
            }
            report.imported |= imported;
            checkpoint(Phase::AfterStore)?;
            state.write_base(&remote.bytes)?;
            checkpoint(Phase::AfterBase)?;
            let Some(outgoing) = outgoing else {
                report.sent = successful_push;
                return Ok(report);
            };
            if pushes == 3 {
                return Err(if successful_push {
                    SyncError::Git
                } else {
                    SyncError::ConcurrentUpdates
                });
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
                if git::rejected(&pushed.stdout) || git::rejected(&pushed.stderr) {
                    if pushes == 3 && !successful_push {
                        return Err(SyncError::ConcurrentUpdates);
                    }
                    continue;
                }
                return Err(git::classify_failure(&pushed.stderr));
            }
            successful_push = true;
            checkpoint(Phase::AfterPush)?;
        }
    })();
    if matches!(result, Err(SyncError::Git | SyncError::Timeout)) {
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

fn is_unreadable(bytes: &[u8]) -> bool {
    !bytes
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(bytes)
        .is_empty()
        && !has_words(bytes)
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
        git::Visibility::Unknown
            if !effective.known_host()
                && config.approved_remote.as_deref() == Some(config.remote.as_str())
                && (effective.same_repository(&config.remote)
                    || effective.verification_url().is_none()) =>
        {
            Ok(())
        }
        git::Visibility::Unknown => Err(SyncError::PrivacyUnknown),
    }
}

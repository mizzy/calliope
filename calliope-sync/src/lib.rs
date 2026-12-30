//! gitの控えを使ったユーザー辞書の同期。
//! 強制終了してもファイルとリモートを壊さず、次の同期で収束する。
//! store成功〜base確定やpush成功〜base確定の間に終了すると、次回までの削除や再登録が取り消されうる。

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
    Timeout,
    PublicRepository,
    PrivacyUnknown,
    IdentityMissing,
    RemoteNotFile,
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
            Self::Timeout => "同期の処理が時間切れになりました。",
            Self::PublicRepository => {
                "公開のリポジトリなので送信しませんでした。辞書の取り込みは済んでいます。"
            }
            Self::PrivacyUnknown => {
                "公開かどうか確かめられず送信しませんでした。辞書の取り込みは済んでいます。"
            }
            Self::IdentityMissing => "gitの名前とメールアドレスを設定してください。",
            Self::RemoteNotFile => "リモートの辞書がふつうのファイルではありません。",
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
        let mut report = SyncReport::default();
        for _ in 0..3 {
            let remote = repository::fetch(git, &state, &config.remote)?;
            let base = state.base()?;
            let mut outgoing = None;
            let mut imported = false;
            let mut called = false;
            store(&mut |local| {
                called = true;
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
            report.imported |= imported;
            checkpoint(Phase::AfterStore)?;
            state.write_base(&remote.bytes)?;
            checkpoint(Phase::AfterBase)?;
            let Some(outgoing) = outgoing else {
                return Ok(report);
            };
            if outgoing.len() > repository::MAX_DICTIONARY_BYTES {
                return Err(SyncError::DictionaryTooLarge);
            }
            let visibility = repository::visibility(git, &state, &config.remote)?;
            allow_sending(visibility, config)?;
            let commit = repository::commit(git, &state, &remote, &outgoing)?;
            checkpoint(Phase::BeforePush)?;
            let pushed = git.run(
                Some(&state.repo),
                &[
                    "push",
                    "--porcelain",
                    "--no-verify",
                    "--",
                    config.remote.as_str(),
                    &format!("{commit}:refs/heads/{}", remote.branch),
                ],
                None,
                None,
                true,
            )?;
            if !pushed.status.success() {
                if git::rejected(&pushed.stdout) || git::rejected(&pushed.stderr) {
                    continue;
                }
                return Err(git::classify_failure(&pushed.stderr));
            }
            checkpoint(Phase::AfterPush)?;
            state.write_base(&outgoing)?;
            report.sent = true;
            return Ok(report);
        }
        Err(SyncError::ConcurrentUpdates)
    })();
    if matches!(result, Err(SyncError::Git | SyncError::Timeout)) {
        state.discard_repo();
    }
    result
}

fn allow_sending(visibility: git::Visibility, config: &SyncConfig) -> Result<(), SyncError> {
    match visibility {
        git::Visibility::Public => Err(SyncError::PublicRepository),
        git::Visibility::Private => Ok(()),
        git::Visibility::Unknown
            if config.approved_remote.as_deref() == Some(config.remote.as_str()) =>
        {
            Ok(())
        }
        git::Visibility::Unknown => Err(SyncError::PrivacyUnknown),
    }
}

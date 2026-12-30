use crate::server_event::ServerEvent;
use crate::user_dictionary::{Stability, UserDictionaryFile};
use calliope_sync::{RemoteUrl, SyncConfig, SyncError};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

pub(super) fn cache_parent(arguments: &[OsString]) -> Option<PathBuf> {
    arguments
        .chunks_exact(2)
        .find(|pair| pair[0] == "--sync-state" && !pair[1].is_empty())
        .map(|pair| PathBuf::from(&pair[1]))
}

pub(super) fn configuration(
    arguments: Vec<OsString>,
    dictionary_path: Option<PathBuf>,
) -> Option<Result<SyncConfig, SyncError>> {
    if !arguments
        .iter()
        .step_by(2)
        .any(|flag| flag == "--sync-remote")
    {
        return None;
    }
    Some((|| {
        let mut remote = None;
        let mut cache_parent = None;
        let mut approved_remote = None;
        let mut arguments = arguments.into_iter();
        while let Some(flag) = arguments.next() {
            let value = arguments.next().ok_or(SyncError::InvalidRemote)?;
            match flag.to_str() {
                Some("--sync-remote") if remote.is_none() => {
                    remote = Some(RemoteUrl::new(
                        value.into_string().map_err(|_| SyncError::InvalidRemote)?,
                    )?);
                }
                Some("--sync-state") if cache_parent.is_none() && !value.is_empty() => {
                    cache_parent = Some(PathBuf::from(value))
                }
                Some("--sync-approved") if approved_remote.is_none() => {
                    approved_remote =
                        Some(value.into_string().map_err(|_| SyncError::InvalidRemote)?);
                }
                _ => return Err(SyncError::InvalidRemote),
            }
        }
        Ok(SyncConfig {
            remote: remote.ok_or(SyncError::InvalidRemote)?,
            approved_remote,
            cache_parent: cache_parent.ok_or(SyncError::State)?,
            dictionary_path: dictionary_path.ok_or_else(|| {
                SyncError::Dictionary("ユーザー辞書の保存先が設定されていません。".to_owned())
            })?,
        })
    })())
}

#[derive(Clone, Copy)]
pub(super) struct Timing {
    pub(super) debounce: Duration,
    pub(super) interval: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            debounce: Duration::from_secs(5),
            interval: Duration::from_secs(600),
        }
    }
}

struct Schedule {
    periodic: Instant,
    changed: Option<Instant>,
    debounce: Duration,
}

impl Schedule {
    fn new(now: Instant, timing: Timing) -> Self {
        Self {
            periodic: now + timing.interval,
            changed: None,
            debounce: timing.debounce,
        }
    }

    fn changed(&mut self, at: Instant) {
        self.changed = Some(at + self.debounce);
    }

    fn deadline(&self) -> Instant {
        self.changed
            .map_or(self.periodic, |changed| changed.min(self.periodic))
    }
}

#[derive(Default)]
struct Status {
    running: bool,
    last: Option<(u64, Option<String>)>,
}

pub(super) struct SyncWorker {
    changes: mpsc::Sender<Instant>,
    status: Arc<Mutex<Status>>,
}

impl SyncWorker {
    pub(super) fn start(
        config: Result<SyncConfig, SyncError>,
        file: Arc<Mutex<UserDictionaryFile>>,
    ) -> Self {
        Self::spawn(
            Timing::default(),
            move || {
                let config = config.as_ref().map_err(Clone::clone)?;
                calliope_sync::sync(config, |update, commit| {
                    UserDictionaryFile::sync_store(&file, update, commit, Stability::default())
                })
                .map(|_| ())
            },
            ServerEvent::write,
        )
        .0
    }

    fn spawn(
        timing: Timing,
        mut sync: impl FnMut() -> Result<(), SyncError> + Send + 'static,
        mut log: impl FnMut(ServerEvent) + Send + 'static,
    ) -> (Self, JoinHandle<()>) {
        let (changes, receiver) = mpsc::channel::<Instant>();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = status.clone();
        let thread = thread::spawn(move || {
            loop {
                shared.lock().unwrap().running = true;
                let failure = sync().err();
                let error = failure.as_ref().map(ToString::to_string);
                let changed = {
                    let status = shared.lock().unwrap();
                    error.is_some()
                        && status.last.as_ref().and_then(|(_, error)| error.as_ref())
                            != error.as_ref()
                };
                if changed {
                    log(ServerEvent::SyncFailed(failure.as_ref().unwrap().into()));
                }
                {
                    let mut status = shared.lock().unwrap();
                    let at = SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    status.last = Some((at, error));
                    status.running = false;
                }
                let mut schedule = Schedule::new(Instant::now(), timing);
                loop {
                    match receiver.recv_timeout(
                        schedule
                            .deadline()
                            .saturating_duration_since(Instant::now()),
                    ) {
                        Ok(at) => schedule.changed(at),
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        });
        (Self { changes, status }, thread)
    }

    pub(super) fn changed(&self) {
        let _ = self.changes.send(Instant::now());
    }

    pub(super) fn status(&self) -> Value {
        let status = self.status.lock().unwrap();
        let last = status
            .last
            .as_ref()
            .map(|(at, error)| json!({"at":at,"error":error}));
        json!({"running":status.running,"last":last})
    }
}

#[cfg(test)]
#[path = "sync_worker_tests.rs"]
mod tests;

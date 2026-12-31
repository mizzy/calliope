use crate::server_event::ServerEvent;
use pyxis::model::Model;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const SCORE_TIMEOUT: Duration = Duration::from_millis(400);

pub(super) trait Scorer {
    fn score(
        &mut self,
        prompt: &ZenzPrompt,
        candidates: &[ZenzCandidate],
    ) -> Result<Vec<f64>, ScoreError>;
}

pub(super) struct ZenzScorer {
    model: Arc<Model>,
}

impl ZenzScorer {
    pub(super) fn load(path: &Path) -> Result<Self, LoadError> {
        let model =
            Model::load(path, None, true).map_err(|error| LoadError::Failed(error.kind()))?;
        // CPUでは1回に約0.8秒かかり、毎回時間切れになって計算が無駄になるため、採点しない。
        if !model.uses_metal() {
            return Err(LoadError::MetalUnavailable);
        }
        let model = Arc::new(model);
        // 最初のGPU実行の追加時間を、最初の変換に持ち越さない。
        warm_up(|prompt, candidates| model.prompt(prompt)?.score(candidates))?;
        Ok(Self { model })
    }
}

fn warm_up(score: impl FnOnce(&str, &[&str]) -> io::Result<Vec<f64>>) -> Result<(), LoadError> {
    score(ZenzPrompt::new("", "ア").as_str(), &["あ"])
        .map(|_| ())
        .map_err(|error| LoadError::Failed(error.kind()))
}

impl Scorer for ZenzScorer {
    fn score(
        &mut self,
        prompt: &ZenzPrompt,
        candidates: &[ZenzCandidate],
    ) -> Result<Vec<f64>, ScoreError> {
        let candidates: Vec<_> = candidates.iter().map(ZenzCandidate::as_str).collect();
        let mut prompt = self
            .model
            .prompt(prompt.as_str())
            .map_err(|error| ScoreError::Failed(error.kind()))?;
        prompt
            .score(&candidates)
            .map_err(|error| ScoreError::Failed(error.kind()))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum LoadError {
    Failed(io::ErrorKind),
    MetalUnavailable,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ScoreError {
    Failed(io::ErrorKind),
    CountMismatch,
    NonFinite,
    WorkerStopped,
}

pub(super) struct ZenzPrompt(String);

impl ZenzPrompt {
    fn new(context: &str, reading: &str) -> Self {
        let context: String = sanitize(context)
            .chars()
            .rev()
            .take(40)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let reading: String = sanitize(reading)
            .chars()
            .map(|c| match c {
                '\u{3041}'..='\u{3096}' | 'ゝ' | 'ゞ' => {
                    char::from_u32(u32::from(c) + 0x60).expect("対応するカタカナがある")
                }
                _ => c,
            })
            .collect();
        let context = if context.is_empty() {
            String::new()
        } else {
            format!("\u{ee02}{context}")
        };
        Self(format!("{context}\u{ee00}{reading}\u{ee01}"))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

pub(super) struct ZenzCandidate(String);

impl ZenzCandidate {
    fn new(candidate: &str) -> Self {
        Self(sanitize(candidate))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

fn sanitize(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\u{ee00}'..='\u{ee08}'))
        .map(|c| if c == ' ' { '\u{3000}' } else { c })
        .collect()
}

struct Job {
    prompt: ZenzPrompt,
    candidates: Vec<ZenzCandidate>,
    reply: mpsc::Sender<Result<Vec<f64>, ScoreError>>,
}

pub(super) struct Reranker {
    jobs: mpsc::Sender<Job>,
    idle: Arc<AtomicBool>,
    timeout: Duration,
    score_failure_logged: Mutex<bool>,
    record: Arc<dyn Fn(ServerEvent) + Send + Sync>,
}

impl Reranker {
    pub(super) fn start<S: Scorer + 'static>(
        load: impl FnOnce() -> Result<S, LoadError> + Send + 'static,
    ) -> Self {
        Self::start_with(load, SCORE_TIMEOUT, ServerEvent::write)
    }

    fn start_with<S: Scorer + 'static>(
        load: impl FnOnce() -> Result<S, LoadError> + Send + 'static,
        timeout: Duration,
        record: impl Fn(ServerEvent) + Send + Sync + 'static,
    ) -> Self {
        let (jobs, receiver) = mpsc::channel::<Job>();
        let idle = Arc::new(AtomicBool::new(false));
        let worker_idle = idle.clone();
        let record = Arc::new(record);
        let worker_record = record.clone();
        // 採点器はこのスレッドで作り、GPUの状態を別スレッドへ渡さない。
        // 終了時も読み込みや採点を待たず、joinしない。
        std::thread::spawn(move || {
            let mut scorer = match load() {
                Ok(scorer) => scorer,
                Err(LoadError::Failed(io::ErrorKind::NotFound)) => {
                    worker_record(ServerEvent::RerankerModelMissing);
                    return;
                }
                Err(reason) => {
                    worker_record(ServerEvent::RerankerLoadFailed(reason));
                    return;
                }
            };
            worker_idle.store(true, Ordering::Release);
            worker_record(ServerEvent::RerankerLoaded);
            for job in receiver {
                let scores = scorer.score(&job.prompt, &job.candidates);
                worker_idle.store(true, Ordering::Release);
                let _ = job.reply.send(scores);
            }
        });
        Self {
            jobs,
            idle,
            timeout,
            score_failure_logged: Mutex::new(false),
            record,
        }
    }

    #[cfg(test)]
    pub(super) fn choose(
        &self,
        context: &str,
        reading: &str,
        candidates: &[&str],
    ) -> Option<usize> {
        let scores = self.score(context, reading, candidates)?;
        let mut best = None;
        for (index, score) in scores.iter().enumerate() {
            if best.is_none_or(|previous| score > &scores[previous]) {
                best = Some(index);
            }
        }
        best
    }

    pub(super) fn score(
        &self,
        context: &str,
        reading: &str,
        candidates: &[&str],
    ) -> Option<Vec<f64>> {
        // 読み込み中・採点中・停止後には仕事を積まず、辞書の順へ戻す。
        if self
            .idle
            .compare_exchange(true, false, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return None;
        }
        let deadline = Instant::now() + self.timeout;
        // 期限後の応答が次の要求へ混ざらないよう、要求ごとに応答の口を作る。
        let (reply, response) = mpsc::channel();
        let job = Job {
            prompt: ZenzPrompt::new(context, reading),
            candidates: candidates
                .iter()
                .map(|candidate| ZenzCandidate::new(candidate))
                .collect(),
            reply,
        };
        let scores = if self.jobs.send(job).is_err() {
            Err(ScoreError::WorkerStopped)
        } else {
            let result = response.recv_timeout(deadline.saturating_duration_since(Instant::now()));
            if Instant::now() >= deadline || matches!(result, Err(mpsc::RecvTimeoutError::Timeout))
            {
                (self.record)(ServerEvent::RerankerTimeout);
                return None;
            }
            match result {
                Ok(scores) => scores,
                Err(_) => Err(ScoreError::WorkerStopped),
            }
        };
        let choice = scores.and_then(|scores| {
            if scores.len() != candidates.len() {
                return Err(ScoreError::CountMismatch);
            }
            if scores.iter().any(|score| !score.is_finite()) {
                return Err(ScoreError::NonFinite);
            }
            Ok(scores)
        });
        match choice {
            Ok(choice) => {
                *self.score_failure_logged.lock().unwrap() = false;
                Some(choice)
            }
            Err(reason) => {
                let mut logged = self.score_failure_logged.lock().unwrap();
                if !*logged {
                    (self.record)(ServerEvent::RerankerScoreFailed(reason));
                }
                *logged = true;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::rc::Rc;
    use std::sync::mpsc;

    const WAIT: Duration = Duration::from_secs(5);

    struct Stub<F>(F);

    impl<F> Scorer for Stub<F>
    where
        F: FnMut(&ZenzPrompt, &[ZenzCandidate]) -> Result<Vec<f64>, ScoreError>,
    {
        fn score(
            &mut self,
            prompt: &ZenzPrompt,
            candidates: &[ZenzCandidate],
        ) -> Result<Vec<f64>, ScoreError> {
            (self.0)(prompt, candidates)
        }
    }

    fn fixture<S: Scorer + 'static>(
        load: impl FnOnce() -> Result<S, LoadError> + Send + 'static,
        timeout: Duration,
    ) -> (Reranker, mpsc::Receiver<ServerEvent>) {
        let (events, receiver) = mpsc::channel();
        (
            Reranker::start_with(load, timeout, move |event| {
                let _ = events.send(event);
            }),
            receiver,
        )
    }

    fn ready<F>(score: F) -> (Reranker, mpsc::Receiver<ServerEvent>)
    where
        F: FnMut(&ZenzPrompt, &[ZenzCandidate]) -> Result<Vec<f64>, ScoreError> + Send + 'static,
    {
        let (reranker, events) = fixture(move || Ok(Stub(score)), WAIT);
        assert_eq!(
            events.recv_timeout(WAIT).unwrap(),
            ServerEvent::RerankerLoaded
        );
        (reranker, events)
    }

    #[test]
    fn warm_up_scores_one_fixed_prompt_and_candidate() {
        let mut calls = 0;
        assert_eq!(
            warm_up(|prompt, candidates| {
                calls += 1;
                assert_eq!(prompt, "\u{ee00}ア\u{ee01}");
                assert_eq!(candidates, ["あ"]);
                Ok(vec![-1.0])
            }),
            Ok(())
        );
        assert_eq!(calls, 1);
    }

    #[test]
    fn warm_up_errors_are_load_failures_with_only_the_error_kind() {
        for kind in [io::ErrorKind::InvalidInput, io::ErrorKind::Other] {
            assert_eq!(
                warm_up(|_, _| Err(io::Error::new(kind, "秘密の入力 /Users/private/model.gguf"))),
                Err(LoadError::Failed(kind))
            );
        }
    }

    #[test]
    fn prompt_and_candidates_are_sanitized_before_scoring() {
        let (reranker, _) = ready(|prompt, candidates| {
            assert_eq!(
                prompt.as_str(),
                "\u{ee02}文　脈\u{ee00}ァヴヶヽヾ　a😀\u{ee01}"
            );
            assert_eq!(
                candidates
                    .iter()
                    .map(ZenzCandidate::as_str)
                    .collect::<Vec<_>>(),
                ["候　補", "次"]
            );
            Ok(vec![-2.0, -1.0])
        });
        let marks: String = ('\u{ee00}'..='\u{ee08}').collect();
        assert_eq!(
            reranker.choose(
                &format!("文 \n\r{marks}脈"),
                &format!("ぁゔゖゝゞ \n\r{marks}a😀"),
                &[&format!("候 \n\r{marks}補"), "次"]
            ),
            Some(1)
        );
    }

    #[test]
    fn context_uses_the_last_forty_sanitized_unicode_scalars() {
        let context = format!("消{}\n\r\u{ee02} 😀", "あ".repeat(38));
        let expected = format!("\u{ee02}{}　😀\u{ee00}カナ\u{ee01}", "あ".repeat(38));
        assert_eq!(ZenzPrompt::new(&context, "かな").as_str(), expected);
        for context in ["", "\n\r\u{ee02}"] {
            assert_eq!(
                ZenzPrompt::new(context, "かな").as_str(),
                "\u{ee00}カナ\u{ee01}"
            );
        }
        assert_eq!(
            ZenzPrompt::new(&"あ".repeat(40), "").as_str(),
            format!("\u{ee02}{}\u{ee00}\u{ee01}", "あ".repeat(40))
        );
        let combining = format!("消{}か\u{3099}", "あ".repeat(38));
        assert_eq!(
            ZenzPrompt::new(&combining, "").as_str(),
            format!("\u{ee02}{}か\u{3099}\u{ee00}\u{ee01}", "あ".repeat(38))
        );
    }

    #[test]
    fn scores_choose_the_first_maximum_and_reject_invalid_results() {
        let mut replies = VecDeque::from([
            Ok(vec![-2.0, -1.0, -1.0]),
            Ok(vec![0.0, -0.0, 0.0]),
            Ok(vec![1.0]),
            Ok(vec![0.0, f64::NAN, 1.0]),
            Ok(vec![0.0, f64::INFINITY, 1.0]),
            Ok(vec![f64::NEG_INFINITY, 0.0, 1.0]),
            Err(ScoreError::Failed(io::ErrorKind::Other)),
        ]);
        let (reranker, _) = ready(move |_, _| replies.pop_front().unwrap());
        for expected in [Some(1), Some(0), None, None, None, None, None] {
            assert_eq!(
                reranker.choose("秘密の文脈", "ひみつ", &["秘密甲", "秘密乙", "秘密丙"]),
                expected
            );
        }
    }

    #[test]
    fn scorer_can_own_non_send_state_on_the_loading_thread() {
        let (reranker, events) = fixture(
            || {
                let owner = Rc::new(std::thread::current().id());
                Ok(Stub(move |_: &ZenzPrompt, _: &[ZenzCandidate]| {
                    assert_eq!(*owner, std::thread::current().id());
                    Ok(vec![1.0, 0.0])
                }))
            },
            WAIT,
        );
        assert_eq!(
            events.recv_timeout(WAIT).unwrap(),
            ServerEvent::RerankerLoaded
        );
        assert_eq!(reranker.choose("", "あ", &["亜", "阿"]), Some(0));
    }

    #[test]
    fn loading_and_failed_loads_return_without_waiting() {
        let (entered, began) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let (reranker, events) = fixture(
            move || {
                entered.send(()).unwrap();
                gate.recv().unwrap();
                Err::<Stub<fn(&ZenzPrompt, &[ZenzCandidate]) -> Result<Vec<f64>, ScoreError>>, _>(
                    LoadError::Failed(io::ErrorKind::Other),
                )
            },
            WAIT * 2,
        );
        began.recv_timeout(WAIT).unwrap();
        let reranker = Arc::new(reranker);
        let loading = reranker.clone();
        let (done, completion) = mpsc::channel();
        let caller = std::thread::spawn(move || {
            done.send(loading.choose("秘密", "あ", &["亜", "阿"]))
                .unwrap();
        });
        // 読み込みは止めたまま、採点の期限より先に応答することを確かめる。
        assert_eq!(completion.recv_timeout(WAIT).unwrap(), None);
        caller.join().unwrap();
        release.send(()).unwrap();
        assert_eq!(
            events.recv_timeout(WAIT).unwrap(),
            ServerEvent::RerankerLoadFailed(LoadError::Failed(io::ErrorKind::Other))
        );
        assert_eq!(reranker.choose("秘密", "あ", &["亜", "阿"]), None);
    }

    #[test]
    fn metal_unavailable_logs_once_and_keeps_dictionary_results() {
        let (reranker, events) =
            fixture(|| Err::<ZenzScorer, _>(LoadError::MetalUnavailable), WAIT);
        assert_eq!(
            events.recv_timeout(WAIT).unwrap(),
            ServerEvent::RerankerLoadFailed(LoadError::MetalUnavailable)
        );
        let dictionary = crate::tests::dictionary();
        let user = Mutex::new(crate::UserDictionaryFile::new(None, None));
        let request =
            br#"{"jsonrpc":"2.0","id":1,"method":"convert","params":{"reading":"\u3042\u3044"}}"#;
        let expected = crate::handle_line(request, Some(&dictionary), &user, None, None);
        for _ in 0..2 {
            assert_eq!(
                crate::handle_line(request, Some(&dictionary), &user, None, Some(&reranker)),
                expected
            );
        }
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn late_scores_cannot_be_used_by_the_next_request() {
        let (entered, began) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let mut calls = 0;
        let (mut reranker, events) = ready(move |_, _| {
            calls += 1;
            if calls == 1 {
                entered.send(()).unwrap();
                gate.recv().unwrap();
                Ok(vec![0.0, 9.0])
            } else {
                Ok(vec![9.0, 0.0])
            }
        });
        reranker.timeout = Duration::from_millis(25);
        std::thread::scope(|scope| {
            let first = scope.spawn(|| reranker.choose("", "あ", &["亜", "阿"]));
            began.recv_timeout(WAIT).unwrap();
            assert_eq!(first.join().unwrap(), None);
        });
        assert_eq!(
            events.recv_timeout(WAIT).unwrap(),
            ServerEvent::RerankerTimeout
        );
        reranker.timeout = WAIT;
        release.send(()).unwrap();
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(index) = reranker.choose("", "い", &["伊", "井"]) {
                assert_eq!(index, 0);
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }

    #[test]
    fn busy_calls_skip_waiting_and_logging_until_scoring_resumes() {
        let (entered, began) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let mut calls = 0;
        let (mut reranker, events) = ready(move |prompt, _| {
            calls += 1;
            entered.send(prompt.as_str().to_owned()).unwrap();
            if calls != 2 {
                gate.recv().unwrap();
            }
            Ok(if calls == 1 {
                vec![0.0, 9.0]
            } else {
                vec![9.0, 0.0]
            })
        });
        reranker.timeout = Duration::from_millis(25);
        std::thread::scope(|scope| {
            let first = scope.spawn(|| reranker.choose("", "あ", &["亜", "阿"]));
            assert_eq!(began.recv_timeout(WAIT).unwrap(), "\u{ee00}ア\u{ee01}");
            assert_eq!(first.join().unwrap(), None);
        });
        assert_eq!(
            events.recv_timeout(WAIT).unwrap(),
            ServerEvent::RerankerTimeout
        );
        reranker.timeout = WAIT * 2;
        std::thread::scope(|scope| {
            let (done, completion) = mpsc::channel();
            let shared = &reranker;
            let busy =
                scope.spawn(move || done.send(shared.choose("", "い", &["伊", "井"])).unwrap());
            let skipped = completion.recv_timeout(WAIT);
            // 採点は止めたまま応答を確かめ、失敗時も採点器と呼び出し元を解放する。
            release.send(()).unwrap();
            busy.join().unwrap();
            assert_eq!(skipped, Ok(None));
        });
        assert!(events.try_recv().is_err());
        reranker.timeout = WAIT;
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(index) = reranker.choose("", "う", &["宇", "羽"]) {
                assert_eq!(index, 0);
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(began.recv_timeout(WAIT).unwrap(), "\u{ee00}ウ\u{ee01}");
        assert!(events.try_recv().is_err());
        reranker.timeout = Duration::from_millis(25);
        std::thread::scope(|scope| {
            let next = scope.spawn(|| reranker.choose("", "え", &["絵", "江"]));
            assert_eq!(began.recv_timeout(WAIT).unwrap(), "\u{ee00}エ\u{ee01}");
            assert_eq!(next.join().unwrap(), None);
        });
        assert_eq!(
            events.recv_timeout(WAIT).unwrap(),
            ServerEvent::RerankerTimeout
        );
        release.send(()).unwrap();
    }

    #[test]
    fn busy_calls_are_skipped_before_the_first_request_times_out() {
        let (entered, began) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let (mut reranker, events) = ready(move |prompt, _| {
            entered.send(prompt.as_str().to_owned()).unwrap();
            gate.recv().unwrap();
            Ok(vec![0.0, 1.0])
        });
        reranker.timeout = WAIT * 2;
        std::thread::scope(|scope| {
            let first = scope.spawn(|| reranker.choose("", "あ", &["亜", "阿"]));
            began.recv_timeout(WAIT).unwrap();
            let (done, completion) = mpsc::channel();
            let shared = &reranker;
            let busy =
                scope.spawn(move || done.send(shared.choose("", "い", &["伊", "井"])).unwrap());
            let skipped = completion.recv_timeout(WAIT);
            release.send(()).unwrap();
            release.send(()).unwrap();
            assert_eq!(first.join().unwrap(), Some(1));
            busy.join().unwrap();
            assert_eq!(skipped, Ok(None));
        });
        assert!(began.try_recv().is_err());
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn score_failures_are_deduplicated_until_success() {
        let mut replies = VecDeque::from([
            Err(ScoreError::Failed(io::ErrorKind::Other)),
            Err(ScoreError::Failed(io::ErrorKind::Other)),
            Ok(vec![0.0]),
            Ok(vec![1.0, 0.0]),
            Err(ScoreError::Failed(io::ErrorKind::Other)),
        ]);
        let (reranker, events) = ready(move |_, _| replies.pop_front().unwrap());
        for expected in [None, None, None, Some(0), None] {
            assert_eq!(
                reranker.choose("秘密の文脈", "ひみつ", &["秘密甲", "秘密乙"]),
                expected
            );
        }
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [
                ServerEvent::RerankerScoreFailed(ScoreError::Failed(io::ErrorKind::Other)),
                ServerEvent::RerankerScoreFailed(ScoreError::Failed(io::ErrorKind::Other))
            ]
        );
    }

    #[test]
    fn consecutive_timeouts_are_logged_without_resetting_score_failures() {
        let (jobs, requests) = mpsc::channel::<Job>();
        let (record, events) = mpsc::channel();
        let mut reranker = Reranker {
            jobs,
            idle: Arc::new(AtomicBool::new(true)),
            timeout: WAIT,
            score_failure_logged: Mutex::new(false),
            record: Arc::new(move |event| record.send(event).unwrap()),
        };
        let fail = |reranker: &Reranker| {
            std::thread::scope(|scope| {
                let choice =
                    scope.spawn(|| reranker.choose("秘密の文脈", "ひみつ", &["秘密甲", "秘密乙"]));
                let job = requests.recv_timeout(WAIT).unwrap();
                reranker.idle.store(true, Ordering::Release);
                job.reply
                    .send(Err(ScoreError::Failed(io::ErrorKind::Other)))
                    .unwrap();
                assert_eq!(choice.join().unwrap(), None);
            });
        };
        fail(&reranker);
        reranker.timeout = Duration::ZERO;
        for _ in 0..2 {
            assert_eq!(
                reranker.choose("秘密の文脈", "ひみつ", &["秘密甲", "秘密乙"]),
                None
            );
            // 次の要求の前に、期限後の採点が終わった状態にする。
            requests.try_recv().unwrap();
            reranker.idle.store(true, Ordering::Release);
        }
        reranker.timeout = WAIT;
        fail(&reranker);
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [
                ServerEvent::RerankerScoreFailed(ScoreError::Failed(io::ErrorKind::Other)),
                ServerEvent::RerankerTimeout,
                ServerEvent::RerankerTimeout,
            ]
        );
    }

    #[test]
    fn worker_panic_falls_back_and_later_calls_do_not_wait() {
        let (reranker, _) = ready(|_, _| panic!("採点器の失敗"));
        assert_eq!(reranker.choose("", "あ", &["亜", "阿"]), None);
        assert!(!reranker.idle.load(Ordering::Acquire));
        assert_eq!(reranker.choose("", "あ", &["亜", "阿"]), None);
    }

    #[test]
    fn rpc_reranks_once_and_fallback_is_identical_including_boundaries() {
        use serde_json::{Value, json};
        let dictionary = crate::tests::dictionary();
        let user = Mutex::new(crate::UserDictionaryFile::new(None, None));
        let (reranker, _) = ready(|prompt, candidates| {
            assert_eq!(prompt.as_str(), "\u{ee02}直前\u{ee00}アイ\u{ee01}");
            Ok(candidates
                .iter()
                .map(|c| if c.as_str() == "試作乙" { 1.0 } else { 0.0 })
                .collect())
        });
        for boundaries in [None, Some(false), Some(true)] {
            let mut params = json!({"reading": "あい", "context": "直前"});
            if let Some(tail) = boundaries {
                params["boundaries"] = json!([]);
                params["resegment_tail"] = json!(tail);
            }
            let request =
                json!({"jsonrpc":"2.0", "id":1, "method":"convert", "params":params}).to_string();
            let reply = crate::handle_line(
                request.as_bytes(),
                Some(&dictionary),
                &user,
                None,
                Some(&reranker),
            )
            .unwrap();
            let reply: Value = serde_json::from_str(&reply).unwrap();
            assert_eq!(reply["result"]["candidates"][0], "試作乙");
            assert_eq!(reply["result"]["segments"][0]["candidates"][0], "試作乙");
            assert_eq!(reply["id"], 1);
            for reason in [io::ErrorKind::InvalidInput, io::ErrorKind::Other] {
                let (failed, _) = ready(move |_, _| Err(ScoreError::Failed(reason)));
                assert_eq!(
                    crate::handle_line(
                        request.as_bytes(),
                        Some(&dictionary),
                        &user,
                        None,
                        Some(&failed)
                    ),
                    crate::handle_line(request.as_bytes(), Some(&dictionary), &user, None, None)
                );
            }
        }
        let (empty_context, _) = ready(|prompt, candidates| {
            assert_eq!(prompt.as_str(), "\u{ee00}アイ\u{ee01}");
            Ok(vec![0.0; candidates.len()])
        });
        let request =
            br#"{"jsonrpc":"2.0","id":1,"method":"convert","params":{"reading":"\u3042\u3044"}}"#;
        assert_eq!(
            crate::handle_line(
                request,
                Some(&dictionary),
                &user,
                None,
                Some(&empty_context)
            ),
            crate::handle_line(request, Some(&dictionary), &user, None, None)
        );
    }

    #[test]
    fn typo_rpc_scores_only_the_corrected_reading_with_context_once() {
        use serde_json::{Value, json};
        use std::sync::atomic::AtomicUsize;
        let calls = Arc::new(AtomicUsize::new(0));
        let scored = calls.clone();
        let (reranker, events) = ready(move |prompt, candidates| {
            scored.fetch_add(1, Ordering::SeqCst);
            assert_eq!(prompt.as_str(), "\u{ee02}直前\u{ee00}アイ\u{ee01}");
            Ok(candidates
                .iter()
                .map(|candidate| {
                    if candidate.as_str() == "試作乙" {
                        1.0
                    } else {
                        0.0
                    }
                })
                .collect())
        });
        let dictionary = crate::tests::dictionary();
        let user = Mutex::new(crate::UserDictionaryFile::new(None, None));
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "convert", "params": {
            "reading": "あいうえ", "context": "直前", "alternatives": {"swaps": ["あい"], "others": ["うえ"]},
        }});
        let reply: Value = serde_json::from_str(
            &crate::handle_line(
                request.to_string().as_bytes(),
                Some(&dictionary),
                &user,
                None,
                Some(&reranker),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(reply["result"]["corrected_reading"], "あい");
        assert_eq!(reply["result"]["candidates"][0], "試作乙");
        assert_eq!(reply["result"]["segments"][0]["candidates"][0], "試作乙");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(events.try_iter().next().is_none());
    }

    #[test]
    fn lifecycle_child() {
        let Ok(mode) = std::env::var("CALLIOPE_TEST_RERANKER") else {
            return;
        };
        crate::server_event::install_panic_hook();
        let (release, gate) = mpsc::channel::<()>();
        let (entered, began) = mpsc::channel();
        let reranker = if mode == "loading" {
            let reranker = Reranker::start(move || {
                entered.send(()).unwrap();
                gate.recv().unwrap();
                Ok(Stub(|_: &ZenzPrompt, _: &[ZenzCandidate]| {
                    Ok(vec![0.0, 1.0])
                }))
            });
            began.recv_timeout(WAIT).unwrap();
            reranker
        } else {
            let (loaded, events) = mpsc::channel();
            let panic = mode == "panic";
            let mut reranker = Reranker::start_with(
                move || {
                    Ok(Stub(move |_: &ZenzPrompt, _: &[ZenzCandidate]| {
                        entered.send(()).unwrap();
                        if panic {
                            panic!("秘密の文脈 秘密の読み 秘密の候補");
                        }
                        gate.recv().unwrap();
                        Ok(vec![0.0, 1.0])
                    }))
                },
                WAIT,
                move |event| {
                    let ready = event == ServerEvent::RerankerLoaded;
                    event.write();
                    if ready {
                        loaded.send(()).unwrap();
                    }
                },
            );
            events.recv_timeout(WAIT).unwrap();
            reranker.timeout = Duration::from_millis(25);
            std::thread::scope(|scope| {
                let choice = scope.spawn(|| {
                    reranker.choose(
                        "秘密の文脈",
                        "秘密の読み",
                        &["秘密の候補甲", "秘密の候補乙"],
                    )
                });
                began.recv_timeout(WAIT).unwrap();
                assert_eq!(choice.join().unwrap(), None);
            });
            if panic {
                assert_eq!(
                    reranker.choose(
                        "秘密の文脈",
                        "秘密の読み",
                        &["秘密の候補甲", "秘密の候補乙"]
                    ),
                    None
                );
            }
            reranker
        };
        crate::serve(
            None,
            &Mutex::new(crate::UserDictionaryFile::new(None, None)),
            None,
            Some(&reranker),
            &mut crate::LearningFile::new(None, 0),
        )
        .unwrap();
        // 読み込み中や採点中でも、破棄でスレッドの終了を待たない。
        drop(reranker);
        drop(release);
        std::process::exit(0);
    }

    #[test]
    fn eof_does_not_wait_for_loading_or_scoring_and_panic_logs_no_text() {
        use std::process::{Command, Stdio};
        for mode in ["loading", "scoring", "panic"] {
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "reranker::tests::lifecycle_child", "--nocapture"])
                .env("CALLIOPE_TEST_RERANKER", mode)
                .env("RUST_BACKTRACE", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let pid = child.id();
            let (done, completion) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = done.send(child.wait_with_output().unwrap());
            });
            let output = completion.recv_timeout(WAIT).unwrap_or_else(|_| {
                let _ = Command::new("/bin/kill")
                    .args(["-KILL", &pid.to_string()])
                    .status();
                panic!("標準入力を閉じた後も終了しない");
            });
            assert!(output.status.success());
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(!stderr.contains("秘密"));
            assert!(!stderr.contains("backtrace"));
            for line in stderr.lines() {
                assert_event_format(line);
            }
            if mode == "panic" {
                assert!(stderr.contains("event=panic location=reranker.rs:"));
            }
        }
    }

    fn assert_event_format(line: &str) {
        let mut fields = line.split(' ');
        let event = fields.next().unwrap().strip_prefix("event=").unwrap();
        assert!(event.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        for field in fields {
            let (key, value) = field.split_once('=').unwrap();
            assert!(!key.is_empty() && key.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
            assert!(
                !value.is_empty()
                    && value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_.:-".contains(c))
            );
        }
    }

    #[test]
    fn all_reranker_events_have_only_fixed_reasons() {
        for event in [
            ServerEvent::RerankerLoaded,
            ServerEvent::RerankerModelMissing,
            ServerEvent::RerankerLoadFailed(LoadError::Failed(io::ErrorKind::Other)),
            ServerEvent::RerankerLoadFailed(LoadError::MetalUnavailable),
            ServerEvent::RerankerScoreFailed(ScoreError::Failed(io::ErrorKind::Other)),
            ServerEvent::RerankerScoreFailed(ScoreError::CountMismatch),
            ServerEvent::RerankerScoreFailed(ScoreError::NonFinite),
            ServerEvent::RerankerScoreFailed(ScoreError::WorkerStopped),
            ServerEvent::RerankerTimeout,
        ] {
            assert_event_format(&event.to_string());
        }
    }
}

use calliope_convert::{
    ConversionRequest, DEFAULT_LIMIT, LearnSegment, Segmentation, convert_with_learning,
};
use calliope_dict::Dictionary;
use learning::LearningFile;
use reranker::{Reranker, ZenzScorer};
use serde_json::{Value, json};
use server_event::ServerEvent;
use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use sync_worker::SyncWorker;
use user_dictionary::UserDictionaryFile;

mod learning;
mod reranker;
mod server_event;
mod sync_worker;
mod typo;
mod user_dictionary;

#[cfg(test)]
mod random_tests;
#[cfg(test)]
mod typo_tests;

fn main() -> std::process::ExitCode {
    server_event::install_panic_hook();
    #[cfg(test)]
    if std::env::var("CALLIOPE_TEST_PANIC").as_deref() == Ok("main") {
        panic!("秘密の登録語 /Users/private/user.tsv https://secret.example/repo.git");
    }
    let dictionary = match std::env::args_os().nth(1) {
        Some(path) => match Dictionary::load(&path) {
            Ok(dictionary) => Some(dictionary),
            Err(error) => {
                ServerEvent::DictionaryLoadFailed(error.kind()).write();
                return std::process::ExitCode::FAILURE;
            }
        },
        None => {
            ServerEvent::DictionaryMissing.write();
            None
        }
    };
    let user_path = std::env::args_os().nth(2).map(PathBuf::from);
    let mut arguments = std::env::args_os().skip(3).collect::<Vec<_>>();
    let model_path = take_path_argument(&mut arguments, "--zenz-model");
    let mut learning = LearningFile::new(
        take_path_argument(&mut arguments, "--learning"),
        learning::now(),
    );
    let sync_state = sync_worker::cache_parent(&arguments);
    let config = sync_worker::configuration(arguments, user_path.clone());
    let user_dictionary = Arc::new(Mutex::new(UserDictionaryFile::new(user_path, sync_state)));
    let sync = config.map(|config| SyncWorker::start(config, user_dictionary.clone()));
    let reranker = model_path.map(|path| Reranker::start(move || ZenzScorer::load(&path)));
    let result = serve(
        dictionary.as_ref(),
        &user_dictionary,
        sync.as_ref(),
        reranker.as_ref(),
        &mut learning,
    );
    learning.flush(learning::now(), true);
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            ServerEvent::IoFailed(error.kind()).write();
            std::process::ExitCode::FAILURE
        }
    }
}

fn take_path_argument(arguments: &mut Vec<OsString>, name: &str) -> Option<PathBuf> {
    let index = arguments.iter().step_by(2).position(|flag| flag == name)? * 2;
    let end = (index + 2).min(arguments.len());
    arguments
        .drain(index..end)
        .nth(1)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

fn serve(
    dictionary: Option<&Dictionary>,
    user_dictionary: &Mutex<UserDictionaryFile>,
    sync: Option<&SyncWorker>,
    reranker: Option<&Reranker>,
    learning: &mut LearningFile,
) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if let Some(response) =
            handle_line_with_learning(&line, dictionary, user_dictionary, sync, reranker, learning)
        {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
        learning.flush(learning::now(), false);
    }
    Ok(())
}

#[cfg(test)]
fn handle_line(
    line: &[u8],
    dictionary: Option<&Dictionary>,
    user_dictionary: &Mutex<UserDictionaryFile>,
    sync: Option<&SyncWorker>,
    reranker: Option<&Reranker>,
) -> Option<String> {
    handle_line_with_learning(
        line,
        dictionary,
        user_dictionary,
        sync,
        reranker,
        &mut LearningFile::new(None, 0),
    )
}

fn handle_line_with_learning(
    line: &[u8],
    dictionary: Option<&Dictionary>,
    user_dictionary: &Mutex<UserDictionaryFile>,
    sync: Option<&SyncWorker>,
    reranker: Option<&Reranker>,
    learning: &mut LearningFile,
) -> Option<String> {
    let Ok(line) = std::str::from_utf8(line) else {
        return Some(error_response(Value::Null, -32700, "Parse error"));
    };
    if line.trim().is_empty() {
        return None;
    }
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return Some(error_response(Value::Null, -32700, "Parse error")),
    };
    let id = value
        .get("id")
        .filter(|id| id.is_number() || id.is_string())
        .cloned()
        .unwrap_or(Value::Null);
    let invalid_request = || Some(error_response(id.clone(), -32600, "Invalid Request"));
    // バッチ要求には対応せず、-32600を返す。
    let Some(request) = value.as_object() else {
        return invalid_request();
    };
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return invalid_request();
    };
    if request.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || request
            .get("id")
            .is_some_and(|id| !id.is_number() && !id.is_string() && !id.is_null())
        || request
            .get("params")
            .is_some_and(|params| !params.is_object() && !params.is_array())
    {
        return invalid_request();
    }
    let id = request.get("id")?;
    Some(if method == "ping" {
        json!({"jsonrpc": "2.0", "id": id, "result": {}}).to_string()
    } else if matches!(method, "learn" | "forget" | "clear_learning") {
        match handle_learning(
            method,
            request.get("params"),
            dictionary,
            user_dictionary,
            learning,
        ) {
            Err(code) => error_response(
                id.clone(),
                code,
                if code == -32602 {
                    "Invalid learning params"
                } else {
                    "学習を消せませんでした。"
                },
            ),
            Ok(()) => json!({"jsonrpc": "2.0", "id": id, "result": {}}).to_string(),
        }
    } else if matches!(
        method,
        "list_user_words" | "register_user_word" | "delete_user_word"
    ) {
        let result = if method == "list_user_words" {
            user_dictionary.lock().unwrap().list()
        } else {
            let params = request.get("params").and_then(Value::as_object);
            let reading = params
                .and_then(|params| params.get("reading"))
                .and_then(Value::as_str);
            let surface = params
                .and_then(|params| params.get("surface"))
                .and_then(Value::as_str);
            let (Some(reading), Some(surface)) = (reading, surface) else {
                return Some(error_response(
                    id.clone(),
                    -32602,
                    "読みと表記を文字列で指定してください。",
                ));
            };
            if method == "register_user_word" {
                user_dictionary.lock().unwrap().register(reading, surface)
            } else {
                user_dictionary.lock().unwrap().delete(reading, surface)
            }
        };
        match result {
            Ok(mut result) => {
                if method != "list_user_words"
                    && let Some(sync) = sync
                {
                    sync.changed();
                }
                result["sync"] = sync.map_or(Value::Null, SyncWorker::status);
                json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
            }
            Err(error) => error_response(id.clone(), error.code, &error.message),
        }
    } else if method == "lookup" {
        let Some(reading) = request
            .get("params")
            .and_then(Value::as_object)
            .and_then(|params| params.get("reading"))
            .and_then(Value::as_str)
        else {
            return Some(error_response(
                id.clone(),
                -32602,
                "Invalid params: reading must be a string",
            ));
        };
        let Some(dictionary) = dictionary else {
            return Some(error_response(
                id.clone(),
                -32000,
                "Dictionary is not loaded",
            ));
        };
        let entries: Vec<_> = dictionary.lookup(reading).map(|entry| json!({
            "surface": entry.surface, "lid": entry.lid, "rid": entry.rid, "cost": entry.cost,
        })).collect();
        json!({"jsonrpc": "2.0", "id": id, "result": {"entries": entries}}).to_string()
    } else if method == "convert" {
        let Ok(params) = conversion_request(request.get("params")) else {
            return Some(error_response(
                id.clone(),
                -32602,
                "Invalid params: reading, context, boundaries, resegment_tail, limit or learning",
            ));
        };
        let Some(dictionary) = dictionary else {
            return Some(error_response(
                id.clone(),
                -32000,
                "Dictionary is not loaded",
            ));
        };
        let local_dictionary = user_dictionary.lock().unwrap().dictionary();
        let corrected_reading =
            if params.learning && learning.data.whole.contains_key(params.reading) {
                None
            } else {
                params.alternatives.as_ref().and_then(|alternatives| {
                    typo::choose(dictionary, &local_dictionary, params.reading, alternatives)
                })
            };
        let corrected_request = corrected_reading.map(|reading| {
            ConversionRequest::new(reading, Segmentation::Automatic, params.limit)
                .expect("検証済みの読み")
        });
        let conversion_request = corrected_request.as_ref().unwrap_or(&params.conversion);
        let reading = corrected_reading.unwrap_or(params.reading);
        let result = convert_with_learning(
            dictionary,
            &local_dictionary,
            conversion_request,
            params.learning.then_some(&learning.data),
            params.context,
            |candidates| {
                reranker.and_then(|reranker| reranker.score(params.context, reading, candidates))
            },
        );
        let segments: Vec<_> = result
            .segments
            .into_iter()
            .map(|segment| {
                json!({
                    "reading": segment.reading, "candidates": segment.candidates,
                    "emoji": segment.emoji,
                })
            })
            .collect();
        let mut result = json!({"candidates": result.candidates, "segments": segments});
        if let Some(reading) = corrected_reading {
            result["corrected_reading"] = json!(reading);
        }
        json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
    } else {
        error_response(id.clone(), -32601, "Method not found")
    })
}

struct ConvertParams<'a> {
    conversion: ConversionRequest<'a>,
    reading: &'a str,
    context: &'a str,
    limit: usize,
    alternatives: Option<typo::Alternatives<'a>>,
    learning: bool,
}

fn conversion_request(params: Option<&Value>) -> Result<ConvertParams<'_>, ()> {
    let params = params.and_then(Value::as_object).ok_or(())?;
    let reading = params.get("reading").and_then(Value::as_str).ok_or(())?;
    let learning = params
        .get("learning")
        .map(|value| value.as_bool().ok_or(()))
        .transpose()?
        .unwrap_or(false);
    let context = params
        .get("context")
        .map(|value| value.as_str().ok_or(()))
        .transpose()?
        .unwrap_or("");
    let integer = |value: &Value| {
        value
            .as_u64()
            .and_then(|value| usize::try_from(value).ok())
            .ok_or(())
    };
    let limit = params
        .get("limit")
        .map(integer)
        .transpose()?
        .unwrap_or(DEFAULT_LIMIT);
    let boundaries = params
        .get("boundaries")
        .map(|value| {
            value
                .as_array()
                .ok_or(())?
                .iter()
                .map(integer)
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let alternatives = params
        .get("alternatives")
        .map(typo::Alternatives::parse)
        .transpose()?;
    if alternatives.is_some() && boundaries.is_some() {
        return Err(());
    }
    let resegment_tail = params
        .get("resegment_tail")
        .map(|value| value.as_bool().ok_or(()))
        .transpose()?
        .unwrap_or(false);
    let segmentation = match (boundaries.as_deref(), resegment_tail) {
        (None, false) => Segmentation::Automatic,
        (Some(boundaries), false) => Segmentation::Exact(boundaries),
        (Some(boundaries), true) => Segmentation::ResegmentTail(boundaries),
        (None, true) => return Err(()),
    };
    let request = ConversionRequest::new(reading, segmentation, limit).map_err(|_| ())?;
    Ok(ConvertParams {
        conversion: request,
        reading,
        context,
        limit,
        alternatives,
        learning,
    })
}

fn handle_learning(
    method: &str,
    params: Option<&Value>,
    dictionary: Option<&Dictionary>,
    user_dictionary: &Mutex<UserDictionaryFile>,
    file: &mut LearningFile,
) -> Result<(), i32> {
    let now = learning::now();
    if method == "clear_learning" {
        if params.is_some_and(|params| !params.is_object()) {
            return Err(-32602);
        }
        file.clear(now).map_err(|error| {
            ServerEvent::LearningWriteFailed(error.kind()).write();
            -32004
        })?;
        return Ok(());
    }
    let params = params.and_then(Value::as_object).ok_or(-32602)?;
    let reading = params
        .get("reading")
        .and_then(Value::as_str)
        .filter(|reading| learning::valid_reading(reading))
        .ok_or(-32602)?;
    let changed = if method == "learn" {
        let segments = params
            .get("segments")
            .and_then(Value::as_array)
            .filter(|segments| !segments.is_empty())
            .ok_or(-32602)?;
        let segments: Vec<_> = segments
            .iter()
            .map(|segment| {
                let segment = segment.as_object().ok_or(-32602)?;
                Ok(LearnSegment {
                    reading: segment
                        .get("reading")
                        .and_then(Value::as_str)
                        .filter(|reading| learning::valid_reading(reading))
                        .ok_or(-32602)?
                        .to_owned(),
                    surface: segment
                        .get("surface")
                        .and_then(Value::as_str)
                        .filter(|surface| learning::valid_text(surface))
                        .ok_or(-32602)?
                        .to_owned(),
                    changed: segment
                        .get("changed")
                        .and_then(Value::as_bool)
                        .ok_or(-32602)?,
                })
            })
            .collect::<Result<_, i32>>()?;
        if segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .collect::<String>()
            != reading
            || !learning::valid_text(
                &segments
                    .iter()
                    .map(|segment| segment.surface.as_str())
                    .collect::<String>(),
            )
        {
            return Err(-32602);
        }
        if !file.enabled() {
            return Ok(());
        }
        let Some(dictionary) = dictionary else {
            return Ok(());
        };
        file.data.learn(
            dictionary,
            &user_dictionary.lock().unwrap().dictionary(),
            reading,
            &segments,
            now,
        )
    } else {
        let segment_reading = params
            .get("segment_reading")
            .and_then(Value::as_str)
            .filter(|reading| learning::valid_reading(reading))
            .ok_or(-32602)?;
        let surface = params
            .get("surface")
            .and_then(Value::as_str)
            .filter(|surface| learning::valid_text(surface))
            .ok_or(-32602)?;
        if !file.enabled() {
            return Ok(());
        }
        let Some(dictionary) = dictionary else {
            return Ok(());
        };
        file.data.forget(
            dictionary,
            &user_dictionary.lock().unwrap().dictionary(),
            reading,
            segment_reading,
            surface,
        )
    };
    if changed {
        file.changed(now, method == "forget");
    }
    Ok(())
}

fn error_response(id: Value, code: i32, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

#[cfg(test)]
mod tests {
    use super::{Dictionary, UserDictionaryFile};
    use serde_json::{Value, json};
    use std::ffi::OsString;

    #[test]
    fn learning_argument_is_removed_without_changing_model_or_sync_arguments() {
        let other_arguments = ["--zenz-model", "model.gguf", "--sync-state", "state"]
            .map(OsString::from)
            .to_vec();
        for position in (0..=other_arguments.len()).step_by(2) {
            let mut arguments = other_arguments.clone();
            arguments.splice(
                position..position,
                ["--learning".into(), "learning.tsv".into()],
            );
            assert_eq!(
                super::take_path_argument(&mut arguments, "--learning"),
                Some("learning.tsv".into())
            );
            assert_eq!(arguments, other_arguments);
            assert_eq!(
                super::take_path_argument(&mut arguments, "--zenz-model"),
                Some("model.gguf".into())
            );
            assert_eq!(
                super::sync_worker::cache_parent(&arguments),
                Some("state".into())
            );
        }
        for values in [vec![], vec!["--learning"], vec!["--learning", ""]] {
            let mut arguments = values.into_iter().map(OsString::from).collect();
            assert_eq!(
                super::take_path_argument(&mut arguments, "--learning"),
                None
            );
        }
    }

    #[test]
    fn model_argument_is_removed_at_any_position_among_sync_options() {
        let sync_arguments = [
            "--sync-remote",
            "/tmp/remote.git",
            "--sync-state",
            "/tmp/state",
            "--sync-approved",
            "/tmp/remote.git",
        ]
        .map(OsString::from)
        .to_vec();
        for position in (0..=sync_arguments.len()).step_by(2) {
            let mut arguments = sync_arguments.clone();
            arguments.splice(
                position..position,
                ["--zenz-model".into(), "秘密.gguf".into()],
            );
            assert_eq!(
                super::take_path_argument(&mut arguments, "--zenz-model"),
                Some("秘密.gguf".into())
            );
            assert_eq!(arguments, sync_arguments);
            assert_eq!(
                super::sync_worker::cache_parent(&arguments),
                Some("/tmp/state".into())
            );
            assert!(
                super::sync_worker::configuration(arguments, Some("user.tsv".into()))
                    .unwrap()
                    .is_ok()
            );
        }
    }

    #[test]
    fn absent_or_incomplete_model_argument_does_not_provide_a_path() {
        for (arguments, remaining) in [
            (vec![], vec![]),
            (vec!["--zenz-model"], vec![]),
            (vec!["--zenz-model", ""], vec![]),
            (
                vec!["--sync-state", "state", "--zenz-model"],
                vec!["--sync-state", "state"],
            ),
            (
                vec!["--zenz-model", "", "--sync-state", "state"],
                vec!["--sync-state", "state"],
            ),
            (
                vec!["--sync-state", "--zenz-model"],
                vec!["--sync-state", "--zenz-model"],
            ),
        ] {
            let mut arguments: Vec<_> = arguments.into_iter().map(OsString::from).collect();
            let remaining: Vec<_> = remaining.into_iter().map(OsString::from).collect();
            assert_eq!(
                super::take_path_argument(&mut arguments, "--zenz-model"),
                None
            );
            assert_eq!(arguments, remaining);
        }
    }

    fn handle_line(line: &[u8], dictionary: Option<&Dictionary>) -> Option<String> {
        super::handle_line(
            line,
            dictionary,
            &std::sync::Mutex::new(UserDictionaryFile::new(None, None)),
            None,
            None,
        )
    }

    fn response(line: impl AsRef<[u8]>) -> Value {
        serde_json::from_str(&handle_line(line.as_ref(), None).expect("応答が必要")).unwrap()
    }

    pub(super) fn dictionary() -> Dictionary {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "calliope-server-dict-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("emoji_data.tsv"), "").unwrap();
        for index in 0..10 {
            std::fs::write(path.join(format!("dictionary{index:02}.txt")), "").unwrap();
        }
        std::fs::write(
            path.join("dictionary00.txt"),
            "あい\t0\t1\t-7\t試作甲\nあい\t1\t0\t99\t試作乙\n",
        )
        .unwrap();
        std::fs::write(
            path.join("connection_single_column.txt"),
            "2\n0\n-1\n2\n3\n",
        )
        .unwrap();
        std::fs::write(
            path.join("id.def"),
            "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n",
        )
        .unwrap();
        let output = path.join("test.dict");
        calliope_dict::build(&path, &output).unwrap();
        let dict = Dictionary::load(output).unwrap();
        std::fs::remove_dir_all(path).unwrap();
        dict
    }

    #[test]
    fn lookup_returns_all_entries() {
        let dict = dictionary();
        let request = json!({"jsonrpc": "2.0", "id": "lookup", "method": "lookup", "params": {"reading": "あい"}});
        let reply: Value = serde_json::from_str(
            &handle_line(request.to_string().as_bytes(), Some(&dict)).unwrap(),
        )
        .unwrap();
        assert_eq!(
            reply,
            json!({"jsonrpc": "2.0", "id": "lookup", "result": {"entries": [
                {"surface": "試作甲", "lid": 0, "rid": 1, "cost": -7},
                {"surface": "試作乙", "lid": 1, "rid": 0, "cost": 99},
            ]}})
        );
    }

    #[test]
    fn lookup_returns_empty_array_for_unknown_reading() {
        let dict = dictionary();
        for reading in ["", "う", "あいう"] {
            let request = json!({"jsonrpc": "2.0", "id": 1, "method": "lookup", "params": {"reading": reading}});
            let reply: Value = serde_json::from_str(
                &handle_line(request.to_string().as_bytes(), Some(&dict)).unwrap(),
            )
            .unwrap();
            assert_eq!(reply["result"], json!({"entries": []}));
        }
    }

    #[test]
    fn lookup_without_dictionary_returns_server_error() {
        let reply =
            response(r#"{"jsonrpc":"2.0","id":1,"method":"lookup","params":{"reading":"あい"}}"#);
        assert_eq!(reply["error"]["code"], -32000);
        assert_eq!(reply["error"]["message"], "Dictionary is not loaded");
    }

    #[test]
    fn convert_returns_nbest_and_segment_candidates_with_default_limit() {
        let dict = dictionary();
        let request = json!({"jsonrpc": "2.0", "id": "convert", "method": "convert", "params": {"reading": "あい"}});
        let reply: Value = serde_json::from_str(
            &handle_line(request.to_string().as_bytes(), Some(&dict)).unwrap(),
        )
        .unwrap();
        assert_eq!(
            reply,
            json!({"jsonrpc": "2.0", "id": "convert", "result": {
                "candidates": ["試作甲", "試作乙", "あい"],
                "segments": [{"reading": "あい", "candidates": ["試作甲", "試作乙", "あい"], "emoji": []}]
            }})
        );
    }

    #[test]
    fn convert_empty_reading_and_no_dictionary() {
        let dict = dictionary();
        let request = br#"{"jsonrpc":"2.0","id":1,"method":"convert","params":{"reading":""}}"#;
        let reply: Value =
            serde_json::from_str(&handle_line(request, Some(&dict)).unwrap()).unwrap();
        assert_eq!(reply["result"], json!({"candidates": [], "segments": []}));
        let reply: Value = serde_json::from_str(&handle_line(request, None).unwrap()).unwrap();
        assert_eq!(reply["error"]["code"], -32000);
        assert_eq!(reply["error"]["message"], "Dictionary is not loaded");
    }

    #[test]
    fn convert_rejects_invalid_params_with_or_without_dictionary() {
        let dict = dictionary();
        let mut bad_params = vec![
            json!({}),
            json!([]),
            json!({"reading": null}),
            json!({"reading": 1}),
            json!({"reading": []}),
            json!({"reading": "あ".repeat(201)}),
        ];
        for limit in [
            json!(0),
            json!(-1),
            json!(101),
            json!(1.0),
            json!("1"),
            json!(null),
            json!(true),
            json!(u64::MAX),
        ] {
            bad_params.push(json!({"reading": "あいう", "limit": limit}));
        }
        for context in [json!(null), json!(1), json!(true), json!([]), json!({})] {
            bad_params.push(json!({"reading": "あいう", "context": context}));
        }
        for boundaries in [
            json!([0]),
            json!([3]),
            json!([4]),
            json!([2, 1]),
            json!([1, 1]),
            json!([-1]),
            json!([1.0]),
            json!([true]),
            json!([null]),
            json!(["1"]),
            json!([u64::MAX]),
            json!(null),
            json!(1),
            json!("1"),
        ] {
            bad_params.push(json!({"reading": "あいう", "boundaries": boundaries}));
        }
        for dictionary in [None, Some(&dict)] {
            for params in &bad_params {
                let request =
                    json!({"jsonrpc": "2.0", "id": 1, "method": "convert", "params": params});
                let reply: Value = serde_json::from_str(
                    &handle_line(request.to_string().as_bytes(), dictionary).unwrap(),
                )
                .unwrap();
                assert_eq!(
                    reply["error"]["code"], -32602,
                    "params={params}, reply={reply}"
                );
                assert_eq!(
                    reply["error"]["message"],
                    "Invalid params: reading, context, boundaries, resegment_tail, limit or learning"
                );
            }
            let reply: Value = serde_json::from_str(
                &handle_line(
                    br#"{"jsonrpc":"2.0","id":1,"method":"convert"}"#,
                    dictionary,
                )
                .unwrap(),
            )
            .unwrap();
            assert_eq!(reply["error"]["code"], -32602);
        }
    }

    #[test]
    fn lookup_rejects_bad_params_with_or_without_dictionary() {
        let dict = dictionary();
        for dictionary in [None, Some(&dict)] {
            for params in [
                json!({}),
                json!([]),
                json!({"reading": null}),
                json!({"reading": 1}),
                json!({"reading": []}),
            ] {
                let request =
                    json!({"jsonrpc": "2.0", "id": 1, "method": "lookup", "params": params});
                let reply: Value = serde_json::from_str(
                    &handle_line(request.to_string().as_bytes(), dictionary).unwrap(),
                )
                .unwrap();
                assert_eq!(reply["error"]["code"], -32602, "{reply}");
            }
            let reply =
                handle_line(br#"{"jsonrpc":"2.0","id":1,"method":"lookup"}"#, dictionary).unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&reply).unwrap()["error"]["code"],
                -32602
            );
        }
    }

    #[test]
    fn non_structured_params_are_invalid_for_every_method() {
        let dict = dictionary();
        for dictionary in [None, Some(&dict)] {
            for method in ["ping", "lookup", "convert"] {
                for params in [json!(42), json!("あい"), json!(null), json!(true)] {
                    let request =
                        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
                    let reply: Value = serde_json::from_str(
                        &handle_line(request.to_string().as_bytes(), dictionary).unwrap(),
                    )
                    .unwrap();
                    assert_eq!(
                        reply,
                        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32600, "message": "Invalid Request"}})
                    );
                }
            }
        }
    }

    #[test]
    fn ping_also_works_with_dictionary() {
        let dict = dictionary();
        let reply =
            handle_line(br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#, Some(&dict)).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&reply).unwrap()["result"],
            json!({})
        );
    }

    #[test]
    fn ping_echoes_number_id() {
        for id in [json!(0), json!(-7), json!(1.5), json!(u64::MAX)] {
            let request = json!({"jsonrpc": "2.0", "id": id, "method": "ping", "params": {}});
            assert_eq!(
                response(request.to_string()),
                json!({"jsonrpc": "2.0", "id": id, "result": {}})
            );
        }
    }

    #[test]
    fn ping_echoes_string_id() {
        let id = "確認\n\"1\"";
        let request = json!({"jsonrpc": "2.0", "id": id, "method": "ping"});
        assert_eq!(
            response(request.to_string()),
            json!({"jsonrpc": "2.0", "id": id, "result": {}})
        );
    }

    #[test]
    fn null_id_is_not_a_notification() {
        assert_eq!(
            response(r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#),
            json!({"jsonrpc": "2.0", "id": null, "result": {}})
        );
    }

    #[test]
    fn unknown_method_returns_method_not_found() {
        let reply = response(r#"{"jsonrpc":"2.0","id":"missing","method":"missing"}"#);
        assert_eq!(
            reply,
            json!({"jsonrpc": "2.0", "id": "missing", "error": {"code": -32601, "message": "Method not found"}})
        );
    }

    #[test]
    fn invalid_json_returns_parse_error() {
        for line in ["{", "not json", "{} {}"] {
            let reply = response(line);
            assert_eq!(reply["jsonrpc"], "2.0");
            assert_eq!(reply["id"], Value::Null);
            assert_eq!(reply["error"]["code"], -32700);
            assert!(reply["error"]["message"].is_string());
        }
    }

    #[test]
    fn invalid_utf8_returns_parse_error() {
        let reply = response([0xFF, b'\n']);
        assert_eq!(reply["jsonrpc"], "2.0");
        assert_eq!(reply["id"], Value::Null);
        assert_eq!(reply["error"]["code"], -32700);
    }

    #[test]
    fn invalid_requests_echo_usable_ids() {
        for id in [
            json!(5),
            json!(-7),
            json!(1.5),
            json!(u64::MAX),
            json!("request"),
            json!(""),
        ] {
            for request in [
                json!({"id": id}),
                json!({"jsonrpc": "1.0", "id": id, "method": "ping"}),
                json!({"jsonrpc": "2.0", "id": id, "method": 42}),
                json!({"jsonrpc": "2.0", "id": id, "method": "ping", "params": 42}),
                json!({"jsonrpc": "2.0", "id": id, "method": "ping", "params": null}),
            ] {
                let reply = response(request.to_string());
                assert_eq!(reply["jsonrpc"], "2.0");
                assert_eq!(reply["id"], id);
                assert_eq!(reply["error"]["code"], -32600);
            }
        }
    }

    #[test]
    fn non_requests_return_invalid_request() {
        for value in [
            json!(null),
            json!(42),
            json!(true),
            json!("ping"),
            json!([]),
            json!([{"jsonrpc": "2.0", "id": 1, "method": "ping"}]),
            json!({}),
            json!({"method": "ping"}),
            json!({"jsonrpc": "1.0", "method": "ping"}),
            json!({"jsonrpc": "2.0", "method": 42}),
            json!({"jsonrpc": "2.0", "method": "ping", "id": true}),
            json!({"jsonrpc": "2.0", "method": "ping", "id": {}}),
            json!({"jsonrpc": "2.0", "method": "ping", "id": []}),
            json!({"jsonrpc": "2.0", "method": "ping", "params": 42}),
            json!({"jsonrpc": "2.0", "method": "ping", "params": null}),
        ] {
            let reply = response(value.to_string());
            assert_eq!(reply["jsonrpc"], "2.0");
            assert_eq!(reply["id"], Value::Null);
            assert_eq!(reply["error"]["code"], -32600);
            assert!(reply["error"]["message"].is_string());
        }
    }

    #[test]
    fn notifications_have_no_response() {
        for method in ["ping", "convert", "lookup"] {
            let request = json!({"jsonrpc": "2.0", "method": method});
            assert_eq!(handle_line(request.to_string().as_bytes(), None), None);
        }
    }

    #[test]
    fn blank_lines_are_ignored() {
        for line in ["", " ", "\t\r\n"] {
            assert_eq!(handle_line(line.as_bytes(), None), None);
        }
    }

    #[test]
    fn user_dictionary_rpcs_require_a_configured_path() {
        for method in ["list_user_words", "register_user_word", "delete_user_word"] {
            let reply = response(json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"reading":"よみ","surface":"秘密"}}).to_string());
            assert_eq!(reply["error"]["code"], -32004);
        }
    }
}

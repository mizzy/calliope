use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

fn main() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if let Some(response) = handle_line(&line) {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn handle_line(line: &[u8]) -> Option<String> {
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
    } else {
        error_response(id.clone(), -32601, "Method not found")
    })
}

fn error_response(id: Value, code: i32, message: &'static str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

#[cfg(test)]
mod tests {
    use super::handle_line;
    use serde_json::{Value, json};

    fn response(line: impl AsRef<[u8]>) -> Value {
        serde_json::from_str(&handle_line(line.as_ref()).expect("応答が必要")).unwrap()
    }

    #[test]
    fn ping_echoes_number_id() {
        for id in [json!(0), json!(-7), json!(1.5), json!(u64::MAX)] {
            let request = json!({"jsonrpc": "2.0", "id": id, "method": "ping", "params": {}});
            assert_eq!(
                response(&request.to_string()),
                json!({"jsonrpc": "2.0", "id": id, "result": {}})
            );
        }
    }

    #[test]
    fn ping_echoes_string_id() {
        let id = "確認\n\"1\"";
        let request = json!({"jsonrpc": "2.0", "id": id, "method": "ping"});
        assert_eq!(
            response(&request.to_string()),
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
        let reply = response(r#"{"jsonrpc":"2.0","id":"missing","method":"convert"}"#);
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
                let reply = response(&request.to_string());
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
            let reply = response(&value.to_string());
            assert_eq!(reply["jsonrpc"], "2.0");
            assert_eq!(reply["id"], Value::Null);
            assert_eq!(reply["error"]["code"], -32600);
            assert!(reply["error"]["message"].is_string());
        }
    }

    #[test]
    fn notifications_have_no_response() {
        for method in ["ping", "convert"] {
            let request = json!({"jsonrpc": "2.0", "method": method});
            assert_eq!(handle_line(request.to_string().as_bytes()), None);
        }
    }

    #[test]
    fn blank_lines_are_ignored() {
        for line in ["", " ", "\t\r\n"] {
            assert_eq!(handle_line(line.as_bytes()), None);
        }
    }
}

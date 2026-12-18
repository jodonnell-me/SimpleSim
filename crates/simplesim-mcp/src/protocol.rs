//! The MCP protocol layer: JSON-RPC 2.0, one message per line.

use crate::tools::{self, State};
use crate::{PROTOCOL_VERSION, VERSION};
use serde_json::{Map, Value, json};
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The protocol versions this server understands, newest first. To be checked against
/// the MCP specification.
const SUPPORTED_VERSIONS: [&str; 3] = [PROTOCOL_VERSION, "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// A headless MCP server: one project session and the results of the studies it ran.
///
/// Feed it one line at a time with [`Server::handle_line`], or use [`serve`].
pub struct Server {
    state: State,
}

impl Default for Server {
    fn default() -> Self {
        Self::new()
    }
}

impl Server {
    /// A server holding a new empty project.
    pub fn new() -> Self {
        Self {
            state: State::new(),
        }
    }

    /// Handles one line of input. Returns the reply line (without the newline), or `None`
    /// when no reply is due (a notification, or an empty line). Never panics: a bad
    /// message gets a JSON-RPC error and a failing tool gets an `isError` result.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        let message: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                return Some(
                    error_reply(
                        &Value::Null,
                        PARSE_ERROR,
                        &format!("That is not valid JSON: {e}"),
                    )
                    .to_string(),
                );
            }
        };
        self.handle_message(&message).map(|v| v.to_string())
    }

    fn handle_message(&mut self, message: &Value) -> Option<Value> {
        let Some(obj) = message.as_object() else {
            return Some(error_reply(
                &Value::Null,
                INVALID_REQUEST,
                "A message must be one JSON object (batches are not supported).",
            ));
        };
        let id = obj.get("id").cloned();
        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            // A reply from the client (or junk). Replies need no answer.
            if id.is_some() && (obj.contains_key("result") || obj.contains_key("error")) {
                return None;
            }
            return Some(error_reply(
                &id.unwrap_or(Value::Null),
                INVALID_REQUEST,
                "The message has no \"method\".",
            ));
        };
        let Some(id) = id else {
            // A notification (initialized, cancelled, ...): nothing to answer.
            return None;
        };
        if !matches!(id, Value::String(_) | Value::Number(_)) {
            return Some(error_reply(
                &Value::Null,
                INVALID_REQUEST,
                "The \"id\" must be a string or a number.",
            ));
        }
        let params = obj.get("params").cloned().unwrap_or(Value::Null);
        let reply = match self.dispatch(method, &params) {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, text)) => error_reply(&id, code, &text),
        };
        Some(reply)
    }

    fn dispatch(&mut self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        match method {
            "initialize" => Ok(initialize(params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools::definitions()})),
            "tools/call" => self.call_tool(params),
            other => Err((METHOD_NOT_FOUND, format!("Unknown method '{other}'."))),
        }
    }

    fn call_tool(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((INVALID_PARAMS, "tools/call needs a tool \"name\".".into()))?;
        if !tools::exists(name) {
            return Err((
                INVALID_PARAMS,
                format!("Unknown tool '{name}'. Ask tools/list for the tools."),
            ));
        }
        let empty = Value::Object(Map::new());
        let args = match params.get("arguments") {
            None | Some(Value::Null) => &empty,
            Some(v) => v,
        };
        let outcome = if args.is_object() {
            // A panic would be a bug, but a bug must not end the session.
            catch_unwind(AssertUnwindSafe(|| {
                tools::call(&mut self.state, name, args)
            }))
            .unwrap_or_else(|_| {
                Err("Something went wrong inside SimpleSim while doing that. \
                     The project may be unchanged; check it with project_info."
                    .into())
            })
        } else {
            Err("The tool \"arguments\" must be a JSON object.".into())
        };
        let (ok, message, data) = match outcome {
            Ok((message, data)) => (true, message, data),
            Err(message) => (false, message, Value::Null),
        };
        let reply = json!({"ok": ok, "message": message, "data": data});
        Ok(json!({
            "content": [{"type": "text", "text": reply.to_string()}],
            "isError": !ok,
        }))
    }
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = asked
        .filter(|v| SUPPORTED_VERSIONS.contains(v))
        .unwrap_or(PROTOCOL_VERSION);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "simplesim", "version": VERSION},
        "instructions": "SimpleSim finite element analysis, headless. Start with project_new or \
            project_open, then import_part, set_material, add_fixture, add_load, run_study and \
            results_summary. Every number carries its unit.",
    })
}

fn error_reply(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Runs an MCP session: reads one JSON message per line from `input` until it ends,
/// writes each reply as one line to `output` and flushes it. A line that is not valid
/// UTF-8 gets a parse-error reply and the session goes on. Returns an error only when
/// reading or writing fails.
pub fn serve(input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    let mut server = Server::new();
    for line in input.split(b'\n') {
        let line = line?;
        let reply = match String::from_utf8(line) {
            Ok(text) => server.handle_line(&text),
            Err(_) => Some(
                error_reply(
                    &Value::Null,
                    PARSE_ERROR,
                    "That line is not valid text (UTF-8).",
                )
                .to_string(),
            ),
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_line_that_is_not_utf8_gets_a_parse_error_and_the_session_goes_on() {
        let mut input = Vec::new();
        input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n");
        input.extend_from_slice(b"{\"bad\": \"\xff\xfe\"}\n");
        input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n");
        let mut output = Vec::new();
        serve(input.as_slice(), &mut output).unwrap();
        let replies: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0]["id"], 1);
        assert_eq!(replies[1]["error"]["code"], PARSE_ERROR);
        assert!(replies[1]["id"].is_null());
        assert_eq!(replies[2]["id"], 2);
    }
}

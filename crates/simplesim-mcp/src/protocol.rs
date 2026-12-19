//! The MCP protocol layer: JSON-RPC 2.0, one message per line.

use crate::tools::{self, State, ToolResult};
use crate::{PROTOCOL_VERSION, VERSION};
use serde_json::{Map, Value, json};
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Receiver;

/// The protocol versions this server understands, newest first. To be checked against
/// the MCP specification.
const SUPPORTED_VERSIONS: [&str; 3] = [PROTOCOL_VERSION, "2025-03-26", "2024-11-05"];

pub(crate) const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// What a tool call came to.
pub(crate) enum CallOutcome {
    /// The usual reply: a message and data, or a plain-English failure.
    Done(ToolResult),
    /// A reply with a PNG picture as an image content item.
    Image {
        /// The message and data.
        result: (String, Value),
        /// The PNG bytes.
        png: Vec<u8>,
    },
    /// The picture comes later on this channel; the transport waits for it (never on the
    /// window's thread) and builds the reply with [`picture_reply`].
    WaitPicture {
        /// Where the picture arrives.
        picture: Receiver<Result<Vec<u8>, String>>,
        /// What the picture will show (added to the reply text).
        description: String,
    },
}

/// The methods a server answers; the JSON-RPC rules around them are shared.
pub(crate) trait Dispatch {
    /// The `initialize` result.
    fn initialize(&mut self, params: &Value) -> Value;
    /// The tool list.
    fn definitions(&self) -> Vec<Value>;
    /// Runs one tool; `args` is a JSON object.
    fn call(&mut self, name: &str, args: &Value) -> CallOutcome;
}

/// What a line came to.
pub(crate) enum Handled {
    /// The reply line.
    Reply(String),
    /// A picture is on its way; reply with [`picture_reply`] for `id` when it arrives.
    WaitPicture {
        /// The request id.
        id: Value,
        /// Where the picture comes from.
        picture: Receiver<Result<Vec<u8>, String>>,
        /// What the picture shows (added to the reply text).
        description: String,
    },
}

/// Handles one line. `None` when no reply is due (a notification, or an empty line).
/// Never panics: a bad message gets a JSON-RPC error and a failing tool an `isError` result.
pub(crate) fn handle_line(d: &mut dyn Dispatch, line: &str) -> Option<Handled> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let message: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(Handled::Reply(
                error_reply(
                    &Value::Null,
                    PARSE_ERROR,
                    &format!("That is not valid JSON: {e}"),
                )
                .to_string(),
            ));
        }
    };
    handle_message(d, &message)
}

fn handle_message(d: &mut dyn Dispatch, message: &Value) -> Option<Handled> {
    let reply = |v: Value| Some(Handled::Reply(v.to_string()));
    let Some(obj) = message.as_object() else {
        return reply(error_reply(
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
        return reply(error_reply(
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
        return reply(error_reply(
            &Value::Null,
            INVALID_REQUEST,
            "The \"id\" must be a string or a number.",
        ));
    }
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(d.initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": d.definitions()})),
        "tools/call" => match call_tool(d, &params) {
            Ok(CallOutcome::WaitPicture {
                picture,
                description,
            }) => {
                return Some(Handled::WaitPicture {
                    id,
                    picture,
                    description,
                });
            }
            Ok(outcome) => Ok(outcome_value(outcome)),
            Err(e) => Err(e),
        },
        other => Err((METHOD_NOT_FOUND, format!("Unknown method '{other}'."))),
    };
    reply(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, text)) => error_reply(&id, code, &text),
    })
}

fn call_tool(d: &mut dyn Dispatch, params: &Value) -> Result<CallOutcome, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((INVALID_PARAMS, "tools/call needs a tool \"name\".".into()))?;
    let exists = d
        .definitions()
        .iter()
        .any(|t| t.get("name").and_then(Value::as_str) == Some(name));
    if !exists {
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
    if !args.is_object() {
        return Ok(CallOutcome::Done(Err(
            "The tool \"arguments\" must be a JSON object.".into(),
        )));
    }
    // A panic would be a bug, but a bug must not end the session.
    Ok(
        catch_unwind(AssertUnwindSafe(|| d.call(name, args))).unwrap_or_else(|_| {
            CallOutcome::Done(Err(
                "Something went wrong inside SimpleSim while doing that. \
                 The project may be unchanged; check it with project_info."
                    .into(),
            ))
        }),
    )
}

/// The `tools/call` result for a finished outcome (not `WaitPicture`).
fn outcome_value(outcome: CallOutcome) -> Value {
    match outcome {
        CallOutcome::Done(result) => tool_result(result),
        CallOutcome::Image { result, png } => image_result(result, &png),
        CallOutcome::WaitPicture { .. } => tool_result(Err(
            "Something went wrong inside SimpleSim while doing that.".into(),
        )),
    }
}

/// The `tools/call` result: one text item holding `{ok, message, data}`.
pub(crate) fn tool_result(outcome: ToolResult) -> Value {
    let (ok, message, data) = match outcome {
        Ok((message, data)) => (true, message, data),
        Err(message) => (false, message, Value::Null),
    };
    let reply = json!({"ok": ok, "message": message, "data": data});
    json!({
        "content": [{"type": "text", "text": reply.to_string()}],
        "isError": !ok,
    })
}

/// The usual text item followed by the PNG as an MCP image content item.
fn image_result((message, data): (String, Value), png: &[u8]) -> Value {
    let reply = json!({"ok": true, "message": message, "data": data});
    json!({
        "content": [
            {"type": "text", "text": reply.to_string()},
            {"type": "image", "data": crate::base64::encode(png), "mimeType": "image/png"},
        ],
        "isError": false,
    })
}

/// The reply line for a picture that came later (see [`Handled::WaitPicture`]).
pub(crate) fn picture_reply(
    id: &Value,
    picture: Result<Vec<u8>, String>,
    description: &str,
) -> String {
    let result = match picture {
        Ok(png) => image_result(picture_message(png.len(), description), &png),
        Err(message) => tool_result(Err(message)),
    };
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

/// The message and data that go with a picture of the 3D view.
pub(crate) fn picture_message(bytes: usize, description: &str) -> (String, Value) {
    let message = "A picture of the 3D view as the user sees it now (PNG).";
    (
        if description.is_empty() {
            message.into()
        } else {
            format!("{message} {description}")
        },
        json!({"mime_type": "image/png", "bytes": bytes}),
    )
}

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
        match handle_line(self, line)? {
            Handled::Reply(reply) => Some(reply),
            // The headless tools never wait for a picture.
            Handled::WaitPicture { id, .. } => Some(
                error_reply(
                    &id,
                    INVALID_REQUEST,
                    "This server has no picture to wait for.",
                )
                .to_string(),
            ),
        }
    }
}

impl Dispatch for Server {
    fn initialize(&mut self, params: &Value) -> Value {
        initialize(params)
    }

    fn definitions(&self) -> Vec<Value> {
        tools::definitions()
    }

    fn call(&mut self, name: &str, args: &Value) -> CallOutcome {
        CallOutcome::Done(tools::call(&mut self.state, name, args))
    }
}

/// The protocol version to answer `initialize` with: the client's if this server
/// understands it, else the newest.
pub(crate) fn negotiated_version(params: &Value) -> &'static str {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    SUPPORTED_VERSIONS
        .iter()
        .find(|v| Some(**v) == asked)
        .copied()
        .unwrap_or(PROTOCOL_VERSION)
}

fn initialize(params: &Value) -> Value {
    json!({
        "protocolVersion": negotiated_version(params),
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "simplesim", "version": VERSION},
        "instructions": "SimpleSim finite element analysis, headless. Start with project_new or \
            project_open, then import_part, set_material, add_fixture, add_load, run_study and \
            results_summary. Every number carries its unit.",
    })
}

pub(crate) fn error_reply(id: &Value, code: i64, message: &str) -> Value {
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

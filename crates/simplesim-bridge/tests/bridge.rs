//! The bridge program against no window, and against a test window on a real pipe
//! (issue #191, acceptance test 8).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use simplesim_core::Project;
use simplesim_mcp::live::{self, LiveReply, LiveSession, MemoryHost};
use simplesim_mcp::pipe::Listener;

fn unique(tag: &str) -> String {
    format!("simplesim-b{}-{tag}", std::process::id())
}

/// A running bridge with its standard input and output.
struct Bridge {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Bridge {
    fn start(pipe_name: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_simplesim-bridge"))
            .env("SIMPLESIM_PIPE", pipe_name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
        }
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn ask(&mut self, message: Value) -> Value {
        self.send(&message);
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        assert!(!line.is_empty(), "the bridge ended");
        serde_json::from_str(&line).unwrap()
    }

    fn finish(mut self) {
        drop(self.stdin);
        let status = self.child.wait().unwrap();
        assert!(status.success());
    }
}

fn initialize(id: i64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "initialize",
        "params": {"protocolVersion": "2025-06-18", "clientInfo": {"name": "test-client", "version": "1"}}})
}

fn tool(id: i64, name: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": {}}})
}

fn text(reply: &Value) -> Value {
    serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn version_prints_the_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_simplesim-bridge"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        format!("simplesim-bridge {}", simplesim_bridge::VERSION)
    );
}

#[test]
fn with_simplesim_closed_it_still_answers_and_says_to_open_it() {
    let mut bridge = Bridge::start(&unique("closed"));
    let init = bridge.ask(initialize(1));
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["serverInfo"]["name"], "simplesim");
    assert_eq!(init["result"]["instructions"], live::INSTRUCTIONS);
    // A notification gets no reply: the next reply is for the next request.
    bridge.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    let list = bridge.ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    assert_eq!(list["id"], 2);
    assert_eq!(list["result"]["tools"], json!(live::definitions()));
    let call = bridge.ask(tool(3, "app_status"));
    assert_eq!(call["id"], 3);
    assert_eq!(call["result"]["isError"], true);
    assert_eq!(text(&call)["message"], live::NOT_OPEN);
    let ping = bridge.ask(json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}));
    assert_eq!(ping["result"], json!({}));
    bridge.finish();
}

/// True for the bridge's own ping (sent before a tool call on an older connection).
fn is_probe(line: &str) -> bool {
    line.contains("simplesim-bridge-probe")
}

/// A test window: answers `count` lines with a `LiveSession` on a `MemoryHost`, then closes
/// the connection and stops listening. The bridge's own pings are answered but not
/// counted. Returns the lines it got.
fn test_window(mut listener: Listener, count: usize) -> std::thread::JoinHandle<Vec<String>> {
    std::thread::spawn(move || {
        let mut host = MemoryHost::new(Project::new("Bridge test"));
        let mut got = Vec::new();
        while got.len() < count {
            let stream = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut session = LiveSession::new();
            while got.len() < count {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                if !is_probe(&line) {
                    got.push(line.trim().to_string());
                }
                if let Some(LiveReply::Now(reply)) = session.handle_line(&mut host, &line) {
                    writeln!(writer, "{reply}").unwrap();
                    writer.flush().unwrap();
                }
            }
        }
        got
    })
}

#[test]
fn it_passes_lines_both_ways_and_survives_a_restart_of_simplesim() {
    let name = unique("restart");
    let first = test_window(Listener::bind(&name).unwrap(), 2);
    let mut bridge = Bridge::start(&name);
    let init = bridge.ask(initialize(1));
    assert_eq!(init["result"]["serverInfo"]["name"], "simplesim");
    let status = bridge.ask(tool(2, "app_status"));
    assert_eq!(status["id"], 2);
    assert_eq!(status["result"]["isError"], false, "{status}");
    assert_eq!(text(&status)["data"]["pending_suggestions"], 0);
    let got = first.join().unwrap();
    assert!(live::is_initialize(&got[0]));
    assert!(got[1].contains("app_status"));

    // SimpleSim closes and opens again: the bridge connects again, replays initialize
    // (so the window knows the program) and passes the call on.
    let second = test_window(Listener::bind(&name).unwrap(), 2);
    let status = bridge.ask(tool(3, "app_status"));
    assert_eq!(status["id"], 3);
    assert_eq!(status["result"]["isError"], false, "{status}");
    let got = second.join().unwrap();
    assert!(live::is_initialize(&got[0]), "{got:?}");
    assert!(got[0].contains("test-client"));
    assert!(got[1].contains("\"id\":3"));

    // And when SimpleSim is gone for good, calls say so.
    let call = bridge.ask(tool(4, "app_status"));
    assert_eq!(text(&call)["message"], live::NOT_OPEN);
    bridge.finish();
}

/// A window that, on its first connection, answers every line until one contains
/// `drop_at`, then drops that connection without answering it (as if it failed while
/// working on it, or as if its socket took the write after it had gone). It keeps
/// listening: its second connection is answered normally for `then` lines (the bridge's
/// pings not counted). Returns the lines of each connection.
fn window_that_drops(
    mut listener: Listener,
    drop_at: &'static str,
    then: usize,
) -> std::thread::JoinHandle<(Vec<String>, Vec<String>)> {
    std::thread::spawn(move || {
        let mut host = MemoryHost::new(Project::new("Bridge test"));
        // Serves one connection: stops after a line containing `drop_at` (not answered)
        // or after `limit` counted lines.
        let mut serve = |drop_at: Option<&str>, limit: usize| {
            let stream = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut session = LiveSession::new();
            let mut got = Vec::new();
            while got.len() < limit {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let line = line.trim().to_string();
                if drop_at.is_some_and(|d| line.contains(d)) {
                    got.push(line);
                    break;
                }
                if !is_probe(&line) {
                    got.push(line.clone());
                }
                if let Some(LiveReply::Now(reply)) = session.handle_line(&mut host, &line) {
                    writeln!(writer, "{reply}").unwrap();
                    writer.flush().unwrap();
                }
            }
            got
        };
        let first = serve(Some(drop_at), usize::MAX);
        let second = serve(None, then);
        (first, second)
    })
}

#[test]
fn a_tool_call_the_window_got_but_did_not_answer_is_not_sent_twice() {
    let name = unique("midcall");
    let window = window_that_drops(Listener::bind(&name).unwrap(), "Twice?", 2);
    let mut bridge = Bridge::start(&name);
    bridge.ask(initialize(1));
    let suggest = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "apply_command", "arguments": {"reason": "r",
            "command": {"command": "set_project_name", "name": "Twice?"}}}});
    let reply = bridge.ask(suggest);
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert_eq!(
        text(&reply)["message"],
        simplesim_bridge::CLOSED_BEFORE_ANSWER
    );

    // The next call reaches the window on a new connection, which never sees the
    // unanswered one again.
    let status = bridge.ask(tool(3, "app_status"));
    assert_eq!(status["result"]["isError"], false, "{status}");
    let (first, second) = window.join().unwrap();
    assert_eq!(first.len(), 2, "{first:?}");
    assert!(first[1].contains("Twice?"));
    assert!(live::is_initialize(&second[0]), "{second:?}");
    assert!(second[1].contains("app_status"), "{second:?}");
    assert!(
        !second.iter().any(|l| l.contains("Twice?")),
        "sent twice: {second:?}"
    );
    bridge.finish();
}

#[test]
fn a_request_that_changes_nothing_is_sent_again_after_a_lost_answer() {
    let name = unique("safe");
    let window = window_that_drops(Listener::bind(&name).unwrap(), "tools/list", 2);
    let mut bridge = Bridge::start(&name);
    bridge.ask(initialize(1));
    let reply = bridge.ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["result"]["tools"], json!(live::definitions()));
    let (first, second) = window.join().unwrap();
    assert!(first[1].contains("tools/list"));
    // Sent again on the new connection, after the replayed initialize.
    assert!(live::is_initialize(&second[0]), "{second:?}");
    assert!(second[1].contains("tools/list"), "{second:?}");
    bridge.finish();
}

#[test]
fn a_tool_call_on_a_connection_that_no_longer_answers_goes_to_a_fresh_one() {
    // The old connection takes the bridge's ping but never answers it (as a closed
    // window's socket can): the call must still reach the window, once.
    let name = unique("probe");
    let window = window_that_drops(Listener::bind(&name).unwrap(), "simplesim-bridge-probe", 2);
    let mut bridge = Bridge::start(&name);
    bridge.ask(initialize(1));
    let reply = bridge.ask(
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "apply_command", "arguments": {"reason": "r",
            "command": {"command": "set_project_name", "name": "Once"}}}}),
    );
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let (first, second) = window.join().unwrap();
    assert!(is_probe(&first[1]), "{first:?}");
    assert!(!first.iter().any(|l| l.contains("Once")), "{first:?}");
    assert!(live::is_initialize(&second[0]), "{second:?}");
    assert!(second[1].contains("Once"), "{second:?}");
    assert_eq!(second.len(), 2, "{second:?}");
    bridge.finish();
}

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

/// A test window: answers `count` lines with a `LiveSession` on a `MemoryHost`, then closes
/// the connection and stops listening. Returns the lines it got.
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
                got.push(line.trim().to_string());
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

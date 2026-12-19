//! The bridge between an AI program and the open SimpleSim window.
//!
//! The AI program (Claude Desktop, Claude Code) starts `simplesim-bridge` from one
//! settings line and talks MCP to it over standard input and output. The bridge passes
//! each line to the window through the private local pipe ([`simplesim_mcp::pipe`]) and
//! passes the window's reply back. No network port is used.
//!
//! When SimpleSim is not open, the bridge still answers `initialize`, `ping` and
//! `tools/list` itself, and answers tool calls with "SimpleSim is not open". It tries to
//! connect again for every message; after connecting again it first replays the program's
//! `initialize` (and drops that reply), so the window knows the program's name.
//!
//! Only replies are written to standard output; notes go to standard error.

use std::io::{self, BufRead, BufReader, Write};

use simplesim_mcp::live;
use simplesim_mcp::pipe::{self, Stream};

/// Crate version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// An open connection to the window.
struct Connection {
    reader: BufReader<Stream>,
    writer: Stream,
}

impl Connection {
    fn open(name: &str) -> io::Result<Self> {
        let writer = pipe::connect(name)?;
        let reader = BufReader::new(writer.try_clone()?);
        Ok(Self { reader, writer })
    }

    /// Sends one line; reads one reply line if one is due.
    fn exchange(&mut self, line: &str, expect_reply: bool) -> Result<Option<String>, Failure> {
        writeln!(self.writer, "{}", line.trim_end())
            .and_then(|()| self.writer.flush())
            .map_err(Failure::NotSent)?;
        if !expect_reply {
            return Ok(None);
        }
        let mut reply = String::new();
        match self.reader.read_line(&mut reply) {
            Ok(0) => Err(Failure::NoAnswer(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "SimpleSim closed the connection.",
            ))),
            Ok(_) => Ok(Some(reply.trim_end().to_string())),
            Err(e) => Err(Failure::NoAnswer(e)),
        }
    }
}

/// How an exchange failed.
enum Failure {
    /// Writing failed: the window never got the line, so it may be sent again.
    NotSent(io::Error),
    /// The line went out but no answer came back: the window may have acted on it.
    NoAnswer(io::Error),
}

/// The reply to a tool call the window may have received but did not answer.
pub const CLOSED_BEFORE_ANSWER: &str =
    "SimpleSim closed before it answered. Check list_suggestions, then try again.";

/// The bridge's state between lines.
struct Bridge {
    name: String,
    connection: Option<Connection>,
    /// The program's `initialize`, replayed after connecting again.
    initialize: Option<String>,
}

impl Bridge {
    /// Passes `line` to the window, connecting (again) if needed. A tool call on an older
    /// connection is preceded by a ping, so a window that has gone is noticed before the
    /// call is sent. If the old connection
    /// turns out to be gone, the line is sent once more on a fresh one, but only when the
    /// window cannot have acted on it: it was not sent at all, or it changes nothing
    /// (`initialize`, `ping`, `tools/list`). A tool call that went out without an answer
    /// gets [`CLOSED_BEFORE_ANSWER`] instead, so a suggestion is never made twice.
    /// `Err` means no window: answer offline.
    fn forward(&mut self, line: &str) -> io::Result<Option<String>> {
        let expect = live::expects_reply(line);
        let safe = live::is_safe_to_resend(line);
        let mut last_error = None;
        for _ in 0..2 {
            let fresh = self.connection.is_none();
            if fresh {
                let mut c = Connection::open(&self.name)?;
                if let Some(init) = &self.initialize
                    && !live::is_initialize(line)
                {
                    c.exchange(init, true).map_err(|f| match f {
                        Failure::NotSent(e) | Failure::NoAnswer(e) => e,
                    })?;
                }
                eprintln!("simplesim-bridge: connected to SimpleSim");
                self.connection = Some(c);
            }
            let Some(c) = self.connection.as_mut() else {
                break;
            };
            // Before a call that must not be sent twice, check with a ping that an older
            // connection still answers (a closed window's socket can still take a write).
            // A fresh connection has just answered the replayed initialize.
            if !fresh
                && !safe
                && let Err(Failure::NotSent(e) | Failure::NoAnswer(e)) = c.exchange(PROBE, true)
            {
                eprintln!("simplesim-bridge: lost SimpleSim ({e})");
                self.connection = None;
                last_error = Some(e);
                continue;
            }
            match c.exchange(line, expect) {
                Ok(reply) => return Ok(reply),
                Err(Failure::NoAnswer(e)) if !safe => {
                    eprintln!("simplesim-bridge: SimpleSim closed before it answered ({e})");
                    self.connection = None;
                    return Ok(live::tool_error_reply(line, CLOSED_BEFORE_ANSWER));
                }
                Err(Failure::NotSent(e) | Failure::NoAnswer(e)) => {
                    eprintln!("simplesim-bridge: lost SimpleSim ({e})");
                    self.connection = None;
                    last_error = Some(e);
                }
            }
        }
        Err(last_error.unwrap_or_else(|| io::Error::other("not connected")))
    }
}

/// The bridge's own ping, sent on an older connection before a tool call; its answer is
/// not passed on.
const PROBE: &str = r#"{"jsonrpc":"2.0","id":"simplesim-bridge-probe","method":"ping"}"#;

/// Runs the bridge: reads MCP lines from `input` until it ends, writes each reply as one
/// line to `output`. `name` is the pipe name ([`pipe::default_name`]). Fails only when
/// reading `input` or writing `output` fails.
pub fn run(input: impl BufRead, mut output: impl Write, name: &str) -> io::Result<()> {
    let mut bridge = Bridge {
        name: name.to_string(),
        connection: None,
        initialize: None,
    };
    for raw in input.split(b'\n') {
        let raw = raw?;
        let Ok(line) = String::from_utf8(raw) else {
            writeln!(output, "{}", live::not_text_reply())?;
            output.flush()?;
            continue;
        };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match bridge.forward(&line) {
            Ok(reply) => reply,
            Err(_) => live::offline_reply(&line),
        };
        if live::is_initialize(&line) {
            bridge.initialize = Some(line.trim().to_string());
        }
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}

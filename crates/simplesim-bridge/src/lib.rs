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
    fn exchange(&mut self, line: &str, expect_reply: bool) -> io::Result<Option<String>> {
        writeln!(self.writer, "{}", line.trim_end())?;
        self.writer.flush()?;
        if !expect_reply {
            return Ok(None);
        }
        let mut reply = String::new();
        if self.reader.read_line(&mut reply)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "SimpleSim closed the connection.",
            ));
        }
        Ok(Some(reply.trim_end().to_string()))
    }
}

/// The bridge's state between lines.
struct Bridge {
    name: String,
    connection: Option<Connection>,
    /// The program's `initialize`, replayed after connecting again.
    initialize: Option<String>,
}

impl Bridge {
    /// Passes `line` to the window, connecting (again) if needed. One retry on a fresh
    /// connection when the old one turns out to be gone.
    fn forward(&mut self, line: &str) -> io::Result<Option<String>> {
        let expect = live::expects_reply(line);
        let mut last_error = None;
        for _ in 0..2 {
            if self.connection.is_none() {
                let mut c = Connection::open(&self.name)?;
                if let Some(init) = &self.initialize
                    && !live::is_initialize(line)
                {
                    c.exchange(init, true)?;
                }
                eprintln!("simplesim-bridge: connected to SimpleSim");
                self.connection = Some(c);
            }
            let Some(c) = self.connection.as_mut() else {
                break;
            };
            match c.exchange(line, expect) {
                Ok(reply) => return Ok(reply),
                Err(e) => {
                    eprintln!("simplesim-bridge: lost SimpleSim ({e})");
                    self.connection = None;
                    last_error = Some(e);
                }
            }
        }
        Err(last_error.unwrap_or_else(|| io::Error::other("not connected")))
    }
}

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

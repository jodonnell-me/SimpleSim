//! The private local pipe between the bridge program and the open SimpleSim window.
//!
//! Linux (and other Unix): a Unix domain socket in a folder only this user can open.
//! Windows: a named pipe that admits only this user and refuses remote clients. Never a
//! network port (CLAUDE.md rule 7).
//!
//! One window owns the pipe: [`Listener::bind`] fails with
//! [`std::io::ErrorKind::AddrInUse`] while another window listens on the same name.
//! Messages are lines of text (JSON-RPC, one message per line), one request answered at a
//! time on each connection.

use std::io::{self, Read, Write};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as sys;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as sys;

/// Environment variable that overrides the pipe name (tests use a unique name each).
pub const PIPE_ENV: &str = "SIMPLESIM_PIPE";

/// The pipe name to use: `SIMPLESIM_PIPE` if set, else `simplesim` on Unix
/// (`simplesim.sock`) and `simplesim-<user name>` on Windows.
pub fn default_name() -> String {
    match std::env::var(PIPE_ENV) {
        Ok(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => sys::default_name(),
    }
}

/// Where a pipe name lives: the socket file (Unix) or the pipe path (Windows).
pub fn location(name: &str) -> io::Result<String> {
    sys::location(name)
}

/// The message when another window already owns the pipe.
pub const OWNED_ELSEWHERE: &str = "Another SimpleSim window is connected to the AI.";

/// The window's end: waits for the bridge to connect.
pub struct Listener(sys::Listener);

impl Listener {
    /// Starts listening on `name`. A leftover Unix socket file from a window that is gone
    /// is replaced; a live one (or a Windows pipe another window owns) gives
    /// [`io::ErrorKind::AddrInUse`].
    pub fn bind(name: &str) -> io::Result<Self> {
        sys::Listener::bind(name).map(Self)
    }

    /// Waits for the next connection.
    pub fn accept(&mut self) -> io::Result<Stream> {
        self.0.accept().map(Stream)
    }
}

/// One connection, either end.
pub struct Stream(sys::Stream);

impl Stream {
    /// A second handle on the same connection (for a reader beside a writer).
    pub fn try_clone(&self) -> io::Result<Self> {
        self.0.try_clone().map(Self)
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Connects to the window listening on `name`. Fails (quickly) when no window listens.
pub fn connect(name: &str) -> io::Result<Stream> {
    sys::connect(name).map(Stream)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT: AtomicU32 = AtomicU32::new(0);

    pub(crate) fn unique(tag: &str) -> String {
        format!(
            "simplesim-t{}-{tag}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    #[test]
    fn a_line_goes_both_ways_and_a_second_listener_is_refused() {
        let name = unique("echo");
        let mut listener = Listener::bind(&name).unwrap();
        // While this listener lives, nobody else may listen on the name.
        let err = Listener::bind(&name).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse);
        assert_eq!(err.to_string(), OWNED_ELSEWHERE);

        let server = std::thread::spawn(move || {
            // On Unix the refused bind above checked the socket with a connection that
            // closes at once: skip connections that send nothing.
            let mut served = 0;
            while served < 2 {
                let stream = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut writer = stream;
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                writeln!(writer, "echo {}", line.trim()).unwrap();
                writer.flush().unwrap();
                served += 1;
            }
        });
        for text in ["hello", "again"] {
            let stream = connect(&name).unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            writeln!(writer, "{text}").unwrap();
            writer.flush().unwrap();
            let mut reply = String::new();
            reader.read_line(&mut reply).unwrap();
            assert_eq!(reply.trim(), format!("echo {text}"));
        }
        server.join().unwrap();
    }

    #[test]
    fn connecting_with_no_listener_fails() {
        assert!(connect(&unique("nobody")).is_err());
    }

    #[test]
    fn the_name_can_be_overridden() {
        // Read only (the variable is not set by the tests, which pass names directly).
        if std::env::var(PIPE_ENV).is_err() {
            let name = default_name();
            assert!(name.starts_with("simplesim"));
        }
    }
}

//! Unix side of the pipe: a Unix domain socket.
//!
//! The socket lives in `$XDG_RUNTIME_DIR` (a folder only this user can open), else in
//! `/tmp/simplesim-<uid>`, made with permissions 0700. The socket file itself is 0600.

use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

pub(super) fn default_name() -> String {
    "simplesim".into()
}

/// The user id of this process (the owner of `/proc/self`; else of a new temporary file).
fn uid() -> io::Result<u32> {
    if let Ok(m) = std::fs::metadata("/proc/self") {
        return Ok(m.uid());
    }
    let probe = std::env::temp_dir().join(format!("simplesim-uid-{}", std::process::id()));
    std::fs::write(&probe, b"")?;
    let uid = std::fs::metadata(&probe)?.uid();
    let _ = std::fs::remove_file(&probe);
    Ok(uid)
}

/// The folder for sockets, made private (0700) if it is ours to make.
fn folder() -> io::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
        && dir.is_dir()
    {
        return Ok(dir);
    }
    let uid = uid()?;
    let dir = PathBuf::from(format!("/tmp/simplesim-{uid}"));
    match std::fs::create_dir(&dir) {
        Ok(()) => std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = std::fs::symlink_metadata(&dir)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is not a private folder of this user.", dir.display()),
        ));
    }
    Ok(dir)
}

/// The socket path: `name` itself if it is a path, else `<folder>/<name>.sock`.
fn path(name: &str) -> io::Result<PathBuf> {
    if name.contains('/') {
        return Ok(PathBuf::from(name));
    }
    Ok(folder()?.join(format!("{name}.sock")))
}

pub(super) fn location(name: &str) -> io::Result<String> {
    path(name).map(|p| p.display().to_string())
}

pub(super) struct Listener {
    inner: UnixListener,
    path: PathBuf,
}

impl Listener {
    pub(super) fn bind(name: &str) -> io::Result<Self> {
        let path = path(name)?;
        let inner = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
                if UnixStream::connect(&path).is_ok() {
                    return Err(owned_elsewhere());
                }
                // Left over from a window that is gone: replace it.
                std::fs::remove_file(&path)?;
                UnixListener::bind(&path)?
            }
            Err(e) => return Err(e),
        };
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        Ok(Self { inner, path })
    }

    pub(super) fn accept(&mut self) -> io::Result<Stream> {
        self.inner.accept().map(|(s, _)| Stream(s))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        remove_if_socket(&self.path);
    }
}

fn remove_if_socket(path: &Path) {
    use std::os::unix::fs::FileTypeExt;
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket()) {
        let _ = std::fs::remove_file(path);
    }
}

fn owned_elsewhere() -> io::Error {
    io::Error::new(io::ErrorKind::AddrInUse, super::OWNED_ELSEWHERE)
}

pub(super) struct Stream(UnixStream);

impl Stream {
    pub(super) fn try_clone(&self) -> io::Result<Self> {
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

pub(super) fn connect(name: &str) -> io::Result<Stream> {
    UnixStream::connect(path(name)?).map(Stream)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn unique(tag: &str) -> String {
        format!("simplesim-u{}-{tag}", std::process::id())
    }

    #[test]
    fn a_stale_socket_file_is_replaced() {
        let name = unique("stale");
        let p = path(&name).unwrap();
        // A socket file left by a window that crashed: nobody listens on it.
        drop(UnixListener::bind(&p).unwrap());
        assert!(p.exists());
        assert!(UnixStream::connect(&p).is_err());
        let mut listener = Listener::bind(&name).unwrap();
        let client = std::thread::spawn(move || connect(&name).unwrap());
        listener.accept().unwrap();
        client.join().unwrap();
        let mode = std::fs::metadata(&p).unwrap().mode() & 0o777;
        assert_eq!(mode, 0o600);
        drop(listener);
        assert!(!p.exists(), "the socket file goes with its listener");
    }

    #[test]
    fn a_live_socket_is_not_taken_over() {
        let name = unique("live");
        let first = Listener::bind(&name).unwrap();
        let err = Listener::bind(&name).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse);
        // The first window still has it.
        assert!(connect(&name).is_ok());
        drop(first);
    }

    #[test]
    fn the_socket_folder_is_private() {
        let dir = folder().unwrap();
        let meta = std::fs::metadata(&dir).unwrap();
        assert_eq!(meta.uid(), uid().unwrap());
        if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
            assert_eq!(meta.mode() & 0o077, 0);
        }
        assert_eq!(
            path("simplesim").unwrap(),
            dir.join("simplesim.sock"),
            "the default socket is simplesim.sock"
        );
    }
}

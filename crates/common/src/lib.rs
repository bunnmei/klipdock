//! Shared types for klipdockd (daemon) and klipdock (UI/CLI).

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::path::PathBuf;

pub mod config;
pub use config::{Config, PasteKeys, PopupPosition};

/// Hard upper bound for a single IPC frame (protects against garbage input).
pub const MAX_FRAME: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Text,
    Image,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Request {
    /// Summaries of all entries, newest first (pinned included).
    List,
    /// Raw bytes (and mime) of an image entry.
    GetImage(u64),
    /// Full text of a text entry.
    GetText(u64),
    /// Put entry on the clipboard; auto-paste if enabled.
    Paste(u64),
    /// Put entry on the clipboard without auto paste.
    Copy(u64),
    Delete(u64),
    TogglePin(u64),
    ClearUnpinned,
    ReloadConfig,
    Status,
    /// Flush history to disk immediately.
    Flush,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EntrySummary {
    pub id: u64,
    pub kind: Kind,
    /// Text preview (truncated) or image description.
    pub preview: String,
    pub pinned: bool,
    /// Unix seconds.
    pub ts: u64,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Status {
    pub version: String,
    pub entries: usize,
    pub image_bytes: u64,
    pub uinput_ok: bool,
    pub uinput_error: Option<String>,
    pub protocol: String,
    pub rss_kb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Response {
    Ok,
    Error(String),
    List(Vec<EntrySummary>),
    Image { mime: String, data: Vec<u8> },
    Text(String),
    Status(Status),
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// `$XDG_RUNTIME_DIR/klipdock.sock`
pub fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache"))
        .join("klipdock.sock")
}

/// `$XDG_CONFIG_HOME/klipdock`
pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("klipdock")
}

/// `$XDG_DATA_HOME/klipdock`
pub fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"))
        .join("klipdock")
}

/// Write a length-prefixed postcard frame.
pub fn write_frame<T: Serialize, W: Write>(w: &mut W, msg: &T) -> io::Result<()> {
    let body = postcard::to_stdvec(msg).map_err(io::Error::other)?;
    w.write_all(&(body.len() as u32).to_le_bytes())?;
    w.write_all(&body)?;
    w.flush()
}

/// Read a length-prefixed postcard frame (blocking).
pub fn read_frame<T: for<'de> Deserialize<'de>, R: Read>(r: &mut R) -> io::Result<T> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    postcard::from_bytes(&buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Client helper: send one request and wait for its response.
pub fn request(req: &Request) -> io::Result<Response> {
    let mut s = std::os::unix::net::UnixStream::connect(socket_path())?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    s.set_write_timeout(Some(std::time::Duration::from_secs(5)))?;
    write_frame(&mut s, req)?;
    read_frame(&mut s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_roundtrip() {
        let msgs = vec![
            Response::List(vec![EntrySummary {
                id: 7,
                kind: Kind::Text,
                preview: "こんにちは".into(),
                pinned: true,
                ts: 123,
                size: 15,
            }]),
            Response::Image { mime: "image/png".into(), data: vec![1, 2, 3] },
            Response::Error("x".into()),
        ];
        for m in msgs {
            let mut buf = Vec::new();
            write_frame(&mut buf, &m).unwrap();
            let back: Response = read_frame(&mut buf.as_slice()).unwrap();
            assert_eq!(back, m);
        }
    }

    #[test]
    fn frame_rejects_oversize() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&(u32::MAX).to_le_bytes());
        assert!(read_frame::<Request, _>(&mut buf.as_slice()).is_err());
    }
}

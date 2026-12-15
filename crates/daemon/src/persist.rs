//! Disk persistence (batched, atomic, 0600).

use crate::store::Store;
use klipdock_common::{data_dir, Config, Kind};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct FileV1 {
    version: u32,
    entries: Vec<PEntry>,
}

#[derive(Serialize, Deserialize)]
struct PEntry {
    kind: Kind,
    mime: String,
    data: Vec<u8>,
    pinned: bool,
    ts: u64,
}

pub fn history_path() -> PathBuf {
    data_dir().join("history.bin")
}

pub fn load(store: &mut Store, path: &Path) -> io::Result<usize> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let file: FileV1 =
        postcard::from_bytes(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if file.version != VERSION {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown history version"));
    }
    let n = file.entries.len();
    for e in file.entries {
        store.push_restored(e.kind, e.mime, e.data, e.pinned, e.ts);
    }
    Ok(n)
}

pub fn save(store: &Store, cfg: &Config, path: &Path) -> io::Result<u64> {
    let file = FileV1 {
        version: VERSION,
        entries: store
            .entries
            .iter()
            .filter(|e| e.persistable(cfg))
            .map(|e| PEntry {
                kind: e.kind,
                mime: e.mime.clone(),
                data: e.data.to_vec(),
                pinned: e.pinned,
                ts: e.ts,
            })
            .collect(),
    };
    let bytes = postcard::to_stdvec(&file).map_err(io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    let tmp = path.with_extension("bin.tmp");
    {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_data()?;
    }
    fs::rename(&tmp, path)?;
    Ok(bytes.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_respects_policy() {
        let dir = std::env::temp_dir().join(format!("klipdock-test-{}", std::process::id()));
        let path = dir.join("history.bin");
        let cfg = Config::default();
        let mut s = Store::default();
        s.add(Kind::Text, "text/plain".into(), "テキスト".as_bytes().to_vec(), &cfg);
        let img = s.add(Kind::Image, "image/png".into(), vec![9; 100], &cfg);
        s.add(Kind::Image, "image/png".into(), vec![8; 100], &cfg); // unpinned image: not saved
        s.toggle_pin(img, &cfg);
        save(&s, &cfg, &path).unwrap();

        let mut s2 = Store::default();
        assert_eq!(load(&mut s2, &path).unwrap(), 2);
        assert_eq!(s2.entries.len(), 2);
        assert!(s2.entries.iter().any(|e| e.pinned && e.kind == Kind::Image));
        assert!(s2.entries.iter().any(|e| e.text() == "テキスト"));
        let _ = fs::remove_dir_all(dir);
    }
}

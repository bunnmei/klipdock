//! In-memory clipboard history.

use klipdock_common::{Config, EntrySummary, Kind};
use std::collections::VecDeque;
use std::sync::Arc;
use xxhash_rust::xxh3::xxh3_64;

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: u64,
    pub kind: Kind,
    pub mime: String,
    pub data: Arc<[u8]>,
    pub hash: u64,
    pub pinned: bool,
    pub ts: u64,
}

impl Entry {
    pub fn summary(&self) -> EntrySummary {
        EntrySummary {
            id: self.id,
            kind: self.kind,
            preview: preview(self),
            pinned: self.pinned,
            ts: self.ts,
            size: self.data.len() as u64,
        }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.data).into_owned()
    }

    /// Whether this entry is written to disk under `cfg`.
    pub fn persistable(&self, cfg: &Config) -> bool {
        self.pinned || (self.kind == Kind::Text && cfg.persist_unpinned_text)
    }
}

const PREVIEW_CHARS: usize = 300;

fn preview(e: &Entry) -> String {
    match e.kind {
        Kind::Text => {
            let s = String::from_utf8_lossy(&e.data[..e.data.len().min(PREVIEW_CHARS * 4)]);
            let mut out: String = s.chars().take(PREVIEW_CHARS).collect();
            if out.len() < s.len() || e.data.len() > PREVIEW_CHARS * 4 {
                out.push('…');
            }
            out
        }
        Kind::Image => {
            let dims = png_dims(&e.data).map(|(w, h)| format!(" {w}×{h}")).unwrap_or_default();
            let fmt = e.mime.strip_prefix("image/").unwrap_or(&e.mime);
            format!("画像{dims} ({fmt}, {})", human_size(e.data.len() as u64))
        }
    }
}

pub fn png_dims(d: &[u8]) -> Option<(u32, u32)> {
    if d.len() >= 24 && &d[..8] == b"\x89PNG\r\n\x1a\n" && &d[12..16] == b"IHDR" {
        let w = u32::from_be_bytes(d[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(d[20..24].try_into().ok()?);
        Some((w, h))
    } else {
        None
    }
}

pub fn human_size(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.1}MB", n as f64 / (1u64 << 20) as f64)
    } else if n >= 1 << 10 {
        format!("{}KB", n >> 10)
    } else {
        format!("{n}B")
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Default)]
pub struct Store {
    /// Newest first.
    pub entries: VecDeque<Entry>,
    pub next_id: u64,
}

impl Store {
    /// Add (or bump) an entry. Returns its id.
    pub fn add(&mut self, kind: Kind, mime: String, data: Vec<u8>, cfg: &Config) -> u64 {
        let hash = xxh3_64(&data) ^ (kind as u64);
        if let Some(pos) = self.entries.iter().position(|e| e.hash == hash && e.kind == kind) {
            let mut e = self.entries.remove(pos).unwrap();
            e.ts = now();
            let id = e.id;
            self.entries.push_front(e);
            return id;
        }
        self.next_id += 1;
        let id = self.next_id;
        self.entries.push_front(Entry {
            id,
            kind,
            mime,
            data: Arc::from(data.into_boxed_slice()),
            hash,
            pinned: false,
            ts: now(),
        });
        self.enforce_limits(cfg);
        id
    }

    /// Insert a restored entry at the back (used when loading from disk, oldest last).
    pub fn push_restored(&mut self, kind: Kind, mime: String, data: Vec<u8>, pinned: bool, ts: u64) {
        let hash = xxh3_64(&data) ^ (kind as u64);
        if self.entries.iter().any(|e| e.hash == hash && e.kind == kind) {
            return;
        }
        self.next_id += 1;
        self.entries.push_back(Entry {
            id: self.next_id,
            kind,
            mime,
            data: Arc::from(data.into_boxed_slice()),
            hash,
            pinned,
            ts,
        });
    }

    pub fn enforce_limits(&mut self, cfg: &Config) {
        // Count limit on unpinned entries.
        let mut unpinned = self.entries.iter().filter(|e| !e.pinned).count();
        while unpinned > cfg.max_items {
            if let Some(pos) = self.entries.iter().rposition(|e| !e.pinned) {
                self.entries.remove(pos);
                unpinned -= 1;
            } else {
                break;
            }
        }
        // Memory budget for unpinned images.
        let budget = cfg.max_image_memory_mb * 1024 * 1024;
        loop {
            let used: u64 = self.unpinned_image_bytes();
            if used <= budget {
                break;
            }
            match self.entries.iter().rposition(|e| !e.pinned && e.kind == Kind::Image) {
                Some(pos) => {
                    self.entries.remove(pos);
                }
                None => break,
            }
        }
        self.entries.shrink_to(self.entries.len() + 4);
    }

    pub fn unpinned_image_bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter(|e| !e.pinned && e.kind == Kind::Image)
            .map(|e| e.data.len() as u64)
            .sum()
    }

    pub fn image_bytes(&self) -> u64 {
        self.entries.iter().filter(|e| e.kind == Kind::Image).map(|e| e.data.len() as u64).sum()
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn delete(&mut self, id: u64) -> bool {
        match self.entries.iter().position(|e| e.id == id) {
            Some(p) => {
                self.entries.remove(p);
                true
            }
            None => false,
        }
    }

    pub fn toggle_pin(&mut self, id: u64, cfg: &Config) -> bool {
        let found = match self.entries.iter_mut().find(|e| e.id == id) {
            Some(e) => {
                e.pinned = !e.pinned;
                true
            }
            None => false,
        };
        if found {
            self.enforce_limits(cfg);
        }
        found
    }

    pub fn clear_unpinned(&mut self) {
        self.entries.retain(|e| e.pinned);
    }

    pub fn summaries(&self) -> Vec<EntrySummary> {
        self.entries.iter().map(Entry::summary).collect()
    }

    /// Fingerprint of everything that would be persisted (to skip redundant writes).
    pub fn persist_fingerprint(&self, cfg: &Config) -> u64 {
        let mut v = Vec::with_capacity(self.entries.len() * 17);
        for e in self.entries.iter().filter(|e| e.persistable(cfg)) {
            v.extend_from_slice(&e.hash.to_le_bytes());
            v.extend_from_slice(&e.ts.to_le_bytes());
            v.push(e.pinned as u8);
        }
        xxh3_64(&v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(max: usize) -> Config {
        Config { max_items: max, max_image_memory_mb: 1, ..Config::default() }
    }

    #[test]
    fn dedup_moves_to_front() {
        let c = cfg(10);
        let mut s = Store::default();
        let a = s.add(Kind::Text, "text/plain".into(), b"a".to_vec(), &c);
        s.add(Kind::Text, "text/plain".into(), b"b".to_vec(), &c);
        let a2 = s.add(Kind::Text, "text/plain".into(), b"a".to_vec(), &c);
        assert_eq!(a, a2);
        assert_eq!(s.entries.len(), 2);
        assert_eq!(s.entries[0].id, a);
    }

    #[test]
    fn count_limit_keeps_pinned() {
        let c = cfg(2);
        let mut s = Store::default();
        let first = s.add(Kind::Text, "t".into(), b"1".to_vec(), &c);
        s.toggle_pin(first, &c);
        for i in 2..10u8 {
            s.add(Kind::Text, "t".into(), vec![b'0' + i], &c);
        }
        assert_eq!(s.entries.len(), 3);
        assert!(s.get(first).is_some());
        assert_eq!(s.entries[0].data.as_ref(), b"9");
    }

    #[test]
    fn image_budget() {
        let c = cfg(100);
        let mut s = Store::default();
        let big = vec![1u8; 700 * 1024];
        let big2 = vec![2u8; 700 * 1024];
        s.add(Kind::Image, "image/png".into(), big, &c);
        s.add(Kind::Image, "image/png".into(), big2, &c);
        assert_eq!(s.entries.len(), 1);
        assert_eq!(s.entries[0].data[0], 2);
        assert!(s.unpinned_image_bytes() <= 1024 * 1024);
    }

    #[test]
    fn preview_truncates() {
        let c = cfg(10);
        let mut s = Store::default();
        let long = "あ".repeat(1000);
        s.add(Kind::Text, "t".into(), long.into_bytes(), &c);
        let p = &s.summaries()[0].preview;
        assert_eq!(p.chars().count(), PREVIEW_CHARS + 1);
        assert!(p.ends_with('…'));
    }

    #[test]
    fn fingerprint_ignores_unpinned_images() {
        let c = cfg(10);
        let mut s = Store::default();
        s.add(Kind::Text, "t".into(), b"x".to_vec(), &c);
        let f1 = s.persist_fingerprint(&c);
        s.add(Kind::Image, "image/png".into(), vec![0; 10], &c);
        assert_eq!(f1, s.persist_fingerprint(&c));
        s.add(Kind::Text, "t".into(), b"y".to_vec(), &c);
        assert_ne!(f1, s.persist_fingerprint(&c));
    }
}

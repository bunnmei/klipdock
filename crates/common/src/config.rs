use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PasteKeys {
    CtrlV,
    CtrlShiftV,
    ShiftInsert,
}

impl PasteKeys {
    pub const ALL: [PasteKeys; 3] = [PasteKeys::CtrlV, PasteKeys::CtrlShiftV, PasteKeys::ShiftInsert];
    pub fn label(self) -> &'static str {
        match self {
            PasteKeys::CtrlV => "Ctrl+V",
            PasteKeys::CtrlShiftV => "Ctrl+Shift+V",
            PasteKeys::ShiftInsert => "Shift+Insert",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PopupPosition {
    Mouse,
    Center,
    /// Do not install a KWin rule; let KWin decide.
    System,
}

impl PopupPosition {
    pub const ALL: [PopupPosition; 3] = [PopupPosition::Mouse, PopupPosition::Center, PopupPosition::System];
    pub fn label(self) -> &'static str {
        match self {
            PopupPosition::Mouse => "マウス位置",
            PopupPosition::Center => "画面中央",
            PopupPosition::System => "KDE に任せる",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Max number of unpinned entries.
    pub max_items: usize,
    /// Total memory budget for unpinned images (MiB).
    pub max_image_memory_mb: u64,
    /// Ignore text larger than this (KiB).
    pub max_text_kb: u64,
    /// Ignore images larger than this (MiB).
    pub max_image_mb: u64,
    pub auto_paste: bool,
    pub paste_keys: PasteKeys,
    pub paste_delay_ms: u64,
    /// Persist unpinned text history to disk (pinned items are always persisted).
    pub persist_unpinned_text: bool,
    /// Minimum seconds between disk writes.
    pub flush_interval_secs: u64,
    /// Skip entries flagged by password managers.
    pub ignore_secrets: bool,
    pub popup_position: PopupPosition,
    /// Global shortcut in KDE notation (e.g. "Meta+V").
    pub shortcut: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_items: 25,
            max_image_memory_mb: 64,
            max_text_kb: 1024,
            max_image_mb: 16,
            auto_paste: true,
            paste_keys: PasteKeys::CtrlV,
            paste_delay_ms: 80,
            persist_unpinned_text: true,
            flush_interval_secs: 300,
            ignore_secrets: true,
            popup_position: PopupPosition::Mouse,
            shortcut: "Meta+V".into(),
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        crate::config_dir().join("config.toml")
    }

    /// Load config; returns defaults if missing or unparsable.
    pub fn load() -> Self {
        match std::fs::read_to_string(Self::path()) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                eprintln!("klipdock: config parse error ({e}), using defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
        .sanitized()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let p = Self::path();
        std::fs::create_dir_all(p.parent().unwrap())?;
        let s = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = p.with_extension("toml.tmp");
        std::fs::write(&tmp, s)?;
        std::fs::rename(tmp, p)
    }

    pub fn sanitized(mut self) -> Self {
        self.max_items = self.max_items.clamp(1, 1000);
        self.max_image_memory_mb = self.max_image_memory_mb.min(4096);
        self.max_text_kb = self.max_text_kb.clamp(1, 64 * 1024);
        self.max_image_mb = self.max_image_mb.clamp(1, 60);
        self.paste_delay_ms = self.paste_delay_ms.min(2000);
        self.flush_interval_secs = self.flush_interval_secs.clamp(10, 86400);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_roundtrip_and_partial() {
        let c = Config::default();
        let s = toml::to_string_pretty(&c).unwrap();
        assert_eq!(toml::from_str::<Config>(&s).unwrap(), c);
        let p: Config = toml::from_str("max_items = 50\npaste_keys = \"shift-insert\"").unwrap();
        assert_eq!(p.max_items, 50);
        assert_eq!(p.paste_keys, PasteKeys::ShiftInsert);
        assert!(p.auto_paste);
    }
}

//! KDE Plasma integration: global shortcut (kglobalaccel over D-Bus), Klipper,
//! KWin window rule, and a backup of every KDE setting klipdock changes.

use crate::gvariant::{self, GV};
use crate::keys;
use klipdock_common::{config_dir, PopupPosition};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

/// Our kglobalaccel component: a `.desktop` service whose `_launch` action runs `klipdock`.
pub const COMPONENT: &str = "klipdock.desktop";
const LAUNCH: &str = "_launch";
/// KGlobalAccel::SetShortcutFlag values.
const SET_PRESENT: u32 = 2;
const NO_AUTOLOADING: u32 = 4;
const KWIN_RULE: &str = "klipdock-popup";
/// Klipper actions that open its history popup.
const KLIPPER_POPUP_ACTIONS: &[&str] = &["show-on-mouse-pos"];

pub type ActionId = Vec<String>;
/// Each key sequence is up to four Qt key codes.
pub type KeySeq = Vec<i64>;

#[derive(Debug, Clone)]
pub struct Conflict {
    pub action: ActionId,
    pub label: String,
}

// ---------------------------------------------------------------- process helpers

fn run(cmd: &str, args: &[String]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| format!("{cmd}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!("{cmd}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

fn accel(method: &str, args: &[String]) -> Result<GV, String> {
    let mut a: Vec<String> = [
        "call",
        "--session",
        "--dest",
        "org.kde.kglobalaccel",
        "--object-path",
        "/kglobalaccel",
        "--method",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    a.push(format!("org.kde.KGlobalAccel.{method}"));
    a.extend_from_slice(args);
    let out = run("gdbus", &a)?;
    gvariant::parse(&out)
}

fn seqs_arg(seqs: &[KeySeq]) -> String {
    if seqs.is_empty() {
        return "@a(ai) []".into();
    }
    let items: Vec<String> = seqs
        .iter()
        .map(|s| {
            let mut v = s.clone();
            v.resize(4, 0);
            format!("([{}],)", v.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", "))
        })
        .collect();
    format!("[{}]", items.join(", "))
}

fn parse_seqs(v: &GV) -> Vec<KeySeq> {
    // Output: (a(ai),)
    v.get(0)
        .map(|arr| {
            arr.items()
                .iter()
                .filter_map(|t| t.get(0))
                .map(|ai| ai.items().iter().filter_map(GV::int).filter(|n| *n != 0).collect::<KeySeq>())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn shortcut_keys(action: &ActionId) -> Result<Vec<KeySeq>, String> {
    accel("shortcutKeys", &[gvariant::str_array(action)]).map(|v| parse_seqs(&v))
}

fn set_foreign(action: &ActionId, seqs: &[KeySeq]) -> Result<(), String> {
    accel("setForeignShortcutKeys", &[gvariant::str_array(action), seqs_arg(seqs)]).map(|_| ())
}

pub fn format_seqs(seqs: &[KeySeq]) -> String {
    seqs.iter()
        .map(|s| s.iter().map(|k| keys::format(*k)).collect::<Vec<_>>().join(", "))
        .collect::<Vec<_>>()
        .join(" / ")
}

// ---------------------------------------------------------------- kconfig helpers

const UNSET: &str = "\u{1}klipdock-unset";

fn read_cfg(file: &str, group: &str, key: &str) -> Option<String> {
    let args: Vec<String> = ["--file", file, "--group", group, "--key", key, "--default", UNSET]
        .iter()
        .map(|s| s.to_string())
        .collect();
    run("kreadconfig6", &args).ok().filter(|s| s != UNSET)
}

fn write_cfg(file: &str, group: &str, key: &str, val: Option<&str>) -> Result<(), String> {
    let mut args: Vec<String> =
        ["--file", file, "--group", group, "--key", key].iter().map(|s| s.to_string()).collect();
    match val {
        Some(v) => args.push(v.to_string()),
        None => args.push("--delete".into()),
    }
    run("kwriteconfig6", &args).map(|_| ())
}

// ---------------------------------------------------------------- backup

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Backup {
    #[serde(default)]
    pub shortcuts: Vec<ShortcutBackup>,
    #[serde(default)]
    pub klipper: Option<KlipperBackup>,
    #[serde(default)]
    pub kwin_rule: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutBackup {
    pub action: ActionId,
    pub keys: Vec<KeySeq>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KlipperBackup {
    pub keep_contents: Option<String>,
    pub max_items: Option<String>,
}

impl Backup {
    fn path() -> PathBuf {
        config_dir().join("kde-backup.json")
    }
    pub fn load() -> Self {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    fn save(&self) -> Result<(), String> {
        let p = Self::path();
        if self.is_empty() {
            let _ = std::fs::remove_file(&p);
            return Ok(());
        }
        std::fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
        let s = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&p, s).map_err(|e| e.to_string())
    }
    pub fn is_empty(&self) -> bool {
        self.shortcuts.is_empty() && self.klipper.is_none() && !self.kwin_rule
    }
    /// Remember the original keys of `action` (only the first time).
    fn remember_shortcut(&mut self, action: &ActionId, keys: &[KeySeq]) {
        if !self.shortcuts.iter().any(|b| &b.action == action) {
            self.shortcuts.push(ShortcutBackup { action: action.clone(), keys: keys.to_vec() });
        }
    }
}

// ---------------------------------------------------------------- our shortcut

pub fn klipdock_action() -> ActionId {
    vec![COMPONENT.into(), LAUNCH.into(), "klipdock".into(), "クリップボード履歴を開く".into()]
}

/// Key sequences currently assigned to klipdock.
pub fn klipdock_keys() -> Result<Vec<KeySeq>, String> {
    shortcut_keys(&klipdock_action())
}

/// Other actions that use `code`.
pub fn conflicts(code: i64) -> Result<Vec<Conflict>, String> {
    let v = accel("globalShortcutsByKey", &[format!("([{code}],)"), "(0,)".into()])?;
    let mut out = Vec::new();
    for info in v.get(0).map(GV::items).unwrap_or_default() {
        // (actionUnique, actionFriendly, componentUnique, componentFriendly, ctxUnique, ctxFriendly, keys, defaults)
        let f = |i: usize| info.get(i).and_then(GV::str).unwrap_or_default().to_string();
        let (action_u, action_f, comp_u, comp_f) = (f(0), f(1), f(2), f(3));
        if comp_u == COMPONENT {
            continue;
        }
        let label = format!("{} — {}", if comp_f.is_empty() { &comp_u } else { &comp_f }, action_f);
        out.push(Conflict { action: vec![comp_u, action_u, comp_f, action_f], label });
    }
    Ok(out)
}

fn desktop_file() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
        .join("applications")
        .join(COMPONENT)
}

/// Install the .desktop entry kglobalaccel launches.
fn ensure_desktop_file() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=klipdock\nGenericName=クリップボード履歴\n\
         Comment=クリップボード履歴を表示して貼り付けます\nExec={}\nIcon=edit-paste\n\
         Terminal=false\nNoDisplay=true\nStartupNotify=false\nX-KDE-StartupNotify=false\n",
        exe.display()
    );
    let path = desktop_file();
    if std::fs::read_to_string(&path).ok().as_deref() == Some(content.as_str()) {
        return Ok(());
    }
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    let _ = run("kbuildsycoca6", &[]);
    Ok(())
}

/// Assign `code` to klipdock. Fails (without touching others) if another action holds it.
pub fn set_klipdock_shortcut(code: i64) -> Result<(), String> {
    let c = conflicts(code)?;
    if !c.is_empty() {
        return Err(format!(
            "{} は次の機能で使われています: {}",
            keys::format(code),
            c.iter().map(|c| c.label.as_str()).collect::<Vec<_>>().join(", ")
        ));
    }
    ensure_desktop_file()?;
    let id = klipdock_action();
    accel("doRegister", &[gvariant::str_array(&id)])?;
    // setForeignShortcutKeys alone leaves the action "not present", and
    // kglobalaccel does not grab keys of inactive actions (only D-Bus invokes work).
    accel(
        "setShortcutKeys",
        &[gvariant::str_array(&id), seqs_arg(&[vec![code]]), format!("uint32 {}", SET_PRESENT | NO_AUTOLOADING)],
    )?;
    let now = klipdock_keys()?;
    if now.iter().any(|s| s.first() == Some(&code)) {
        Ok(())
    } else {
        Err("KDE がショートカットを受け付けませんでした".into())
    }
}

fn clear_klipdock_shortcut() -> Result<(), String> {
    set_foreign(&klipdock_action(), &[])
}

/// Remove `code` from every other action (backing them up), then assign it to klipdock.
pub fn take_over(code: i64) -> Result<usize, String> {
    let list = conflicts(code)?;
    let mut bk = Backup::load();
    for c in &list {
        let cur = shortcut_keys(&c.action)?;
        bk.remember_shortcut(&c.action, &cur);
        bk.save()?;
        let rest: Vec<KeySeq> = cur.into_iter().filter(|s| s.first() != Some(&code)).collect();
        set_foreign(&c.action, &rest)?;
    }
    set_klipdock_shortcut(code)?;
    Ok(list.len())
}

// ---------------------------------------------------------------- Klipper

fn klipper_actions() -> Vec<ActionId> {
    let v = match accel("allActionsForComponent", &[gvariant::str_array(&["plasmashell".to_string()])]) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    v.get(0)
        .map(GV::items)
        .unwrap_or_default()
        .iter()
        .map(|id| id.items().iter().filter_map(GV::str).map(String::from).collect::<ActionId>())
        .filter(|id| id.len() == 4 && KLIPPER_POPUP_ACTIONS.contains(&id[1].as_str()))
        .collect()
}

/// (is any Klipper popup shortcut bound, human readable status)
pub fn klipper_status() -> (bool, String) {
    let acts = klipper_actions();
    if acts.is_empty() {
        return (false, "Klipper のショートカットは見つかりません".into());
    }
    let bound: Vec<String> = acts
        .iter()
        .filter_map(|a| shortcut_keys(a).ok().filter(|k| !k.is_empty()).map(|k| format_seqs(&k)))
        .collect();
    if bound.is_empty() {
        (false, "割り当てなし".into())
    } else {
        (true, format!("現在 {} に割り当て", bound.join(", ")))
    }
}

pub fn unbind_klipper() -> Result<(), String> {
    let mut bk = Backup::load();
    for a in klipper_actions() {
        let cur = shortcut_keys(&a)?;
        if cur.is_empty() {
            continue;
        }
        bk.remember_shortcut(&a, &cur);
        bk.save()?;
        set_foreign(&a, &[])?;
    }
    Ok(())
}

pub fn restore_klipper_shortcut() -> Result<(), String> {
    let mut bk = Backup::load();
    let (klip, rest): (Vec<_>, Vec<_>) =
        bk.shortcuts.drain(..).partition(|b| b.action.first().map(String::as_str) == Some("plasmashell"));
    bk.shortcuts = rest;
    let r = restore_shortcuts(&klip);
    bk.save()?;
    r
}

fn restore_shortcuts(list: &[ShortcutBackup]) -> Result<(), String> {
    // Free the keys from klipdock first, or kglobalaccel refuses them.
    let mine = klipdock_keys().unwrap_or_default();
    let wanted: Vec<i64> = list.iter().flat_map(|b| b.keys.iter().filter_map(|s| s.first().copied())).collect();
    if mine.iter().any(|s| s.first().is_some_and(|k| wanted.contains(k))) {
        clear_klipdock_shortcut()?;
    }
    for b in list {
        set_foreign(&b.action, &b.keys)?;
    }
    Ok(())
}

pub fn klipper_minimized() -> bool {
    read_cfg("klipperrc", "General", "KeepClipboardContents").as_deref() == Some("false")
        && read_cfg("klipperrc", "General", "MaxClipItems").as_deref() == Some("1")
}

pub fn set_klipper_minimized(on: bool) -> Result<(), String> {
    let mut bk = Backup::load();
    if on {
        if bk.klipper.is_none() {
            bk.klipper = Some(KlipperBackup {
                keep_contents: read_cfg("klipperrc", "General", "KeepClipboardContents"),
                max_items: read_cfg("klipperrc", "General", "MaxClipItems"),
            });
            bk.save()?;
        }
        write_cfg("klipperrc", "General", "KeepClipboardContents", Some("false"))?;
        write_cfg("klipperrc", "General", "MaxClipItems", Some("1"))?;
    } else {
        let orig = bk.klipper.take().unwrap_or(KlipperBackup { keep_contents: None, max_items: None });
        write_cfg("klipperrc", "General", "KeepClipboardContents", orig.keep_contents.as_deref())?;
        write_cfg("klipperrc", "General", "MaxClipItems", orig.max_items.as_deref())?;
        bk.save()?;
    }
    Ok(())
}

// ---------------------------------------------------------------- KWin rule

const RULE_KEYS: &[(&str, &str)] = &[
    ("Description", "klipdock ポップアップ"),
    ("wmclass", "klipdock"),
    ("wmclassmatch", "1"),
    ("wmclasscomplete", "false"),
    ("skiptaskbar", "true"),
    ("skiptaskbarrule", "2"),
    ("skippager", "true"),
    ("skippagerrule", "2"),
    ("skipswitcher", "true"),
    ("skipswitcherrule", "2"),
    ("above", "true"),
    ("aboverule", "2"),
];

/// Plasma 6 keeps the rule order in `Order`; older versions used `rules` + `count`.
fn kwin_rule_list() -> Vec<String> {
    read_cfg("kwinrulesrc", "General", "Order")
        .or_else(|| read_cfg("kwinrulesrc", "General", "rules"))
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn write_rule_list(list: &[String]) -> Result<(), String> {
    write_cfg("kwinrulesrc", "General", "Order", Some(&list.join(",")))?;
    // Keep the legacy keys in step if they are still there.
    if read_cfg("kwinrulesrc", "General", "rules").is_some() {
        write_cfg("kwinrulesrc", "General", "count", Some(&list.len().to_string()))?;
        write_cfg("kwinrulesrc", "General", "rules", Some(&list.join(",")))?;
    }
    Ok(())
}

fn kwin_reconfigure() {
    let args: Vec<String> =
        ["call", "--session", "--dest", "org.kde.KWin", "--object-path", "/KWin", "--method", "org.kde.KWin.reconfigure"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    let _ = run("gdbus", &args);
}

/// Install (or remove, for `System`) the KWin rule that places the popup.
pub fn apply_popup_position(pos: PopupPosition) -> Result<(), String> {
    let mut list = kwin_rule_list();
    match pos {
        PopupPosition::System => {
            if list.iter().any(|r| r == KWIN_RULE) {
                remove_kwin_rule()?;
            }
        }
        PopupPosition::Mouse | PopupPosition::Center => {
            let placement = if pos == PopupPosition::Mouse { "7" } else { "5" };
            for (k, v) in RULE_KEYS {
                write_cfg("kwinrulesrc", KWIN_RULE, k, Some(v))?;
            }
            write_cfg("kwinrulesrc", KWIN_RULE, "placement", Some(placement))?;
            write_cfg("kwinrulesrc", KWIN_RULE, "placementrule", Some("2"))?;
            if !list.iter().any(|r| r == KWIN_RULE) {
                list.push(KWIN_RULE.into());
                write_rule_list(&list)?;
            }
            let mut bk = Backup::load();
            if !bk.kwin_rule {
                bk.kwin_rule = true;
                bk.save()?;
            }
            kwin_reconfigure();
        }
    }
    Ok(())
}

fn remove_kwin_rule() -> Result<(), String> {
    for (k, _) in RULE_KEYS.iter().chain([("placement", ""), ("placementrule", "")].iter()) {
        write_cfg("kwinrulesrc", KWIN_RULE, k, None)?;
    }
    let list: Vec<String> = kwin_rule_list().into_iter().filter(|r| r != KWIN_RULE).collect();
    write_rule_list(&list)?;
    let mut bk = Backup::load();
    bk.kwin_rule = false;
    bk.save()?;
    kwin_reconfigure();
    Ok(())
}

// ---------------------------------------------------------------- restore all

/// Undo every KDE change klipdock made. klipdock's own shortcut is removed too when it
/// would collide with a restored one.
pub fn restore_all() -> Result<String, String> {
    let bk = Backup::load();
    let mut notes = Vec::new();
    if !bk.shortcuts.is_empty() {
        restore_shortcuts(&bk.shortcuts)?;
        notes.push("ショートカット");
    }
    if bk.klipper.is_some() {
        set_klipper_minimized(false)?;
        notes.push("Klipper の設定");
    }
    if bk.kwin_rule || kwin_rule_list().iter().any(|r| r == KWIN_RULE) {
        remove_kwin_rule()?;
        notes.push("ウィンドウルール");
    }
    let _ = std::fs::remove_file(Backup::path());
    if notes.is_empty() {
        Ok("元に戻す設定はありませんでした".into())
    } else {
        Ok(format!("{} を元に戻しました", notes.join("・")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seqs_text() {
        assert_eq!(seqs_arg(&[]), "@a(ai) []");
        assert_eq!(seqs_arg(&[vec![0x1000_0056]]), "[([268435542, 0, 0, 0],)]");
        let v = gvariant::parse("([([268435542, 0, 0, 0],), ([16777264, 0, 0, 0],)],)").unwrap();
        assert_eq!(parse_seqs(&v), vec![vec![0x1000_0056], vec![0x0100_0030]]);
        assert_eq!(parse_seqs(&gvariant::parse("(@a(ai) [],)").unwrap()), Vec::<KeySeq>::new());
    }
}

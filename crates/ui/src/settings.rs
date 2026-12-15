//! The settings window (`klipdock settings`).

use crate::{daemon, kde, keys, Settings};
use klipdock_common::{Config, PasteKeys, PopupPosition, Request};
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;
use std::rc::Rc;

struct St {
    /// Config as last loaded/saved; fields the UI does not show are kept from here.
    cfg: Config,
    autostart: bool,
    klipper_min: bool,
}

pub fn run() -> Result<(), String> {
    let ui = Settings::new().map_err(|e| e.to_string())?;
    let _ = slint::set_xdg_app_id("klipdock-settings");

    let cfg = Config::load();
    let st = Rc::new(RefCell::new(St { autostart: daemon::autostart_enabled(), klipper_min: kde::klipper_minimized(), cfg }));
    load_into(&ui, &st.borrow());
    refresh(&ui);

    ui.on_refresh({
        let w = ui.as_weak();
        move || refresh(&w.unwrap())
    });
    ui.on_check_shortcut({
        let w = ui.as_weak();
        move || check_shortcut(&w.unwrap())
    });
    ui.on_apply_shortcut({
        let (w, st) = (ui.as_weak(), st.clone());
        move || {
            let ui = w.unwrap();
            apply_shortcut(&ui, &st, false);
        }
    });
    ui.on_remove_conflicts({
        let (w, st) = (ui.as_weak(), st.clone());
        move || {
            let ui = w.unwrap();
            apply_shortcut(&ui, &st, true);
        }
    });
    ui.on_toggle_klipper_shortcut({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let r = if ui.get_klipper_bound() {
                kde::unbind_klipper().map(|_| "Klipper のショートカットを外しました".to_string())
            } else {
                let had = kde::klipdock_keys().unwrap_or_default();
                kde::restore_klipper_shortcut().map(|_| {
                    if had != kde::klipdock_keys().unwrap_or_default() {
                        "Klipper のショートカットを元に戻しました（同じキーだった klipdock の割り当ては外しました）".into()
                    } else {
                        "Klipper のショートカットを元に戻しました".into()
                    }
                })
            };
            show_result(&ui, r);
            refresh(&ui);
        }
    });
    ui.on_restore_kde({
        let (w, st) = (ui.as_weak(), st.clone());
        move || {
            let ui = w.unwrap();
            show_result(&ui, kde::restore_all());
            // The KWin rule is gone, so "let KDE decide" is now the truth.
            let mut s = st.borrow_mut();
            s.klipper_min = kde::klipper_minimized();
            s.cfg.popup_position = PopupPosition::System;
            let _ = s.cfg.save();
            load_into(&ui, &s);
            drop(s);
            refresh(&ui);
        }
    });
    ui.on_clear_history({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let r = match klipdock_common::request(&Request::ClearUnpinned) {
                Ok(_) => Ok("ピン留め以外の履歴をクリアしました".to_string()),
                Err(e) => Err(format!("デーモンに接続できません: {e}")),
            };
            show_result(&ui, r);
            refresh(&ui);
        }
    });
    ui.on_save({
        let (w, st) = (ui.as_weak(), st.clone());
        move || save(&w.unwrap(), &st)
    });
    ui.on_close_window(|| {
        let _ = slint::quit_event_loop();
    });

    ui.run().map_err(|e| e.to_string())
}

fn load_into(ui: &Settings, st: &St) {
    let c = &st.cfg;
    ui.set_auto_paste(c.auto_paste);
    ui.set_paste_keys_index(PasteKeys::ALL.iter().position(|k| *k == c.paste_keys).unwrap_or(0) as i32);
    ui.set_paste_delay(c.paste_delay_ms as i32);
    ui.set_ignore_secrets(c.ignore_secrets);
    ui.set_autostart(st.autostart);
    ui.set_max_items(c.max_items as i32);
    ui.set_image_mem(c.max_image_memory_mb as i32);
    ui.set_persist_text(c.persist_unpinned_text);
    ui.set_flush_interval(c.flush_interval_secs as i32);
    ui.set_shortcut(c.shortcut.clone().into());
    ui.set_klipper_minimized(st.klipper_min);
    ui.set_popup_position_index(PopupPosition::ALL.iter().position(|p| *p == c.popup_position).unwrap_or(0) as i32);
}

fn from_ui(ui: &Settings, base: &Config) -> Config {
    Config {
        auto_paste: ui.get_auto_paste(),
        paste_keys: PasteKeys::ALL.get(ui.get_paste_keys_index() as usize).copied().unwrap_or(PasteKeys::CtrlV),
        paste_delay_ms: ui.get_paste_delay().max(0) as u64,
        ignore_secrets: ui.get_ignore_secrets(),
        max_items: ui.get_max_items().max(1) as usize,
        max_image_memory_mb: ui.get_image_mem().max(0) as u64,
        persist_unpinned_text: ui.get_persist_text(),
        flush_interval_secs: ui.get_flush_interval().max(10) as u64,
        shortcut: ui.get_shortcut().trim().to_string(),
        popup_position: PopupPosition::ALL
            .get(ui.get_popup_position_index() as usize)
            .copied()
            .unwrap_or(PopupPosition::Mouse),
        ..base.clone()
    }
    .sanitized()
}

fn show_result(ui: &Settings, r: Result<String, String>) {
    ui.set_message(match r {
        Ok(m) => m,
        Err(e) => format!("エラー: {e}"),
    }
    .into());
}

/// Update the read-only status texts.
fn refresh(ui: &Settings) {
    match daemon::status() {
        Ok(s) => {
            ui.set_daemon_status(
                format!(
                    "動作中 (v{}, {}, {} 件, メモリ {:.1} MB)",
                    s.version,
                    s.protocol,
                    s.entries,
                    s.rss_kb as f64 / 1024.0
                )
                .into(),
            );
            ui.set_uinput_status(
                if s.uinput_ok {
                    "使用できます".to_string()
                } else {
                    format!(
                        "使用できません ({})。dist/60-klipdock-uinput.rules を /etc/udev/rules.d/ に入れて再ログインしてください",
                        s.uinput_error.unwrap_or_default()
                    )
                }
                .into(),
            );
        }
        Err(e) => {
            ui.set_daemon_status(format!("停止中 ({e})").into());
            ui.set_uinput_status("デーモンが動いていないため不明".into());
        }
    }
    let (bound, text) = kde::klipper_status();
    ui.set_klipper_bound(bound);
    ui.set_klipper_status(text.into());
    ui.set_has_backup(!kde::Backup::load().is_empty());
    check_shortcut(ui);
}

fn current_assignment() -> String {
    match kde::klipdock_keys() {
        Ok(k) if !k.is_empty() => format!("現在の割り当て: {}", kde::format_seqs(&k)),
        Ok(_) => "まだ割り当てられていません".into(),
        Err(e) => format!("KDE のショートカット設定を読めません: {e}"),
    }
}

fn check_shortcut(ui: &Settings) {
    let text = ui.get_shortcut();
    let Some(code) = keys::parse(&text) else {
        ui.set_has_conflicts(false);
        ui.set_conflicts(SharedString::default());
        ui.set_shortcut_status(
            format!("「{text}」は読み取れません（例: Meta+V）。{}", current_assignment()).into(),
        );
        return;
    };
    match kde::conflicts(code) {
        Ok(c) if !c.is_empty() => {
            ui.set_conflicts(c.iter().map(|c| format!("・{}", c.label)).collect::<Vec<_>>().join("\n").into());
            ui.set_has_conflicts(true);
        }
        Ok(_) => {
            ui.set_conflicts(SharedString::default());
            ui.set_has_conflicts(false);
        }
        Err(e) => {
            ui.set_conflicts(format!("確認できません: {e}").into());
            ui.set_has_conflicts(false);
        }
    }
    ui.set_shortcut_status(current_assignment().into());
}

fn apply_shortcut(ui: &Settings, st: &Rc<RefCell<St>>, take_over: bool) {
    let text = ui.get_shortcut().trim().to_string();
    let Some(code) = keys::parse(&text) else {
        ui.set_message(format!("「{text}」は読み取れません（例: Meta+V）").into());
        return;
    };
    let normalized = keys::format(code);
    let r = if take_over {
        kde::take_over(code).map(|n| format!("{n} 件の割り当てを外し、{normalized} を klipdock に割り当てました"))
    } else {
        kde::set_klipdock_shortcut(code).map(|_| format!("{normalized} を klipdock に割り当てました"))
    };
    if r.is_ok() {
        ui.set_shortcut(normalized.clone().into());
        let mut s = st.borrow_mut();
        if s.cfg.shortcut != normalized {
            s.cfg.shortcut = normalized;
            let _ = s.cfg.save();
        }
    }
    show_result(ui, r);
    refresh(ui);
}

fn save(ui: &Settings, st: &Rc<RefCell<St>>) {
    let mut errors = Vec::new();
    let old = st.borrow().cfg.clone();
    let new = from_ui(ui, &old);

    if let Err(e) = new.save() {
        ui.set_message(format!("エラー: 設定を保存できません: {e}").into());
        return;
    }
    daemon::reload_config();

    if new.popup_position != old.popup_position || (new.popup_position != PopupPosition::System && !kde::Backup::load().kwin_rule) {
        if let Err(e) = kde::apply_popup_position(new.popup_position) {
            errors.push(format!("ウィンドウルール: {e}"));
        }
    }

    let want_auto = ui.get_autostart();
    if want_auto != st.borrow().autostart {
        match daemon::set_autostart(want_auto) {
            Ok(()) => st.borrow_mut().autostart = want_auto,
            Err(e) => errors.push(format!("自動起動: {e}")),
        }
    }

    let want_min = ui.get_klipper_minimized();
    if want_min != st.borrow().klipper_min {
        match kde::set_klipper_minimized(want_min) {
            Ok(()) => st.borrow_mut().klipper_min = want_min,
            Err(e) => errors.push(format!("Klipper: {e}")),
        }
    }

    // Apply the shortcut too if it differs from what KDE has.
    if let Some(code) = keys::parse(&new.shortcut) {
        let assigned = kde::klipdock_keys().unwrap_or_default();
        if !assigned.iter().any(|s| s.first() == Some(&code)) {
            if let Err(e) = kde::set_klipdock_shortcut(code) {
                errors.push(format!("ショートカット: {e}"));
            }
        }
    } else {
        errors.push(format!("ショートカット「{}」は読み取れません", new.shortcut));
    }

    st.borrow_mut().cfg = new;
    load_into(ui, &st.borrow());
    ui.set_message(if errors.is_empty() { "保存しました".into() } else { format!("保存しました。ただし: {}", errors.join(" / ")).into() });
    refresh(ui);
}

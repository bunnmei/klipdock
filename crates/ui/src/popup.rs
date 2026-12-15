//! The history popup (opened by the global shortcut).

use crate::{daemon, Item, Popup};
use klipdock_common::{EntrySummary, Kind, Request, Response};
use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const THUMB_W: u32 = 600;
const THUMB_H: u32 = 180;
const THUMB_AREA: f32 = 90.0;
const TEXT_WIDTH: f32 = 300.0;
const LINE_H: f32 = 17.0;
const MAX_LINES: usize = 4;
/// Wrapped lines shown at most (the text elides beyond this).
const MAX_WRAPPED: usize = 5;
/// Room for the pin and delete buttons stacked on the right.
const MIN_CARD_H: f32 = 74.0;
/// Card chrome: paddings, time label, spacing and the gap below the card.
const CARD_EXTRA: f32 = 10.0 + 4.0 + 15.0 + 10.0 + 6.0;

type Thumbs = Arc<Mutex<HashMap<u64, SharedPixelBuffer<Rgba8Pixel>>>>;

struct App {
    all: Vec<EntrySummary>,
    query: String,
    thumbs: Thumbs,
    requested: std::collections::HashSet<u64>,
    model: Rc<VecModel<Item>>,
}

fn lock_path() -> PathBuf {
    klipdock_common::socket_path().with_file_name("klipdock-popup.sock")
}

pub fn run() -> Result<(), String> {
    // Toggle: if a popup is already open, ask it to close and exit.
    let lock = lock_path();
    if UnixStream::connect(&lock).is_ok() {
        return Ok(());
    }
    let _ = std::fs::remove_file(&lock);
    let listener = UnixListener::bind(&lock).ok();

    let ui = Popup::new().map_err(|e| e.to_string())?;
    let _ = slint::set_xdg_app_id("klipdock");

    if let Some(l) = listener {
        std::thread::spawn(move || {
            if l.accept().is_ok() {
                let _ = slint::invoke_from_event_loop(|| {
                    let _ = slint::quit_event_loop();
                });
            }
        });
    }

    let model = Rc::new(VecModel::<Item>::default());
    ui.set_items(ModelRc::from(model.clone()));
    let app = Rc::new(RefCell::new(App {
        all: Vec::new(),
        query: String::new(),
        thumbs: Arc::default(),
        requested: Default::default(),
        model,
    }));

    let paste_id: Rc<RefCell<Option<u64>>> = Rc::default();

    reload(&ui, &app);

    ui.on_query_changed({
        let (w, app) = (ui.as_weak(), app.clone());
        move |q| {
            let ui = w.unwrap();
            app.borrow_mut().query = q.to_string();
            rebuild(&ui, &app);
            ui.set_current(0);
            ui.invoke_scroll_to_current();
        }
    });
    ui.on_activate({
        let (w, paste_id) = (ui.as_weak(), paste_id.clone());
        move |id| {
            *paste_id.borrow_mut() = Some(id as u64);
            let _ = w.unwrap().hide();
            let _ = slint::quit_event_loop();
        }
    });
    ui.on_toggle_pin({
        let (w, app) = (ui.as_weak(), app.clone());
        move |id| action(&w.unwrap(), &app, Request::TogglePin(id as u64))
    });
    ui.on_remove({
        let (w, app) = (ui.as_weak(), app.clone());
        move |id| action(&w.unwrap(), &app, Request::Delete(id as u64))
    });
    ui.on_clear_all({
        let (w, app) = (ui.as_weak(), app.clone());
        move || action(&w.unwrap(), &app, Request::ClearUnpinned)
    });
    ui.on_open_settings(|| {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("settings").spawn();
        }
        let _ = slint::quit_event_loop();
    });
    ui.on_dismiss(|| {
        let _ = slint::quit_event_loop();
    });

    // Close when the popup loses focus (like Win+V).
    let had_focus = std::cell::Cell::new(false);
    ui.window().on_winit_window_event(move |_, ev| {
        if let winit::event::WindowEvent::Focused(f) = ev {
            if *f {
                had_focus.set(true);
            } else if had_focus.get() {
                let _ = slint::quit_event_loop();
            }
        }
        EventResult::Propagate
    });

    ui.show().map_err(|e| e.to_string())?;
    ui.invoke_focus_search();
    slint::run_event_loop_until_quit().map_err(|e| e.to_string())?;
    let _ = ui.hide();
    drop(ui);
    let _ = std::fs::remove_file(&lock);

    if let Some(id) = paste_id.take() {
        // The daemon waits `paste_delay_ms` so focus can return to the previous window.
        match klipdock_common::request(&Request::Paste(id)) {
            Ok(Response::Error(e)) => return Err(e),
            Err(e) => return Err(e.to_string()),
            _ => {}
        }
    }
    Ok(())
}

fn action(ui: &Popup, app: &Rc<RefCell<App>>, req: Request) {
    match klipdock_common::request(&req) {
        Ok(Response::Error(e)) => ui.set_message(e.into()),
        Err(e) => ui.set_message(format!("デーモンとの通信に失敗しました: {e}").into()),
        Ok(_) => {}
    }
    reload(ui, app);
}

fn reload(ui: &Popup, app: &Rc<RefCell<App>>) {
    match daemon::list() {
        Ok(list) => {
            ui.set_message(SharedString::default());
            ui.set_total(list.len() as i32);
            app.borrow_mut().all = list;
        }
        Err(e) => {
            ui.set_message(e.into());
            ui.set_total(0);
            app.borrow_mut().all.clear();
        }
    }
    rebuild(ui, app);
    ui.invoke_scroll_to_current();
    request_thumbnails(ui, app);
}

fn matches(e: &EntrySummary, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let p = e.preview.to_lowercase();
    q.split_whitespace().all(|w| p.contains(w))
}

fn rebuild(ui: &Popup, app: &Rc<RefCell<App>>) {
    let a = app.borrow();
    let q = a.query.trim().to_lowercase();
    let thumbs = a.thumbs.lock().unwrap();
    let mut y = 0.0f32;
    let items: Vec<Item> = a
        .all
        .iter()
        .filter(|e| matches(e, &q))
        .map(|e| {
            let it = make_item(e, thumbs.get(&e.id), y);
            y += it.h;
            it
        })
        .collect();
    drop(thumbs);
    a.model.set_vec(items);
    let n = a.model.row_count() as i32;
    if ui.get_current() >= n {
        ui.set_current((n - 1).max(0));
    }
}

fn make_item(e: &EntrySummary, thumb: Option<&SharedPixelBuffer<Rgba8Pixel>>, y: f32) -> Item {
    let is_image = e.kind == Kind::Image;
    let (text, h) = if is_image {
        (e.preview.clone(), CARD_EXTRA + THUMB_AREA)
    } else {
        let t = display_text(&e.preview);
        let lines = estimate_lines(&t);
        (t, (CARD_EXTRA + LINE_H * lines as f32).max(MIN_CARD_H))
    };
    Item {
        id: e.id as i32,
        is_image,
        text: text.into(),
        pinned: e.pinned,
        time: relative_time(e.ts).into(),
        thumb: thumb.map(|b| Image::from_rgba8(b.clone())).unwrap_or_default(),
        has_thumb: thumb.is_some(),
        y,
        h,
    }
}

/// Trim surrounding blank lines and expand tabs; keep at most a few lines.
fn display_text(s: &str) -> String {
    let lines: Vec<&str> = s.trim_matches(|c| c == '\n' || c == '\r').lines().collect();
    let mut out: Vec<String> = lines.iter().take(MAX_LINES).map(|l| l.trim_end().replace('\t', "    ")).collect();
    if lines.len() > MAX_LINES {
        if let Some(last) = out.last_mut() {
            last.push('…');
        }
    }
    out.join("\n")
}

fn char_width(c: char) -> f32 {
    let wide = matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF | 0x20000..=0x3FFFD);
    if wide {
        13.0
    } else {
        7.2
    }
}

fn estimate_lines(s: &str) -> usize {
    let n: usize = s
        .lines()
        .map(|l| {
            let w: f32 = l.chars().map(char_width).sum();
            ((w / TEXT_WIDTH).ceil() as usize).max(1)
        })
        .sum();
    n.clamp(1, MAX_WRAPPED)
}

fn relative_time(ts: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let d = now.saturating_sub(ts);
    match d {
        0..=59 => "たった今".into(),
        60..=3599 => format!("{} 分前", d / 60),
        3600..=86399 => format!("{} 時間前", d / 3600),
        86400..=604799 => format!("{} 日前", d / 86400),
        604800..=2591999 => format!("{} 週間前", d / 604800),
        2592000..=31535999 => format!("{} か月前", d / 2592000),
        _ => format!("{} 年前", d / 31536000),
    }
}

/// Fetch and decode image thumbnails off the UI thread.
fn request_thumbnails(ui: &Popup, app: &Rc<RefCell<App>>) {
    let mut a = app.borrow_mut();
    let have: Vec<u64> = a.thumbs.lock().unwrap().keys().copied().collect();
    let todo: Vec<u64> = a
        .all
        .iter()
        .filter(|e| e.kind == Kind::Image && !have.contains(&e.id) && !a.requested.contains(&e.id))
        .map(|e| e.id)
        .collect();
    if todo.is_empty() {
        return;
    }
    a.requested.extend(todo.iter().copied());
    let thumbs = a.thumbs.clone();
    let w = ui.as_weak();
    std::thread::spawn(move || {
        for id in todo {
            let Some(buf) = load_thumb(id) else { continue };
            thumbs.lock().unwrap().insert(id, buf.clone());
            let _ = w.upgrade_in_event_loop(move |ui| set_thumb(&ui, id, buf));
        }
    });
}

fn load_thumb(id: u64) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let data = match klipdock_common::request(&Request::GetImage(id)).ok()? {
        Response::Image { data, .. } => data,
        _ => return None,
    };
    let img = image::load_from_memory(&data).ok()?;
    let img = if img.width() > THUMB_W || img.height() > THUMB_H { img.thumbnail(THUMB_W, THUMB_H) } else { img };
    let rgba = img.into_rgba8();
    Some(SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()))
}

fn set_thumb(ui: &Popup, id: u64, buf: SharedPixelBuffer<Rgba8Pixel>) {
    let items = ui.get_items();
    for i in 0..items.row_count() {
        if let Some(mut it) = items.row_data(i) {
            if it.id as u64 == id {
                it.thumb = Image::from_rgba8(buf);
                it.has_thumb = true;
                items.set_row_data(i, it);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_layout() {
        assert_eq!(display_text("\n\nabc\tx  \n"), "abc    x");
        assert_eq!(display_text("1\n2\n3\n4\n5"), "1\n2\n3\n4…");
        assert_eq!(estimate_lines("a"), 1);
        assert_eq!(estimate_lines(&"あ".repeat(30)), 2);
        assert_eq!(estimate_lines(&"x".repeat(5000)), MAX_WRAPPED);
    }
}

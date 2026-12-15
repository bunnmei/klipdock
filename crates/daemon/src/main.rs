//! klipdockd - tiny clipboard history daemon for Wayland.

mod clipboard;
mod paste;
mod persist;
mod store;

use calloop::generic::Generic;
use calloop::signals::{Signal, Signals};
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction, RegistrationToken};
use calloop_wayland_source::WaylandSource;
use clipboard::Clipboard;
use klipdock_common::{read_frame, socket_path, write_frame, Config, Kind, Request, Response, Status};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use store::Store;
use wayland_client::{globals::registry_queue_init, Connection};

pub struct State {
    pub cfg: Config,
    pub store: Store,
    pub handle: LoopHandle<'static, State>,
    pub cb: Option<Clipboard>,
    pub paster: paste::Paster,
    pub stop: LoopSignal,
    flush_timer: Option<(RegistrationToken, Instant)>,
    last_fingerprint: u64,
    history_path: PathBuf,
}

impl State {
    /// Schedule a batched disk write. `soon` is used for explicit user actions.
    pub fn schedule_flush(&mut self, soon: bool) {
        let secs = if soon { 5 } else { self.cfg.flush_interval_secs };
        let deadline = Instant::now() + Duration::from_secs(secs);
        if let Some((tok, d)) = self.flush_timer {
            if d <= deadline {
                return;
            }
            self.handle.remove(tok);
        }
        let tok = self
            .handle
            .insert_source(Timer::from_deadline(deadline), |_, _, st: &mut State| {
                st.flush_timer = None;
                st.flush();
                TimeoutAction::Drop
            })
            .ok();
        self.flush_timer = tok.map(|t| (t, deadline));
    }

    pub fn flush(&mut self) {
        let fp = self.store.persist_fingerprint(&self.cfg);
        if fp == self.last_fingerprint {
            return;
        }
        match persist::save(&self.store, &self.cfg, &self.history_path) {
            Ok(_) => self.last_fingerprint = fp,
            Err(e) => eprintln!("klipdockd: save failed: {e}"),
        }
    }

    fn set_clipboard(&mut self, id: u64) -> Result<(), String> {
        let e = self.store.get(id).ok_or("no such entry")?;
        let (k, m, d) = (e.kind, e.mime.clone(), e.data.clone());
        let cb = self.cb.as_mut().ok_or("clipboard unavailable")?;
        cb.offer(k, &m, d);
        Ok(())
    }

    fn handle_request(&mut self, req: Request) -> Response {
        match req {
            Request::List => Response::List(self.store.summaries()),
            Request::GetImage(id) => match self.store.get(id) {
                Some(e) if e.kind == Kind::Image => Response::Image { mime: e.mime.clone(), data: e.data.to_vec() },
                _ => Response::Error("no such image".into()),
            },
            Request::GetText(id) => match self.store.get(id) {
                Some(e) if e.kind == Kind::Text => Response::Text(e.text()),
                _ => Response::Error("no such text".into()),
            },
            Request::Copy(id) => match self.set_clipboard(id) {
                Ok(()) => Response::Ok,
                Err(e) => Response::Error(e),
            },
            Request::Paste(id) => {
                if let Err(e) = self.set_clipboard(id) {
                    return Response::Error(e);
                }
                if self.cfg.auto_paste {
                    let delay = Duration::from_millis(self.cfg.paste_delay_ms);
                    let _ = self.handle.insert_source(Timer::from_duration(delay), |_, _, st: &mut State| {
                        if let Err(e) = st.paster.paste(st.cfg.paste_keys) {
                            eprintln!("klipdockd: auto paste failed: {e}");
                        }
                        TimeoutAction::Drop
                    });
                }
                Response::Ok
            }
            Request::Delete(id) => {
                if self.store.delete(id) {
                    self.schedule_flush(true);
                }
                Response::Ok
            }
            Request::TogglePin(id) => {
                if self.store.toggle_pin(id, &self.cfg) {
                    self.schedule_flush(true);
                }
                Response::Ok
            }
            Request::ClearUnpinned => {
                self.store.clear_unpinned();
                self.schedule_flush(true);
                Response::Ok
            }
            Request::ReloadConfig => {
                self.reload_config();
                Response::Ok
            }
            Request::Flush => {
                self.flush();
                Response::Ok
            }
            Request::Status => Response::Status(Status {
                version: env!("CARGO_PKG_VERSION").into(),
                entries: self.store.entries.len(),
                image_bytes: self.store.image_bytes(),
                uinput_ok: self.paster.ok(),
                uinput_error: self.paster.error(),
                protocol: self.cb.as_ref().map(|c| c.protocol).unwrap_or("none").into(),
                rss_kb: rss_kb(),
            }),
        }
    }

    fn reload_config(&mut self) {
        self.cfg = Config::load();
        self.store.enforce_limits(&self.cfg);
        self.schedule_flush(true);
    }

    fn serve(&mut self, mut s: UnixStream) {
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
        let resp = match read_frame::<Request, _>(&mut s) {
            Ok(req) => self.handle_request(req),
            Err(e) => Response::Error(format!("bad request: {e}")),
        };
        let _ = write_frame(&mut s, &resp);
    }
}

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(0)
}

fn bind_socket() -> std::io::Result<UnixListener> {
    let path = socket_path();
    if UnixStream::connect(&path).is_ok() {
        eprintln!("klipdockd: already running ({})", path.display());
        std::process::exit(0);
    }
    let _ = std::fs::remove_file(&path);
    let l = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    l.set_nonblocking(true)?;
    Ok(l)
}

fn main() {
    if let Err(e) = run() {
        eprintln!("klipdockd: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("klipdockd {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let cfg = Config::load();
    let listener = bind_socket()?;

    let mut event_loop: EventLoop<'static, State> = EventLoop::try_new()?;
    let handle = event_loop.handle();

    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<State>(&conn)?;
    let cb = Clipboard::new(conn.clone(), &globals, queue.handle())?;
    eprintln!("klipdockd: using {}", cb.protocol);
    WaylandSource::new(conn, queue).insert(handle.clone()).map_err(|e| e.error)?;

    handle
        .insert_source(Generic::new(listener, Interest::READ, Mode::Level), |_, l, st: &mut State| {
            loop {
                match l.accept() {
                    Ok((s, _)) => st.serve(s),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) => {
                        eprintln!("klipdockd: accept: {e}");
                        break;
                    }
                }
            }
            Ok(PostAction::Continue)
        })
        .map_err(|e| e.error)?;

    handle
        .insert_source(Signals::new(&[Signal::SIGTERM, Signal::SIGINT, Signal::SIGHUP])?, |ev, _, st: &mut State| {
            match ev.signal() {
                Signal::SIGHUP => st.reload_config(),
                _ => st.stop.stop(),
            }
        })
        .map_err(|e| e.error)?;

    let history_path = persist::history_path();
    let mut store = Store::default();
    match persist::load(&mut store, &history_path) {
        Ok(n) if n > 0 => eprintln!("klipdockd: restored {n} entries"),
        Ok(_) => {}
        Err(e) => eprintln!("klipdockd: could not load history: {e}"),
    }
    store.enforce_limits(&cfg);

    let paster = paste::Paster::new();
    if let Some(e) = paster.error() {
        eprintln!("klipdockd: auto paste disabled until uinput is accessible: {e}");
    }

    let mut state = State {
        last_fingerprint: store.persist_fingerprint(&cfg),
        cfg,
        store,
        handle,
        cb: Some(cb),
        paster,
        stop: event_loop.get_signal(),
        flush_timer: None,
        history_path,
    };

    event_loop.run(None, &mut state, |_| {})?;

    state.flush();
    let _ = std::fs::remove_file(socket_path());
    Ok(())
}

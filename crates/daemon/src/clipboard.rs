//! Wayland clipboard monitoring/ownership via ext-data-control-v1 (preferred)
//! or wlr-data-control-unstable-v1.

use crate::State;
use calloop::generic::Generic;
use calloop::timer::{TimeoutAction, Timer};
use calloop::{Interest, Mode, PostAction, RegistrationToken};
use clipv_common::Kind;
use rustix::fd::{AsFd, OwnedFd};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wayland_client::globals::{GlobalList, GlobalListContents};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{event_created_child, Connection, Dispatch, Proxy, QueueHandle};

use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1 as ext_dev, ext_data_control_manager_v1 as ext_mgr,
    ext_data_control_offer_v1 as ext_offer, ext_data_control_source_v1 as ext_src,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1 as wlr_dev, zwlr_data_control_manager_v1 as wlr_mgr,
    zwlr_data_control_offer_v1 as wlr_offer, zwlr_data_control_source_v1 as wlr_src,
};

/// Mime type we add to our own sources so we can ignore our own selection.
pub const MARKER_MIME: &str = "application/x-clipv-owned";
const SECRET_HINT_MIME: &str = "x-kde-passwordManagerHint";

const TEXT_MIMES: [&str; 5] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING", "TEXT"];
const IMAGE_PREF: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/bmp"];

#[derive(Default)]
pub struct OfferData {
    mimes: Mutex<Vec<String>>,
}

pub enum Mgr {
    Ext(ext_mgr::ExtDataControlManagerV1),
    Wlr(wlr_mgr::ZwlrDataControlManagerV1),
}

pub enum Dev {
    Ext(ext_dev::ExtDataControlDeviceV1),
    Wlr(wlr_dev::ZwlrDataControlDeviceV1),
}

#[derive(Clone, PartialEq)]
pub enum Offer {
    Ext(ext_offer::ExtDataControlOfferV1),
    Wlr(wlr_offer::ZwlrDataControlOfferV1),
}

#[derive(Clone, PartialEq)]
pub enum Src {
    Ext(ext_src::ExtDataControlSourceV1),
    Wlr(wlr_src::ZwlrDataControlSourceV1),
}

impl Offer {
    fn mimes(&self) -> Vec<String> {
        let d = match self {
            Offer::Ext(o) => o.data::<OfferData>(),
            Offer::Wlr(o) => o.data::<OfferData>(),
        };
        d.map(|d| d.mimes.lock().unwrap().clone()).unwrap_or_default()
    }
    fn receive(&self, mime: String, fd: rustix::fd::BorrowedFd) {
        match self {
            Offer::Ext(o) => o.receive(mime, fd),
            Offer::Wlr(o) => o.receive(mime, fd),
        }
    }
    fn destroy(&self) {
        match self {
            Offer::Ext(o) => o.destroy(),
            Offer::Wlr(o) => o.destroy(),
        }
    }
}

impl Src {
    fn offer(&self, mime: &str) {
        match self {
            Src::Ext(s) => s.offer(mime.into()),
            Src::Wlr(s) => s.offer(mime.into()),
        }
    }
    fn destroy(&self) {
        match self {
            Src::Ext(s) => s.destroy(),
            Src::Wlr(s) => s.destroy(),
        }
    }
}

/// What we are currently offering as the clipboard owner.
pub struct Offering {
    pub src: Src,
    pub data: Arc<[u8]>,
}

pub struct Clipboard {
    pub conn: Connection,
    pub qh: QueueHandle<State>,
    pub mgr: Mgr,
    pub seat: wl_seat::WlSeat,
    pub dev: Dev,
    /// Offer currently being read.
    pub cur_offer: Option<Offer>,
    pub reading: Option<RegistrationToken>,
    pub read_gen: u64,
    pub offering: Option<Offering>,
    /// True when the latest selection is (or matches) an entry we recorded.
    pub last_recorded: bool,
    pub protocol: &'static str,
}

impl Clipboard {
    pub fn new(conn: Connection, globals: &GlobalList, qh: QueueHandle<State>) -> Result<Self, String> {
        let seat: wl_seat::WlSeat =
            globals.bind(&qh, 1..=9, ()).map_err(|e| format!("wl_seat unavailable: {e}"))?;
        let (mgr, protocol) = match globals.bind::<ext_mgr::ExtDataControlManagerV1, _, _>(&qh, 1..=1, ()) {
            Ok(m) => (Mgr::Ext(m), "ext-data-control-v1"),
            Err(_) => match globals.bind::<wlr_mgr::ZwlrDataControlManagerV1, _, _>(&qh, 1..=2, ()) {
                Ok(m) => (Mgr::Wlr(m), "wlr-data-control-unstable-v1"),
                Err(e) => {
                    return Err(format!(
                        "compositor supports neither ext-data-control-v1 nor wlr-data-control ({e})"
                    ))
                }
            },
        };
        let dev = make_dev(&mgr, &seat, &qh);
        Ok(Self {
            conn,
            qh,
            mgr,
            seat,
            dev,
            cur_offer: None,
            reading: None,
            read_gen: 0,
            offering: None,
            last_recorded: false,
            protocol,
        })
    }

    fn set_selection(&self, src: Option<&Src>) {
        match (&self.dev, src) {
            (Dev::Ext(d), Some(Src::Ext(s))) => d.set_selection(Some(s)),
            (Dev::Ext(d), None) => d.set_selection(None),
            (Dev::Wlr(d), Some(Src::Wlr(s))) => d.set_selection(Some(s)),
            (Dev::Wlr(d), None) => d.set_selection(None),
            _ => {}
        }
    }

    /// Become the clipboard owner offering `data`.
    pub fn offer(&mut self, kind: Kind, mime: &str, data: Arc<[u8]>) {
        let src = match &self.mgr {
            Mgr::Ext(m) => Src::Ext(m.create_data_source(&self.qh, ())),
            Mgr::Wlr(m) => Src::Wlr(m.create_data_source(&self.qh, ())),
        };
        match kind {
            Kind::Text => TEXT_MIMES.iter().for_each(|m| src.offer(m)),
            Kind::Image => src.offer(mime),
        }
        src.offer(MARKER_MIME);
        self.set_selection(Some(&src));
        if let Some(old) = self.offering.replace(Offering { src, data }) {
            old.src.destroy();
        }
        self.last_recorded = true;
        let _ = self.conn.flush();
    }
}

fn make_dev(mgr: &Mgr, seat: &wl_seat::WlSeat, qh: &QueueHandle<State>) -> Dev {
    match mgr {
        Mgr::Ext(m) => Dev::Ext(m.get_data_device(seat, qh, ())),
        Mgr::Wlr(m) => Dev::Wlr(m.get_data_device(seat, qh, ())),
    }
}

fn pick_mime(mimes: &[String]) -> Option<(Kind, String)> {
    for t in TEXT_MIMES {
        if mimes.iter().any(|m| m == t) {
            return Some((Kind::Text, t.to_string()));
        }
    }
    for t in IMAGE_PREF {
        if mimes.iter().any(|m| m == t) {
            return Some((Kind::Image, t.to_string()));
        }
    }
    mimes.iter().find(|m| m.starts_with("image/")).map(|m| (Kind::Image, m.clone()))
}

impl State {
    fn on_selection(&mut self, offer: Option<Offer>) {
        let Some(cb) = self.cb.as_mut() else { return };
        // Cancel any read in flight and drop the previous offer.
        if let Some(tok) = cb.reading.take() {
            self.handle.remove(tok);
        }
        if let Some(old) = cb.cur_offer.take() {
            old.destroy();
        }
        let Some(offer) = offer else {
            // Owner went away (e.g. the app was closed). Keep the clipboard alive
            // with our copy, like Windows does - but only if it is what we recorded.
            if cb.last_recorded {
                if let Some(e) = self.store.entries.front() {
                    let (k, m, d) = (e.kind, e.mime.clone(), e.data.clone());
                    cb.offer(k, &m, d);
                }
            }
            return;
        };
        let mimes = offer.mimes();
        if mimes.iter().any(|m| m == MARKER_MIME) {
            // Our own selection.
            offer.destroy();
            return;
        }
        if self.cfg.ignore_secrets && mimes.iter().any(|m| m == SECRET_HINT_MIME) {
            cb.last_recorded = false;
            offer.destroy();
            return;
        }
        let Some((kind, mime)) = pick_mime(&mimes) else {
            cb.last_recorded = false;
            offer.destroy();
            return;
        };
        let limit = match kind {
            Kind::Text => self.cfg.max_text_kb * 1024,
            Kind::Image => self.cfg.max_image_mb * 1024 * 1024,
        } as usize;

        let (rd, wr) = match rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC | rustix::pipe::PipeFlags::NONBLOCK) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("clipvd: pipe: {e}");
                offer.destroy();
                return;
            }
        };
        offer.receive(mime.clone(), wr.as_fd());
        let _ = cb.conn.flush();
        drop(wr);
        cb.cur_offer = Some(offer);
        cb.read_gen += 1;
        let gen = cb.read_gen;

        let mut buf: Vec<u8> = Vec::new();
        let mut too_big = false;
        let res = self.handle.insert_source(
            Generic::new(rd, Interest::READ, Mode::Level),
            move |_, fd: &mut calloop::generic::NoIoDrop<OwnedFd>, st: &mut State| {
                let mut chunk = [0u8; 16 * 1024];
                loop {
                    match rustix::io::read(fd.as_fd(), &mut chunk) {
                        Ok(0) => {
                            let data = std::mem::take(&mut buf);
                            st.finish_read(gen, kind, mime.clone(), data, too_big);
                            return Ok(PostAction::Remove);
                        }
                        Ok(n) => {
                            if buf.len() + n > limit {
                                too_big = true;
                                buf = Vec::new();
                            }
                            if !too_big {
                                buf.extend_from_slice(&chunk[..n]);
                            }
                        }
                        Err(rustix::io::Errno::AGAIN) => return Ok(PostAction::Continue),
                        Err(rustix::io::Errno::INTR) => continue,
                        Err(e) => {
                            st.finish_read(gen, kind, mime.clone(), Vec::new(), true);
                            eprintln!("clipvd: read error: {e}");
                            return Ok(PostAction::Remove);
                        }
                    }
                }
            },
        );
        match res {
            Ok(tok) => {
                if let Some(cb) = self.cb.as_mut() {
                    cb.reading = Some(tok);
                }
                // Safety net: some sources never close the pipe.
                let _ = self.handle.insert_source(Timer::from_duration(Duration::from_secs(5)), move |_, _, st| {
                    if let Some(cb) = st.cb.as_mut() {
                        if cb.read_gen == gen {
                            if let Some(tok) = cb.reading.take() {
                                st.handle.remove(tok);
                            }
                            if let Some(o) = cb.cur_offer.take() {
                                o.destroy();
                            }
                        }
                    }
                    TimeoutAction::Drop
                });
            }
            Err(e) => eprintln!("clipvd: insert reader: {e}"),
        }
    }

    fn finish_read(&mut self, gen: u64, kind: Kind, mime: String, data: Vec<u8>, too_big: bool) {
        let Some(cb) = self.cb.as_mut() else { return };
        if cb.read_gen != gen {
            return;
        }
        cb.reading = None;
        if let Some(o) = cb.cur_offer.take() {
            o.destroy();
        }
        let empty = match kind {
            Kind::Text => data.iter().all(|b| b.is_ascii_whitespace()),
            Kind::Image => data.is_empty(),
        };
        if too_big || empty {
            cb.last_recorded = false;
            return;
        }
        let data = match kind {
            // Normalize to UTF-8.
            Kind::Text => match String::from_utf8(data) {
                Ok(s) => s.into_bytes(),
                Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned().into_bytes(),
            },
            Kind::Image => data,
        };
        let mime = if kind == Kind::Text { "text/plain;charset=utf-8".to_string() } else { mime };
        cb.last_recorded = true;
        self.store.add(kind, mime, data, &self.cfg);
        self.schedule_flush(false);
    }

    fn on_send(&mut self, src: &Src, mime: String, fd: OwnedFd) {
        let Some(cb) = self.cb.as_ref() else { return };
        let Some(off) = cb.offering.as_ref().filter(|o| &o.src == src) else { return };
        if mime == MARKER_MIME {
            return;
        }
        let data = off.data.clone();
        // Write on a short-lived thread so a slow reader never blocks the loop.
        let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
            if let Ok(fl) = rustix::fs::fcntl_getfl(&fd) {
                let _ = rustix::fs::fcntl_setfl(&fd, fl - rustix::fs::OFlags::NONBLOCK);
            }
            let mut f = std::fs::File::from(fd);
            let _ = f.write_all(&data);
        });
    }

    fn on_cancelled(&mut self, src: Src) {
        if let Some(cb) = self.cb.as_mut() {
            if cb.offering.as_ref().is_some_and(|o| o.src == src) {
                cb.offering = None;
            }
        }
        src.destroy();
    }

    fn on_device_finished(&mut self) {
        if let Some(cb) = self.cb.as_mut() {
            eprintln!("clipvd: data device finished, recreating");
            cb.dev = make_dev(&cb.mgr, &cb.seat, &cb.qh);
        }
    }
}

macro_rules! impl_family {
    ($wrap:ident, $mgr_mod:ident :: $mgr:ident, $dev_mod:ident :: $dev:ident, $offer_mod:ident :: $offer:ident, $src_mod:ident :: $src:ident) => {
        impl Dispatch<$mgr_mod::$mgr, ()> for State {
            fn event(_: &mut Self, _: &$mgr_mod::$mgr, _: $mgr_mod::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }

        impl Dispatch<$dev_mod::$dev, ()> for State {
            fn event(
                state: &mut Self,
                _: &$dev_mod::$dev,
                event: $dev_mod::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $dev_mod::Event::Selection { id } => state.on_selection(id.map(Offer::$wrap)),
                    $dev_mod::Event::PrimarySelection { id } => {
                        if let Some(o) = id {
                            o.destroy();
                        }
                    }
                    $dev_mod::Event::Finished => state.on_device_finished(),
                    _ => {}
                }
            }

            event_created_child!(State, $dev_mod::$dev, [
                $dev_mod::EVT_DATA_OFFER_OPCODE => ($offer_mod::$offer, OfferData::default()),
            ]);
        }

        impl Dispatch<$offer_mod::$offer, OfferData> for State {
            fn event(
                _: &mut Self,
                _: &$offer_mod::$offer,
                event: $offer_mod::Event,
                data: &OfferData,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let $offer_mod::Event::Offer { mime_type } = event {
                    data.mimes.lock().unwrap().push(mime_type);
                }
            }
        }

        impl Dispatch<$src_mod::$src, ()> for State {
            fn event(
                state: &mut Self,
                src: &$src_mod::$src,
                event: $src_mod::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $src_mod::Event::Send { mime_type, fd } => state.on_send(&Src::$wrap(src.clone()), mime_type, fd),
                    $src_mod::Event::Cancelled => state.on_cancelled(Src::$wrap(src.clone())),
                    _ => {}
                }
            }
        }
    };
}

impl_family!(
    Ext,
    ext_mgr::ExtDataControlManagerV1,
    ext_dev::ExtDataControlDeviceV1,
    ext_offer::ExtDataControlOfferV1,
    ext_src::ExtDataControlSourceV1
);
impl_family!(
    Wlr,
    wlr_mgr::ZwlrDataControlManagerV1,
    wlr_dev::ZwlrDataControlDeviceV1,
    wlr_offer::ZwlrDataControlOfferV1,
    wlr_src::ZwlrDataControlSourceV1
);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_preference() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(pick_mime(&v(&["image/png", "text/plain"])).unwrap().0, Kind::Text);
        assert_eq!(pick_mime(&v(&["text/html", "image/jpeg", "image/png"])).unwrap().1, "image/png");
        assert_eq!(pick_mime(&v(&["image/x-foo"])).unwrap().1, "image/x-foo");
        assert!(pick_mime(&v(&["text/uri-list-only"])).is_none());
    }
}

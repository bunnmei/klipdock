//! Auto-paste through a uinput virtual keyboard.

use klipdock_common::PasteKeys;
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode};
use std::thread::sleep;
use std::time::Duration;

pub struct Paster {
    dev: Result<VirtualDevice, String>,
}

fn create() -> Result<VirtualDevice, String> {
    let mut keys = AttributeSet::<KeyCode>::new();
    for k in [KeyCode::KEY_LEFTCTRL, KeyCode::KEY_LEFTSHIFT, KeyCode::KEY_V, KeyCode::KEY_INSERT] {
        keys.insert(k);
    }
    VirtualDevice::builder()
        .and_then(|b| b.name("klipdock virtual keyboard").with_keys(&keys))
        .and_then(|b| b.build())
        .map_err(|e| format!("/dev/uinput: {e}"))
}

impl Paster {
    pub fn new() -> Self {
        Self { dev: create() }
    }

    pub fn ok(&self) -> bool {
        self.dev.is_ok()
    }

    pub fn error(&self) -> Option<String> {
        self.dev.as_ref().err().cloned()
    }

    pub fn paste(&mut self, keys: PasteKeys) -> Result<(), String> {
        if self.dev.is_err() {
            // Permission may have been granted since startup.
            self.dev = create();
            if self.dev.is_ok() {
                // Give libinput a moment to pick up the new device.
                sleep(Duration::from_millis(150));
            }
        }
        let dev = self.dev.as_mut().map_err(|e| e.clone())?;
        let (mods, key): (&[KeyCode], KeyCode) = match keys {
            PasteKeys::CtrlV => (&[KeyCode::KEY_LEFTCTRL], KeyCode::KEY_V),
            PasteKeys::CtrlShiftV => (&[KeyCode::KEY_LEFTCTRL, KeyCode::KEY_LEFTSHIFT], KeyCode::KEY_V),
            PasteKeys::ShiftInsert => (&[KeyCode::KEY_LEFTSHIFT], KeyCode::KEY_INSERT),
        };
        let ev = |k: KeyCode, v: i32| InputEvent::new(EventType::KEY.0, k.code(), v);
        let step = Duration::from_millis(8);
        let r = (|| -> std::io::Result<()> {
            for m in mods {
                dev.emit(&[ev(*m, 1)])?;
                sleep(step);
            }
            dev.emit(&[ev(key, 1)])?;
            sleep(step);
            dev.emit(&[ev(key, 0)])?;
            sleep(step);
            for m in mods.iter().rev() {
                dev.emit(&[ev(*m, 0)])?;
            }
            Ok(())
        })();
        r.map_err(|e| e.to_string())
    }
}

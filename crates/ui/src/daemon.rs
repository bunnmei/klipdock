//! Talking to klipdockd, starting it on demand, and its systemd user unit.

use klipdock_common::{request, EntrySummary, Request, Response, Status};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const UNIT: &str = "klipdockd.service";

fn daemon_exe() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("klipdockd")))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("klipdockd"))
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("systemctl: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(text)
    } else {
        Err(format!("{text}{}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

pub fn unit_path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("systemd/user")
        .join(UNIT)
}

fn unit_known() -> bool {
    systemctl(&["cat", UNIT]).is_ok()
}

/// Write the user unit if none is installed (system-wide or per-user).
fn ensure_unit() -> Result<(), String> {
    if unit_known() {
        return Ok(());
    }
    let content = format!(
        "[Unit]\nDescription=klipdock clipboard history daemon\nPartOf=graphical-session.target\n\
         After=graphical-session.target\n\n[Service]\nExecStart={}\nRestart=on-failure\nRestartSec=2\n\n\
         [Install]\nWantedBy=graphical-session.target\n",
        daemon_exe().display()
    );
    let p = unit_path();
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&p, content).map_err(|e| e.to_string())?;
    systemctl(&["daemon-reload"]).map(|_| ())
}

pub fn autostart_enabled() -> bool {
    systemctl(&["is-enabled", UNIT]).is_ok_and(|s| s == "enabled")
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    if on {
        ensure_unit()?;
        systemctl(&["enable", "--now", UNIT]).map(|_| ())
    } else {
        if !unit_known() {
            return Ok(());
        }
        systemctl(&["disable", UNIT]).map(|_| ())
    }
}

pub fn status() -> Result<Status, String> {
    match request(&Request::Status) {
        Ok(Response::Status(s)) => Ok(s),
        Ok(Response::Error(e)) => Err(e),
        Ok(_) => Err("unexpected response".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// Start klipdockd if it is not answering, then wait briefly for its socket.
pub fn ensure_running() -> Result<(), String> {
    if status().is_ok() {
        return Ok(());
    }
    let via_systemd = unit_known() && systemctl(&["start", UNIT]).is_ok();
    if !via_systemd {
        Command::new(daemon_exe())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("klipdockd を起動できません: {e}"))?;
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1500) {
        if status().is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err("klipdockd が応答しません".into())
}

pub fn list() -> Result<Vec<EntrySummary>, String> {
    let r = match request(&Request::List) {
        Ok(r) => r,
        Err(_) => {
            ensure_running().map_err(|e| format!("デーモン (klipdockd) に接続できません: {e}"))?;
            request(&Request::List).map_err(|e| e.to_string())?
        }
    };
    match r {
        Response::List(v) => Ok(v),
        Response::Error(e) => Err(e),
        _ => Err("unexpected response".into()),
    }
}

pub fn reload_config() {
    let _ = request(&Request::ReloadConfig);
}

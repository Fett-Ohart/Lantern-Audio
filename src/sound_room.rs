// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Room for Lantern Audio's channels in PipeWire, and the way back when
//! PipeWire doesn't start with them.
//!
//! Every device and route needs open files: about 1,700 in PipeWire with
//! all of Lantern's. Most Linux systems start a person's programs with a
//! limit of 1,024, and PipeWire crashes when it runs out, again and again,
//! until systemd gives up and there's no sound at all (seen on a real Mint
//! PC on Dec 25 2026). So a small file in the person's own systemd folder
//! gives PipeWire a higher limit, no password needed, and the channels are
//! only added once systemd says that limit counts.
//!
//! If PipeWire still doesn't come back with the channels, whatever the
//! reason, [`take_away`] removes Lantern's files and [`revive`] starts it as
//! it was.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// The limit asked for, and the least the channels are added with.
const LIMIT: u64 = 65536;
pub const NEED: u64 = 8192;

/// Lantern's file in `<config>/systemd/user/`, for a device file in
/// `<config>/pipewire/pipewire.conf.d/`. None for one kept anywhere else.
pub fn path_for(device_file: &Path) -> Option<PathBuf> {
    // PawOS's sound engine has no such limit, and there's no systemd to ask.
    if cfg!(windows) {
        return None;
    }
    let wp = crate::pw_config::wp_dir(device_file)?;
    let config = wp.parent()?;
    Some(config.join("systemd/user/pipewire.service.d/50-lantern-audio.conf"))
}

fn text() -> String {
    format!(
        "# Made by Lantern Audio. Its channels and mixes need more open files than\n\
         # PipeWire usually may have. Turning off Lantern Audio's sound devices in\n\
         # its Settings removes this file.\n\
         [Service]\nLimitNOFILE={LIMIT}\n"
    )
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let mut all = vec!["--user"];
    all.extend(args);
    crate::sound_graph::run("systemctl", &all, Duration::from_secs(5))
}

/// What `systemctl show` says about PipeWire's service: its limit, if
/// systemd is what runs it.
fn limit_from(shown: &str) -> Option<u64> {
    let get = |k: &str| shown.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('='));
    if !matches!(get("ActiveState")?, "active" | "activating" | "reloading" | "failed") {
        return None;
    }
    match get("LimitNOFILESoft")? {
        "infinity" => Some(u64::MAX),
        n => n.parse().ok(),
    }
}

/// The "Soft" (counts now) or "Hard" (highest it may ask for) limit of the
/// PipeWire that's running.
fn running(which: &str) -> Option<u64> {
    let uid = |d: &Path| std::fs::metadata(d).map(|m| crate::unix::fs::MetadataExt::uid(&m)).ok();
    let me = uid(Path::new("/proc/self"))?;
    std::fs::read_dir("/proc").ok()?.flatten().map(|e| e.path()).find_map(|d| {
        if std::fs::read_to_string(d.join("comm")).ok()?.trim() != "pipewire" || uid(&d) != Some(me) {
            return None;
        }
        limit_in(&std::fs::read_to_string(d.join("limits")).ok()?, which)
    })
}

fn limit_in(limits: &str, which: &str) -> Option<u64> {
    let mut both = limits.lines().find_map(|l| l.strip_prefix("Max open files"))?.split_whitespace();
    let n = both.nth(usize::from(which == "Hard"))?;
    if n == "unlimited" { Some(u64::MAX) } else { n.parse().ok() }
}

/// Make room for the device file at `device_file`. False when PipeWire
/// won't have enough, and then the device file mustn't be written.
pub fn make(device_file: &Path) -> bool {
    let Some(file) = path_for(device_file) else { return true };
    let wrote = match crate::pw_config::write_if_changed(&file, &text()) {
        Ok(w) => w,
        Err(e) => {
            log::warn!("couldn't write {}: {e}", file.display());
            false
        }
    };
    if wrote && let Err(e) = systemctl(&["daemon-reload"]) {
        log::warn!("systemd didn't read the higher limit: {e}");
    }
    let shown = systemctl(&["show", "pipewire.service", "-p", "LimitNOFILESoft", "-p", "ActiveState"]).unwrap_or_default();
    // systemd can't give more than the highest it may give itself, and
    // what it runs has that as its own highest.
    let highest = running("Hard").unwrap_or(u64::MAX);
    let limit = limit_from(&shown).map(|l| l.min(highest)).or_else(|| running("Soft"));
    let ok = limit.is_some_and(|l| l >= NEED);
    if !ok {
        log::warn!("PipeWire may have {limit:?} open files, too few for the channels (they need {NEED})");
    }
    ok
}

/// Take the limit away again, after the device file.
pub fn remove(device_file: &Path) {
    let Some(file) = path_for(device_file) else { return };
    match std::fs::remove_file(&file) {
        Ok(()) => {
            // Only a folder with nothing else in it goes.
            let _ = file.parent().map(std::fs::remove_dir);
            if let Err(e) = systemctl(&["daemon-reload"]) {
                log::warn!("systemd didn't hear the limit is gone: {e}");
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("couldn't remove {}: {e}", file.display()),
    }
}

/// How PipeWire is doing, as systemd sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Health {
    /// It has given up starting it.
    pub failed: bool,
    /// How often it crashed and was started again.
    pub crashes: u32,
    /// Lantern's device file is there.
    pub ours: bool,
}

pub fn health() -> Health {
    let ours = crate::pw_config::config_path().is_some_and(|p| p.exists());
    let service = systemctl(&["show", "pipewire.service", "-p", "ActiveState", "-p", "NRestarts"]).unwrap_or_default();
    let socket = systemctl(&["show", "pipewire.socket", "-p", "ActiveState"]).unwrap_or_default();
    let failed = |s: &str| s.lines().any(|l| l == "ActiveState=failed");
    Health { failed: failed(&service) || failed(&socket), crashes: crashes_in(&service), ours }
}

fn crashes_in(shown: &str) -> u32 {
    shown.lines().find_map(|l| l.strip_prefix("NRestarts=")?.parse().ok()).unwrap_or(0)
}

/// Held while Lantern's device file is written or taken away. True once
/// it was taken away because the sound didn't start with it: then only the
/// person turning the devices on again may write it.
static TAKEN: std::sync::Mutex<bool> = std::sync::Mutex::new(false);

pub fn files() -> std::sync::MutexGuard<'static, bool> {
    TAKEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Take Lantern's devices away because the sound doesn't start with them.
pub fn take_away() -> Result<(), String> {
    let file = crate::pw_config::config_path().ok_or("no settings folder")?;
    let mut taken = files();
    crate::pw_config::remove_at(&file).map_err(|e| e.to_string())?;
    *taken = true;
    Ok(())
}

/// Start the sound again after it stopped for good. `again`: this was done
/// moments ago, so one that runs by now is left alone.
pub fn revive(again: bool) -> Result<(), String> {
    // systemd remembers the failed starts and refuses more until told.
    let _ = systemctl(&["reset-failed", "pipewire.socket", "pipewire.service", "wireplumber.service", "pipewire-pulse.socket", "pipewire-pulse.service"]);
    let started = systemctl(&[if again { "start" } else { "restart" }, "pipewire.socket", "pipewire.service"]);
    // These went down along with it. Not every computer has them all.
    for u in ["wireplumber.service", "pipewire-pulse.socket", "pipewire-pulse.service", "filter-chain.service"] {
        if systemctl(&["is-enabled", u]).is_ok() {
            let _ = systemctl(&["start", u]);
        }
    }
    started.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_is_read_from_systemd_or_from_the_running_program() {
        assert_eq!(limit_from("ActiveState=active\nLimitNOFILESoft=1024\n"), Some(1024));
        assert_eq!(limit_from("LimitNOFILESoft=infinity\nActiveState=active\n"), Some(u64::MAX));
        assert_eq!(limit_from("ActiveState=inactive\nLimitNOFILESoft=65536\n"), None, "systemd doesn't run it here");
        assert_eq!(limit_from(""), None);
        let limits = "Limit                     Soft Limit           Hard Limit           Units\nMax open files            1024                 1048576              files\n";
        assert_eq!((limit_in(limits, "Soft"), limit_in(limits, "Hard")), (Some(1024), Some(1048576)));
        assert_eq!(crashes_in("ActiveState=failed\nNRestarts=5\n"), 5);
        assert_eq!(crashes_in(""), 0);
        assert!(1024 < NEED && NEED <= LIMIT);
    }

    #[test]
    fn the_file_goes_in_the_persons_own_systemd_folder() {
        let p = path_for(Path::new("/h/.config/pipewire/pipewire.conf.d/50-lantern-audio.conf")).unwrap();
        assert_eq!(p, Path::new("/h/.config/systemd/user/pipewire.service.d/50-lantern-audio.conf"));
        assert!(path_for(Path::new("/tmp/x/50-lantern-audio.conf")).is_none());
        assert!(text().contains("[Service]\nLimitNOFILE=65536\n"));
    }

    /// By hand, on a PC with PipeWire: whether there's room for the
    /// channels (LANTERN_ROOM=check), or add them with the usual mixer and
    /// restart the sound (LANTERN_ROOM=add), just as Settings does.
    #[test]
    #[ignore]
    fn live_room_on_this_pc() {
        use crate::sound_graph::Tools;
        let file = crate::pw_config::config_path().unwrap();
        let room = make(&file);
        println!("ROOM {room}");
        if std::env::var("LANTERN_ROOM").as_deref() != Ok("add") {
            return;
        }
        assert!(room);
        let mut real = crate::sound_graph::Real::default();
        let g = crate::sound_graph::parse(&real.dump().unwrap());
        let listen = crate::sound_graph::listening_device(&g, None);
        let mic = g.my_mic().map(|n| n.name.clone());
        crate::pw_config::write_at(&file, &crate::sound_graph::Mixer::default().layout(mic, listen)).unwrap();
        real.restart().unwrap();
        std::thread::sleep(Duration::from_secs(8));
        let there = crate::sound_graph::parse(&real.dump().unwrap()).has_lantern();
        println!("ADDED {there}");
        assert!(there);
    }
}

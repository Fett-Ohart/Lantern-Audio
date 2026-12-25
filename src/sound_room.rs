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
//! reason, [`undo`] takes Lantern's files away and starts it as it was.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// The limit asked for, and the least the channels are added with.
const LIMIT: u64 = 65536;
pub const NEED: u64 = 8192;

/// Lantern's file in `<config>/systemd/user/`, for a device file in
/// `<config>/pipewire/pipewire.conf.d/`. None for one kept anywhere else.
pub fn path_for(device_file: &Path) -> Option<PathBuf> {
    let [loader, _] = crate::pw_config::guard_paths(device_file)?;
    let config = loader.ancestors().nth(3)?;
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
    crate::sound_graph::run("systemctl", &all, Duration::from_secs(10))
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

/// The limit of a PipeWire that runs without systemd.
fn limit_running() -> Option<u64> {
    let uid = |d: &Path| std::fs::metadata(d).map(|m| std::os::unix::fs::MetadataExt::uid(&m)).ok();
    let me = uid(Path::new("/proc/self"))?;
    std::fs::read_dir("/proc").ok()?.flatten().map(|e| e.path()).find_map(|d| {
        if std::fs::read_to_string(d.join("comm")).ok()?.trim() != "pipewire" || uid(&d) != Some(me) {
            return None;
        }
        limit_in(&std::fs::read_to_string(d.join("limits")).ok()?)
    })
}

fn limit_in(limits: &str) -> Option<u64> {
    let soft = limits.lines().find_map(|l| l.strip_prefix("Max open files"))?.split_whitespace().next()?;
    if soft == "unlimited" { Some(u64::MAX) } else { soft.parse().ok() }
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
    let limit = limit_from(&shown).or_else(limit_running);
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

/// PipeWire has given up starting, with Lantern's devices in place.
pub fn stopped() -> bool {
    crate::pw_config::config_path().is_some_and(|p| p.exists())
        && ["pipewire.service", "pipewire.socket"].iter().any(|u| systemctl(&["show", u, "-p", "ActiveState"]).is_ok_and(|s| s.trim() == "ActiveState=failed"))
}

/// Take Lantern's devices away and start the sound as it was.
pub fn undo() -> Result<(), String> {
    let file = crate::pw_config::config_path().filter(|p| p.exists()).ok_or("there are no devices of ours to take away")?;
    crate::pw_config::remove_at(&file).map_err(|e| e.to_string())?;
    // systemd remembers the failed starts and refuses more until told.
    let _ = systemctl(&["reset-failed", "pipewire.socket", "pipewire.service", "wireplumber.service", "pipewire-pulse.socket", "pipewire-pulse.service"]);
    systemctl(&["restart", "pipewire.socket", "pipewire.service"])?;
    // These went down along with it. Not every computer has them all.
    for u in ["wireplumber.service", "pipewire-pulse.socket", "pipewire-pulse.service", "filter-chain.service"] {
        if systemctl(&["is-enabled", u]).is_ok() {
            let _ = systemctl(&["start", u]);
        }
    }
    Ok(())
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
        assert_eq!(limit_in("Limit                     Soft Limit           Hard Limit           Units\nMax open files            1024                 1048576              files\n"), Some(1024));
        assert!(1024 < NEED && NEED <= LIMIT);
    }

    #[test]
    fn the_file_goes_in_the_persons_own_systemd_folder() {
        let p = path_for(Path::new("/h/.config/pipewire/pipewire.conf.d/50-lantern-audio.conf")).unwrap();
        assert_eq!(p, Path::new("/h/.config/systemd/user/pipewire.service.d/50-lantern-audio.conf"));
        assert!(path_for(Path::new("/tmp/x/50-lantern-audio.conf")).is_none());
        assert!(text().contains("[Service]\nLimitNOFILE=65536\n"));
    }
}

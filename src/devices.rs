// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
use anyhow::Result;
use beacn_lib::MaybeFuture;
use beacn_lib::audio::messages::Message as AudioMessage;
use beacn_lib::audio::open_audio_device;
use beacn_lib::controller::open_controller;
use beacn_lib::manager::{
    DeviceLocation, DeviceType, HotPlugMessage, HotPlugThreadManagement, get_beacn_mic_devices,
    get_beacn_mix_create_device, get_beacn_mix_device, get_beacn_studio_devices,
    spawn_hotplug_handler,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub(crate) fn friendly(t: DeviceType) -> &'static str {
    match t {
        DeviceType::BeacnMic => "Beacn Mic",
        DeviceType::BeacnStudio => "Beacn Studio",
        DeviceType::BeacnMix => "Beacn Mix",
        DeviceType::BeacnMixCreate => "Beacn Mix Create",
    }
}

pub(crate) fn find_all() -> Vec<(DeviceLocation, DeviceType)> {
    let mut out = vec![];
    for (locs, t) in [
        (get_beacn_mic_devices().wait(), DeviceType::BeacnMic),
        (get_beacn_studio_devices().wait(), DeviceType::BeacnStudio),
        (get_beacn_mix_device().wait(), DeviceType::BeacnMix),
        (get_beacn_mix_create_device().wait(), DeviceType::BeacnMixCreate),
    ] {
        out.extend(locs.into_iter().map(|l| (l, t)));
    }
    out
}

fn permission_hint() {
    eprintln!(
        "If a device shows up but can't be opened, your user may not have access to it.\n\
         Open Lantern Audio's Devices page and press \"Allow Lantern Audio to use your Beacn gear\"\n\
         (or, from the source code, see packaging/udev/README.md), then unplug and replug the device."
    );
}

/// Is this open error about access (so the udev hint helps), rather than,
/// say, the device being busy in another program? beacn-lib shows USB
/// errors as "USB error: PermissionDenied"; other errors (from the OS) say
/// "Permission denied".
fn is_permission_error(e: &str) -> bool {
    let e = e.to_lowercase();
    e.contains("permissiondenied") || e.contains("permission denied") || e.contains("access denied")
}

/// One connected device, as the window and the `list` command show it.
pub struct FoundDevice {
    pub model: &'static str,
    pub location: String,
    /// Serial and firmware, or why the device couldn't be opened.
    pub detail: Result<(String, String), String>,
}

/// Find every connected Beacn device and read its serial and firmware.
/// Read-only: nothing is written to any device.
pub fn scan() -> Vec<FoundDevice> {
    find_all()
        .into_iter()
        .map(|(loc, t)| {
            let info = match t {
                DeviceType::BeacnMic | DeviceType::BeacnStudio => open_audio_device(loc.clone())
                    .wait()
                    .map(|d| (d.get_serial(), d.get_version().to_string())),
                DeviceType::BeacnMix | DeviceType::BeacnMixCreate => {
                    // No interaction channel: we only want the device's identity here.
                    let (health_tx, _health_rx) = beacn_lib::flume::unbounded();
                    open_controller(loc.clone(), None, health_tx)
                        .wait()
                        .map(|d| (d.get_serial(), d.get_version().to_string()))
                }
            };
            FoundDevice {
                model: friendly(t),
                location: loc.to_string(),
                detail: info.map_err(|e| e.to_string()),
            }
        })
        .collect()
}

pub fn list() -> Result<()> {
    let found = scan();
    if found.is_empty() {
        println!("No Beacn devices found.");
        permission_hint();
        return Ok(());
    }

    for dev in found {
        match dev.detail {
            Ok((serial, version)) => println!(
                "{:<18} at {:<8} serial {serial}  firmware {version}",
                dev.model, dev.location
            ),
            Err(e) => {
                println!("{:<18} at {:<8} could not open: {e}", dev.model, dev.location);
                if is_permission_error(&e) {
                    permission_hint();
                }
            }
        }
    }
    Ok(())
}

pub fn settings() -> Result<()> {
    let mut any = false;
    for (loc, t) in find_all() {
        if !matches!(t, DeviceType::BeacnMic | DeviceType::BeacnStudio) {
            continue;
        }
        any = true;
        let dev = match open_audio_device(loc.clone()).wait() {
            Ok(d) => d,
            Err(e) => {
                println!("{} at {loc}: could not open: {e}", friendly(t));
                if is_permission_error(&e.to_string()) {
                    permission_hint();
                }
                continue;
            }
        };
        println!("== {} at {loc} (firmware {}) ==", friendly(t), dev.get_version());
        // Fetch messages only read values; nothing here writes to the device.
        for msg in AudioMessage::generate_fetch_message(t, dev.get_version()) {
            match dev.handle_message(msg).wait() {
                Ok(value) => println!("  {value:?}"),
                Err(e) => println!("  {msg:?} -> error: {e}"),
            }
        }
    }
    if !any {
        println!("No Beacn Mic or Studio found. (The Mix and Mix Create have no audio settings.)");
    }
    Ok(())
}

/// Where `check settings` keeps the settings as they were, until they're all
/// back.
fn before_file() -> Option<std::path::PathBuf> {
    Some(crate::app_settings::settings_path()?.with_file_name("check-before.json"))
}

fn save_before(path: &std::path::Path, serial: &str, s: &crate::beacn_model::DeviceSettings) -> std::io::Result<()> {
    let j = serde_json::json!({ "kind": s.kind.code(), "serial": serial, "firmware": s.firmware.to_string(), "values": s.values });
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // It names the device's serial: readable by this user only, and never
    // written through a link left in its place.
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(j.to_string().as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// The kept settings and the serial of the device they came from ("" when it
/// wasn't kept).
fn load_before(path: &std::path::Path, kind: crate::device_api::DeviceKind) -> Option<(String, crate::beacn_model::DeviceSettings)> {
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    if j["kind"].as_str()? != kind.code() {
        return None;
    }
    let mut s = crate::beacn_model::DeviceSettings::new(kind, crate::beacn_model::parse_version(j["firmware"].as_str()?)?);
    s.values = j["values"].as_object()?.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    Some((j["serial"].as_str().unwrap_or("").to_string(), s))
}

/// `lantern-audio check [settings|undo]`: the same check as the button on the
/// Devices page, for a helper working on the person's PC. Prints a report
/// that's safe to share. Exit code 1 when something went wrong.
pub fn check(what: &str) -> Result<()> {
    if !matches!(what, "" | "look" | "settings" | "undo") {
        anyhow::bail!("use \"check\", \"check settings\" or \"check undo\"");
    }
    if crate::app_instance::is_running(&crate::app_instance::socket_path()) {
        anyhow::bail!("Lantern Audio is open. Quit it from its tray icon first, then run this again.");
    }
    let mic = find_all().into_iter().find(|(_, t)| matches!(t, DeviceType::BeacnMic | DeviceType::BeacnStudio));
    let Some((loc, t)) = mic else { anyhow::bail!("No Beacn Mic or Studio is plugged in.") };
    let kind = crate::usb_backend::kind_of(t);
    let dev = open_audio_device(loc.clone()).wait().map_err(|e| anyhow::anyhow!("{}", crate::usb_backend::plain_problem(&e)))?;
    let keep = before_file();
    if what == "undo" {
        let path = keep.ok_or_else(|| anyhow::anyhow!("There's no settings folder."))?;
        let (serial, want) = load_before(&path, kind).ok_or_else(|| anyhow::anyhow!("There's nothing to put back."))?;
        if !serial.is_empty() && serial != dev.get_serial() {
            anyhow::bail!("Those settings came from another device. Plug that one in, with no other Beacn Mic or Studio, and run this again.");
        }
        if want.firmware != dev.get_version() {
            anyhow::bail!("The device's firmware has changed since, so its settings weren't touched.");
        }
        let left = crate::gear_check::put_back(&*dev, &want, &mut || {});
        if left.is_empty() {
            let _ = std::fs::remove_file(&path);
            println!("Every setting is back as it was.");
            return Ok(());
        }
        anyhow::bail!("Still different from before: {}.", left.join(", "));
    }
    // An earlier check that never finished: put those settings right first,
    // or they'd be taken for the person's own.
    if what == "settings" && keep.as_ref().is_some_and(|p| p.exists()) {
        anyhow::bail!("An earlier check was cut short. Run \"check undo\" first to put its settings back.");
    }
    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst))?;
    }
    let r = crate::gear_check::run(
        &*dev,
        kind,
        what == "settings",
        &mut |s| match &keep {
            Some(p) => save_before(p, &dev.get_serial(), s).map_err(|e| log::warn!("couldn't keep the settings: {e}")).is_ok(),
            None => false,
        },
        &|| stop.load(Ordering::SeqCst),
        &mut |_| {},
    );
    print!("{}", r.text());
    let target = crate::firmware_backup::Target { id: crate::usb_backend::device_id(&loc), kind, firmware: r.firmware.clone() };
    let ready = crate::firmware_backup::readiness(&target, std::path::Path::new("/sys/bus/usb/devices"));
    println!("note  {}", if ready.report.is_empty() { &ready.text } else { &ready.report });
    if r.tried && r.lines.iter().any(|(_, l)| l == crate::gear_check::BACK) {
        if let Some(p) = &keep {
            let _ = std::fs::remove_file(p);
        }
    }
    println!("{}", r.summary());
    if !r.good() {
        std::process::exit(1);
    }
    Ok(())
}

pub fn watch() -> Result<()> {
    let running = Arc::new(AtomicBool::new(true));
    {
        let running = running.clone();
        ctrlc::set_handler(move || running.store(false, Ordering::SeqCst))?;
    }

    let (hotplug_tx, hotplug_rx) = beacn_lib::flume::unbounded();
    let (mgmt_tx, mgmt_rx) = beacn_lib::flume::unbounded();
    let handle = spawn_hotplug_handler(hotplug_tx, mgmt_rx);

    let (event_tx, event_rx) = beacn_lib::flume::unbounded::<(String, String)>();
    // Keep opened controllers alive so their input keeps flowing.
    let mut controllers = HashMap::new();

    println!("Watching for Beacn devices. Press Ctrl+C to stop.");
    while running.load(Ordering::SeqCst) {
        while let Ok(msg) = hotplug_rx.try_recv() {
            match msg {
                HotPlugMessage::DeviceAttached(loc, t, health) => {
                    println!("+ {} plugged in at {loc}", friendly(t));
                    if matches!(t, DeviceType::BeacnMix | DeviceType::BeacnMixCreate) {
                        let (itx, irx) = beacn_lib::flume::unbounded();
                        match open_controller(loc.clone(), Some(itx), health).wait() {
                            Ok(dev) => {
                                let tx = event_tx.clone();
                                let name = format!("{} {loc}", friendly(t));
                                std::thread::spawn(move || {
                                    while let Ok(i) = irx.recv() {
                                        if tx.send((name.clone(), format!("{i:?}"))).is_err() {
                                            break;
                                        }
                                    }
                                });
                                controllers.insert(loc, dev);
                            }
                            Err(e) => println!("  could not open: {e}"),
                        }
                    }
                }
                HotPlugMessage::DeviceRemoved(loc) => {
                    controllers.remove(&loc);
                    println!("- device at {loc} unplugged");
                }
                HotPlugMessage::ThreadStopped => running.store(false, Ordering::SeqCst),
            }
        }
        while let Ok((who, what)) = event_rx.try_recv() {
            println!("  [{who}] {what}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    // Close devices cleanly before the hotplug thread goes away.
    drop(controllers);
    let _ = mgmt_tx.send(HotPlugThreadManagement::Quit);
    let _ = handle.join();
    println!("Stopped.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_kept_for_undo_say_whose_they_are() {
        use crate::device_api::DeviceKind;
        let path = std::env::temp_dir().join(format!("lantern-before-{}.json", std::process::id()));
        let mut s = crate::beacn_model::DeviceSettings::new(DeviceKind::Mic, beacn_lib::version::VersionNumber(1, 3, 0, 0));
        s.values.insert("x".into(), 1.into());
        save_before(&path, "AB12", &s).unwrap();
        assert_eq!(load_before(&path, DeviceKind::Mic), Some(("AB12".into(), s)));
        assert_eq!(load_before(&path, DeviceKind::Studio), None);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_kept_settings_are_readable_by_this_user_only() {
        use crate::device_api::DeviceKind;
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("lantern-before-mode-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("check-before.json");
        // One left from before, readable by anyone, is replaced.
        std::fs::write(&path, "{}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        // And a link left where the temporary file goes leads nowhere.
        let victim = d.join("victim");
        std::fs::write(&victim, "mine").unwrap();
        std::os::unix::fs::symlink(&victim, path.with_extension("tmp")).unwrap();
        let s = crate::beacn_model::DeviceSettings::new(DeviceKind::Mic, beacn_lib::version::VersionNumber(1, 3, 0, 0));
        save_before(&path, "AB12", &s).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "mine");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_udev_hint_is_only_for_access_errors() {
        // How beacn-lib shows its USB errors.
        let denied = beacn_lib::BeacnError::Usb(beacn_lib::UsbError::PermissionDenied).to_string();
        let busy = beacn_lib::BeacnError::Usb(beacn_lib::UsbError::Busy).to_string();
        assert!(is_permission_error(&denied), "{denied}");
        assert!(!is_permission_error(&busy), "{busy}");
        assert!(!is_permission_error("USB error: Disconnected"));
        assert!(is_permission_error("Permission denied (os error 13)"));
    }
}

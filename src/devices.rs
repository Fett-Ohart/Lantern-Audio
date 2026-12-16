// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
use anyhow::Result;
use beacn_lib::MaybeFuture;
use beacn_lib::audio::messages::Message as AudioMessage;
use beacn_lib::audio::open_audio_device;
use beacn_lib::controller::open_control_device;
use beacn_lib::manager::{
    DeviceLocation, DeviceType, HotPlugMessage, HotPlugThreadManagement, get_beacn_mic_devices,
    get_beacn_mix_create_device, get_beacn_mix_device, get_beacn_studio_devices,
    spawn_hotplug_handler,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn friendly(t: DeviceType) -> &'static str {
    match t {
        DeviceType::BeacnMic => "Beacn Mic",
        DeviceType::BeacnStudio => "Beacn Studio",
        DeviceType::BeacnMix => "Beacn Mix",
        DeviceType::BeacnMixCreate => "Beacn Mix Create",
    }
}

fn find_all() -> Vec<(DeviceLocation, DeviceType)> {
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
                    open_control_device(loc.clone(), None, health_tx)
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
                        match open_control_device(loc.clone(), Some(itx), health).wait() {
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

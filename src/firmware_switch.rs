// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! EXPERIMENTAL: switch a device into the standard USB firmware mode (DFU),
//! read its firmware twice, and switch it back, for a firmware backup.
//!
//! The project owner said yes to the switch on Dec 16 2026 ("Add the
//! switch"), marked Experimental, with a plain warning that a device may
//! need unplugging if it gets stuck. Putting firmware back (download,
//! clear-status, abort) is in `firmware_restore.rs`, which uses the same
//! switch; nothing here sends those, or any vendor request.
//!
//! What can reach a device, all of it here and in `firmware_backup.rs`:
//! - GETSTATUS and UPLOAD, the two DFU reads ([`DfuRead`]);
//! - DETACH (DFU request 0, no data), which asks the device to restart into
//!   firmware mode, and, sent in firmware mode, to restart back into normal
//!   mode (how XMOS-based USB audio devices leave it; checked Dec 16 2026 in
//!   XMOS's DFU guide);
//! - a USB port reset, the standard way to restart a DFU device, used when
//!   a device says it doesn't restart by itself, and to bring it back when
//!   DETACH alone didn't.
//!
//! None of these change what is stored on the device. The risk is that a
//! device doesn't come back by itself; unplugging it and plugging it back in
//! restarts it in normal mode, and the window says so.
//!
//! Upstream checked Dec 16 2026: beacn-lib and beacn-utility have no way to
//! read firmware or switch modes, and nobody has published how Beacn gear
//! does it. Real Beacn gear may not show the standard firmware mode at all
//! while it runs; then nothing is sent and the window says why.
//!
//! A device's address changes when it restarts, but the USB port it's
//! plugged into doesn't, so everything here follows the port ([`Spot`]) and
//! never touches a device on any other port.

use crate::firmware_backup::{self as fw, BackupError, DfuCaps, DfuPort, NoRead, PortError};
use std::sync::atomic::{AtomicBool, Ordering};

/// Where a device is plugged in. Real gear: the name Linux gives the port
/// in /sys (like `1-2.3`). Simulated gear: `sim-` and its serial.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Spot(pub String);

/// What is on a port right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Nothing (unplugged, or restarting).
    Gone,
    /// The device in its normal mode, with what it says about firmware
    /// mode, if anything.
    Normal(Option<DfuCaps>),
    /// The device in firmware mode.
    FirmwareMode(DfuCaps),
}

/// The only things that can be done to a device to switch it, besides the
/// two reads. Neither changes what's stored on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nudge {
    /// DFU DETACH (request 0): a class request to the firmware-mode
    /// interface, with the time the device should wait for a reset and no
    /// data.
    Detach { interface: u8, timeout_ms: u16 },
    /// A USB port reset.
    Reset,
}

impl Nudge {
    /// bRequest for DETACH.
    pub const DETACH: u8 = 0;
}

/// USB as the switch sees it. The app uses [`SysUsb`] for real gear and
/// [`SimUsb`] for simulated gear; tests use made-up ones.
pub trait Usb {
    fn look(&mut self, spot: &Spot) -> Look;
    fn nudge(&mut self, spot: &Spot, n: Nudge) -> Result<(), BackupError>;
    fn open(&mut self, spot: &Spot, caps: &DfuCaps) -> Result<Box<dyn DfuPort>, BackupError>;
    /// Wait this long (the made-up ones only pretend to).
    fn wait(&mut self, ms: u64);
}

/// How long to wait for a device to show up in firmware mode.
pub const SWITCH_WAIT_MS: u64 = 10_000;
/// How long to wait for it to come back after DETACH, before a reset.
pub const DETACH_BACK_MS: u64 = 5_000;
/// How long to wait for it to come back in all.
pub const RETURN_WAIT_MS: u64 = 15_000;
/// How often to look while waiting.
pub const POLL_MS: u64 = 200;

/// What the window shows while it works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Switching,
    /// Copy 1 or 2.
    Reading(u8),
    /// Putting firmware back: how far, 0 to 100.
    Writing(u8),
    Returning,
    /// Reading it back after putting firmware back, to compare.
    Checking,
}

/// Where the device ended up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    /// Nothing was sent to it, or it never left normal mode.
    Untouched,
    /// It went into firmware mode and is back to normal.
    Normal,
    /// It was already in firmware mode when the backup started, so it's
    /// left as it was found.
    AsFound,
    /// It didn't come back by itself (or was unplugged and not put back).
    Stuck,
    /// Putting firmware back stopped part way, so it was left in firmware
    /// mode for another try (unplugging it now could leave it with no
    /// working firmware).
    LeftInFirmwareMode,
}

/// Both copies (when the reads worked) and where the device ended up.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub reads: Result<(Vec<u8>, Vec<u8>), BackupError>,
    pub back: Back,
}

/// Set while some device is in firmware mode because of a backup, so other
/// parts of Lantern Audio (the firmware updater, when it lands) can wait.
static IN_FIRMWARE_MODE: AtomicBool = AtomicBool::new(false);

/// True while a backup has (or may have) a device in firmware mode. The
/// firmware updater must not start while this is true, and a backup won't
/// start while another is running.
pub fn device_in_firmware_mode() -> bool {
    IN_FIRMWARE_MODE.load(Ordering::SeqCst)
}

pub(crate) struct ModeFlag;
impl ModeFlag {
    /// Only the flag, for a caller on the window's own thread: a Mix can
    /// take a moment to close, so such a caller has its worker call
    /// [`crate::mix_link::let_go_of_all`] before touching any device.
    pub(crate) fn claim() -> Option<ModeFlag> {
        IN_FIRMWARE_MODE.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).ok().map(|_| ModeFlag)
    }

    pub(crate) fn take() -> Option<ModeFlag> {
        let flag = ModeFlag::claim()?;
        // A Mix stays open for its knobs, so let go of it first. The USB
        // thread opens it again once the flag is down. One that won't close
        // is still in use, so no backup starts.
        if !crate::mix_link::let_go_of_all() {
            log::warn!("a Mix wouldn't close, so the firmware job didn't start");
            return None;
        }
        Some(flag)
    }
}
impl Drop for ModeFlag {
    fn drop(&mut self) {
        IN_FIRMWARE_MODE.store(false, Ordering::SeqCst);
    }
}

/// Wait up to `ms` until `done` says yes about what's on the port. Gives
/// the last look either way.
pub(crate) fn wait_for(usb: &mut dyn Usb, spot: &Spot, ms: u64, done: impl Fn(&Look) -> bool) -> Look {
    let mut waited = 0;
    loop {
        let now = usb.look(spot);
        if done(&now) || waited >= ms {
            return now;
        }
        usb.wait(POLL_MS);
        waited += POLL_MS;
    }
}

fn is_normal(l: &Look) -> bool {
    matches!(l, Look::Normal(_))
}

/// Bring a device back from firmware mode: DETACH first, then a USB reset
/// if it's still there in firmware mode. A device that's gone (restarting,
/// or unplugged) is waited for first.
pub(crate) fn go_back(usb: &mut dyn Usb, spot: &Spot) -> Back {
    let mut now = usb.look(spot);
    if now == Look::Gone {
        now = wait_for(usb, spot, RETURN_WAIT_MS, |l| *l != Look::Gone);
    }
    let Look::FirmwareMode(c) = now else {
        return if is_normal(&now) { Back::Normal } else { Back::Stuck };
    };
    let _ = usb.nudge(spot, Nudge::Detach { interface: c.interface, timeout_ms: detach_timeout(&c) });
    let now = wait_for(usb, spot, DETACH_BACK_MS, is_normal);
    if is_normal(&now) {
        return Back::Normal;
    }
    if matches!(now, Look::FirmwareMode(_)) {
        let _ = usb.nudge(spot, Nudge::Reset);
    }
    if is_normal(&wait_for(usb, spot, RETURN_WAIT_MS, is_normal)) { Back::Normal } else { Back::Stuck }
}

/// After a DETACH that didn't (yet) switch the device: give it its own
/// timeout and a second more, and if it does switch late, bring it back.
fn settle(usb: &mut dyn Usb, spot: &Spot, caps: &DfuCaps) -> Back {
    let now = wait_for(usb, spot, u64::from(detach_timeout(caps)) + 1000, |l| !is_normal(l));
    if is_normal(&now) { Back::Untouched } else { go_back(usb, spot) }
}

fn detach_timeout(c: &DfuCaps) -> u16 {
    if c.detach_timeout_ms == 0 { 1000 } else { c.detach_timeout_ms.clamp(500, 5000) }
}

/// How a device got into firmware mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entered {
    /// Lantern Audio switched it; it must be brought back.
    Switched,
    /// It was already there; leave it as found.
    Found,
}

/// Get a device into firmware mode. `fits` checks what it says it can do
/// (read back, take firmware) before anything is sent. On failure, says
/// why and where the device ended up.
pub(crate) fn enter(
    usb: &mut dyn Usb,
    spot: &Spot,
    stop: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(Stage),
    fits: &dyn Fn(&DfuCaps) -> Result<(), BackupError>,
) -> Result<(DfuCaps, Entered), (BackupError, Back)> {
    let caps = match usb.look(spot) {
        Look::Gone => return Err((BackupError::Unplugged, Back::Untouched)),
        Look::Normal(None) => return Err((BackupError::NoRead(NoRead::NotShown), Back::Untouched)),
        Look::Normal(Some(c)) | Look::FirmwareMode(c) if fits(&c).is_err() => return Err((fits(&c).unwrap_err(), Back::Untouched)),
        Look::FirmwareMode(c) => return Ok((c, Entered::Found)),
        Look::Normal(Some(c)) => c,
    };
    if stop() {
        return Err((BackupError::Cancelled, Back::Untouched));
    }
    progress(Stage::Switching);
    match usb.nudge(spot, Nudge::Detach { interface: caps.interface, timeout_ms: detach_timeout(&caps) }) {
        // It said no; it never left normal mode.
        Err(e @ (BackupError::NoPermission | BackupError::Busy)) => return Err((e, Back::Untouched)),
        Err(BackupError::Unplugged) => {}
        Err(_) => {
            if is_normal(&usb.look(spot)) {
                let back = settle(usb, spot, &caps);
                return Err((BackupError::NoRead(NoRead::SwitchRefused), back));
            }
        }
        Ok(()) => {}
    }
    // A device that doesn't restart by itself needs a reset within its
    // timeout. Only sent while it's still there in normal mode.
    if !caps.will_detach && is_normal(&usb.look(spot)) {
        let _ = usb.nudge(spot, Nudge::Reset);
    }
    let now = wait_for(usb, spot, SWITCH_WAIT_MS, |l| matches!(l, Look::FirmwareMode(_)) || stop());
    let mut leave = |usb: &mut dyn Usb, e: BackupError| {
        progress(Stage::Returning);
        Err((e, go_back(usb, spot)))
    };
    match now {
        Look::FirmwareMode(_) if stop() => leave(usb, BackupError::Cancelled),
        Look::FirmwareMode(c) => match fits(&c) {
            Ok(()) => Ok((c, Entered::Switched)),
            Err(e) => leave(usb, e),
        },
        // Still in normal mode: it didn't switch, and nothing changed.
        Look::Normal(_) => {
            let why = if stop() { BackupError::Cancelled } else { BackupError::NoRead(NoRead::DidntSwitch) };
            Err((why, settle(usb, spot, &caps)))
        }
        Look::Gone => leave(usb, if stop() { BackupError::Cancelled } else { BackupError::NoRead(NoRead::DidntSwitch) }),
    }
}

/// Read the firmware twice through firmware mode. A device in normal mode
/// that says it can give its firmware back is switched into firmware mode
/// first and always brought back after, even when a read fails or `stop`
/// says to stop. `progress` hears each stage.
pub fn read_twice(usb: &mut dyn Usb, spot: &Spot, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(Stage)) -> Outcome {
    let Some(_flag) = ModeFlag::take() else {
        return Outcome { reads: Err(BackupError::Busy), back: Back::Untouched };
    };
    read_twice_held(usb, spot, stop, progress)
}

/// `read_twice` for a caller that already holds the one-job-at-a-time flag.
pub(crate) fn read_twice_held(usb: &mut dyn Usb, spot: &Spot, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(Stage)) -> Outcome {
    let fits = |c: &DfuCaps| if c.can_upload { Ok(()) } else { Err(BackupError::NoRead(NoRead::NoUpload)) };
    let (caps, how) = match enter(usb, spot, stop, progress, &fits) {
        Ok(x) => x,
        Err((e, back)) => return Outcome { reads: Err(e), back },
    };
    let reads = read_in_firmware_mode(usb, spot, &caps, stop, progress);
    if how == Entered::Found {
        // Found in firmware mode: leave it as it was found.
        return Outcome { reads, back: Back::AsFound };
    }
    progress(Stage::Returning);
    Outcome { reads, back: go_back(usb, spot) }
}

pub(crate) fn read_in_firmware_mode(usb: &mut dyn Usb, spot: &Spot, caps: &DfuCaps, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(Stage)) -> Result<(Vec<u8>, Vec<u8>), BackupError> {
    let mut port = usb.open(spot, caps)?;
    progress(Stage::Reading(1));
    let first = fw::dfu_upload(port.as_mut(), caps.transfer_size, stop)?;
    progress(Stage::Reading(2));
    let second = fw::dfu_upload(port.as_mut(), caps.transfer_size, stop)?;
    Ok((first, second))
}

// ---------------------------------------------------------------- real USB

/// Real USB: looks in /sys (which doesn't talk to the device), sends DETACH
/// through a claimed interface and resets through nusb.
pub struct SysUsb {
    pub root: std::path::PathBuf,
}

impl SysUsb {
    pub fn new() -> SysUsb {
        SysUsb { root: fw::SYS_USB.into() }
    }

    /// The port a real device at this bus and address is plugged into.
    pub fn spot_of(root: &std::path::Path, bus: u32, address: u8) -> Option<Spot> {
        for e in std::fs::read_dir(root).ok()?.flatten() {
            let p = e.path();
            let num = |f: &str| std::fs::read_to_string(p.join(f)).ok().and_then(|s| s.trim().parse::<u32>().ok());
            if num("busnum") == Some(bus) && num("devnum") == Some(u32::from(address)) {
                return Some(Spot(e.file_name().to_string_lossy().into_owned()));
            }
        }
        None
    }

    /// Beacn's gear is only ever updated from Linux.
    #[cfg(not(target_os = "linux"))]
    fn device(&self, _: &Spot) -> Result<beacn_lib::nusb::Device, BackupError> {
        Err(BackupError::Unplugged)
    }

    #[cfg(target_os = "linux")]
    fn device(&self, spot: &Spot) -> Result<beacn_lib::nusb::Device, BackupError> {
        use beacn_lib::nusb::{self as nusb, MaybeFuture};
        let info = nusb::list_devices()
            .wait()
            .map_err(open_error)?
            .find(|d| d.sysfs_path().file_name().is_some_and(|n| n.to_string_lossy() == spot.0))
            .ok_or(BackupError::Unplugged)?;
        info.open().wait().map_err(open_error)
    }
}

impl Default for SysUsb {
    fn default() -> Self {
        SysUsb::new()
    }
}

fn open_error(e: beacn_lib::nusb::Error) -> BackupError {
    use beacn_lib::nusb::ErrorKind;
    match e.kind() {
        ErrorKind::Disconnected | ErrorKind::NotFound => BackupError::Unplugged,
        ErrorKind::Busy => BackupError::Busy,
        ErrorKind::PermissionDenied => BackupError::NoPermission,
        _ => BackupError::ReadFailed,
    }
}

/// A port name is only ever digits, dashes and dots (`1-2.3`), so it can't
/// point anywhere else in /sys.
fn plain_port(spot: &Spot) -> bool {
    !spot.0.is_empty() && spot.0.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '.') && !spot.0.contains("..")
}

impl Usb for SysUsb {
    fn look(&mut self, spot: &Spot) -> Look {
        if !plain_port(spot) {
            return Look::Gone;
        }
        let dir = self.root.join(&spot.0);
        let Ok(desc) = std::fs::read(dir.join("descriptors")) else { return Look::Gone };
        match fw::dfu_caps(&desc) {
            Some(c) if c.dfu_mode => Look::FirmwareMode(c),
            other => Look::Normal(other),
        }
    }

    fn nudge(&mut self, spot: &Spot, n: Nudge) -> Result<(), BackupError> {
        use beacn_lib::nusb::MaybeFuture;
        use beacn_lib::nusb::transfer::{ControlOut, ControlType, Recipient, TransferError};
        let device = self.device(spot)?;
        match n {
            Nudge::Reset => device.reset().wait().map_err(open_error),
            Nudge::Detach { interface, timeout_ms } => {
                let iface = device.claim_interface(interface).wait().map_err(open_error)?;
                let ask = ControlOut {
                    control_type: ControlType::Class,
                    recipient: Recipient::Interface,
                    request: Nudge::DETACH,
                    value: timeout_ms,
                    index: u16::from(interface),
                    data: &[],
                };
                match iface.control_out(ask, std::time::Duration::from_secs(2)).wait() {
                    Ok(_) => Ok(()),
                    // Some devices restart before they answer.
                    Err(TransferError::Disconnected) => Err(BackupError::Unplugged),
                    Err(TransferError::Stall) => Err(BackupError::NoRead(NoRead::SwitchRefused)),
                    Err(_) => Err(BackupError::ReadFailed),
                }
            }
        }
    }

    fn open(&mut self, spot: &Spot, caps: &DfuCaps) -> Result<Box<dyn DfuPort>, BackupError> {
        use beacn_lib::nusb::MaybeFuture;
        let device = self.device(spot)?;
        let iface = device.claim_interface(caps.interface).wait().map_err(open_error)?;
        Ok(Box::new(fw::UsbPort { iface, number: caps.interface }))
    }

    fn wait(&mut self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

// ----------------------------------------------------------- simulated USB

/// What simulated devices say about firmware mode: they can switch, give
/// their firmware back, take firmware and restart by themselves.
pub const SIM_CAPS: DfuCaps = DfuCaps {
    can_download: true,
    can_upload: true,
    transfer_size: 1024,
    interface: 5,
    dfu_mode: false,
    will_detach: true,
    detach_timeout_ms: 1000,
};

/// How long a simulated device takes to restart into firmware mode, and
/// back.
pub const SIM_RESTART_MS: u64 = 300;

/// A simulated device taken off the normal bus because it's in firmware
/// mode (or restarting).
struct Parked {
    device: beacn_lib::sim::SimDevice,
    since: std::time::Instant,
    /// False while restarting into firmware mode, true once there.
    leaving: bool,
    in_mode: bool,
    /// Pulled out part way through a firmware write: gone until plugged in
    /// again.
    unplugged: bool,
}

impl Parked {
    fn new(device: beacn_lib::sim::SimDevice) -> Parked {
        Parked { device, since: std::time::Instant::now(), leaving: false, in_mode: false, unplugged: false }
    }
}

/// Plug a parked device back into the simulated bus in normal mode, with
/// its settings and the firmware it holds now.
fn replug(device: &beacn_lib::sim::SimDevice) {
    if let Some(bus) = beacn_lib::sim::current() {
        let again = bus.plug(device.spec());
        again.keep_firmware(device.stored_firmware(), false);
    }
}

static PARKED: std::sync::Mutex<Vec<(String, Parked)>> = std::sync::Mutex::new(Vec::new());

fn parked() -> std::sync::MutexGuard<'static, Vec<(String, Parked)>> {
    PARKED.lock().unwrap_or_else(|p| p.into_inner())
}

/// Simulated gear: switching takes the device off the simulated bus (the
/// app sees it unplugged), and coming back plugs the same device in again
/// with its settings, at a new address, as real gear does.
pub struct SimUsb;

impl SimUsb {
    /// The spot of a simulated device at this address.
    pub fn spot_of(address: u8) -> Option<Spot> {
        let bus = beacn_lib::sim::current()?;
        bus.devices().into_iter().find(|d| d.address() == address && d.is_plugged()).map(|d| Spot(format!("sim-{}", d.serial())))
    }

    /// Self-test and tests: unplug a stuck simulated device and plug it back
    /// in, which brings it back in normal mode, or, if a firmware write
    /// didn't finish, in firmware mode. True if one was parked.
    pub fn power_cycle(serial: &str) -> bool {
        let key = format!("sim-{serial}");
        let mut list = parked();
        let Some(i) = list.iter().position(|(k, _)| *k == key) else { return false };
        if list[i].1.device.firmware_broken() {
            let device = list[i].1.device.clone();
            list[i].1 = Parked::new(device);
            return true;
        }
        let (_, p) = list.remove(i);
        drop(list);
        replug(&p.device);
        true
    }

    /// Tests and self-test: the simulated device with this serial, plugged
    /// in or away in firmware mode.
    pub fn device(serial: &str) -> Option<beacn_lib::sim::SimDevice> {
        let key = format!("sim-{serial}");
        if let Some((_, p)) = parked().iter().find(|(k, _)| *k == key) {
            return Some(p.device.clone());
        }
        beacn_lib::sim::current()?.devices().into_iter().find(|d| d.is_plugged() && d.serial() == serial)
    }

    /// Self-test: put made-up firmware (never real) on a plugged-in
    /// simulated device, as if it had been updated, and plug it in again so
    /// the app sees its new version.
    pub fn update_made_up(serial: &str, seed: u64, version: beacn_lib::version::VersionNumber) -> bool {
        let Some(dev) = beacn_lib::sim::current().and_then(|b| b.devices().into_iter().find(|d| d.is_plugged() && d.serial() == serial)) else {
            return false;
        };
        dev.load_made_up_firmware(seed, version);
        dev.unplug();
        replug(&dev);
        true
    }

    /// Forget every parked device (a new simulated bus).
    pub fn forget_all() {
        parked().clear();
    }

    fn plugged(spot: &Spot) -> Option<beacn_lib::sim::SimDevice> {
        let serial = spot.0.strip_prefix("sim-")?;
        let bus = beacn_lib::sim::current()?;
        bus.devices().into_iter().find(|d| d.is_plugged() && d.serial() == serial)
    }
}

impl Usb for SimUsb {
    fn look(&mut self, spot: &Spot) -> Look {
        let mut list = parked();
        if let Some(i) = list.iter().position(|(k, _)| *k == spot.0) {
            let p = &mut list[i].1;
            if p.unplugged {
                return Look::Gone;
            }
            let ready = p.since.elapsed().as_millis() as u64 >= SIM_RESTART_MS;
            // An unfinished firmware write: it can only start in firmware
            // mode.
            if p.leaving && ready && p.device.firmware_broken() {
                p.leaving = false;
                p.in_mode = true;
            }
            if !p.leaving {
                if ready {
                    p.in_mode = true;
                }
                return if p.in_mode { Look::FirmwareMode(DfuCaps { dfu_mode: true, ..SIM_CAPS }) } else { Look::Gone };
            }
            if !ready {
                return Look::Gone;
            }
            let (_, p) = list.remove(i);
            drop(list);
            if beacn_lib::sim::current().is_none() {
                return Look::Gone;
            }
            replug(&p.device);
            return Look::Normal(Some(SIM_CAPS));
        }
        drop(list);
        match SimUsb::plugged(spot) {
            Some(_) => Look::Normal(Some(SIM_CAPS)),
            None => Look::Gone,
        }
    }

    fn nudge(&mut self, spot: &Spot, n: Nudge) -> Result<(), BackupError> {
        let mut list = parked();
        if let Some((_, p)) = list.iter_mut().find(|(k, _)| *k == spot.0) {
            // In firmware mode: DETACH or a reset restarts it into normal
            // mode, unless it's stuck.
            if p.in_mode && !p.leaving && !p.unplugged && !p.device.spec().faults.firmware_mode_stuck {
                p.leaving = true;
                p.since = std::time::Instant::now();
            }
            return Ok(());
        }
        drop(list);
        let Some(dev) = SimUsb::plugged(spot) else { return Err(BackupError::Unplugged) };
        let f = dev.spec().faults;
        if f.no_permission {
            return Err(BackupError::NoPermission);
        }
        if f.busy {
            return Err(BackupError::Busy);
        }
        match n {
            Nudge::Reset => Ok(()),
            Nudge::Detach { .. } if f.firmware_switch_refused => Err(BackupError::NoRead(NoRead::SwitchRefused)),
            Nudge::Detach { .. } if f.firmware_switch_ignored => Ok(()),
            Nudge::Detach { .. } => {
                dev.unplug();
                parked().push((spot.0.clone(), Parked::new(dev)));
                Ok(())
            }
        }
    }

    fn open(&mut self, spot: &Spot, _caps: &DfuCaps) -> Result<Box<dyn DfuPort>, BackupError> {
        let list = parked();
        match list.iter().find(|(k, p)| *k == spot.0 && p.in_mode && !p.leaving && !p.unplugged) {
            Some((_, p)) => Ok(Box::new(SimPort {
                spot: spot.clone(),
                device: p.device.clone(),
                image: None,
                blocks: 0,
                state: 2,
                error: 0,
                incoming: Vec::new(),
                next_block: 0,
                pieces: 0,
            })),
            None => Err(BackupError::Unplugged),
        }
    }

    // Simulated waits run five times faster than they say, so a stuck
    // device (which waits the full time before giving up) doesn't hold up
    // the self-test. The simulated restart is short enough either way.
    fn wait(&mut self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms.div_ceil(5)));
    }
}

/// A simulated device's firmware-mode interface.
struct SimPort {
    spot: Spot,
    device: beacn_lib::sim::SimDevice,
    /// The copy being read out, piece by piece.
    image: Option<Vec<u8>>,
    blocks: usize,
    /// DFU state: 2 idle, 4 busy, 5 ready for more, 6 finishing, 10 error.
    state: u8,
    /// DFU status: 0 OK, 3 a write error, 0x0e unknown.
    error: u8,
    /// Firmware taken so far.
    incoming: Vec<u8>,
    next_block: u16,
    pieces: usize,
}

impl SimPort {
    fn here(&self) -> bool {
        parked().iter().any(|(k, p)| *k == self.spot.0 && p.in_mode && !p.leaving && !p.unplugged)
    }

    fn fail(&mut self, error: u8) {
        self.state = 10;
        self.error = error;
    }
}

/// How long a simulated device asks to be left alone while it takes a
/// piece of firmware.
const SIM_POLL_MS: u8 = 5;

impl DfuPort for SimPort {
    fn write(&mut self, req: fw::DfuWrite) -> Result<(), PortError> {
        if !self.here() {
            return Err(PortError::Gone);
        }
        let faults = self.device.spec().faults;
        match req {
            fw::DfuWrite::ClearStatus => {
                if self.state == 10 {
                    self.state = 2;
                    self.error = 0;
                }
                Ok(())
            }
            fw::DfuWrite::Abort => {
                self.state = 2;
                self.incoming.clear();
                self.next_block = 0;
                Ok(())
            }
            fw::DfuWrite::Download { block, data } => {
                if !matches!(self.state, 2 | 5) || block != self.next_block {
                    self.fail(0x0e);
                    return Err(PortError::Refused);
                }
                if data.is_empty() {
                    // All there: keep it, then idle again.
                    return match self.device.write_firmware_in_firmware_mode(&self.incoming) {
                        Ok(()) => {
                            self.state = 6;
                            Ok(())
                        }
                        Err(_) => {
                            self.fail(0x03);
                            Ok(())
                        }
                    };
                }
                if faults.firmware_write_refused {
                    self.fail(0x03);
                    return Err(PortError::Refused);
                }
                if self.incoming.is_empty() {
                    // The old firmware is erased as the new one starts.
                    self.device.firmware_write_started(&[]);
                }
                self.incoming.extend_from_slice(data);
                self.next_block = self.next_block.wrapping_add(1);
                self.pieces += 1;
                if self.pieces == 3 && (faults.firmware_vanish_mid_write || faults.firmware_power_loss_mid_write) {
                    self.device.firmware_write_started(&self.incoming);
                    if let Some((_, p)) = parked().iter_mut().find(|(k, _)| *k == self.spot.0) {
                        if faults.firmware_vanish_mid_write {
                            // The cable was pulled; it's gone until
                            // plugged in again.
                            p.unplugged = true;
                        } else {
                            // The power went; it restarts by itself, and
                            // with half a firmware it can only start in
                            // firmware mode.
                            p.in_mode = false;
                            p.leaving = false;
                            p.since = std::time::Instant::now();
                        }
                    }
                    return Err(PortError::Gone);
                }
                self.device.firmware_write_started(&self.incoming);
                self.state = 4;
                Ok(())
            }
        }
    }

    fn read(&mut self, req: fw::DfuRead) -> Result<Vec<u8>, PortError> {
        // Still there, in firmware mode?
        if !self.here() {
            return Err(PortError::Gone);
        }
        match req {
            fw::DfuRead::Status => {
                self.image = None;
                let reply = vec![self.error, SIM_POLL_MS, 0, 0, self.state, 0];
                // Busy and finishing last one status each.
                self.state = match self.state {
                    4 => 5,
                    6 => 2,
                    s => s,
                };
                Ok(reply)
            }
            fw::DfuRead::Upload { block, length } => {
                if block == 0 {
                    self.image = Some(self.device.read_firmware_in_firmware_mode().map_err(|_| PortError::Other)?);
                }
                self.blocks += 1;
                if self.blocks == 3 && self.device.spec().faults.firmware_vanish_mid_read {
                    // Dropped off USB, as if the cable were pulled and put
                    // back: it restarts into normal mode.
                    if let Some((_, p)) = parked().iter_mut().find(|(k, _)| *k == self.spot.0) {
                        p.leaving = true;
                        p.since = std::time::Instant::now();
                    }
                    return Err(PortError::Gone);
                }
                let image = self.image.as_ref().ok_or(PortError::Other)?;
                let at = usize::from(block) * usize::from(length);
                Ok(image.get(at..).unwrap_or(&[]).iter().take(usize::from(length)).copied().collect())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap;

    /// A made-up device for a made-up USB, scripted to behave well or badly.
    #[derive(Clone, Default)]
    struct Dev {
        /// Firmware mode or not, and what it says.
        caps: DfuCaps,
        in_mode: bool,
        /// Restarting: becomes `target_mode` after `left` ms.
        restarting: Option<(bool, u64)>,
        image: Vec<u8>,
        refuse_detach: bool,
        ignore_detach: bool,
        /// DETACH in firmware mode does nothing; a reset still works.
        detach_back_ignored: bool,
        /// Never leaves firmware mode, whatever is sent.
        stuck: bool,
        /// Drops off at this upload piece and comes back in normal mode.
        vanish_at: Option<u16>,
        /// Unplugged for good at this upload piece.
        unplug_at: Option<u16>,
        flaky: bool,
        no_upload_in_mode: bool,
        will_detach: bool,
    }

    /// Everything a device was sent, in order.
    #[derive(Debug, Clone, PartialEq)]
    enum Sent {
        Detach(bool),
        Reset(bool),
        Status,
        Upload(u16),
    }

    #[derive(Default)]
    struct FakeUsb {
        ports: HashMap<String, Dev>,
        sent: std::rc::Rc<std::cell::RefCell<Vec<(String, Sent)>>>,
        clock: u64,
        reads: std::rc::Rc<Cell<usize>>,
    }

    impl FakeUsb {
        fn tick(&mut self, ms: u64) {
            self.clock += ms;
            for d in self.ports.values_mut() {
                if let Some((mode, left)) = d.restarting {
                    if left <= ms {
                        d.in_mode = mode;
                        d.restarting = None;
                    } else {
                        d.restarting = Some((mode, left - ms));
                    }
                }
            }
        }
        fn log(&self, spot: &str) -> Vec<Sent> {
            self.sent.borrow().iter().filter(|(s, _)| s == spot).map(|(_, x)| x.clone()).collect()
        }
    }

    impl Usb for FakeUsb {
        fn look(&mut self, spot: &Spot) -> Look {
            match self.ports.get(&spot.0) {
                None => Look::Gone,
                Some(d) if d.restarting.is_some() => Look::Gone,
                Some(d) if d.in_mode => Look::FirmwareMode(DfuCaps { dfu_mode: true, can_upload: !d.no_upload_in_mode, ..d.caps }),
                Some(d) => Look::Normal(if d.caps.interface == 0 && !d.caps.can_upload { None } else { Some(d.caps) }),
            }
        }
        fn nudge(&mut self, spot: &Spot, n: Nudge) -> Result<(), BackupError> {
            let Some(d) = self.ports.get_mut(&spot.0) else { return Err(BackupError::Unplugged) };
            if d.restarting.is_some() {
                return Err(BackupError::Unplugged);
            }
            let in_mode = d.in_mode;
            self.sent.borrow_mut().push((spot.0.clone(), match n {
                Nudge::Detach { .. } => Sent::Detach(in_mode),
                Nudge::Reset => Sent::Reset(in_mode),
            }));
            match (n, in_mode) {
                (Nudge::Detach { .. }, false) if d.refuse_detach => Err(BackupError::NoRead(NoRead::SwitchRefused)),
                (Nudge::Detach { .. }, false) if d.ignore_detach => Ok(()),
                // Restarts at once, or waits for a reset.
                (Nudge::Detach { .. }, false) => {
                    if d.will_detach {
                        d.restarting = Some((true, 700));
                    }
                    Ok(())
                }
                (Nudge::Reset, false) => {
                    if !d.will_detach && !d.ignore_detach {
                        d.restarting = Some((true, 700));
                    }
                    Ok(())
                }
                (_, true) if d.stuck => Ok(()),
                (Nudge::Detach { .. }, true) if d.detach_back_ignored => Ok(()),
                (_, true) => {
                    d.restarting = Some((false, 900));
                    Ok(())
                }
            }
        }
        fn open(&mut self, spot: &Spot, _caps: &DfuCaps) -> Result<Box<dyn DfuPort>, BackupError> {
            let d = self.ports.get(&spot.0).filter(|d| d.in_mode && d.restarting.is_none()).ok_or(BackupError::Unplugged)?;
            self.reads.set(0);
            Ok(Box::new(FakePort { spot: spot.0.clone(), dev: d.clone(), sent: self.sent.clone(), reads: self.reads.clone(), piece: 0 }))
        }
        fn wait(&mut self, ms: u64) {
            self.tick(ms);
        }
    }

    struct FakePort {
        spot: String,
        dev: Dev,
        sent: std::rc::Rc<std::cell::RefCell<Vec<(String, Sent)>>>,
        reads: std::rc::Rc<Cell<usize>>,
        piece: u16,
    }

    impl DfuPort for FakePort {
        fn read(&mut self, req: fw::DfuRead) -> Result<Vec<u8>, PortError> {
            match req {
                fw::DfuRead::Status => {
                    self.sent.borrow_mut().push((self.spot.clone(), Sent::Status));
                    self.reads.set(self.reads.get() + 1);
                    Ok(vec![0, 0, 0, 0, 2, 0])
                }
                fw::DfuRead::Upload { block, length } => {
                    self.sent.borrow_mut().push((self.spot.clone(), Sent::Upload(block)));
                    self.piece += 1;
                    if self.dev.vanish_at == Some(self.piece) || self.dev.unplug_at == Some(self.piece) {
                        return Err(PortError::Gone);
                    }
                    let mut img = self.dev.image.clone();
                    if self.dev.flaky && self.reads.get() == 2 {
                        img[10] ^= 1;
                    }
                    let at = usize::from(block) * usize::from(length);
                    Ok(img.get(at..).unwrap_or(&[]).iter().take(usize::from(length)).copied().collect())
                }
            }
        }
    }

    fn image() -> Vec<u8> {
        (0..9000).map(|i| (i * 13 % 251) as u8).collect()
    }

    fn mic() -> Dev {
        Dev {
            caps: DfuCaps { can_upload: true, transfer_size: 1024, interface: 3, will_detach: true, detach_timeout_ms: 1000, ..DfuCaps::default() },
            image: image(),
            will_detach: true,
            ..Dev::default()
        }
    }

    fn usb_with(devs: &[(&str, Dev)]) -> FakeUsb {
        let mut u = FakeUsb::default();
        for (spot, d) in devs {
            u.ports.insert((*spot).into(), d.clone());
        }
        u
    }

    fn run(u: &mut FakeUsb, spot: &str) -> (Outcome, Vec<Stage>) {
        let mut stages = vec![];
        let out = read_twice(u, &Spot(spot.into()), &|| false, &mut |s| stages.push(s));
        (out, stages)
    }

    /// Takes turns with other tests that use the one firmware-mode flag.
    fn turn() -> std::sync::MutexGuard<'static, ()> {
        crate::usb_backend::tests::sim_turn()
    }

    #[test]
    fn switches_reads_twice_and_comes_back() {
        let _t = turn();
        let mut u = usb_with(&[("1-2", mic())]);
        let (out, stages) = run(&mut u, "1-2");
        assert_eq!(out.reads, Ok((image(), image())));
        assert_eq!(out.back, Back::Normal);
        assert_eq!(stages, vec![Stage::Switching, Stage::Reading(1), Stage::Reading(2), Stage::Returning]);
        let log = u.log("1-2");
        assert_eq!(log[0], Sent::Detach(false));
        assert_eq!(log.last(), Some(&Sent::Detach(true)));
        // Only reads in between: two status checks and the upload pieces.
        assert!(log[1..log.len() - 1].iter().all(|s| matches!(s, Sent::Status | Sent::Upload(_))), "{log:?}");
        assert_eq!(log.iter().filter(|s| **s == Sent::Status).count(), 2);
        assert!(!device_in_firmware_mode());
        assert!(matches!(u.look(&Spot("1-2".into())), Look::Normal(_)));
    }

    #[test]
    fn a_device_that_waits_for_a_reset_gets_one() {
        let _t = turn();
        let mut d = mic();
        d.will_detach = false;
        d.caps.will_detach = false;
        let mut u = usb_with(&[("1-2", d)]);
        let (out, _) = run(&mut u, "1-2");
        assert!(out.reads.is_ok() && out.back == Back::Normal);
        assert_eq!(&u.log("1-2")[..2], &[Sent::Detach(false), Sent::Reset(false)]);
    }

    #[test]
    fn a_refused_or_ignored_switch_changes_nothing() {
        let _t = turn();
        let mut d = mic();
        d.refuse_detach = true;
        let mut u = usb_with(&[("1-2", d)]);
        let (out, stages) = run(&mut u, "1-2");
        assert_eq!(out, Outcome { reads: Err(BackupError::NoRead(NoRead::SwitchRefused)), back: Back::Untouched });
        assert_eq!(stages, vec![Stage::Switching]);
        assert_eq!(u.log("1-2"), vec![Sent::Detach(false)]);

        let mut d = mic();
        d.ignore_detach = true;
        let mut u = usb_with(&[("1-2", d)]);
        let (out, _) = run(&mut u, "1-2");
        assert_eq!(out, Outcome { reads: Err(BackupError::NoRead(NoRead::DidntSwitch)), back: Back::Untouched });
        assert_eq!(u.log("1-2"), vec![Sent::Detach(false)]);
        // It waited about as long as it should, no longer.
        assert!(u.clock >= SWITCH_WAIT_MS && u.clock <= SWITCH_WAIT_MS + 3_000, "{}", u.clock);
    }

    #[test]
    fn a_device_that_doesnt_leave_on_detach_gets_a_reset() {
        let _t = turn();
        let mut d = mic();
        d.detach_back_ignored = true;
        let mut u = usb_with(&[("1-2", d)]);
        let (out, _) = run(&mut u, "1-2");
        assert!(out.reads.is_ok());
        assert_eq!(out.back, Back::Normal);
        let log = u.log("1-2");
        assert_eq!(&log[log.len() - 2..], &[Sent::Detach(true), Sent::Reset(true)]);
    }

    #[test]
    fn a_stuck_device_is_reported_and_the_copies_are_still_kept() {
        let _t = turn();
        let mut d = mic();
        d.stuck = true;
        let mut u = usb_with(&[("1-2", d)]);
        let (out, _) = run(&mut u, "1-2");
        assert_eq!(out.reads, Ok((image(), image())));
        assert_eq!(out.back, Back::Stuck);
        assert!(u.clock <= SWITCH_WAIT_MS + DETACH_BACK_MS + RETURN_WAIT_MS + 5_000, "gave up in good time");
        assert!(!device_in_firmware_mode(), "the flag is let go even when the device is stuck");
    }

    #[test]
    fn unplugged_part_way_is_said_plainly() {
        let _t = turn();
        // Drops off and comes back by itself (restarted in normal mode).
        let mut d = mic();
        d.vanish_at = Some(2);
        let mut u = usb_with(&[("1-2", d)]);
        u.ports.get_mut("1-2").unwrap().vanish_at = Some(2);
        let (out, _) = run(&mut u, "1-2");
        assert_eq!(out.reads, Err(BackupError::Unplugged));
        // The made-up port doesn't restart it, so this one stays in firmware
        // mode until the reset: still brought back.
        assert_eq!(out.back, Back::Normal);

        // Pulled out and not put back.
        let mut d = mic();
        d.unplug_at = Some(2);
        let mut u = usb_with(&[("1-2", d)]);
        let mut stages = vec![];
        let spot = Spot("1-2".into());
        let out = read_twice(&mut u, &spot, &|| false, &mut |s| {
            stages.push(s);
        });
        assert_eq!(out.reads, Err(BackupError::Unplugged));
        let _ = out.back;
        u.ports.remove("1-2");
        assert_eq!(go_back(&mut u, &spot), Back::Stuck);
    }

    #[test]
    fn two_reads_that_differ_are_both_returned_for_checking() {
        let _t = turn();
        let mut d = mic();
        d.flaky = true;
        let mut u = usb_with(&[("1-2", d)]);
        let (out, _) = run(&mut u, "1-2");
        let (a, b) = out.reads.unwrap();
        assert_ne!(a, b);
        assert_eq!(fw::check_pair(a, b, None), Err(BackupError::ReadsDiffer));
        assert_eq!(out.back, Back::Normal);
    }

    #[test]
    fn stopping_part_way_still_brings_it_back() {
        let _t = turn();
        for stop_after in [0usize, 1, 3, 6, 12] {
            let mut u = usb_with(&[("1-2", mic())]);
            let asked = Cell::new(0usize);
            let stop = || {
                asked.set(asked.get() + 1);
                asked.get() > stop_after
            };
            let out = read_twice(&mut u, &Spot("1-2".into()), &stop, &mut |_| {});
            assert_eq!(out.reads, Err(BackupError::Cancelled), "stop after {stop_after}");
            assert!(matches!(out.back, Back::Normal | Back::Untouched), "stop after {stop_after}: {:?}", out.back);
            assert!(matches!(u.look(&Spot("1-2".into())), Look::Normal(_)), "stop after {stop_after}");
            if stop_after == 0 {
                assert!(u.log("1-2").is_empty(), "stopped before anything was sent");
            }
        }
    }

    #[test]
    fn only_the_device_on_this_port_is_touched() {
        let _t = turn();
        let mut other_in_mode = mic();
        other_in_mode.in_mode = true;
        let mut u = usb_with(&[("1-2", mic()), ("1-3", mic()), ("2-1", other_in_mode)]);
        let (out, _) = run(&mut u, "1-2");
        assert!(out.reads.is_ok() && out.back == Back::Normal);
        assert!(u.log("1-3").is_empty() && u.log("2-1").is_empty());
        // The second one backs up by itself afterwards.
        let (out, _) = run(&mut u, "1-3");
        assert!(out.reads.is_ok() && out.back == Back::Normal);
        assert!(u.log("2-1").is_empty());
    }

    #[test]
    fn a_device_found_in_firmware_mode_is_read_and_left_as_found() {
        let _t = turn();
        let mut d = mic();
        d.in_mode = true;
        let mut u = usb_with(&[("1-2", d)]);
        let (out, stages) = run(&mut u, "1-2");
        assert!(out.reads.is_ok());
        assert_eq!(out.back, Back::AsFound);
        assert_eq!(stages, vec![Stage::Reading(1), Stage::Reading(2)]);
        assert!(u.log("1-2").iter().all(|s| matches!(s, Sent::Status | Sent::Upload(_))));
    }

    #[test]
    fn devices_that_cant_give_firmware_back_are_left_alone() {
        let _t = turn();
        // No firmware mode at all.
        let mut u = usb_with(&[("1-2", Dev::default())]);
        assert_eq!(run(&mut u, "1-2").0.reads, Err(BackupError::NoRead(NoRead::NotShown)));
        // Says it can't upload.
        let mut d = mic();
        d.caps.can_upload = false;
        d.caps.interface = 3;
        let mut u = usb_with(&[("1-2", d)]);
        assert_eq!(run(&mut u, "1-2").0.reads, Err(BackupError::NoRead(NoRead::NoUpload)));
        assert!(u.log("1-2").is_empty());
        // Says it can, but in firmware mode says it can't: brought back.
        let mut d = mic();
        d.no_upload_in_mode = true;
        let mut u = usb_with(&[("1-2", d)]);
        let out = run(&mut u, "1-2").0;
        assert_eq!(out, Outcome { reads: Err(BackupError::NoRead(NoRead::NoUpload)), back: Back::Normal });
        // Nothing there.
        let mut u = usb_with(&[]);
        assert_eq!(run(&mut u, "1-2").0, Outcome { reads: Err(BackupError::Unplugged), back: Back::Untouched });
    }

    #[test]
    fn one_backup_at_a_time() {
        let _t = turn();
        let held = ModeFlag::take().unwrap();
        assert!(device_in_firmware_mode());
        let mut u = usb_with(&[("1-2", mic())]);
        assert_eq!(run(&mut u, "1-2").0, Outcome { reads: Err(BackupError::Busy), back: Back::Untouched });
        assert!(u.log("1-2").is_empty());
        drop(held);
        assert!(!device_in_firmware_mode());
    }

    #[test]
    fn real_port_names_are_checked() {
        assert!(plain_port(&Spot("1-2.3".into())));
        for bad in ["", "..", "1-2/../../x", "usb1/1-2", "1-2:1.0", "a"] {
            assert!(!plain_port(&Spot(bad.into())), "{bad}");
        }
        let mut s = SysUsb { root: std::env::temp_dir().join("lantern-no-such-sys") };
        assert_eq!(s.look(&Spot("1-2".into())), Look::Gone);
        assert_eq!(s.look(&Spot("../etc".into())), Look::Gone);
    }

    #[test]
    fn real_ports_are_found_and_looked_at_in_sys_only() {
        let root = std::env::temp_dir().join(format!("lantern-sw-sys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dev = root.join("1-2.3");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::create_dir_all(root.join("1-2.3:1.0")).unwrap();
        std::fs::write(dev.join("busnum"), "1\n").unwrap();
        std::fs::write(dev.join("devnum"), "9\n").unwrap();
        // A DFU interface in runtime mode that can upload.
        let mut desc = vec![18, 1, 0, 2, 0, 0, 0, 64, 0xae, 0x33, 1, 0, 0, 1, 1, 2, 3, 1];
        desc.extend([9, 2, 27, 0, 1, 1, 0, 0x80, 50, 9, 4, 4, 0, 0, 0xFE, 1, 1, 0, 9, 0x21, 0x0b, 0xe8, 0x03, 0x00, 0x04, 0x10, 0x01]);
        std::fs::write(dev.join("descriptors"), &desc).unwrap();
        assert_eq!(SysUsb::spot_of(&root, 1, 9), Some(Spot("1-2.3".into())));
        assert_eq!(SysUsb::spot_of(&root, 1, 10), None);
        let mut s = SysUsb { root: root.clone() };
        match s.look(&Spot("1-2.3".into())) {
            Look::Normal(Some(c)) => {
                assert!(c.can_upload && c.will_detach && c.interface == 4 && c.transfer_size == 1024 && c.detach_timeout_ms == 1000, "{c:?}");
            }
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The whole path on the simulated bus: the device leaves the bus while
    /// in firmware mode and comes back with its settings, at a new address.
    #[test]
    fn simulated_devices_switch_and_come_back_with_their_settings() {
        let _t = turn();
        use beacn_lib::manager::DeviceType;
        use beacn_lib::sim::{self, Faults, SimSpec};
        SimUsb::forget_all();
        let bus = sim::install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMic).serial("SIMMIC0007"));
        let other = bus.plug(SimSpec::new(DeviceType::BeacnStudio).serial("SIMSTUDIO0007"));
        dev.set_register([1, 2, 3], [9, 9, 9, 9]);
        let spot = SimUsb::spot_of(dev.address()).unwrap();
        let out = read_twice(&mut SimUsb, &spot, &|| false, &mut |_| {});
        let (a, b) = out.reads.unwrap();
        assert_eq!(a, b);
        assert_eq!(a, sim::simulated_firmware_image(DeviceType::BeacnMic, dev.firmware()));
        assert_eq!(out.back, Back::Normal);
        assert_eq!(dev.firmware_reads(), 2);
        assert!(dev.sent().is_empty(), "the backup sent the device no setting packets");
        let back = bus.devices().into_iter().find(|d| d.is_plugged() && d.serial() == "SIMMIC0007").unwrap();
        assert_ne!(back.address(), dev.address());
        assert_eq!(back.register([1, 2, 3]), Some([9, 9, 9, 9]));
        assert!(other.is_plugged() && other.firmware_reads() == 0, "the other device was left alone");

        // Stuck: comes back only when unplugged and plugged back in.
        back.set_faults(Faults { firmware_mode_stuck: true, ..Faults::default() });
        let spot = SimUsb::spot_of(back.address()).unwrap();
        let mut sim_usb = FastSim;
        let out = read_twice(&mut sim_usb, &spot, &|| false, &mut |_| {});
        assert!(out.reads.is_ok());
        assert_eq!(out.back, Back::Stuck);
        assert!(!bus.devices().iter().any(|d| d.is_plugged() && d.serial() == "SIMMIC0007"));
        assert!(SimUsb::power_cycle("SIMMIC0007"));
        assert!(bus.devices().iter().any(|d| d.is_plugged() && d.serial() == "SIMMIC0007"));

        // Refused and ignored: never leaves the bus.
        for (f, want) in [
            (Faults { firmware_switch_refused: true, ..Faults::default() }, BackupError::NoRead(NoRead::SwitchRefused)),
            (Faults { no_permission: true, ..Faults::default() }, BackupError::NoPermission),
            (Faults { firmware_switch_ignored: true, ..Faults::default() }, BackupError::NoRead(NoRead::DidntSwitch)),
        ] {
            let d = bus.devices().into_iter().find(|d| d.is_plugged() && d.serial() == "SIMMIC0007").unwrap();
            d.set_faults(f);
            let spot = SimUsb::spot_of(d.address()).unwrap();
            let out = read_twice(&mut FastSim, &spot, &|| false, &mut |_| {});
            assert_eq!(out, Outcome { reads: Err(want), back: Back::Untouched });
            assert!(d.is_plugged());
        }

        // Bad reads in firmware mode, and dropping off part way.
        for (f, check) in [
            (Faults { firmware_read_fails: true, ..Faults::default() }, BackupError::ReadFailed),
            (Faults { firmware_vanish_mid_read: true, ..Faults::default() }, BackupError::Unplugged),
        ] {
            let d = bus.devices().into_iter().find(|d| d.is_plugged() && d.serial() == "SIMMIC0007").unwrap();
            d.set_faults(f);
            let spot = SimUsb::spot_of(d.address()).unwrap();
            let out = read_twice(&mut SimUsb, &spot, &|| false, &mut |_| {});
            assert_eq!(out.reads, Err(check));
            assert_eq!(out.back, Back::Normal);
        }
        let d = bus.devices().into_iter().find(|d| d.is_plugged() && d.serial() == "SIMMIC0007").unwrap();
        d.set_faults(Faults { firmware_read_flaky: true, ..Faults::default() });
        let spot = SimUsb::spot_of(d.address()).unwrap();
        let (a, b) = read_twice(&mut SimUsb, &spot, &|| false, &mut |_| {}).reads.unwrap();
        assert_eq!(fw::check_pair(a, b, None), Err(BackupError::ReadsDiffer));
        sim::uninstall();
        SimUsb::forget_all();
    }

    /// The simulated bus, waiting without sleeping long (for the slow cases).
    struct FastSim;
    impl Usb for FastSim {
        fn look(&mut self, spot: &Spot) -> Look {
            SimUsb.look(spot)
        }
        fn nudge(&mut self, spot: &Spot, n: Nudge) -> Result<(), BackupError> {
            SimUsb.nudge(spot, n)
        }
        fn open(&mut self, spot: &Spot, caps: &DfuCaps) -> Result<Box<dyn DfuPort>, BackupError> {
            SimUsb.open(spot, caps)
        }
        fn wait(&mut self, ms: u64) {
            // Real time passes a little, so the simulated restart happens,
            // but the long waits for a stuck device are skipped through.
            std::thread::sleep(std::time::Duration::from_millis(ms.min(20)));
        }
    }
}

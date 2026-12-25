// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Firmware backup: read a device's firmware and save a copy where the
//! person picks. Making a backup is read-only.
//!
//! The owner's plan (Dec 16 2026): Lantern reads the device's firmware and
//! saves it, with a checksum and a small info file, to a folder the person
//! picks. Later that day the project owner asked for putting a backup back
//! too (`firmware_restore.rs`, very experimental). The writing pieces here
//! are [`DfuWrite`] and [`dfu_download`], used only by that module; on real
//! gear the port refuses them until [`unlock_real_writes`] is turned on
//! (through the window's three warnings, until Lantern Audio closes).
//!
//! Real gear (EXPERIMENTAL, the project owner, Dec 16 2026: keep features in
//! so testers can try them, and "Add the switch"): the standard USB
//! firmware mode (DFU). Its two reading requests, GETSTATUS and UPLOAD, go
//! through [`DfuPort`], which can't send anything else. Switching a device
//! into firmware mode and back (DETACH, a USB reset) is in
//! `firmware_switch.rs`. A backup never sends DNLOAD, CLRSTATUS or ABORT. Nobody
//! upstream has documented how Beacn gear gives firmware back (checked Dec
//! 16 2026: beacn-lib and beacn-utility have no firmware read), so this is
//! untested on real gear and the window says so. Simulated devices
//! (`LANTERN_SIM`) pretend to switch and give made-up images from
//! `beacn_lib::sim`; demo (pretend) devices have no firmware to read.
//!
//! What can be looked at safely on real gear already: the USB descriptors
//! Linux keeps for every device in `/sys`. Reading that file doesn't talk to
//! the device. [`dfu_caps`] looks in it for the standard USB firmware mode
//! (DFU) and whether the device says it can give its firmware back, so the
//! window can show what Lantern sees ahead of the gear check.
//!
//! A saved backup is a folder holding:
//! - `firmware.bin`, the image as read (read twice and compared first);
//! - `firmware.sha256`, its checksum in the `sha256sum` format;
//! - `backup-info.json`: model, firmware version, date (UTC), size,
//!   checksum, app version. Never the serial number, the PC's name or any
//!   path, so a backup can't give those away.
//!
//! It's Beacn's firmware, so a backup stays on the person's own computer as
//! a personal copy. Lantern never uploads it, puts it in a bug report or
//! ships one.

use crate::device_api::DeviceKind;
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// What the info file calls itself.
pub const FORMAT: &str = "lantern-audio-firmware-backup";
/// Bumped if the folder's layout ever changes.
pub const FORMAT_VERSION: u64 = 1;
pub const IMAGE_FILE: &str = "firmware.bin";
pub const SUM_FILE: &str = "firmware.sha256";
pub const INFO_FILE: &str = "backup-info.json";
/// Biggest image Lantern reads or accepts. Beacn's devices hold far less;
/// this only stops a broken read or a strange file using all the memory.
pub const MAX_IMAGE: usize = 16 * 1024 * 1024;
/// Smallest image that could be real firmware; less means the read was cut.
pub const MIN_IMAGE: usize = 4 * 1024;
/// Biggest info or checksum file read back.
const MAX_SMALL_FILE: u64 = 64 * 1024;

/// The device to back up, as the window knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub id: String,
    pub kind: DeviceKind,
    pub firmware: String,
}

/// Where a device id says the device is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// A demo-mode pretend device: no firmware to read.
    Pretend,
    /// A device on the simulated USB bus, at this address.
    Simulated(u8),
    /// A real USB device, at this bus and address.
    Real { bus: u32, address: u8 },
    /// An id Lantern doesn't make.
    Unknown,
}

/// Work out where a device is from its id (`demo:...`, `usb:sim.N`,
/// `usb:BUS.ADDRESS`).
pub fn route(id: &str) -> Route {
    if id.starts_with("demo:") {
        return Route::Pretend;
    }
    let Some(loc) = id.strip_prefix("usb:") else { return Route::Unknown };
    let Some((bus, addr)) = loc.rsplit_once('.') else { return Route::Unknown };
    let Ok(address) = addr.parse::<u8>() else { return Route::Unknown };
    if bus == beacn_lib::sim::BUS_ID {
        return Route::Simulated(address);
    }
    match bus.parse::<u32>() {
        Ok(bus) => Route::Real { bus, address },
        Err(_) => Route::Unknown,
    }
}

/// What can go wrong, each with plain words for the window.
#[derive(Debug, Clone, PartialEq)]
pub enum BackupError {
    /// Pretend devices in demo mode have no firmware.
    Pretend,
    /// Real gear that offers no safe way to read its firmware back.
    NoRead(NoRead),
    /// The device isn't there any more.
    Unplugged,
    /// Another app has the device open.
    Busy,
    /// No permission to open the device.
    NoPermission,
    /// The read failed part way.
    ReadFailed,
    /// The image is too small or too big to be a whole firmware.
    BadSize(usize),
    /// Two reads in a row gave different images.
    ReadsDiffer,
    /// The folder picked can't be used.
    Folder(String),
    /// Saving failed (disk full, no permission, ...).
    Save(String),
    /// A saved backup doesn't check out.
    BadBackup(String),
    /// A backup made for another model.
    WrongModel { backup: String, device: String },
    /// The person pressed Stop.
    Cancelled,
    /// The device says it can't take firmware back.
    NoDownload,
    /// Putting firmware back on real gear hasn't been unlocked.
    RealWriteLocked,
    /// The device refused the new firmware before anything was written.
    WriteRefused,
    /// Putting firmware back stopped part way.
    WriteFailed,
    /// After putting it back, what's on the device isn't the backup.
    WriteMismatch,
    /// A backup from a simulated device for real gear, or the other way.
    WrongKindOfBackup { simulated: bool },
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BackupError::Pretend => write!(f, "Pretend devices in demo mode have no firmware to back up. Plug in your Beacn gear to back up its firmware."),
            BackupError::NoRead(why) => write!(f, "{why}"),
            BackupError::Unplugged => write!(f, "The device was unplugged, so no backup was made. Plug it back in and try again."),
            BackupError::Busy => write!(f, "Another app is using the device right now, for example Beacn Utility. Close that app and try again. No backup was made."),
            BackupError::NoPermission => write!(f, "Lantern Audio isn't allowed to open this device yet. Use \"Allow Lantern Audio to use your Beacn gear\" on the Devices page, then try again."),
            BackupError::ReadFailed => write!(f, "Reading the firmware stopped part way, so no backup was made. Check the cable and try again."),
            BackupError::BadSize(n) => write!(f, "The device gave back {n} bytes, which can't be a whole firmware, so no backup was made. Try again."),
            BackupError::ReadsDiffer => write!(f, "Lantern Audio read the firmware twice and got two different copies, so it didn't save either. Try another USB port or cable, then try again."),
            BackupError::Folder(why) => write!(f, "That folder can't be used: {why}. Pick another folder."),
            BackupError::Save(why) => write!(f, "The backup couldn't be saved: {why}. Nothing was left behind; pick another folder or free some space and try again."),
            BackupError::BadBackup(why) => write!(f, "This isn't a good firmware backup: {why}."),
            BackupError::WrongModel { backup, device } => write!(f, "This backup is from a {backup}, not a {device}."),
            BackupError::Cancelled => write!(f, "Stopped, so no backup was made."),
            BackupError::NoDownload => write!(f, "This device says it can't take firmware back. Nothing was changed."),
            BackupError::RealWriteLocked => write!(f, "Putting firmware back on real gear is switched off. Nothing was changed."),
            BackupError::WriteRefused => write!(f, "The device said no to taking the firmware, so nothing was written."),
            BackupError::WriteFailed => write!(f, "Putting the firmware back stopped part way."),
            BackupError::WriteMismatch => write!(f, "After putting the firmware back, what's on the device doesn't match the backup."),
            BackupError::WrongKindOfBackup { simulated: true } => {
                write!(f, "This backup is a made-up test image from a simulated device, so it can't go on real gear. Nothing was changed.")
            }
            BackupError::WrongKindOfBackup { simulated: false } => {
                write!(f, "This backup is from real gear, so it can't go on a simulated device. Nothing was changed.")
            }
        }
    }
}

impl std::error::Error for BackupError {}

/// Why real gear can't be read, in plain words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRead {
    /// The device shows no firmware mode at all.
    NotShown,
    /// It said no to switching into firmware mode.
    SwitchRefused,
    /// It was asked to switch into firmware mode but stayed as it was.
    DidntSwitch,
    /// It's in firmware mode but says it can't give its firmware back.
    NoUpload,
    /// It answered, but isn't ready to give its firmware back.
    NotReady,
    /// Lantern Audio couldn't look at its USB details.
    CantLook,
}

impl fmt::Display for NoRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NoRead::NotShown => "This device doesn't offer a way to read its firmware back while it's running, so it can't be backed up yet. Nothing was sent to it and nothing changed.",
            NoRead::SwitchRefused => "The device said no to switching into its firmware mode, so it stayed as it was. Nothing was changed.",
            NoRead::DidntSwitch => "The device didn't switch into its firmware mode, so nothing was read. Nothing was changed.",
            NoRead::NoUpload => "This device says it can't give its firmware back. Nothing was changed.",
            NoRead::NotReady => "The device isn't ready to give its firmware back right now. Unplug it, plug it back in, then try again. Nothing was changed.",
            NoRead::CantLook => "Lantern Audio couldn't look at this device's USB details, so it didn't try to read anything. Nothing was changed.",
        })
    }
}

/// Where Linux keeps every USB device's details.
pub const SYS_USB: &str = "/sys/bus/usb/devices";

/// The two reading requests of the standard USB firmware mode (DFU). There
/// is no way to name a download, erase, abort, clear-status or vendor
/// request here; switching modes is `firmware_switch::Nudge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DfuRead {
    /// GETSTATUS (request 3): six bytes saying how the device is doing.
    Status,
    /// UPLOAD (request 2): the next piece of firmware, `length` bytes at most.
    Upload { block: u16, length: u16 },
}

impl DfuRead {
    /// bRequest for the SETUP packet.
    pub fn request(self) -> u8 {
        match self {
            DfuRead::Status => 3,
            DfuRead::Upload { .. } => 2,
        }
    }
    /// wValue and wLength for the SETUP packet.
    pub fn value_and_length(self) -> (u16, u16) {
        match self {
            DfuRead::Status => (0, 6),
            DfuRead::Upload { block, length } => (block, length),
        }
    }
}

/// The requests that put firmware back (standard USB firmware mode, DFU
/// 1.1). Only `dfu_download` sends them, and only after every check in
/// `firmware_restore.rs` has passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DfuWrite<'a> {
    /// DNLOAD (request 1): the next piece of firmware. An empty piece says
    /// the firmware is all there.
    Download { block: u16, data: &'a [u8] },
    /// CLRSTATUS (request 4): clear an error so the device is idle again.
    ClearStatus,
    /// ABORT (request 6): drop an unfinished download and go back to idle.
    Abort,
}

impl DfuWrite<'_> {
    /// bRequest for the SETUP packet.
    pub fn request(self) -> u8 {
        match self {
            DfuWrite::Download { .. } => 1,
            DfuWrite::ClearStatus => 4,
            DfuWrite::Abort => 6,
        }
    }
}

/// What went wrong talking to the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortError {
    Gone,
    /// The device refused the request.
    Refused,
    Other,
}

impl From<PortError> for BackupError {
    fn from(e: PortError) -> Self {
        match e {
            PortError::Gone => BackupError::Unplugged,
            PortError::Refused => BackupError::NoRead(NoRead::NotReady),
            PortError::Other => BackupError::ReadFailed,
        }
    }
}

/// A firmware-mode interface: class requests to one interface, nothing
/// else. Reads are always allowed; a port that can't put firmware back
/// refuses every write.
pub trait DfuPort {
    fn read(&mut self, req: DfuRead) -> Result<Vec<u8>, PortError>;
    fn write(&mut self, req: DfuWrite) -> Result<(), PortError> {
        let _ = req;
        Err(PortError::Refused)
    }
}

/// How the device is doing, from GETSTATUS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DfuStatus {
    /// bStatus: 0 is OK.
    pub status: u8,
    /// How long to wait before asking again, in ms.
    pub poll_ms: u32,
    /// bState: 2 idle, 4 busy taking a piece, 5 ready for the next piece,
    /// 6/7 finishing, 8 waiting for a reset, 10 error.
    pub state: u8,
}

fn get_status(port: &mut dyn DfuPort) -> Result<DfuStatus, BackupError> {
    let b = port.read(DfuRead::Status).map_err(write_error)?;
    if b.len() < 6 {
        return Err(BackupError::WriteFailed);
    }
    Ok(DfuStatus { status: b[0], poll_ms: u32::from_le_bytes([b[1], b[2], b[3], 0]), state: b[4] })
}

fn write_error(e: PortError) -> BackupError {
    match e {
        PortError::Gone => BackupError::Unplugged,
        _ => BackupError::WriteFailed,
    }
}

/// The longest a device may ask to be left alone between pieces.
const MAX_POLL_MS: u32 = 5_000;
/// How many times to ask while one piece or the finish is under way.
const MAX_POLLS: u32 = 200;

/// Put a firmware image on a device in firmware mode, piece by piece
/// (DFU 1.1 download). The device must be idle (an old error is cleared
/// first). `wrote` hears how many bytes are on the device so far.
/// `wait` waits as long as the device asks between pieces.
///
/// Errors: `WriteRefused` if the device said no before the first piece was
/// taken (nothing changed); `WriteFailed` or `Unplugged` after that (the
/// device may now hold only part of it).
pub fn dfu_download(port: &mut dyn DfuPort, image: &[u8], transfer_size: u16, wrote: &mut dyn FnMut(usize), wait: &mut dyn FnMut(u64)) -> Result<(), BackupError> {
    check_size(image.len())?;
    let mut st = get_status(port)?;
    if st.state == 10 || st.status != 0 {
        port.write(DfuWrite::ClearStatus).map_err(write_error)?;
        st = get_status(port)?;
    }
    if st.state != 2 {
        let _ = port.write(DfuWrite::Abort);
        st = get_status(port)?;
    }
    if st.state != 2 || st.status != 0 {
        return Err(BackupError::WriteRefused);
    }
    let length = usize::from(transfer_size.clamp(64, 4096));
    let mut block: u16 = 0;
    let mut sent = 0;
    for piece in image.chunks(length) {
        let first = sent == 0;
        let refused = |e: BackupError| if first && e != BackupError::Unplugged { BackupError::WriteRefused } else { e };
        port.write(DfuWrite::Download { block, data: piece }).map_err(|e| refused(write_error(e)))?;
        settle_piece(port, wait, &[5]).map_err(refused)?;
        sent += piece.len();
        wrote(sent);
        block = block.wrapping_add(1);
    }
    // The empty piece: the firmware is all there. The device then checks
    // and keeps it, and is idle again or waits for a reset.
    port.write(DfuWrite::Download { block, data: &[] }).map_err(write_error)?;
    settle_piece(port, wait, &[2, 8])
}

/// Ask how the device is doing until it reaches one of `done`, waiting as
/// long as it asks in between.
fn settle_piece(port: &mut dyn DfuPort, wait: &mut dyn FnMut(u64), done: &[u8]) -> Result<(), BackupError> {
    for _ in 0..MAX_POLLS {
        let st = get_status(port)?;
        if st.status != 0 || st.state == 10 {
            return Err(BackupError::WriteFailed);
        }
        if done.contains(&st.state) {
            return Ok(());
        }
        // 4: busy with a piece; 6, 7: finishing.
        if !matches!(st.state, 4 | 6 | 7) {
            return Err(BackupError::WriteFailed);
        }
        wait(u64::from(st.poll_ms.clamp(1, MAX_POLL_MS)));
    }
    Err(BackupError::WriteFailed)
}

/// Read the whole firmware through UPLOAD, piece by piece, until the device
/// sends a short piece (the standard end of an upload). A device that isn't
/// idle and error-free first is left alone. If the image would pass the size
/// limit, or `stop` says to stop, reading stops between pieces.
pub fn dfu_upload(port: &mut dyn DfuPort, transfer_size: u16, stop: &dyn Fn() -> bool) -> Result<Vec<u8>, BackupError> {
    let status = port.read(DfuRead::Status)?;
    // bStatus 0 is OK; bState 2 is dfuIDLE, 9 is dfuUPLOAD-IDLE.
    if status.len() < 6 || status[0] != 0 || !matches!(status[4], 2 | 9) {
        return Err(BackupError::NoRead(NoRead::NotReady));
    }
    let length = transfer_size.clamp(64, 4096);
    let mut out = Vec::new();
    let mut block: u16 = 0;
    loop {
        if stop() {
            return Err(BackupError::Cancelled);
        }
        let piece = port.read(DfuRead::Upload { block, length })?;
        if piece.len() > usize::from(length) {
            return Err(BackupError::ReadFailed);
        }
        out.extend_from_slice(&piece);
        if out.len() > MAX_IMAGE {
            return Err(BackupError::BadSize(out.len()));
        }
        if piece.len() < usize::from(length) {
            return Ok(out);
        }
        block = block.wrapping_add(1);
    }
}

/// The real USB port: one claimed interface, and only `control_in`.
pub(crate) struct UsbPort {
    pub(crate) iface: beacn_lib::nusb::Interface,
    pub(crate) number: u8,
}

impl DfuPort for UsbPort {
    /// Writes reach real gear only while they're unlocked (see
    /// [`unlock_real_writes`]); otherwise every write is refused here too.
    fn write(&mut self, req: DfuWrite) -> Result<(), PortError> {
        use beacn_lib::nusb::transfer::{ControlOut, ControlType, Recipient, TransferError};
        use beacn_lib::nusb::MaybeFuture;
        if !real_writes_unlocked() {
            return Err(PortError::Refused);
        }
        let (value, data): (u16, &[u8]) = match req {
            DfuWrite::Download { block, data } => (block, data),
            DfuWrite::ClearStatus | DfuWrite::Abort => (0, &[]),
        };
        let ask = ControlOut { control_type: ControlType::Class, recipient: Recipient::Interface, request: req.request(), value, index: u16::from(self.number), data };
        self.iface.control_out(ask, std::time::Duration::from_secs(5)).wait().map_err(|e| match e {
            TransferError::Disconnected => PortError::Gone,
            TransferError::Stall => PortError::Refused,
            _ => PortError::Other,
        })
    }

    fn read(&mut self, req: DfuRead) -> Result<Vec<u8>, PortError> {
        use beacn_lib::nusb::transfer::{ControlIn, ControlType, Recipient, TransferError};
        use beacn_lib::nusb::MaybeFuture;
        let (value, length) = req.value_and_length();
        let ask = ControlIn { control_type: ControlType::Class, recipient: Recipient::Interface, request: req.request(), value, index: u16::from(self.number), length };
        self.iface.control_in(ask, std::time::Duration::from_secs(2)).wait().map_err(|e| match e {
            TransferError::Disconnected => PortError::Gone,
            TransferError::Stall => PortError::Refused,
            _ => PortError::Other,
        })
    }
}

/// EXPERIMENTAL: putting firmware back on real gear. Off every time
/// Lantern Audio starts; turned on only by the three warnings on the
/// Devices page (the project owner's decision, Dec 16 2026: greyed out with
/// a warning button, several steps to turn on, so nobody does it by
/// accident). Never saved anywhere.
static REAL_WRITES_UNLOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turn putting firmware back on real gear on or off, until Lantern Audio
/// closes.
pub fn unlock_real_writes(on: bool) {
    REAL_WRITES_UNLOCKED.store(on, std::sync::atomic::Ordering::SeqCst);
}

/// True once the warnings have been gone through since Lantern Audio
/// started.
pub fn real_writes_unlocked() -> bool {
    REAL_WRITES_UNLOCKED.load(std::sync::atomic::Ordering::SeqCst)
}

/// Where a device is, for the switch, or why it can't be backed up.
pub fn spot_for(target: &Target) -> Result<crate::firmware_switch::Spot, BackupError> {
    use crate::firmware_switch::{SimUsb, SysUsb};
    match route(&target.id) {
        Route::Pretend => Err(BackupError::Pretend),
        Route::Unknown => Err(BackupError::Unplugged),
        Route::Simulated(address) => SimUsb::spot_of(address).ok_or(BackupError::Unplugged),
        // Real gear is never touched while simulated USB is on.
        Route::Real { .. } if beacn_lib::sim::current().is_some() => Err(BackupError::Unplugged),
        Route::Real { bus, address } => SysUsb::spot_of(Path::new(SYS_USB), bus, address).ok_or(BackupError::NoRead(NoRead::CantLook)),
    }
}

/// How big a simulated device says its firmware is (real gear doesn't say).
pub fn expected_size(target: &Target) -> Option<usize> {
    match route(&target.id) {
        Route::Simulated(address) => beacn_lib::sim::current()?
            .devices()
            .into_iter()
            .find(|d| d.address() == address && d.is_plugged())
            .map(|d| d.firmware_size()),
        _ => None,
    }
}

/// Keep an image only if both reads match and the size makes sense, so a
/// cut-short or garbled read is never saved as a backup.
pub fn check_pair(first: Vec<u8>, second: Vec<u8>, expected: Option<usize>) -> Result<Vec<u8>, BackupError> {
    check_size(first.len())?;
    if expected.is_some_and(|n| n != first.len()) {
        return Err(BackupError::BadSize(first.len()));
    }
    if first != second {
        return Err(BackupError::ReadsDiffer);
    }
    Ok(first)
}

fn check_size(n: usize) -> Result<(), BackupError> {
    if (MIN_IMAGE..=MAX_IMAGE).contains(&n) { Ok(()) } else { Err(BackupError::BadSize(n)) }
}

/// SHA-256 of some bytes, as lower-case hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// What `backup-info.json` holds.
#[derive(Debug, Clone, PartialEq)]
pub struct BackupInfo {
    pub kind: DeviceKind,
    pub firmware: String,
    /// When it was saved, UTC, as `YYYY-MM-DD HH:MM`.
    pub saved_utc: String,
    pub size: usize,
    pub sha256: String,
    pub app_version: String,
    /// True for a made-up image from a simulated device.
    pub simulated: bool,
}

impl BackupInfo {
    pub fn new(target: &Target, image: &[u8], simulated: bool, now_utc: &str) -> BackupInfo {
        BackupInfo {
            kind: target.kind,
            firmware: clean_version(&target.firmware),
            saved_utc: now_utc.to_string(),
            size: image.len(),
            sha256: sha256_hex(image),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            simulated,
        }
    }

    pub fn to_json(&self) -> String {
        let v = serde_json::json!({
            "kind": FORMAT,
            "version": FORMAT_VERSION,
            "model": self.kind.label(),
            "model_code": self.kind.code(),
            "firmware": self.firmware,
            "saved_utc": self.saved_utc,
            "size": self.size,
            "sha256": self.sha256,
            "app_version": self.app_version,
            "simulated": self.simulated,
            "note": if self.simulated {
                "Made-up test image from a simulated device. Not real firmware."
            } else {
                "Personal backup of this device's firmware, made by Lantern Audio. Keep it on your own computer; don't share it."
            },
        });
        let mut s = serde_json::to_string_pretty(&v).unwrap_or_default();
        s.push('\n');
        s
    }

    pub fn from_json(text: &str) -> Result<BackupInfo, BackupError> {
        let bad = |why: &str| BackupError::BadBackup(why.to_string());
        let v: serde_json::Value = serde_json::from_str(text).map_err(|_| bad("its info file can't be read"))?;
        if v.get("kind").and_then(|k| k.as_str()) != Some(FORMAT) {
            return Err(bad("its info file isn't from Lantern Audio"));
        }
        if v.get("version").and_then(|k| k.as_u64()) != Some(FORMAT_VERSION) {
            return Err(bad("it was made by a newer Lantern Audio"));
        }
        let code = v.get("model_code").and_then(|k| k.as_str()).unwrap_or("");
        let kind = DeviceKind::ALL.into_iter().find(|k| k.code() == code).ok_or_else(|| bad("its info file names no Beacn model"))?;
        let firmware = v.get("firmware").and_then(|k| k.as_str()).map(clean_version).unwrap_or_default();
        let size = v.get("size").and_then(|k| k.as_u64()).ok_or_else(|| bad("its info file has no size"))? as usize;
        let sha256 = v.get("sha256").and_then(|k| k.as_str()).unwrap_or("").to_string();
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
            return Err(bad("its info file has no proper checksum"));
        }
        Ok(BackupInfo {
            kind,
            firmware,
            saved_utc: v.get("saved_utc").and_then(|k| k.as_str()).map(|s| s.chars().filter(|c| c.is_ascii_digit() || " -:".contains(*c)).take(16).collect()).unwrap_or_default(),
            size,
            sha256,
            app_version: v.get("app_version").and_then(|k| k.as_str()).map(clean_version).unwrap_or_default(),
            simulated: v.get("simulated").and_then(|k| k.as_bool()).unwrap_or(false),
        })
    }
}

/// Keep only what a version number has (digits and dots), at most 24.
pub(crate) fn clean_version(v: &str) -> String {
    let s: String = v.chars().filter(|c| c.is_ascii_digit() || *c == '.').take(24).collect();
    if s.is_empty() { "unknown".to_string() } else { s }
}

/// The folder name for a backup, for example
/// `Beacn Mic firmware 1.3.2.40, 2026-12-16 2148`. Made only from the model,
/// version and time, so it's always a safe single name.
pub fn folder_name(info: &BackupInfo) -> String {
    let when: String = info.saved_utc.chars().filter(|c| c.is_ascii_digit() || *c == '-' || *c == ' ').collect();
    let mut name = format!("{} firmware {}, {}", info.kind.label(), info.firmware, when.trim());
    if info.simulated {
        name.push_str(" (simulated)");
    }
    name
}

/// The time now, UTC, as `YYYY-MM-DD HH:MM`.
pub fn now_utc() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    utc_from_secs(secs)
}

/// Seconds since 1970 to `YYYY-MM-DD HH:MM` (UTC), by the usual civil
/// calendar sums.
pub fn utc_from_secs(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", rem / 3_600, rem % 3_600 / 60)
}

fn io_why(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "Lantern Audio isn't allowed to write there".to_string(),
        std::io::ErrorKind::StorageFull => "the disk is full".to_string(),
        std::io::ErrorKind::ReadOnlyFilesystem => "that place can't be written to".to_string(),
        std::io::ErrorKind::NotFound => "the folder isn't there any more".to_string(),
        _ => "the computer refused to write the files".to_string(),
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Save a backup in a new folder inside `parent` and check it back from
/// disk. The files are written into a hidden folder first and renamed into
/// place when complete, so a failed save never leaves a half backup that
/// looks whole. An existing folder of the same name is never replaced; the
/// new one gets " 2", " 3", ... instead.
pub fn save(parent: &Path, image: &[u8], info: &BackupInfo) -> Result<PathBuf, BackupError> {
    check_size(image.len())?;
    if info.size != image.len() || info.sha256 != sha256_hex(image) {
        return Err(BackupError::Save("the copy changed before it was saved".into()));
    }
    let meta = std::fs::metadata(parent).map_err(|_| BackupError::Folder("it isn't there".into()))?;
    if !meta.is_dir() {
        return Err(BackupError::Folder("it isn't a folder".into()));
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = parent.join(format!(".lantern-firmware-backup-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&tmp).map_err(|e| BackupError::Folder(io_why(&e)))?;
    let wrote = (|| -> std::io::Result<()> {
        write_new(&tmp.join(IMAGE_FILE), image)?;
        write_new(&tmp.join(SUM_FILE), format!("{}  {IMAGE_FILE}\n", info.sha256).as_bytes())?;
        write_new(&tmp.join(INFO_FILE), info.to_json().as_bytes())?;
        Ok(())
    })();
    if let Err(e) = wrote {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(BackupError::Save(io_why(&e)));
    }
    let base = folder_name(info);
    let mut done = None;
    for n in 1..=99 {
        let name = if n == 1 { base.clone() } else { format!("{base} {n}") };
        let dest = parent.join(&name);
        // Never rename over anything, an empty folder included (Linux would
        // allow that): claim the name first with a folder of our own, which
        // fails if anything already has it, then move the backup onto it.
        match std::fs::create_dir(&dest) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&tmp);
                return Err(BackupError::Save(io_why(&e)));
            }
        }
        match std::fs::rename(&tmp, &dest) {
            Ok(()) => {
                done = Some(dest);
                break;
            }
            Err(e) => {
                let _ = std::fs::remove_dir(&dest);
                let _ = std::fs::remove_dir_all(&tmp);
                return Err(BackupError::Save(io_why(&e)));
            }
        }
    }
    let Some(dest) = done else {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(BackupError::Folder("it already holds 99 backups with this name".into()));
    };
    // Read it back from disk: what's there is what counts.
    match verify(&dest) {
        Ok(back) if back == *info => Ok(dest),
        Ok(_) | Err(_) => {
            let _ = std::fs::remove_dir_all(&dest);
            Err(BackupError::Save("the saved copy didn't read back the same".into()))
        }
    }
}

/// Read a small, ordinary file (not a link, device or folder), at most
/// `limit` bytes.
fn read_plain(path: &Path, limit: u64, what: &str) -> Result<Vec<u8>, BackupError> {
    let bad = |why: String| BackupError::BadBackup(why);
    let meta = std::fs::symlink_metadata(path).map_err(|_| bad(format!("its {what} is missing")))?;
    if !meta.file_type().is_file() {
        return Err(bad(format!("its {what} isn't an ordinary file")));
    }
    if meta.len() > limit {
        return Err(bad(format!("its {what} is far too big")));
    }
    let mut out = Vec::with_capacity(meta.len() as usize);
    let f = std::fs::File::open(path).map_err(|_| bad(format!("its {what} can't be read")))?;
    // Check what was really opened too, in case the file was swapped.
    if !f.metadata().is_ok_and(|m| m.file_type().is_file()) {
        return Err(bad(format!("its {what} isn't an ordinary file")));
    }
    f.take(limit + 1).read_to_end(&mut out).map_err(|_| bad(format!("its {what} can't be read")))?;
    if out.len() as u64 > limit {
        return Err(bad(format!("its {what} is far too big")));
    }
    Ok(out)
}

/// Check a saved backup folder: the info file is Lantern's, the image is
/// there with the size and checksum the info file and the checksum file
/// give. Nothing is written. A backup that passes is safe to trust as the
/// copy that was read; it says nothing about whether a device would take it.
pub fn verify(folder: &Path) -> Result<BackupInfo, BackupError> {
    verify_with_image(folder).map(|(info, _)| info)
}

/// A saved backup made for this model, checked as `verify` does, with its
/// firmware image, for putting it back.
pub fn load_for(folder: &Path, kind: DeviceKind) -> Result<(BackupInfo, Vec<u8>), BackupError> {
    let (info, image) = verify_with_image(folder)?;
    if info.kind != kind {
        return Err(BackupError::WrongModel { backup: info.kind.label().into(), device: kind.label().into() });
    }
    Ok((info, image))
}

fn verify_with_image(folder: &Path) -> Result<(BackupInfo, Vec<u8>), BackupError> {
    let meta = std::fs::symlink_metadata(folder).map_err(|_| BackupError::BadBackup("the folder isn't there".into()))?;
    if !meta.is_dir() {
        return Err(BackupError::BadBackup("it isn't a backup folder".into()));
    }
    let info_text = read_plain(&folder.join(INFO_FILE), MAX_SMALL_FILE, "info file")?;
    let info = BackupInfo::from_json(&String::from_utf8_lossy(&info_text))?;
    let image = read_plain(&folder.join(IMAGE_FILE), MAX_IMAGE as u64, "firmware file")?;
    if image.len() != info.size {
        return Err(BackupError::BadBackup("its firmware file isn't the size it was saved at".into()));
    }
    let sum = sha256_hex(&image);
    if sum != info.sha256 {
        return Err(BackupError::BadBackup("its firmware file has changed since it was saved".into()));
    }
    let sum_text = read_plain(&folder.join(SUM_FILE), MAX_SMALL_FILE, "checksum file")?;
    let listed = String::from_utf8_lossy(&sum_text).split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if listed != sum {
        return Err(BackupError::BadBackup("its checksum file doesn't match the firmware file".into()));
    }
    Ok((info, image))
}

/// [`verify`], and refuse a backup made for another model.
pub fn verify_for(folder: &Path, kind: DeviceKind) -> Result<BackupInfo, BackupError> {
    let info = verify(folder)?;
    if info.kind != kind {
        return Err(BackupError::WrongModel { backup: info.kind.label().into(), device: kind.label().into() });
    }
    Ok(info)
}

/// What a device's USB descriptors say about the standard firmware mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DfuCaps {
    /// The device says it can take new firmware.
    pub can_download: bool,
    /// The device says it can give its firmware back (what a backup needs).
    pub can_upload: bool,
    /// Largest piece it sends or takes at a time, if it said.
    pub transfer_size: u16,
    /// The firmware-mode interface's number.
    pub interface: u8,
    /// True when the device is already in firmware mode (protocol 2), not
    /// just able to switch into it (protocol 1).
    pub dfu_mode: bool,
    /// The device restarts into firmware mode by itself after DETACH; if
    /// not, it waits for a USB reset.
    pub will_detach: bool,
    /// How long the device waits for that reset, in milliseconds.
    pub detach_timeout_ms: u16,
}

/// Look through raw USB descriptors (the `descriptors` file Linux keeps in
/// /sys for every device) for a DFU interface (class 0xFE, subclass 0x01)
/// and its functional descriptor (type 0x21). Returns `None` when the device
/// shows no DFU interface. Only reads the bytes given; malformed input just
/// ends the search.
pub fn dfu_caps(desc: &[u8]) -> Option<DfuCaps> {
    let mut i = 0usize;
    let mut in_dfu = false;
    let mut found = None;
    while i + 2 <= desc.len() {
        let len = desc[i] as usize;
        if len < 2 || i + len > desc.len() {
            break;
        }
        let kind = desc[i + 1];
        let d = &desc[i..i + len];
        match kind {
            // Interface: class, subclass at 5, 6.
            0x04 if len >= 9 => {
                in_dfu = d[5] == 0xFE && d[6] == 0x01 && found.is_none();
                if in_dfu {
                    found = Some(DfuCaps { interface: d[2], dfu_mode: d[7] == 2, ..DfuCaps::default() });
                }
            }
            // DFU functional descriptor: attributes at 2, detach timeout at
            // 3..5, transfer size at 5..7.
            0x21 if in_dfu && len >= 7 => {
                if let Some(c) = found.as_mut() {
                    c.can_download = d[2] & 0x01 != 0;
                    c.can_upload = d[2] & 0x02 != 0;
                    c.will_detach = d[2] & 0x08 != 0;
                    c.detach_timeout_ms = u16::from_le_bytes([d[3], d[4]]);
                    c.transfer_size = u16::from_le_bytes([d[5], d[6]]);
                }
            }
            _ => {}
        }
        i += len;
    }
    found
}

/// Find a real device's descriptors in /sys (under `root`, normally
/// `/sys/bus/usb/devices`) by its bus and address, and read them. Reading
/// this file doesn't talk to the device.
pub fn read_descriptors(root: &Path, bus: u32, address: u8) -> Option<Vec<u8>> {
    let entries = std::fs::read_dir(root).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        let num = |f: &str| std::fs::read_to_string(p.join(f)).ok().and_then(|s| s.trim().parse::<u32>().ok());
        if num("busnum") == Some(bus) && num("devnum") == Some(u32::from(address)) {
            return read_plain(&p.join("descriptors"), MAX_SMALL_FILE, "descriptors").ok();
        }
    }
    None
}

/// Where firmware backup stands for one device, for the window.
#[derive(Debug, Clone, PartialEq)]
pub struct Readiness {
    /// "ready", "experimental" (real gear that can be tried), "noread"
    /// (real gear that can't be read safely), "pretend" or "gone".
    pub state: &'static str,
    /// One or two plain sentences.
    pub text: String,
    /// For real gear: what the device shows, for a bug report. Model,
    /// firmware version and USB firmware-mode details only: never the
    /// serial, a path or the PC's name.
    pub report: String,
}

/// Can this device be backed up now? `sys_root` is where to look for real
/// devices' descriptors (`/sys/bus/usb/devices`).
pub fn readiness(target: &Target, sys_root: &Path) -> Readiness {
    let plain = |state, text: String| Readiness { state, text, report: String::new() };
    match route(&target.id) {
        Route::Pretend => plain("pretend", BackupError::Pretend.to_string()),
        Route::Unknown => plain("gone", BackupError::Unplugged.to_string()),
        Route::Simulated(_) => plain(
            "ready",
            "This is a simulated device. It pretends to switch into firmware mode and back, and a backup saves a made-up test image, clearly marked as not real.".into(),
        ),
        Route::Real { bus, address } => {
            let desc = read_descriptors(sys_root, bus, address);
            let caps = desc.as_deref().and_then(dfu_caps);
            let shows = match (&desc, caps) {
                (None, _) => "couldn't be looked at".to_string(),
                (Some(_), None) => "no firmware mode".to_string(),
                (Some(_), Some(c)) => format!(
                    "firmware mode {}, can give firmware back: {}, can take firmware: {}, restarts by itself: {}, piece size {}",
                    if c.dfu_mode { "on now" } else { "available (needs a switch)" },
                    if c.can_upload { "yes" } else { "no" },
                    if c.can_download { "yes" } else { "no" },
                    if c.will_detach { "yes" } else { "no" },
                    c.transfer_size
                ),
            };
            let report = format!(
                "Lantern Audio {} firmware backup (experimental). Device: {}, firmware {}. USB details: {shows}.",
                env!("CARGO_PKG_VERSION"),
                target.kind.label(),
                clean_version(&target.firmware)
            );
            let (state, text) = match (&desc, caps) {
                (None, _) => ("noread", NoRead::CantLook.to_string()),
                (Some(_), None) => ("noread", NoRead::NotShown.to_string()),
                (Some(_), Some(c)) if !c.can_upload => ("noread", NoRead::NoUpload.to_string()),
                (Some(_), Some(c)) if c.dfu_mode => ("experimental", "Your device is in its firmware mode and says it can give its firmware back. Backing up real gear is new and untested, but it only reads.".to_string()),
                (Some(_), Some(_)) => (
                    "experimental",
                    "Your device says it can give its firmware back. To copy it, Lantern Audio switches it into its firmware mode for a moment and then back, so its sound stops until it's back. Backing up real gear is new and untested, but it only reads.".to_string(),
                ),
            };
            Readiness { state, text, report }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-fw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn mic(id: &str) -> Target {
        Target { id: id.into(), kind: DeviceKind::Mic, firmware: "1.3.2.40".into() }
    }

    fn image(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn ids_map_to_routes() {
        assert_eq!(route("demo:mic-1"), Route::Pretend);
        assert_eq!(route("usb:sim.3"), Route::Simulated(3));
        assert_eq!(route("usb:1.14"), Route::Real { bus: 1, address: 14 });
        assert_eq!(route("usb:1.999"), Route::Unknown);
        assert_eq!(route("usb:x.1"), Route::Unknown);
        assert_eq!(route("usb:/etc.1"), Route::Unknown);
        assert_eq!(route("nonsense"), Route::Unknown);
    }

    #[test]
    fn real_gear_is_never_touched_while_simulated_usb_is_on() {
        let _turn = crate::usb_backend::tests::sim_turn();
        beacn_lib::sim::install();
        assert_eq!(spot_for(&mic("usb:1.4")), Err(BackupError::Unplugged));
        beacn_lib::sim::uninstall();
        assert_eq!(spot_for(&mic("demo:mic-1")), Err(BackupError::Pretend));
        assert_eq!(spot_for(&mic("nonsense")), Err(BackupError::Unplugged));
    }

    /// A made-up device in firmware mode: records every request it gets.
    struct FakeDfu {
        image: Vec<u8>,
        status: [u8; 6],
        asked: Vec<DfuRead>,
        fail_at: Option<u16>,
    }
    impl DfuPort for FakeDfu {
        fn read(&mut self, req: DfuRead) -> Result<Vec<u8>, PortError> {
            self.asked.push(req);
            match req {
                DfuRead::Status => Ok(self.status.to_vec()),
                DfuRead::Upload { block, length } => {
                    if self.fail_at == Some(block) {
                        return Err(PortError::Gone);
                    }
                    let at = usize::from(block) * usize::from(length);
                    Ok(self.image.get(at..).unwrap_or(&[]).iter().take(usize::from(length)).copied().collect())
                }
            }
        }
    }
    fn fake(image: Vec<u8>) -> FakeDfu {
        FakeDfu { image, status: [0, 0, 0, 0, 2, 0], asked: Vec::new(), fail_at: None }
    }

    #[test]
    fn real_gear_reads_through_upload_only() {
        // Only the two reading requests exist, and they're 3 and 2.
        assert_eq!(DfuRead::Status.request(), 3);
        assert_eq!(DfuRead::Upload { block: 0, length: 64 }.request(), 2);

        let img = image(10_000);
        let mut dev = fake(img.clone());
        assert_eq!(dfu_upload(&mut dev, 4096, &|| false), Ok(img.clone()));
        assert_eq!(dev.asked[0], DfuRead::Status);
        assert!(dev.asked[1..].iter().enumerate().all(|(n, r)| *r == DfuRead::Upload { block: n as u16, length: 4096 }));
        assert_eq!(dev.asked.len(), 4);

        // An exact multiple of the piece size ends with an empty piece.
        let mut dev = fake(image(8192));
        assert_eq!(dfu_upload(&mut dev, 4096, &|| false).map(|v| v.len()), Ok(8192));
        // A silly piece size is kept within sense.
        let mut dev = fake(image(5000));
        assert_eq!(dfu_upload(&mut dev, 0, &|| false).map(|v| v.len()), Ok(5000));
        assert!(dev.asked.iter().all(|r| !matches!(r, DfuRead::Upload { length, .. } if *length != 64)));

        // Not idle, or in error: nothing but the status is asked.
        for status in [[0, 0, 0, 0, 5, 0], [3, 0, 0, 0, 2, 0], [0, 0, 0, 0, 10, 0]] {
            let mut dev = fake(image(5000));
            dev.status = status;
            assert_eq!(dfu_upload(&mut dev, 4096, &|| false), Err(BackupError::NoRead(NoRead::NotReady)));
            assert_eq!(dev.asked, vec![DfuRead::Status]);
        }
        // Unplugged part way.
        let mut dev = fake(image(20_000));
        dev.fail_at = Some(2);
        assert_eq!(dfu_upload(&mut dev, 4096, &|| false), Err(BackupError::Unplugged));
        // Stopped part way: no more pieces are asked for.
        let mut dev = fake(image(20_000));
        let asked = std::cell::Cell::new(0);
        let stop = || {
            asked.set(asked.get() + 1);
            asked.get() > 2
        };
        assert_eq!(dfu_upload(&mut dev, 4096, &stop), Err(BackupError::Cancelled));
        assert_eq!(dev.asked.len(), 3);
        // Never ends: stops at the size limit.
        let mut dev = fake(vec![7; MAX_IMAGE + 8192]);
        assert!(matches!(dfu_upload(&mut dev, 4096, &|| false), Err(BackupError::BadSize(_))));
    }

    #[test]
    fn two_matching_reads_are_kept_and_anything_odd_is_refused() {
        let good = image(70_000);
        assert_eq!(check_pair(good.clone(), good.clone(), None).unwrap(), good);
        assert_eq!(check_pair(good.clone(), good.clone(), Some(70_000)).unwrap(), good);
        let mut other = good.clone();
        other[500] ^= 1;
        assert_eq!(check_pair(good.clone(), other, None), Err(BackupError::ReadsDiffer));
        assert_eq!(check_pair(image(100), image(100), None), Err(BackupError::BadSize(100)));
        assert_eq!(check_pair(vec![0; MAX_IMAGE + 1], vec![0; MAX_IMAGE + 1], None), Err(BackupError::BadSize(MAX_IMAGE + 1)));
        // Two reads cut short at the same place match, so the size the
        // device said is what catches them.
        let short = image(20_000);
        assert_eq!(check_pair(short.clone(), short, Some(70_000)), Err(BackupError::BadSize(20_000)));
    }

    #[test]
    fn sha256_is_right() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }

    #[test]
    fn dates_come_out_right() {
        assert_eq!(utc_from_secs(0), "1970-01-01 00:00");
        assert_eq!(utc_from_secs(951_782_400), "2000-02-29 00:00");
        assert_eq!(utc_from_secs(1_797_458_880), "2026-12-16 22:08");
        assert_eq!(utc_from_secs(4_107_542_399), "2100-02-28 23:59");
    }

    #[test]
    fn a_backup_saves_checks_back_and_keeps_no_serial() {
        let dir = tmp("save");
        let img = image(70_000);
        let t = Target { id: "usb:sim.1".into(), kind: DeviceKind::Studio, firmware: "1.3.0.12".into() };
        let info = BackupInfo::new(&t, &img, true, "2026-12-16 21:50");
        let saved = save(&dir, &img, &info).unwrap();
        assert_eq!(saved.file_name().unwrap(), "Beacn Studio firmware 1.3.0.12, 2026-12-16 2150 (simulated)");
        assert_eq!(std::fs::read(saved.join(IMAGE_FILE)).unwrap(), img);
        assert_eq!(std::fs::read_to_string(saved.join(SUM_FILE)).unwrap(), format!("{}  firmware.bin\n", sha256_hex(&img)));
        let json = std::fs::read_to_string(saved.join(INFO_FILE)).unwrap();
        assert!(json.contains("\"model\": \"Beacn Studio\"") && json.contains("1.3.0.12") && json.contains("Not real firmware"));
        assert!(!json.to_lowercase().contains("serial") && !json.contains(dir.to_str().unwrap()));
        assert_eq!(verify(&saved).unwrap(), info);
        assert_eq!(verify_for(&saved, DeviceKind::Studio).unwrap(), info);
        assert_eq!(
            verify_for(&saved, DeviceKind::Mic),
            Err(BackupError::WrongModel { backup: "Beacn Studio".into(), device: "Beacn Mic".into() })
        );
        // No hidden working folder is left behind.
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1);
        // The same backup again doesn't replace the first.
        let again = save(&dir, &img, &info).unwrap();
        assert!(again.file_name().unwrap().to_str().unwrap().ends_with("(simulated) 2"));
        assert_eq!(verify(&saved).unwrap(), info);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_folder_of_the_same_name_is_left_alone() {
        let dir = tmp("empty");
        let img = image(9_000);
        let info = BackupInfo::new(&mic("usb:sim.1"), &img, true, "2026-12-16 21:50");
        std::fs::create_dir(dir.join(folder_name(&info))).unwrap();
        let saved = save(&dir, &img, &info).unwrap();
        assert!(saved.to_str().unwrap().ends_with(" 2"));
        assert_eq!(std::fs::read_dir(dir.join(folder_name(&info))).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_where_it_cant_leaves_nothing() {
        let dir = tmp("cant");
        let img = image(9_000);
        let info = BackupInfo::new(&mic("usb:sim.1"), &img, true, "2026-12-16 21:50");
        assert!(matches!(save(&dir.join("not-there"), &img, &info), Err(BackupError::Folder(_))));
        std::fs::write(dir.join("a-file"), b"x").unwrap();
        assert!(matches!(save(&dir.join("a-file"), &img, &info), Err(BackupError::Folder(_))));
        // An info that doesn't match the image is refused before writing.
        let mut wrong = info.clone();
        wrong.size += 1;
        assert!(matches!(save(&dir, &img, &wrong), Err(BackupError::Save(_))));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_or_strange_backups_are_refused() {
        let dir = tmp("damaged");
        let img = image(9_000);
        let info = BackupInfo::new(&mic("usb:sim.1"), &img, false, "2026-12-16 21:50");
        let saved = save(&dir, &img, &info).unwrap();
        let bad = |p: &Path| matches!(verify(p), Err(BackupError::BadBackup(_)));

        let mut changed = img.clone();
        changed[10] ^= 0xff;
        std::fs::write(saved.join(IMAGE_FILE), &changed).unwrap();
        assert!(bad(&saved));
        std::fs::write(saved.join(IMAGE_FILE), &img[..8_000]).unwrap();
        assert!(bad(&saved));
        std::fs::write(saved.join(IMAGE_FILE), &img).unwrap();
        assert!(verify(&saved).is_ok());

        std::fs::write(saved.join(SUM_FILE), "0000  firmware.bin\n").unwrap();
        assert!(bad(&saved));
        std::fs::write(saved.join(SUM_FILE), format!("{}  firmware.bin\n", info.sha256)).unwrap();

        let good_json = std::fs::read_to_string(saved.join(INFO_FILE)).unwrap();
        for broken in [
            "not json".to_string(),
            good_json.replace(FORMAT, "something-else"),
            good_json.replace("\"version\": 1", "\"version\": 2"),
            good_json.replace("\"model_code\": \"mic\"", "\"model_code\": \"toaster\""),
            good_json.replace(&info.sha256, "ABC"),
        ] {
            std::fs::write(saved.join(INFO_FILE), broken).unwrap();
            assert!(bad(&saved));
        }
        std::fs::write(saved.join(INFO_FILE), &good_json).unwrap();

        // A link in place of the image is refused, not followed.
        std::fs::remove_file(saved.join(IMAGE_FILE)).unwrap();
        std::os::unix::fs::symlink("/dev/zero", saved.join(IMAGE_FILE)).unwrap();
        assert!(bad(&saved));
        assert!(bad(&dir.join("nope")));
        assert!(bad(&saved.join(INFO_FILE)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Descriptors as Linux keeps them: device, then a configuration with
    /// an audio interface and, optionally, a DFU interface.
    fn descriptors(dfu_attrs: Option<u8>) -> Vec<u8> {
        let mut d = vec![18, 1, 0, 2, 0, 0, 0, 64, 0xae, 0x33, 1, 0, 0, 1, 1, 2, 3, 1];
        let mut cfg = vec![9, 2, 0, 0, 2, 1, 0, 0x80, 50];
        cfg.extend([9, 4, 0, 0, 0, 1, 1, 0, 0]);
        cfg.extend([7, 0x24, 1, 1, 0, 1, 0]); // a class-specific audio descriptor
        if let Some(a) = dfu_attrs {
            cfg.extend([9, 4, 1, 0, 0, 0xFE, 1, if a & 0x80 != 0 { 2 } else { 1 }, 0]);
            cfg.extend([9, 0x21, a, 0xe8, 0x03, 0x00, 0x10, 0x10, 0x01]);
        }
        let total = cfg.len() as u16;
        cfg[2..4].copy_from_slice(&total.to_le_bytes());
        d.extend(cfg);
        d
    }

    #[test]
    fn dfu_is_spotted_in_descriptors() {
        assert_eq!(dfu_caps(&descriptors(None)), None);
        assert_eq!(
            dfu_caps(&descriptors(Some(0b0011))),
            Some(DfuCaps { can_download: true, can_upload: true, transfer_size: 4096, interface: 1, dfu_mode: false, will_detach: false, detach_timeout_ms: 1000 })
        );
        assert_eq!(dfu_caps(&descriptors(Some(0b1010))).map(|c| (c.will_detach, c.can_upload)), Some((true, true)));
        assert_eq!(dfu_caps(&descriptors(Some(0x82))).map(|c| (c.dfu_mode, c.can_upload, c.can_download)), Some((true, true, false)));
        assert_eq!(dfu_caps(&descriptors(Some(0b0001))).map(|c| c.can_upload), Some(false));
        // The 0x21 after a non-DFU interface (a HID descriptor, say) doesn't count.
        let mut hid = descriptors(None);
        hid.extend([9, 0x21, 0xff, 0, 0, 0, 0, 0, 0]);
        assert_eq!(dfu_caps(&hid), None);
    }

    #[test]
    fn odd_descriptors_never_crash() {
        let mut x: u32 = 12345;
        for len in 0..300 {
            let bytes: Vec<u8> = (0..len)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    x as u8
                })
                .collect();
            let _ = dfu_caps(&bytes);
        }
        let mut cut = descriptors(Some(3));
        while !cut.is_empty() {
            let _ = dfu_caps(&cut);
            cut.pop();
        }
        assert_eq!(dfu_caps(&[0, 0, 0]), None);
    }

    #[test]
    fn readiness_reads_the_sys_folder_only() {
        let root = tmp("sys");
        let dev = root.join("1-4");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::write(dev.join("busnum"), "1\n").unwrap();
        std::fs::write(dev.join("devnum"), "14\n").unwrap();
        std::fs::write(dev.join("descriptors"), descriptors(Some(3))).unwrap();
        // Can switch into firmware mode and give it back: can be tried, and
        // the window says it switches.
        let r = readiness(&mic("usb:1.14"), &root);
        assert_eq!(r.state, "experimental");
        assert!(r.text.contains("switches it into its firmware mode for a moment"), "{}", r.text);
        assert!(r.report.contains("Beacn Mic, firmware 1.3.2.40") && r.report.contains("needs a switch"), "{}", r.report);
        // Says it can switch but can't give it back.
        std::fs::write(dev.join("descriptors"), descriptors(Some(1))).unwrap();
        assert!(readiness(&mic("usb:1.14"), &root).text.contains("says it can't give its firmware back"));
        // Already in firmware mode and can give it back: can be tried.
        std::fs::write(dev.join("descriptors"), descriptors(Some(0x82))).unwrap();
        let r = readiness(&mic("usb:1.14"), &root);
        assert_eq!(r.state, "experimental");
        assert!(r.text.contains("untested") && r.report.contains("can give firmware back: yes"), "{} {}", r.text, r.report);
        std::fs::write(dev.join("descriptors"), descriptors(Some(0x80))).unwrap();
        assert!(readiness(&mic("usb:1.14"), &root).text.contains("says it can't give its firmware back"));
        std::fs::write(dev.join("descriptors"), descriptors(None)).unwrap();
        let r = readiness(&mic("usb:1.14"), &root);
        assert!(r.state == "noread" && r.text.contains("doesn't offer a way") && r.report.contains("no firmware mode"), "{r:?}");
        assert!(readiness(&mic("usb:1.15"), &root).text.contains("couldn't look"));
        assert!(!r.report.contains(&root.display().to_string()) && !r.report.contains("SIM"));
        assert_eq!(readiness(&mic("demo:mic-1"), &root).state, "pretend");
        assert_eq!(readiness(&mic("usb:sim.2"), &root).state, "ready");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The whole path on the simulated bus: switch, read twice, come back,
    /// save, check, and the device got no setting packets from the backup.
    #[test]
    fn simulated_devices_back_up_and_nothing_is_sent_to_them() {
        let _turn = crate::usb_backend::tests::sim_turn();
        use crate::firmware_switch::{self as sw, Back, SimUsb};
        use beacn_lib::manager::DeviceType;
        use beacn_lib::sim::{self, Faults, SimSpec};
        sw::SimUsb::forget_all();
        let bus = sim::install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let t = Target { id: format!("usb:sim.{}", dev.address()), kind: DeviceKind::Mix, firmware: "1.1.4.7".into() };
        let expected = expected_size(&t);
        let out = sw::read_twice(&mut SimUsb, &spot_for(&t).unwrap(), &|| false, &mut |_| {});
        assert_eq!(out.back, Back::Normal);
        let (a, b) = out.reads.unwrap();
        let img = check_pair(a, b, expected).unwrap();
        assert!(img.starts_with(b"LANTERN SIMULATED FIRMWARE, NOT REAL."));
        assert_eq!(img, sim::simulated_firmware_image(DeviceType::BeacnMix, dev.firmware()));
        assert_eq!(dev.firmware_reads(), 2);
        assert!(dev.sent().is_empty(), "the backup sent packets to the device");
        let dir = tmp("simsave");
        let info = BackupInfo::new(&t, &img, true, &now_utc());
        let saved = save(&dir, &img, &info).unwrap();
        assert_eq!(verify_for(&saved, DeviceKind::Mix).unwrap().size, img.len());

        // Cut short: both reads match, the size the device said catches it.
        let back = bus.devices().into_iter().find(|d| d.is_plugged()).unwrap();
        back.set_faults(Faults { firmware_read_short: true, ..Faults::default() });
        let t = Target { id: format!("usb:sim.{}", back.address()), ..t };
        let expected = expected_size(&t);
        let out = sw::read_twice(&mut SimUsb, &spot_for(&t).unwrap(), &|| false, &mut |_| {});
        let (a, b) = out.reads.unwrap();
        assert_eq!(check_pair(a, b, expected), Err(BackupError::BadSize(img.len() / 3)));
        assert_eq!(out.back, Back::Normal);

        // Gone before it starts.
        let back = bus.devices().into_iter().find(|d| d.is_plugged()).unwrap();
        let t = Target { id: format!("usb:sim.{}", back.address()), ..t };
        back.unplug();
        assert_eq!(spot_for(&t), Err(BackupError::Unplugged));
        sim::uninstall();
        sw::SimUsb::forget_all();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_message_is_plain_and_has_no_path() {
        for e in [
            BackupError::Pretend,
            BackupError::NoRead(NoRead::NotShown),
            BackupError::NoRead(NoRead::SwitchRefused),
            BackupError::NoRead(NoRead::DidntSwitch),
            BackupError::Cancelled,
            BackupError::NoRead(NoRead::NoUpload),
            BackupError::NoRead(NoRead::NotReady),
            BackupError::NoRead(NoRead::CantLook),
            BackupError::Unplugged,
            BackupError::Busy,
            BackupError::NoPermission,
            BackupError::ReadFailed,
            BackupError::BadSize(3),
            BackupError::ReadsDiffer,
            BackupError::Folder("it isn't there".into()),
            BackupError::Save("the disk is full".into()),
            BackupError::BadBackup("x".into()),
        ] {
            let m = e.to_string();
            assert!(m.ends_with('.') && !m.contains('/'), "{m}");
        }
    }
}

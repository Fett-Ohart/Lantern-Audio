// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Firmware backup: read a device's firmware and save a copy where the
//! person picks. Read-only.
//!
//! The owner's plan (Dec 16 2026): Lantern reads the device's firmware and
//! saves it, with a checksum and a small info file, to a folder the person
//! picks. Putting firmware back (writing it to a device) is a separate
//! decision for the project owner, so this module has no way to write to a
//! device at all, and nothing here sends a packet to one.
//!
//! How a real Beacn device gives its firmware back isn't known yet. The one
//! place that would read it is [`read_from_real_device`], which today says
//! "not confirmed yet" and touches nothing. The read-only check on real gear
//! at the end decides what goes there. Until then backups work only with the
//! simulated devices (`LANTERN_SIM`), whose made-up images come from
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
    /// Real gear: how to read firmware back isn't confirmed yet.
    NotConfirmed,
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
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BackupError::Pretend => write!(f, "Pretend devices in demo mode have no firmware to back up. Plug in your Beacn gear to back up its firmware."),
            BackupError::NotConfirmed => write!(f, "Firmware backup for real Beacn gear isn't switched on yet. It waits for a read-only check on real gear, so nothing was read from your device."),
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
        }
    }
}

impl std::error::Error for BackupError {}

/// Something that can give a device's firmware image. Read-only by design:
/// there is no write counterpart.
pub trait FirmwareReader {
    fn read(&self, target: &Target) -> Result<Vec<u8>, BackupError>;
    /// How big the device says its firmware is, when it says. Two reads
    /// cut short at the same place would match each other, so this is what
    /// catches them.
    fn expected_size(&self, _target: &Target) -> Option<usize> {
        None
    }
}

/// The reader the app uses: simulated devices through `beacn_lib::sim`,
/// real ones through [`read_from_real_device`].
pub struct LiveReader;

impl FirmwareReader for LiveReader {
    fn read(&self, target: &Target) -> Result<Vec<u8>, BackupError> {
        match route(&target.id) {
            Route::Pretend => Err(BackupError::Pretend),
            Route::Unknown => Err(BackupError::Unplugged),
            Route::Simulated(address) => read_simulated(address),
            Route::Real { bus, address } => read_from_real_device(bus, address, target.kind),
        }
    }
    fn expected_size(&self, target: &Target) -> Option<usize> {
        match route(&target.id) {
            Route::Simulated(address) => beacn_lib::sim::current()?
                .devices()
                .into_iter()
                .find(|d| d.address() == address && d.is_plugged())
                .map(|d| d.firmware_size()),
            // Real gear: worked out at the real-gear check, from what the
            // device reports, before reads are turned on.
            _ => None,
        }
    }
}

/// ==================== REAL-GEAR CHECK ====================
///
/// The one place Lantern Audio would read firmware from real Beacn gear.
///
/// Today it reads nothing, sends nothing to the device and says the route
/// isn't confirmed yet. How a Beacn device gives its firmware back is still
/// unknown: the best guess is the standard USB firmware mode (DFU), whose
/// UPLOAD request reads firmware without changing it, but whether Beacn
/// gear has that, and whether getting there means switching the device into
/// a firmware mode (a step that changes the device and needs the project
/// owner's own yes), is what the read-only check on real gear at the end
/// decides. [`dfu_caps`] already shows what the device's descriptors say.
///
/// Rules for whatever goes here later: only requests that read; never a
/// download, erase, detach or vendor command that could change the device
/// unless the project owner has said yes to that exact step; and the guard
/// in beacn-lib stays in force for every other packet.
pub fn read_from_real_device(_bus: u32, _address: u8, _kind: DeviceKind) -> Result<Vec<u8>, BackupError> {
    Err(BackupError::NotConfirmed)
}

/// Read a simulated device's made-up image. Another part of the app may
/// hold the device for a moment after a setting change, so a busy device is
/// asked again for up to about three seconds.
fn read_simulated(address: u8) -> Result<Vec<u8>, BackupError> {
    use beacn_lib::UsbError as ErrorKind;
    for attempt in 0..12 {
        let bus = beacn_lib::sim::current().ok_or(BackupError::Unplugged)?;
        let dev = bus.devices().into_iter().find(|d| d.address() == address && d.is_plugged()).ok_or(BackupError::Unplugged)?;
        match dev.read_firmware_image() {
            Ok(image) => return Ok(image),
            Err(e) => match e.kind() {
                ErrorKind::Busy if attempt < 11 => std::thread::sleep(std::time::Duration::from_millis(250)),
                ErrorKind::Busy => return Err(BackupError::Busy),
                ErrorKind::PermissionDenied => return Err(BackupError::NoPermission),
                ErrorKind::Disconnected | ErrorKind::NotFound => return Err(BackupError::Unplugged),
                _ => return Err(BackupError::ReadFailed),
            },
        }
    }
    Err(BackupError::Busy)
}

/// Read the image twice and keep it only if both reads match and the size
/// makes sense, so a cut-short or garbled read is never saved as a backup.
pub fn read_checked(reader: &dyn FirmwareReader, target: &Target) -> Result<Vec<u8>, BackupError> {
    let expected = reader.expected_size(target);
    let first = reader.read(target)?;
    check_size(first.len())?;
    if expected.is_some_and(|n| n != first.len()) {
        return Err(BackupError::BadSize(first.len()));
    }
    let second = reader.read(target)?;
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
fn clean_version(v: &str) -> String {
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
    Ok(info)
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
                in_dfu = d[5] == 0xFE && d[6] == 0x01;
                if in_dfu && found.is_none() {
                    found = Some(DfuCaps::default());
                }
            }
            // DFU functional descriptor: attributes at 2, transfer size at 5..7.
            0x21 if in_dfu && len >= 7 => {
                let caps = DfuCaps { can_download: d[2] & 0x01 != 0, can_upload: d[2] & 0x02 != 0, transfer_size: u16::from_le_bytes([d[5], d[6]]) };
                found = Some(caps);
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
    /// "ready", "pretend", "waits" or "gone".
    pub state: &'static str,
    /// One or two plain sentences.
    pub text: String,
}

/// Can this device be backed up now? `sys_root` is where to look for real
/// devices' descriptors (`/sys/bus/usb/devices`).
pub fn readiness(target: &Target, sys_root: &Path) -> Readiness {
    match route(&target.id) {
        Route::Pretend => Readiness { state: "pretend", text: BackupError::Pretend.to_string() },
        Route::Unknown => Readiness { state: "gone", text: BackupError::Unplugged.to_string() },
        Route::Simulated(_) => Readiness {
            state: "ready",
            text: "This is a simulated device, so a backup saves a made-up test image, clearly marked as not real.".into(),
        },
        Route::Real { bus, address } => {
            let seen = match read_descriptors(sys_root, bus, address).map(|d| dfu_caps(&d)) {
                Some(Some(c)) if c.can_upload => "Your device shows the standard firmware mode and says it can give its firmware back, which is a good sign.",
                Some(Some(_)) => "Your device shows the standard firmware mode, but doesn't say it can give its firmware back.",
                Some(None) => "Your device doesn't show the standard firmware mode, so it may use a way of its own.",
                None => "Lantern Audio couldn't look at your device's USB details.",
            };
            Readiness { state: "waits", text: format!("Backing up real gear waits for a read-only check at the end, so nothing is read from your device yet. {seen}") }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-fw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn mic(id: &str) -> Target {
        Target { id: id.into(), kind: DeviceKind::Mic, firmware: "1.3.2.40".into() }
    }

    /// A reader that hands out given images in turn.
    struct Fixed(Vec<Result<Vec<u8>, BackupError>>, Cell<usize>);
    impl FirmwareReader for Fixed {
        fn read(&self, _: &Target) -> Result<Vec<u8>, BackupError> {
            let n = self.1.get();
            self.1.set(n + 1);
            self.0[n.min(self.0.len() - 1)].clone()
        }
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
    fn real_gear_reads_nothing_until_the_gear_check() {
        assert_eq!(read_from_real_device(1, 4, DeviceKind::Mic), Err(BackupError::NotConfirmed));
        assert_eq!(LiveReader.read(&mic("usb:1.4")), Err(BackupError::NotConfirmed));
        assert_eq!(LiveReader.read(&mic("demo:mic-1")), Err(BackupError::Pretend));
    }

    #[test]
    fn two_matching_reads_are_kept_and_anything_odd_is_refused() {
        let good = image(70_000);
        let r = Fixed(vec![Ok(good.clone()), Ok(good.clone())], Cell::new(0));
        assert_eq!(read_checked(&r, &mic("x")).unwrap(), good);
        let mut other = good.clone();
        other[500] ^= 1;
        let r = Fixed(vec![Ok(good.clone()), Ok(other)], Cell::new(0));
        assert_eq!(read_checked(&r, &mic("x")), Err(BackupError::ReadsDiffer));
        let r = Fixed(vec![Ok(image(100))], Cell::new(0));
        assert_eq!(read_checked(&r, &mic("x")), Err(BackupError::BadSize(100)));
        let r = Fixed(vec![Ok(vec![0; MAX_IMAGE + 1])], Cell::new(0));
        assert_eq!(read_checked(&r, &mic("x")), Err(BackupError::BadSize(MAX_IMAGE + 1)));
        let r = Fixed(vec![Ok(good), Err(BackupError::Unplugged)], Cell::new(0));
        assert_eq!(read_checked(&r, &mic("x")), Err(BackupError::Unplugged));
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
            cfg.extend([9, 4, 1, 0, 0, 0xFE, 1, 1, 0]);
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
        assert_eq!(dfu_caps(&descriptors(Some(0b0011))), Some(DfuCaps { can_download: true, can_upload: true, transfer_size: 4096 }));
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
        let r = readiness(&mic("usb:1.14"), &root);
        assert_eq!(r.state, "waits");
        assert!(r.text.contains("good sign"), "{}", r.text);
        std::fs::write(dev.join("descriptors"), descriptors(None)).unwrap();
        assert!(readiness(&mic("usb:1.14"), &root).text.contains("way of its own"));
        assert!(readiness(&mic("usb:1.15"), &root).text.contains("couldn't look"));
        assert_eq!(readiness(&mic("demo:mic-1"), &root).state, "pretend");
        assert_eq!(readiness(&mic("usb:sim.2"), &root).state, "ready");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The whole path on the simulated bus: plug, read twice, save, check,
    /// and the device got no packets from the backup.
    #[test]
    fn simulated_devices_back_up_and_nothing_is_sent_to_them() {
        let _turn = crate::usb_backend::tests::sim_turn();
        use beacn_lib::manager::DeviceType;
        use beacn_lib::sim::{self, Faults, SimSpec};
        let bus = sim::install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let t = Target { id: format!("usb:sim.{}", dev.address()), kind: DeviceKind::Mix, firmware: "1.1.4.7".into() };
        let img = read_checked(&LiveReader, &t).unwrap();
        assert!(img.starts_with(b"LANTERN SIMULATED FIRMWARE, NOT REAL."));
        assert_eq!(img, sim::simulated_firmware_image(DeviceType::BeacnMix, dev.firmware()));
        assert_eq!(dev.firmware_reads(), 2);
        assert!(dev.sent().is_empty(), "the backup sent packets to the device");
        let dir = tmp("simsave");
        let info = BackupInfo::new(&t, &img, true, &now_utc());
        let saved = save(&dir, &img, &info).unwrap();
        assert_eq!(verify_for(&saved, DeviceKind::Mix).unwrap().size, img.len());

        for (faults, want) in [
            (Faults { firmware_read_fails: true, ..Faults::default() }, BackupError::ReadFailed),
            (Faults { firmware_read_short: true, ..Faults::default() }, BackupError::BadSize(img.len() / 3)),
            (Faults { firmware_read_flaky: true, ..Faults::default() }, BackupError::ReadsDiffer),
            (Faults { no_permission: true, ..Faults::default() }, BackupError::NoPermission),
        ] {
            dev.set_faults(faults);
            assert_eq!(read_checked(&LiveReader, &t), Err(want));
        }
        dev.set_faults(Faults::default());
        dev.unplug();
        assert_eq!(read_checked(&LiveReader, &t), Err(BackupError::Unplugged));
        sim::uninstall();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_message_is_plain_and_has_no_path() {
        for e in [
            BackupError::Pretend,
            BackupError::NotConfirmed,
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

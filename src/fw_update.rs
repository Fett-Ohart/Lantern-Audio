// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The firmware updater's steps, behind the Devices page's Update button.
//!
//! Beacn publishes firmware only inside its own apps. Its Mac app runs on
//! Linux in Darling (an open-source layer that runs Mac programs, which we
//! extend with USB support), so the updater works like this, all hidden:
//!
//! 1. Make a private work folder in the person's cache (deleted at the end,
//!    and any leftovers from an earlier run are cleared first).
//! 2. The person's settings were saved by the window before it asked for the
//!    update, and are put back after it (`DeviceHub::save_before_update`).
//!    There's no copy of the old firmware: Beacn's devices have no known way
//!    to give it. See [`BeforeUpdate`].
//! 3. Download the update helper (our Darling kit) and check it against the
//!    fingerprint built into Lantern Audio.
//! 4. Download Beacn's Mac installer from Beacn's public download address,
//!    check it's the installer it should be, and copy only the app out of it.
//! 5. Start the app in the helper on a screen nobody sees, have it update
//!    the device, and follow along (see [`Driver`]).
//! 6. Watch for the device to come back and check its firmware version
//!    with Lantern's own code.
//! 7. Delete everything that was downloaded. After a failed update one
//!    file is kept first: Darling's log, with serial numbers and names left
//!    out (see [`keep_log`]), so a bug report can say what happened.
//!
//! Once Beacn's app starts writing to the device ([`Step::Update`]) nothing
//! may cut it off: Stop is refused, the device dropping off the bus for a
//! moment doesn't count as unplugged, an error doesn't stop the app (the
//! session waits for it to finish by itself), and no message says that
//! nothing was changed. The computer is kept from going to sleep for the
//! whole update ([`crate::fw_awake`]).
//!
//! No step needs admin rights, opens a window, or asks anything. Downloads
//! go only to fixed https addresses built into the app. Nothing here takes
//! Beacn's app apart; it only runs it.
//!
//! In the self-test the downloads come from pretend files the test builds
//! and a pretend helper stands in for Darling, so nothing touches the
//! network or a device.

use crate::device_api::DeviceKind;
use crate::fw_unpack::{self, Limits, UnpackError};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read};
use crate::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Set while an update is talking to a device. Lantern's own USB code
/// leaves devices alone meanwhile, so the two never fight over one.
pub static UPDATING: AtomicBool = AtomicBool::new(false);

/// An update of an earlier start of Lantern (which crashed, or was ended by
/// force) is still running by itself.
static LEFT_RUNNING: AtomicBool = AtomicBool::new(false);

/// True while an update has a device. See [`UPDATING`].
pub fn updating() -> bool {
    UPDATING.load(Ordering::SeqCst) || left_running()
}

pub fn left_running() -> bool {
    LEFT_RUNNING.load(Ordering::SeqCst)
}

/// Call before anything opens a device. Beacn's app goes on when Lantern
/// ends, and it may be writing firmware: devices are left alone until it's
/// over.
pub fn look_for_left_running() {
    let prefix = cache_dir().join("lantern-audio/firmware-update/darling-prefix");
    if !prefix.exists() || crate::fw_darling::session_processes(&prefix).is_empty() {
        sweep(&cache_dir());
        return;
    }
    log::warn!("a firmware update from before is still running, so devices are left alone");
    LEFT_RUNNING.store(true, Ordering::SeqCst);
    let _ = std::thread::Builder::new().name("lantern-old-update".into()).spawn(move || {
        while !crate::fw_darling::session_processes(&prefix).is_empty() {
            std::thread::sleep(Duration::from_secs(2));
        }
        log::info!("the firmware update from before has ended");
        sweep(&cache_dir());
        LEFT_RUNNING.store(false, Ordering::SeqCst);
    });
}

/// Delete what an update left behind that never got to clean up, because
/// Lantern or the computer was stopped in the middle. It's put aside first, so
/// a new update can start meanwhile.
fn sweep(cache: &Path) {
    let old = cache.join("lantern-audio/old-firmware-update");
    let gone = |p: &Path| match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(p),
        Ok(_) => fs::remove_file(p),
        Err(_) => Ok(()),
    };
    let work = cache.join("lantern-audio/firmware-update");
    if fs::symlink_metadata(&old).is_err() && fs::symlink_metadata(&work).is_err() {
        return;
    }
    if let Err(e) = gone(&old).and_then(|_| if fs::symlink_metadata(&work).is_ok() { fs::rename(&work, &old) } else { Ok(()) }) {
        log::warn!("couldn't clear what an old update left behind: {e}");
        return;
    }
    let clear = move || match gone(&old) {
        Ok(()) => log::info!("cleared what an old update left behind"),
        Err(e) => log::warn!("couldn't clear what an old update left behind: {e}"),
    };
    if cfg!(test) {
        clear();
    } else {
        let _ = std::thread::Builder::new().name("lantern-old-update".into()).spawn(clear);
    }
}

/// For the window's stop signals: 1 while firmware may be being written.
static WRITING: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
pub extern "C" fn lantern_firmware_writing() -> bool {
    WRITING.load(Ordering::SeqCst)
}

/// The steps, in order, each with the words the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Ready,
    Backup,
    Helper,
    Download,
    Unpack,
    Start,
    Update,
    Check,
    Clean,
}

impl Step {
    pub const ALL: [Step; 9] = [Step::Ready, Step::Backup, Step::Helper, Step::Download, Step::Unpack, Step::Start, Step::Update, Step::Check, Step::Clean];

    pub fn key(self) -> &'static str {
        match self {
            Step::Ready => "ready",
            Step::Backup => "backup",
            Step::Helper => "helper",
            Step::Download => "download",
            Step::Unpack => "unpack",
            Step::Start => "start",
            Step::Update => "update",
            Step::Check => "check",
            Step::Clean => "clean",
        }
    }

    /// What the window says during this step. `device` is "Mic", "Studio"
    /// and so on.
    pub fn text(self, device: &str) -> String {
        match self {
            Step::Ready => "Getting ready…".into(),
            Step::Backup => format!("Saving a copy of your {device}'s current firmware…"),
            Step::Helper => "Downloading the update helper…".into(),
            Step::Download => "Downloading the update from Beacn…".into(),
            Step::Unpack => "Unpacking the update…".into(),
            Step::Start => "Starting the update…".into(),
            Step::Update => format!("Updating your {device}. Keep it plugged in and don't close Lantern Audio."),
            Step::Check => format!("Checking your {device}'s new firmware…"),
            Step::Clean => "Cleaning up…".into(),
        }
    }

    /// Share of the whole bar each step takes (adds up to 1).
    fn weight(self) -> f64 {
        match self {
            Step::Ready => 0.01,
            Step::Backup => 0.05,
            Step::Helper => 0.12,
            Step::Download => 0.30,
            Step::Unpack => 0.05,
            Step::Start => 0.05,
            Step::Update => 0.35,
            Step::Check => 0.05,
            Step::Clean => 0.02,
        }
    }

    /// Where the bar starts for this step.
    pub fn start(self) -> f64 {
        Step::ALL.iter().take_while(|s| **s != self).map(|s| s.weight()).sum()
    }

    /// Overall progress for a share `p` (0 to 1) of this step.
    pub fn overall(self, p: f64) -> f64 {
        (self.start() + self.weight() * p.clamp(0.0, 1.0)).min(1.0)
    }

    /// Stopping is allowed until the device itself is being updated.
    pub fn can_cancel(self) -> bool {
        matches!(self, Step::Ready | Step::Backup | Step::Helper | Step::Download | Step::Unpack | Step::Start)
    }
}

/// Why an update didn't finish, each with plain words for the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// The helper kit isn't published yet.
    HelperNotReady,
    NoInternet,
    /// The server answered with an error or the download broke off.
    Download(String),
    /// A download wasn't the file it should be.
    NotExpected(String),
    NoSpace,
    /// The backup couldn't be saved, so nothing was changed.
    Backup(String),
    /// The helper or Beacn's app didn't start or stopped on its own.
    Helper(String),
    /// Beacn's app didn't find the device.
    DeviceNotFound,
    /// The device didn't come back after the update.
    NotBack,
    /// The device came back with the same firmware as before.
    Unchanged(String),
    Io(String),
    /// A firmware backup or restore is using a device right now.
    Busy,
    /// The device was unplugged before Beacn's app reached it.
    Unplugged,
    /// Not a device this updater knows (it only takes the four Beacn models).
    WrongModel,
    /// This Linux is older than our Darling helper needs (see MIN_SYSTEM).
    TooOld,
    /// Two of the same model are plugged in.
    TwoAtOnce,
    /// The file the person gave isn't Beacn's Mac installer.
    WrongFile(String),
    /// The device didn't show up again after its firmware was saved.
    BackupNotBack,
    /// Something went wrong after Beacn's app had started writing.
    Interrupted(String),
    /// Beacn's app showed something Lantern doesn't know, before anything
    /// was written.
    Changed,
    /// The same, while the PC was so busy that this may be why.
    BusyPc,
    /// Other Beacn devices are plugged in too.
    OthersIn,
    /// Beacn's app offered firmware to a device that isn't known to have an
    /// older one, so Lantern didn't press Continue.
    NotNewer,
}

impl Fail {
    /// Plain words for the window. `device` is "Mic", "Studio" and so on.
    pub fn message(&self, device: &str) -> String {
        match self {
            Fail::HelperNotReady => "Updates aren't ready in this version of Lantern Audio yet. Nothing was changed.".into(),
            Fail::NoInternet => "Lantern Audio couldn't reach the internet. Check your connection and try again. Nothing was changed.".into(),
            Fail::Download(_) => "The download didn't finish. Try again in a few minutes. Nothing was changed.".into(),
            Fail::NotExpected(_) => "A download wasn't what Lantern Audio expected, so it stopped. Nothing was changed.".into(),
            Fail::NoSpace => "There isn't enough free disk space for the update (about 1 GB is needed for a moment). Nothing was changed.".into(),
            Fail::Backup(_) => format!("Lantern Audio couldn't save a copy of your {device}'s firmware, so it didn't update it. Nothing was changed."),
            Fail::Helper(_) => "The updater stopped before it reached your device. Nothing was changed. Try again, and if it keeps happening, send a bug report.".into(),
            Fail::DeviceNotFound => format!("The updater couldn't find your {device}. Unplug it, plug it back in, then try again. Nothing was changed."),
            Fail::NotBack => format!("Your {device} hasn't come back after the update. Leave it plugged in for a minute. If it still doesn't show up, unplug it and plug it back in."),
            Fail::Unchanged(v) => format!("The update didn't take: your {device} still has firmware {v}."),
            Fail::Io(_) => "Lantern Audio couldn't write the update files. Nothing was changed.".into(),
            Fail::WrongFile(_) => format!("{WRONG_FILE} Nothing was changed."),
            Fail::TwoAtOnce => format!("You have two of the {device} plugged in. Unplug the one you don't want to update, then try again. Nothing was changed."),
            Fail::Busy => "Another firmware job is running. Wait for it to finish, then try again. Nothing was changed.".into(),
            Fail::Changed => format!("Lantern Audio stopped, because it can't go on safely: Beacn's app didn't show what it expected. Maybe Beacn has changed its update. Nothing was changed on your {device}."),
            Fail::BusyPc => format!("Your PC was very busy, so Beacn's app didn't show what Lantern Audio expected in time, and Lantern Audio stopped to be safe. Nothing was changed on your {device}. Close other programs, then start the update again."),
            Fail::OthersIn => format!("Unplug your other Beacn gear first, so that only your {device} is plugged in. Beacn's app changes the settings of everything it finds. Then try again. Nothing was changed."),
            Fail::NotNewer => format!("Beacn's app offers firmware for your {device}, but Lantern Audio knows of none newer than what's on it. It could be the same one again, so Lantern Audio didn't press Continue. Nothing was changed on your {device}."),
            Fail::Unplugged => format!("Your {device} was unplugged, so the update stopped. Nothing was changed. Plug it back in and try again."),
            Fail::WrongModel => "Lantern Audio can't update this device, so it didn't start. Nothing was changed.".into(),
            Fail::TooOld => "Firmware updates need a newer version of Linux, from 2024 or later, such as Linux Mint 22 or Ubuntu 24.04. Nothing was changed.".into(),
            Fail::BackupNotBack => format!("Your {device} didn't show up again after its firmware was saved. Unplug it, wait a few seconds and plug it back in, then try again. Its firmware wasn't changed."),
            Fail::Interrupted(_) => format!("Something went wrong while your {device} was being updated. Keep it plugged in and leave Lantern Audio open for a few minutes. If your {device} doesn't show up again, unplug it, wait a few seconds and plug it back in. If it still doesn't work, send a bug report."),
        }
    }

    /// Short words for the log and bug reports (no paths or names).
    pub fn detail(&self) -> String {
        format!("{self:?}")
    }



    pub(crate) fn from_unpack(e: UnpackError) -> Option<Fail> {
        match e {
            UnpackError::Cancelled => None,
            UnpackError::Io(s) if s.contains("No space left") => Some(Fail::NoSpace),
            UnpackError::Io(s) => Some(Fail::Io(s)),
            UnpackError::TooBig => Some(Fail::NotExpected("too big".into())),
            UnpackError::Missing(s) | UnpackError::NotExpected(s) => Some(Fail::NotExpected(s)),
        }
    }

    pub(crate) fn from_io(e: &io::Error) -> Fail {
        if e.raw_os_error() == Some(28) { Fail::NoSpace } else { Fail::Io(e.to_string()) }
    }
}

/// How an update ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Updated; the firmware Lantern read afterwards.
    Updated(String),
    /// Beacn's app had nothing newer to offer.
    UpToDate,
    /// The person pressed the buttons on a device that wasn't known to need
    /// an update, and it has the same firmware as before.
    Same(String),
    Cancelled,
    Failed(Fail),
}

impl Outcome {
    pub fn key(&self) -> &'static str {
        match self {
            Outcome::Updated(_) => "updated",
            Outcome::UpToDate | Outcome::Same(_) => "uptodate",
            Outcome::Cancelled => "cancelled",
            // Nothing went wrong then, so it isn't shown as a failure.
            Outcome::Failed(Fail::NotNewer) => "notnewer",
            Outcome::Failed(_) => "failed",
        }
    }

    pub fn message(&self, device: &str) -> String {
        match self {
            Outcome::Updated(v) => format!("Done. Your {device} now has firmware {v}."),
            Outcome::UpToDate => format!("Your {device} already has the newest firmware."),
            Outcome::Same(v) => format!("Your {device} has firmware {v}, the same as before."),
            Outcome::Cancelled => "Stopped. Nothing was changed.".into(),
            Outcome::Failed(f) => f.message(device),
        }
    }
}

/// Said when a file dropped in the box isn't the installer.
pub const WRONG_FILE: &str = "That file isn't Beacn's Mac installer. Its name ends in .pkg, and it's on Beacn's download page.";

/// The device being updated.
#[derive(Clone, Debug)]
pub struct Target {
    /// (Only the tests look at it since the update has no firmware copy.)
    #[cfg_attr(not(test), allow(dead_code))]
    pub device_id: String,
    pub kind: DeviceKind,
    pub serial: String,
    pub firmware: String,
}

/// Something to download, with what it must look like.
#[derive(Clone, Debug)]
pub struct Download {
    pub url: &'static str,
    /// Size limits in bytes.
    pub min_size: u64,
    pub max_size: u64,
    /// When set, the download must match this sha256 exactly (our own
    /// helper kit, and Beacn's installer: its address names one version).
    pub sha256: Option<&'static str>,
}

/// Hosts downloads may come from (redirects included are checked by curl's
/// https-only rule; these are where a download may start).
pub const ALLOWED_HOSTS: [&str; 2] = ["beacn-mac-app-public-download.s3.us-west-1.amazonaws.com", "github.com"];

/// Beacn's Mac installer, from Beacn's public downloads page. Its address
/// names one version, so it is also pinned to that file's exact
/// fingerprint (read from Beacn's own address on Dec 24 2026: 253,132,151
/// bytes, last changed there Dec 8 2026). Apple's signature inside the
/// file isn't checked; the fingerprint is the stronger test here, since
/// any change at all is refused. If Beacn changes the file, the update
/// stops before Beacn's app runs and says the download wasn't what
/// Lantern Audio expected; a new Lantern version then names the new file.
pub const BEACN_MAC_INSTALLER: Download = Download {
    url: "https://beacn-mac-app-public-download.s3.us-west-1.amazonaws.com/BEACN+Installer+1.4.5.6.pkg",
    min_size: 50 << 20,
    max_size: 1 << 30,
    sha256: Some("708f1c30029ad23a5869e75c2fbd787cf29c6cb1373f4b2b766a5f8a0fdb4cdf"),
};

/// Our helper kit: Darling and a hidden screen, with their licences and
/// where the source is beside it on that release page.
/// The installer, downloaded or given by the person, has to match
/// `BEACN_MAC_INSTALLER`'s fingerprint, because it is run as this user.
/// One whole update on a real Beacn Mix came before this was set
/// (December 26, 2026).
pub const HELPER_KIT: Option<Download> = Some(Download {
    url: "https://github.com/Fett-Ohart/Lantern-Audio/releases/download/helper-1/lantern-helper-1.cpio.gz",
    min_size: 100 << 20,
    max_size: 200 << 20,
    sha256: Some("36354cabff4299da86dd2bdce96a8663c47ae8bf6b8c30684ec7366cb3f545f6"),
});

/// Fetches a download into a file.
pub trait Fetcher: Send {
    fn fetch(&self, what: &Download, to: &Path, progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<(), Option<Fail>>;
}

/// The host part of an https address, or None for anything else.
pub fn https_host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty() || host.contains(['@', ':', '\\']) {
        return None;
    }
    Some(host)
}

/// Downloads with the system's curl (on every desktop Linux, SteamOS
/// included): https only, also after redirects, with a size cap.
pub struct CurlFetcher;

impl Fetcher for CurlFetcher {
    fn fetch(&self, what: &Download, to: &Path, progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<(), Option<Fail>> {
        let host = https_host(what.url).ok_or_else(|| Some(Fail::NotExpected("address isn't https".into())))?;
        if !ALLOWED_HOSTS.contains(&host) {
            return Err(Some(Fail::NotExpected("address isn't one Lantern Audio uses".into())));
        }
        let mut child = Command::new("curl")
            .args(["--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "--fail", "--location", "--max-redirs", "5"])
            .args(["--connect-timeout", "20", "--speed-limit", "1024", "--speed-time", "60", "--retry", "2"])
            .args(["--max-filesize", &what.max_size.to_string(), "--progress-bar", "--output"])
            .arg(to)
            .arg("--")
            .arg(what.url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Some(Fail::Download(format!("couldn't start curl: {e}"))))?;
        // curl's progress bar ends each update with "NN.N%".
        let mut err = child.stderr.take().expect("piped");
        let share = Arc::new(std::sync::Mutex::new(0.0f64));
        let share2 = share.clone();
        let reader = std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let mut line = String::new();
            while let Ok(n) = err.read(&mut buf) {
                if n == 0 {
                    break;
                }
                for &b in &buf[..n] {
                    if b == b'\r' || b == b'\n' {
                        if let Some(p) = percent_at_end(&line) {
                            *share2.lock().unwrap() = p / 100.0;
                        }
                        line.clear();
                    } else if line.len() < 400 {
                        line.push(b as char);
                    }
                }
            }
            line
        });
        let status = loop {
            if cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(None);
            }
            if let Some(st) = child.try_wait().map_err(|e| Some(Fail::Download(e.to_string())))? {
                break st;
            }
            progress(*share.lock().unwrap());
            std::thread::sleep(Duration::from_millis(200));
        };
        let _ = reader.join();
        match status.code() {
            Some(0) => {}
            Some(6 | 7 | 28 | 35) => return Err(Some(Fail::NoInternet)),
            Some(23) => return Err(Some(Fail::NoSpace)),
            Some(63) => return Err(Some(Fail::NotExpected("too big".into()))),
            other => return Err(Some(Fail::Download(format!("curl ended with {other:?}")))),
        }
        progress(1.0);
        check_download(what, to)
    }
}

fn percent_at_end(line: &str) -> Option<f64> {
    let t = line.trim_end();
    let t = t.strip_suffix('%')?;
    let start = t.rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map(|i| i + 1).unwrap_or(0);
    t[start..].parse().ok()
}

/// Size and fingerprint checks after a download.
pub fn check_download(what: &Download, file: &Path) -> Result<(), Option<Fail>> {
    let len = fs::metadata(file).map_err(|e| Some(Fail::from_io(&e)))?.len();
    if len < what.min_size || len > what.max_size {
        return Err(Some(Fail::NotExpected(format!("download is {len} bytes"))));
    }
    if let Some(want) = what.sha256 {
        if sha256_file(file).map_err(|e| Some(Fail::from_io(&e)))? != want {
            return Err(Some(Fail::NotExpected("fingerprint doesn't match".into())));
        }
    }
    Ok(())
}

pub fn sha256_file(file: &Path) -> io::Result<String> {
    let mut f = fs::File::open(file)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

// ---- An installer the person downloaded themselves ---------------------

/// Beacn's installer as a file the person gave Lantern (the backup way, for
/// when Lantern doesn't download it). It's used just as a download would be:
/// copied into the update's own folder, checked the same way, and the copy
/// removed after. The person's file is removed only once the update is over
/// and went well, and only if it's still the very file that was used.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnInstaller {
    path: PathBuf,
    /// Size, inode, device and change time, to know it again.
    mark: (u64, u64, u64, i64),
}

impl OwnInstaller {
    /// Look at a file before anything starts. Only its kind and size are
    /// checked here; the update checks what's in it when it unpacks it.
    pub fn check(path: &Path, like: &Download) -> Result<OwnInstaller, Fail> {
        let wrong = |why: &str| Fail::WrongFile(why.into());
        let meta = fs::symlink_metadata(path).map_err(|_| wrong("can't be read"))?;
        if !meta.is_file() {
            return Err(wrong("not an ordinary file"));
        }
        if meta.len() < like.min_size || meta.len() > like.max_size {
            return Err(wrong("size out of range"));
        }
        let mut f = fs::File::open(path).map_err(|_| wrong("can't be opened"))?;
        fw_unpack::read_xar(&mut f).map_err(|e| Fail::WrongFile(e.to_string()))?;
        Ok(OwnInstaller { path: path.to_path_buf(), mark: mark(&meta) })
    }

    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn unchanged(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok_and(|m| m.is_file() && mark(&m) == self.mark)
    }

    /// Copy it into the work folder, and check the copy's fingerprint just
    /// as a download's is (`want`): the person's own file must be the very
    /// installer Lantern Audio knows before Beacn's app ever runs from it.
    fn copy_to(&self, to: &Path, want: Option<&str>, progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<(), Option<Fail>> {
        if !self.unchanged() {
            return Err(Some(Fail::WrongFile("changed or gone since it was picked".into())));
        }
        let io = |e: io::Error| Some(Fail::from_io(&e));
        let mut from = fs::File::open(&self.path).map_err(|_| Some(Fail::WrongFile("can't be opened".into())))?;
        let mut out = fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(io)?;
        let (mut buf, mut done) = (vec![0u8; 1 << 20], 0u64);
        loop {
            if cancelled() {
                return Err(None);
            }
            let n = from.read(&mut buf).map_err(io)?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > self.mark.0 {
                return Err(Some(Fail::WrongFile("grew while it was read".into())));
            }
            io::Write::write_all(&mut out, &buf[..n]).map_err(io)?;
            progress(done as f64 / self.mark.0.max(1) as f64);
        }
        if done != self.mark.0 {
            return Err(Some(Fail::WrongFile("cut short while it was read".into())));
        }
        drop(out);
        // (The copy is what's used, so the copy is what's checked.)
        if let Some(want) = want
            && sha256_file(to).map_err(io)? != want
        {
            return Err(Some(Fail::WrongFile("not the installer Lantern Audio knows (fingerprint)".into())));
        }
        Ok(())
    }

    /// Done with it: remove the person's file, as the box said it would.
    fn remove(&self) {
        if self.unchanged()
            && let Err(e) = fs::remove_file(&self.path)
        {
            log::warn!("couldn't remove the installer after the update: {e}");
        }
    }
}

fn mark(m: &fs::Metadata) -> (u64, u64, u64, i64) {
    use crate::unix::fs::MetadataExt;
    (m.len(), m.ino(), m.dev(), m.mtime())
}

/// Hands out pretend downloads from memory (self-test and tests).
pub struct PretendFetcher {
    pub files: Vec<(&'static str, Vec<u8>)>,
    /// Pretend the network is down.
    pub offline: bool,
}

impl Fetcher for PretendFetcher {
    fn fetch(&self, what: &Download, to: &Path, progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<(), Option<Fail>> {
        if self.offline {
            return Err(Some(Fail::NoInternet));
        }
        let data = &self.files.iter().find(|(u, _)| *u == what.url).ok_or_else(|| Some(Fail::Download("404".into())))?.1;
        let mut f = fs::File::create(to).map_err(|e| Some(Fail::from_io(&e)))?;
        for (i, chunk) in data.chunks(data.len().div_ceil(10).max(1)).enumerate() {
            if cancelled() {
                return Err(None);
            }
            io::Write::write_all(&mut f, chunk).map_err(|e| Some(Fail::from_io(&e)))?;
            progress((i + 1) as f64 / 10.0);
        }
        drop(f);
        check_download(what, to)
    }
}

/// What the driver works with.
pub struct DriverEnv<'a> {
    pub work: &'a Path,
    /// The unpacked helper kit.
    pub kit: &'a Path,
    /// Beacn's app (`BEACN.app`), unpacked.
    pub app: &'a Path,
    pub target: &'a Target,
    /// Lantern's own view of the devices plugged in. Once writing has
    /// begun it always says the device is there (see [`Step::Update`]).
    pub seen: &'a dyn SeenAfter,
    /// Set the moment the driver says [`Step::Update`]. A Darling session
    /// started with it waits for Beacn's app to finish instead of stopping
    /// it.
    pub writing: Arc<AtomicBool>,
}

/// How the driver's part ended.
#[derive(Debug, PartialEq)]
pub enum DriverEnd {
    /// Beacn's app said it finished updating.
    Updated,
    /// Beacn's app had nothing newer.
    UpToDate,
    /// It said the update failed, and the person left it at that.
    Stopped,
}

/// What Beacn's app says went wrong while it was updating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It failed, and the device has to be plugged in again.
    Failed,
    /// It can try again.
    Ready,
    /// It could, but the device isn't in, or not alone.
    Plug,
}

impl Trouble {
    pub fn key(self) -> &'static str {
        match self {
            Trouble::Failed => "failed",
            Trouble::Ready => "ready",
            Trouble::Plug => "plug",
        }
    }
}

/// What a driver tells the window as it goes.
pub trait Progress {
    fn step(&self, step: Step);
    /// Share of the current step done, or None while there's no telling.
    fn progress(&self, share: Option<f64>);
    fn cancelled(&self) -> bool;
    /// After a failed update: where Darling's log was kept.
    fn kept_log(&self, _at: &Path) {}
    /// Where the backup made first was saved.
    fn backed_up(&self, _at: &Path) {}
    /// Whether the person wants to look at Beacn's app right now.
    fn wants_look(&self) -> bool {
        false
    }
    /// Lantern opened (true) or closed that window by itself.
    fn showing(&self, _on: bool) {}
    /// By hand: time to ask whether Beacn's app says that it's done, and
    /// whether the person said so.
    fn asks_done(&self) {}
    fn says_done(&self) -> bool {
        false
    }
    /// Beacn's app says the update failed, or None again once it goes on.
    /// Either way, questions and answers from before don't count any more.
    fn trouble(&self, _what: Option<Trouble>) {}
    /// After it failed, the person wants to stop there.
    fn says_stop(&self) -> bool {
        false
    }
    /// The person wants it to try again. True once for each time they say so.
    fn says_again(&self) -> bool {
        false
    }
    /// The hidden screen (a PNG) when Lantern had to stop.
    fn last_picture(&self, _png: &[u8]) {}
}

/// Runs Beacn's app in the helper and has it update the device.
pub trait Driver: Send {
    fn run(&mut self, env: &DriverEnv, ui: &dyn Progress) -> Result<DriverEnd, Option<Fail>>;
}

/// Stands in for the helper in the self-test: pretends to start, to update
/// with a moving bar, and to have the device come back with `new_firmware`.
/// It never touches a device.
pub struct PretendDriver {
    pub new_firmware: Option<String>,
    pub fail: Option<Fail>,
    /// Beacn's app says "failed" first and offers to try again.
    pub trouble: bool,
    pub seen: Arc<std::sync::Mutex<Option<(String, String)>>>,
    pub step_time: Duration,
}

impl Driver for PretendDriver {
    fn run(&mut self, env: &DriverEnv, ui: &dyn Progress) -> Result<DriverEnd, Option<Fail>> {
        fw_unpack::check_beacn_app(env.app).map_err(Fail::from_unpack)?;
        ui.step(Step::Start);
        for i in 0..5 {
            if ui.cancelled() {
                return Err(None);
            }
            if !env.seen.present(&env.target.serial) {
                return Err(Some(Fail::Unplugged));
            }
            ui.progress(Some(i as f64 / 5.0));
            std::thread::sleep(self.step_time);
        }
        if self.trouble {
            // Beacn's app says it failed; then it's tried again, or not.
            ui.step(Step::Update);
            ui.trouble(Some(Trouble::Failed));
            std::thread::sleep(self.step_time * 5);
            ui.trouble(Some(Trouble::Ready));
            while !ui.says_again() {
                if ui.says_stop() {
                    return Ok(DriverEnd::Updated);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            ui.trouble(None);
        }
        if let Some(f) = self.fail.clone() {
            return Err(Some(f));
        }
        let Some(new) = self.new_firmware.clone() else { return Ok(DriverEnd::UpToDate) };
        ui.step(Step::Update);
        for i in 0..10 {
            ui.progress(Some(i as f64 / 10.0));
            std::thread::sleep(self.step_time);
        }
        *self.seen.lock().unwrap() = Some((env.target.serial.clone(), new));
        Ok(DriverEnd::Updated)
    }
}

/// Lantern's own view of the device after the update: waits for the device
/// with this serial to show up and returns its firmware version.
pub trait SeenAfter {
    fn wait_for(&self, serial: &str, before: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> Option<String>;

    /// False once Lantern's own device list no longer has this serial (the
    /// device was unplugged). Only asked before the device is updated.
    fn present(&self, _serial: &str) -> bool {
        true
    }

    /// The firmware this device said it has when it was last seen.
    fn latest(&self, _serial: &str) -> Option<String> {
        None
    }

    /// More than one of this model is plugged in right now.
    fn two_of(&self, _model: &str) -> bool {
        false
    }

    /// Serial numbers of all the Beacn devices Lantern has seen lately,
    /// to leave out of a kept log.
    fn serials(&self) -> Vec<String> {
        Vec::new()
    }
}

/// What the driver gets as its progress: passes everything on, notes when
/// writing begins, and from then on refuses Stop.
struct Watch<'a> {
    ui: &'a dyn Progress,
    writing: Arc<AtomicBool>,
    /// A run without a backup (the look-only check) may never write: if
    /// its driver says it's starting to, it's told to stop instead.
    refuse_writing: bool,
    refused: AtomicBool,
}

impl Progress for Watch<'_> {
    fn step(&self, step: Step) {
        if step == Step::Update && self.refuse_writing {
            log::error!("a run without a backup tried to start writing; stopping it");
            self.refused.store(true, Ordering::SeqCst);
            return;
        }
        if step == Step::Update {
            self.writing.store(true, Ordering::SeqCst);
            WRITING.store(true, Ordering::SeqCst);
        }
        self.ui.step(step);
    }
    fn progress(&self, share: Option<f64>) {
        self.ui.progress(share);
    }
    fn cancelled(&self) -> bool {
        if self.refused.load(Ordering::SeqCst) {
            return true;
        }
        !self.writing.load(Ordering::SeqCst) && self.ui.cancelled()
    }
    fn wants_look(&self) -> bool {
        self.ui.wants_look()
    }
    fn showing(&self, on: bool) {
        self.ui.showing(on);
    }
    fn asks_done(&self) {
        self.ui.asks_done();
    }
    fn says_done(&self) -> bool {
        self.ui.says_done()
    }
    fn trouble(&self, what: Option<Trouble>) {
        self.ui.trouble(what);
    }
    fn says_again(&self) -> bool {
        self.ui.says_again()
    }
    fn says_stop(&self) -> bool {
        self.ui.says_stop()
    }
    fn last_picture(&self, png: &[u8]) {
        self.ui.last_picture(png);
    }
}

/// Lantern's device list as the driver sees it: while writing, a device
/// that drops off the bus for a moment (it may restart) still counts as
/// there, so nothing stops because of it.
struct Steady<'a> {
    seen: &'a dyn SeenAfter,
    writing: Arc<AtomicBool>,
}

impl SeenAfter for Steady<'_> {
    fn wait_for(&self, serial: &str, before: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> Option<String> {
        self.seen.wait_for(serial, before, timeout, cancelled)
    }
    fn present(&self, serial: &str) -> bool {
        self.writing.load(Ordering::SeqCst) || self.seen.present(serial)
    }
    fn latest(&self, serial: &str) -> Option<String> {
        self.seen.latest(serial)
    }
    fn two_of(&self, model: &str) -> bool {
        self.seen.two_of(model)
    }
    fn serials(&self) -> Vec<String> {
        self.seen.serials()
    }
}

/// The private work folder, removed when dropped.
pub struct WorkDir {
    pub path: PathBuf,
}

impl WorkDir {
    /// `<cache>/lantern-audio/firmware-update`, emptied first.
    pub fn fresh(cache: &Path) -> io::Result<WorkDir> {
        let path = cache.join("lantern-audio").join("firmware-update");
        remove_leftovers(&path)?;
        fs::create_dir_all(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        Ok(WorkDir { path })
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        if let Err(e) = remove_leftovers(&self.path) {
            log::warn!("couldn't remove the update's work folder: {e}");
        }
    }
}

/// Remove the work folder if it's there. Refuses anything that isn't a
/// real folder named as ours (never follows a link).
pub fn remove_leftovers(path: &Path) -> io::Result<()> {
    if !path.ends_with("lantern-audio/firmware-update") {
        return Err(io::Error::other("not the update's work folder"));
    }
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => fs::remove_file(path),
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// The person's cache folder.
pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
}

/// Everything one update needs.
pub struct Job {
    pub target: Target,
    pub cache: PathBuf,
    pub kit: Option<Download>,
    pub installer: Download,
    /// The person downloaded Beacn's installer themselves: use this file
    /// instead of downloading it.
    pub own_installer: Option<OwnInstaller>,
    pub fetcher: Box<dyn Fetcher>,
    pub driver: Box<dyn Driver>,
    pub seen: Box<dyn SeenAfter + Send>,
    /// The backup made first. See [`BeforeUpdate`].
    pub backup: BeforeUpdate,
    /// How long to wait for the device to come back.
    pub back_within: Duration,
    /// Free space needed in the cache folder at the start (bytes); 0 skips
    /// the check.
    pub need_space: u64,
    /// This computer's glibc version, checked against MIN_SYSTEM before
    /// anything is downloaded. None skips the check.
    pub system: Option<(u32, u32)>,
    /// Set while the device is being talked to: [`UPDATING`], or a test's
    /// own, as tests run side by side.
    pub updating: &'static AtomicBool,
    /// Where Darling's log is kept after a failed update ([`log_dir`] for a
    /// real update). None keeps nothing.
    pub log_dir: Option<PathBuf>,
    /// Keep the computer from going to sleep while the update runs.
    pub keep_awake: bool,
}

/// Makes a backup of the device's current firmware and returns the folder
/// it saved. `stop` says the person pressed Stop.
pub type MakeBackup = Box<dyn FnOnce(&Target, &dyn Fn() -> bool) -> Result<PathBuf, String> + Send>;

/// What is kept safe before an update.
///
/// A real update has [`BeforeUpdate::SettingsSaved`]: the window saves every
/// device's settings and doesn't start the update if it can't. A copy of the
/// firmware itself ([`BeforeUpdate::Backup`]) is for the day a real device is
/// known to give one: then the update doesn't start unless it was just made
/// and reads back whole. Skipping is only for the code's tests and the
/// look-only check ([`SkipBackup`]), and `run` refuses a skip anywhere else.
pub enum BeforeUpdate {
    SettingsSaved,
    // Kept, tested, and not used by a real update for now.
    #[allow(dead_code)]
    Backup(MakeBackup),
    Skip(SkipBackup),
}

/// Leave out the backup. Only the code's own tests can make one (the
/// self-test makes a pretend backup instead), and the look-only check
/// (`updater_look.rs`), whose helper kit can't write to a device at all.
pub struct SkipBackup(SkipWhy);

#[derive(Clone, Copy, PartialEq)]
enum SkipWhy {
    #[cfg(test)]
    Tests,
    LookOnly,
}

impl SkipBackup {
    #[cfg(test)]
    pub fn for_tests() -> SkipBackup {
        SkipBackup(SkipWhy::Tests)
    }

    /// For the look-only check alone: it never says [`Step::Update`], and
    /// `run` stops it if it does.
    pub(crate) fn look_only() -> SkipBackup {
        SkipBackup(SkipWhy::LookOnly)
    }
}

#[cfg(test)]
fn skipping_allowed() -> bool {
    cfg!(test)
}

/// Where the updater puts its own firmware backups:
/// `~/.local/share/lantern-audio/firmware-backups`.
#[allow(dead_code)]
pub fn backup_dir() -> PathBuf {
    data_home().join("lantern-audio").join("firmware-backups")
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
}

/// Where logs of failed updates are kept:
/// `~/.local/state/lantern-audio/firmware-update-logs`.
pub fn log_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(std::env::temp_dir)
        .join("lantern-audio")
        .join("firmware-update-logs")
}

/// A path for the window: the home folder as `~`.
pub fn shown_path(p: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute() && h != Path::new("/"))
        && let Ok(rest) = p.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() { "~".into() } else { format!("~/{}", rest.display()) };
    }
    p.display().to_string()
}

/// How long the device gets to show up in Lantern's list again after its
/// firmware was read (it leaves the bus for the read).
const BACK_AFTER_BACKUP: Duration = if cfg!(test) { Duration::from_millis(600) } else { Duration::from_secs(60) };

/// Check the backup the job just made: it reads back whole, it's for this
/// model and firmware, and it was written in the last few minutes.
fn check_fresh_backup(folder: &Path, target: &Target) -> Result<(), String> {
    let info = crate::firmware_backup::verify_for(folder, target.kind).map_err(|e| e.to_string())?;
    let want = crate::firmware_backup::clean_version(&target.firmware);
    if info.firmware != want {
        return Err(format!("the backup is of firmware {}, not {want}", info.firmware));
    }
    let made = fs::metadata(folder.join(crate::firmware_backup::IMAGE_FILE)).and_then(|m| m.modified()).map_err(|e| e.to_string())?;
    let age = std::time::SystemTime::now().duration_since(made).unwrap_or_default();
    if age > Duration::from_secs(10 * 60) {
        return Err("the backup wasn't just made".into());
    }
    Ok(())
}

/// Oldest glibc our Darling helper runs on. It is built on Ubuntu 24.04;
/// Linux Mint 21 (2.35) and Debian 12 (2.36) are too old for it.
pub const MIN_SYSTEM: (u32, u32) = (2, 38);

/// This computer's glibc version, such as (2, 39).
#[cfg(windows)]
pub fn system_libc() -> Option<(u32, u32)> {
    None
}
#[cfg(not(windows))]
pub fn system_libc() -> Option<(u32, u32)> {
    unsafe extern "C" {
        fn gnu_get_libc_version() -> *const std::os::raw::c_char;
    }
    // SAFETY: glibc returns a pointer to a static, NUL-terminated string.
    let v = unsafe { std::ffi::CStr::from_ptr(gnu_get_libc_version()) };
    parse_libc(v.to_str().ok()?)
}

fn parse_libc(v: &str) -> Option<(u32, u32)> {
    let mut parts = v.trim().split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()?;
    Some((major, minor))
}

/// Whether this computer is new enough for the updater. An unknown version
/// counts as new enough: the helper then fails safely on its own.
pub fn system_new_enough(system: Option<(u32, u32)>) -> bool {
    system.is_none_or(|v| v >= MIN_SYSTEM)
}

/// Free space the real update needs for a moment: our helper (about 430 MB
/// unpacked), Beacn's installer and app (about 340 MB) and the copy Darling
/// makes of itself (about 410 MB) don't all exist at once; the most at one
/// time is about 930 MB.
pub const NEED_SPACE: u64 = 1 << 30;

/// Free bytes where `path` lives, from `df` (on every Linux, busybox too).
/// None when it can't tell, and then the update just goes ahead.
pub fn free_bytes(path: &Path) -> Option<u64> {
    let out = Command::new("df").arg("-Pk").arg(path).env_clear().env("PATH", "/usr/bin:/bin").env("LC_ALL", "C").stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let kb: u64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(kb * 1024)
}

/// Sets the job's flag ([`UPDATING`]) and clears it however the update ends.
struct Holding(&'static AtomicBool);

impl Holding {
    fn take(flag: &'static AtomicBool) -> Holding {
        flag.store(true, Ordering::SeqCst);
        Holding(flag)
    }
}

impl Drop for Holding {
    fn drop(&mut self) {
        WRITING.store(false, Ordering::SeqCst);
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Run one update from start to finish. Always cleans up.
pub fn run(job: Job, ui: &dyn Progress) -> Outcome {
    ui.step(Step::Ready);
    ui.progress(None);
    // Held until the end, cleaning up included.
    let mut awake = job.keep_awake.then(|| crate::fw_awake::KeepAwake::take("Updating a Beacn device's firmware"));
    if let Some(a) = awake.as_mut()
        && !a.holding()
    {
        log::warn!("nothing keeps the computer awake during this update");
    }
    let work = match WorkDir::fresh(&job.cache) {
        Ok(w) => w,
        Err(e) => return Outcome::Failed(Fail::from_io(&e)),
    };
    let own = job.own_installer.clone();
    let target = job.target.clone();
    let log_dir = job.log_dir.clone();
    let mut serials = Vec::new();
    let outcome = run_in(job, &work.path, ui, &mut serials);
    if let Some(own) = own.filter(|_| matches!(outcome, Outcome::Updated(_) | Outcome::UpToDate)) {
        own.remove();
    }
    ui.step(Step::Clean);
    ui.progress(None);
    // Keep Darling's log before the work folder goes (only after a failure;
    // the downloads are still deleted).
    if let (Outcome::Failed(_), Some(dir)) = (&outcome, &log_dir) {
        serials.push(target.serial.clone());
        match keep_log(&work.path.join("darling.log"), dir, &serials) {
            Ok(Some(kept)) => ui.kept_log(&kept),
            Ok(None) => {}
            Err(e) => log::warn!("couldn't keep the update's log: {e}"),
        }
    }
    drop(work);
    outcome
}

/// Biggest part of a log that is kept (its end, where a failure shows).
const KEEP_LOG_BYTES: usize = 2 << 20;
/// Kept logs beyond this many, oldest first, are deleted.
const KEEP_LOGS: usize = 5;

/// Copy Darling's log from a failed update into `dir`, with serial numbers,
/// the person's names, their home folder and the computer's name left out.
/// Returns where it went, or None when there was no log (the update
/// stopped before Darling started).
pub fn keep_log(log: &Path, dir: &Path, serials: &[String]) -> io::Result<Option<PathBuf>> {
    let meta = match fs::symlink_metadata(log) {
        Ok(m) if m.file_type().is_file() => m,
        Ok(_) => return Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut f = fs::File::open(log)?;
    let skip = meta.len().saturating_sub(KEEP_LOG_BYTES as u64);
    io::Seek::seek(&mut f, io::SeekFrom::Start(skip))?;
    let mut bytes = Vec::new();
    f.take(KEEP_LOG_BYTES as u64).read_to_end(&mut bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if skip > 0 {
        // The line it starts in the middle of goes too: the end of a serial
        // or a path cut in two wouldn't be found by the scrub below.
        let rest = text.find('\n').map_or("", |i| &text[i + 1..]);
        text = format!("[the start of the log was left out]\n{rest}");
    }
    let text = scrub(&text, &private_words(serials));
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let stamp: String = crate::firmware_backup::utc_from_secs(secs).chars().filter(char::is_ascii_digit).collect();
    let mut dest = dir.join(format!("failed-update-{stamp}.log"));
    for n in 2..100 {
        if !dest.exists() {
            break;
        }
        dest = dir.join(format!("failed-update-{stamp}-{n}.log"));
    }
    let mut out = fs::OpenOptions::new().write(true).create_new(true).mode_0600().open(&dest)?;
    io::Write::write_all(&mut out, text.as_bytes())?;
    prune_logs(dir);
    Ok(Some(dest))
}

trait Mode0600 {
    fn mode_0600(&mut self) -> &mut Self;
}

impl Mode0600 for fs::OpenOptions {
    fn mode_0600(&mut self) -> &mut Self {
        crate::unix::fs::OpenOptionsExt::mode(self, 0o600)
    }
}

fn prune_logs(dir: &Path) {
    let Ok(list) = fs::read_dir(dir) else { return };
    let mut logs: Vec<PathBuf> = list
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("failed-update-") && n.ends_with(".log")))
        .collect();
    logs.sort();
    while logs.len() > KEEP_LOGS {
        let _ = fs::remove_file(logs.remove(0));
    }
}

/// What a kept log must not hold, longest first, each with what it's
/// replaced by.
fn private_words(serials: &[String]) -> Vec<(String, &'static str)> {
    let mut words: Vec<(String, &'static str)> = Vec::new();
    for s in serials {
        words.push((s.clone(), "[serial]"));
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute() && h != Path::new("/")) {
        words.push((home.display().to_string(), "~"));
    }
    for var in ["USER", "LOGNAME"] {
        if let Ok(v) = std::env::var(var) {
            words.push((v, "[user]"));
        }
    }
    if let Some(name) = std::env::var_os("HOME").and_then(|h| PathBuf::from(h).file_name().map(|n| n.to_string_lossy().into_owned())) {
        words.push((name, "[user]"));
    }
    for full in full_names() {
        words.push((full, "[name]"));
    }
    for file in ["/proc/sys/kernel/hostname", "/etc/hostname"] {
        if let Ok(h) = fs::read_to_string(file) {
            let h = h.trim().to_string();
            if let Some(short) = h.split('.').next().filter(|s| *s != h) {
                words.push((short.to_string(), "[computer]"));
            }
            words.push((h, "[computer]"));
        }
    }
    // Very short words would hit ordinary text ("a", "ab"); serials and
    // names that short don't occur.
    words.retain(|(w, _)| w.chars().count() >= 3);
    words.sort_by_key(|w| std::cmp::Reverse(w.0.len()));
    words.dedup_by(|a, b| a.0 == b.0);
    words
}

/// The person's full name from the system's user list (the part before
/// the first comma), if it has one.
fn full_names() -> Vec<String> {
    let uid = crate::unix::my_uid().ok();
    let Some(uid) = uid else { return Vec::new() };
    let Ok(list) = fs::read_to_string("/etc/passwd") else { return Vec::new() };
    let mut out = Vec::new();
    for line in list.lines() {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() > 4 && f[2].parse::<u32>().ok() == Some(uid) {
            let full = f[4].split(',').next().unwrap_or("").trim();
            if !full.is_empty() {
                out.push(full.to_string());
                out.extend(full.split_whitespace().filter(|w| w.chars().count() >= 3).map(String::from));
            }
        }
    }
    out
}

/// Replace each private word, ignoring case.
fn scrub(text: &str, words: &[(String, &'static str)]) -> String {
    let mut out = text.to_string();
    for (w, with) in words {
        let lw = w.to_lowercase();
        let mut result = String::with_capacity(out.len());
        let lower = out.to_lowercase();
        // Lowercasing can change byte lengths for some letters; then fall
        // back to an exact match.
        if lower.len() != out.len() {
            out = out.replace(w.as_str(), with);
            continue;
        }
        let mut at = 0;
        while let Some(i) = lower[at..].find(&lw) {
            result.push_str(&out[at..at + i]);
            result.push_str(with);
            at += i + lw.len();
        }
        result.push_str(&out[at..]);
        out = result;
    }
    out
}

fn run_in(job: Job, work: &Path, ui: &dyn Progress, serials: &mut Vec<String>) -> Outcome {
    let cancelled = || ui.cancelled();
    macro_rules! stop {
        ($e:expr) => {
            match $e {
                Ok(v) => v,
                Err(None) => return Outcome::Cancelled,
                Err(Some(f)) => return Outcome::Failed(f),
            }
        };
    }
    if !system_new_enough(job.system) {
        return Outcome::Failed(Fail::TooOld);
    }
    let Some(kit_download) = job.kit.clone() else { return Outcome::Failed(Fail::HelperNotReady) };
    if job.need_space > 0 && free_bytes(work).is_some_and(|free| free < job.need_space) {
        return Outcome::Failed(Fail::NoSpace);
    }
    let Job { target, kit: _, installer, own_installer, fetcher, mut driver, seen, backup, back_within, updating, .. } = job;
    let look_only = matches!(backup, BeforeUpdate::Skip(SkipBackup(SkipWhy::LookOnly)));
    match backup {
        BeforeUpdate::SettingsSaved | BeforeUpdate::Skip(SkipBackup(SkipWhy::LookOnly)) => {}
        #[cfg(test)]
        BeforeUpdate::Skip(_) if skipping_allowed() => {}
        #[cfg(test)]
        BeforeUpdate::Skip(_) => return Outcome::Failed(Fail::Backup("a real update needs a backup".into())),
        BeforeUpdate::Backup(make) => {
            ui.step(Step::Backup);
            ui.progress(None);
            let folder = match make(&target, &cancelled) {
                Ok(f) => f,
                Err(_) if cancelled() => return Outcome::Cancelled,
                Err(e) => return Outcome::Failed(Fail::Backup(e)),
            };
            if let Err(e) = check_fresh_backup(&folder, &target) {
                return Outcome::Failed(Fail::Backup(e));
            }
            ui.backed_up(&folder);
            // Reading the firmware takes the device off the bus for a
            // moment; wait for Lantern to see it again.
            let from = Instant::now();
            while !seen.present(&target.serial) {
                if cancelled() {
                    return Outcome::Cancelled;
                }
                if from.elapsed() > BACK_AFTER_BACKUP {
                    return Outcome::Failed(Fail::BackupNotBack);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    if cancelled() {
        return Outcome::Cancelled;
    }

    ui.step(Step::Helper);
    let kit_file = work.join("helper.cpio.gz");
    stop!(fetcher.fetch(&kit_download, &kit_file, &|p| ui.progress(Some(p * 0.8)), &cancelled));
    let kit = work.join("helper");
    stop!(fs::create_dir(&kit).map_err(|e| Some(Fail::from_io(&e))));
    stop!(fs::File::open(&kit_file).map_err(|e| Some(Fail::from_io(&e))).and_then(|f| fw_unpack::extract_cpio_gz(f, "lantern-darling", &kit, Limits::KIT, &cancelled).map_err(Fail::from_unpack)));
    let _ = fs::remove_file(&kit_file);
    let kit = kit.join("lantern-darling");

    ui.step(Step::Download);
    let pkg = work.join("installer.pkg");
    match &own_installer {
        Some(own) => stop!(own.copy_to(&pkg, installer.sha256, &|p| ui.progress(Some(p)), &cancelled)),
        None => stop!(fetcher.fetch(&installer, &pkg, &|p| ui.progress(Some(p)), &cancelled)),
    }

    ui.step(Step::Unpack);
    let unpacked = work.join("installer");
    stop!(fs::create_dir(&unpacked).map_err(|e| Some(Fail::from_io(&e))));
    let own = own_installer.is_some();
    let app = stop!(fw_unpack::extract_beacn_app(&pkg, &unpacked, &|p| ui.progress(Some(p)), &cancelled).map_err(|e| match Fail::from_unpack(e) {
        // An installer, but not Beacn's (or a broken download of it).
        Some(Fail::NotExpected(why)) if own => Some(Fail::WrongFile(why)),
        other => other,
    }));
    // The installer is about 250 MB and isn't needed any more.
    let _ = fs::remove_file(&pkg);
    if cancelled() {
        return Outcome::Cancelled;
    }

    if !seen.present(&target.serial) {
        return Outcome::Failed(Fail::Unplugged);
    }
    // Another may have been plugged in during the download.
    if seen.two_of(target.kind.label()) {
        return Outcome::Failed(Fail::TwoAtOnce);
    }

    let _holding = Holding::take(updating);
    let writing = Arc::new(AtomicBool::new(false));
    let steady = Steady { seen: seen.as_ref(), writing: writing.clone() };
    let watch = Watch { ui, writing: writing.clone(), refuse_writing: look_only, refused: AtomicBool::new(false) };
    let env = DriverEnv { work, kit: &kit, app: &app, target: &target, seen: &steady, writing: writing.clone() };
    let ran = driver.run(&env, &watch);
    *serials = seen.serials();
    let wrote = writing.load(Ordering::SeqCst);
    let end = match ran {
        Ok(end) => end,
        // Once writing began no ending may say nothing was changed: an
        // error, or a stop that got through anyway, is an interrupted
        // update, and the device is still checked below.
        Err(e) if wrote => {
            let why = e.map(|f| f.detail()).unwrap_or_else(|| "stopped".into());
            log::warn!("the update was interrupted after writing began: {why}");
            drop(_holding);
            ui.step(Step::Check);
            ui.progress(None);
            return match seen.wait_for(&target.serial, &target.firmware, back_within, &|| false) {
                Some(v) if v != target.firmware => Outcome::Updated(v),
                _ => Outcome::Failed(Fail::Interrupted(why)),
            };
        }
        Err(None) => return Outcome::Cancelled,
        // A full disk inside Darling shows up as the app not starting;
        // say what really happened.
        Err(Some(Fail::Helper(why))) if free_bytes(work).is_some_and(|free| free < 64 << 20) => {
            log::warn!("the helper stopped with the disk nearly full: {why}");
            return Outcome::Failed(Fail::NoSpace);
        }
        Err(Some(f)) => return Outcome::Failed(f),
    };
    if end == DriverEnd::UpToDate && !wrote {
        return Outcome::UpToDate;
    }
    drop(_holding);
    // Nothing new is expected then, only a look at what it has now.
    let needed = crate::firmware_news::newer_than(target.kind, &target.firmware).is_some();
    let back_within = if end == DriverEnd::Stopped || !needed { back_within.min(Duration::from_secs(20)) } else { back_within };

    ui.step(Step::Check);
    ui.progress(None);
    // Past the point of stopping: the check always runs to the end.
    match seen.wait_for(&target.serial, &target.firmware, back_within, &|| false) {
        None => Outcome::Failed(Fail::NotBack),
        Some(v) if v == target.firmware && !needed => Outcome::Same(v),
        Some(v) if v == target.firmware => Outcome::Failed(Fail::Unchanged(v)),
        Some(v) => Outcome::Updated(v),
    }
}

/// Waits for what the pretend driver said the device came back with.
pub struct PretendSeen {
    pub seen: Arc<std::sync::Mutex<Option<(String, String)>>>,
}

impl SeenAfter for PretendSeen {
    fn wait_for(&self, serial: &str, _before: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> Option<String> {
        let until = Instant::now() + timeout;
        while Instant::now() < until && !cancelled() {
            if let Some((s, v)) = self.seen.lock().unwrap().clone() {
                if s == serial {
                    return Some(v);
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }
}

/// The pretend helper kit and installer used by the self-test and tests,
/// with matching download descriptions.
pub mod pretend {
    use super::*;
    use crate::fw_unpack::make;

    pub const KIT_URL: &str = "https://github.com/pretend/kit.cpio.gz";
    pub const PKG_URL: &str = "https://beacn-mac-app-public-download.s3.us-west-1.amazonaws.com/pretend.pkg";

    pub fn kit_bytes() -> Vec<u8> {
        make::cpio_gz(&[("./lantern-darling", 0o040755, b""), ("./lantern-darling/bin", 0o040755, b""), ("./lantern-darling/bin/darling", 0o100755, b"pretend helper")])
    }

    pub fn downloads() -> (Download, Download, PretendFetcher) {
        let kit = kit_bytes();
        let pkg = make::pretend_beacn_pkg("1.4.5.6");
        let sha = Box::leak(Sha256::digest(&kit).iter().map(|b| format!("{b:02x}")).collect::<String>().into_boxed_str());
        let kit_dl = Download { url: KIT_URL, min_size: 10, max_size: 1 << 20, sha256: Some(sha) };
        let pkg_dl = Download { url: PKG_URL, min_size: 100, max_size: 1 << 22, sha256: None };
        (kit_dl, pkg_dl, PretendFetcher { files: vec![(KIT_URL, kit), (PKG_URL, pkg)], offline: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        steps: Mutex<Vec<Step>>,
        last: Mutex<f64>,
        cancel_at: Option<Step>,
        kept: Mutex<Option<PathBuf>>,
        backed: Mutex<Option<PathBuf>>,
    }

    impl Progress for Recorder {
        fn step(&self, step: Step) {
            self.steps.lock().unwrap().push(step);
        }
        fn progress(&self, share: Option<f64>) {
            if let Some(p) = share {
                assert!((0.0..=1.0).contains(&p), "{p}");
                *self.last.lock().unwrap() = p;
            }
        }
        fn cancelled(&self) -> bool {
            self.cancel_at.is_some_and(|s| self.steps.lock().unwrap().contains(&s))
        }
        fn kept_log(&self, at: &Path) {
            *self.kept.lock().unwrap() = Some(at.to_path_buf());
        }
        fn backed_up(&self, at: &Path) {
            *self.backed.lock().unwrap() = Some(at.to_path_buf());
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-fw-update-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn job(cache: &Path, new: Option<&str>, fail: Option<Fail>) -> Job {
        let (kit, installer, fetcher) = pretend::downloads();
        let seen = Arc::new(Mutex::new(None));
        Job {
            target: Target { device_id: "usb:1-1".into(), kind: DeviceKind::Mic, serial: "PRETEND1".into(), firmware: "1.2.0.0".into() },
            cache: cache.to_path_buf(),
            kit: Some(kit),
            installer,
            own_installer: None,
            fetcher: Box::new(fetcher),
            driver: Box::new(PretendDriver { new_firmware: new.map(String::from), fail, trouble: false, seen: seen.clone(), step_time: Duration::ZERO }),
            seen: Box::new(PretendSeen { seen }),
            backup: BeforeUpdate::Skip(SkipBackup::for_tests()),
            back_within: Duration::from_millis(300),
            need_space: 0,
            system: None,
            updating: OWN.with(|f| *f),
            log_dir: None,
            keep_awake: false,
        }
    }

    /// The pretend installer as a file the person downloaded.
    fn own_file(dir: &Path) -> PathBuf {
        let f = dir.join("BEACN Installer.pkg");
        fs::write(&f, crate::fw_unpack::make::pretend_beacn_pkg("1.4.5.6")).unwrap();
        f
    }

    #[test]
    fn an_installer_the_person_downloaded_is_used_then_removed() {
        let cache = tmp("own");
        let file = own_file(&cache);
        for (new, want) in [(Some("2.0.0.0"), Outcome::Updated("2.0.0.0".into())), (None, Outcome::UpToDate)] {
            own_file(&cache);
            let (ui, mut j) = (Recorder::default(), job(&cache, new, None));
            // Only the helper can be downloaded: the installer must come
            // from the file.
            let (kit, _, mut fetcher) = pretend::downloads();
            fetcher.files.retain(|(u, _)| *u == pretend::KIT_URL);
            j.kit = Some(kit);
            j.fetcher = Box::new(fetcher);
            j.own_installer = Some(OwnInstaller::check(&file, &j.installer).unwrap());
            assert_eq!(run(j, &ui), want);
            assert!(!file.exists(), "removed once it's done, as the box says");
            assert!(!cache.join("lantern-audio/firmware-update").exists());
        }
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn the_persons_file_stays_when_the_update_doesnt_finish() {
        let cache = tmp("own-stays");
        let file = own_file(&cache);
        let own = |j: &Job| Some(OwnInstaller::check(&file, &j.installer).unwrap());
        let (ui, mut j) = (Recorder::default(), job(&cache, None, Some(Fail::DeviceNotFound)));
        j.own_installer = own(&j);
        assert_eq!(run(j, &ui), Outcome::Failed(Fail::DeviceNotFound));
        assert!(file.exists());
        let (ui, mut j) = (Recorder { cancel_at: Some(Step::Download), ..Default::default() }, job(&cache, None, None));
        j.own_installer = own(&j);
        assert_eq!(run(j, &ui), Outcome::Cancelled);
        assert!(file.exists());
        // Swapped for another file after it was picked: not used, not removed.
        let (ui, mut j) = (Recorder::default(), job(&cache, Some("2.0.0.0"), None));
        j.own_installer = own(&j);
        fs::remove_file(&file).unwrap();
        fs::write(&file, b"my holiday photos").unwrap();
        assert!(matches!(run(j, &ui), Outcome::Failed(Fail::WrongFile(_))));
        assert_eq!(fs::read(&file).unwrap(), b"my holiday photos");
        fs::remove_dir_all(&cache).unwrap();
    }

    /// The person's own file is held to the same fingerprint as Beacn's
    /// download, before Beacn's app runs from it.
    #[test]
    fn the_persons_file_must_have_the_known_installers_fingerprint() {
        let cache = tmp("own-sha");
        for right in [false, true] {
            let file = own_file(&cache);
            let (ui, mut j) = (Recorder::default(), job(&cache, Some("2.0.0.0"), None));
            let (kit, _, mut fetcher) = pretend::downloads();
            fetcher.files.retain(|(u, _)| *u == pretend::KIT_URL);
            j.kit = Some(kit);
            j.fetcher = Box::new(fetcher);
            let sha: &'static str = if right { Box::leak(sha256_file(&file).unwrap().into_boxed_str()) } else { "00" };
            j.installer.sha256 = Some(sha);
            j.own_installer = Some(OwnInstaller::check(&file, &j.installer).unwrap());
            let out = run(j, &ui);
            if right {
                assert_eq!(out, Outcome::Updated("2.0.0.0".into()));
            } else {
                assert!(matches!(&out, Outcome::Failed(Fail::WrongFile(w)) if w.contains("fingerprint")), "{out:?}");
                assert!(!ui.steps.lock().unwrap().contains(&Step::Start), "Beacn's app never ran");
                assert!(file.exists(), "and the file is left alone");
            }
        }
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn only_an_installer_is_taken_and_only_beacns_is_run() {
        let cache = tmp("own-wrong");
        let (_, like, _) = pretend::downloads();
        let refused = |p: &Path| matches!(OwnInstaller::check(p, &like), Err(Fail::WrongFile(_)));
        let f = cache.join("x.pkg");
        assert!(refused(&f), "missing");
        assert!(refused(&cache), "a folder");
        fs::write(&f, vec![b'x'; 5000]).unwrap();
        assert!(refused(&f), "not an installer");
        let good = own_file(&cache);
        crate::unix::fs::symlink(&good, cache.join("link.pkg")).unwrap();
        assert!(refused(&cache.join("link.pkg")), "a link");
        fs::write(&f, &fs::read(&good).unwrap()[..200]).unwrap();
        assert!(refused(&f), "cut short");
        // An installer for something else: refused when it's unpacked.
        fs::write(&f, crate::fw_unpack::make::xar_with_payload(&crate::fw_unpack::make::cpio_gz(&[("./Applications/Other.app", 0o040755, b"")]))).unwrap();
        let (ui, mut j) = (Recorder::default(), job(&cache, Some("2.0.0.0"), None));
        j.own_installer = Some(OwnInstaller::check(&f, &like).unwrap());
        let out = run(j, &ui);
        assert!(matches!(out, Outcome::Failed(Fail::WrongFile(_))), "{out:?}");
        assert!(out.message("Mic").contains(".pkg") && out.message("Mic").contains("Nothing was changed"));
        assert!(f.exists(), "someone else's file is never removed");
        assert!(!ui.steps.lock().unwrap().contains(&Step::Start));
        fs::remove_dir_all(&cache).unwrap();
    }

    thread_local! {
        /// Each test runs on its own thread, so each has its own flag.
        static OWN: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
    }

    #[test]
    fn a_too_old_linux_stops_before_anything_is_downloaded() {
        for old in [(2, 35), (2, 36), (2, 37), (1, 99)] {
            let cache = tmp("tooold");
            let (ui, mut j) = (Recorder::default(), job(&cache, Some("2.0.0.0"), None));
            j.system = Some(old);
            assert_eq!(run(j, &ui), Outcome::Failed(Fail::TooOld), "{old:?}");
            let steps = ui.steps.lock().unwrap().clone();
            assert!(!steps.iter().any(|s| matches!(s, Step::Helper | Step::Download | Step::Start)), "{old:?}: nothing downloaded or started: {steps:?}");
            assert!(!cache.join("lantern-audio/firmware-update").exists());
            let words = Fail::TooOld.message("Mic");
            assert!(words.contains("Nothing was changed") && words.contains("Linux Mint 22") && !words.contains("glibc"));
            fs::remove_dir_all(&cache).unwrap();
        }
        for new in [(2, 38), (2, 39), (2, 44), (3, 0)] {
            assert!(system_new_enough(Some(new)), "{new:?}");
        }
        assert!(system_new_enough(None));
    }

    #[test]
    fn the_system_version_is_read_and_parsed() {
        assert_eq!(parse_libc("2.39"), Some((2, 39)));
        assert_eq!(parse_libc("2.35.1"), Some((2, 35)));
        assert_eq!(parse_libc("2.41-rc"), Some((2, 41)));
        assert_eq!(parse_libc("x"), None);
        let here = system_libc().expect("this machine's glibc");
        assert!(here >= (2, 17), "{here:?}");
    }

    #[test]
    fn a_whole_pretend_update_runs_and_leaves_nothing_behind() {
        let cache = tmp("whole");
        let ui = Recorder::default();
        let out = run(job(&cache, Some("1.4.0.0"), None), &ui);
        assert_eq!(out, Outcome::Updated("1.4.0.0".into()));
        assert_eq!(out.message("Mic"), "Done. Your Mic now has firmware 1.4.0.0.");
        let steps = ui.steps.lock().unwrap().clone();
        assert_eq!(steps, vec![Step::Ready, Step::Helper, Step::Download, Step::Unpack, Step::Start, Step::Update, Step::Check, Step::Clean]);
        assert!(!cache.join("lantern-audio/firmware-update").exists());
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn nothing_newer_says_up_to_date() {
        let cache = tmp("same");
        let out = run(job(&cache, None, None), &Recorder::default());
        assert_eq!(out, Outcome::UpToDate);
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn what_a_killed_update_left_is_cleared_and_links_not_followed() {
        let cache = tmp("sweep");
        sweep(&cache);
        let work = WorkDir::fresh(&cache).unwrap();
        fs::write(work.path.join("installer.pkg"), "x").unwrap();
        // Killed: nothing is dropped.
        std::mem::forget(work);
        fs::create_dir_all(cache.join("lantern-audio/old-firmware-update/from/before")).unwrap();
        sweep(&cache);
        assert_eq!(fs::read_dir(cache.join("lantern-audio")).unwrap().count(), 0);
        fs::create_dir(cache.join("theirs")).unwrap();
        fs::write(cache.join("theirs/keep"), "x").unwrap();
        crate::unix::fs::symlink(cache.join("theirs"), cache.join("lantern-audio/firmware-update")).unwrap();
        sweep(&cache);
        assert_eq!(fs::read_dir(cache.join("lantern-audio")).unwrap().count(), 0);
        assert!(cache.join("theirs/keep").exists());
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn without_a_published_helper_nothing_is_downloaded() {
        let cache = tmp("nokit");
        let mut j = job(&cache, Some("2"), None);
        j.kit = None;
        j.fetcher = Box::new(PretendFetcher { files: vec![], offline: true });
        let ui = Recorder::default();
        assert_eq!(run(j, &ui), Outcome::Failed(Fail::HelperNotReady));
        assert_eq!(ui.steps.lock().unwrap().clone(), vec![Step::Ready, Step::Clean]);
        let ours = HELPER_KIT.unwrap();
        assert!(ours.sha256.is_some_and(|s| s.len() == 64), "only that very file is run");
        assert!(ours.url.starts_with("https://github.com/Fett-Ohart/Lantern-Audio/releases/download/"));
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn a_wrong_helper_fingerprint_stops_before_beacn_is_downloaded() {
        let cache = tmp("fp");
        let mut j = job(&cache, Some("2"), None);
        j.kit = Some(Download { sha256: Some("00"), ..j.kit.unwrap() });
        let ui = Recorder::default();
        assert!(matches!(run(j, &ui), Outcome::Failed(Fail::NotExpected(_))));
        assert!(!ui.steps.lock().unwrap().contains(&Step::Download));
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn offline_and_failures_get_plain_words() {
        let cache = tmp("offline");
        let mut j = job(&cache, Some("2"), None);
        j.fetcher = Box::new(PretendFetcher { files: vec![], offline: true });
        let out = run(j, &Recorder::default());
        assert_eq!(out, Outcome::Failed(Fail::NoInternet));
        assert!(out.message("Mic").contains("Nothing was changed"));
        let out = run(job(&cache, Some("2"), Some(Fail::DeviceNotFound)), &Recorder::default());
        assert_eq!(out.message("Studio"), "The updater couldn't find your Studio. Unplug it, plug it back in, then try again. Nothing was changed.");
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn a_device_with_the_same_firmware_after_is_not_called_updated() {
        let cache = tmp("unchanged");
        let out = run(job(&cache, Some("1.2.0.0"), None), &Recorder::default());
        assert_eq!(out, Outcome::Failed(Fail::Unchanged("1.2.0.0".into())));
        // One that had the newest already: nothing went wrong.
        let mut j = job(&cache, Some("9.0.0.0"), None);
        j.target.firmware = "9.0.0.0".into();
        let out = run(j, &Recorder::default());
        assert_eq!((out.key(), out.message("Mic").as_str()), ("uptodate", "Your Mic has firmware 9.0.0.0, the same as before."));
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn stopping_works_until_the_device_is_being_updated() {
        for at in [Step::Helper, Step::Download, Step::Unpack, Step::Start] {
            let cache = tmp(&format!("cancel-{}", at.key()));
            let ui = Recorder { cancel_at: Some(at), ..Default::default() };
            assert_eq!(run(job(&cache, Some("2"), None), &ui), Outcome::Cancelled, "{at:?}");
            assert!(!ui.steps.lock().unwrap().contains(&Step::Update));
            assert!(!cache.join("lantern-audio/firmware-update").exists());
            fs::remove_dir_all(&cache).unwrap();
        }
        assert!(!Step::Update.can_cancel() && !Step::Check.can_cancel());
    }

    #[test]
    fn a_failed_backup_changes_nothing() {
        let cache = tmp("backup");
        let mut j = job(&cache, Some("2"), None);
        j.backup = BeforeUpdate::Backup(Box::new(|_, _| Err("no room".into())));
        let ui = Recorder::default();
        assert_eq!(run(j, &ui), Outcome::Failed(Fail::Backup("no room".into())));
        assert!(!ui.steps.lock().unwrap().contains(&Step::Helper));
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn leftovers_from_an_earlier_run_are_cleared_and_links_not_followed() {
        let cache = tmp("left");
        let w = cache.join("lantern-audio/firmware-update");
        fs::create_dir_all(w.join("old")).unwrap();
        let keep = cache.join("keep");
        fs::create_dir(&keep).unwrap();
        fs::write(keep.join("precious"), b"x").unwrap();
        crate::unix::fs::symlink(&keep, w.join("old/link")).unwrap();
        let wd = WorkDir::fresh(&cache).unwrap();
        assert_eq!(fs::read_dir(&wd.path).unwrap().count(), 0);
        assert_eq!(fs::metadata(&wd.path).unwrap().permissions().mode() & 0o777, 0o700);
        drop(wd);
        assert!(keep.join("precious").exists());
        assert!(remove_leftovers(&cache.join("keep")).is_err());
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn only_https_and_known_hosts() {
        assert_eq!(https_host("https://github.com/x"), Some("github.com"));
        assert_eq!(https_host("http://github.com/x"), None);
        assert_eq!(https_host("https://user@github.com/x"), None);
        assert_eq!(https_host("https://github.com:444/x"), None);
        assert_eq!(https_host(BEACN_MAC_INSTALLER.url), Some(ALLOWED_HOSTS[0]));
        let r = CurlFetcher.fetch(&Download { url: "https://example.com/x", min_size: 0, max_size: 1, sha256: None }, Path::new("/nonexistent"), &|_| {}, &|| false);
        assert!(matches!(r, Err(Some(Fail::NotExpected(_)))));
    }

    #[test]
    fn the_bar_adds_up_and_curl_percent_is_read() {
        let total: f64 = Step::ALL.iter().map(|s| s.weight()).sum();
        assert!((total - 1.0).abs() < 1e-9);
        assert!(Step::Update.overall(1.0) <= Step::Check.start() + 1e-9);
        assert_eq!(percent_at_end("######                      12.5%"), Some(12.5));
        assert_eq!(percent_at_end("##### 100.0%"), Some(100.0));
        assert_eq!(percent_at_end("curl: (6) Could not resolve host"), None);
    }

    #[test]
    fn every_step_has_short_plain_words() {
        for s in Step::ALL {
            let t = s.text("Mic");
            assert!(!t.is_empty() && t.len() < 90, "{t}");
            assert!(!t.to_lowercase().contains("darling"), "{t}");
        }
    }

    /// What every failed run must leave: the device never reached, the work
    /// folder gone, and plain words that say nothing was changed.
    fn failed_safely(cache: &Path, ui: &Recorder, out: &Outcome, want: Fail) {
        assert_eq!(*out, Outcome::Failed(want.clone()));
        let steps = ui.steps.lock().unwrap().clone();
        assert!(!steps.contains(&Step::Update) && !steps.contains(&Step::Check), "{want:?}: {steps:?}");
        assert_eq!(steps.last(), Some(&Step::Clean), "{want:?}");
        assert!(!cache.join("lantern-audio/firmware-update").exists(), "{want:?}: work folder left");
        let words = out.message("Mic");
        assert!(words.contains("Nothing was changed"), "{words}");
        for jargon in ["Darling", "curl", "cpio", "pkg", "errno", "os error"] {
            assert!(!words.contains(jargon), "{words}");
        }
        assert!(!OWN.with(|f| f.load(Ordering::SeqCst)));
    }

    /// Writes part of the file, then the connection drops.
    struct BreaksOff;
    impl Fetcher for BreaksOff {
        fn fetch(&self, _: &Download, to: &Path, progress: &dyn Fn(f64), _: &dyn Fn() -> bool) -> Result<(), Option<Fail>> {
            fs::write(to, vec![7u8; 4096]).unwrap();
            progress(0.4);
            Err(Some(Fail::Download("curl ended with Some(18)".into())))
        }
    }

    /// The disk fills up while downloading.
    struct DiskFull;
    impl Fetcher for DiskFull {
        fn fetch(&self, _: &Download, _: &Path, _: &dyn Fn(f64), _: &dyn Fn() -> bool) -> Result<(), Option<Fail>> {
            Err(Some(Fail::from_io(&io::Error::from_raw_os_error(28))))
        }
    }

    #[test]
    fn broken_and_damaged_downloads_stop_before_beacns_app_runs() {
        let cache = tmp("broken");
        // The connection drops part way.
        let ui = Recorder::default();
        let mut j = job(&cache, Some("2"), None);
        j.fetcher = Box::new(BreaksOff);
        let out = run(j, &ui);
        failed_safely(&cache, &ui, &out, Fail::Download("curl ended with Some(18)".into()));

        // Beacn's installer arrives cut short, or as something else of the
        // same size: unpacking refuses it and the app never starts.
        let (_, _, good) = pretend::downloads();
        let pkg = good.files[1].1.clone();
        let mut garbage = pkg.clone();
        for (i, b) in garbage.iter_mut().enumerate() {
            *b = (i * 31 % 251) as u8;
        }
        for (name, bad) in [("cut short", pkg[..pkg.len() / 2].to_vec()), ("garbage", garbage)] {
            let ui = Recorder::default();
            let mut j = job(&cache, Some("2"), None);
            let (_, _, mut f) = pretend::downloads();
            f.files[1].1 = bad;
            j.fetcher = Box::new(f);
            let out = run(j, &ui);
            assert!(matches!(out, Outcome::Failed(Fail::NotExpected(_))), "{name}: {out:?}");
            let steps = ui.steps.lock().unwrap().clone();
            assert!(!steps.contains(&Step::Start), "{name}: {steps:?}");
            failed_safely(&cache, &ui, &out, match out.clone() { Outcome::Failed(f) => f, _ => unreachable!() });
        }
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn a_full_disk_stops_with_plain_words() {
        let cache = tmp("full");
        // Too little room to start: nothing is downloaded at all.
        let ui = Recorder::default();
        let mut j = job(&cache, Some("2"), None);
        j.need_space = u64::MAX;
        let out = run(j, &ui);
        failed_safely(&cache, &ui, &out, Fail::NoSpace);
        assert_eq!(*ui.steps.lock().unwrap(), vec![Step::Ready, Step::Clean]);
        assert!(out.message("Mic").contains("disk space"));
        // Room at the start, but the disk fills up on the way.
        let ui = Recorder::default();
        let mut j = job(&cache, Some("2"), None);
        j.need_space = 1;
        j.fetcher = Box::new(DiskFull);
        let out = run(j, &ui);
        failed_safely(&cache, &ui, &out, Fail::NoSpace);
        assert!(free_bytes(&cache).is_some_and(|b| b > 0), "df answers on this system");
        fs::remove_dir_all(&cache).unwrap();
    }

    /// Lantern's device list loses the device after `after` looks.
    struct GoneAfter {
        looks: std::sync::atomic::AtomicUsize,
        after: usize,
        inner: PretendSeen,
    }
    impl SeenAfter for GoneAfter {
        fn wait_for(&self, serial: &str, before: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> Option<String> {
            self.inner.wait_for(serial, before, timeout, cancelled)
        }
        fn present(&self, _: &str) -> bool {
            self.looks.fetch_add(1, Ordering::SeqCst) < self.after
        }
    }

    struct TwoNow(PretendSeen);

    impl SeenAfter for TwoNow {
        fn wait_for(&self, serial: &str, before: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> Option<String> {
            self.0.wait_for(serial, before, timeout, cancelled)
        }
        fn two_of(&self, model: &str) -> bool {
            model == "Beacn Mic"
        }
    }

    #[test]
    fn a_second_one_plugged_in_during_the_download_stops_it() {
        let cache = tmp("second");
        let ui = Recorder::default();
        let mut j = job(&cache, Some("2"), None);
        let seen = Arc::new(Mutex::new(None));
        j.driver = Box::new(PretendDriver { new_firmware: Some("2".into()), fail: None, trouble: false, seen: seen.clone(), step_time: Duration::ZERO });
        j.seen = Box::new(TwoNow(PretendSeen { seen: seen.clone() }));
        let out = run(j, &ui);
        failed_safely(&cache, &ui, &out, Fail::TwoAtOnce);
        assert!(seen.lock().unwrap().is_none(), "the pretend device was never updated");
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn unplugging_before_the_device_is_reached_stops_safely() {
        let cache = tmp("unplug");
        for after in [0, 2] {
            let ui = Recorder::default();
            let mut j = job(&cache, Some("2"), None);
            let seen = Arc::new(Mutex::new(None));
            j.driver = Box::new(PretendDriver { new_firmware: Some("2".into()), fail: None, trouble: false, seen: seen.clone(), step_time: Duration::ZERO });
            j.seen = Box::new(GoneAfter { looks: Default::default(), after, inner: PretendSeen { seen: seen.clone() } });
            let out = run(j, &ui);
            failed_safely(&cache, &ui, &out, Fail::Unplugged);
            assert!(seen.lock().unwrap().is_none(), "the pretend device was never updated");
            assert_eq!(ui.steps.lock().unwrap().contains(&Step::Start), after > 0, "unplugged {} Beacn's app started", if after > 0 { "after" } else { "before" });
        }
        assert_eq!(
            Fail::Unplugged.message("Mic"),
            "Your Mic was unplugged, so the update stopped. Nothing was changed. Plug it back in and try again."
        );
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn a_model_the_updater_doesnt_know_gets_plain_words() {
        let words = Fail::WrongModel.message("Beacn Something");
        assert_eq!(words, "Lantern Audio can't update this device, so it didn't start. Nothing was changed.");
    }

    /// A good backup, as the backup feature saves it, for the job's target.
    fn good_backup(parent: &Path, t: &Target) -> Result<PathBuf, String> {
        fs::create_dir_all(parent).unwrap();
        let bt = crate::firmware_backup::Target { id: t.device_id.clone(), kind: t.kind, firmware: t.firmware.clone() };
        let image = vec![7u8; 8 * 1024];
        let info = crate::firmware_backup::BackupInfo::new(&bt, &image, true, &crate::firmware_backup::now_utc());
        crate::firmware_backup::save(parent, &image, &info).map_err(|e| e.to_string())
    }

    #[test]
    fn a_fresh_checked_backup_comes_first_and_the_window_hears_where() {
        let cache = tmp("goodbackup");
        let parent = cache.join("backups");
        let mut j = job(&cache, Some("1.4.0.0"), None);
        let p2 = parent.clone();
        j.backup = BeforeUpdate::Backup(Box::new(move |t, _| good_backup(&p2, t)));
        let ui = Recorder::default();
        assert_eq!(run(j, &ui), Outcome::Updated("1.4.0.0".into()));
        let steps = ui.steps.lock().unwrap().clone();
        assert_eq!(&steps[..3], &[Step::Ready, Step::Backup, Step::Helper], "the backup comes before any download");
        let at = ui.backed.lock().unwrap().clone().expect("told where the backup is");
        assert!(at.starts_with(&parent) && crate::firmware_backup::verify(&at).is_ok());
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn a_backup_that_doesnt_check_out_stops_before_anything_is_downloaded() {
        type Bad = fn(&Path, &Target) -> PathBuf;
        let cases: [(&str, Bad); 4] = [
            // Not a backup at all.
            ("empty", |p, _| {
                let d = p.join("empty");
                fs::create_dir_all(&d).unwrap();
                d
            }),
            // Its firmware file changed after it was saved.
            ("changed", |p, t| {
                let d = good_backup(p, t).unwrap();
                fs::write(d.join(crate::firmware_backup::IMAGE_FILE), vec![1u8; 8 * 1024]).unwrap();
                d
            }),
            // A backup of other firmware than the device has.
            ("other firmware", |p, t| {
                let mut other = t.clone();
                other.firmware = "9.9.9.9".into();
                good_backup(p, &other).unwrap()
            }),
            // An old backup, not one made just now.
            ("old", |p, t| {
                let d = good_backup(p, t).unwrap();
                let f = d.join(crate::firmware_backup::IMAGE_FILE);
                assert!(Command::new("touch").args(["-d", "2026-01-01 00:00"]).arg(&f).status().unwrap().success());
                d
            }),
        ];
        for (name, bad) in cases {
            let cache = tmp(&format!("badbackup-{}", name.replace(' ', "-")));
            let mut j = job(&cache, Some("1.4.0.0"), None);
            let p = cache.join("backups");
            j.backup = BeforeUpdate::Backup(Box::new(move |t, _| Ok(bad(&p, t))));
            let ui = Recorder::default();
            let out = run(j, &ui);
            assert!(matches!(&out, Outcome::Failed(Fail::Backup(_))), "{name}: {out:?}");
            assert!(out.message("Mic").contains("Nothing was changed"), "{name}");
            let steps = ui.steps.lock().unwrap().clone();
            assert!(!steps.contains(&Step::Helper) && !steps.contains(&Step::Download), "{name}: {steps:?}");
            fs::remove_dir_all(&cache).unwrap();
        }
    }

    /// The device list: gone after the backup (or never back).
    struct Gone;
    impl SeenAfter for Gone {
        fn wait_for(&self, _: &str, _: &str, _: Duration, _: &dyn Fn() -> bool) -> Option<String> {
            None
        }
        fn present(&self, _: &str) -> bool {
            false
        }
        fn serials(&self) -> Vec<String> {
            vec!["OTHERSERIAL9".into()]
        }
    }

    #[test]
    fn a_device_that_doesnt_come_back_after_its_backup_isnt_updated() {
        let cache = tmp("backupgone");
        let mut j = job(&cache, Some("1.4.0.0"), None);
        let p = cache.join("backups");
        j.backup = BeforeUpdate::Backup(Box::new(move |t, _| good_backup(&p, t)));
        j.seen = Box::new(Gone);
        let ui = Recorder::default();
        assert_eq!(run(j, &ui), Outcome::Failed(Fail::BackupNotBack));
        assert!(!ui.steps.lock().unwrap().contains(&Step::Helper));
        assert!(Fail::BackupNotBack.message("Mic").contains("wasn't changed"));
        fs::remove_dir_all(&cache).unwrap();
    }

    /// Says it's writing, then tries every way of cutting the update short:
    /// it asks whether to stop, looks for the device (which is gone), notes
    /// what it saw and fails.
    struct BreaksWhileWriting {
        saw: Arc<Mutex<Vec<String>>>,
        gone: Arc<AtomicBool>,
    }

    impl Driver for BreaksWhileWriting {
        fn run(&mut self, env: &DriverEnv, ui: &dyn Progress) -> Result<DriverEnd, Option<Fail>> {
            ui.step(Step::Start);
            fs::write(env.work.join("darling.log"), "started\n").unwrap();
            ui.step(Step::Update);
            // The device drops off the bus as it restarts.
            self.gone.store(true, Ordering::SeqCst);
            let mut saw = self.saw.lock().unwrap();
            saw.push(format!("writing flag {}", env.writing.load(Ordering::SeqCst)));
            saw.push(format!("stop allowed {}", ui.cancelled()));
            saw.push(format!("device there {}", env.seen.present(&env.target.serial)));
            Err(Some(Fail::Helper("Beacn's app closed".into())))
        }
    }

    /// There until the flag says it has gone.
    struct GoesAway(Arc<AtomicBool>);
    impl SeenAfter for GoesAway {
        fn wait_for(&self, _: &str, _: &str, _: Duration, _: &dyn Fn() -> bool) -> Option<String> {
            None
        }
        fn present(&self, _: &str) -> bool {
            !self.0.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn once_writing_begins_nothing_cuts_it_short_or_says_nothing_changed() {
        let cache = tmp("writing");
        let mut j = job(&cache, None, None);
        let saw = Arc::new(Mutex::new(Vec::new()));
        let gone = Arc::new(AtomicBool::new(false));
        j.driver = Box::new(BreaksWhileWriting { saw: saw.clone(), gone: gone.clone() });
        j.seen = Box::new(GoesAway(gone));
        // Stop is pressed the moment writing begins.
        let ui = Recorder { cancel_at: Some(Step::Update), ..Recorder::default() };
        let out = run(j, &ui);
        assert!(matches!(&out, Outcome::Failed(Fail::Interrupted(_))), "{out:?}");
        assert_eq!(*saw.lock().unwrap(), vec!["writing flag true", "stop allowed false", "device there true"]);
        let steps = ui.steps.lock().unwrap().clone();
        assert!(steps.ends_with(&[Step::Update, Step::Check, Step::Clean]), "the device is still checked: {steps:?}");
        for f in [Fail::Interrupted("x".into()), Fail::NotBack, Fail::Unchanged("1.2.0.0".into())] {
            let words = f.message("Mic");
            assert!(!words.contains("Nothing was changed") && !words.contains("nothing was changed"), "{f:?}: {words}");
        }
        assert!(Fail::Interrupted("x".into()).message("Mic").contains("Keep it plugged in"));
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn the_look_only_run_without_a_backup_is_stopped_if_it_tries_to_write() {
        let cache = tmp("lookonly");
        let mut j = job(&cache, None, None);
        let saw = Arc::new(Mutex::new(Vec::new()));
        j.driver = Box::new(BreaksWhileWriting { saw: saw.clone(), gone: Arc::default() });
        j.backup = BeforeUpdate::Skip(SkipBackup::look_only());
        let ui = Recorder::default();
        let out = run(j, &ui);
        assert!(!matches!(out, Outcome::Updated(_)), "{out:?}");
        let saw = saw.lock().unwrap().clone();
        assert_eq!(saw[0], "writing flag false");
        assert_eq!(saw[1], "stop allowed true", "told to stop");
        assert!(!ui.steps.lock().unwrap().contains(&Step::Update));
        fs::remove_dir_all(&cache).unwrap();
    }

    /// Writes a log full of private words, then fails before writing.
    struct LogsAndFails;
    impl Driver for LogsAndFails {
        fn run(&mut self, env: &DriverEnv, ui: &dyn Progress) -> Result<DriverEnd, Option<Fail>> {
            ui.step(Step::Start);
            let home = std::env::var("HOME").unwrap_or_default();
            let user = std::env::var("USER").unwrap_or_default();
            let text = format!("found device PRETEND1 at {home}/x\nalso pretend1 and OTHERSERIAL9\nuser {user}\nnothing more\n");
            fs::write(env.work.join("darling.log"), text).unwrap();
            fs::write(env.work.join("installer.pkg"), b"a download").unwrap();
            Err(Some(Fail::Helper("Beacn's app closed while starting".into())))
        }
    }

    #[test]
    fn a_failed_update_keeps_its_log_outside_the_work_folder_without_serials_or_names() {
        let cache = tmp("keeplog");
        let logs = cache.join("logs");
        let mut j = job(&cache, None, None);
        j.driver = Box::new(LogsAndFails);
        j.log_dir = Some(logs.clone());
        j.seen = Box::new(PresentWith);
        let ui = Recorder::default();
        let out = run(j, &ui);
        assert!(matches!(out, Outcome::Failed(Fail::Helper(_))), "{out:?}");
        assert!(!cache.join("lantern-audio/firmware-update").exists(), "the work folder and its downloads are gone");
        let kept = ui.kept.lock().unwrap().clone().expect("the window hears where the log is");
        assert!(kept.starts_with(&logs));
        let text = fs::read_to_string(&kept).unwrap();
        assert!(text.contains("nothing more"), "{text}");
        for private in ["PRETEND1", "pretend1", "OTHERSERIAL9"] {
            assert!(!text.contains(private), "{private} left in: {text}");
        }
        if let Ok(home) = std::env::var("HOME")
            && home.len() > 3
        {
            assert!(!text.contains(&home), "{text}");
        }
        if let Ok(user) = std::env::var("USER")
            && user.len() >= 3
        {
            assert!(!text.to_lowercase().contains(&user.to_lowercase()), "{text}");
        }
        assert_eq!(fs::metadata(&kept).unwrap().permissions().mode() & 0o777, 0o600);
        fs::remove_dir_all(&cache).unwrap();
    }

    /// A long log is kept from a whole line on: a serial cut in two where
    /// the kept part starts can't slip past the scrub.
    #[test]
    fn a_long_log_never_keeps_the_end_of_a_cut_serial() {
        let cache = tmp("cutlog");
        let log = cache.join("darling.log");
        let mut text = format!("{}\nSERIALXYZ123\n", "A".repeat(100));
        text.push_str(&"B".repeat(KEEP_LOG_BYTES - 9));
        fs::write(&log, &text).unwrap();
        let kept = keep_log(&log, &cache.join("logs"), &["SERIALXYZ123".into()]).unwrap().unwrap();
        let out = fs::read_to_string(&kept).unwrap();
        assert!(!out.contains("XYZ") && !out.contains("123"), "{}", &out[..80]);
        assert!(out.starts_with("[the start of the log was left out]\nBBB"));
        fs::remove_dir_all(&cache).unwrap();
    }

    /// There, and knows another device's serial too.
    struct PresentWith;
    impl SeenAfter for PresentWith {
        fn wait_for(&self, _: &str, _: &str, _: Duration, _: &dyn Fn() -> bool) -> Option<String> {
            None
        }
        fn serials(&self) -> Vec<String> {
            vec!["OTHERSERIAL9".into()]
        }
    }

    #[test]
    fn a_good_update_keeps_no_log_and_only_five_logs_are_kept() {
        let cache = tmp("nolog");
        let mut j = job(&cache, Some("1.4.0.0"), None);
        j.log_dir = Some(cache.join("logs"));
        let ui = Recorder::default();
        assert_eq!(run(j, &ui), Outcome::Updated("1.4.0.0".into()));
        assert!(ui.kept.lock().unwrap().is_none() && !cache.join("logs").exists());
        let log = cache.join("darling.log");
        fs::write(&log, "x\n").unwrap();
        for _ in 0..8 {
            keep_log(&log, &cache.join("logs"), &[]).unwrap().unwrap();
        }
        assert_eq!(fs::read_dir(cache.join("logs")).unwrap().count(), KEEP_LOGS);
        assert_eq!(keep_log(&cache.join("missing.log"), &cache.join("logs"), &[]).unwrap(), None);
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn scrubbing_ignores_case_and_takes_longer_words_first() {
        let words = vec![("ABC123XYZ".to_string(), "[serial]"), ("/home/joe".to_string(), "~")];
        let out = scrub("abc123xyz at /home/joe/x and ABC123XYZ", &words);
        assert_eq!(out, "[serial] at ~/x and [serial]");
        assert!(private_words(&["ab".into()]).iter().all(|(w, _)| w != "ab"), "too short to replace safely");
    }

    #[test]
    fn beacns_installer_is_pinned_to_one_exact_file() {
        let want = BEACN_MAC_INSTALLER.sha256.expect("pinned");
        assert!(want.len() == 64 && want.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert!(BEACN_MAC_INSTALLER.url.contains("1.4.5.6"), "the fingerprint is for this one version");
        let cache = tmp("pinned");
        let f = cache.join("installer.pkg");
        fs::write(&f, vec![0u8; (50 << 20) + 1]).unwrap();
        assert_eq!(check_download(&BEACN_MAC_INSTALLER, &f), Err(Some(Fail::NotExpected("fingerprint doesn't match".into()))));
        fs::remove_dir_all(&cache).unwrap();
    }
}

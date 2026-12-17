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
//! 2. Save a copy of the current firmware (the backup feature's job; this
//!    file only calls it).
//! 3. Download the update helper (our Darling kit) and check it against the
//!    fingerprint built into Lantern Audio.
//! 4. Download Beacn's Mac installer from Beacn's public download address,
//!    check it's the installer it should be, and copy only the app out of it.
//! 5. Start the app in the helper on a screen nobody sees, have it update
//!    the device, and follow along (see [`Driver`]).
//! 6. Watch for the device to come back and check its firmware version
//!    with Lantern's own code.
//! 7. Delete everything that was downloaded.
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
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Set while an update is talking to a device. Lantern's own USB code
/// leaves devices alone meanwhile, so the two never fight over one.
pub static UPDATING: AtomicBool = AtomicBool::new(false);

/// True while an update has a device. See [`UPDATING`].
pub fn updating() -> bool {
    UPDATING.load(Ordering::SeqCst)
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
            Fail::Busy => "Another firmware job is running. Wait for it to finish, then try again. Nothing was changed.".into(),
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
    Cancelled,
    Failed(Fail),
}

impl Outcome {
    pub fn key(&self) -> &'static str {
        match self {
            Outcome::Updated(_) => "updated",
            Outcome::UpToDate => "uptodate",
            Outcome::Cancelled => "cancelled",
            Outcome::Failed(_) => "failed",
        }
    }

    pub fn message(&self, device: &str) -> String {
        match self {
            Outcome::Updated(v) => format!("Done. Your {device} now has firmware {v}."),
            Outcome::UpToDate => format!("Your {device} already has the newest firmware."),
            Outcome::Cancelled => "Stopped. Nothing was changed.".into(),
            Outcome::Failed(f) => f.message(device),
        }
    }
}

/// The device being updated.
#[derive(Clone, Debug)]
pub struct Target {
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
    /// helper kit). Beacn replaces its installer under the same address, so
    /// its download is checked by kind and content instead.
    pub sha256: Option<&'static str>,
}

/// Hosts downloads may come from (redirects included are checked by curl's
/// https-only rule; these are where a download may start).
pub const ALLOWED_HOSTS: [&str; 2] = ["beacn-mac-app-public-download.s3.us-west-1.amazonaws.com", "github.com"];

/// Beacn's Mac installer, from Beacn's public downloads page.
pub const BEACN_MAC_INSTALLER: Download = Download {
    url: "https://beacn-mac-app-public-download.s3.us-west-1.amazonaws.com/BEACN+Installer+1.4.5.6.pkg",
    min_size: 50 << 20,
    max_size: 1 << 30,
    sha256: None,
};

/// Our helper kit. Not published yet: until it is, the button says updates
/// aren't ready and changes nothing.
pub const HELPER_KIT: Option<Download> = None;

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
}

/// How the driver's part ended.
#[derive(Debug, PartialEq)]
pub enum DriverEnd {
    /// Beacn's app said it finished updating.
    Updated,
    /// Beacn's app had nothing newer.
    UpToDate,
}

/// What a driver tells the window as it goes.
pub trait Progress {
    fn step(&self, step: Step);
    /// Share of the current step done, or None while there's no telling.
    fn progress(&self, share: Option<f64>);
    fn cancelled(&self) -> bool;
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
            ui.progress(Some(i as f64 / 5.0));
            std::thread::sleep(self.step_time);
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
pub trait SeenAfter: Send {
    fn wait_for(&self, serial: &str, before: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> Option<String>;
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
    pub fetcher: Box<dyn Fetcher>,
    pub driver: Box<dyn Driver>,
    pub seen: Box<dyn SeenAfter>,
    /// Saves a copy of the current firmware first (the backup feature).
    /// None skips that step.
    pub backup: Option<Box<dyn FnOnce(&Target) -> Result<(), String> + Send>>,
    /// How long to wait for the device to come back.
    pub back_within: Duration,
}

/// Clears [`UPDATING`] however the update ends.
struct Holding;

impl Holding {
    fn take() -> Holding {
        UPDATING.store(true, Ordering::SeqCst);
        Holding
    }
}

impl Drop for Holding {
    fn drop(&mut self) {
        UPDATING.store(false, Ordering::SeqCst);
    }
}

/// Run one update from start to finish. Always cleans up.
pub fn run(job: Job, ui: &dyn Progress) -> Outcome {
    ui.step(Step::Ready);
    ui.progress(None);
    let work = match WorkDir::fresh(&job.cache) {
        Ok(w) => w,
        Err(e) => return Outcome::Failed(Fail::from_io(&e)),
    };
    let outcome = run_in(job, &work.path, ui);
    ui.step(Step::Clean);
    ui.progress(None);
    drop(work);
    outcome
}

fn run_in(mut job: Job, work: &Path, ui: &dyn Progress) -> Outcome {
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
    let Some(kit_download) = job.kit.clone() else { return Outcome::Failed(Fail::HelperNotReady) };
    if let Some(backup) = job.backup.take() {
        ui.step(Step::Backup);
        ui.progress(None);
        if let Err(e) = backup(&job.target) {
            return Outcome::Failed(Fail::Backup(e));
        }
    }
    if cancelled() {
        return Outcome::Cancelled;
    }

    ui.step(Step::Helper);
    let kit_file = work.join("helper.cpio.gz");
    stop!(job.fetcher.fetch(&kit_download, &kit_file, &|p| ui.progress(Some(p * 0.8)), &cancelled));
    let kit = work.join("helper");
    stop!(fs::create_dir(&kit).map_err(|e| Some(Fail::from_io(&e))));
    stop!(fs::File::open(&kit_file).map_err(|e| Some(Fail::from_io(&e))).and_then(|f| fw_unpack::extract_cpio_gz(f, "lantern-darling", &kit, Limits::KIT, &cancelled).map_err(Fail::from_unpack)));
    let _ = fs::remove_file(&kit_file);
    let kit = kit.join("lantern-darling");

    ui.step(Step::Download);
    let pkg = work.join("installer.pkg");
    stop!(job.fetcher.fetch(&job.installer, &pkg, &|p| ui.progress(Some(p)), &cancelled));

    ui.step(Step::Unpack);
    let unpacked = work.join("installer");
    stop!(fs::create_dir(&unpacked).map_err(|e| Some(Fail::from_io(&e))));
    let app = stop!(fw_unpack::extract_beacn_app(&pkg, &unpacked, &|p| ui.progress(Some(p)), &cancelled).map_err(Fail::from_unpack));
    // The installer is about 250 MB and isn't needed any more.
    let _ = fs::remove_file(&pkg);
    if cancelled() {
        return Outcome::Cancelled;
    }

    let _holding = Holding::take();
    let env = DriverEnv { work, kit: &kit, app: &app, target: &job.target };
    let end = stop!(job.driver.run(&env, ui));
    if end == DriverEnd::UpToDate {
        return Outcome::UpToDate;
    }
    drop(_holding);

    ui.step(Step::Check);
    ui.progress(None);
    // Past the point of stopping: the check always runs to the end.
    match job.seen.wait_for(&job.target.serial, &job.target.firmware, job.back_within, &|| false) {
        None => Outcome::Failed(Fail::NotBack),
        Some(v) if v == job.target.firmware => Outcome::Failed(Fail::Unchanged(v)),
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
            fetcher: Box::new(fetcher),
            driver: Box::new(PretendDriver { new_firmware: new.map(String::from), fail, seen: seen.clone(), step_time: Duration::ZERO }),
            seen: Box::new(PretendSeen { seen }),
            backup: None,
            back_within: Duration::from_millis(300),
        }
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
    fn without_a_published_helper_nothing_is_downloaded() {
        let cache = tmp("nokit");
        let mut j = job(&cache, Some("2"), None);
        j.kit = None;
        j.fetcher = Box::new(PretendFetcher { files: vec![], offline: true });
        let ui = Recorder::default();
        assert_eq!(run(j, &ui), Outcome::Failed(Fail::HelperNotReady));
        assert_eq!(ui.steps.lock().unwrap().clone(), vec![Step::Ready, Step::Clean]);
        assert!(HELPER_KIT.is_none(), "publishing the helper is Fett's decision");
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
        j.backup = Some(Box::new(|_| Err("no room".into())));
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
        std::os::unix::fs::symlink(&keep, w.join("old/link")).unwrap();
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
}

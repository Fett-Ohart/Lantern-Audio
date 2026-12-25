// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! `FirmwareBackup`, the QML singleton behind the Devices page's firmware
//! backup panel. The work is in `firmware_backup.rs`; this only asks for a
//! folder, runs the read and save off the window's thread, and says how it
//! went in plain words. The backup only reads, and (experimental) switches a
//! device into its firmware mode and back through `firmware_switch.rs`.
//! Putting a backup back (`firmware_restore.rs`) is the one thing here that
//! writes: always behind a confirm step, and for real gear only after the
//! person turns it on through three warnings, until Lantern Audio closes.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// True while a backup is being read and saved.
        #[qproperty(bool, busy)]
        /// The device the last outcome is about.
        #[qproperty(QString, for_id)]
        /// "" before any, "saved", "failed", "stuck" (the device didn't come
        /// back from firmware mode by itself; a backup may still have been
        /// saved), "checked", "badbackup" or "cancelled". Putting a backup
        /// back adds "confirm" (waiting for the person's yes), "restored",
        /// "already", "unchecked" (written, couldn't be read back),
        /// "restorefailed" and "leftinmode" (stopped part way, waiting in
        /// firmware mode for Try again).
        #[qproperty(QString, outcome)]
        /// While busy: "switching", "reading1", "reading2", "writing",
        /// "returning", "checking" or "" (getting ready, saving).
        #[qproperty(QString, stage)]
        /// While writing: how far, 0 to 100.
        #[qproperty(i32, percent)]
        /// The job running, or the last outcome, is about putting a backup
        /// back (the window shows it under that part).
        #[qproperty(bool, restoring)]
        /// A put-back stopped part way and can be tried again.
        #[qproperty(bool, can_try_again)]
        /// Putting backups back on real gear is turned on (only until
        /// Lantern Audio closes).
        #[qproperty(bool, real_restore_on)]
        /// What to tell the person about it.
        #[qproperty(QString, note)]
        /// The saved (or checked) backup's folder name, without the path.
        #[qproperty(QString, folder_name)]
        type FirmwareBackup = super::FirmwareBackupRust;

        /// Where backup stands for a device, as JSON `{state, text}`:
        /// state "ready", "experimental", "noread", "pretend" or "gone", and for real gear a bug-report line ("report").
        #[qinvokable]
        fn readiness(self: &FirmwareBackup, id: &QString, kind: &QString, firmware: &QString) -> QString;

        /// Ask for a folder, then read the device's firmware and save a
        /// backup there.
        #[qinvokable]
        fn back_up(self: Pin<&mut FirmwareBackup>, id: &QString, kind: &QString, firmware: &QString);

        /// Ask for a backup folder and check it (for this model when `kind`
        /// is given).
        #[qinvokable]
        fn check_backup(self: Pin<&mut FirmwareBackup>, id: &QString, kind: &QString);

        /// Self-test only: back up into, or check, a folder given here.
        #[qinvokable]
        fn back_up_to(self: Pin<&mut FirmwareBackup>, id: &QString, kind: &QString, firmware: &QString, folder: &QString);

        #[qinvokable]
        fn check_backup_at(self: Pin<&mut FirmwareBackup>, id: &QString, kind: &QString, folder: &QString);

        /// Hide the last outcome.
        #[qinvokable]
        fn clear(self: Pin<&mut FirmwareBackup>);

        /// Ask for a backup folder to put back on a device, check it, and
        /// ask the person to confirm (outcome "confirm").
        #[qinvokable]
        fn choose_restore(self: Pin<&mut FirmwareBackup>, id: &QString, kind: &QString, firmware: &QString);

        /// Self-test only: the same with a folder given here.
        #[qinvokable]
        fn choose_restore_at(self: Pin<&mut FirmwareBackup>, id: &QString, kind: &QString, firmware: &QString, folder: &QString);

        /// The person said yes: put the checked backup back.
        #[qinvokable]
        fn confirm_restore(self: Pin<&mut FirmwareBackup>);

        /// The person said no.
        #[qinvokable]
        fn cancel_restore(self: Pin<&mut FirmwareBackup>);

        /// Try a put-back again that stopped part way.
        #[qinvokable]
        fn try_again(self: Pin<&mut FirmwareBackup>);

        /// Turn putting backups back on real gear on or off. Only after the
        /// window's three warnings; it lasts until Lantern Audio closes.
        #[qinvokable]
        fn unlock_real_restore(self: Pin<&mut FirmwareBackup>, on: bool);

        /// Stop a backup part way. A device in firmware mode is still
        /// brought back.
        #[qinvokable]
        fn stop(self: Pin<&mut FirmwareBackup>);

        /// Self-test only: unplug a stuck simulated device and plug it back
        /// in.
        #[qinvokable]
        fn sim_power_cycle(self: Pin<&mut FirmwareBackup>, serial: &QString) -> bool;

        /// Self-test only: put a made-up firmware (never real) on a
        /// simulated device, as if it had been updated (it's plugged in
        /// again, so it shows its new version).
        #[qinvokable]
        fn sim_load_firmware(self: Pin<&mut FirmwareBackup>, serial: &QString, seed: i32) -> bool;

        /// Self-test only: a checksum of what's on a simulated device.
        #[qinvokable]
        fn sim_firmware_sum(self: &FirmwareBackup, serial: &QString) -> QString;

        /// Self-test only: take a simulated device's faults away, even while
        /// it waits in firmware mode.
        #[qinvokable]
        fn sim_clear_faults(self: Pin<&mut FirmwareBackup>, serial: &QString) -> bool;
    }

    impl cxx_qt::Threading for FirmwareBackup {}
}

use crate::device_api::DeviceKind;
use crate::firmware_backup::{self as fw, BackupError, BackupInfo, Route, Target};
use crate::firmware_restore::{self as rs, Restored, RestoreOutcome};
use crate::firmware_switch::{self as sw, Back, Spot, Stage};
use core::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct FirmwareBackupRust {
    busy: bool,
    for_id: QString,
    outcome: QString,
    note: QString,
    folder_name: QString,
    stage: QString,
    percent: i32,
    can_try_again: bool,
    real_restore_on: bool,
    restoring: bool,
    stop_flag: Arc<AtomicBool>,
    /// The checked backup waiting to be put back (after "confirm"), or the
    /// one to try again.
    job: Option<RestoreJob>,
}

/// A backup to put back, already checked.
#[derive(Clone)]
struct RestoreJob {
    target: Target,
    folder: PathBuf,
    image: Vec<u8>,
    version: String,
    simulated: bool,
    /// Where the device was (kept for Try again, when it may only show in
    /// firmware mode).
    spot: Spot,
    /// What was on it was already saved (a second try mustn't save the half
    /// firmware over it).
    kept: Option<String>,
}

fn selftest() -> bool {
    std::env::var_os("LANTERN_SELFTEST").is_some()
}

use fw::SYS_USB;

fn target(id: &QString, kind: &QString, firmware: &QString) -> Option<Target> {
    let code = kind.to_string();
    let kind = DeviceKind::ALL.into_iter().find(|k| k.code() == code)?;
    Some(Target { id: id.to_string(), kind, firmware: firmware.to_string() })
}

fn kind_of(kind: &QString) -> Option<DeviceKind> {
    let code = kind.to_string();
    DeviceKind::ALL.into_iter().find(|k| k.code() == code)
}

/// Switch into firmware mode if needed, read twice, come back, save, check
/// back. Runs on a worker thread.
fn run(t: &Target, folder: &Path, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(Stage)) -> (Result<PathBuf, BackupError>, Back) {
    run_with(t, folder, stop, progress, false)
}

/// `run`; `held` says the caller already holds the one-firmware-job flag
/// (the updater does, for its whole run).
fn run_with(t: &Target, folder: &Path, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(Stage), held: bool) -> (Result<PathBuf, BackupError>, Back) {
    let spot = match fw::spot_for(t) {
        Ok(s) => s,
        Err(e) => return (Err(e), Back::Untouched),
    };
    let expected = fw::expected_size(t);
    let simulated = matches!(fw::route(&t.id), Route::Simulated(_));
    let out = match (simulated, held) {
        (true, false) => sw::read_twice(&mut sw::SimUsb, &spot, stop, progress),
        (true, true) => sw::read_twice_held(&mut sw::SimUsb, &spot, stop, progress),
        (false, false) => sw::read_twice(&mut sw::SysUsb::new(), &spot, stop, progress),
        (false, true) => sw::read_twice_held(&mut sw::SysUsb::new(), &spot, stop, progress),
    };
    let saved = out.reads.and_then(|(a, b)| fw::check_pair(a, b, expected)).and_then(|image| {
        let info = BackupInfo::new(t, &image, simulated, &fw::now_utc());
        fw::save(folder, &image, &info)
    });
    (saved, out.back)
}

/// The firmware updater's backup, made before anything else: the same
/// read as the Back up button (switch, read twice, compare, come back,
/// save, read back from disk) into a new folder inside `parent`. Only for
/// the updater, which already holds the one-firmware-job flag. Refuses
/// when the device didn't come back to normal afterwards.
pub(crate) fn backup_for_update(id: &str, kind: DeviceKind, firmware: &str, parent: &Path, stop: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    let t = Target { id: id.to_string(), kind, firmware: firmware.to_string() };
    match fw::route(&t.id) {
        Route::Pretend => return Err(BackupError::Pretend.to_string()),
        Route::Unknown => return Err(BackupError::Unplugged.to_string()),
        Route::Real { .. } => {
            let r = fw::readiness(&t, Path::new(SYS_USB));
            if r.state != "experimental" {
                return Err(r.text);
            }
        }
        Route::Simulated(_) => {}
    }
    std::fs::create_dir_all(parent).map_err(|e| format!("the backups folder couldn't be made: {e}"))?;
    let _ = std::fs::set_permissions(parent, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let (result, back) = run_with(&t, parent, stop, &mut |_| {}, true);
    match (result, back) {
        (Ok(path), Back::Normal | Back::Untouched) => Ok(path),
        (Ok(_), other) => Err(back_message(&t, other).trim().to_string()),
        (Err(e), _) => Err(e.to_string()),
    }
}

fn saved_message(t: &Target, path: &Path) -> String {
    let fake = if matches!(fw::route(&t.id), Route::Simulated(_)) { " It's a made-up test image from a simulated device, not real firmware." } else { "" };
    let where_ = path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let where_ = if where_.is_empty() { String::new() } else { format!(" in {where_}") };
    format!("Saved a checked copy of your {}'s firmware{where_}, with its checksum and an info file.{fake} Keep it on your own computer; it's for you only.", t.kind.label())
}

/// One sentence on where the device ended up, if it was switched.
fn back_message(t: &Target, back: Back) -> String {
    let label = t.kind.label();
    match back {
        Back::Untouched => String::new(),
        Back::Normal => format!(" Your {label} is back to normal."),
        Back::AsFound => format!(" Your {label} was already in its firmware mode, so it was left that way."),
        Back::Stuck => format!(" Your {label} didn't come back from its firmware mode by itself. Unplug it, wait a few seconds and plug it back in. Nothing on it was changed."),
        Back::LeftInFirmwareMode => format!(" Your {label} was left in its firmware mode."),
    }
}

/// The outcome and note for a finished backup.
fn outcome_of(t: &Target, result: &Result<PathBuf, BackupError>, back: Back) -> (&'static str, String, String) {
    let tail = back_message(t, back);
    let stuck = back == Back::Stuck;
    match result {
        Ok(path) => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            (if stuck { "stuck" } else { "saved" }, format!("{}{tail}", saved_message(t, path)), name)
        }
        Err(BackupError::Cancelled) => (if stuck { "stuck" } else { "cancelled" }, format!("{}{tail}", BackupError::Cancelled), String::new()),
        Err(e) => (if stuck { "stuck" } else { "failed" }, format!("{e}{tail}"), String::new()),
    }
}

fn stage_code(s: Stage) -> &'static str {
    match s {
        Stage::Switching => "switching",
        Stage::Reading(1) => "reading1",
        Stage::Reading(_) => "reading2",
        Stage::Writing(_) => "writing",
        Stage::Returning => "returning",
        Stage::Checking => "checking",
    }
}

impl qobject::FirmwareBackup {
    pub fn readiness(&self, id: &QString, kind: &QString, firmware: &QString) -> QString {
        let t = target(id, kind, firmware);
        let r = match &t {
            Some(t) => fw::readiness(t, Path::new(SYS_USB)),
            None => fw::Readiness { state: "gone", text: BackupError::Unplugged.to_string(), report: String::new() },
        };
        // "ready", "locked" (real gear, not turned on) or "no".
        let restore = match (r.state, t.map(|t| fw::route(&t.id))) {
            ("ready" | "experimental", Some(Route::Simulated(_))) => "ready",
            ("ready" | "experimental", Some(Route::Real { .. })) => {
                if fw::real_writes_unlocked() {
                    "ready"
                } else {
                    "locked"
                }
            }
            _ => "no",
        };
        QString::from(&serde_json::json!({ "state": r.state, "text": r.text, "report": r.report, "restore": restore }).to_string())
    }

    fn finish(mut self: Pin<&mut Self>, id: &str, outcome: &str, note: &str, folder: &str) {
        self.as_mut().set_for_id(QString::from(id));
        self.as_mut().set_folder_name(QString::from(folder));
        self.as_mut().set_note(QString::from(&crate::lang::t(note)));
        self.as_mut().set_outcome(QString::from(outcome));
    }

    /// The same as `finish`, for putting a backup back.
    fn restore_said(mut self: Pin<&mut Self>, id: &str, outcome: &str, note: &str, folder: &str) {
        self.as_mut().set_restoring(true);
        self.finish(id, outcome, note, folder);
    }

    fn start(mut self: Pin<&mut Self>, t: Target, folder: PathBuf) {
        if *self.busy() {
            return;
        }
        self.as_mut().set_restoring(false);
        if sw::device_in_firmware_mode() {
            return self.as_mut().finish(&t.id, "failed", "Another firmware job is running. Wait for it to finish, then try again.", "");
        }
        // Say which device first, so the page knows what it's holding on to
        // when it hears the backup has started.
        self.as_mut().finish(&t.id, "", "", "");
        self.as_mut().set_stage(QString::default());
        self.as_mut().set_restoring(false);
        self.as_mut().set_busy(true);
        let stop_flag = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().get_mut().stop_flag = stop_flag.clone();
        let qt = self.qt_thread();
        let spawned = std::thread::Builder::new().name("lantern-firmware-backup".into()).spawn(move || {
            let tell = qt.clone();
            let mut progress = move |s: Stage| {
                let code = stage_code(s);
                let _ = tell.queue(move |mut me| me.as_mut().set_stage(QString::from(code)));
            };
            let stop = || stop_flag.load(Ordering::SeqCst);
            let (result, back) = run(&t, &folder, &stop, &mut progress);
            let _ = qt.queue(move |mut me| {
                me.as_mut().set_busy(false);
                me.as_mut().set_stage(QString::default());
                let (outcome, note, name) = outcome_of(&t, &result, back);
                me.as_mut().finish(&t.id, outcome, &note, &name);
            });
        });
        if spawned.is_err() {
            self.as_mut().set_busy(false);
            let id = self.for_id().to_string();
            self.as_mut().finish(&id, "failed", "Lantern Audio couldn't start the backup. Try again.", "");
        }
    }

    pub fn stop(self: Pin<&mut Self>) {
        if *self.busy() {
            self.rust().stop_flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn sim_power_cycle(self: Pin<&mut Self>, serial: &QString) -> bool {
        selftest() && sw::SimUsb::power_cycle(&serial.to_string())
    }

    pub fn back_up(mut self: Pin<&mut Self>, id: &QString, kind: &QString, firmware: &QString) {
        let Some(t) = target(id, kind, firmware) else { return };
        if *self.busy() {
            return;
        }
        self.as_mut().set_restoring(false);
        // Say why it can't happen before asking for a folder, not after.
        match fw::route(&t.id) {
            Route::Pretend => return self.as_mut().finish(&t.id, "failed", &BackupError::Pretend.to_string(), ""),
            Route::Unknown => return self.as_mut().finish(&t.id, "failed", &BackupError::Unplugged.to_string(), ""),
            // Real gear (experimental): only when its USB details say it can
            // give its firmware back (in firmware mode, or after a switch).
            Route::Real { .. } => {
                let r = fw::readiness(&t, Path::new(SYS_USB));
                if r.state != "experimental" {
                    return self.as_mut().finish(&t.id, "failed", &r.text, "");
                }
            }
            Route::Simulated(_) => {}
        }
        match crate::pick_folder(&format!("Where should the {} firmware backup go?", t.kind.label())) {
            Some(folder) => self.start(t, folder),
            None => self.as_mut().finish(&t.id, "cancelled", "No backup was made.", ""),
        }
    }

    pub fn back_up_to(self: Pin<&mut Self>, id: &QString, kind: &QString, firmware: &QString, folder: &QString) {
        if !selftest() {
            return;
        }
        let Some(t) = target(id, kind, firmware) else { return };
        let folder = selftest_path(folder);
        // A folder picked in the app always exists; the self-test makes its own.
        let _ = std::fs::create_dir_all(&folder);
        self.start(t, folder);
    }

    fn check(mut self: Pin<&mut Self>, id: &QString, kind: &QString, folder: &Path) {
        self.as_mut().set_restoring(false);
        let result = match kind_of(kind) {
            Some(k) => fw::verify_for(folder, k),
            None => fw::verify(folder),
        };
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match result {
            Ok(info) => {
                let fake = if info.simulated { " It's a made-up test image, not real firmware." } else { "" };
                let note = format!(
                    "This backup checks out: a {} on firmware {}, saved {} UTC, and the firmware file is exactly as it was saved.{fake}",
                    info.kind.label(),
                    info.firmware,
                    info.saved_utc
                );
                self.as_mut().finish(&id.to_string(), "checked", &note, &name);
            }
            Err(e) => self.as_mut().finish(&id.to_string(), "badbackup", &e.to_string(), &name),
        }
    }

    pub fn check_backup(mut self: Pin<&mut Self>, id: &QString, kind: &QString) {
        if *self.busy() {
            return;
        }
        match crate::pick_folder("Pick a firmware backup folder to check") {
            Some(folder) => self.check(id, kind, &folder),
            None => {
                self.as_mut().set_restoring(false);
                self.as_mut().finish(&id.to_string(), "", "", "")
            }
        }
    }

    pub fn check_backup_at(self: Pin<&mut Self>, id: &QString, kind: &QString, folder: &QString) {
        if !selftest() {
            return;
        }
        self.check(id, kind, &selftest_path(folder));
    }

    pub fn clear(mut self: Pin<&mut Self>) {
        if !*self.busy() {
            self.as_mut().rust_mut().get_mut().job = None;
            self.as_mut().set_can_try_again(false);
            self.as_mut().set_restoring(false);
            self.as_mut().finish("", "", "", "");
        }
    }

    pub fn choose_restore(mut self: Pin<&mut Self>, id: &QString, kind: &QString, firmware: &QString) {
        let Some(t) = target(id, kind, firmware) else { return };
        if *self.busy() {
            return;
        }
        // Say why it can't happen before asking for a folder.
        if let Err(why) = restore_allowed(&t) {
            return self.as_mut().restore_said(&t.id, "restorefailed", &why, "");
        }
        match crate::pick_folder(&format!("Pick the {} firmware backup to put back", t.kind.label())) {
            Some(folder) => self.prepare_restore(t, folder),
            None => self.as_mut().restore_said(&t.id, "cancelled", &format!("Nothing was put on your {}.", t.kind.label()), ""),
        }
    }

    pub fn choose_restore_at(self: Pin<&mut Self>, id: &QString, kind: &QString, firmware: &QString, folder: &QString) {
        if !selftest() {
            return;
        }
        let Some(t) = target(id, kind, firmware) else { return };
        self.prepare_restore(t, selftest_path(folder));
    }

    /// Safeguard 1, then ask the person.
    fn prepare_restore(mut self: Pin<&mut Self>, t: Target, folder: PathBuf) {
        if *self.busy() {
            return;
        }
        self.as_mut().set_can_try_again(false);
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let checked = rs::check_backup(&t, &folder).and_then(|ok| fw::spot_for(&t).map(|spot| (ok, spot)));
        match checked {
            Ok(((info, image), spot)) => {
                let label = t.kind.label();
                let fake = if info.simulated { " (made-up test firmware)" } else { "" };
                let now = if t.firmware.is_empty() { String::new() } else { format!(" It has firmware {} now.", t.firmware) };
                let note = format!(
                    "Put firmware {}{fake} from {name} back on your {label}?{now} What's on it now is saved first, next to this backup. Don't unplug it or close Lantern Audio until this says it's done.",
                    info.firmware
                );
                let job = RestoreJob { simulated: info.simulated, version: info.firmware, target: t.clone(), folder, image, spot, kept: None };
                self.as_mut().rust_mut().get_mut().job = Some(job);
                self.as_mut().restore_said(&t.id, "confirm", &note, &name);
            }
            Err(e) => {
                self.as_mut().rust_mut().get_mut().job = None;
                self.as_mut().restore_said(&t.id, "restorefailed", &nothing_changed(&e, t.kind.label()), &name);
            }
        }
    }

    pub fn confirm_restore(mut self: Pin<&mut Self>) {
        if *self.busy() || self.outcome().to_string() != "confirm" {
            return;
        }
        let Some(job) = self.rust().job.clone() else { return };
        // Real gear may have been turned off since.
        if !job.simulated && !fw::real_writes_unlocked() {
            return self.as_mut().restore_said(&job.target.id, "restorefailed", &BackupError::RealWriteLocked.to_string(), "");
        }
        self.start_restore(job);
    }

    pub fn cancel_restore(mut self: Pin<&mut Self>) {
        if *self.busy() {
            return;
        }
        let Some(job) = self.as_mut().rust_mut().get_mut().job.take() else { return };
        self.as_mut().set_can_try_again(false);
        self.as_mut().restore_said(&job.target.id, "cancelled", &format!("Nothing was put on your {}.", job.target.kind.label()), "");
    }

    pub fn try_again(mut self: Pin<&mut Self>) {
        if *self.busy() || !*self.can_try_again() {
            return;
        }
        let Some(job) = self.rust().job.clone() else { return };
        if !job.simulated && !fw::real_writes_unlocked() {
            return self.as_mut().restore_said(&job.target.id, "restorefailed", &BackupError::RealWriteLocked.to_string(), "");
        }
        self.start_restore(job);
    }

    pub fn unlock_real_restore(mut self: Pin<&mut Self>, on: bool) {
        fw::unlock_real_writes(on);
        self.as_mut().set_real_restore_on(on);
    }

    fn start_restore(mut self: Pin<&mut Self>, job: RestoreJob) {
        if sw::device_in_firmware_mode() {
            return self.as_mut().restore_said(&job.target.id, "restorefailed", "Another firmware job is running. Wait for it to finish, then try again.", "");
        }
        self.as_mut().restore_said(&job.target.id, "", "", "");
        self.as_mut().set_can_try_again(false);
        self.as_mut().set_stage(QString::default());
        self.as_mut().set_percent(0);
        self.as_mut().set_busy(true);
        let stop_flag = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().get_mut().stop_flag = stop_flag.clone();
        let qt = self.qt_thread();
        let spawned = std::thread::Builder::new().name("lantern-firmware-restore".into()).spawn(move || {
            let tell = qt.clone();
            let mut progress = move |s: Stage| {
                let code = stage_code(s);
                let pct = if let Stage::Writing(p) = s { p as i32 } else { -1 };
                let _ = tell.queue(move |mut me| {
                    if pct >= 0 {
                        me.as_mut().set_percent(pct);
                    }
                    me.as_mut().set_stage(QString::from(code));
                });
            };
            let stop = || stop_flag.load(Ordering::SeqCst);
            let mut job = job;
            let out = restore(&mut job, &stop, &mut progress);
            let _ = qt.queue(move |mut me| {
                me.as_mut().set_busy(false);
                me.as_mut().set_stage(QString::default());
                let (outcome, note, again) = restore_outcome(&job, &out);
                me.as_mut().set_can_try_again(again);
                me.as_mut().rust_mut().get_mut().job = if again { Some(job.clone()) } else { None };
                let name = job.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                me.as_mut().restore_said(&job.target.id, outcome, &note, &name);
            });
        });
        if spawned.is_err() {
            self.as_mut().set_busy(false);
            let id = self.for_id().to_string();
            self.as_mut().restore_said(&id, "restorefailed", "Lantern Audio couldn't start putting the backup back. Nothing was changed. Try again.", "");
        }
    }

    pub fn sim_load_firmware(self: Pin<&mut Self>, serial: &QString, seed: i32) -> bool {
        if !selftest() {
            return false;
        }
        let seed = seed.max(0) as u64;
        sw::SimUsb::update_made_up(&serial.to_string(), seed, beacn_lib::version::VersionNumber(1, 4, (seed % 100) as u32, 1))
    }

    pub fn sim_firmware_sum(&self, serial: &QString) -> QString {
        if !selftest() {
            return QString::default();
        }
        let Some(dev) = sw::SimUsb::device(&serial.to_string()) else { return QString::default() };
        match dev.stored_firmware() {
            Some(image) => QString::from(&fw::sha256_hex(&image)),
            None => dev.read_firmware_in_firmware_mode().map(|i| QString::from(&fw::sha256_hex(&i))).unwrap_or_default(),
        }
    }

    pub fn sim_clear_faults(self: Pin<&mut Self>, serial: &QString) -> bool {
        if !selftest() {
            return false;
        }
        let Some(dev) = sw::SimUsb::device(&serial.to_string()) else { return false };
        dev.set_faults(beacn_lib::sim::Faults::default());
        true
    }
}

/// Why a put-back can't start for this device, before asking for a folder.
fn restore_allowed(t: &Target) -> Result<(), String> {
    match fw::route(&t.id) {
        Route::Pretend => Err("Pretend devices in demo mode have no firmware to put back. Nothing was changed.".into()),
        Route::Unknown => Err(restore_words(&BackupError::Unplugged)),
        Route::Simulated(_) => Ok(()),
        Route::Real { .. } => {
            if !fw::real_writes_unlocked() {
                return Err(BackupError::RealWriteLocked.to_string());
            }
            let r = fw::readiness(t, Path::new(SYS_USB));
            if r.state != "experimental" { Err(r.text) } else { Ok(()) }
        }
    }
}

/// An error in words that fit putting a backup back (the backup's own words
/// talk about making a backup).
fn restore_words(e: &BackupError) -> String {
    match e {
        BackupError::Unplugged => "The device isn't there any more, so nothing was written. Plug it back in and try again.".into(),
        BackupError::Busy => "Another app is using the device right now, for example Beacn Utility. Close that app and try again.".into(),
        BackupError::ReadFailed => "Reading what's on the device first stopped part way, so nothing was written. Check the cable and try again.".into(),
        BackupError::BadSize(n) => format!("The device gave back {n} bytes when Lantern Audio read what's on it first, which can't be a whole firmware, so nothing was written."),
        BackupError::ReadsDiffer => "Lantern Audio read what's on the device twice and got two different copies, so it wrote nothing. Try another USB port or cable, then try again.".into(),
        BackupError::Save(why) => format!("What's on the device couldn't be saved first ({why}), so nothing was written. Free some space and try again."),
        e => e.to_string(),
    }
}

/// The error, then that nothing changed (unless it says so already).
fn nothing_changed(e: &BackupError, label: &str) -> String {
    let words = restore_words(e);
    if words.contains("Nothing") || words.contains("nothing") {
        words
    } else {
        format!("{words} Nothing on your {label} was changed.")
    }
}

/// Put the job's backup back on a worker thread. The first time, what was
/// on the device is saved first, as an ordinary backup next to the one
/// being put back.
fn restore(job: &mut RestoreJob, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(Stage)) -> RestoreOutcome {
    let parent = job.folder.parent().map(Path::to_path_buf).unwrap_or_else(|| job.folder.clone());
    let first_try = job.kept.is_none();
    let t = job.target.clone();
    let simulated = job.simulated;
    let mut kept_name = None;
    let mut keep = |before: &[u8]| -> Result<(), BackupError> {
        if !first_try {
            return Ok(());
        }
        let before = fw::check_pair(before.to_vec(), before.to_vec(), None)?;
        let info = BackupInfo::new(&t, &before, simulated, &fw::now_utc());
        let path = fw::save(&parent, &before, &info)?;
        kept_name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        Ok(())
    };
    let out = if simulated {
        rs::put_back(&mut sw::SimUsb, &job.spot, &job.image, stop, progress, &mut keep)
    } else {
        rs::put_back(&mut sw::SysUsb::new(), &job.spot, &job.image, stop, progress, &mut keep)
    };
    if let Some(name) = kept_name {
        job.kept = Some(name);
    }
    out
}

/// The outcome, the note, and whether Try again should be offered.
fn restore_outcome(job: &RestoreJob, out: &RestoreOutcome) -> (&'static str, String, bool) {
    let label = job.target.kind.label();
    let kept = match &job.kept {
        Some(name) => format!(" What was on it before is saved as {name}."),
        None => String::new(),
    };
    let tail = back_message(&job.target, out.back);
    match (&out.result, out.wrote) {
        (Ok(Restored::Done), _) => (
            "restored",
            format!("Put firmware {} back on your {label} and checked it: it matches the backup byte for byte.{kept}{tail}", job.version),
            false,
        ),
        (Ok(Restored::AlreadyThere), _) => ("already", format!("Your {label} already has exactly this firmware, so nothing was written.{tail}"), false),
        (Ok(Restored::Unchecked(e)), _) => (
            "unchecked",
            format!("The backup was written to your {label}, but Lantern Audio couldn't read it back to check it ({e}){kept}{tail} If it doesn't work normally, unplug it and plug it back in, then check it here."),
            true,
        ),
        (Err(BackupError::Cancelled), false) => ("cancelled", format!("Stopped before anything was written. Nothing on your {label} was changed.{tail}"), false),
        (Err(e), false) => ("restorefailed", format!("{}{tail}", nothing_changed(e, label)), false),
        (Err(e), true) => match out.back {
            _ if matches!(e, BackupError::Unplugged | BackupError::WriteFailed) && out.back == Back::Normal => (
                "restorefailed",
                format!("Putting the backup back stopped part way, but your {label} came back by itself.{kept} Check it works; you can press Try again."),
                true,
            ),
            Back::LeftInFirmwareMode => (
                "leftinmode",
                format!("Putting the backup back stopped part way. Your {label} is waiting in its firmware mode. Don't unplug it; press Try again to finish.{kept}"),
                true,
            ),
            Back::Stuck => (
                "stuck",
                format!("Putting the backup back stopped part way and your {label} isn't answering. Unplug it, wait a few seconds, plug it back in, then press Try again.{kept}"),
                true,
            ),
            _ => ("restorefailed", format!("{e}{kept}{tail} You can press Try again."), true),
        },
    }
}

/// A self-test folder: a plain name means one inside the self-test's own
/// private settings folder, so the self-test never writes anywhere else.
fn selftest_path(folder: &QString) -> PathBuf {
    let folder = PathBuf::from(folder.to_string());
    if folder.is_absolute() {
        return folder;
    }
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_default().join(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The updater's backup on the simulated bus: made while the updater
    /// holds the one-firmware-job flag, saved and readable, and the device
    /// is back to normal afterwards.
    #[test]
    fn the_updaters_backup_is_a_whole_checked_backup() {
        let _turn = crate::usb_backend::tests::sim_turn();
        use beacn_lib::manager::DeviceType;
        use beacn_lib::sim::{self, SimSpec};
        sw::SimUsb::forget_all();
        let bus = sim::install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let dir = std::env::temp_dir().join(format!("lantern-hub-update-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let id = format!("usb:sim.{}", dev.address());
        let held = sw::ModeFlag::claim().expect("nothing else holds the flag");
        let saved = backup_for_update(&id, DeviceKind::Mix, "1.1.4.7", &dir.join("backups"), &|| false).unwrap();
        drop(held);
        let info = fw::verify_for(&saved, DeviceKind::Mix).unwrap();
        assert_eq!(info.firmware, "1.1.4.7");
        assert!(bus.devices().iter().any(|d| d.is_plugged()), "the device came back");
        assert!(dev.sent().is_empty(), "the backup sent no setting packets");
        // A demo device has no firmware to back up, so an update can't start.
        assert!(backup_for_update("demo:mic", DeviceKind::Mic, "1", &dir, &|| false).is_err());
        sim::uninstall();
        sw::SimUsb::forget_all();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

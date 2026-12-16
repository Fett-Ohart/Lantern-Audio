// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! `FirmwareBackup`, the QML singleton behind the Devices page's firmware
//! backup panel. The work is in `firmware_backup.rs`; this only asks for a
//! folder, runs the read and save off the window's thread, and says how it
//! went in plain words. Nothing here can write firmware: the backup reads,
//! and (experimental) switches a device into its firmware mode and back
//! through `firmware_switch.rs`.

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
        /// saved), "checked", "badbackup" or "cancelled".
        #[qproperty(QString, outcome)]
        /// While busy: "switching", "reading1", "reading2", "returning" or
        /// "" (getting ready, saving).
        #[qproperty(QString, stage)]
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

        /// Stop a backup part way. A device in firmware mode is still
        /// brought back.
        #[qinvokable]
        fn stop(self: Pin<&mut FirmwareBackup>);

        /// Self-test only: unplug a stuck simulated device and plug it back
        /// in.
        #[qinvokable]
        fn sim_power_cycle(self: Pin<&mut FirmwareBackup>, serial: &QString) -> bool;
    }

    impl cxx_qt::Threading for FirmwareBackup {}
}

use crate::device_api::DeviceKind;
use crate::firmware_backup::{self as fw, BackupError, BackupInfo, Route, Target};
use crate::firmware_switch::{self as sw, Back, Stage};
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
    stop_flag: Arc<AtomicBool>,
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
    let spot = match fw::spot_for(t) {
        Ok(s) => s,
        Err(e) => return (Err(e), Back::Untouched),
    };
    let expected = fw::expected_size(t);
    let simulated = matches!(fw::route(&t.id), Route::Simulated(_));
    let out = if simulated {
        sw::read_twice(&mut sw::SimUsb, &spot, stop, progress)
    } else {
        sw::read_twice(&mut sw::SysUsb::new(), &spot, stop, progress)
    };
    let saved = out.reads.and_then(|(a, b)| fw::check_pair(a, b, expected)).and_then(|image| {
        let info = BackupInfo::new(t, &image, simulated, &fw::now_utc());
        fw::save(folder, &image, &info)
    });
    (saved, out.back)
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
        Stage::Returning => "returning",
    }
}

impl qobject::FirmwareBackup {
    pub fn readiness(&self, id: &QString, kind: &QString, firmware: &QString) -> QString {
        let r = match target(id, kind, firmware) {
            Some(t) => fw::readiness(&t, Path::new(SYS_USB)),
            None => fw::Readiness { state: "gone", text: BackupError::Unplugged.to_string(), report: String::new() },
        };
        QString::from(&serde_json::json!({ "state": r.state, "text": r.text, "report": r.report }).to_string())
    }

    fn finish(mut self: Pin<&mut Self>, id: &str, outcome: &str, note: &str, folder: &str) {
        self.as_mut().set_for_id(QString::from(id));
        self.as_mut().set_folder_name(QString::from(folder));
        self.as_mut().set_note(QString::from(note));
        self.as_mut().set_outcome(QString::from(outcome));
    }

    fn start(mut self: Pin<&mut Self>, t: Target, folder: PathBuf) {
        if *self.busy() {
            return;
        }
        if sw::device_in_firmware_mode() {
            return self.as_mut().finish(&t.id, "failed", "Another firmware job is running. Wait for it to finish, then try again.", "");
        }
        // Say which device first, so the page knows what it's holding on to
        // when it hears the backup has started.
        self.as_mut().finish(&t.id, "", "", "");
        self.as_mut().set_stage(QString::default());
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
            None => self.as_mut().finish(&id.to_string(), "", "", ""),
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
            self.as_mut().finish("", "", "", "");
        }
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

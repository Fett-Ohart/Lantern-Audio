// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The window's side of the firmware updater: one Update button per device,
//! a progress bar and a line of plain words. The work itself is in
//! [`crate::fw_update`].
//!
//! The window tells this object which devices it sees (serial and firmware)
//! whenever its device list changes, so after an update Lantern checks the
//! new firmware with its own code.
//!
//! In the self-test a pretend helper and pretend downloads stand in, so the
//! button can be pressed without the network or a device.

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
        /// True while an update runs (one at a time).
        #[qproperty(bool, busy)]
        /// The device being updated, or the last one.
        #[qproperty(QString, device_id)]
        /// The current step's key (see `fw_update::Step::key`).
        #[qproperty(QString, step)]
        /// The words under the bar.
        #[qproperty(QString, text)]
        /// 0 to 1, or -1 while there's no telling (the bar moves on its own).
        #[qproperty(f64, progress)]
        /// True while Stop is allowed (not once the device is being updated).
        #[qproperty(bool, can_cancel)]
        /// "", "updated", "uptodate", "cancelled" or "failed".
        #[qproperty(QString, outcome)]
        /// Plain words for the outcome.
        #[qproperty(QString, message)]
        /// The name of Beacn's installer the person gave, or "".
        #[qproperty(QString, own_file)]
        /// Why the last file they gave won't do, or "".
        #[qproperty(QString, own_file_problem)]
        /// "Show what's happening" is on: Beacn's app is in a window.
        #[qproperty(bool, showing)]
        /// The person presses the buttons in Beacn's app themselves.
        #[qproperty(bool, by_hand)]
        /// By hand: time to ask whether Beacn's app says that it's done.
        #[qproperty(bool, asking_done)]
        /// The serial number of that device: its id changes when it's plugged
        /// in again.
        #[qproperty(QString, device_serial)]
        /// Beacn's app says the update failed ("failed"), or that it can try
        /// again ("ready"), once it's in and alone ("plug"). "" otherwise.
        #[qproperty(QString, trouble)]
        /// Lantern stopped at a window it doesn't know, so doing it by hand
        /// is offered.
        #[qproperty(bool, offer_by_hand)]
        /// The folder with the log and pictures of an update that didn't
        /// work, or "".
        #[qproperty(QString, report_folder)]
        type FirmwareUpdate = super::FirmwareUpdateRust;

        /// Update this device. `kind` is the kind label ("Mic", ...).
        #[qinvokable]
        fn start(self: Pin<&mut FirmwareUpdate>, device_id: &QString, kind: &QString, serial: &QString, firmware: &QString);

        /// The same with Beacn's app in a window, where the person presses the
        /// buttons. `record` keeps pictures of that window for a report.
        #[qinvokable]
        fn start_by_hand(self: Pin<&mut FirmwareUpdate>, device_id: &QString, kind: &QString, serial: &QString, firmware: &QString, record: bool);

        /// Show Beacn's app (only for looking), or put it away again.
        #[qinvokable]
        fn show(self: Pin<&mut FirmwareUpdate>, on: bool);

        /// After it failed: have Beacn's app try once more.
        #[qinvokable]
        fn try_again(self: Pin<&mut FirmwareUpdate>);

        /// After it failed: leave it at that.
        #[qinvokable]
        fn stop_here(self: Pin<&mut FirmwareUpdate>);

        /// Beacn's update window is gone, so the update is done.
        #[qinvokable]
        fn its_done(self: Pin<&mut FirmwareUpdate>);

        /// By hand: it doesn't say so yet.
        #[qinvokable]
        fn not_yet(self: Pin<&mut FirmwareUpdate>);

        /// Open the folder with the report.
        #[qinvokable]
        fn open_report(self: &FirmwareUpdate);

        /// Use this file (a path or a file:// address, as a drop gives it)
        /// as Beacn's installer for the next update.
        #[qinvokable]
        fn use_file(self: Pin<&mut FirmwareUpdate>, file: &QString) -> bool;

        /// Ask for that file with the desktop's own file window.
        #[qinvokable]
        fn pick_file(self: Pin<&mut FirmwareUpdate>);

        /// Forget the file; it stays where it is.
        #[qinvokable]
        fn forget_file(self: Pin<&mut FirmwareUpdate>);

        /// Self-test only: write a pretend installer and return its path.
        #[qinvokable]
        fn pretend_installer(self: &FirmwareUpdate) -> QString;

        /// Self-test only: whether a file is there.
        #[qinvokable]
        fn pretend_exists(self: &FirmwareUpdate, path: &QString) -> bool;

        /// Stop, if still allowed.
        #[qinvokable]
        fn cancel(self: Pin<&mut FirmwareUpdate>);

        /// The window reports every device it sees, all at once, whenever
        /// its list changes: one "serial<tab>firmware" line each. A device
        /// missing from the list has been unplugged.
        #[qinvokable]
        fn seen_all(self: &FirmwareUpdate, list: &QString);

        /// Whether updating firmware is offered at all: not before there's a
        /// helper to do it with.
        #[qinvokable]
        fn offered(self: &FirmwareUpdate) -> bool;

        /// An update from before Lantern was started is still running.
        #[qinvokable]
        fn left_running(self: &FirmwareUpdate) -> bool;

        /// Whether this Linux is new enough for the updater.
        #[qinvokable]
        fn system_ok(self: &FirmwareUpdate) -> bool;

        /// Whether more than one Beacn device is plugged in. Then an update
        /// can't start, which is said before anything else is asked.
        #[qinvokable]
        fn others_in(self: &FirmwareUpdate) -> bool;

        /// The settings couldn't be saved first, so nothing starts: say why
        /// under this device.
        #[qinvokable]
        fn refuse(self: Pin<&mut FirmwareUpdate>, device_id: &QString, why: &QString);

        /// Clear the last outcome (the window's Close button).
        #[qinvokable]
        fn dismiss(self: Pin<&mut FirmwareUpdate>);

        /// Self-test only: what the pretend helper does next. `firmware` is
        /// what the device comes back with ("" for nothing newer); `fail` is
        /// a failure to act out ("", "offline", "notfound",
        /// "others", "notnewer" or "tooold").
        #[qinvokable]
        fn pretend(self: Pin<&mut FirmwareUpdate>, firmware: &QString, fail: &QString);
    }

    impl cxx_qt::Threading for FirmwareUpdate {}
}

use crate::device_api::DeviceKind;
use crate::fw_seamless::{self, Seamless};
use crate::fw_update::{self, Fail, Job, Outcome, Progress, SeenAfter, Step};
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Devices the window has reported.
#[derive(Default)]
struct Seen {
    /// Serial, firmware, when.
    reports: Vec<(String, String, Instant)>,
    /// The serials in the window's newest list, or None before its first.
    now: Option<Vec<String>>,
    /// The models in that list.
    models: Vec<String>,
}

type SeenList = Arc<Mutex<Seen>>;

impl Seen {
    fn take_list(&mut self, list: &str) {
        let mut now = Vec::new();
        let mut models = Vec::new();
        self.reports.retain(|(_, _, at)| at.elapsed() < Duration::from_secs(600));
        for line in list.lines().take(32) {
            // Serial, firmware and model, with tabs between.
            let mut parts = line.splitn(3, '\t');
            let (serial, firmware, model) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            // One that can't be read (another app has it, say) is still
            // one more of its model.
            models.push(model.to_string());
            if serial.is_empty() {
                continue;
            }
            now.push(serial.to_string());
            self.reports.push((serial.to_string(), firmware.to_string(), Instant::now()));
        }
        if self.reports.len() > 200 {
            let extra = self.reports.len() - 200;
            self.reports.drain(..extra);
        }
        self.now = Some(now);
        self.models = models;
    }

    /// More than one of this model is plugged in, so Beacn's app could pick
    /// the wrong one.
    fn two_of(&self, model: &str) -> bool {
        self.models.iter().filter(|m| *m == model).count() > 1
    }
}

pub struct FirmwareUpdateRust {
    busy: bool,
    device_id: QString,
    step: QString,
    text: QString,
    progress: f64,
    can_cancel: bool,
    outcome: QString,
    message: QString,
    own_file: QString,
    own_file_problem: QString,
    showing: bool,
    by_hand: bool,
    asking_done: bool,
    trouble: QString,
    device_serial: QString,
    again: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    offer_by_hand: bool,
    report_folder: QString,
    own: Option<fw_update::OwnInstaller>,
    cancel: Arc<AtomicBool>,
    look: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    record: bool,
    seen: SeenList,
    pretend: Option<(String, String)>,
}

fn selftest() -> bool {
    std::env::var_os("LANTERN_SELFTEST").is_some()
}

impl Default for FirmwareUpdateRust {
    fn default() -> Self {
        Self {
            busy: false,
            device_id: QString::default(),
            step: QString::default(),
            text: QString::default(),
            progress: -1.0,
            can_cancel: false,
            outcome: QString::default(),
            message: QString::default(),
            own_file: QString::default(),
            own_file_problem: QString::default(),
            showing: false,
            by_hand: false,
            asking_done: false,
            trouble: QString::default(),
            device_serial: QString::default(),
            again: Arc::default(),
            stop: Arc::default(),
            offer_by_hand: false,
            report_folder: QString::default(),
            own: None,
            cancel: Arc::new(AtomicBool::new(false)),
            look: Arc::default(),
            done: Arc::default(),
            record: false,
            seen: Arc::default(),
            pretend: selftest().then(|| ("1.4.0.0".to_string(), String::new())),
        }
    }
}

/// The model from the window's label ("Beacn Mic", ...); None for anything
/// else, which the updater refuses rather than guess.
fn kind_from(label: &str) -> Option<DeviceKind> {
    DeviceKind::ALL.into_iter().find(|k| k.label() == label)
}

/// The file behind a path or a dropped "file://" address. None for a file
/// on another computer or anything that isn't a file.
pub(crate) fn local_path(text: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let raw = match text.strip_prefix("file://") {
        None => return Some(text.into()).filter(|p: &std::path::PathBuf| p.is_absolute()),
        Some(rest) => rest.strip_prefix("localhost").unwrap_or(rest).as_bytes(),
    };
    if raw.first() != Some(&b'/') {
        return None;
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            let hex = raw.get(i + 1..i + 3).filter(|h| h.iter().all(u8::is_ascii_hexdigit))?;
            let b = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok().filter(|b| *b != 0)?;
            out.push(b);
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    Some(std::ffi::OsString::from_vec(out).into())
}

/// Sends progress to the window from the worker thread.
struct ToWindow {
    qt: cxx_qt::CxxQtThread<qobject::FirmwareUpdate>,
    cancel: Arc<AtomicBool>,
    device: String,
    current: Mutex<Step>,
    /// Where the backup went and, after a failure, where the log went.
    backed_up: Mutex<Option<PathBuf>>,
    kept: Mutex<Option<PathBuf>>,
    look: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    again: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    /// Pictures are being kept for a report.
    recorded: bool,
}

impl ToWindow {
    /// The ending's words, with where the backup and the log are.
    fn words(&self, outcome: &Outcome) -> String {
        let mut msg = outcome.message(&self.device);
        if matches!(outcome, Outcome::Updated(_)) {
            if let Some(b) = self.backed_up.lock().unwrap().as_ref().and_then(|b| b.parent()) {
                msg.push_str(&format!(" A copy of its old firmware is saved in {}.", fw_update::shown_path(b)));
            }
        }
        if let Some(k) = self.kept.lock().unwrap().as_ref() {
            msg.push_str(&format!(" A log of what happened is saved in {}.", fw_update::shown_path(k)));
        }
        msg
    }
}

impl Progress for ToWindow {
    fn step(&self, step: Step) {
        *self.current.lock().unwrap() = step;
        let text = step.text(&self.device);
        let start = step.start();
        let _ = self.qt.queue(move |mut me| {
            // Questions about Beacn's app end with its part.
            me.as_mut().set_asking_done(false);
            me.as_mut().set_trouble(QString::default());
            me.as_mut().set_step(QString::from(step.key()));
            me.as_mut().set_text(QString::from(&text));
            me.as_mut().set_can_cancel(step.can_cancel());
            me.as_mut().set_progress(start);
        });
    }

    fn progress(&self, share: Option<f64>) {
        let step = *self.current.lock().unwrap();
        let p = share.map(|s| step.overall(s)).unwrap_or(-1.0);
        let _ = self.qt.queue(move |mut me| me.as_mut().set_progress(p));
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst) && self.current.lock().unwrap().can_cancel()
    }

    fn kept_log(&self, at: &Path) {
        *self.kept.lock().unwrap() = Some(at.to_path_buf());
    }

    fn backed_up(&self, at: &Path) {
        *self.backed_up.lock().unwrap() = Some(at.to_path_buf());
    }

    fn wants_look(&self) -> bool {
        self.look.load(Ordering::SeqCst)
    }

    fn showing(&self, on: bool) {
        self.look.store(on, Ordering::SeqCst);
        let _ = self.qt.queue(move |mut me| me.as_mut().set_showing(on));
    }

    fn asks_done(&self) {
        let _ = self.qt.queue(|mut me| me.as_mut().set_asking_done(true));
    }

    fn says_done(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }

    fn trouble(&self, what: Option<fw_update::Trouble>) {
        for old in [&self.again, &self.stop, &self.done] {
            old.store(false, Ordering::SeqCst);
        }
        let _ = self.qt.queue(move |mut me| {
            me.as_mut().set_asking_done(false);
            me.as_mut().set_trouble(QString::from(what.map_or("", fw_update::Trouble::key)));
        });
    }

    fn says_again(&self) -> bool {
        self.again.swap(false, Ordering::SeqCst)
    }

    fn says_stop(&self) -> bool {
        self.stop.swap(false, Ordering::SeqCst)
    }

    fn last_picture(&self, png: &[u8]) {
        let dir = fw_update::log_dir();
        if let Err(e) = keep_picture(&dir, png) {
            log::warn!("couldn't keep the picture: {e}");
        }
    }
}

/// Lantern's own reading of the device after the update, from what the
/// window reports.
struct FromWindow {
    seen: SeenList,
}

impl SeenAfter for FromWindow {
    fn two_of(&self, model: &str) -> bool {
        self.seen.lock().unwrap().two_of(model)
    }
    fn wait_for(&self, serial: &str, before: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> Option<String> {
        let from = Instant::now();
        let mut same = None;
        while from.elapsed() < timeout && !cancelled() {
            for (s, v, at) in self.seen.lock().unwrap().reports.iter() {
                if s == serial && *at >= from && !v.is_empty() {
                    if v != before {
                        return Some(v.clone());
                    }
                    same = Some(v.clone());
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        same
    }

    fn present(&self, serial: &str) -> bool {
        match &self.seen.lock().unwrap().now {
            Some(now) => now.iter().any(|s| s == serial),
            None => true,
        }
    }

    fn latest(&self, serial: &str) -> Option<String> {
        self.seen.lock().unwrap().reports.iter().rev().find(|(s, v, _)| s == serial && !v.is_empty()).map(|(_, v, _)| v.clone())
    }

    fn serials(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        let mut all: Vec<String> = seen.reports.iter().map(|(s, _, _)| s.clone()).chain(seen.now.iter().flatten().cloned()).collect();
        all.sort();
        all.dedup();
        all
    }
}

/// The picture Lantern stopped at, beside the log. Only the newest is kept,
/// and nobody else on this PC can read it.
fn keep_picture(dir: &Path, png: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let to = dir.join("beacns-window.png");
    let _ = std::fs::remove_file(&to);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(to)?;
    std::io::Write::write_all(&mut f, png)
}

/// The folder for the pictures of an update by hand; an older one goes.
fn fresh_recording() -> PathBuf {
    let dir = fw_update::log_dir().join("recording");
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// A try on real gear before the updater is public: a folder with the helper
/// kit (`kit.cpio.gz`), where everything seen is recorded.
fn trial() -> Option<PathBuf> {
    std::env::var_os("LANTERN_UPDATER_TRIAL").map(PathBuf::from).filter(|d| d.join("kit.cpio.gz").is_file())
}

/// A real update: Beacn's app in our Darling. The window has saved the
/// settings by now, and doesn't get here if it couldn't.
fn real_job(target: fw_update::Target, seen: SeenList, by_hand: bool, record: bool) -> Job {
    let trial = trial();
    let recorded = trial.clone().or_else(|| record.then(|| fresh_recording()));
    // With a simulated Mix there's nothing on USB to count.
    let pretend = trial.is_some() && std::env::var("LANTERN_SIM").is_ok_and(|s| s == "mix") && fw_seamless::beacn_on_usb().is_empty();
    let on_usb = if pretend { || vec![4] } else { fw_seamless::beacn_on_usb };
    let trial_kit = trial.map(|d| d.join("kit.cpio.gz"));
    Job {
        target,
        cache: fw_update::cache_dir(),
        kit: if trial_kit.is_some() { Some(fw_update::Download { url: "file", min_size: 0, max_size: 1 << 31, sha256: None }) } else { fw_update::HELPER_KIT },
        installer: fw_update::BEACN_MAC_INSTALLER,
        own_installer: None,
        fetcher: match trial_kit {
            Some(k) => Box::new(crate::updater_look::LocalKit(k)),
            None => Box::new(fw_update::CurlFetcher),
        },
        driver: Box::new(Seamless { pace: fw_seamless::PACE, on_usb, record: recorded.map(|d| fw_seamless::Record::new(&d)), by_hand }),
        seen: Box::new(FromWindow { seen }),
        backup: fw_update::BeforeUpdate::SettingsSaved,
        back_within: Duration::from_secs(120),
        need_space: fw_update::NEED_SPACE,
        system: fw_update::system_libc(),
        updating: &fw_update::UPDATING,
        log_dir: Some(fw_update::log_dir()),
        keep_awake: true,
    }
}

/// The self-test's update: pretend downloads and helper.
fn pretend_job(target: fw_update::Target, new: &str, fail: &str) -> Job {
    let (kit, installer, mut fetcher) = fw_update::pretend::downloads();
    fetcher.offline = fail == "offline";
    let seen = Arc::new(Mutex::new(None));
    // The self-test's own throwaway folder.
    let cache: PathBuf = std::env::var_os("XDG_CONFIG_HOME").map(Into::into).unwrap_or_else(std::env::temp_dir);
    Job {
        target,
        cache: cache.clone(),
        kit: Some(kit),
        installer,
        own_installer: None,
        fetcher: Box::new(fetcher),
        driver: Box::new(fw_update::PretendDriver {
            new_firmware: (!new.is_empty()).then(|| new.to_string()),
            fail: match fail {
                "notfound" => Some(Fail::DeviceNotFound),
                "changed" => Some(Fail::Changed),
                "notnewer" => Some(Fail::NotNewer),
                "busypc" => Some(Fail::BusyPc),
                _ => None,
            },
            trouble: fail == "trouble",
            seen: seen.clone(),
            step_time: Duration::from_millis(150),
        }),
        seen: Box::new(fw_update::PretendSeen { seen }),
        backup: fw_update::BeforeUpdate::SettingsSaved,
        back_within: Duration::from_secs(5),
        need_space: 0,
        system: None,
        updating: &fw_update::UPDATING,
        log_dir: None,
        keep_awake: false,
    }
}

impl qobject::FirmwareUpdate {
    pub fn start(mut self: Pin<&mut Self>, device_id: &QString, kind: &QString, serial: &QString, firmware: &QString) {
        self.as_mut().begin(device_id, kind, serial, firmware, false, false);
    }

    pub fn start_by_hand(mut self: Pin<&mut Self>, device_id: &QString, kind: &QString, serial: &QString, firmware: &QString, record: bool) {
        self.as_mut().begin(device_id, kind, serial, firmware, true, record);
    }

    pub fn show(mut self: Pin<&mut Self>, on: bool) {
        self.rust().look.store(on, Ordering::SeqCst);
        self.as_mut().set_showing(on);
    }

    pub fn its_done(mut self: Pin<&mut Self>) {
        if *self.asking_done() {
            self.rust().done.store(true, Ordering::SeqCst);
            self.as_mut().set_asking_done(false);
        }
    }

    pub fn stop_here(self: Pin<&mut Self>) {
        if !self.trouble().is_empty() {
            self.rust().stop.store(true, Ordering::SeqCst);
        }
    }

    pub fn try_again(self: Pin<&mut Self>) {
        if ["ready", "plug"].contains(&self.trouble().to_string().as_str()) {
            self.rust().again.store(true, Ordering::SeqCst);
        }
    }

    pub fn not_yet(mut self: Pin<&mut Self>) {
        self.as_mut().set_asking_done(false);
    }

    pub fn open_report(&self) {
        if let Err(e) = std::process::Command::new("xdg-open").arg(self.report_folder().to_string()).stdin(std::process::Stdio::null()).spawn() {
            log::warn!("couldn't open the folder: {e}");
        }
    }

    fn begin(mut self: Pin<&mut Self>, device_id: &QString, kind: &QString, serial: &QString, firmware: &QString, by_hand: bool, record: bool) {
        if *self.busy() {
            return;
        }
        self.as_mut().forget_report();
        if fw_update::updating() {
            self.refuse(device_id, &QString::from(&crate::lang::t(&Fail::Busy.message(&kind.to_string()))));
            return;
        }
        self.as_mut().set_by_hand(by_hand);
        // SAFETY: FirmwareUpdateRust is Unpin; only the Qt side needs a stable address.
        unsafe { self.as_mut().rust_mut().get_unchecked_mut() }.record = record;
        let device = kind.to_string();
        let Some(model) = kind_from(&device) else {
            self.as_mut().set_device_id(device_id.clone());
            self.as_mut().set_outcome(QString::from("failed"));
            self.as_mut().set_message(QString::from(&crate::lang::t(&Fail::WrongModel.message(&device))));
            return;
        };
        if !self.system_ok() {
            self.as_mut().set_device_id(device_id.clone());
            self.as_mut().set_outcome(QString::from("failed"));
            self.as_mut().set_message(QString::from(&crate::lang::t(&Fail::TooOld.message(&device))));
            return;
        }
        if self.rust().seen.lock().unwrap().two_of(&device) {
            self.as_mut().set_device_id(device_id.clone());
            self.as_mut().set_outcome(QString::from("failed"));
            self.as_mut().set_message(QString::from(&crate::lang::t(&Fail::TwoAtOnce.message(&device))));
            return;
        }
        // Before the downloads; the driver looks again before it presses.
        if self.others_in() {
            self.as_mut().set_device_id(device_id.clone());
            self.as_mut().set_outcome(QString::from("failed"));
            self.as_mut().set_message(QString::from(&crate::lang::t(&Fail::OthersIn.message(&device))));
            return;
        }
        // A firmware backup or restore may have a device in firmware mode.
        // Hold the same flag for the whole update, so neither starts while
        // Beacn's app is working either.
        let Some(mode) = crate::firmware_switch::ModeFlag::claim() else {
            self.as_mut().set_device_id(device_id.clone());
            self.as_mut().set_outcome(QString::from("failed"));
            self.as_mut().set_message(QString::from(&crate::lang::t(&Fail::Busy.message(&device))));
            return;
        };
        let target = fw_update::Target { device_id: device_id.to_string(), kind: model, serial: serial.to_string(), firmware: firmware.to_string() };
        self.rust().cancel.store(false, Ordering::SeqCst);
        self.rust().look.store(false, Ordering::SeqCst);
        self.rust().done.store(false, Ordering::SeqCst);
        self.rust().again.store(false, Ordering::SeqCst);
        self.rust().stop.store(false, Ordering::SeqCst);
        self.as_mut().set_showing(false);
        self.as_mut().set_asking_done(false);
        self.as_mut().set_trouble(QString::default());
        // A picture from an earlier try mustn't end up in a new report.
        let _ = std::fs::remove_file(fw_update::log_dir().join("beacns-window.png"));
        self.as_mut().set_device_serial(serial.clone());
        self.as_mut().set_busy(true);
        self.as_mut().set_device_id(device_id.clone());
        self.as_mut().set_outcome(QString::default());
        self.as_mut().set_message(QString::default());
        self.as_mut().set_progress(-1.0);

        // The file is for this one update.
        let own = self.rust().own.clone();
        self.as_mut().forget_file();
        let job = match self.rust().pretend.clone() {
            Some((new, fail)) => pretend_job(target, &new, &fail),
            None => real_job(target, self.rust().seen.clone(), *self.by_hand(), self.rust().record),
        };
        let mut job = job;
        let again = own.clone();
        job.own_installer = own;
        let ui = ToWindow {
            qt: self.qt_thread(),
            cancel: self.rust().cancel.clone(),
            device: device.clone(),
            current: Mutex::new(Step::Ready),
            backed_up: Mutex::new(None),
            kept: Mutex::new(None),
            look: self.rust().look.clone(),
            done: self.rust().done.clone(),
            again: self.rust().again.clone(),
            stop: self.rust().stop.clone(),
            recorded: self.rust().record,
        };
        let qt = self.qt_thread();
        let pretend = self.rust().pretend.clone();
        let label = device.clone();
        let spawned = std::thread::Builder::new().name("lantern-firmware-update".into()).spawn(move || {
            // A Mix stays open for its knobs; it's closed first and opened
            // again once the flag is down.
            // Whatever happens in it, even a crash in the code, the window
            // hears that it ended: otherwise closing and Quit would stay
            // refused until the app was killed.
            let outcome = if crate::mix_link::let_go_of_all() {
                guarded(|| fw_update::run(job, &ui))
            } else {
                Outcome::Failed(Fail::Busy)
            };
            drop(mode);
            match &outcome {
                Outcome::Failed(f) => log::warn!("firmware update didn't finish: {}", f.detail()),
                other => log::info!("firmware update ended: {}", other.key()),
            }
            let msg = ui.words(&outcome);
            let offer = matches!(outcome, Outcome::Failed(Fail::Changed | Fail::BusyPc | Fail::NotNewer));
            // Only when there's something in it to send.
            let report = if let (Some(t), None) = (trial(), &pretend) { t.to_string_lossy().into_owned() } else if (offer && outcome != Outcome::Failed(Fail::NotNewer)) || ui.recorded || ui.kept.lock().unwrap().is_some() { fw_update::log_dir().to_string_lossy().into_owned() } else { String::new() };
            let _ = qt.queue(move |mut me| {
                me.as_mut().set_showing(false);
                me.as_mut().set_asking_done(false);
                me.as_mut().set_trouble(QString::default());
                me.as_mut().set_offer_by_hand(offer);
                if offer && let Some(own) = again {
                    // Their own file is used again if they try it themselves.
                    me.as_mut().set_own_file(QString::from(&crate::app_settings::drop_invisible(&own.name())));
                    // SAFETY: FirmwareUpdateRust is Unpin; only the Qt side needs a stable address.
                    unsafe { me.as_mut().rust_mut().get_unchecked_mut() }.own = Some(own);
                }
                me.as_mut().set_report_folder(QString::from(&report));
                me.as_mut().set_busy(false);
                me.as_mut().set_can_cancel(false);
                me.as_mut().set_progress(if outcome.key() == "updated" { 1.0 } else { -1.0 });
                me.as_mut().set_step(QString::default());
                me.as_mut().set_text(QString::default());
                me.as_mut().set_outcome(QString::from(outcome.key()));
                me.as_mut().set_message(QString::from(&crate::lang::t(&msg)));
            });
        });
        if let Err(e) = spawned {
            log::warn!("couldn't start the firmware update: {e}");
            self.as_mut().set_busy(false);
            self.as_mut().set_outcome(QString::from("failed"));
            self.as_mut().set_message(QString::from(&crate::lang::t(&Fail::Io(e.to_string()).message(&label))));
        }
    }

    pub fn use_file(mut self: Pin<&mut Self>, file: &QString) -> bool {
        self.as_mut().forget_file();
        let like = if self.rust().pretend.is_some() { fw_update::pretend::downloads().1 } else { fw_update::BEACN_MAC_INSTALLER };
        let checked = local_path(&file.to_string()).ok_or_else(|| Fail::WrongFile("not a file on this computer".into())).and_then(|p| fw_update::OwnInstaller::check(&p, &like));
        match checked {
            Ok(own) => {
                self.as_mut().set_own_file(QString::from(&crate::app_settings::drop_invisible(&own.name())));
                // SAFETY: FirmwareUpdateRust is Unpin; only the Qt side needs a stable address.
                unsafe { self.as_mut().rust_mut().get_unchecked_mut() }.own = Some(own);
                true
            }
            Err(f) => {
                log::warn!("the file isn't Beacn's installer: {}", f.detail());
                self.as_mut().set_own_file_problem(QString::from(fw_update::WRONG_FILE));
                false
            }
        }
    }

    pub fn pick_file(self: Pin<&mut Self>) {
        if let Some(p) = crate::pick_file(false, "Pick Beacn's Mac installer", "pkg") {
            self.use_file(&QString::from(p.to_string_lossy().as_ref()));
        }
    }

    pub fn forget_file(mut self: Pin<&mut Self>) {
        // SAFETY: as above.
        unsafe { self.as_mut().rust_mut().get_unchecked_mut() }.own = None;
        self.as_mut().set_own_file(QString::default());
        self.as_mut().set_own_file_problem(QString::default());
    }

    pub fn pretend_installer(&self) -> QString {
        let Some(dir) = std::env::var_os("XDG_CONFIG_HOME").filter(|_| selftest()) else { return QString::default() };
        let f = std::path::PathBuf::from(dir).join("BEACN Installer (pretend).pkg");
        let ok = std::fs::write(&f, crate::fw_unpack::make::pretend_beacn_pkg("1.4.5.6")).is_ok();
        if ok { QString::from(f.to_string_lossy().as_ref()) } else { QString::default() }
    }

    pub fn pretend_exists(&self, path: &QString) -> bool {
        selftest() && std::path::Path::new(&path.to_string()).exists()
    }

    pub fn cancel(mut self: Pin<&mut Self>) {
        if *self.busy() && *self.can_cancel() {
            self.rust().cancel.store(true, Ordering::SeqCst);
            self.as_mut().set_text(QString::from("Stopping…"));
        }
    }

    pub fn seen_all(&self, list: &QString) {
        self.rust().seen.lock().unwrap().take_list(&list.to_string());
    }

    /// What was said about the last device is over.
    fn forget_report(mut self: Pin<&mut Self>) {
        self.as_mut().set_device_serial(QString::default());
        self.as_mut().set_offer_by_hand(false);
        self.as_mut().set_report_folder(QString::default());
    }

    pub fn refuse(mut self: Pin<&mut Self>, device_id: &QString, why: &QString) {
        if !*self.busy() {
            self.as_mut().forget_report();
            self.as_mut().set_device_id(device_id.clone());
            self.as_mut().set_outcome(QString::from("failed"));
            self.as_mut().set_message(why.clone());
        }
    }

    pub fn dismiss(mut self: Pin<&mut Self>) {
        if !*self.busy() {
            self.as_mut().forget_report();
            self.as_mut().set_outcome(QString::default());
            self.as_mut().set_message(QString::default());
            self.as_mut().set_device_id(QString::default());
        }
    }

    pub fn offered(&self) -> bool {
        fw_update::HELPER_KIT.is_some() || trial().is_some()
    }

    pub fn left_running(&self) -> bool {
        fw_update::left_running()
    }

    /// Whether this Linux is new enough for the updater (the Update button
    /// skips the consent window and says so when it isn't).
    pub fn system_ok(&self) -> bool {
        if self.rust().pretend.as_ref().is_some_and(|(_, fail)| fail == "tooold") {
            return false;
        }
        fw_update::system_new_enough(fw_update::system_libc())
    }

    pub fn others_in(&self) -> bool {
        match &self.rust().pretend {
            Some((_, fail)) => fail == "others",
            None => crate::fw_seamless::beacn_on_usb().len() > 1,
        }
    }

    pub fn pretend(mut self: Pin<&mut Self>, firmware: &QString, fail: &QString) {
        if !selftest() {
            return;
        }
        // SAFETY: FirmwareUpdateRust is Unpin; only the Qt side needs a stable address.
        unsafe { self.as_mut().rust_mut().get_unchecked_mut() }.pretend = Some((firmware.to_string(), fail.to_string()));
    }
}

/// The update's outcome, also when the code panics on the way: never
/// "nothing was changed" then, since it can't be told how far it got.
fn guarded(run: impl FnOnce() -> Outcome) -> Outcome {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| Outcome::Failed(Fail::Interrupted("Lantern Audio stopped on an error of its own".into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_in_the_update_still_ends_it_for_the_window() {
        let out = guarded(|| panic!("a bug"));
        assert!(matches!(out, Outcome::Failed(Fail::Interrupted(_))), "{out:?}");
        assert!(!Fail::Interrupted(String::new()).message("Mic").contains("Nothing was changed"));
        assert!(matches!(guarded(|| Outcome::Failed(Fail::Busy)), Outcome::Failed(Fail::Busy)));
    }
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_dropped_file_address_becomes_a_path() {
        let p = |t: &str| local_path(t).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(p("file:///home/x/BEACN%20Installer+1.pkg").as_deref(), Some("/home/x/BEACN Installer+1.pkg"));
        assert_eq!(p("file://localhost/a").as_deref(), Some("/a"));
        assert_eq!(p("file:///%C3%A9.pkg").as_deref(), Some("/é.pkg"));
        assert_eq!(p("/plain/100%.pkg").as_deref(), Some("/plain/100%.pkg"));
        for bad in ["file://server/share/x.pkg", "https://beacn.com/x.pkg", "", "x.pkg", "file:///a%0", "file:///a%zz", "file:///a%00b", "file://"] {
            assert_eq!(p(bad), None, "{bad}");
        }
    }

    /// Copies local files instead of downloading (end-to-end test only).
    struct LocalFiles {
        kit: PathBuf,
        installer: PathBuf,
    }

    impl fw_update::Fetcher for LocalFiles {
        fn fetch(&self, what: &fw_update::Download, to: &Path, progress: &dyn Fn(f64), _: &dyn Fn() -> bool) -> Result<(), Option<Fail>> {
            let from = if what.url == fw_update::BEACN_MAC_INSTALLER.url { &self.installer } else { &self.kit };
            std::fs::copy(from, to).map_err(|e| Some(Fail::from_io(&e)))?;
            progress(1.0);
            Ok(())
        }
    }

    /// Records the steps; can be told to stop.
    #[derive(Default)]
    struct Steps {
        seen: Mutex<Vec<(Step, Instant)>>,
        stop: AtomicBool,
    }
    impl Steps {
        fn list(&self) -> Vec<Step> {
            self.seen.lock().unwrap().iter().map(|(s, _)| *s).collect()
        }
        fn since(&self, step: Step) -> Option<Duration> {
            self.seen.lock().unwrap().iter().find(|(s, _)| *s == step).map(|(_, at)| at.elapsed())
        }
    }
    impl fw_update::Progress for Steps {
        fn step(&self, s: Step) {
            self.seen.lock().unwrap().push((s, Instant::now()));
        }
        fn progress(&self, _: Option<f64>) {}
        fn cancelled(&self) -> bool {
            self.stop.load(Ordering::SeqCst)
        }
    }

    /// The device never comes back; `gone` says it was unplugged.
    #[derive(Default)]
    struct TestSeen {
        gone: Arc<AtomicBool>,
    }
    impl fw_update::SeenAfter for TestSeen {
        fn wait_for(&self, _: &str, _: &str, _: Duration, _: &dyn Fn() -> bool) -> Option<String> {
            None
        }
        fn present(&self, _: &str) -> bool {
            !self.gone.load(Ordering::SeqCst)
        }
    }

    /// What goes wrong part way in the end-to-end runs.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Trouble {
        None,
        /// Beacn's app is killed while it runs.
        Crash,
        /// Every process of the hidden run freezes (Darling too).
        Freeze,
        /// The Mic is unplugged.
        Unplug,
        /// The person presses Stop.
        Stop,
        /// Beacn's installer arrives cut short.
        CutShort,
    }

    /// Our processes that belong to a hidden run under `cache`.
    fn run_processes(cache: &Path) -> Vec<u32> {
        crate::fw_darling::session_processes(&cache.join("lantern-audio/firmware-update/darling-prefix"))
    }

    fn signal_all(pids: &[u32], sig: &str) {
        for p in pids {
            let _ = std::process::Command::new("kill").args([sig, &p.to_string()]).status();
        }
    }

    /// The whole update as Lantern runs it after Continue, with the real
    /// unpacking and the real hidden Darling run of Beacn's app, against
    /// the pretend Mic. Needs LANTERN_TEST_KIT_CPIO (our Darling, packed
    /// the way the published kit will be, built with the pretend Mic) and
    /// LANTERN_TEST_BEACN_PKG (Beacn's Mac installer, downloaded for the
    /// test and deleted after), so these tests are not part of the normal
    /// run. LANTERN_TEST_PRETEND_LOG is the pretend Mic's log (counts and
    /// sizes only); LANTERN_TEST_CACHE puts the work folder somewhere else
    /// (a small disk, to fill it). The pretend Mic is never offered new
    /// firmware, so a run without trouble ends at Lantern's hard stop,
    /// having changed nothing.
    fn end_to_end(trouble: Trouble) -> (Outcome, Vec<Step>, Duration) {
        let kit = PathBuf::from(std::env::var("LANTERN_TEST_KIT_CPIO").unwrap());
        let mut installer = PathBuf::from(std::env::var("LANTERN_TEST_BEACN_PKG").unwrap());
        let base = std::env::var_os("LANTERN_TEST_CACHE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let cache = base.join(format!("lantern-e2e-{}-{trouble:?}", std::process::id()));
        std::fs::create_dir_all(&cache).unwrap();
        let mut cut = None;
        if trouble == Trouble::CutShort {
            let c = std::env::temp_dir().join(format!("lantern-e2e-cut-{}.pkg", std::process::id()));
            let len = std::fs::metadata(&installer).unwrap().len();
            let mut from = std::fs::File::open(&installer).unwrap();
            std::io::copy(&mut std::io::Read::take(&mut from, len * 2 / 3), &mut std::fs::File::create(&c).unwrap()).unwrap();
            installer = c.clone();
            cut = Some(c);
        }
        let fake_kit = fw_update::Download { url: "https://github.com/kit", min_size: 0, max_size: 1 << 31, sha256: None };
        let gone = Arc::new(AtomicBool::new(false));
        let job = fw_update::Job {
            target: fw_update::Target { device_id: "mic".into(), kind: kind_from("Beacn Mic").unwrap(), serial: "PRETEND0001".into(), firmware: "1.2.0.81".into() },
            cache: cache.clone(),
            kit: Some(fake_kit),
            installer: fw_update::BEACN_MAC_INSTALLER,
            own_installer: None,
            fetcher: Box::new(LocalFiles { kit, installer }),
            driver: Box::new(Seamless { pace: E2E_PACE, on_usb: || vec![1], record: None, by_hand: false }),
            seen: Box::new(TestSeen { gone: gone.clone() }),
            backup: fw_update::BeforeUpdate::Skip(fw_update::SkipBackup::for_tests()),
            back_within: Duration::from_secs(1),
            need_space: 0,
            system: None,
            updating: &fw_update::UPDATING,
            log_dir: Some(cache.join("kept-logs")),
            keep_awake: false,
        };
        let pretend_log = std::env::var_os("LANTERN_TEST_PRETEND_LOG").map(PathBuf::from);
        if let Some(l) = &pretend_log {
            std::fs::write(l, "").unwrap();
        }
        let pretend_stopped = pretend_log.as_ref().map(|l| l.with_file_name("STOPPED"));
        if let Some(s) = &pretend_stopped {
            let _ = std::fs::remove_file(s);
        }
        let steps = Arc::new(Steps::default());
        // Makes the trouble happen 12 s after Beacn's app starts, once it
        // is talking to the pretend Mic.
        let done = Arc::new(AtomicBool::new(false));
        let meddler = {
            let (steps, done, cache, gone, stopped) = (steps.clone(), done.clone(), cache.clone(), gone.clone(), pretend_stopped.clone());
            std::thread::spawn(move || {
                while !done.load(Ordering::SeqCst) && steps.since(Step::Start).is_none_or(|t| t < Duration::from_secs(12)) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                if done.load(Ordering::SeqCst) {
                    return;
                }
                let pids = run_processes(&cache);
                match trouble {
                    Trouble::Crash => {
                        let app: Vec<u32> = pids
                            .iter()
                            .copied()
                            .filter(|p| std::fs::read(format!("/proc/{p}/cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains("BEACN.app")))
                            .collect();
                        assert!(!app.is_empty(), "Beacn's app is running");
                        signal_all(&app, "-KILL");
                    }
                    Trouble::Freeze => signal_all(&pids, "-STOP"),
                    Trouble::Unplug => {
                        if let Some(s) = &stopped {
                            std::fs::write(s, "unplugged by the test\n").unwrap();
                        }
                        gone.store(true, Ordering::SeqCst);
                    }
                    Trouble::Stop => steps.stop.store(true, Ordering::SeqCst),
                    Trouble::None | Trouble::CutShort => {}
                }
            })
        };
        let started = Instant::now();
        let outcome = fw_update::run(job, steps.as_ref());
        let took = started.elapsed();
        done.store(true, Ordering::SeqCst);
        meddler.join().unwrap();
        let list = steps.list();
        eprintln!("{trouble:?}: took {took:?}, steps {list:?}, outcome {outcome:?}");

        // However it ended: nothing of the hidden run is left running,
        // the work folder is gone, Lantern isn't stuck "updating", and the
        // pretend Mic got nothing that looks like firmware.
        std::thread::sleep(Duration::from_secs(2));
        assert!(run_processes(&cache).is_empty(), "{trouble:?}: processes left: {:?}", run_processes(&cache));
        assert!(!fw_update::updating());
        let left = cache.join("lantern-audio").join("firmware-update");
        assert!(!left.exists(), "{trouble:?}: the work folder is left");
        assert_eq!(list.last(), Some(&Step::Clean));
        assert!(!list.contains(&Step::Update));
        if let Some(l) = &pretend_log {
            let seen = std::fs::read_to_string(l).unwrap();
            for sign in ["possible firmware data", "dense", "UNANSWERED message"] {
                assert!(!seen.contains(sign), "{trouble:?}: the pretend Mic saw {sign}");
            }
            if list.contains(&Step::Start) && outcome != Outcome::Failed(Fail::NoSpace) {
                assert!(seen.contains("command 80"), "{trouble:?}: Beacn's app didn't reach the pretend Mic:\n{seen}");
            }
        }
        if let Some(s) = &pretend_stopped {
            let _ = std::fs::remove_file(s);
        }
        if let Some(c) = cut {
            std::fs::remove_file(c).unwrap();
        }
        let message = outcome.message("Beacn Mic");
        if !matches!(outcome, Outcome::Failed(Fail::HelperNotReady)) {
            assert!(message.contains("Nothing was changed"), "{message}");
        }
        std::fs::remove_dir_all(&cache).unwrap();
        (outcome, list, took)
    }

    const E2E_PACE: fw_seamless::Pace = fw_seamless::Pace { next: Duration::from_secs(20), ..fw_seamless::PACE };

    const UP_TO_START: [Step; 5] = [Step::Ready, Step::Helper, Step::Download, Step::Unpack, Step::Start];

    #[test]
    #[ignore]
    fn the_whole_update_runs_hidden_and_leaves_nothing() {
        let (outcome, steps, took) = end_to_end(Trouble::None);
        assert_eq!(outcome, Outcome::Failed(Fail::Changed));
        assert_eq!(steps, [&UP_TO_START[..], &[Step::Clean]].concat(), "every step up to starting Beacn's app");
        assert!(took >= E2E_PACE.next, "Beacn's app kept running hidden for the whole wait");
    }

    #[test]
    #[ignore]
    fn hidden_run_beacns_app_crashing_fails_safely() {
        let (outcome, steps, _) = end_to_end(Trouble::Crash);
        assert!(matches!(outcome, Outcome::Failed(Fail::Helper(_))), "{outcome:?}");
        assert_eq!(steps, [&UP_TO_START[..], &[Step::Clean]].concat());
    }

    #[test]
    #[ignore]
    fn hidden_run_freezing_doesnt_hang_lantern() {
        let (outcome, _, took) = end_to_end(Trouble::Freeze);
        // The app looks alive while frozen, so the wait runs out as usual;
        // stopping the frozen run must not hang.
        assert_eq!(outcome, Outcome::Failed(Fail::Changed));
        assert!(took < Duration::from_secs(200), "{took:?}");
    }

    #[test]
    #[ignore]
    fn hidden_run_unplugging_the_mic_fails_safely() {
        let (outcome, _, took) = end_to_end(Trouble::Unplug);
        assert_eq!(outcome, Outcome::Failed(Fail::Unplugged));
        assert!(took < Duration::from_secs(100), "{took:?}");
    }

    #[test]
    #[ignore]
    fn hidden_run_stop_button_stops_everything() {
        let (outcome, _, _) = end_to_end(Trouble::Stop);
        assert_eq!(outcome, Outcome::Cancelled);
    }

    #[test]
    #[ignore]
    fn hidden_run_cut_short_installer_never_starts_beacns_app() {
        let (outcome, steps, _) = end_to_end(Trouble::CutShort);
        assert!(matches!(outcome, Outcome::Failed(Fail::NotExpected(_))), "{outcome:?}");
        assert!(!steps.contains(&Step::Start), "{steps:?}");
    }

    /// Run with LANTERN_TEST_CACHE on a small disk (see the test notes).
    #[test]
    #[ignore]
    fn hidden_run_full_disk_fails_safely() {
        let (outcome, _, _) = end_to_end(Trouble::None);
        assert_eq!(outcome, Outcome::Failed(Fail::NoSpace));
    }

    #[test]
    fn a_real_update_keeps_its_log_and_keeps_the_computer_awake() {
        let t = fw_update::Target { device_id: "usb:1.2".into(), kind: DeviceKind::Mic, serial: "S".into(), firmware: "1.2".into() };
        let j = real_job(t.clone(), Arc::default(), false, false);
        assert!(matches!(j.backup, fw_update::BeforeUpdate::SettingsSaved));
        assert_eq!(j.log_dir, Some(fw_update::log_dir()));
        assert!(j.keep_awake);
        assert!(matches!(pretend_job(t, "9", "").backup, fw_update::BeforeUpdate::SettingsSaved));
    }

    #[test]
    fn only_the_four_beacn_models_are_taken() {
        for k in DeviceKind::ALL {
            assert_eq!(kind_from(k.label()), Some(k));
        }
        for other in ["", "Mic", "beacn mic", "Beacn Mic ", "Beacn Mix Create 2", "Some Other Mic"] {
            assert_eq!(kind_from(other), None, "{other:?}");
        }
    }

    #[test]
    fn a_device_missing_from_the_newest_list_counts_as_unplugged() {
        let seen: SeenList = Arc::default();
        let from = FromWindow { seen: seen.clone() };
        assert!(from.present("A1"), "before the window's first list, assume it's there");
        seen.lock().unwrap().take_list("A1\t1.2.0.81\nB2\t1.3.0.0");
        assert!(from.present("A1") && from.present("B2"));
        seen.lock().unwrap().take_list("B2\t1.3.0.0");
        assert!(!from.present("A1"));
        seen.lock().unwrap().take_list("");
        assert!(!seen.lock().unwrap().two_of("Beacn Mic"));
        seen.lock().unwrap().take_list("A1\t1.2.0.81\tBeacn Mic\nB2\t1.3.0.0\tBeacn Studio");
        assert!(!seen.lock().unwrap().two_of("Beacn Mic"));
        seen.lock().unwrap().take_list("A1\t1.2.0.81\tBeacn Mic\nB2\t1.3.0.0\tBeacn Mic");
        assert!(seen.lock().unwrap().two_of("Beacn Mic") && from.two_of("Beacn Mic"));
        seen.lock().unwrap().take_list("A1\t1.2.0.81\tBeacn Mic\n\t\tBeacn Mic");
        assert!(from.two_of("Beacn Mic"), "one that can't be read counts too");
        seen.lock().unwrap().take_list("");
        assert!(!from.present("B2"));
        seen.lock().unwrap().take_list("A1\t1.4.0.0");
        assert!(from.present("A1"));
        // A long list or a flood of lists stays small.
        for _ in 0..50 {
            seen.lock().unwrap().take_list(&"X\t1\n".repeat(100));
        }
        assert!(seen.lock().unwrap().reports.len() <= 200);
    }
}

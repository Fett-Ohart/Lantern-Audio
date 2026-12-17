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
        type FirmwareUpdate = super::FirmwareUpdateRust;

        /// Update this device. `kind` is the kind label ("Mic", ...).
        #[qinvokable]
        fn start(self: Pin<&mut FirmwareUpdate>, device_id: &QString, kind: &QString, serial: &QString, firmware: &QString);

        /// Stop, if still allowed.
        #[qinvokable]
        fn cancel(self: Pin<&mut FirmwareUpdate>);

        /// The window reports each device it sees.
        #[qinvokable]
        fn seen(self: &FirmwareUpdate, serial: &QString, firmware: &QString);

        /// Clear the last outcome (the window's Close button).
        #[qinvokable]
        fn dismiss(self: Pin<&mut FirmwareUpdate>);

        /// Self-test only: what the pretend helper does next. `firmware` is
        /// what the device comes back with ("" for nothing newer); `fail` is
        /// a failure to act out ("", "offline", "notfound").
        #[qinvokable]
        fn pretend(self: Pin<&mut FirmwareUpdate>, firmware: &QString, fail: &QString);
    }

    impl cxx_qt::Threading for FirmwareUpdate {}
}

use crate::device_api::DeviceKind;
use crate::fw_update::{self, Fail, Job, Outcome, Progress, SeenAfter, Step};
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Devices the window has reported: serial, firmware, when.
type SeenList = Arc<Mutex<Vec<(String, String, Instant)>>>;

pub struct FirmwareUpdateRust {
    busy: bool,
    device_id: QString,
    step: QString,
    text: QString,
    progress: f64,
    can_cancel: bool,
    outcome: QString,
    message: QString,
    cancel: Arc<AtomicBool>,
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
            cancel: Arc::new(AtomicBool::new(false)),
            seen: Arc::default(),
            pretend: selftest().then(|| ("1.4.0.0".to_string(), String::new())),
        }
    }
}

fn kind_from(label: &str) -> DeviceKind {
    DeviceKind::ALL.into_iter().find(|k| k.label() == label).unwrap_or(DeviceKind::Mic)
}

/// Sends progress to the window from the worker thread.
struct ToWindow {
    qt: cxx_qt::CxxQtThread<qobject::FirmwareUpdate>,
    cancel: Arc<AtomicBool>,
    device: String,
    current: Mutex<Step>,
}

impl Progress for ToWindow {
    fn step(&self, step: Step) {
        *self.current.lock().unwrap() = step;
        let text = step.text(&self.device);
        let start = step.start();
        let _ = self.qt.queue(move |mut me| {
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
}

/// Lantern's own reading of the device after the update, from what the
/// window reports.
struct FromWindow {
    seen: SeenList,
}

impl SeenAfter for FromWindow {
    fn wait_for(&self, serial: &str, before: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> Option<String> {
        let from = Instant::now();
        let mut same = None;
        while from.elapsed() < timeout && !cancelled() {
            for (s, v, at) in self.seen.lock().unwrap().iter() {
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
}

/// The real helper: Beacn's Mac app in our Darling kit, on a screen nobody
/// sees. It's switched on once the kit is published; until then the update
/// stops before downloading anything (see `fw_update::HELPER_KIT`).
struct DarlingDriver;

/// How long Beacn's app gets to start and find the device.
const APP_START: Duration = Duration::from_secs(30);

impl fw_update::Driver for DarlingDriver {
    fn run(&mut self, env: &fw_update::DriverEnv, ui: &dyn Progress) -> Result<fw_update::DriverEnd, Option<Fail>> {
        crate::fw_unpack::check_beacn_app(env.app).map_err(Fail::from_unpack)?;
        let plist = std::fs::read_to_string(env.app.join("Contents/Info.plist")).map_err(|e| Some(Fail::from_io(&e)))?;
        let exe = crate::fw_unpack::plist_string(&plist, "CFBundleExecutable")
            .ok_or_else(|| Some(Fail::Helper("the app has no program name".into())))?;
        ui.step(fw_update::Step::Start);
        ui.progress(None);
        let mut session = crate::fw_darling::HiddenSession::start(env.kit, env.work, &env.app.join("Contents/MacOS").join(exe))
            .map_err(|e| Some(Fail::Helper(format!("{e:?}"))))?;
        let from = Instant::now();
        while from.elapsed() < APP_START {
            if ui.cancelled() {
                session.stop();
                return Err(None);
            }
            if !session.running() {
                session.stop();
                return Err(Some(Fail::Helper("Beacn's app closed while starting".into())));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        // Pressing Update inside Beacn's app and following its progress
        // isn't written yet: what the app shows and asks only shows up with
        // a real device, which is checked last. Until then the update stops
        // here, before anything could reach the device's firmware.
        session.stop();
        Err(Some(Fail::HelperNotReady))
    }
}

impl qobject::FirmwareUpdate {
    pub fn start(mut self: Pin<&mut Self>, device_id: &QString, kind: &QString, serial: &QString, firmware: &QString) {
        if *self.busy() || fw_update::updating() {
            return;
        }
        let device = kind.to_string();
        // A firmware backup or restore may have a device in firmware mode.
        // Hold the same flag for the whole update, so neither starts while
        // Beacn's app is working either.
        let Some(mode) = crate::firmware_switch::ModeFlag::take() else {
            self.as_mut().set_device_id(device_id.clone());
            self.as_mut().set_outcome(QString::from("failed"));
            self.as_mut().set_message(QString::from(&Fail::Busy.message(&device)));
            return;
        };
        let target = fw_update::Target { device_id: device_id.to_string(), kind: kind_from(&device), serial: serial.to_string(), firmware: firmware.to_string() };
        self.rust().cancel.store(false, Ordering::SeqCst);
        self.as_mut().set_busy(true);
        self.as_mut().set_device_id(device_id.clone());
        self.as_mut().set_outcome(QString::default());
        self.as_mut().set_message(QString::default());
        self.as_mut().set_progress(-1.0);

        let job = match self.rust().pretend.clone() {
            Some((new, fail)) => {
                let (kit, installer, mut fetcher) = fw_update::pretend::downloads();
                fetcher.offline = fail == "offline";
                let seen = Arc::new(Mutex::new(None));
                Job {
                    target,
                    // The self-test's own throwaway folder.
                    cache: std::env::var_os("XDG_CONFIG_HOME").map(Into::into).unwrap_or_else(std::env::temp_dir),
                    kit: Some(kit),
                    installer,
                    fetcher: Box::new(fetcher),
                    driver: Box::new(fw_update::PretendDriver {
                        new_firmware: (!new.is_empty()).then_some(new),
                        fail: (fail == "notfound").then_some(Fail::DeviceNotFound),
                        seen: seen.clone(),
                        step_time: Duration::from_millis(150),
                    }),
                    seen: Box::new(fw_update::PretendSeen { seen }),
                    backup: None,
                    back_within: Duration::from_secs(5),
                }
            }
            None => Job {
                target,
                cache: fw_update::cache_dir(),
                kit: fw_update::HELPER_KIT,
                installer: fw_update::BEACN_MAC_INSTALLER,
                fetcher: Box::new(fw_update::CurlFetcher),
                driver: Box::new(DarlingDriver),
                seen: Box::new(FromWindow { seen: self.rust().seen.clone() }),
                backup: None,
                back_within: Duration::from_secs(120),
            },
        };
        let ui = ToWindow { qt: self.qt_thread(), cancel: self.rust().cancel.clone(), device: device.clone(), current: Mutex::new(Step::Ready) };
        let qt = self.qt_thread();
        let label = device.clone();
        let spawned = std::thread::Builder::new().name("lantern-firmware-update".into()).spawn(move || {
            let outcome = fw_update::run(job, &ui);
            drop(mode);
            match &outcome {
                Outcome::Failed(f) => log::warn!("firmware update didn't finish: {}", f.detail()),
                other => log::info!("firmware update ended: {}", other.key()),
            }
            let msg = outcome.message(&device);
            let _ = qt.queue(move |mut me| {
                me.as_mut().set_busy(false);
                me.as_mut().set_can_cancel(false);
                me.as_mut().set_progress(if outcome.key() == "updated" { 1.0 } else { -1.0 });
                me.as_mut().set_step(QString::default());
                me.as_mut().set_text(QString::default());
                me.as_mut().set_outcome(QString::from(outcome.key()));
                me.as_mut().set_message(QString::from(&msg));
            });
        });
        if let Err(e) = spawned {
            log::warn!("couldn't start the firmware update: {e}");
            self.as_mut().set_busy(false);
            self.as_mut().set_outcome(QString::from("failed"));
            self.as_mut().set_message(QString::from(&Fail::Io(e.to_string()).message(&label)));
        }
    }

    pub fn cancel(mut self: Pin<&mut Self>) {
        if *self.busy() && *self.can_cancel() {
            self.rust().cancel.store(true, Ordering::SeqCst);
            self.as_mut().set_text(QString::from("Stopping…"));
        }
    }

    pub fn seen(&self, serial: &QString, firmware: &QString) {
        let mut list = self.rust().seen.lock().unwrap();
        list.retain(|(_, _, at)| at.elapsed() < Duration::from_secs(600));
        list.push((serial.to_string(), firmware.to_string(), Instant::now()));
        if list.len() > 200 {
            list.remove(0);
        }
    }

    pub fn dismiss(mut self: Pin<&mut Self>) {
        if !*self.busy() {
            self.as_mut().set_outcome(QString::default());
            self.as_mut().set_message(QString::default());
            self.as_mut().set_device_id(QString::default());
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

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

    struct Steps(Mutex<Vec<Step>>);
    impl fw_update::Progress for Steps {
        fn step(&self, s: Step) {
            self.0.lock().unwrap().push(s);
        }
        fn progress(&self, _: Option<f64>) {}
        fn cancelled(&self) -> bool {
            false
        }
    }

    struct NeverBack;
    impl fw_update::SeenAfter for NeverBack {
        fn wait_for(&self, _: &str, _: &str, _: Duration, _: &dyn Fn() -> bool) -> Option<String> {
            None
        }
    }

    /// The whole update as Lantern runs it after Continue, with the real
    /// unpacking and the real hidden Darling run of Beacn's app, against
    /// the pretend Mic. Needs LANTERN_TEST_KIT_CPIO (our Darling, packed
    /// the way the published kit will be, built with the pretend Mic) and
    /// LANTERN_TEST_BEACN_PKG (Beacn's Mac installer, downloaded for the
    /// test and deleted after), so it is not part of the normal run. Until
    /// the step inside Beacn's app is written (it needs the real Mic) the
    /// run ends with "not ready", having changed nothing.
    #[test]
    #[ignore]
    fn the_whole_update_runs_hidden_and_leaves_nothing() {
        let kit = PathBuf::from(std::env::var("LANTERN_TEST_KIT_CPIO").unwrap());
        let installer = PathBuf::from(std::env::var("LANTERN_TEST_BEACN_PKG").unwrap());
        let cache = std::env::temp_dir().join(format!("lantern-e2e-{}", std::process::id()));
        std::fs::create_dir_all(&cache).unwrap();
        let fake_kit = fw_update::Download { url: "https://github.com/kit", min_size: 0, max_size: 1 << 31, sha256: None };
        let job = fw_update::Job {
            target: fw_update::Target { device_id: "mic".into(), kind: kind_from("Beacn Mic"), serial: "PRETEND0001".into(), firmware: "1.2.0.81".into() },
            cache: cache.clone(),
            kit: Some(fake_kit),
            installer: fw_update::BEACN_MAC_INSTALLER,
            fetcher: Box::new(LocalFiles { kit, installer }),
            driver: Box::new(DarlingDriver),
            seen: Box::new(NeverBack),
            backup: None,
            back_within: Duration::from_secs(1),
        };
        // The pretend Mic's own log (counts and sizes only): when given,
        // Beacn's app must have got as far as it can without the real Mic.
        let pretend_log = std::env::var_os("LANTERN_TEST_PRETEND_LOG").map(PathBuf::from);
        if let Some(l) = &pretend_log {
            std::fs::write(l, "").unwrap();
        }
        let steps = Steps(Mutex::new(Vec::new()));
        let started = Instant::now();
        let outcome = fw_update::run(job, &steps);
        eprintln!("took {:?}, steps {:?}, outcome {:?}", started.elapsed(), steps.0.lock().unwrap(), outcome);
        assert_eq!(outcome, Outcome::Failed(Fail::HelperNotReady));
        assert_eq!(
            *steps.0.lock().unwrap(),
            vec![Step::Ready, Step::Helper, Step::Download, Step::Unpack, Step::Start, Step::Clean],
            "every step up to starting Beacn's app"
        );
        assert!(started.elapsed() >= APP_START, "Beacn's app kept running hidden for the whole wait");
        assert!(!fw_update::updating());
        if let Some(l) = &pretend_log {
            let seen = std::fs::read_to_string(l).unwrap();
            assert!(seen.contains("command 80"), "Beacn's app didn't reach the pretend Mic:\n{seen}");
        }
        let left = cache.join("lantern-audio").join("firmware-update");
        assert!(!left.exists() || std::fs::read_dir(&left).unwrap().next().is_none(), "the work folder is gone");
        std::fs::remove_dir_all(&cache).unwrap();
    }
}

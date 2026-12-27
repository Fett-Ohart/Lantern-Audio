// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! `lantern-audio updater-by-hand <helper kit> <folder> [look|update]`: the
//! first real firmware update through our Darling, on one mixer whose owner
//! has said yes to it. Not in the window and not in the help text.
//!
//! Beacn's app runs on the hidden screen as always, but a window shows that
//! screen and takes the person's mouse there (`fw_mirror.rs`), so they press
//! Update themselves; Lantern presses nothing. Around it:
//!
//! - `look` (the default) only takes the look-only kit, which can't write to
//!   a device, with a Mic, a Studio or a mixer. It shows whether the window
//!   and its buttons work;
//! - `update` only starts with exactly one Beacn device plugged in, a Mix or
//!   Mix Create, with older firmware than the newest known. Beacn's app
//!   sends its own settings to every device it finds, so the others have to
//!   be unplugged first;
//! - nothing here ever closes Beacn's app during an update, not even Ctrl+C
//!   or closing the window: it may be writing. It ends when the app ends or,
//!   once the person says that the update is over, when the file `finished`
//!   appears in the folder.
//!
//! The folder gets `report.txt` and Darling's log, both without serials.

use crate::device_api::DeviceKind;
use crate::fw_darling::HiddenSession;
use crate::fw_mirror::Mirror;
use crate::fw_update::{self, Download, Driver, DriverEnd, DriverEnv, Fail, Job, Outcome, Progress, SeenAfter, Step, Target};
use crate::{devices, firmware_news, updater_look};
use anyhow::{Context, Result, bail};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The file that says the person is done.
const FINISHED: &str = "finished";
/// The hidden screen: a little more than Beacn's window (1402 by 822), as
/// its questions open in the middle of the screen.
const SCREEN: (u32, u32) = (1440, 830);
const TITLE: &str = "Beacn's app, shown by Lantern Audio";
/// How long the device gets to be back and readable once Beacn's app closed.
const BACK_WITHIN: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    Look,
    Update,
}

/// One device as Lantern reads it.
#[derive(Clone, Debug, PartialEq)]
struct Found {
    model: String,
    serial: String,
    firmware: String,
}

/// Prints a line; a terminal that is gone doesn't matter.
fn say(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

fn read_all() -> Vec<Result<Found, String>> {
    devices::scan()
        .into_iter()
        .map(|d| d.detail.map(|(serial, firmware)| Found { model: d.model.to_string(), serial, firmware }))
        .collect()
}

fn kind_of(model: &str) -> Option<DeviceKind> {
    DeviceKind::ALL.into_iter().find(|k| model == k.label())
}

/// The one device this may run with, or why not.
fn choose(found: &[Result<Found, String>], way: Way) -> Result<(Found, DeviceKind), String> {
    let [one] = found else {
        return Err(if found.is_empty() {
            "No Beacn device is plugged in.".into()
        } else {
            "More than one Beacn device is plugged in. Unplug all but the one this is for: Beacn's app changes settings on every device it finds.".into()
        });
    };
    let one = one.clone().map_err(|e| format!("The device couldn't be read: {e}"))?;
    let kind = kind_of(&one.model).ok_or("Lantern Audio doesn't know this model.")?;
    if way == Way::Look {
        return Ok((one, kind));
    }
    if !matches!(kind, DeviceKind::Mix | DeviceKind::MixCreate) {
        return Err("This first real update is only for a Mix or Mix Create.".into());
    }
    if firmware_news::newer_than(kind, &one.firmware).is_none() {
        return Err(format!("Its firmware is {}, and the newest Lantern Audio knows of is {}. There's nothing to update.", one.firmware, firmware_news::newest(kind)));
    }
    Ok((one, kind))
}

/// Reads the device with this serial again, by opening it. Only before
/// Beacn's app starts and after it has ended.
struct Again;

/// A device may still answer with its old firmware for a moment before it
/// restarts into the new one, so the old version counts only after this.
const STILL_OLD: Duration = Duration::from_secs(45);

/// Waits until `read` finds the device with another firmware than `before`.
/// The old one is only believed once `still_old` is over.
fn wait_new(read: &dyn Fn() -> Vec<Result<Found, String>>, serial: &str, before: &str, still_old: Duration, timeout: Duration, pause: Duration, cancelled: &dyn Fn() -> bool) -> Option<String> {
    let from = Instant::now();
    loop {
        let now = read().into_iter().flatten().find(|d| d.serial == serial).map(|d| d.firmware);
        match now {
            Some(v) if v != before || from.elapsed() >= still_old => return Some(v),
            _ if cancelled() || from.elapsed() > timeout => return now,
            _ => std::thread::sleep(pause),
        }
    }
}

/// What can be said of the device once everything is over.
fn state_of(found: &[Result<Found, String>], serial: &str) -> String {
    if let Some(d) = found.iter().flatten().find(|d| d.serial == serial) {
        return d.firmware.clone();
    }
    match found.iter().find_map(|d| d.as_ref().err()) {
        Some(e) => format!("a Beacn device is there but can't be read: {e}"),
        None if found.is_empty() => "no Beacn device is there".into(),
        None => "another Beacn device is there, not this one".into(),
    }
}

impl SeenAfter for Again {
    fn wait_for(&self, serial: &str, before: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> Option<String> {
        wait_new(&read_all, serial, before, STILL_OLD, timeout, Duration::from_secs(2), cancelled)
    }
    fn present(&self, serial: &str) -> bool {
        read_all().iter().flatten().any(|d| d.serial == serial)
    }
    fn two_of(&self, _: &str) -> bool {
        read_all().len() > 1
    }
    fn serials(&self) -> Vec<String> {
        read_all().into_iter().flatten().map(|d| d.serial).collect()
    }
}

struct ByHand {
    folder: PathBuf,
    way: Way,
    /// How Beacn's app ended, for the report.
    ended: Arc<Mutex<String>>,
}

impl Driver for ByHand {
    fn run(&mut self, env: &DriverEnv, ui: &dyn Progress) -> Result<DriverEnd, Option<Fail>> {
        let locked = updater_look::look_only(env.kit);
        if locked != (self.way == Way::Look) {
            return Err(Some(Fail::Helper("this helper kit is not the one for this run, so nothing was started".into())));
        }
        Mirror::possible().map_err(|e| Some(Fail::Helper(e)))?;
        crate::fw_unpack::check_beacn_app(env.app).map_err(Fail::from_unpack)?;
        let plist = std::fs::read_to_string(env.app.join("Contents/Info.plist")).map_err(|e| Some(Fail::from_io(&e)))?;
        let exe = crate::fw_unpack::plist_string(&plist, "CFBundleExecutable").ok_or_else(|| Some(Fail::Helper("the app has no program name".into())))?;
        ui.step(Step::Start);
        // From the moment the app is open the person may press Update at
        // any time, so an update counts as begun before it starts.
        if self.way == Way::Update {
            // A stop asked for since the last look still counts.
            if ui.cancelled() {
                return Err(None);
            }
            ui.step(Step::Update);
        }
        let mut session = HiddenSession::start_sized(env.kit, env.work, &env.app.join("Contents/MacOS").join(exe), env.writing.clone(), SCREEN).map_err(|e| {
            // It didn't start, so nothing was begun.
            env.writing.store(false, Ordering::SeqCst);
            Some(Fail::Helper(format!("{e:?}")))
        })?;
        let from = Instant::now();
        let mut mirror = match Mirror::open(session.display(), SCREEN, TITLE) {
            Ok(m) => Some(m),
            Err(e) => {
                // Nobody has seen the app yet, so nobody pressed anything.
                env.writing.store(false, Ordering::SeqCst);
                session.stop();
                return Err(Some(Fail::Helper(e)));
            }
        };
        let mut looked = Instant::now();
        let how = loop {
            let closing = mirror.as_mut().is_some_and(|m| m.turn(true, &mut || {}).closing);
            // Neither in an update: `Watch` refuses to cancel there.
            if closing && self.way == Way::Look {
                break "The window was closed";
            }
            if ui.cancelled() {
                break "It was stopped";
            }
            if let (true, Some(m)) = (closing, &mirror) {
                m.title("This window stays open until the update is over. Say so in the chat.");
            }
            if looked.elapsed() > Duration::from_millis(500) {
                looked = Instant::now();
                // Its own look too: the app may have started itself anew.
                if !session.running() && !app_alive(env.app) {
                    break "Beacn's app ended by itself";
                }
                if self.folder.join(FINISHED).exists() {
                    break "The person said it was over";
                }
                // Closed by force, or the desktop's screen restarted: the app
                // goes on, so show it again as soon as that works.
                if mirror.as_ref().is_none_or(Mirror::lost) {
                    drop(mirror.take());
                    mirror = Mirror::open(session.display(), SCREEN, TITLE).ok();
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        };
        let secs = from.elapsed().as_secs();
        *self.ended.lock().unwrap_or_else(|p| p.into_inner()) = format!("{how} after {secs} seconds.");
        // It holds on to the hidden screen, which goes next.
        drop(mirror);
        // The app has ended, or the person said the update is over.
        env.writing.store(false, Ordering::SeqCst);
        session.stop();
        if let Err(e) = fw_update::keep_log(&env.work.join("darling.log"), &self.folder, std::slice::from_ref(&env.target.serial)) {
            log::warn!("couldn't keep the log: {e}");
        }
        if how == "Beacn's app ended by itself" && secs < 10 {
            return Err(Some(Fail::Helper(format!("Beacn's app closed after {secs} seconds"))));
        }
        Ok(if self.way == Way::Update { DriverEnd::Updated } else { DriverEnd::UpToDate })
    }
}

unsafe extern "C" {
    fn signal(number: i32, how: usize) -> usize;
}

/// Whether a program from inside `app` runs, whoever started it.
fn app_alive(app: &Path) -> bool {
    let want = format!("{}/Contents/", app.display());
    let Ok(dir) = std::fs::read_dir("/proc") else { return false };
    dir.flatten().any(|p| std::fs::read(p.path().join("cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains(&want)))
}

struct Say {
    stop: Arc<AtomicBool>,
    began: Arc<AtomicBool>,
}

impl Progress for Say {
    fn step(&self, step: Step) {
        if step == Step::Update {
            self.began.store(true, Ordering::SeqCst);
        }
        say(match step {
            Step::Ready | Step::Backup => "Getting ready",
            Step::Helper => "Unpacking our helper",
            Step::Download => "Downloading Beacn's app from Beacn",
            Step::Unpack => "Unpacking it",
            Step::Start => "Opening Beacn's app.",
            Step::Update => "Beacn's app may write to the device from now on. Don't unplug it and don't switch the PC off.",
            Step::Check => "Waiting for the device and reading its firmware",
            Step::Clean => "Deleting the helper and Beacn's app again",
        });
    }
    fn progress(&self, _: Option<f64>) {}
    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

pub fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let (kit, folder, way) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [k, f] | [k, f, "look"] => (PathBuf::from(k), PathBuf::from(f), Way::Look),
        [k, f, "update"] => (PathBuf::from(k), PathBuf::from(f), Way::Update),
        _ => bail!("use: lantern-audio updater-by-hand <helper kit> <folder> [look|update]"),
    };
    if !kit.is_file() || !folder.is_dir() {
        bail!("There's no helper kit or no folder at that place.");
    }
    if folder.join(FINISHED).exists() {
        bail!("The folder still has the file \"{FINISHED}\" from an earlier run. Take it out first.");
    }
    if crate::app_instance::is_running(&crate::app_instance::socket_path()) {
        bail!("Lantern Audio is open. Quit it from its tray icon first, then run this again.");
    }
    if let Err(e) = Mirror::possible() {
        bail!("Beacn's app can't be shown here: {e}.");
    }
    // Before any device is opened: Beacn's app of an earlier run may still be
    // at work, if this program was ended by force.
    let work = fw_update::cache_dir().join("lantern-audio/firmware-update/darling-prefix");
    if !crate::fw_darling::session_processes(&work).is_empty() {
        bail!("Beacn's app from an earlier run is still open. Don't unplug the device, and don't start this again.");
    }
    // Held to the end, so that neither Lantern Audio nor a second one of
    // these starts meanwhile and talks to the device.
    let place = crate::app_instance::claim(&crate::app_instance::socket_path()).context("Keeping Lantern Audio closed meanwhile")?;
    crate::app_instance::serve(place, |_| {}, |_, _| "no A Beacn device is being updated.".into());
    let Some(_mode) = crate::firmware_switch::ModeFlag::take() else { bail!("A firmware job is running.") };
    let (device, kind) = choose(&read_all(), way).map_err(|e| anyhow::anyhow!(e))?;
    say(&format!("{}, firmware {}", kind.label(), device.firmware));
    let began = Arc::new(AtomicBool::new(false));

    let stop = Arc::new(AtomicBool::new(false));
    {
        let (stop, began) = (stop.clone(), began.clone());
        ctrlc::set_handler(move || {
            if began.load(Ordering::SeqCst) {
                say("\nBeacn's app may be writing, so this doesn't stop it. Close Beacn's app when the update is over.");
            }
            stop.store(true, Ordering::SeqCst);
        })?;
    }
    // Ctrl+\ would end this program and leave Beacn's app alone.
    // SAFETY: sets how one signal is treated, 1 being "ignore it".
    unsafe {
        signal(3, 1);
    }
    let ended_how = Arc::new(Mutex::new(String::new()));
    let job = Job {
        target: Target { device_id: "by-hand".into(), kind, serial: device.serial.clone(), firmware: device.firmware.clone() },
        cache: fw_update::cache_dir(),
        kit: Some(Download { url: "file", min_size: 0, max_size: 1 << 31, sha256: None }),
        installer: fw_update::BEACN_MAC_INSTALLER,
        own_installer: None,
        fetcher: Box::new(updater_look::LocalKit(kit)),
        driver: Box::new(ByHand { folder: folder.clone(), way, ended: ended_how.clone() }),
        seen: Box::new(Again),
        backup: match way {
            Way::Look => fw_update::BeforeUpdate::Skip(fw_update::SkipBackup::look_only()),
            // A mixer keeps no settings of its own; Lantern Audio holds them.
            Way::Update => fw_update::BeforeUpdate::SettingsSaved,
        },
        back_within: BACK_WITHIN,
        need_space: fw_update::NEED_SPACE,
        system: fw_update::system_libc(),
        updating: &fw_update::UPDATING,
        log_dir: None, // the driver keeps it, however this ends
        keep_awake: true,
    };
    let outcome = fw_update::run(job, &Say { stop, began });
    let ended = match (&outcome, way) {
        (Outcome::UpToDate, Way::Look) => "Beacn's app was open and could only look.".to_string(),
        (o, _) => format!("{} ({o:?})", o.message(kind.label())),
    };
    let how = ended_how.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let text = format!(
        "Lantern Audio {}, updater by hand, {way:?}\n{}\nFirmware before: {}\nFirmware now: {}\n{how}\n{ended}\n",
        crate::version_text(),
        kind.label(),
        device.firmware,
        state_of(&read_all(), &device.serial),
    )
    .replace(&device.serial, "(serial)");
    write_report(&folder, &text)?;
    say(&format!("\n{text}"));
    Ok(())
}

fn write_report(folder: &Path, text: &str) -> Result<()> {
    std::fs::write(folder.join("report.txt"), text).context("Saving the report")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(model: &str, firmware: &str) -> Result<Found, String> {
        Ok(Found { model: model.into(), serial: "s".into(), firmware: firmware.into() })
    }

    #[test]
    fn every_model_name_lantern_prints_is_known() {
        use beacn_lib::manager::DeviceType as D;
        for (t, k) in [(D::BeacnMic, DeviceKind::Mic), (D::BeacnStudio, DeviceKind::Studio), (D::BeacnMix, DeviceKind::Mix), (D::BeacnMixCreate, DeviceKind::MixCreate)] {
            assert_eq!(kind_of(devices::friendly(t)), Some(k));
        }
    }

    #[test]
    fn a_real_update_only_starts_with_one_older_mixer_alone() {
        let mix = devices::friendly(beacn_lib::manager::DeviceType::BeacnMix);
        let mic = devices::friendly(beacn_lib::manager::DeviceType::BeacnMic);
        assert!(choose(&[dev(mix, "1.1.0.1")], Way::Update).is_ok());
        for (found, why) in [
            (vec![], "No Beacn"),
            (vec![dev(mix, "1.1.0.1"), dev(mic, "1.3.2.199")], "More than one"),
            (vec![dev(mix, "1.1.0.1"), Err("busy".into())], "More than one"),
            (vec![Err("busy".into())], "couldn't be read"),
            (vec![dev(mic, "1.0.0.1")], "only for a Mix"),
            (vec![dev(mix, "1.2.1.84")], "nothing to update"),
            (vec![dev(mix, "9.0.0.0")], "nothing to update"),
            (vec![dev(mix, "unknown")], "nothing to update"),
        ] {
            let said = choose(&found, Way::Update).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
        assert!(choose(&[dev(mic, "1.3.2.199")], Way::Look).is_ok());
    }

    /// The old version isn't believed at once, a restart in between doesn't
    /// matter, and what is there at the end is said as it is.
    #[test]
    fn a_device_slow_to_come_back_is_waited_for() {
        let mix = "Beacn Mix";
        let ms = Duration::from_millis;
        let go = |answers: Vec<Vec<Result<Found, String>>>, still: u64| {
            let left = std::cell::RefCell::new(answers);
            let read = move || {
                let mut l = left.borrow_mut();
                if l.len() > 1 { l.remove(0) } else { l[0].clone() }
            };
            wait_new(&read, "s", "1.0.0.1", ms(still), ms(200), ms(1), &|| false)
        };
        let old = || vec![dev(mix, "1.0.0.1")];
        assert_eq!(go(vec![old(), vec![], vec![Err("busy".into())], vec![dev(mix, "2.0.0.0")]], 10_000).as_deref(), Some("2.0.0.0"));
        assert_eq!(go(vec![old()], 20).as_deref(), Some("1.0.0.1"), "it stayed old");
        assert_eq!(go(vec![old(), vec![]], 10_000), None, "gone for good");
        assert_eq!(state_of(&old(), "s"), "1.0.0.1");
        assert!(state_of(&[Err("busy".into())], "s").contains("can't be read: busy"));
        assert!(state_of(&[], "s").contains("no Beacn"));
    }

    #[test]
    fn an_app_started_anew_is_seen() {
        let app = std::env::temp_dir().join(format!("lantern-alive-{}/B.app", std::process::id()));
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        assert!(!app_alive(&app));
        std::fs::write(app.join("Contents/x"), "sleep 30; :").unwrap();
        let mut c = std::process::Command::new("sh").arg(app.join("Contents/x")).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(app_alive(&app));
        let _ = c.kill();
        let _ = c.wait();
        let _ = std::fs::remove_dir_all(app.parent().unwrap());
    }

    /// The wrong kit for a run starts nothing: the lock belongs to a look,
    /// and a kit without it to an update.
    #[test]
    fn the_wrong_kit_starts_nothing() {
        struct Quiet;
        impl Progress for Quiet {
            fn step(&self, _: Step) {
                panic!("nothing may start");
            }
            fn progress(&self, _: Option<f64>) {}
            fn cancelled(&self) -> bool {
                false
            }
        }
        let dir = std::env::temp_dir().join(format!("lantern-by-hand-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = Target { device_id: "x".into(), kind: DeviceKind::Mix, serial: "s".into(), firmware: "1.0.0.1".into() };
        let env = DriverEnv { work: &dir, kit: &dir, app: &dir, target: &target, seen: &Again, writing: Arc::default() };
        let mut d = ByHand { folder: dir.clone(), way: Way::Look, ended: Arc::default() };
        assert!(matches!(d.run(&env, &Quiet), Err(Some(Fail::Helper(_)))));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

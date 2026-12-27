// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! `lantern-audio updater-look <helper kit> <report file>`: the one check the
//! firmware updater still needs from a real Mic or Studio. Not in the window
//! and not in the help text; run by a helper on the person's PC once the
//! person has said yes to it.
//!
//! It asks: does the device answer Beacn's own app when the app runs in our
//! Darling? Beacn's app runs out of sight, exactly as for an update, for
//! about a minute and is then deleted. It can't update or change anything:
//!
//! - it needs the special look-only helper kit, whose USB code lets through
//!   only requests that read, and the short message Beacn's app always sends
//!   second (command 80, at most four times), whose answer is what this
//!   check is for (see HostUSBLookOnly.h in the Darling patches). It refuses
//!   every known setting change, every unknown command and anything about
//!   firmware;
//! - nobody presses anything in Beacn's app;
//! - every setting is read before and after and compared.
//!
//! The report holds the kind, command byte, length and result of each
//! request: never the contents, a serial, a path or the PC's name.

use crate::device_api::DeviceKind;
use crate::fw_update::{self, Download, DriverEnd, DriverEnv, Fail, Fetcher, Job, Outcome, Progress, SeenAfter, Step, Target};
use anyhow::{Context, Result, bail};
use beacn_lib::MaybeFuture;
use beacn_lib::audio::open_audio_device;
use beacn_lib::manager::{DeviceLocation, get_beacn_mic_devices, get_beacn_studio_devices};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long Beacn's app runs.
const LOOK_FOR: Duration = Duration::from_secs(60);
/// The look-only kit says so in this file, and both of its USB parts hold
/// the place of the look-only log, which only a look-only build has.
const LOOK_ONLY: &str = "LOOK-ONLY";
const USB_PARTS: [&str; 2] = [
    "libexec/darling/usr/sbin/iokitd",
    "libexec/darling/System/Library/Extensions/IOUSBHostFamily.kext/Contents/PlugIns/IOUSBLib.bundle/Contents/MacOS/IOUSBLib",
];
const LOOK_MARK: &[u8] = b"lantern-look-only-1";
/// Where the kit's USB code writes its lines, inside Darling's own folder.
const TRACE: &str = "darling-prefix/private/var/tmp/lantern-look.log";
/// Longest trace put in a report, in lines.
const MOST_LINES: usize = 600;

/// The helper kit from a file here; Beacn's app from Beacn's download.
pub(crate) struct LocalKit(pub(crate) PathBuf);

impl Fetcher for LocalKit {
    fn fetch(&self, what: &Download, to: &Path, progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<(), Option<Fail>> {
        if what.url == fw_update::BEACN_MAC_INSTALLER.url {
            return fw_update::CurlFetcher.fetch(what, to, progress, cancelled);
        }
        std::fs::copy(&self.0, to).map(drop).map_err(|e| Some(Fail::from_io(&e)))
    }
}

/// Runs Beacn's app for a while and keeps what our USB code noted.
struct LookDriver {
    trace: Arc<Mutex<String>>,
}

impl fw_update::Driver for LookDriver {
    fn run(&mut self, env: &DriverEnv, ui: &dyn Progress) -> Result<DriverEnd, Option<Fail>> {
        if !look_only(env.kit) {
            return Err(Some(Fail::Helper("this helper kit isn't the look-only one, so nothing was started".into())));
        }
        crate::fw_unpack::check_beacn_app(env.app).map_err(Fail::from_unpack)?;
        let plist = std::fs::read_to_string(env.app.join("Contents/Info.plist")).map_err(|e| Some(Fail::from_io(&e)))?;
        let exe = crate::fw_unpack::plist_string(&plist, "CFBundleExecutable").ok_or_else(|| Some(Fail::Helper("the app has no program name".into())))?;
        ui.step(Step::Start);
        let mut session = crate::fw_darling::HiddenSession::start(env.kit, env.work, &env.app.join("Contents/MacOS").join(exe), env.writing.clone())
            .map_err(|e| Some(Fail::Helper(format!("{e:?}"))))?;
        let from = Instant::now();
        let mut early = None;
        while from.elapsed() < LOOK_FOR && early.is_none() {
            if ui.cancelled() {
                early = Some(None);
            } else if !session.running() {
                early = Some(Some(Fail::Helper(format!("Beacn's app closed after {} seconds", from.elapsed().as_secs()))));
            } else if !env.seen.present(&env.target.serial) {
                early = Some(Some(Fail::Unplugged));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        session.stop();
        if let Ok(t) = std::fs::read_to_string(env.work.join(TRACE)) {
            *self.trace.lock().unwrap_or_else(|p| p.into_inner()) = t;
        }
        match early {
            Some(e) => Err(e),
            None => Ok(DriverEnd::UpToDate),
        }
    }
}

/// Is this really the kit that can't change anything?
pub(crate) fn look_only(kit: &Path) -> bool {
    kit.join(LOOK_ONLY).is_file()
        && USB_PARTS.iter().all(|p| std::fs::read(kit.join(p)).is_ok_and(|b| b.windows(LOOK_MARK.len()).any(|w| w == LOOK_MARK)))
}

fn plugged() -> Vec<(DeviceLocation, DeviceKind)> {
    let mics = get_beacn_mic_devices().wait().into_iter().map(|l| (l, DeviceKind::Mic));
    mics.chain(get_beacn_studio_devices().wait().into_iter().map(|l| (l, DeviceKind::Studio))).collect()
}

/// Only looks at which devices are plugged in; never opens one.
struct StillThere(DeviceLocation);

impl SeenAfter for StillThere {
    fn wait_for(&self, _: &str, _: &str, _: Duration, _: &dyn Fn() -> bool) -> Option<String> {
        None
    }
    fn present(&self, _: &str) -> bool {
        plugged().iter().any(|(l, _)| *l == self.0)
    }
}

struct Say(Arc<AtomicBool>);

impl Progress for Say {
    fn step(&self, step: Step) {
        println!("{}", match step {
            Step::Ready => "Getting ready",
            Step::Backup => "Saving a copy",
            Step::Helper => "Unpacking our helper",
            Step::Download => "Downloading Beacn's app from Beacn",
            Step::Unpack => "Unpacking it",
            Step::Start => "Running it out of sight for a minute, look only",
            Step::Update | Step::Check => "Checking",
            Step::Clean => "Deleting it again",
        });
    }
    fn progress(&self, _: Option<f64>) {}
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// What the trace comes to: what was let through, refused and answered.
pub fn digest(trace: &str) -> String {
    // <time> <what> cmd=<hex or -> len=<n> <sent|refused|other> [result]
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for l in trace.lines() {
        let words: Vec<&str> = l.split_whitespace().skip(1).filter(|w| !w.starts_with("len=") && !w.starts_with("got=")).collect();
        if !words.is_empty() {
            *counts.entry(words.join(" ")).or_default() += 1;
        }
    }
    let mut out = String::new();
    for (what, n) in counts {
        out.push_str(&format!("  {n:>5} x {what}\n"));
    }
    out
}

/// The trace in order, with times from its start and runs of the same
/// lines (waiting for an answer is hundreds of them) counted instead.
fn in_order(trace: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    // The last few different lines and how often each has come since.
    let mut run: Vec<(String, usize)> = vec![];
    let mut zero = None;
    let flush = |run: &mut Vec<(String, usize)>, out: &mut Vec<String>| {
        for (l, n) in run.drain(..) {
            if n > 0 {
                out.push(format!("         ... and {n} more of: {l}"));
            }
        }
    };
    for l in trace.lines() {
        let Some((at, what)) = l.split_once(' ') else { continue };
        let at: f64 = at.parse().unwrap_or(0.0);
        let from = *zero.get_or_insert(at);
        if let Some((_, n)) = run.iter_mut().find(|(k, _)| k == what) {
            *n += 1;
            continue;
        }
        if run.len() >= 3 {
            flush(&mut run, &mut out);
        }
        run.push((what.to_string(), 0));
        out.push(format!("{:8.3} {what}", at - from));
    }
    flush(&mut run, &mut out);
    out
}

pub fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let [kit, report] = &args[..] else { bail!("use: lantern-audio updater-look <helper kit> <report file>") };
    let kit = PathBuf::from(kit);
    if !kit.is_file() {
        bail!("There's no helper kit at that place.");
    }
    if crate::app_instance::is_running(&crate::app_instance::socket_path()) {
        bail!("Lantern Audio is open. Quit it from its tray icon first, then run this again.");
    }
    // The same check the updater makes: never while a device is, or may be,
    // in its firmware mode. Held for the whole run.
    let Some(_mode) = crate::firmware_switch::ModeFlag::take() else { bail!("A firmware job is running.") };
    let Some((loc, kind)) = plugged().into_iter().next() else { bail!("No Beacn Mic or Studio is plugged in.") };
    let read = || -> Result<(crate::beacn_model::DeviceSettings, Vec<String>, String)> {
        let dev = open_audio_device(loc.clone()).wait().map_err(|e| anyhow::anyhow!("{}", crate::usb_backend::plain_problem(&e)))?;
        let (s, missing, halt) = crate::gear_check::read_all(&*dev, kind, &|| false, &mut || {});
        if let Some(h) = halt {
            bail!("{}", h.text());
        }
        Ok((s, missing, dev.get_version().to_string()))
    };
    let (before, missed, firmware) = read().context("Reading the device first")?;

    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst))?;
    }
    let trace = Arc::new(Mutex::new(String::new()));
    let job = Job {
        target: Target { device_id: "look".into(), kind, serial: "look".into(), firmware: firmware.clone() },
        cache: fw_update::cache_dir(),
        kit: Some(Download { url: "file", min_size: 0, max_size: 1 << 31, sha256: None }),
        installer: fw_update::BEACN_MAC_INSTALLER,
        own_installer: None,
        fetcher: Box::new(LocalKit(kit)),
        driver: Box::new(LookDriver { trace: trace.clone() }),
        seen: Box::new(StillThere(loc.clone())),
        // This kit can't write, so there's nothing to back up for.
        backup: fw_update::BeforeUpdate::Skip(fw_update::SkipBackup::look_only()),
        back_within: Duration::from_secs(1),
        need_space: fw_update::NEED_SPACE,
        system: fw_update::system_libc(),
        updating: &fw_update::UPDATING,
        log_dir: None,
        keep_awake: false,
    };
    let outcome = fw_update::run(job, &Say(stop));
    let ended = match &outcome {
        Outcome::UpToDate => "Beacn's app ran for the whole minute.".to_string(),
        Outcome::Cancelled => "Stopped early.".to_string(),
        Outcome::Failed(f) => format!("Ended early: {f:?}"),
        Outcome::Updated(_) | Outcome::Same(_) => unreachable!("this driver never updates"),
    };
    // Beacn's app has let go of the device by now; give Linux a moment.
    std::thread::sleep(Duration::from_secs(2));
    let same = match read() {
        Ok((after, missed_now, fw)) if fw == firmware => {
            let mut off = crate::gear_check::differ(&before, &after);
            // One that couldn't be read either time is said apart, not as
            // the same or as changed.
            let mut unread = missed.clone();
            unread.extend(missed_now.into_iter().filter(|p| !missed.contains(p)));
            off.retain(|p, _| !unread.contains(p));
            let unread = if unread.is_empty() { String::new() } else { format!(" These couldn't be read both times, so they weren't compared: {}.", unread.join(", ")) };
            if off.is_empty() && !unread.is_empty() { format!("Every setting that was read both times and the firmware version are the same as before.{unread}") } else if off.is_empty() { "Every setting and the firmware version are the same as before.".to_string() } else { format!("Settings that differ now: {}.{unread}", off.keys().cloned().collect::<Vec<_>>().join(", ")) }
        }
        Ok((_, _, fw)) => format!("The firmware version reads {fw} now, and read {firmware} before."),
        Err(e) => format!("The device couldn't be read again afterwards: {e}"),
    };
    let trace = trace.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let asked = trace.lines().count();
    let lines = in_order(&trace);
    let shown = lines.iter().take(MOST_LINES).cloned().collect::<Vec<_>>().join("\n");
    let text = format!(
        "Lantern Audio {} updater look (nothing updated, look only)\n{}, firmware {firmware}\n{ended}\n{same}\n\nWhat Beacn's app asked the device ({} lines), by kind:\n{}\nIn order{}:\n{shown}\n",
        crate::version_text(),
        kind.label(),
        asked,
        digest(&trace),
        if lines.len() > MOST_LINES { " (the first ones)" } else { "" },
    );
    std::fs::write(report, &text).context("Saving the report")?;
    println!("{ended}\n{same}\n{asked} lines noted. The report is saved.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kit_without_the_look_only_mark_starts_nothing() {
        let dir = std::env::temp_dir().join(format!("lantern-look-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/darling"), "").unwrap();
        let target = Target { device_id: "x".into(), kind: DeviceKind::Mic, serial: "x".into(), firmware: "1".into() };
        struct Here;
        impl SeenAfter for Here {
            fn wait_for(&self, _: &str, _: &str, _: Duration, _: &dyn Fn() -> bool) -> Option<String> {
                None
            }
        }
        let env = DriverEnv { work: &dir, kit: &dir, app: &dir, target: &target, seen: &Here, writing: Arc::default() };
        let r = fw_update::Driver::run(&mut LookDriver { trace: Arc::default() }, &env, &Say(Arc::default()));
        assert!(matches!(&r, Err(Some(Fail::Helper(w))) if w.contains("look-only")), "{r:?}");
        // The file alone isn't enough: the USB parts must be look-only too.
        std::fs::write(dir.join(LOOK_ONLY), "").unwrap();
        for (i, p) in USB_PARTS.iter().enumerate() {
            assert!(!look_only(&dir), "{i}");
            std::fs::create_dir_all(dir.join(p).parent().unwrap()).unwrap();
            std::fs::write(dir.join(p), b"ordinary build").unwrap();
            assert!(!look_only(&dir), "{i}");
            std::fs::write(dir.join(p), [b"x".as_slice(), LOOK_MARK, b"y"].concat()).unwrap();
        }
        assert!(look_only(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn waiting_is_counted_not_listed() {
        let mut t = String::from("5.000 hello\n");
        for _ in 0..50 {
            t.push_str("5.100 ask\n5.101 empty\n");
        }
        t.push_str("5.200 a\n5.300 b\n");
        let got = in_order(&t);
        assert_eq!(got[0], "   0.000 hello");
        assert_eq!(got.len(), 7, "{got:#?}");
        assert!(got[3].ends_with("49 more of: ask") || got[4].ends_with("49 more of: ask"), "{got:#?}");
    }

    #[test]
    fn the_digest_counts_by_kind() {
        let t = "1.0 report-out cmd=a0 len=64 sent ok\n1.1 report-out cmd=a0 len=64 sent ok\n1.2 report-out cmd=a4 len=64 refused\n";
        assert_eq!(digest(t), "      2 x report-out cmd=a0 sent ok\n      1 x report-out cmd=a4 refused\n");
    }
}

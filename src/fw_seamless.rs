// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The hidden part of a firmware update: Beacn's app runs on a screen nobody
//! sees, and Lantern answers the few questions it always asks, in the way the
//! person agreed to in Lantern's own window.
//!
//! The rules (the project owner's, Dec 26 2026):
//! - Lantern presses only in a window it knows for certain (`fw_windows.rs`),
//!   once it has stood still, in the one order it knows, and each only once;
//! - anything else before Continue is a hard stop: Beacn seems to have
//!   changed its app. Nothing was written, and the log and pictures of the
//!   hidden screen are kept for a report;
//! - right before Continue there must be exactly one Beacn device on USB, of
//!   the model being updated;
//! - after Continue Lantern presses nothing and ends nothing. Beacn's app may
//!   be writing, so it goes on until it ends or says that it is done;
//! - "Show what's happening" shows the hidden screen at any time. It's only
//!   for looking: a click there goes nowhere.

use crate::device_api::DeviceKind;
use crate::fw_darling::HiddenSession;
use crate::fw_mirror::{Did, Mirror, Picture};
use crate::fw_update::{Trouble, Driver, DriverEnd, DriverEnv, Fail, Progress, Step};
use crate::fw_windows::{Window, recognize};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// A little more than Beacn's window (1402 by 822), as its questions open in
/// the middle of the screen. The known places belong to this size.
pub const SCREEN: (u32, u32) = (1440, 830);

/// Another size only for tests with a simulated device.
fn screen() -> (u32, u32) {
    let asked = std::env::var("LANTERN_UPDATER_SCREEN").ok().filter(|_| std::env::var_os("LANTERN_SIM").is_some());
    asked.and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))).unwrap_or(SCREEN)
}

const BY_HAND: &str = "Beacn's app: you press the buttons yourself";

/// Times the driver goes by (short ones in the tests).
#[derive(Clone, Copy)]
pub struct Pace {
    /// Between two looks at the hidden screen.
    pub look: Duration,
    /// A window has to stand still this long before anything is pressed.
    pub still: Duration,
    /// And this long before Continue, which can't be taken back: Beacn's app
    /// may still be about to put a question on top.
    pub sure: Duration,
    /// Beacn's app gets this long to start and ask its first question.
    pub first: Duration,
    /// And this long for each one after an answer.
    pub next: Duration,
    /// A press that did nothing: the same harmless question is still there
    /// after this long and is answered again.
    pub again: Duration,
    /// Beacn's app still asks to go on this long after Continue: the person
    /// gets to press it.
    pub stuck: Duration,
    /// The device came back while writing: this long after, the person is
    /// asked whether it's done.
    pub back: Duration,
    /// After this long of writing they're asked too, and every time again.
    pub slow: Duration,
    /// While Beacn's app itself says that it's updating, only after this long.
    pub very_slow: Duration,
    /// Beacn's window with the update has been gone for this long: it closes
    /// it when it's done.
    pub gone: Duration,
}

pub const PACE: Pace = Pace {
    look: Duration::from_millis(300),
    still: Duration::from_millis(1200),
    sure: Duration::from_secs(5),
    first: Duration::from_secs(120),
    next: Duration::from_secs(45),
    again: Duration::from_secs(4),
    stuck: Duration::from_secs(20),
    back: Duration::from_secs(45),
    slow: Duration::from_secs(180),
    very_slow: Duration::from_secs(900),
    gone: Duration::from_secs(10),
};

/// The hidden screen and the person's window, as `follow` uses them.
trait Eyes {
    fn picture(&mut self) -> Option<Picture>;
    fn press(&mut self, x: i32, y: i32);
    fn show(&mut self, title: &str) -> Result<(), String>;
    fn hide(&mut self);
    fn is_shown(&self) -> bool;
    fn window_lost(&self) -> bool;
    fn turn(&mut self, pass: bool, before_press: &mut dyn FnMut()) -> Did;
}

impl Eyes for Mirror {
    fn picture(&mut self) -> Option<Picture> {
        Mirror::picture(self)
    }
    fn press(&mut self, x: i32, y: i32) {
        Mirror::press(self, x, y)
    }
    fn show(&mut self, title: &str) -> Result<(), String> {
        Mirror::show(self, title)
    }
    fn hide(&mut self) {
        Mirror::hide(self)
    }
    fn is_shown(&self) -> bool {
        Mirror::is_shown(self)
    }
    fn window_lost(&self) -> bool {
        Mirror::window_lost(self)
    }
    fn turn(&mut self, pass: bool, before_press: &mut dyn FnMut()) -> Did {
        Mirror::turn(self, pass, before_press)
    }
}

/// For a try on real gear before the updater is public: a folder with a kit
/// and a record of everything seen. `finished` in it ends a try by hand.
pub struct Record {
    folder: PathBuf,
    from: Instant,
    pictures: usize,
}

const LOOKING: &str = "Beacn's app, working for Lantern Audio (only for looking)";

/// The questions before the update, in their order. Sometimes the update
/// covers the second one before anybody could answer it. That one is only a
/// note, so the update goes on then, after a longer look.
const ORDER: [Window; 2] = [Window::Diagnostics, Window::Microphone];

/// More pictures than this aren't kept.
const MOST_PICTURES: usize = 400;

impl Record {
    pub fn new(folder: &Path) -> Record {
        let _ = std::fs::create_dir_all(folder.join("pictures"));
        Record { folder: folder.to_path_buf(), from: Instant::now(), pictures: 0 }
    }
    fn note(&self, what: &str) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(self.folder.join("steps.txt")) {
            let _ = writeln!(f, "{:8.1} s  {what}", self.from.elapsed().as_secs_f64());
        }
    }
    fn picture(&mut self, p: &Picture) {
        if self.pictures < MOST_PICTURES {
            self.pictures += 1;
            let ms = self.from.elapsed().as_millis();
            let _ = std::fs::write(self.folder.join(format!("pictures/{:04}-{ms:07}.png", self.pictures)), png(p));
        }
    }
    /// `finished` ends a try, so one from before would end the next right
    /// after Continue.
    pub fn finished(&self) -> bool {
        self.folder.join("finished").exists()
    }
}

/// A plain PNG file.
pub fn png(p: &Picture) -> Vec<u8> {
    use std::io::Write;
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(data);
        out.extend(kind);
        out.extend(data);
        out.extend(crc.sum().to_be_bytes());
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    for row in p.rgb.chunks_exact(p.width * 3) {
        let _ = z.write_all(&[0]);
        let _ = z.write_all(row);
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = Vec::new();
    head.extend((p.width as u32).to_be_bytes());
    head.extend((p.height as u32).to_be_bytes());
    head.extend([8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &head);
    chunk(&mut out, b"IDAT", &z.finish().unwrap_or_default());
    chunk(&mut out, b"IEND", &[]);
    out
}

/// The product numbers of the Beacn devices on USB, from the system's own
/// list; none of them is opened.
pub fn beacn_on_usb() -> Vec<u16> {
    let Ok(dir) = std::fs::read_dir("/sys/bus/usb/devices") else { return Vec::new() };
    let hex = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|t| u16::from_str_radix(t.trim(), 16).ok());
    dir.flatten()
        .filter(|d| hex(d.path().join("idVendor")) == Some(0x33ae))
        .filter_map(|d| hex(d.path().join("idProduct")))
        .collect()
}

/// This model's numbers on USB.
fn products(kind: DeviceKind) -> &'static [u16] {
    match kind {
        DeviceKind::Mic => &[0x0001, 0x8001],
        DeviceKind::Studio => &[0x0003],
        DeviceKind::Mix => &[0x0004],
        DeviceKind::MixCreate => &[0x0007],
        DeviceKind::Other => &[],
    }
}

pub struct Seamless {
    pub pace: Pace,
    /// What is on USB right now.
    pub on_usb: fn() -> Vec<u16>,
    pub record: Option<Record>,
    /// "Let me try it myself": the window is open, the person's clicks go
    /// through and Lantern presses nothing. From their first click on Beacn's
    /// app may be writing, so from then on nothing here ends it.
    pub by_hand: bool,
}

impl Seamless {
    fn note(&self, what: &str) {
        log::info!("hidden update: {what}");
        if let Some(r) = &self.record {
            r.note(what);
        }
    }

    /// Exactly the one device this is for.
    fn alone(&self, kind: DeviceKind) -> Result<(), Fail> {
        match (self.on_usb)()[..] {
            [one] if products(kind).contains(&one) => Ok(()),
            [] => Err(Fail::Unplugged),
            [_] => Err(Fail::DeviceNotFound),
            _ => Err(Fail::OthersIn),
        }
    }
}

impl Driver for Seamless {
    fn run(&mut self, env: &DriverEnv, ui: &dyn Progress) -> Result<DriverEnd, Option<Fail>> {
        if self.record.as_ref().is_some_and(Record::finished) {
            return Err(Some(Fail::Helper("an old `finished` is in the folder".into())));
        }
        self.alone(env.target.kind).map_err(Some)?;
        Mirror::can_look().map_err(|e| Some(Fail::Helper(e)))?;
        crate::fw_unpack::check_beacn_app(env.app).map_err(Fail::from_unpack)?;
        let plist = std::fs::read_to_string(env.app.join("Contents/Info.plist")).map_err(|e| Some(Fail::from_io(&e)))?;
        let exe = crate::fw_unpack::plist_string(&plist, "CFBundleExecutable").ok_or_else(|| Some(Fail::Helper("the app has no program name".into())))?;
        ui.step(Step::Start);
        ui.progress(None);
        let mut session = HiddenSession::start_sized(env.kit, env.work, &env.app.join("Contents/MacOS").join(exe), env.writing.clone(), screen())
            .map_err(|e| Some(Fail::Helper(format!("{e:?}"))))?;
        let mut last = None;
        let end = match Mirror::look(session.display(), screen()) {
            Ok(mut eye) => self.follow(&mut || session.running() || app_alive(env.app), &mut eye, env, ui, &mut last),
            Err(e) => Err(Some(Fail::Helper(e))),
        };
        ui.showing(false);
        self.note(&format!("ended: {end:?}"));
        if let (Err(Some(Fail::Changed | Fail::BusyPc)), Some(p)) = (&end, &last) {
            ui.last_picture(&png(p));
        }
        if end.is_ok() {
            // It has ended, or it said that it's done.
            env.writing.store(false, Ordering::SeqCst);
        }
        // Waits for Beacn's app by itself if it may still be writing.
        session.stop();
        end
    }
}

impl Seamless {
    fn follow(&mut self, running: &mut dyn FnMut() -> bool, eye: &mut dyn Eyes, env: &DriverEnv, ui: &dyn Progress, last: &mut Option<Picture>) -> Result<DriverEnd, Option<Fail>> {
        let kind = env.target.kind;
        // How often each question was answered, and when last.
        let mut pressed = [0u32; ORDER.len()];
        let mut wrote: Option<Instant> = None;
        // When the person is asked next whether the update is done.
        let mut ask = self.pace.slow;
        // The device went away while writing, and came back.
        let (mut left, mut back) = (false, None);
        let mut stuck = false;
        // Since Continue: what Beacn's app says is wrong, whether it says
        // that it's updating, and since when that window is gone.
        let mut trouble: Option<Trouble> = None;
        let mut updating = false;
        let mut gone: Option<Instant> = None;
        // Another window of its own is open, maybe on top of that one.
        let mut covered = false;
        let mut asked = false;
        // Since when it says that the update is complete. That window stays
        // for less than a second.
        let mut complete: Option<Instant> = None;
        // When the person had it try again.
        let mut retried: Option<Instant> = None;
        // Since the last question was answered (or the start), and since the
        // picture last changed.
        let mut since = Instant::now();
        let mut changed = Instant::now();
        let mut looked: Option<Instant> = None;
        let mut usb = Vec::new();
        // What the last picture shows, once it stood still.
        let mut read: Option<Option<(Window, (i32, i32))>> = None;
        if self.by_hand {
            self.alone(kind).map_err(Some)?;
            eye.show(BY_HAND).map_err(|e| Some(Fail::Helper(e)))?;
        }
        loop {
            // The person's window.
            if self.by_hand {
                if eye.window_lost() {
                    eye.hide();
                }
                // Closed by force while the app goes on: show it again as
                // soon as that works.
                if !eye.is_shown() {
                    let _ = eye.show(BY_HAND);
                }
                let did = eye.turn(true, &mut || {
                    if !env.writing.load(Ordering::SeqCst) {
                        ui.step(Step::Update);
                    }
                });
                if did.pressed && wrote.is_none() {
                    self.note("the person pressed something");
                    wrote = Some(Instant::now());
                }
                if did.closing {
                    if wrote.is_none() {
                        return Err(None);
                    }
                    ui.asks_done();
                }
            } else {
                let want = ui.wants_look();
                if want && !eye.is_shown() {
                    if let Err(e) = eye.show(LOOKING) {
                        self.note(&format!("the window can't be shown: {e}"));
                        ui.showing(false);
                    }
                } else if !want && eye.is_shown() {
                    eye.hide();
                }
                let did = eye.turn(stuck, &mut || {});
                if did.pressed {
                    // One press of theirs, then it's only for looking again.
                    self.note("the person pressed Continue");
                    stuck = false;
                    wrote = Some(Instant::now());
                    let _ = eye.show(LOOKING);
                }
                if did.closing || eye.window_lost() {
                    eye.hide();
                    ui.showing(false);
                }
            }
            if looked.is_some_and(|l| l.elapsed() < self.pace.look) {
                std::thread::sleep(Duration::from_millis(if eye.is_shown() { 15 } else { 50 }));
                continue;
            }
            looked = Some(Instant::now());

            let now = (self.on_usb)();
            if now != usb {
                self.note(&format!("Beacn devices on USB: {now:04x?}"));
                if wrote.is_some() {
                    left |= now.is_empty();
                    back = (left && !now.is_empty()).then(Instant::now);
                }
                usb = now;
            }
            let alive = running();
            if wrote.is_none() {
                if ui.cancelled() {
                    return Err(None);
                }
                if !alive {
                    return Err(Some(Fail::Helper("Beacn's app closed while starting".into())));
                }
                if !env.seen.present(&env.target.serial) {
                    return Err(Some(Fail::Unplugged));
                }
            } else if !alive {
                self.note("Beacn's app ended by itself");
                return Ok(DriverEnd::Updated);
            }

            if let Some(from) = wrote {
                // Not while Beacn's app itself says that it's updating.
                if (!updating || gone.is_some() || from.elapsed() > self.pace.very_slow) && ui.says_done() {
                    self.note("the person says it's done");
                    return Ok(DriverEnd::Updated);
                }
                if self.record.as_ref().is_some_and(Record::finished) {
                    self.note("ended by hand");
                    return Ok(DriverEnd::Updated);
                }
            }
            // It said so, or the Mix restarted and its update window closed
            // without a word of trouble. A Mix restarts after the writing; how
            // the others do it nobody has seen yet, so there the person is
            // asked. Once it said so, a device that stays away doesn't hold it
            // up. The firmware is read afterwards.
            if wrote.is_some()
                && !self.by_hand
                && trouble.is_none()
                && (complete.is_some_and(|c| c.elapsed() > if usb.is_empty() { self.pace.stuck } else { self.pace.sure })
                    || kind == DeviceKind::Mix && !covered && !usb.is_empty() && gone.is_some_and(|g| g.elapsed() > self.pace.gone) && back.is_some_and(|b| b.elapsed() > self.pace.gone))
            {
                self.note(if complete.is_some() { "Beacn's app is done" } else { "the device is back and Beacn's update window is gone" });
                return Ok(DriverEnd::Updated);
            }
            if let Some(from) = wrote
                && trouble.is_none()
                && complete.is_none()
                && (gone.is_some_and(|g| g.elapsed() > self.pace.gone)
                    || from.elapsed() > ask && (!updating || from.elapsed() > self.pace.very_slow)
                    || !updating && back.is_some_and(|b| b.elapsed() > self.pace.back))
            {
                // Beacn's app may stay open when it's done, and only the
                // person can read that.
                self.note("asking whether it's done");
                ask = from.elapsed() + self.pace.slow;
                back = None;
                (updating, gone) = (updating && gone.is_none(), None);
                // Still seen updating: that alone doesn't take the question back.
                asked = !updating;
                ui.asks_done();
            }

            let Some(p) = eye.picture() else {
                if wrote.is_none() {
                    return Err(Some(Fail::Helper("the hidden screen is gone".into())));
                }
                continue;
            };
            if last.as_ref() != Some(&p) {
                changed = Instant::now();
                read = None;
                if let Some(r) = &mut self.record {
                    r.picture(&p);
                }
                *last = Some(p.clone());
            }
            let still = changed.elapsed() >= self.pace.still;
            // After Continue nothing is pressed by itself, so reading doesn't
            // wait: something on it may keep moving.
            let known = if still || wrote.is_some() { *read.get_or_insert_with(|| recognize(&p)) } else { None };

            if let Some(from) = wrote {
                if !self.by_hand && complete.is_none() && let Some((Window::Done, _)) = known {
                    self.note("Beacn's app says it's complete");
                    complete = Some(Instant::now());
                }
                covered = known.is_some_and(|(w, _)| w != Window::Done);
                if !self.by_hand {
                    let says = match known {
                        Some((Window::Updating, _)) => Some(None),
                        Some((Window::Failed, _)) => Some(Some(Trouble::Failed)),
                        // Right after pressing it's still there for a moment.
                        Some((Window::Retry(k), _)) if k == kind && retried.is_none_or(|r| r.elapsed() > self.pace.stuck) => Some(Some(Trouble::Ready)),
                        _ => None,
                    };
                    match says {
                        Some(None) => (updating, gone, complete) = (true, None, None),
                        Some(_) => (updating, gone, complete) = (false, None, None),
                        None if updating => drop(gone.get_or_insert_with(Instant::now)),
                        None => {}
                    }
                    if let Some(new) = says
                        && (new != trouble || asked)
                    {
                        asked = false;
                        self.note(match new {
                            None => "Beacn's app is updating",
                            Some(Trouble::Failed) => "Beacn's app says the update failed",
                            Some(_) => "Beacn's app can try again",
                        });
                        if new == Some(Trouble::Failed) {
                            ui.last_picture(&png(&p));
                        }
                        trouble = new;
                        ui.trouble(new);
                    }
                    // Beacn's app waits, so ending it here stops nothing.
                    if trouble.is_some() && ui.says_stop() {
                        self.note("the person stops after it failed");
                        return Ok(DriverEnd::Stopped);
                    }
                    if trouble == Some(Trouble::Ready)
                        && still
                        && let Some((Window::Retry(k), at)) = known
                        && k == kind
                        && ui.says_again()
                    {
                        if self.alone(kind).is_err() {
                            self.note("the person wants to try again, but the device isn't in, or not alone");
                            ui.trouble(Some(Trouble::Plug));
                            continue;
                        }
                        self.note("the person wants to try again: pressing Continue");
                        // From here on nothing stops it any more.
                        trouble = None;
                        ui.trouble(None);
                        eye.press(at.0, at.1);
                        retried = Some(Instant::now());
                        wrote = retried;
                        ask = self.pace.slow;
                        (left, back) = (false, None);
                        continue;
                    }
                }
                // Lantern doesn't press Continue twice: by the time the press
                // arrives there could be something else in that place.
                if !self.by_hand && !stuck && from.elapsed() > self.pace.stuck && matches!(known, Some((Window::Firmware(_), _))) {
                    stuck = true;
                    self.note("still waiting for Continue, so the person presses it");
                    if let Err(e) = eye.show("Beacn's app is waiting: press Continue here") {
                        self.note(&format!("the window can't be shown: {e}"));
                    }
                    ui.showing(true);
                }
                continue;
            }
            if self.by_hand {
                continue;
            }

            match known {
                // It has to stand there alone and unmoved, and longer when
                // questions that usually come first weren't seen: on a busy PC
                // it can cover them before Lantern gets to answer.
                Some((Window::Firmware(k), at)) if changed.elapsed() >= self.pace.sure * pressed.iter().map(|&n| u32::from(n == 0)).sum::<u32>().saturating_add(1) => {
                    // A Mix has to be offered by name. For the others Lantern
                    // hasn't seen the window: the one device plugged in counts.
                    if k != Some(kind) && (k.is_some() || kind == DeviceKind::Mix) {
                        return Err(Some(Fail::Changed));
                    }
                    // Beacn's app decides what it offers, and Lantern can't
                    // read which version that is. So it only presses for
                    // firmware that is known to be older than the newest;
                    // anything else is the person's to press, by hand.
                    // What the device said last counts too: it may have been
                    // updated since this was started.
                    let older = |v: &str| crate::firmware_news::newer_than(kind, v).is_some();
                    if !older(&env.target.firmware) || env.seen.latest(&env.target.serial).is_some_and(|v| !older(&v)) {
                        self.note("firmware is offered, but none newer than the device's is known: not pressing Continue");
                        return Err(Some(Fail::NotNewer));
                    }
                    self.alone(kind).map_err(Some)?;
                    if ui.cancelled() {
                        return Err(None);
                    }
                    // From here on nothing is stopped any more.
                    ui.step(Step::Update);
                    if !env.writing.load(Ordering::SeqCst) {
                        return Err(None);
                    }
                    self.note(&format!("the {} is offered new firmware: pressing Continue", kind.label()));
                    eye.press(at.0, at.1);
                    wrote = Some(Instant::now());
                    continue;
                }
                Some((w, at)) if ORDER.contains(&w) => {
                    let n = if w == ORDER[0] { 0 } else { 1 };
                    // The first one comes first. Any of them may come back, or
                    // a press may have done nothing.
                    if pressed[0] + 1 > n && (pressed[n as usize] == 0 || (pressed[n as usize] < 3 && since.elapsed() >= self.pace.again)) {
                        self.note(&format!("answering {w:?}{}", if pressed[n as usize] > 0 { " again" } else { "" }));
                        eye.press(at.0, at.1);
                        pressed[n as usize] += 1;
                        since = Instant::now();
                        changed = Instant::now();
                        continue;
                    }
                }
                // Not its turn yet, just answered, or unknown.
                _ => {}
            }
            if since.elapsed() > if pressed[0] == 0 { self.pace.first } else { self.pace.next } {
                if pressed[0] > 0 && crate::firmware_news::newer_than(kind, &env.target.firmware).is_none() {
                    self.note("no new firmware was offered, and this is the newest Lantern knows");
                    return Ok(DriverEnd::UpToDate);
                }
                self.note("nothing Lantern knows came up");
                return Err(Some(if busy_pc() { Fail::BusyPc } else { Fail::Changed }));
            }
        }
    }
}

/// `lantern-audio updater-windows a.ppm b.ppm`: what the updater sees in
/// pictures of the hidden screen. Opens no device.
pub fn name_windows() {
    for f in std::env::args().skip(2) {
        let read = std::fs::read(&f).ok().and_then(|b| {
            let head = b.iter().enumerate().filter(|(_, c)| **c == b'\n').nth(2)?.0 + 1;
            let words: Vec<String> = String::from_utf8_lossy(&b[..head]).split_whitespace().map(String::from).collect();
            let (width, height) = (words.get(1)?.parse().ok()?, words.get(2)?.parse().ok()?);
            (words[0] == "P6" && b.len() - head == width * height * 3).then(|| Picture { width, height, rgb: b[head..].to_vec() })
        });
        match read {
            Some(p) => println!("{f}: {:?}", recognize(&p)),
            None => println!("{f}: not a plain P6 picture"),
        }
    }
}

/// Whether more programs want to work than this PC has cores for, over the
/// last minute.
fn busy_pc() -> bool {
    // The tests run many at a time and play a PC with time to spare.
    if cfg!(test) {
        return false;
    }
    let load = std::fs::read_to_string("/proc/loadavg").ok().and_then(|l| l.split(' ').next()?.parse::<f64>().ok());
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    load.is_some_and(|l| l > cores as f64 * 0.9)
}

/// Whether a program from inside `app` runs, whoever started it: the app may
/// start itself anew.
pub fn app_alive(app: &Path) -> bool {
    let want = format!("{}/Contents/", app.display());
    let Ok(dir) = std::fs::read_dir("/proc") else { return false };
    dir.flatten().any(|p| std::fs::read(p.path().join("cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains(&want)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fw_windows::drawn;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    const D: &str = "diagnostics";
    const M: &str = "microphone";
    const F: &str = "firmware";
    /// Firmware with the small X, as it flashes by at the start.
    const EARLY: &str = "early firmware";
    /// Firmware for a device whose name Lantern doesn't know.
    const OTHER: &str = "other firmware";
    /// The microphone question with Continue sticking out below it.
    const M_OVER_F: &str = "microphone over firmware";
    const NEW: &str = "something new";
    const BUSY: &str = "busy";
    const UPDATING: &str = "updating";
    const COMPLETE: &str = "complete";
    const FAILED: &str = "failed";
    const RETRY: &str = "ready to retry";

    fn shows(what: &str) -> Picture {
        match what {
            D => drawn(&[Window::Diagnostics], (0, 0)),
            M => drawn(&[Window::Microphone], (0, 22)),
            M_OVER_F => {
                let mut p = drawn(&[Window::Firmware(Some(DeviceKind::Mix))], (0, 0));
                // Everything of it but the lowest line of words.
                p.rgb[..490 * p.width * 3].fill(38);
                let m = drawn(&[Window::Microphone], (0, 0));
                for (to, from) in p.rgb.iter_mut().zip(&m.rgb) {
                    *to = (*to).max(*from);
                }
                p
            }
            F => drawn(&[Window::Firmware(Some(DeviceKind::Mix))], (0, 0)),
            EARLY => {
                let mut p = drawn(&[Window::Firmware(Some(DeviceKind::Mix))], (0, 0));
                for i in 0..10 {
                    let at = ((286 + i) * p.width + 405 + i) * 3;
                    p.rgb[at..at + 3].fill(120);
                }
                p
            }
            UPDATING => drawn(&[Window::Updating], (0, 0)),
            COMPLETE => drawn(&[Window::Done], (0, 0)),
            FAILED => drawn(&[Window::Failed], (0, 0)),
            RETRY => drawn(&[Window::Retry(DeviceKind::Mix)], (0, 0)),
            OTHER => drawn(&[Window::Firmware(None)], (0, 0)),
            other => {
                let mut p = drawn(&[], (0, 0));
                p.rgb[(400 * p.width + 300) * 3..][..other.len() * 30].fill(200);
                p
            }
        }
    }

    /// Beacn's app as a play: what it shows for how long, and what a press
    /// in the right place does.
    struct Play {
        now: &'static str,
        at: Instant,
        /// From this picture, after so many ms, to that one.
        later: Vec<(&'static str, u64, &'static str)>,
        /// From this picture, by a press, to that one.
        press: Vec<(&'static str, &'static str)>,
        pressed: Vec<&'static str>,
        stray: usize,
        shown: Option<String>,
        /// The person presses in their window once it takes presses.
        helpful: bool,
    }
    impl Play {
        fn go(&mut self) {
            if let Some(i) = self.later.iter().position(|(from, ms, _)| *from == self.now && self.at.elapsed() >= Duration::from_millis(*ms)) {
                let (_, _, to) = self.later.remove(i);
                (self.now, self.at) = (to, Instant::now());
            }
        }
    }
    thread_local! {
        /// What this test's play showed last, and how often its USB was looked at.
        static ON_SCREEN: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
        static LOOKED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    struct Stage(Arc<std::sync::Mutex<Play>>);
    impl Eyes for Stage {
        fn picture(&mut self) -> Option<Picture> {
            let mut p = self.0.lock().unwrap();
            p.go();
            ON_SCREEN.set(p.now);
            Some(shows(p.now))
        }
        fn press(&mut self, x: i32, y: i32) {
            let mut p = self.0.lock().unwrap();
            p.go();
            let now = p.now;
            if recognize(&shows(now)).is_some_and(|(_, at)| at == (x, y)) {
                p.pressed.push(now);
                if let Some(i) = p.press.iter().position(|(from, _)| *from == now) {
                    let (_, to) = p.press.remove(i);
                    (p.now, p.at) = (to, Instant::now());
                }
            } else {
                p.stray += 1;
            }
        }
        fn show(&mut self, title: &str) -> Result<(), String> {
            self.0.lock().unwrap().shown = Some(title.into());
            Ok(())
        }
        fn hide(&mut self) {
            self.0.lock().unwrap().shown = None;
        }
        fn is_shown(&self) -> bool {
            self.0.lock().unwrap().shown.is_some()
        }
        fn window_lost(&self) -> bool {
            false
        }
        fn turn(&mut self, pass: bool, _: &mut dyn FnMut()) -> Did {
            let mut p = self.0.lock().unwrap();
            let press = pass && p.helpful;
            if press {
                p.now = BUSY;
                p.pressed.push("the person");
            }
            Did { closing: false, pressed: press }
        }
    }

    #[derive(Default)]
    struct Told {
        writing: Arc<AtomicBool>,
        asked: AtomicBool,
        look: AtomicBool,
        /// Says "yes, it's done" when asked.
        says_done: bool,
        troubles: std::sync::Mutex<Vec<Option<Trouble>>>,
        /// How often they'd like it to try again.
        again: std::sync::atomic::AtomicU32,
        stops: bool,
        /// What's on USB; one Mix all along if not said.
        on_usb: Option<fn() -> Vec<u16>>,
        /// The firmware the device said it has when it was last seen.
        latest: Option<&'static str>,
    }
    impl Progress for Told {
        fn step(&self, s: Step) {
            if s == Step::Update {
                self.writing.store(true, Ordering::SeqCst);
            }
        }
        fn progress(&self, _: Option<f64>) {}
        fn cancelled(&self) -> bool {
            false
        }
        fn wants_look(&self) -> bool {
            self.look.load(Ordering::SeqCst)
        }
        fn showing(&self, on: bool) {
            self.look.store(on, Ordering::SeqCst);
        }
        fn asks_done(&self) {
            self.asked.store(true, Ordering::SeqCst);
        }
        fn says_done(&self) -> bool {
            self.says_done && self.asked.load(Ordering::SeqCst)
        }
        fn says_stop(&self) -> bool {
            self.stops
        }
        fn trouble(&self, what: Option<Trouble>) {
            self.troubles.lock().unwrap().push(what);
        }
        fn says_again(&self) -> bool {
            self.again.load(Ordering::SeqCst) > 0 && self.again.fetch_sub(1, Ordering::SeqCst) > 0
        }
    }
    /// What the device said last, if not said otherwise nothing.
    struct There(Option<&'static str>);
    impl crate::fw_update::SeenAfter for There {
        fn wait_for(&self, _: &str, _: &str, _: Duration, _: &dyn Fn() -> bool) -> Option<String> {
            None
        }
        fn latest(&self, _: &str) -> Option<String> {
            self.0.map(Into::into)
        }
    }

    struct End {
        end: Result<DriverEnd, Option<Fail>>,
        pressed: Vec<&'static str>,
        stray: usize,
        asked: bool,
        troubles: Vec<Option<Trouble>>,
        took: Duration,
    }

    const QUICK: Pace = Pace {
        look: Duration::from_millis(5),
        still: Duration::from_millis(60),
        sure: Duration::from_millis(300),
        first: Duration::from_millis(3000),
        next: Duration::from_millis(2000),
        again: Duration::from_millis(500),
        stuck: Duration::from_millis(900),
        back: Duration::from_millis(600),
        slow: Duration::from_millis(1500),
        very_slow: Duration::from_millis(4000),
        gone: Duration::from_millis(300),
    };

    /// Beacn's app ends when the play shows "end".
    fn play(start: &'static str, later: &[(&'static str, u64, &'static str)], press: &[(&'static str, &'static str)], firmware: &str, helpful: bool) -> End {
        play_told(start, later, press, firmware, helpful, Told { says_done: true, ..Told::default() })
    }
    fn play_told(start: &'static str, later: &[(&'static str, u64, &'static str)], press: &[(&'static str, &'static str)], firmware: &str, helpful: bool, told: Told) -> End {
        let stage = Arc::new(std::sync::Mutex::new(Play {
            now: start,
            at: Instant::now(),
            later: later.to_vec(),
            press: press.to_vec(),
            pressed: Vec::new(),
            stray: 0,
            shown: None,
            helpful,
        }));
        let began = Instant::now();
        let target = crate::fw_update::Target { device_id: "mix".into(), kind: DeviceKind::Mix, serial: "S".into(), firmware: firmware.into() };
        let env = DriverEnv { work: Path::new("/nowhere"), kit: Path::new("/nowhere"), app: Path::new("/nowhere"), target: &target, seen: &There(told.latest), writing: told.writing.clone() };
        let mut s = Seamless { pace: QUICK, on_usb: told.on_usb.unwrap_or(|| vec![4]), record: None, by_hand: false };
        let watched = stage.clone();
        let mut running = move || {
            let mut p = watched.lock().unwrap();
            p.go();
            p.now != "end"
        };
        let end = s.follow(&mut running, &mut Stage(stage.clone()), &env, &told, &mut None);
        let p = stage.lock().unwrap();
        End { end, pressed: p.pressed.clone(), stray: p.stray, asked: told.asked.load(Ordering::SeqCst), troubles: told.troubles.lock().unwrap().clone(), took: began.elapsed() }
    }
    const OLD: &str = "1.2.0.83";

    #[test]
    fn every_order_of_the_questions_gets_to_the_update() {
        let to_end = (BUSY, 300, "end");
        let all: &[(&str, &'static str, &[(&'static str, u64, &'static str)], &[(&'static str, &'static str)], &[&str])] = &[
            ("as it usually goes", D, &[to_end], &[(D, M), (M, F), (F, BUSY)], &[D, M, F]),
            ("the note first, for long", M, &[(M, 900, D), to_end], &[(D, M_OVER_F), (M_OVER_F, F), (F, BUSY)], &[D, M_OVER_F, F]),
            ("the update flashes by first", EARLY, &[(EARLY, 250, M), (M, 700, D), to_end], &[(D, M_OVER_F), (M_OVER_F, F), (F, BUSY)], &[D, M_OVER_F, F]),
            ("the update covers the note", M, &[(M, 30, D), to_end], &[(D, F), (F, BUSY)], &[D, F]),
            ("the note comes on top of the update", D, &[(F, 400, M_OVER_F), to_end], &[(D, F), (M_OVER_F, F), (F, BUSY)], &[D, M_OVER_F, F]),
            ("no note at all", D, &[to_end], &[(D, F), (F, BUSY)], &[D, F]),
            ("the first question twice", D, &[to_end], &[(D, "gap"), (D, M), (M, F), (F, BUSY)], &[D, M, F]),
            ("the update covers both questions", D, &[(D, 30, M), (M, 30, F), to_end], &[(F, BUSY)], &[F]),
            ("nothing but the update", F, &[to_end], &[(F, BUSY)], &[F]),

            ("the first question late", "empty", &[("empty", 2000, D), to_end], &[(D, M), (M, F), (F, BUSY)], &[D, M, F]),
            ("a press that did nothing", M, &[(M, 40, D), to_end], &[(D, D), (D, M), (M, M), (M, F), (F, BUSY)], &[D, D, M, M, F]),
        ];
        for (name, start, later, press, pressed) in all {
            let mut later = later.to_vec();
            later.push(("gap", 200, D));
            let e = play(start, &later, press, OLD, false);
            assert_eq!(e.end, Ok(DriverEnd::Updated), "{name}");
            let mut want = pressed.to_vec();
            if *name == "the first question twice" {
                want.insert(0, D);
            }
            assert_eq!((e.pressed, e.stray), (want, 0), "{name}");
        }
    }

    #[test]
    fn anything_else_stops_before_the_update() {
        let all: &[(&str, &'static str, &[(&'static str, u64, &'static str)], &[(&'static str, &'static str)])] = &[
            ("something new at once", NEW, &[], &[]),
            ("something new after the first", D, &[], &[(D, NEW)]),
            ("something new over the update", D, &[(F, 100, NEW)], &[(D, M), (M, F)]),
            ("the update flashes by only", D, &[(F, 80, NEW)], &[(D, F)]),
            ("another device's without a question", OTHER, &[], &[]),
            ("the update without a question, for a moment", F, &[(F, 400, NEW)], &[]),
            ("only the early one, which keeps its X", D, &[], &[(D, EARLY)]),
            ("another device's", D, &[], &[(D, M), (M, OTHER)]),
            ("the first question over and over", D, &[], &[]),
        ];
        for (name, start, later, press) in all {
            let e = play(start, later, press, OLD, false);
            assert_eq!(e.end, Err(Some(Fail::Changed)), "{name}");
            assert!(!e.pressed.iter().any(|p| [F, OTHER, EARLY].contains(p)) && e.stray == 0, "{name}: {:?}", e.pressed);
        }
        let e = play(D, &[], &[(D, M), (M, "main window")], "99.0.0.0", false);
        assert_eq!(e.end, Ok(DriverEnd::UpToDate));
    }

    #[test]
    fn firmware_that_isnt_newer_is_never_written() {
        let newest = crate::firmware_news::newest(DeviceKind::Mix).to_string();
        // The newest already, a newer one than Lantern knows, or unreadable.
        for has in [newest.as_str(), "99.0.0.0", "unknown", ""] {
            let e = play(D, &[], &[(D, M), (M, F), (F, BUSY)], has, false);
            assert_eq!(e.end, Err(Some(Fail::NotNewer)), "{has}");
            assert_eq!((e.pressed, e.stray), (vec![D, M], 0), "{has}");
        }
        // Started from an old card, but the device was updated since.
        for (latest, end) in [("1.2.1.84", Err(Some(Fail::NotNewer))), (OLD, Ok(DriverEnd::Updated))] {
            let e = play_told(D, &[(BUSY, 300, "end")], &[(D, M), (M, F), (F, BUSY)], OLD, false, Told { says_done: true, latest: Some(latest), ..Told::default() });
            assert_eq!(e.end, end, "{latest}");
        }
    }

    #[test]
    fn after_continue_lantern_presses_nothing_more() {
        let before = [(D, M), (M, F)];
        // Whatever comes then, known or not, is left to the person.
        for then in [NEW, M, D, BUSY] {
            let e = play(D, &[], &[before[0], before[1], (F, then)], OLD, false);
            assert_eq!(e.end, Ok(DriverEnd::Updated), "{then}: once the person says so");
            assert!(e.asked, "{then}");
            assert_eq!((e.pressed, e.stray), (vec![D, M, F], 0), "{then}");
        }
        // Continue did nothing: Lantern doesn't press it again.
        let e = play(D, &[], &before, OLD, false);
        assert_eq!((e.pressed, e.asked), (vec![D, M, F], true));
        // The person may, once.
        let e = play(D, &[(BUSY, 5000, "end")], &before, OLD, true);
        assert_eq!(e.pressed, vec![D, M, F, "the person"]);
    }

    #[test]
    fn only_the_one_device_alone_will_do() {
        let with = |on_usb| Seamless { pace: PACE, on_usb, record: None, by_hand: false }.alone(DeviceKind::Mix);
        assert_eq!(with(|| vec![4]), Ok(()));
        assert_eq!(with(|| vec![]), Err(Fail::Unplugged));
        assert_eq!(with(|| vec![7]), Err(Fail::DeviceNotFound));
        assert_eq!(with(|| vec![4, 1]), Err(Fail::OthersIn));
        assert_eq!(with(|| vec![4, 4]), Err(Fail::OthersIn));
    }

    #[test]
    fn a_picture_becomes_a_png_other_programs_read() {
        let p = Picture { width: 3, height: 2, rgb: (0..18).collect() };
        let f = png(&p);
        assert!(f.starts_with(b"\x89PNG\r\n\x1a\n") && f.ends_with(b"IEND\xaeB`\x82"));
        assert_eq!(&f[16..24], [0, 0, 0, 3, 0, 0, 0, 2]);
    }

    #[test]
    fn a_failed_update_is_told_and_tried_again_only_when_asked() {
        let first = [(D, M), (M, F), (F, UPDATING)];
        let (failed, ready) = (Some(Trouble::Failed), Some(Trouble::Ready));
        // As the real app did it. Nobody asks for more: Lantern leaves it.
        let e = play_told(D, &[(UPDATING, 200, FAILED), (FAILED, 200, RETRY), (RETRY, 2500, "end")], &first, OLD, false, Told::default());
        assert_eq!((e.end, e.pressed, e.troubles, e.asked), (Ok(DriverEnd::Updated), vec![D, M, F], vec![failed, ready], false));
        // They stop there.
        let e = play_told(D, &[(UPDATING, 200, FAILED)], &first, OLD, false, Told { stops: true, ..Told::default() });
        assert_eq!((e.end, e.pressed, e.troubles), (Ok(DriverEnd::Stopped), vec![D, M, F], vec![failed]));
        // They want it again, and this time it works.
        let again = Told { again: 1.into(), ..Told::default() };
        let press = [first[0], first[1], first[2], (RETRY, UPDATING)];
        let e = play_told(D, &[(UPDATING, 200, FAILED), (FAILED, 200, RETRY), (UPDATING, 600, "end")], &press, OLD, false, again);
        assert_eq!((e.end, e.pressed, e.stray, e.troubles), (Ok(DriverEnd::Updated), vec![D, M, F, RETRY], 0, vec![failed, ready, None]));
        // Twice asked for is once pressed, also when the window stays for a moment.
        let twice = Told { again: 5.into(), ..Told::default() };
        let e = play_told(D, &[(UPDATING, 200, FAILED), (FAILED, 200, RETRY), (RETRY, 900, "end")], &first, OLD, false, twice);
        assert_eq!(e.pressed.iter().filter(|p| **p == RETRY).count(), 1, "{:?}", e.pressed);
        // "Stop here" doesn't count once it's trying again.
        let late = Told { again: 1.into(), stops: true, ..Told::default() };
        let e = play_told(D, &[(UPDATING, 700, "end")], &first, OLD, false, late);
        assert_eq!((e.end, e.troubles.len()), (Ok(DriverEnd::Updated), 0));
        assert!(e.took > Duration::from_millis(700));
    }

    #[test]
    fn it_asks_as_soon_as_the_window_with_the_update_is_gone() {
        let first = [(D, M), (M, F), (F, UPDATING)];
        for then in ["main window", M] {
            let e = play(D, &[(UPDATING, 400, then)], &first, OLD, false);
            assert_eq!((e.end, e.pressed, e.asked), (Ok(DriverEnd::Updated), vec![D, M, F], true));
        }
        // Not while it says that it's still updating.
        let e = play(D, &[(UPDATING, 2500, "end")], &first, OLD, false);
        assert_eq!((e.end, e.asked), (Ok(DriverEnd::Updated), false));
        assert!(e.took > Duration::from_millis(2500));
    }

    /// The device is away the third and fourth time somebody looks after the
    /// update has begun.
    fn restarts() -> Vec<u16> {
        let n = ON_SCREEN.get() == UPDATING;
        LOOKED.set(LOOKED.get() + u32::from(n));
        if n && (3..5).contains(&LOOKED.get()) { vec![] } else { vec![4] }
    }

    /// Unplugged as soon as the app says it's complete, and never back.
    fn unplugged() -> Vec<u16> {
        let complete = ON_SCREEN.get() == COMPLETE;
        LOOKED.set(LOOKED.get() + u32::from(complete));
        if LOOKED.get() > 0 { vec![] } else { vec![4] }
    }

    #[test]
    fn it_ends_by_itself_when_the_update_is_complete() {
        let press = [(D, M), (M, F), (F, UPDATING)];
        let play = |later: &[(&'static str, u64, &'static str)], on_usb: fn() -> Vec<u16>| play_told(D, later, &press, OLD, false, Told { on_usb: Some(on_usb), ..Told::default() });
        // As the real one did it: nobody is asked and nothing is shown.
        let e = play(&[(UPDATING, 400, COMPLETE), (COMPLETE, 700, "main window")], || vec![4]);
        assert_eq!((e.end, e.pressed, e.asked, e.troubles), (Ok(DriverEnd::Updated), vec![D, M, F], false, vec![]));
        // It goes on with another one after all: not over yet.
        let e = play(&[(UPDATING, 400, COMPLETE), (COMPLETE, 250, UPDATING), (UPDATING, 1200, "end")], || vec![4]);
        assert!(e.end == Ok(DriverEnd::Updated) && !e.asked && e.took > Duration::from_millis(1700), "{:?}", e.took);
        // Unplugged right then: it doesn't wait for ever.
        LOOKED.set(0);
        let e = play(&[(UPDATING, 400, COMPLETE), (COMPLETE, 700, "main window")], unplugged);
        assert_eq!((e.end, e.asked), (Ok(DriverEnd::Updated), false));
    }

    #[test]
    fn it_ends_by_itself_when_the_device_restarted_and_the_window_is_gone() {
        let press = [(D, M), (M, F), (F, UPDATING)];
        LOOKED.set(0);
        let e = play_told(D, &[(UPDATING, 2000, "main window")], &press, OLD, false, Told { on_usb: Some(restarts), ..Told::default() });
        assert_eq!((e.end, e.pressed, e.asked), (Ok(DriverEnd::Updated), vec![D, M, F], false));
    }

    #[test]
    fn a_question_about_a_window_that_hangs_stays() {
        let e = play(D, &[(UPDATING, 20000, "end")], &[(D, M), (M, F), (F, UPDATING)], OLD, false);
        assert_eq!((e.end, e.asked, e.troubles), (Ok(DriverEnd::Updated), true, vec![]), "nothing takes the question back");
        assert!(e.took < Duration::from_secs(15));
    }
}

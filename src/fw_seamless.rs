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
use crate::fw_mirror::{Mirror, Picture};
use crate::fw_update::{Driver, DriverEnd, DriverEnv, Fail, Progress, Step};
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
};

/// For a try on real gear before the updater is public: a folder with a kit
/// and a record of everything seen. `finished` in it ends a try by hand.
pub struct Record {
    folder: PathBuf,
    from: Instant,
    pictures: usize,
}

const LOOKING: &str = "Beacn's app, working for Lantern Audio (only for looking)";

/// The questions before the update, in the one order Lantern knows. Beacn's
/// app puts its windows on top of each other, and pressing Continue while
/// another question is still to come isn't a way anybody has tried.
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
            Ok(mut eye) => self.follow(&mut session, &mut eye, env, ui, &mut last),
            Err(e) => Err(Some(Fail::Helper(e))),
        };
        ui.showing(false);
        self.note(&format!("ended: {end:?}"));
        if let (Err(Some(Fail::Changed)), Some(p)) = (&end, &last) {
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
    fn follow(&mut self, session: &mut HiddenSession, eye: &mut Mirror, env: &DriverEnv, ui: &dyn Progress, last: &mut Option<Picture>) -> Result<DriverEnd, Option<Fail>> {
        let kind = env.target.kind;
        let mut answered = 0;
        let mut wrote: Option<Instant> = None;
        // When the person is asked next whether the update is done.
        let mut ask = self.pace.slow;
        // The device went away while writing, and came back.
        let (mut left, mut back) = (false, None);
        let mut stuck = false;
        let mut tries = 0;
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
                    eye.title(LOOKING);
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
            let alive = session.running() || app_alive(env.app);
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

            if wrote.is_some() {
                if ui.says_done() {
                    self.note("the person says it's done");
                    return Ok(DriverEnd::Updated);
                }
                if self.record.as_ref().is_some_and(Record::finished) {
                    self.note("ended by hand");
                    return Ok(DriverEnd::Updated);
                }
            }
            if let Some(from) = wrote
                && (from.elapsed() > ask || back.is_some_and(|b| b.elapsed() > self.pace.back))
            {
                // Beacn's app may stay open when it's done, and only the
                // person can read that.
                self.note("asking whether it's done");
                ask = from.elapsed() + self.pace.slow;
                back = None;
                ui.asks_done();
                if !self.by_hand {
                    ui.showing(true);
                }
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
            let known = if still { *read.get_or_insert_with(|| recognize(&p)) } else { None };

            if let Some(from) = wrote {
                if !self.by_hand && let Some((Window::Done, _)) = known {
                    self.note("Beacn's app says it's done");
                    return Ok(DriverEnd::Updated);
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
                Some((Window::Firmware(k), at)) if answered == ORDER.len() && changed.elapsed() >= self.pace.sure => {
                    // A Mix has to be offered by name. For the others Lantern
                    // hasn't seen the window: the one device plugged in counts.
                    if k != Some(kind) && (k.is_some() || kind == DeviceKind::Mix) {
                        return Err(Some(Fail::Changed));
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
                Some((w, at)) if ORDER.get(answered) == Some(&w) => {
                    self.note(&format!("answering {w:?}"));
                    eye.press(at.0, at.1);
                    answered += 1;
                    tries = 1;
                    since = Instant::now();
                    changed = Instant::now();
                    continue;
                }
                Some((w, at)) if answered > 0 && w == ORDER[answered - 1] && tries < 3 && since.elapsed() >= self.pace.again => {
                    self.note(&format!("{w:?} is still there: answering it again"));
                    eye.press(at.0, at.1);
                    tries += 1;
                    since = Instant::now();
                    changed = Instant::now();
                }
                // Not its turn yet, just answered, or unknown.
                _ => {}
            }
            if since.elapsed() > if answered == 0 { self.pace.first } else { self.pace.next } {
                if answered == ORDER.len() && crate::firmware_news::newer_than(kind, &env.target.firmware).is_none() {
                    self.note("no new firmware was offered, and this is the newest Lantern knows");
                    return Ok(DriverEnd::UpToDate);
                }
                self.note("nothing Lantern knows came up");
                return Err(Some(Fail::Changed));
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
}

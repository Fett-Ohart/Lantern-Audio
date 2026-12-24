// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Tuning the headphone sound to the listener's ears.
//!
//! A short listening test plays soft tones, one ear at a time, and finds the
//! quietest one the person hears at seven pitches ([`PITCHES`]). From that
//! comes a gentle headphone EQ per ear: a little more of what they hear less
//! well, and a little less of what they hear very well.
//!
//! It isn't a hearing test in the medical sense: nobody measured these
//! headphones, so only the shape of the result means anything, never the
//! level. The correction is kept small on purpose (half of the difference,
//! at most [`MOST_UP_DB`], ears within `hearing::EAR_GAP_DB`).
//!
//! This file is the plan of the test and the sums. `src/ear_test_hub.rs`
//! plays the tones and `src/hub.rs` puts the result on the device. Results
//! are kept in one file in the person's config folder and never leave it:
//! they aren't in profile backups or bug reports.

use crate::eq_presets::Band;
use crate::hearing::EAR_GAP_DB;
use crate::profiles::clean_name;
use crate::schema::EQ_BANDS;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The pitches tested, low to high. Each is one of the headphone EQ's own
/// bands (`eq_presets::HEADPHONE_BANDS`, from the second one on).
pub const PITCHES: [f64; 7] = [125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
/// The order they're played in: from the easiest to hear outwards.
const ORDER: [usize; 7] = [3, 4, 5, 6, 2, 1, 0];

/// The loudest and quietest a tone gets, in dB below full scale. The top is
/// soft on purpose: at a normal headphone volume it's a quiet beep.
pub const LOUDEST_DB: f64 = -25.0;
pub const QUIETEST_DB: f64 = -110.0;
const START_DB: f64 = -50.0;

/// How long one beep lasts (three short pulses) and how long after its start
/// a press still counts as hearing it, in milliseconds.
pub const TONE_MS: u64 = 950;
const ANSWER_MS: u64 = 1900;
const LEAST_GAP_MS: u64 = 700;
const GAP_SPREAD_MS: u64 = 1300;
/// The most beeps for one pitch before moving on with what's known.
const MOST_TRIES: u32 = 16;

pub const MOST_UP_DB: f64 = 6.0;
const MOST_DOWN_DB: f64 = -3.0;

/// How much louder than at 1 kHz a tone has to be, at each pitch, for young
/// healthy ears to just hear it in headphones (dB). Rounded from the
/// reference levels hearing standards publish for over-ear headphones.
const USUAL: [f64; 7] = [25.0, 12.0, 5.5, 0.0, -1.0, 4.0, 12.0];

/// One ear's result: the quietest level heard at each pitch, in dB below
/// full scale, or `None` when the loudest beep wasn't heard.
pub type Ear = [Option<f64>; 7];

// ---- The test itself ----

/// What the test wants played now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beep {
    pub left: bool,
    pub pitch: f64,
    pub db: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Now {
    Quiet { until: u64 },
    Beeping { from: u64 },
    Done,
}

/// The listening test, moved along by [`Self::tick`]. Time comes in as
/// milliseconds from any fixed start, so tests can run it at any speed.
#[derive(Debug, Clone)]
pub struct EarTest {
    now: Now,
    /// Left ear first, then the right.
    results: [Ear; 2],
    /// How many pitches are finished, both ears together (0 to 14).
    finished: usize,
    level: f64,
    tries: u32,
    /// True once a beep was missed at this pitch: levels heard on the way
    /// back up count.
    climbing: bool,
    heard_at: Vec<f64>,
    missed_loudest: u32,
    heard_this: bool,
    /// What the EQ adds at each pitch while testing, so a beep is as loud
    /// at the ear as the test means it to be.
    eq: [[f64; 7]; 2],
    /// Presses while nothing was playing.
    pub stray: u32,
    seed: u64,
}

impl EarTest {
    /// `eq`: what the headphone EQ adds at each pitch, left then right.
    pub fn new(at: u64, eq: [[f64; 7]; 2], seed: u64) -> Self {
        let mut t = Self {
            now: Now::Quiet { until: at + 1500 },
            results: [[None; 7]; 2],
            finished: 0,
            level: START_DB,
            tries: 0,
            climbing: false,
            heard_at: vec![],
            missed_loudest: 0,
            heard_this: false,
            eq,
            stray: 0,
            seed: seed | 1,
        };
        t.level = t.bounded(START_DB);
        t
    }

    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    fn ear(&self) -> usize {
        (self.finished / PITCHES.len()).min(1)
    }

    fn pitch(&self) -> usize {
        ORDER[self.finished % PITCHES.len()]
    }

    /// Levels at the ear, with what the EQ adds, stay in the safe range:
    /// neither the beep itself nor the beep with its EQ goes past the top.
    fn bounded(&self, db: f64) -> f64 {
        let eq = self.eq[self.ear()][self.pitch()];
        db.min(LOUDEST_DB).min(LOUDEST_DB + eq).max(QUIETEST_DB)
    }

    pub fn done(&self) -> bool {
        self.now == Now::Done
    }

    /// Each ear's progress, 0 to 1.
    pub fn progress(&self) -> (f64, f64) {
        let n = PITCHES.len();
        let part = |done: usize| done as f64 / n as f64;
        (part(self.finished.min(n)), part(self.finished.saturating_sub(n)))
    }

    pub fn results(&self) -> [Ear; 2] {
        self.results
    }

    /// Move on. Returns a beep to start now, if it's time for one.
    pub fn tick(&mut self, at: u64) -> Option<Beep> {
        match self.now {
            Now::Quiet { until } if at >= until => {
                self.now = Now::Beeping { from: at };
                self.heard_this = false;
                let (ear, p) = (self.ear(), self.pitch());
                Some(Beep { left: ear == 0, pitch: PITCHES[p], db: (self.level - self.eq[ear][p]).min(LOUDEST_DB) })
            }
            Now::Beeping { from } if at >= from + ANSWER_MS || (self.heard_this && at >= from + TONE_MS) => {
                self.answer(self.heard_this);
                if self.now != Now::Done {
                    let gap = LEAST_GAP_MS + self.random() % GAP_SPREAD_MS;
                    self.now = Now::Quiet { until: at + gap };
                }
                None
            }
            _ => None,
        }
    }

    /// The person pressed "I heard it".
    pub fn heard(&mut self) {
        match self.now {
            Now::Beeping { .. } => self.heard_this = true,
            Now::Quiet { .. } => self.stray += 1,
            Now::Done => {}
        }
    }

    /// Start waiting afresh, after a pause.
    pub fn resume(&mut self, at: u64) {
        if self.now != Now::Done {
            self.now = Now::Quiet { until: at + 1500 };
        }
    }

    /// Down in big steps while it's heard, up in small ones while it isn't,
    /// until the same level is the first one heard on the way up twice.
    fn answer(&mut self, heard: bool) {
        self.tries += 1;
        if heard {
            self.missed_loudest = 0;
            if self.climbing {
                self.heard_at.push(self.level);
                if self.heard_at.iter().filter(|l| (**l - self.level).abs() < 0.1).count() >= 2 {
                    return self.settle(Some(self.level));
                }
            }
            self.climbing = false;
            if self.level <= QUIETEST_DB {
                return self.settle(Some(self.level));
            }
            self.level = self.bounded(self.level - 10.0);
        } else {
            self.climbing = true;
            let up = self.bounded(self.level + 5.0);
            if up <= self.level {
                self.missed_loudest += 1;
                if self.missed_loudest >= 2 {
                    let best = self.heard_at.iter().copied().reduce(f64::min);
                    return self.settle(best);
                }
            }
            self.level = up;
        }
        if self.tries >= MOST_TRIES {
            // Unsure answers: the middle of the levels heard on the way up.
            let mut l = std::mem::take(&mut self.heard_at);
            l.sort_by(f64::total_cmp);
            self.settle(l.get(l.len() / 2).copied());
        }
    }

    fn settle(&mut self, found: Option<f64>) {
        let (ear, p) = (self.ear(), self.pitch());
        self.results[ear][p] = found;
        self.finished += 1;
        self.tries = 0;
        self.climbing = false;
        self.heard_at.clear();
        self.missed_loudest = 0;
        if self.finished >= 2 * PITCHES.len() {
            self.now = Now::Done;
        } else {
            // Start a little above the last one: easy to hear, never loud.
            self.level = self.bounded(found.map_or(START_DB, |l| (l + 15.0).min(-40.0)));
        }
    }
}

/// The sound that shows what to listen for: one easy beep in the left ear,
/// then one in the right.
pub fn example(eq: &[[f64; 7]; 2]) -> Vec<f32> {
    let one = |left: bool| {
        let e = eq[usize::from(!left)][3];
        crate::player::beep(left, PITCHES[3], (-40.0f64).min(LOUDEST_DB - e))
    };
    let mut out = one(true);
    out.extend(vec![0.0; crate::player::RATE]); // half a second
    out.extend(one(false));
    out
}

// ---- From the results to an EQ ----

/// How much worse than their own middle the person hears each pitch, in dB,
/// left ear then right.
fn shortfall(ears: &[Ear; 2]) -> [[f64; 7]; 2] {
    // A pitch that wasn't heard counts as just past the loudest beep.
    let off = |e: &Ear, p: usize| e[p].unwrap_or(LOUDEST_DB + 5.0) - USUAL[p];
    // How well the person hears the middle pitches with both ears sets the
    // zero, so a quiet or loud headphone volume makes no difference.
    let middle = [2, 3, 4];
    let zero = ears.iter().flat_map(|e| middle.map(|p| off(e, p))).sum::<f64>() / 6.0;
    let mut out = [[0.0; 7]; 2];
    for (ear, row) in ears.iter().zip(&mut out) {
        for (p, x) in row.iter_mut().enumerate() {
            *x = off(ear, p) - zero;
        }
    }
    out
}

/// The results for a chart: higher is heard better, 0 is the middle.
pub fn compared(ears: &[Ear; 2]) -> [[f64; 7]; 2] {
    shortfall(ears).map(|e| e.map(|x| -x))
}

/// The full correction for each ear, one gain per headphone EQ band.
pub fn correction(ears: &[Ear; 2]) -> [[f64; EQ_BANDS]; 2] {
    let mut out = [[0.0; EQ_BANDS]; 2];
    for (worse, gains) in shortfall(ears).iter().zip(&mut out) {
        for (p, x) in worse.iter().enumerate() {
            gains[p + 1] = (x / 2.0).clamp(MOST_DOWN_DB, MOST_UP_DB);
        }
        // The lowest and highest bands weren't tested: follow their
        // neighbour half-way.
        gains[0] = gains[1] / 2.0;
        gains[EQ_BANDS - 1] = gains[EQ_BANDS - 2] / 2.0;
    }
    for b in 0..EQ_BANDS {
        // Ears far apart meet in the middle, as near as they may be.
        let (l, r) = (out[0][b], out[1][b]);
        if (l - r).abs() > EAR_GAP_DB {
            let mid = (l + r) / 2.0;
            let half = EAR_GAP_DB / 2.0 * (l - r).signum();
            out[0][b] = mid + half;
            out[1][b] = mid - half;
        }
    }
    out
}

/// The correction at a strength for the lower and the higher sounds (0 to
/// 100 each); the band at 1 kHz takes the middle of the two.
pub fn at_strength(full: &[[f64; EQ_BANDS]; 2], low: f64, high: f64) -> [[f64; EQ_BANDS]; 2] {
    let mut out = *full;
    for ear in &mut out {
        for (b, g) in ear.iter_mut().enumerate() {
            let s = match b.cmp(&4) {
                std::cmp::Ordering::Less => low,
                std::cmp::Ordering::Equal => (low + high) / 2.0,
                std::cmp::Ordering::Greater => high,
            };
            *g = (*g * s / 100.0 * 10.0).round() / 10.0;
        }
    }
    out
}

/// What a set of EQ bands adds at one frequency, in dB. The same sums as
/// `qml/EqGraph.qml` (Robert Bristow-Johnson's EQ cookbook, at 48 kHz).
pub fn eq_db(bands: &[(bool, Band)], f: f64) -> f64 {
    const FS: f64 = 48000.0;
    let tau = std::f64::consts::TAU;
    bands
        .iter()
        .filter(|(on, _)| *on)
        .filter_map(|(_, b)| {
            let w0 = tau * b.freq.min(FS / 2.0 - 1.0) / FS;
            let (cw, sw) = (w0.cos(), w0.sin());
            let al = sw / (2.0 * b.q.max(0.1));
            let a = 10f64.powf(b.gain / 40.0);
            let sa = 2.0 * a.sqrt() * al;
            let (up, dn) = (a + 1.0, a - 1.0);
            let c = match b.shape.round() as i32 {
                1 => [(1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0, 1.0 + al, -2.0 * cw, 1.0 - al],
                2 => [(1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0, 1.0 + al, -2.0 * cw, 1.0 - al],
                3 => [1.0, -2.0 * cw, 1.0, 1.0 + al, -2.0 * cw, 1.0 - al],
                4 => [1.0 + al * a, -2.0 * cw, 1.0 - al * a, 1.0 + al / a, -2.0 * cw, 1.0 - al / a],
                5 => [a * (up - dn * cw + sa), 2.0 * a * (dn - up * cw), a * (up - dn * cw - sa), up + dn * cw + sa, -2.0 * (dn + up * cw), up + dn * cw - sa],
                6 => [a * (up + dn * cw + sa), -2.0 * a * (dn + up * cw), a * (up + dn * cw - sa), up - dn * cw + sa, 2.0 * (dn - up * cw), up - dn * cw - sa],
                _ => return None,
            };
            let w = tau * f / FS;
            let (c1, c2) = (w.cos(), (2.0 * w).cos());
            let size = |x: f64, y: f64, z: f64| x * x + y * y + z * z + 2.0 * (x * y + y * z) * c1 + 2.0 * x * z * c2;
            Some(10.0 * (size(c[0], c[1], c[2]).max(1e-12) / size(c[3], c[4], c[5]).max(1e-12)).log10())
        })
        .sum()
}

// ---- Saved results ----

/// The most results kept.
pub const MOST_TUNINGS: usize = 30;
const FILE_KIND: &str = "lantern-audio-ear-tunings";

pub mod msg {
    pub const NAME_EMPTY: &str = "Give it a name.";
    pub const NAME_LONG: &str = "That name is too long. Keep it to 40 characters or fewer.";
    pub const NAME_TAKEN: &str = "There's already one with that name.";
    pub const TOO_MANY: &str = "You have as many as Lantern Audio keeps (30). Delete one first.";
    pub const NOT_SAVED: &str = "Lantern Audio couldn't save that in your settings folder. Is the disk full? Try again.";
    pub const GONE: &str = "That one isn't there any more.";
    pub const NOT_DONE: &str = "The listening test isn't finished yet.";
}

/// One finished listening test.
#[derive(Debug, Clone, PartialEq)]
pub struct Tuning {
    /// A random number, so a profile made on another PC never points at one
    /// of these by accident.
    pub id: u32,
    pub name: String,
    /// Seconds since 1970.
    pub made: u64,
    pub ears: [Ear; 2],
}

#[derive(Debug, Clone, Default)]
pub struct Tunings {
    path: Option<PathBuf>,
    list: Vec<Tuning>,
}

pub fn tunings_path() -> Option<PathBuf> {
    crate::app_settings::settings_path().map(|p| p.with_file_name("ear-tunings.json"))
}

impl Tunings {
    /// The same ones, kept in this file from now on.
    #[cfg(test)]
    pub fn at(self, path: PathBuf) -> Self {
        Self { path: Some(path), ..self }
    }

    /// Read the file. A broken one is kept beside it, as with profiles.
    pub fn load(path: PathBuf) -> Self {
        let mut s = Self { path: Some(path.clone()), list: vec![] };
        let Ok(meta) = std::fs::metadata(&path) else { return s };
        let read = (meta.is_file() && meta.len() < 1024 * 1024)
            .then(|| std::fs::read_to_string(&path).ok())
            .flatten()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .filter(|v| v["kind"] == FILE_KIND);
        match read.as_ref().and_then(|v| v["tunings"].as_array()) {
            Some(all) => {
                for t in all.iter().filter_map(from_json) {
                    if s.list.len() < MOST_TUNINGS && s.get(t.id).is_none() && s.named(&t.name).is_none() {
                        s.list.push(t);
                    }
                }
            }
            None => {
                log::warn!("the ear tunings file couldn't be read; keeping it beside a fresh one");
                let _ = std::fs::rename(&path, path.with_extension("json.broken"));
            }
        }
        s
    }

    pub fn all(&self) -> &[Tuning] {
        &self.list
    }

    pub fn get(&self, id: u32) -> Option<&Tuning> {
        self.list.iter().find(|t| t.id == id)
    }

    fn named(&self, name: &str) -> Option<&Tuning> {
        self.list.iter().find(|t| t.name.to_lowercase() == name.to_lowercase())
    }

    fn check(&self, raw: &str, except: Option<u32>) -> Result<String, &'static str> {
        let name = clean_name(raw);
        if name.is_empty() {
            return Err(msg::NAME_EMPTY);
        }
        if name.chars().count() > crate::profiles::MAX_NAME {
            return Err(msg::NAME_LONG);
        }
        match self.named(&name) {
            Some(t) if Some(t.id) != except => Err(msg::NAME_TAKEN),
            _ => Ok(name),
        }
    }

    /// Keep a finished test. Returns its id.
    pub fn add(&mut self, raw: &str, ears: [Ear; 2], made: u64, seed: u64) -> Result<u32, &'static str> {
        if self.list.len() >= MOST_TUNINGS {
            return Err(msg::TOO_MANY);
        }
        let name = self.check(raw, None)?;
        let mut id = (seed ^ (seed >> 32)) as u32;
        while id == 0 || self.get(id).is_some() {
            id = id.wrapping_mul(0x9E37_79B1).wrapping_add(0x7F4A_7C15);
        }
        self.keep(|list| list.push(Tuning { id, name, made, ears }))?;
        Ok(id)
    }

    pub fn rename(&mut self, id: u32, raw: &str) -> Result<(), &'static str> {
        let name = self.check(raw, Some(id))?;
        let i = self.list.iter().position(|t| t.id == id).ok_or(msg::GONE)?;
        self.keep(|list| list[i].name = name)
    }

    /// Delete one from the file, but go on knowing it until [`Self::forget`],
    /// so devices using it can first go back to how they'd be without it.
    pub fn delete_saved(&self, id: u32) -> Result<(), &'static str> {
        let left: Vec<&Tuning> = self.list.iter().filter(|t| t.id != id).collect();
        self.save_list(&left).map_err(|e| {
            log::warn!("couldn't save the ear tunings: {e}");
            msg::NOT_SAVED
        })
    }

    pub fn forget(&mut self, id: u32) {
        self.list.retain(|t| t.id != id);
    }

    /// Make a change and save it. One that can't be saved isn't made, so it
    /// can be tried again.
    fn keep(&mut self, change: impl FnOnce(&mut Vec<Tuning>)) -> Result<(), &'static str> {
        let before = self.list.clone();
        change(&mut self.list);
        self.save_list(&self.list.iter().collect::<Vec<_>>()).map_err(|e| {
            log::warn!("couldn't save the ear tunings: {e}");
            self.list = before;
            msg::NOT_SAVED
        })
    }

    fn save_list(&self, list: &[&Tuning]) -> std::io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        let list: Vec<Value> = list.iter().map(|t| to_json(t)).collect();
        let text = serde_json::to_string_pretty(&json!({ "kind": FILE_KIND, "version": 1, "tunings": list })).unwrap_or_default();
        write_private(path, &text)
    }
}

/// Write a file only this user can read: how well someone hears, or what
/// their devices are called, is nobody else's business. Written beside it first, then moved into place.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.saving");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(text.as_bytes())?;
    drop(f);
    std::fs::rename(&tmp, path)
}

fn to_json(t: &Tuning) -> Value {
    json!({ "id": t.id, "name": t.name, "made": t.made, "left": t.ears[0], "right": t.ears[1] })
}

fn from_json(v: &Value) -> Option<Tuning> {
    let ear = |k: &str| -> Option<Ear> {
        let a = v[k].as_array().filter(|a| a.len() == PITCHES.len())?;
        let mut out: Ear = [None; 7];
        for (slot, x) in out.iter_mut().zip(a) {
            *slot = match x {
                Value::Null => None,
                x => Some(x.as_f64().filter(|x| (QUIETEST_DB - 20.0..=0.0).contains(x))?),
            };
        }
        Some(out)
    };
    let name = clean_name(v["name"].as_str()?);
    let id = u32::try_from(v["id"].as_u64()?).ok().filter(|i| *i != 0)?;
    (!name.is_empty() && name.chars().count() <= crate::profiles::MAX_NAME)
        .then_some(())
        .and_then(|()| Some(Tuning { id, name, made: v["made"].as_u64().unwrap_or(0), ears: [ear("left")?, ear("right")?] }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eq_presets::{HEADPHONE_BANDS, headphone_curve};

    const FLAT: [[f64; 7]; 2] = [[0.0; 7]; 2];

    #[test]
    fn a_result_that_cant_be_saved_says_so_and_can_be_tried_again() {
        let dir = std::env::temp_dir().join(format!("lantern-tunings-full-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("ear-tunings.json");
        let mut t = Tunings::load(path.clone());
        let kept = t.add("Mine", [[Some(-60.0); 7]; 2], 1, 1).unwrap();
        // Something in the way of the file being written.
        let block = path.with_extension("json.saving");
        std::fs::create_dir_all(block.join("x")).unwrap();
        assert_eq!(t.add("Other", [[Some(-60.0); 7]; 2], 2, 2), Err(msg::NOT_SAVED));
        assert_eq!(t.rename(kept, "New"), Err(msg::NOT_SAVED));
        assert_eq!(t.delete_saved(kept), Err(msg::NOT_SAVED));
        assert_eq!(t.all().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Mine"]);
        std::fs::remove_dir_all(&block).unwrap();
        assert!(t.add("Other", [[Some(-60.0); 7]; 2], 2, 2).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A pretend listener who hears a beep when it's at or above their own
    /// level at that pitch. Returns the test, the time it took and the
    /// loudest beep, and checks the sound never jumps up.
    fn listen(ears: [[f64; 7]; 2], eq: [[f64; 7]; 2], seed: u64) -> (EarTest, u64, f64) {
        let mut t = EarTest::new(0, eq, seed);
        let (mut at, mut loudest) = (0u64, f64::MIN);
        let mut last: Option<Beep> = None;
        while !t.done() {
            at += 50;
            assert!(at < 30 * 60 * 1000, "the test ends");
            if let Some(b) = t.tick(at) {
                let p = PITCHES.iter().position(|x| *x == b.pitch).unwrap();
                let e = usize::from(!b.left);
                let at_ear = b.db + eq[e][p];
                loudest = loudest.max(at_ear).max(b.db);
                if let Some(l) = last.filter(|l| l.pitch == b.pitch && l.left == b.left) {
                    assert!(b.db - l.db <= 5.0 + 1e-9, "up in small steps only");
                }
                last = Some(b);
                if at_ear >= ears[e][p] {
                    t.heard();
                }
            }
        }
        (t, at, loudest)
    }

    /// An EQ that cuts a pitch right out can't be made up for: the beep
    /// stays within the limit instead.
    #[test]
    fn a_beep_never_passes_the_limit() {
        let notch = |f: f64| [(true, Band { shape: 3.0, freq: f, gain: 0.0, q: 1.0 })];
        for f in PITCHES {
            let eq = [PITCHES.map(|p| eq_db(&notch(f), p)); 2];
            let mut t = EarTest::new(0, eq, 7);
            let mut at = 0;
            while !t.done() && at < 30 * 60 * 1000 {
                at += 50;
                if let Some(b) = t.tick(at) {
                    assert!(b.db <= LOUDEST_DB, "{f} Hz: {}", b.db);
                }
            }
        }
    }

    #[test]
    fn the_test_finds_what_a_listener_hears() {
        let ears = [[-62.0, -71.0, -78.0, -85.0, -84.0, -77.0, -60.0], [-60.0, -70.0, -80.0, -83.0, -80.0, -66.0, -48.0]];
        for seed in 1..6 {
            let (t, ms, loudest) = listen(ears, FLAT, seed * 7919);
            for e in 0..2 {
                for p in 0..7 {
                    let got = t.results()[e][p].unwrap();
                    assert!(got >= ears[e][p] && got < ears[e][p] + 5.0 + 1e-9, "ear {e} pitch {p}: {got} for {}", ears[e][p]);
                }
            }
            assert!(ms < 8 * 60 * 1000, "it takes {} s", ms / 1000);
            assert!(loudest <= LOUDEST_DB, "{loudest}");
            assert_eq!(t.progress(), (1.0, 1.0));
        }
    }

    #[test]
    fn an_eq_that_is_on_is_allowed_for() {
        let ears = [[-70.0; 7]; 2];
        let eq = [[6.0, 3.0, 0.0, -4.0, 0.0, 8.0, 12.0], [0.0, 0.0, -12.0, 0.0, 0.0, 0.0, -6.0]];
        let (t, _, loudest) = listen(ears, eq, 42);
        assert!(loudest <= LOUDEST_DB + 1e-9, "never louder than the top, with or without the EQ: {loudest}");
        for e in 0..2 {
            for p in 0..7 {
                let got = t.results()[e][p].unwrap();
                assert!((-70.0..-64.9).contains(&got), "ear {e} pitch {p}: {got}");
            }
        }
    }

    #[test]
    fn someone_who_hears_nothing_or_presses_all_the_time_still_gets_to_the_end() {
        let (t, _, loudest) = listen([[0.0; 7]; 2], FLAT, 3);
        assert_eq!(t.results(), [[None; 7]; 2]);
        assert!(loudest <= LOUDEST_DB);
        assert!(correction(&t.results()).iter().flatten().all(|g| g.is_finite() && *g <= MOST_UP_DB));
        let (t, _, _) = listen([[-200.0; 7]; 2], FLAT, 3);
        assert_eq!(t.results(), [[Some(QUIETEST_DB); 7]; 2]);
        // Presses while it's quiet are counted, and don't move the test.
        let mut t = EarTest::new(0, FLAT, 9);
        t.heard();
        t.heard();
        assert_eq!((t.stray, t.progress()), (2, (0.0, 0.0)));
        // A pause waits a moment before the next beep.
        t.resume(10_000);
        assert_eq!(t.tick(11_000), None);
        assert!(t.tick(11_500).is_some());
    }

    #[test]
    fn random_answers_never_break_it() {
        let mut seed = 0x51_u64;
        for round in 0..200u64 {
            let mut t = EarTest::new(0, FLAT, round);
            let mut at = 0;
            while !t.done() {
                at += 100;
                if let Some(b) = t.tick(at) {
                    assert!(b.db <= LOUDEST_DB && b.db >= QUIETEST_DB);
                }
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                if seed >> 62 == 0 {
                    t.heard();
                }
                assert!(at < 60 * 60 * 1000);
            }
            for g in correction(&t.results()).iter().flatten() {
                assert!((MOST_DOWN_DB..=MOST_UP_DB).contains(g));
            }
        }
    }

    fn usual_ear(shift: f64) -> Ear {
        USUAL.map(|u| Some(u + shift))
    }

    #[test]
    fn usual_ears_need_nothing_and_the_volume_makes_no_difference() {
        for shift in [-90.0, -60.0] {
            let c = correction(&[usual_ear(shift), usual_ear(shift)]);
            assert!(c.iter().flatten().all(|g| g.abs() < 1e-9), "{c:?}");
        }
    }

    #[test]
    fn a_worse_ear_or_pitch_gets_more_within_limits() {
        let mut left = usual_ear(-80.0);
        left[5] = left[5].map(|x| x + 10.0);
        left[6] = left[6].map(|x| x + 40.0);
        let c = correction(&[left, usual_ear(-80.0)]);
        assert!((c[0][6] - 5.0).abs() < 1e-9 || c[0][6] - c[1][6] <= EAR_GAP_DB + 1e-9, "half of 10 dB, or the most the ears may differ: {c:?}");
        assert!(c[0][7] > 0.0 && c[0][7] <= MOST_UP_DB);
        for (l, r) in c[0].iter().zip(&c[1]) {
            assert!((l - r).abs() <= EAR_GAP_DB + 1e-9);
        }
        // Strength: none, half, all; low and high on their own.
        let zero = at_strength(&c, 0.0, 0.0);
        assert!(zero.iter().flatten().all(|g| *g == 0.0));
        let low = at_strength(&c, 100.0, 0.0);
        assert!(low[0][5..].iter().all(|g| *g == 0.0));
        let all = at_strength(&c, 100.0, 100.0);
        assert!(all[0].iter().zip(&c[0]).all(|(a, b)| (a - b).abs() <= 0.051));
    }

    #[test]
    fn the_eq_sum_matches_what_the_bands_say() {
        let on = |b: &[Band]| b.iter().map(|b| (true, *b)).collect::<Vec<_>>();
        let flat = on(&headphone_curve([0.0; 9]));
        assert!(HEADPHONE_BANDS.iter().all(|f| eq_db(&flat, *f).abs() < 1e-6));
        let one = on(&headphone_curve([0.0, 0.0, 0.0, 0.0, 6.0, 0.0, 0.0, 0.0, 0.0]));
        assert!((eq_db(&one, 1000.0) - 6.0).abs() < 1e-6, "a bell gives its gain at its middle");
        assert!(eq_db(&one, 60.0).abs() < 0.2);
        let shelf = on(&headphone_curve([6.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        assert!((eq_db(&shelf, 20.0) - 6.0).abs() < 0.5, "{}", eq_db(&shelf, 20.0));
        let cut = [(true, Band { shape: 2.0, freq: 80.0, gain: 0.0, q: 0.71 })];
        assert!(eq_db(&cut, 20.0) < -20.0 && eq_db(&cut, 1000.0).abs() < 0.1);
        assert_eq!(eq_db(&[(false, cut[0].1)], 20.0), 0.0, "off is off");
        assert_eq!(eq_db(&[(true, Band { shape: 0.0, ..cut[0].1 })], 20.0), 0.0, "not set yet");
    }

    #[test]
    fn results_are_kept_privately_and_odd_files_are_safe() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("lantern-ears-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let path = d.join("ear-tunings.json");
        let mut s = Tunings::load(path.clone());
        let ears = [usual_ear(-80.0), [None; 7]];
        let id = s.add(" My  ears ", ears, 5, 0xABCD_EF01_2345_6789).unwrap();
        assert!(id != 0);
        assert_eq!(s.add("MY EARS", ears, 5, 1), Err(msg::NAME_TAKEN));
        assert_eq!(s.add("", ears, 5, 1), Err(msg::NAME_EMPTY));
        let other = s.add("Other", ears, 6, 0xABCD_EF01_2345_6789).unwrap();
        assert_ne!(id, other, "the same number is never used twice");
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let mut again = Tunings::load(path.clone());
        assert_eq!(again.all(), s.all());
        assert_eq!(again.rename(id, "Other"), Err(msg::NAME_TAKEN));
        again.rename(id, "Mine").unwrap();
        assert_eq!(again.rename(12345, "x"), Err(msg::GONE));
        again.delete_saved(other).unwrap();
        again.forget(other);
        assert_eq!(Tunings::load(path.clone()).all().len(), 1);
        for bad in [
            "nonsense",
            r#"{"kind":"something else"}"#,
            r#"{"kind":"lantern-audio-ear-tunings","tunings":7}"#,
        ] {
            std::fs::write(&path, bad).unwrap();
            assert!(Tunings::load(path.clone()).all().is_empty());
            assert!(d.join("ear-tunings.json.broken").exists());
        }
        let odd = json!({ "kind": FILE_KIND, "tunings": [
            { "id": 1, "name": "short", "left": [1], "right": [] },
            { "id": 2, "name": "loud", "left": [99,1,1,1,1,1,1], "right": [null,null,null,null,null,null,null] },
            { "id": 0, "name": "zero", "left": [null,null,null,null,null,null,null], "right": [null,null,null,null,null,null,null] },
            { "id": 4, "name": "good", "left": [-50,null,null,null,null,null,null], "right": [null,null,null,null,null,null,null] },
            { "id": 4, "name": "same id", "left": [-50,null,null,null,null,null,null], "right": [null,null,null,null,null,null,null] }
        ] });
        std::fs::write(&path, odd.to_string()).unwrap();
        assert_eq!(Tunings::load(path).all().iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), vec!["good"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}

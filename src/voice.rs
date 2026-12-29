// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The voice work for a mic that isn't Beacn's (a headset's, say). A Beacn
//! Mic or Studio does this work itself; for any other mic the computer does
//! it, with the same settings on the same pages: background noise removal,
//! a noise gate, a nine-band EQ, softer S sounds, a compressor, fuller lows,
//! sparkle, and how loud it all goes out.
//!
//! Plain maths on samples, with no PipeWire and no files, so all of it is
//! tested here. src/fx_engine.rs feeds it real sound, on PipeWire's sound
//! thread: nothing here allocates, locks or waits once it's made.
//!
//! Hearing safety, as in src/dsp.rs: whatever makes the voice louder goes up
//! 3 dB every 120 ms, quieter is quick, and nothing ever leaves louder than
//! 1 dB under the most a sound can be.

use crate::clean::Cleaner;
use crate::device_api::DeviceKind;
use crate::dsp::{DOWN_DB_S, Limiter, Num, UP_DB_S, db, ease, gain};
use crate::schema::{EQ_BANDS, SettingSpec, spec_for};
use serde_json::Value;
use std::f32::consts::TAU;
use std::sync::LazyLock;

/// The settings that make up the voice, in the order [`VoiceSet`] keeps them.
/// The EQ's come after these, five for each band.
const FIRST: [&str; 25] = [
    "mic.gain",
    "mic.output_gain",
    "gate.on",
    "gate.threshold",
    "gate.ratio",
    "gate.attack",
    "gate.release",
    "compressor.on",
    "compressor.threshold",
    "compressor.ratio",
    "compressor.attack",
    "compressor.release",
    "compressor.makeup",
    "deesser.on",
    "deesser.amount",
    "exciter.on",
    "exciter.amount",
    "exciter.freq",
    "bass.on",
    "bass.amount",
    "bass.preset",
    "subwoofer.on",
    "subwoofer.amount",
    "suppressor.on",
    "suppressor.amount",
];
const BAND: [&str; 5] = ["on", "type", "freq", "gain", "q"];
pub const COUNT: usize = FIRST.len() + EQ_BANDS * BAND.len();

static SPECS: LazyLock<Vec<&'static SettingSpec>> = LazyLock::new(|| {
    let bands = (1..=EQ_BANDS).flat_map(|n| BAND.iter().map(move |w| format!("eq.band{n}.{w}")));
    let keys = FIRST.iter().map(|k| k.to_string()).chain(bands);
    keys.map(|k| spec_for(DeviceKind::Other, &k).unwrap_or_else(|| panic!("{k} isn't a setting of another mic"))).collect()
});

/// The voice's settings, whole.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceSet([f32; COUNT]);

impl Default for VoiceSet {
    fn default() -> Self {
        VoiceSet(std::array::from_fn(|i| SPECS[i].default as f32))
    }
}

impl VoiceSet {
    /// From whatever knows the settings by key. One that isn't known, or is
    /// out of its range, has its default.
    pub fn read(get: impl Fn(&str) -> Option<f64>) -> Self {
        VoiceSet(std::array::from_fn(|i| {
            let s = SPECS[i];
            get(s.key).and_then(|v| s.validate(v).ok()).unwrap_or(s.default) as f32
        }))
    }
    pub fn from_json(v: &Value) -> Option<Self> {
        let list = v.as_array().filter(|a| a.len() == COUNT)?;
        Some(VoiceSet(std::array::from_fn(|i| {
            let s = SPECS[i];
            // (Through the sound's own number and back it may have moved by a
            // hair past its range's end.)
            let v = list[i].as_f64().map(|v| match s.kind {
                crate::schema::SpecKind::Float { min, max, .. } => v.clamp(min, max),
                _ => v,
            });
            v.and_then(|v| s.validate(v).ok()).unwrap_or(s.default) as f32
        })))
    }
    pub fn to_json(&self) -> Value {
        self.0.iter().map(|v| Value::from(f64::from(*v))).collect::<Vec<_>>().into()
    }
    /// Everything off and nothing louder: the voice as it comes.
    pub fn flat() -> Self {
        let mut v = Self::default();
        for (i, s) in SPECS.iter().enumerate() {
            if s.key.ends_with(".on") || matches!(s.key, "mic.gain" | "mic.output_gain") {
                v.0[i] = 0.0;
            }
        }
        v
    }
}

/// The settings as the sound thread reads them.
pub struct VoiceParams([Num; COUNT]);

impl VoiceParams {
    pub fn new(v: &VoiceSet) -> Self {
        let p = VoiceParams(std::array::from_fn(|_| Num::default()));
        p.set(v);
        p
    }
    pub fn set(&self, v: &VoiceSet) {
        for (n, v) in self.0.iter().zip(v.0) {
            n.set(v);
        }
    }
    /// All of them at once, by name.
    fn now(&self) -> Now {
        let mut at = 0;
        let mut next = || {
            at += 1;
            self.0[at - 1].get()
        };
        let mut n = Now {
            gain: next(),
            out: next(),
            gate: next() > 0.5,
            gate_at: next(),
            gate_ratio: next(),
            gate_open: next(),
            gate_shut: next(),
            comp: next() > 0.5,
            comp_at: next(),
            comp_ratio: next(),
            comp_attack: next(),
            comp_release: next(),
            makeup: next(),
            ess: next() > 0.5,
            ess_by: next(),
            shine: next() > 0.5,
            shine_by: next(),
            shine_from: next(),
            low: next() > 0.5,
            low_by: next(),
            low_style: next(),
            deep: next() > 0.5,
            deep_by: next(),
            clean: next() > 0.5,
            clean_by: next(),
            bands: Default::default(),
        };
        for b in &mut n.bands {
            *b = BandSet { on: next() > 0.5, shape: next() as u8, freq: next(), gain: next(), q: next() };
        }
        n
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct BandSet {
    on: bool,
    shape: u8,
    freq: f32,
    gain: f32,
    q: f32,
}

struct Now {
    gain: f32,
    out: f32,
    gate: bool,
    gate_at: f32,
    gate_ratio: f32,
    gate_open: f32,
    gate_shut: f32,
    comp: bool,
    comp_at: f32,
    comp_ratio: f32,
    comp_attack: f32,
    comp_release: f32,
    makeup: f32,
    ess: bool,
    ess_by: f32,
    shine: bool,
    shine_by: f32,
    shine_from: f32,
    low: bool,
    low_by: f32,
    low_style: f32,
    deep: bool,
    deep_by: f32,
    clean: bool,
    clean_by: f32,
    bands: [BandSet; EQ_BANDS],
}

/// The shapes of a band, in the order of `crate::schema::EQ_TYPES`.
const HIGH_CUT: u8 = 1;
const LOW_CUT: u8 = 2;
const NOTCH: u8 = 3;
const BELL: u8 = 4;
const LOW_SHELF: u8 = 5;
const HIGH_SHELF: u8 = 6;

/// A two-pole filter, from the well-known audio EQ formulas. One ear: a
/// voice comes from one place.
#[derive(Clone, Copy, Default)]
struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Filter {
    fn set(&mut self, shape: u8, freq: f32, gain_db: f32, q: f32, rate: f32) {
        // Kept clear of the top of what this sample rate can hold.
        let w = TAU * freq.clamp(10.0, rate * 0.45) / rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q.clamp(0.1, 10.0));
        let a = 10f32.powf(gain_db / 40.0);
        let k = 2.0 * a.sqrt() * alpha;
        let (b, a0, a1, a2) = match shape {
            HIGH_CUT => ([(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0], 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            LOW_CUT => ([(1.0 + cos) / 2.0, -1.0 - cos, (1.0 + cos) / 2.0], 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            NOTCH => ([1.0, -2.0 * cos, 1.0], 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            BELL => ([1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a], 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a),
            LOW_SHELF | HIGH_SHELF => {
                let s = if shape == LOW_SHELF { 1.0 } else { -1.0 };
                (
                    [a * ((a + 1.0) - s * (a - 1.0) * cos + k), s * 2.0 * a * ((a - 1.0) - s * (a + 1.0) * cos), a * ((a + 1.0) - s * (a - 1.0) * cos - k)],
                    (a + 1.0) + s * (a - 1.0) * cos + k,
                    s * -2.0 * ((a - 1.0) + s * (a + 1.0) * cos),
                    (a + 1.0) + s * (a - 1.0) * cos - k,
                )
            }
            _ => ([1.0, 0.0, 0.0], 1.0, 0.0, 0.0),
        };
        self.b = b.map(|v| v / a0);
        self.a = [a1 / a0, a2 / a0];
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        // Numbers too small to hear make some processors very slow.
        for v in &mut self.z {
            if v.abs() < 1e-18 {
                *v = 0.0;
            }
        }
        y
    }
}

/// One band of the EQ on its way to what it should be. Its shape changes
/// only while it isn't heard, so nothing clicks.
#[derive(Clone, Copy, Default)]
struct Band {
    set: BandSet,
    filter: Filter,
    /// The gain now (dB), and how much of the band is heard (0 to 1).
    gain: f32,
    wet: f32,
}

impl Band {
    fn step(&mut self, to: BandSet, secs: f32, rate: f32) {
        let same = to.shape == self.set.shape;
        let has_gain = matches!(self.set.shape, BELL..=HIGH_SHELF);
        // One with a gain leaves by way of 0 dB, the others fade.
        let want = if to.on && same && has_gain { to.gain } else { 0.0 };
        let was = self.gain;
        self.gain = ease(self.gain, want, UP_DB_S * secs, DOWN_DB_S * secs);
        let there = if has_gain { true } else { to.on && same && self.set.shape != 0 };
        // (What a cut takes away comes back slowly: that's louder.)
        self.wet = ease(self.wet, if there { 1.0 } else { 0.0 }, secs / 0.03, secs / 0.2);
        let gone = if has_gain { self.gain == 0.0 } else { self.wet == 0.0 };
        if !same && gone {
            // Out of the way: it can be another shape now.
            *self = Band { set: to, wet: if matches!(to.shape, BELL..=HIGH_SHELF) { 1.0 } else { 0.0 }, ..Band::default() };
            self.filter.set(to.shape, to.freq, 0.0, to.q, rate);
        } else if same && (to != self.set || was != self.gain) {
            self.set = to;
            self.filter.set(to.shape, to.freq, self.gain, to.q, rate);
        }
    }
    /// Whether it does anything at all.
    fn heard(&self) -> bool {
        match self.set.shape {
            BELL..=HIGH_SHELF => self.gain != 0.0,
            0 => false,
            _ => self.wet > 0.0,
        }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.filter.run(x);
        x + (y - x) * self.wet
    }
}

/// How fast something that takes `ms` moves, for each step of `secs`.
fn speed(ms: f32, secs: f32) -> f32 {
    1.0 - (-secs / (ms.max(0.1) / 1000.0)).exp()
}

/// As quiet as a gate makes it (dB).
const SHUT: f32 = -80.0;
/// A gate waits this long after the last word before it begins to close.
const GATE_HOLD_S: f32 = 0.15;
/// Where S sounds are.
const S_FROM: f32 = 5500.0;
/// The most a sharp S is turned down (dB), at 100%.
const S_MOST: f32 = 14.0;
/// Nothing leaves louder than this (dB).
const CEILING: f32 = -1.0;
/// Settings are looked at every this many frames.
const STEP: usize = 32;
/// Where "Low boost" works, by style.
const LOW_AT: [f32; 4] = [110.0, 150.0, 200.0, 260.0];

/// The voice's work, from the mic's sound to what others hear.
pub struct Voice {
    rate: f32,
    cleaner: Cleaner,
    gain: f32,
    bands: [Band; EQ_BANDS],
    /// How loud it is for the gate, whether it's open, how long it's been
    /// quiet, and the gate's gain (dB).
    heard: f32,
    open: bool,
    quiet_for: f32,
    gate: f32,
    ess: Filter,
    ess_shelf: Filter,
    ess_loud: f32,
    all_loud: f32,
    ess_gain: f32,
    loud: f32,
    squeeze: f32,
    makeup: f32,
    low: Band,
    deep: Band,
    shine_in: Filter,
    shine_out: Filter,
    shine_from: f32,
    shine: f32,
    out: f32,
    limiter: Limiter,
    /// The gain of the last sample, so the next block starts from there.
    before: f32,
    after: f32,
}

fn safe_rate(rate: f32) -> f32 {
    if rate.is_finite() { rate.clamp(8000.0, 192_000.0) } else { 48000.0 }
}

impl Voice {
    pub fn new(rate: f32) -> Self {
        let rate = safe_rate(rate);
        let mut v = Voice {
            rate,
            cleaner: Cleaner::default(),
            gain: 0.0,
            bands: Default::default(),
            heard: 0.0,
            open: true,
            quiet_for: 0.0,
            gate: 0.0,
            ess: Filter::default(),
            ess_shelf: Filter::default(),
            ess_loud: 0.0,
            all_loud: 0.0,
            ess_gain: 0.0,
            loud: 0.0,
            squeeze: 0.0,
            makeup: 0.0,
            low: Band::default(),
            deep: Band::default(),
            shine_in: Filter::default(),
            shine_out: Filter::default(),
            shine_from: 0.0,
            shine: 0.0,
            out: 0.0,
            limiter: Limiter::new(rate),
            before: 1.0,
            after: 1.0,
        };
        v.cleaner.set_rate(rate);
        v.ess.set(LOW_CUT, S_FROM, 0.0, 0.7, rate);
        v
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// The same work at another sample rate: how far things were turned up
    /// or down stays, so nothing jumps.
    /// (On the sound thread, so nothing new is made for it.)
    pub fn set_rate(&mut self, rate: f32) {
        self.rate = safe_rate(rate);
        self.cleaner.set_rate(self.rate);
        for b in self.bands.iter_mut().chain([&mut self.low, &mut self.deep]) {
            b.filter = Filter::default();
            b.filter.set(b.set.shape, b.set.freq, b.gain, b.set.q, self.rate);
        }
        self.ess = Filter::default();
        self.ess.set(LOW_CUT, S_FROM, 0.0, 0.7, self.rate);
        self.ess_shelf = Filter::default();
        (self.ess_loud, self.all_loud, self.ess_gain, self.loud) = (0.0, 0.0, 0.0, 0.0);
        (self.shine_in, self.shine_out, self.shine_from) = (Filter::default(), Filter::default(), 0.0);
        self.limiter = Limiter::new(self.rate);
    }

    /// Work on stereo frames in place (left and right taking turns). The
    /// voice comes out the same in both.
    pub fn run(&mut self, sound: &mut [f32], p: &VoiceParams) {
        let p = p.now();
        for f in sound.chunks_exact_mut(2) {
            let ear = |x: f32| if x.is_finite() { x.clamp(-16.0, 16.0) } else { 0.0 };
            let x = (ear(f[0]) + ear(f[1])) / 2.0;
            f.fill(x);
        }
        // The noise goes first, so everything after it only hears the voice.
        // (How much of the noise goes: all of it at 100%, 20 dB at 50%.)
        self.cleaner.run_down_to(sound, p.clean && p.clean_by > 0.0, -40.0 * (p.clean_by / 100.0).clamp(0.0, 1.0));
        for block in sound.chunks_mut(STEP * 2) {
            self.block(block, &p);
        }
    }

    fn block(&mut self, block: &mut [f32], p: &Now) {
        let rate = self.rate;
        let secs = (block.len() / 2) as f32 / rate;
        let (up, down) = (UP_DB_S * secs, DOWN_DB_S * secs);
        self.gain = ease(self.gain, p.gain, up, down);
        self.gate_step(block, p, secs, up);
        for (b, to) in self.bands.iter_mut().zip(p.bands) {
            b.step(to, secs, rate);
        }
        let low_at = LOW_AT[(p.low_style.max(0.0) as usize).min(LOW_AT.len() - 1)];
        self.low.step(BandSet { on: p.low, shape: LOW_SHELF, freq: low_at, gain: p.low_by * 0.9, q: 0.7 }, secs, rate);
        self.deep.step(BandSet { on: p.deep, shape: BELL, freq: 70.0, gain: p.deep_by, q: 0.8 }, secs, rate);
        self.makeup = ease(self.makeup, if p.comp { p.makeup } else { 0.0 }, up, down);
        self.out = ease(self.out, p.out, up, down);
        if self.shine_from != p.shine_from {
            self.shine_from = p.shine_from;
            self.shine_in.set(LOW_CUT, p.shine_from, 0.0, 0.7, rate);
            self.shine_out.set(LOW_CUT, p.shine_from, 0.0, 0.7, rate);
        }
        self.shine = ease(self.shine, if p.shine { p.shine_by / 100.0 } else { 0.0 }, secs, secs * 4.0);

        // What's before the EQ, and after everything, in steps too small to
        // hear from one frame to the next.
        let n = (block.len() / 2).max(1) as f32;
        let shut = if self.gate <= SHUT + 0.1 { 0.0 } else { 1.0 };
        let (before, after) = (gain(self.gain + self.gate) * shut, gain(self.makeup + self.out));
        let (step_b, step_a) = ((before - self.before) / n, (after - self.after) / n);
        let one = 1.0 / rate;
        // (An S is short; the voice around it is what it's measured against.)
        let (fast, slow) = (speed(4.0, one), speed(60.0, one));
        let (ess_down, ess_up) = (speed(1.5, one), speed(40.0, one));
        let level = speed(5.0, one);
        let (attack, release) = (speed(p.comp_attack, one), speed(p.comp_release, one));
        let back = speed(250.0, one);
        let ceiling = gain(CEILING);
        // (The highs go down all together, so it's looked at once a step.)
        let softer = self.ess_gain < -0.02;
        if softer {
            self.ess_shelf.set(HIGH_SHELF, S_FROM * 0.8, self.ess_gain, 0.7, rate);
        }
        for f in block.chunks_exact_mut(2) {
            self.before += step_b;
            self.after += step_a;
            let mut y = f[0] * self.before;
            for b in &mut self.bands {
                if b.heard() {
                    y = b.run(y);
                }
            }
            // Sharp S sounds: the highs on their own, turned down while they
            // stand out from the rest.
            let s = self.ess.run(y);
            self.ess_loud += fast * (s * s - self.ess_loud);
            self.all_loud += slow * (y * y - self.all_loud);
            let over = if p.ess && self.ess_loud > 1e-8 { 10.0 * (self.ess_loud / self.all_loud.max(1e-10)).log10() + 9.0 } else { 0.0 };
            let to = -over.clamp(0.0, 1.0) * over.min(12.0) / 12.0 * S_MOST * p.ess_by / 100.0;
            self.ess_gain += (to - self.ess_gain) * if to < self.ess_gain { ess_down } else { ess_up };
            if softer {
                y = self.ess_shelf.run(y);
            }
            // The compressor: what's over the threshold is turned down, with
            // a soft corner 6 dB wide.
            self.loud += level * (y * y - self.loud);
            let mut to = 0.0;
            if p.comp {
                // (3 dB: from the power of a tone to its peak.)
                let over = db(self.loud.sqrt()) + 3.0 - p.comp_at;
                let slope = 1.0 / p.comp_ratio.max(1.0) - 1.0;
                to = if over <= -3.0 {
                    0.0
                } else if over >= 3.0 {
                    over * slope
                } else {
                    (over + 3.0).powi(2) / 12.0 * slope
                };
            }
            self.squeeze += (to - self.squeeze) * if to < self.squeeze { attack } else { release };
            y *= gain(self.squeeze);
            if self.low.heard() {
                y = self.low.run(y);
            }
            if self.deep.heard() {
                y = self.deep.run(y);
            }
            if self.shine > 0.0 {
                // New highs made out of the ones there are.
                let h = self.shine_in.run(y);
                let made = self.shine_out.run((h * 6.0).tanh() / 3.0 + h * h.abs());
                y += made * self.shine * 0.6;
            }
            y *= self.after;
            let out = self.limiter.run([y, y], ceiling, back);
            f.copy_from_slice(&out);
        }
        (self.before, self.after) = (before, after);
    }

    fn gate_step(&mut self, block: &[f32], p: &Now, secs: f32, up: f32) {
        let peak = block.iter().fold(0.0f32, |a, x| a.max(x.abs())) * gain(self.gain);
        self.heard = peak.max(self.heard * (-secs / 0.03).exp());
        if !p.gate {
            // Turned off while shut: back up gently.
            self.gate = ease(self.gate, 0.0, up * if self.gate < -40.0 { 8.0 } else { 1.0 }, 0.0);
            (self.open, self.quiet_for) = (true, 0.0);
            return;
        }
        let under = p.gate_at - db(self.heard);
        // (Twice the threshold's edge would chatter: it closes 3 dB lower.)
        if under <= 0.0 {
            (self.open, self.quiet_for) = (true, 0.0);
        } else if under > 3.0 {
            self.quiet_for += secs;
            self.open &= self.quiet_for <= GATE_HOLD_S;
        }
        let to = if self.open { 0.0 } else { (-under.max(0.0) * (p.gate_ratio.max(1.0) - 1.0) * 2.0).max(SHUT) };
        // "Attack" is how long it takes to open, "Release" to close.
        self.gate = ease(self.gate, to, -SHUT * secs / (p.gate_open.max(1.0) / 1000.0), -SHUT * secs / (p.gate_shut.max(1.0) / 1000.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48000.0;

    fn with(sets: &[(&str, f64)]) -> VoiceSet {
        for (k, _) in sets {
            assert!(SPECS.iter().any(|s| s.key == *k), "{k}");
        }
        let flat = VoiceSet::flat();
        VoiceSet::read(|k| sets.iter().find(|(s, _)| *s == k).map(|(_, v)| *v).or_else(|| SPECS.iter().position(|s| s.key == k).map(|i| f64::from(flat.0[i]))))
    }
    fn tone(f: f32, amp: f32, secs: f32) -> Vec<f32> {
        (0..(secs * RATE) as usize).flat_map(|i| [amp * (TAU * f * i as f32 / RATE).sin(); 2]).collect()
    }
    fn hiss(amp: f32, secs: f32) -> Vec<f32> {
        let mut s = 0x1234_5678_u32;
        (0..(secs * RATE) as usize)
            .flat_map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                [amp * (s as f32 / u32::MAX as f32 * 2.0 - 1.0); 2]
            })
            .collect()
    }
    /// Through the voice's work in blocks, as the sound comes.
    fn work(set: &VoiceSet, mut sound: Vec<f32>) -> Vec<f32> {
        let (mut v, p) = (Voice::new(RATE), VoiceParams::new(set));
        for b in sound.chunks_mut(2 * 480) {
            v.run(b, &p);
        }
        sound
    }
    /// How loud its last half second is (dB).
    fn end(sound: &[f32]) -> f32 {
        let t = &sound[sound.len() - RATE as usize..];
        db((t.iter().map(|x| x * x).sum::<f32>() / t.len() as f32).sqrt())
    }
    fn change(sets: &[(&str, f64)], sound: Vec<f32>) -> f32 {
        let was = end(&sound);
        end(&work(&with(sets), sound)) - was
    }

    #[test]
    fn the_settings_survive_the_trip_and_odd_ones_are_held_in() {
        let v = with(&[("mic.gain", 12.0), ("gate.on", 1.0), ("eq.band3.gain", -4.5), ("suppressor.amount", 70.0)]);
        assert_eq!(VoiceSet::from_json(&v.to_json()), Some(v.clone()));
        assert_eq!(VoiceSet::from_json(&serde_json::from_str(&v.to_json().to_string()).unwrap()), Some(v));
        for bad in [Value::Null, serde_json::json!([]), serde_json::json!([1, 2, 3])] {
            assert_eq!(VoiceSet::from_json(&bad), None);
        }
        let odd = serde_json::json!(vec![1e9; COUNT]);
        let v = VoiceSet::from_json(&odd).unwrap();
        for (s, v) in SPECS.iter().zip(v.0) {
            assert!(s.validate(f64::from(v)).is_ok(), "{}: {v}", s.key);
        }
    }

    #[test]
    fn with_everything_off_the_voice_comes_out_as_it_went_in() {
        for f in [100.0, 1000.0, 8000.0] {
            let d = change(&[], tone(f, 0.2, 2.0));
            assert!(d.abs() < 0.3, "{f}: {d}");
        }
    }

    #[test]
    fn one_ear_only_becomes_both() {
        let mut s = tone(500.0, 0.2, 1.0);
        s.iter_mut().skip(1).step_by(2).for_each(|x| *x = 0.0);
        let out = work(&with(&[]), s);
        assert!(out.as_chunks::<2>().0.iter().all(|[l, r]| l == r) && end(&out) > -40.0);
    }

    #[test]
    fn louder_and_quieter_by_what_the_knobs_say() {
        for (k, by) in [("mic.gain", 6.0), ("mic.output_gain", 6.0)] {
            let d = change(&[(k, by)], tone(1000.0, 0.1, 2.0));
            assert!((d - by as f32).abs() < 0.4, "{k}: {d}");
        }
    }

    #[test]
    fn never_louder_than_the_ceiling_and_never_a_broken_number() {
        let most = VoiceSet(std::array::from_fn(|i| match SPECS[i].kind {
            crate::schema::SpecKind::Float { max, .. } => max as f32,
            _ => 1.0,
        }));
        let top = gain(CEILING) + 0.001;
        for set in [most, with(&[("mic.gain", 30.0), ("mic.output_gain", 12.0)])] {
            for sound in [tone(200.0, 1.0, 2.0), hiss(1.0, 2.0), vec![f32::NAN; 96000], vec![f32::INFINITY; 96000]] {
                let mut s = sound;
                s.extend(tone(300.0, 1.0, 1.0));
                let out = work(&set, s);
                assert!(out.iter().all(|x| x.is_finite() && x.abs() <= top), "{:?}", out.iter().copied().fold(0.0, f32::max));
            }
        }
        // Broken sound once doesn't leave the voice dead afterwards.
        let mut s = vec![f32::NAN; 960];
        s.extend(tone(500.0, 0.2, 2.0));
        assert!(end(&work(&with(&[]), s)) > -20.0);
    }

    #[test]
    fn turned_up_slowly() {
        let (mut v, p) = (Voice::new(RATE), VoiceParams::new(&with(&[])));
        let mut s = tone(1000.0, 0.05, 1.0);
        v.run(&mut s, &p);
        p.set(&with(&[("mic.gain", 30.0)]));
        let mut s = tone(1000.0, 0.05, 0.12);
        v.run(&mut s, &p);
        let loudest = s.iter().copied().fold(0.0, f32::max);
        assert!(loudest < 0.05 * gain(3.6), "{loudest}");
    }

    #[test]
    fn the_gate_shuts_between_words_only() {
        let set = [("gate.on", 1.0), ("gate.threshold", -45.0), ("gate.ratio", 10.0), ("gate.release", 100.0)];
        assert!(change(&set, tone(300.0, 0.002, 3.0)) < -15.0);
        assert!(change(&set, tone(300.0, 0.1, 3.0)).abs() < 0.5);
    }

    #[test]
    fn the_eq_works_where_its_band_is() {
        let bell = |g: f64| [("eq.band4.on", 1.0), ("eq.band4.type", f64::from(BELL)), ("eq.band4.freq", 1000.0), ("eq.band4.gain", g), ("eq.band4.q", 1.0)];
        assert!((change(&bell(6.0), tone(1000.0, 0.1, 2.0)) - 6.0).abs() < 0.4);
        assert!((change(&bell(-6.0), tone(1000.0, 0.1, 2.0)) + 6.0).abs() < 0.4);
        assert!(change(&bell(-6.0), tone(8000.0, 0.1, 2.0)).abs() < 0.5);
        // "My P's and B's pop" in Simple: a low cut.
        let cut = [("eq.band1.on", 1.0), ("eq.band1.type", f64::from(LOW_CUT)), ("eq.band1.freq", 150.0), ("eq.band1.q", 0.7)];
        assert!(change(&cut, tone(40.0, 0.2, 2.0)) < -15.0);
        assert!(change(&cut, tone(1000.0, 0.2, 2.0)).abs() < 0.5);
        // Off, it does nothing, whatever it's set to.
        assert!(change(&[("eq.band4.on", 0.0), ("eq.band4.type", 4.0), ("eq.band4.gain", 12.0)], tone(1000.0, 0.1, 2.0)).abs() < 0.3);
    }

    #[test]
    fn steady_noise_goes_and_how_much_is_up_to_the_person() {
        let some = change(&[("suppressor.on", 1.0), ("suppressor.amount", 25.0)], hiss(0.02, 6.0));
        let all = change(&[("suppressor.on", 1.0), ("suppressor.amount", 100.0)], hiss(0.02, 6.0));
        assert!(some < -5.0 && all < some - 4.0, "{some} {all}");
        assert!(change(&[("suppressor.on", 1.0), ("suppressor.amount", 0.0)], hiss(0.02, 6.0)).abs() < 1.0);
    }

    #[test]
    fn the_compressor_brings_loud_and_quiet_together() {
        let set = [("compressor.on", 1.0), ("compressor.threshold", -30.0), ("compressor.ratio", 4.0)];
        let (loud, quiet) = (change(&set, tone(500.0, 0.5, 2.0)), change(&set, tone(500.0, 0.01, 2.0)));
        assert!(loud < quiet - 8.0, "{loud} {quiet}");
    }

    #[test]
    fn sharp_s_sounds_get_softer_and_the_rest_stays() {
        let set = [("deesser.on", 1.0), ("deesser.amount", 100.0)];
        assert!(change(&set, tone(7500.0, 0.2, 2.0)) < -3.0);
        assert!(change(&set, tone(300.0, 0.2, 2.0)).abs() < 0.5);
    }

    #[test]
    fn fuller_lows_and_sparkle_add_where_they_should() {
        assert!(change(&[("bass.on", 1.0), ("bass.amount", 8.0)], tone(80.0, 0.05, 3.0)) > 2.0);
        assert!(change(&[("bass.on", 1.0), ("bass.amount", 8.0)], tone(4000.0, 0.05, 3.0)).abs() < 1.0);
        assert!(change(&[("subwoofer.on", 1.0), ("subwoofer.amount", 100.0)], tone(50.0, 0.05, 3.0)) > 1.0);
        let shine = [("exciter.on", 1.0), ("exciter.amount", 100.0)];
        let s = tone(5000.0, 0.1, 2.0);
        let out = work(&with(&shine), s.clone());
        assert!(out.iter().zip(&s).any(|(a, b)| (a - b).abs() > 0.001));
    }

    #[test]
    fn another_sample_rate_goes_on_from_where_it_was() {
        let (mut v, p) = (Voice::new(RATE), VoiceParams::new(&with(&[("mic.gain", 12.0)])));
        let mut s = tone(500.0, 0.05, 2.0);
        v.run(&mut s, &p);
        v.set_rate(16000.0);
        assert_eq!(v.rate(), 16000.0);
        let mut s = vec![0.0f32; 32000];
        for (i, f) in s.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            *f = [0.05 * (TAU * 500.0 * i as f32 / 16000.0).sin(); 2];
        }
        v.run(&mut s, &p);
        let t = &s[16000..];
        let d = db((t.iter().map(|x| x * x).sum::<f32>() / t.len() as f32).sqrt());
        assert!((d - (-26.0 - 3.0 + 12.0)).abs() < 0.6, "{d}");
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The sound work behind a channel's extras: a six-band EQ, a noise gate,
//! dipping while someone talks (ducking), and a limiter for the Stream mix.
//! Plain maths on stereo samples, with no PipeWire and no files, so all of
//! it is tested here. src/fx_engine.rs feeds it real sound.
//!
//! It runs on PipeWire's sound thread: nothing here allocates, locks or
//! waits. Settings come in through [`Params`], a handful of atomics.
//!
//! Hearing safety: whatever makes sound louder (a boost, the end of a cut,
//! the end of a dip that was turned off) goes up 3 dB every 120 ms, the same
//! steps as the headphone volume's (src/hub.rs). Quieter is quick. What the
//! gate and ducking let back up only ever returns to the channel's own level.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Instant;

pub const BANDS: usize = 6;
/// Where each band works: a low shelf, four bells and a high shelf.
pub const FREQS: [f32; BANDS] = [80.0, 250.0, 800.0, 2500.0, 6000.0, 12000.0];
pub const EQ_MIN: f32 = -12.0;
/// No more than this, so a channel's EQ stays under the level where the
/// headphone EQ gives its hearing note.
pub const EQ_MAX: f32 = 6.0;

/// Settings that ease up do so this fast (dB a second), and down this fast.
pub const UP_DB_S: f32 = 3.0 / 0.12;
pub const DOWN_DB_S: f32 = 300.0;
/// Settings are looked at every this many frames.
const STEP: usize = 32;
/// The limiter looks this far ahead.
const LOOK_S: f32 = 0.003;
/// Enough for `LOOK_S` at 192 kHz.
const LOOK_MAX: usize = 600;

pub fn db(g: f32) -> f32 {
    20.0 * g.max(1e-9).log10()
}
pub fn gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// One number both threads can use.
#[derive(Default)]
pub struct Num(AtomicU32);

impl Num {
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed);
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
}

/// What a lane should do, written by the helper's main thread and read by
/// the sound thread.
#[derive(Default)]
pub struct Params {
    /// Surround for two ears, not a plain mixdown (src/surround.rs).
    pub surround: AtomicBool,
    /// Take background noise out (src/clean.rs).
    pub clean: AtomicBool,
    pub bands: [Num; BANDS],
    pub gate_on: AtomicBool,
    /// Quieter than this (dB) is silenced.
    pub gate_at: Num,
    pub duck_on: AtomicBool,
    /// How far it dips while someone talks (dB, above 0).
    pub duck_by: Num,
    /// The whole of it quieter by this much (dB, 0 or below), to make up
    /// for an EQ that would sound louder.
    pub trim: Num,
    pub limit_on: AtomicBool,
    /// Nothing gets louder than this (dB, below 0).
    pub limit_at: Num,
}

/// Whether someone is talking: told by the mic's side, heard by the lanes.
///
/// A mic can stop giving any sound at all (unplugged, asleep, its program
/// gone), and then nothing is left to say that the talking has ended. So
/// every piece of mic sound counts up, and a lane that sees the count stand
/// still takes it as quiet.
#[derive(Default)]
pub struct Talking {
    on: AtomicBool,
    count: AtomicU32,
    /// A lane gave up waiting: what the mic's side remembers is old.
    lost: AtomicBool,
}

impl Talking {
    /// The mic's side, for each piece of its sound.
    pub fn tell(&self, talk: &mut Talk, samples: &[f32], rate: f32) {
        if samples.is_empty() {
            return; // no sound isn't a sign of life
        }
        if self.lost.swap(false, Relaxed) {
            *talk = Talk::default();
        }
        self.on.store(talk.hear(samples, rate), Relaxed);
        self.count.fetch_add(1, Relaxed);
    }
    /// Nobody's listening to a mic any more.
    pub fn hush(&self) {
        self.on.store(false, Relaxed);
    }
}

/// A lane's side of [`Talking`].
#[derive(Default)]
pub struct Hears {
    count: u32,
    still_for: f32,
    last: Option<Instant>,
}

impl Hears {
    /// Whether someone is talking, `secs` of sound after the last time. (Or
    /// longer by the clock: a channel with nothing playing isn't asked.)
    pub fn talking(&mut self, t: &Talking, secs: f32, now: Instant) -> bool {
        let secs = self.last.replace(now).map_or(secs, |l| secs.max(now.saturating_duration_since(l).as_secs_f32()));
        let count = t.count.load(Relaxed);
        if count != self.count {
            (self.count, self.still_for) = (count, 0.0);
        } else {
            // (Held at the limit, so it can't run away.)
            self.still_for = (self.still_for + secs).min(TALK_HOLD_S * 2.0);
            if self.still_for > TALK_HOLD_S {
                t.lost.store(true, Relaxed);
                return false;
            }
        }
        t.on.load(Relaxed)
    }
}

/// Hears whether the mic has a voice on it. Off again only after a short
/// quiet, so music doesn't jump up between words.
pub struct Talk {
    level: f32,
    /// The room's own noise (dB): the quietest it has been lately.
    floor: f32,
    quiet_for: f32,
    on: bool,
}

/// Louder than this counts as talking (dB), and quieter than the second as
/// quiet.
pub const TALK_AT: f32 = -40.0;
const QUIET_AT: f32 = -46.0;
/// A voice is this much louder than the room (dB), and the room's noise is
/// taken to be this much louder every second until something quieter comes.
const OVER_ROOM: f32 = 10.0;
const ROOM_UP: f32 = 3.0;
const TALK_HOLD_S: f32 = 0.7;

impl Default for Talk {
    fn default() -> Self {
        Talk { level: 0.0, floor: -90.0, quiet_for: TALK_HOLD_S, on: false }
    }
}

impl Talk {
    /// Mono samples; gives whether someone is talking now.
    pub fn hear(&mut self, samples: &[f32], rate: f32) -> bool {
        // The loudness over about 30 ms, so a click isn't a voice.
        let a = 1.0 - (-1.0 / (0.03 * rate)).exp();
        for s in samples {
            let s = if s.is_finite() { *s } else { 0.0 };
            self.level += a * (s * s - self.level);
        }
        let level = db(self.level.max(0.0).sqrt());
        let secs = samples.len() as f32 / rate;
        // Follow the room, so a fan or a hiss never counts as talking for
        // good.
        self.floor = (self.floor + ROOM_UP * secs).min(level).max(-90.0);
        let at = TALK_AT.max(self.floor + OVER_ROOM);
        if level > at {
            self.on = true;
            self.quiet_for = 0.0;
        } else {
            // Just under it counts slower: that may be a soft word.
            self.quiet_for += if level < at + QUIET_AT - TALK_AT { secs } else { secs / 3.0 };
            if self.quiet_for > TALK_HOLD_S {
                self.on = false;
            }
        }
        self.on
    }
}

/// A two-pole filter for both ears, from the well-known audio EQ formulas.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z: [[f32; 2]; 2],
}

impl Biquad {
    fn set(&mut self, band: usize, gain_db: f32, rate: f32) {
        // Kept clear of the top of what this sample rate can hold.
        let f = FREQS[band].min(rate * 0.45);
        let a = 10f32.powf(gain_db / 40.0);
        let w = std::f32::consts::TAU * f / rate;
        let (sin, cos) = w.sin_cos();
        let (b0, b1, b2, a0, a1, a2);
        if band == 0 || band == BANDS - 1 {
            // Shelves, with the gentlest slope that has no bump.
            let alpha = sin / 2.0 * std::f32::consts::SQRT_2;
            let k = 2.0 * a.sqrt() * alpha;
            let s = if band == 0 { 1.0 } else { -1.0 };
            b0 = a * ((a + 1.0) - s * (a - 1.0) * cos + k);
            b1 = s * 2.0 * a * ((a - 1.0) - s * (a + 1.0) * cos);
            b2 = a * ((a + 1.0) - s * (a - 1.0) * cos - k);
            a0 = (a + 1.0) + s * (a - 1.0) * cos + k;
            a1 = s * -2.0 * ((a - 1.0) + s * (a + 1.0) * cos);
            a2 = (a + 1.0) + s * (a - 1.0) * cos - k;
        } else {
            let alpha = sin / (2.0 * 0.9);
            b0 = 1.0 + alpha * a;
            b1 = -2.0 * cos;
            b2 = 1.0 - alpha * a;
            a0 = 1.0 + alpha / a;
            a1 = -2.0 * cos;
            a2 = 1.0 - alpha / a;
        }
        (self.b0, self.b1, self.b2, self.a1, self.a2) = (b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0);
    }
    /// What it does to the power of a tone.
    fn power_at(&self, f: f32, rate: f32) -> f32 {
        let (s1, c1) = (std::f32::consts::TAU * f / rate).sin_cos();
        let (s2, c2) = (2.0 * std::f32::consts::TAU * f / rate).sin_cos();
        let size = |a: f32, b: f32, c: f32| (a + b * c1 + c * c2).powi(2) + (b * s1 + c * s2).powi(2);
        size(self.b0, self.b1, self.b2) / size(1.0, self.a1, self.a2)
    }
    fn run(&mut self, ear: usize, x: f32) -> f32 {
        let z = &mut self.z[ear];
        let y = self.b0 * x + z[0];
        z[0] = self.b1 * x - self.a1 * y + z[1];
        z[1] = self.b2 * x - self.a2 * y;
        // Numbers too small to hear make some processors very slow.
        for v in z {
            if v.abs() < 1e-18 {
                *v = 0.0;
            }
        }
        y
    }
}

/// How much louder music or talk sounds with this EQ (dB, below 0 when it's
/// quieter): the same share of sound in every octave, weighed the way
/// broadcasters measure loudness (less for the lowest bass, a little more
/// from about 1.5 kHz up).
pub fn louder_by(eq: &[f32; BANDS]) -> f32 {
    const RATE: f32 = 48_000.0;
    let filters: Vec<Biquad> = (0..BANDS)
        .map(|b| {
            let mut q = Biquad::default();
            q.set(b, eq[b], RATE);
            q
        })
        .collect();
    let (mut with, mut without) = (0.0f32, 0.0f32);
    // Tenths of an octave from 30 Hz to about 16 kHz.
    for i in 0..=91 {
        let f = 30.0 * 2f32.powf(i as f32 / 10.0);
        let bass = f * f / (f * f + 38.0 * 38.0);
        let high = f * f / (f * f + 1500.0 * 1500.0);
        let weight = bass * bass * (1.0 + 1.5 * high * high);
        without += weight;
        with += weight * filters.iter().map(|q| q.power_at(f, RATE)).product::<f32>();
    }
    10.0 * (with / without).log10()
}

/// Nothing leaves louder than the limit. It looks a few milliseconds ahead,
/// so it turns down smoothly before a loud sound instead of cutting into it.
pub struct Limiter {
    look: usize,
    at: usize,
    delay: [[f32; 2]; LOOK_MAX],
    /// The gain each waiting frame needs, and the lowest of them.
    need: [f32; LOOK_MAX],
    held: f32,
    smooth: [f32; LOOK_MAX],
    sum: f64,
}

impl Limiter {
    pub fn new(rate: f32) -> Self {
        let look = ((LOOK_S * rate) as usize).clamp(1, LOOK_MAX);
        Limiter { look, at: 0, delay: [[0.0; 2]; LOOK_MAX], need: [1.0; LOOK_MAX], held: 1.0, smooth: [1.0; LOOK_MAX], sum: look as f64 }
    }
    pub fn run(&mut self, x: [f32; 2], ceiling: f32, back: f32) -> [f32; 2] {
        let peak = x[0].abs().max(x[1].abs());
        let i = self.at;
        self.need[i] = if peak > ceiling { ceiling / peak } else { 1.0 };
        let lowest = self.need[..self.look].iter().fold(1.0f32, |a, b| a.min(*b));
        // Down at once, back up slowly, never above what's needed.
        self.held = lowest.min(self.held + (1.0 - self.held) * back);
        // The average over the look-ahead makes the way down smooth, and
        // every value in it is already low enough for the frame going out.
        self.sum += f64::from(self.held) - f64::from(self.smooth[i]);
        self.smooth[i] = self.held;
        self.delay[i] = x;
        self.at = (i + 1) % self.look;
        if self.at == 0 {
            // Added up afresh now and then, so rounding can't pile up.
            self.sum = self.smooth[..self.look].iter().map(|v| f64::from(*v)).sum();
        }
        let g = (self.sum / self.look as f64) as f32;
        let out = self.delay[self.at];
        // (The clamp is for the last bit of rounding.)
        [(out[0] * g).clamp(-ceiling, ceiling), (out[1] * g).clamp(-ceiling, ceiling)]
    }
}

/// One channel's (or the Stream mix's) sound work.
pub struct Lane {
    rate: f32,
    filters: [Biquad; BANDS],
    bands: [f32; BANDS],
    /// How loud it is (for the gate), whether the gate is open, how long
    /// it's been quiet, and the gate's gain (dB).
    heard: f32,
    open: bool,
    quiet_for: f32,
    gate: f32,
    /// How far it's dipped (dB, 0 or below).
    duck: f32,
    was_ducking: bool,
    trim: f32,
    total: f32,
    limiter: Limiter,
    limiting: bool,
    ceiling: f32,
}

/// As good as silent.
const SHUT: f32 = -80.0;
const GATE_HOLD_S: f32 = 0.25;

/// Move `now` towards `to`, at most `up` or `down` further.
pub fn ease(now: f32, to: f32, up: f32, down: f32) -> f32 {
    if to > now { (now + up).min(to) } else { (now - down).max(to) }
}

impl Lane {
    /// The same work at another sample rate: how far it had turned things
    /// down stays, so nothing jumps up.
    pub fn at_rate(&self, rate: f32) -> Self {
        let mut l = Lane::new(rate);
        (l.bands, l.gate, l.duck, l.open, l.heard) = (self.bands, self.gate, self.duck, self.open, self.heard);
        (l.quiet_for, l.was_ducking, l.total) = (self.quiet_for, self.was_ducking, self.total);
        (l.limiting, l.ceiling) = (self.limiting, self.ceiling);
        l.trim = self.trim;
        for b in 0..BANDS {
            l.filters[b].set(b, l.bands[b], l.rate);
        }
        l
    }

    pub fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() { rate.clamp(8000.0, 192_000.0) } else { 48000.0 };
        let mut l = Lane {
            rate,
            filters: Default::default(),
            bands: [0.0; BANDS],
            heard: 0.0,
            open: true,
            quiet_for: 0.0,
            gate: 0.0,
            duck: 0.0,
            was_ducking: false,
            trim: 0.0,
            total: 1.0,
            limiter: Limiter::new(rate),
            limiting: false,
            ceiling: 1.0,
        };
        for b in 0..BANDS {
            l.filters[b].set(b, 0.0, rate);
        }
        l
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// Work on stereo frames in place (left and right taking turns).
    pub fn run(&mut self, sound: &mut [f32], p: &Params, talking: bool) {
        for block in sound.chunks_mut(STEP * 2) {
            let secs = (block.len() / 2) as f32 / self.rate;
            let (up, down) = (UP_DB_S * secs, DOWN_DB_S * secs);
            for b in 0..BANDS {
                let to = p.bands[b].get();
                let to = if to.is_finite() { to.clamp(EQ_MIN, EQ_MAX) } else { 0.0 };
                if to != self.bands[b] {
                    self.bands[b] = ease(self.bands[b], to, up, down);
                    self.filters[b].set(b, self.bands[b], self.rate);
                }
            }
            for x in block.iter_mut() {
                if !x.is_finite() {
                    *x = 0.0;
                }
            }
            self.gate_step(block, p, secs, up);
            self.duck_step(p, talking, secs, up);
            let trim = p.trim.get();
            self.trim = ease(self.trim, if trim.is_finite() { trim.clamp(EQ_MIN, 0.0) } else { 0.0 }, up, down);
            let to = if self.gate <= SHUT + 0.1 { 0.0 } else { gain(self.gate + self.duck + self.trim) };
            let limit = p.limit_on.load(Relaxed);
            if limit || self.limiting {
                let at = p.limit_at.get();
                let want = if limit && at.is_finite() { at.clamp(-40.0, 0.0) } else { 0.0 };
                // A higher limit lets more through: up in steps too.
                self.ceiling = gain(ease(db(self.ceiling), want, up, down));
                // It stays in once it's been on (only full scale is then the
                // limit): taking its few milliseconds out would click.
                self.limiting = true;
            }
            let n = (block.len() / 2).max(1) as f32;
            let step = (to - self.total) / n;
            let back = 1.0 - (-1.0 / (0.25 * self.rate)).exp();
            for f in block.chunks_exact_mut(2) {
                self.total += step;
                for (ear, x) in f.iter_mut().enumerate() {
                    let mut y = *x;
                    for (b, q) in self.filters.iter_mut().enumerate() {
                        if self.bands[b] != 0.0 {
                            y = q.run(ear, y);
                        }
                    }
                    *x = y * self.total;
                }
                if self.limiting {
                    let out = self.limiter.run([f[0], f[1]], self.ceiling, back);
                    f.copy_from_slice(&out);
                }
            }
            self.total = to;
        }
    }

    fn gate_step(&mut self, block: &[f32], p: &Params, secs: f32, up: f32) {
        if !p.gate_on.load(Relaxed) {
            // Turned off while shut: back up gently.
            self.gate = ease(self.gate, 0.0, up * if self.gate < -40.0 { 8.0 } else { 1.0 }, 0.0);
            self.open = true;
            return;
        }
        let peak = block.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        self.heard = peak.max(self.heard * (-secs / 0.05).exp());
        let (heard, at) = (db(self.heard), p.gate_at.get());
        if heard > at {
            self.open = true;
            self.quiet_for = 0.0;
        } else if heard < at - 6.0 {
            self.quiet_for += secs;
            if self.quiet_for > GATE_HOLD_S {
                self.open = false;
            }
        }
        // Open within 5 ms (it's the sound's own level), shut over 200 ms.
        let (o, s) = (80.0 * secs / 0.005, 80.0 * secs / 0.2);
        self.gate = if self.open { ease(self.gate, 0.0, o, 0.0) } else { ease(self.gate, SHUT, 0.0, s) };
    }

    fn duck_step(&mut self, p: &Params, talking: bool, secs: f32, up: f32) {
        let on = p.duck_on.load(Relaxed);
        let by = p.duck_by.get();
        let to = if on && talking && by.is_finite() { -by.clamp(0.0, 40.0) } else { 0.0 };
        self.was_ducking = to < 0.0;
        self.duck = ease(self.duck, to, up, 100.0 * secs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48000.0;

    fn tone(f: f32, amp: f32, secs: f32) -> Vec<f32> {
        (0..(RATE * secs) as usize).flat_map(|i| [amp * (std::f32::consts::TAU * f * i as f32 / RATE).sin(); 2]).collect()
    }
    /// The loudest it gets in the last part of a sound, in dB.
    fn end_level(s: &[f32]) -> f32 {
        db(s[s.len() * 3 / 4..].iter().fold(0.0f32, |a, x| a.max(x.abs())))
    }
    /// The biggest rise between one 10 ms and the 120 ms after it.
    fn worst_rise(s: &[f32]) -> f32 {
        let l: Vec<f32> = s.chunks(960).map(|c| db(c.iter().fold(0.0f32, |a, x| a.max(x.abs())))).collect();
        l.windows(13).map(|w| w[12] - w[0]).fold(f32::MIN, f32::max)
    }

    #[test]
    fn with_everything_off_sound_goes_through_untouched() {
        let mut l = Lane::new(RATE);
        let mut s = tone(440.0, 0.9, 0.2);
        let before = s.clone();
        l.run(&mut s, &Params::default(), true);
        assert_eq!(s, before);
    }

    /// Sound with the same share in every octave, a bit like music.
    fn pink(secs: f32) -> Vec<f32> {
        let mut seed = 1u32;
        let mut held = [0.0f32; 14];
        (0..(RATE * secs) as usize)
            .flat_map(|i| {
                let k = (i as u32 + 1).trailing_zeros().min(13) as usize;
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                held[k] = seed as f32 / u32::MAX as f32 - 0.5;
                [held.iter().sum::<f32>() * 0.1; 2]
            })
            .collect()
    }

    #[test]
    fn a_picked_sound_is_never_louder_than_none() {
        assert!(louder_by(&[0.0; BANDS]).abs() < 0.001);
        assert!(louder_by(&[6.0; BANDS]) > 5.0 && louder_by(&[-6.0; BANDS]) < -5.0);
        // Weighed as an ear does, roughly: without the lowest bass and with
        // a little more of the top.
        let heard = |s: &[f32]| {
            let (mut low, mut low2, mut mid, mut sum) = (0.0f32, 0.0f32, 0.0f32, 0.0f64);
            let a = |f: f32| 1.0 - (-std::f32::consts::TAU * f / RATE).exp();
            for x in s.iter().step_by(2) {
                low += a(38.0) * (x - low);
                let x = x - low;
                low2 += a(38.0) * (x - low2);
                let x = x - low2;
                mid += a(1500.0) * (x - mid);
                let y = x + 0.58 * (x - mid);
                sum += f64::from(y * y);
            }
            10.0 * (sum / (s.len() / 2) as f64).log10() as f32
        };
        for (name, full) in &crate::fx::SOUNDS[1..] {
            for strength in [0.3, 0.6, 1.0] {
                let fx = crate::fx::Fx { hear: crate::fx::Hear { sound: (*name).into(), strength, on: true }, ..Default::default() };
                let set = fx.lanes().remove(crate::fx::HEAR).expect("a lane");
                assert!(set.trim <= 0.0 && set.eq.iter().zip(full).all(|(a, b)| (a - b * strength).abs() < 0.001));
                let p = Params::default();
                for (b, g) in p.bands.iter().zip(set.eq) {
                    b.set(g);
                }
                p.trim.set(set.trim);
                let mut s = pink(4.0);
                let before = heard(&s[s.len() / 2..]);
                Lane::new(RATE).run(&mut s, &p, false);
                let after = heard(&s[s.len() / 2..]);
                assert!(after - before < 0.5, "{name} at {strength}: {:.1} dB louder", after - before);
            }
        }
    }

    #[test]
    fn a_trim_only_ever_turns_down_and_comes_back_in_steps() {
        let p = Params::default();
        let mut l = Lane::new(RATE);
        p.trim.set(-6.0);
        let mut s = tone(440.0, 0.25, 1.0);
        l.run(&mut s, &p, false);
        assert!((end_level(&s) - db(0.25) + 6.0).abs() < 0.2);
        p.trim.set(9.0);
        let mut s = tone(440.0, 0.25, 1.0);
        l.run(&mut s, &p, false);
        assert!((end_level(&s) - db(0.25)).abs() < 0.1 && worst_rise(&s) < 3.6, "{}", worst_rise(&s));
    }

    #[test]
    fn each_band_moves_its_own_part_by_what_it_says() {
        for (b, f) in FREQS.iter().enumerate() {
            for g in [-12.0, 6.0] {
                let p = Params::default();
                p.bands[b].set(g);
                let mut l = Lane::new(RATE);
                // A shelf reaches its full amount past its corner.
                let f = match b {
                    0 => 25.0,
                    5 => 20000.0,
                    _ => *f,
                };
                let mut s = tone(f, 0.25, 2.0);
                l.run(&mut s, &p, false);
                let got = end_level(&s) - db(0.25);
                assert!((got - g).abs() < 0.8, "band {b} at {f} Hz: wanted {g}, got {got}");
                // And leaves the other end alone.
                let far = if b < 3 { 18000.0 } else { 40.0 };
                let mut l = Lane::new(RATE);
                let mut s = tone(far, 0.25, 2.0);
                l.run(&mut s, &p, false);
                assert!((end_level(&s) - db(0.25)).abs() < 1.0, "band {b} at {far} Hz");
            }
        }
        // Out of range or no number at all: never more than the limits.
        let p = Params::default();
        p.bands[2].set(60.0);
        p.bands[3].set(f32::NAN);
        let mut l = Lane::new(RATE);
        let mut s = tone(800.0, 0.1, 2.0);
        l.run(&mut s, &p, false);
        assert!(end_level(&s) - db(0.1) < 6.5);
    }

    #[test]
    fn louder_always_comes_in_small_steps() {
        // A boost, a cut taken away, a dip and a gate turned off, and a
        // limit lifted.
        let run = |l: &mut Lane, p: &Params, talking| {
            let mut s = tone(800.0, 0.2, 1.5);
            l.run(&mut s, p, talking);
            s
        };
        let p = Params::default();
        let mut l = Lane::new(RATE);
        p.bands[2].set(6.0);
        assert!(worst_rise(&run(&mut l, &p, false)) < 3.6);
        p.bands[2].set(-12.0);
        run(&mut l, &p, false);
        p.bands[2].set(0.0);
        let s = run(&mut l, &p, false);
        assert!(worst_rise(&s) < 3.6 && (end_level(&s) - db(0.2)).abs() < 0.1);
        p.duck_on.store(true, Relaxed);
        p.duck_by.set(24.0);
        assert!((end_level(&run(&mut l, &p, true)) - db(0.2) + 24.0).abs() < 0.3);
        let s = run(&mut l, &p, false);
        assert!(worst_rise(&s) < 3.6 && (end_level(&s) - db(0.2)).abs() < 0.1, "back to where it was");
        p.limit_on.store(true, Relaxed);
        p.limit_at.set(-30.0);
        run(&mut l, &p, false);
        p.limit_on.store(false, Relaxed);
        let s = run(&mut l, &p, false);
        assert!(worst_rise(&s) < 3.6 && (end_level(&s) - db(0.2)).abs() < 0.1, "{}", worst_rise(&s));
    }

    #[test]
    fn the_gate_lets_a_voice_through_and_silences_the_rest() {
        let p = Params::default();
        p.gate_on.store(true, Relaxed);
        p.gate_at.set(-45.0);
        let mut l = Lane::new(RATE);
        let mut hum = tone(120.0, gain(-55.0), 1.5);
        l.run(&mut hum, &p, false);
        assert!(end_level(&hum) < -100.0, "{}", end_level(&hum));
        // A voice opens it at once.
        let mut voice = tone(300.0, 0.2, 1.0);
        l.run(&mut voice, &p, false);
        assert!(voice[960..1920].iter().fold(0.0f32, |a, x| a.max(x.abs())) > 0.19, "open within 10 ms");
        // Short gaps between words stay open; a long one shuts.
        let mut gap = tone(120.0, gain(-55.0), 0.2);
        l.run(&mut gap, &p, false);
        assert!(end_level(&gap) > -56.0);
        let mut quiet = tone(120.0, gain(-55.0), 1.0);
        l.run(&mut quiet, &p, false);
        assert!(end_level(&quiet) < -100.0);
    }

    #[test]
    fn a_mic_that_stopped_counts_as_quiet_also_after_a_silent_channel() {
        let (t, mut h, mut talk) = (Talking::default(), Hears::default(), Talk::default());
        let now = Instant::now();
        let after = |s: f32| now + std::time::Duration::from_secs_f32(s);
        let voice: Vec<f32> = tone(300.0, 0.3, 0.2).iter().step_by(2).copied().collect();
        t.tell(&mut talk, &voice, RATE);
        assert!(h.talking(&t, 0.02, now) && h.talking(&t, 0.02, after(0.5)));
        // The channel was silent for a while, and so was the mic.
        assert!(!h.talking(&t, 0.02, after(30.0)));
        // The mic wakes up quiet: what it last heard doesn't count again.
        t.tell(&mut talk, &[0.0; 480], RATE);
        assert!(!h.talking(&t, 0.02, after(30.1)));
        t.tell(&mut talk, &voice, RATE);
        assert!(h.talking(&t, 0.02, after(30.2)), "and a voice is heard again");
    }

    #[test]
    fn talking_is_heard_and_holds_between_words() {
        let mono = |f: f32, a: f32, secs: f32| -> Vec<f32> { tone(f, a, secs).into_iter().step_by(2).collect() };
        let mut t = Talk::default();
        assert!(!t.hear(&mono(200.0, gain(-60.0), 1.0), RATE), "a quiet room");
        let mut click = vec![0.0; 4800];
        click[100] = 1.0;
        click[101] = -1.0;
        assert!(!t.hear(&click[..200], RATE) || !t.hear(&vec![0.0; 48000], RATE), "a click doesn't last");
        assert!(t.hear(&mono(200.0, 0.1, 0.2), RATE));
        assert!(t.hear(&vec![0.0; 19200], RATE), "still talking after 0.4 s of quiet");
        assert!(!t.hear(&vec![0.0; 48000], RATE));
        assert!(!t.hear(&[f32::NAN, f32::INFINITY], RATE));
    }

    #[test]
    fn a_noisy_room_never_counts_as_talking_for_good() {
        let mono = |a: f32, secs: f32| -> Vec<f32> { tone(200.0, a, secs).into_iter().step_by(2).collect() };
        for room in [-43.0, -38.0, -30.0] {
            let mut t = Talk::default();
            t.hear(&mono(gain(room + 3.0), 20.0), RATE); // (a tone's level is 3 dB under its peak)
            assert!(!t.hear(&mono(gain(room + 3.0), 0.1), RATE), "{room}");
            for _ in 0..3 {
                assert!(t.hear(&mono(gain(room + 20.0), 0.4), RATE), "a voice over it: {room}");
                assert!(!t.hear(&mono(gain(room + 3.0), 2.5), RATE), "and its end: {room}");
            }
        }
        // Long talk with short breaks holds all the way.
        let mut t = Talk::default();
        for i in 0..60 {
            assert!(t.hear(&mono(gain(-20.0), 0.8), RATE) && t.hear(&mono(gain(-60.0), 0.2), RATE), "{i}");
        }
        // No sound at all isn't a sign of life.
        let (t, mut h, mut talk) = (Talking::default(), Hears::default(), Talk::default());
        t.tell(&mut talk, &mono(0.3, 0.2), RATE);
        let now = Instant::now();
        assert!(h.talking(&t, 0.02, now));
        t.tell(&mut talk, &[], RATE);
        assert!(!h.talking(&t, 1.0, now));
    }

    #[test]
    fn another_sample_rate_never_lets_go_of_a_dip() {
        let p = Params::default();
        p.duck_on.store(true, Relaxed);
        p.duck_by.set(20.0);
        p.bands[0].set(-12.0);
        let mut l = Lane::new(RATE);
        let mut s = tone(1000.0, 0.5, 1.0);
        l.run(&mut s, &p, true);
        let before = end_level(&s);
        let mut l = l.at_rate(44100.0);
        assert_eq!((l.rate(), l.bands[0]), (44100.0, -12.0));
        let mut s = tone(1000.0, 0.5, 0.1);
        l.run(&mut s, &p, true);
        assert!(s.iter().all(|x| db(x.abs()) < before + 1.0));
    }

    #[test]
    fn the_limiter_never_lets_a_loud_sound_past() {
        let p = Params::default();
        p.limit_on.store(true, Relaxed);
        p.limit_at.set(-6.0);
        let ceiling = gain(-6.0) + 1e-6;
        let mut l = Lane::new(RATE);
        // Quiet sound is only a little late, not changed.
        let quiet = tone(440.0, 0.2, 1.0);
        let mut s = quiet.clone();
        l.run(&mut s, &p, false);
        let late = 2 * ((LOOK_S * RATE) as usize - 1);
        assert!(s[48000..].iter().zip(&quiet[48000 - late..]).all(|(a, b)| (a - b).abs() < 1e-5));
        // Sudden, very loud, odd-shaped sound.
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 8388608.0 - 1.0
        };
        let mut loud: Vec<f32> = (0..96000).map(|i| noise() * if (i / 5000) % 3 == 0 { 20.0 } else { 0.1 }).collect();
        loud[777] = f32::INFINITY;
        loud[778] = f32::NAN;
        l.run(&mut loud, &p, false);
        assert!(loud.iter().all(|x| x.is_finite() && x.abs() <= ceiling));
        // And it comes back to normal afterwards.
        let mut s = tone(440.0, 0.2, 3.0);
        l.run(&mut s, &p, false);
        assert!((end_level(&s) - db(0.2)).abs() < 0.2);
    }

    #[test]
    fn it_works_at_every_rate_and_block_size() {
        for rate in [44100.0, 48000.0, 96000.0, 192000.0, f32::NAN, 0.0] {
            let p = Params::default();
            for (i, b) in p.bands.iter().enumerate() {
                b.set(if i % 2 == 0 { 6.0 } else { -12.0 });
            }
            p.gate_on.store(true, Relaxed);
            p.gate_at.set(-50.0);
            p.duck_on.store(true, Relaxed);
            p.duck_by.set(12.0);
            p.limit_on.store(true, Relaxed);
            p.limit_at.set(-3.0);
            let mut l = Lane::new(rate);
            for (i, n) in [1usize, 7, 32, 33, 64, 1000, 8192, 0].into_iter().cycle().take(200).enumerate() {
                let mut s: Vec<f32> = (0..n * 2).map(|k| (((k * 31 + i * 17) % 200) as f32 / 100.0 - 1.0) * 1.5).collect();
                l.run(&mut s, &p, i % 40 < 20);
                // (The limit itself takes a moment to come down.)
                assert!(s.iter().all(|x| x.is_finite() && (i < 20 || x.abs() <= gain(-3.0) + 1e-6)), "{rate} {i}");
            }
        }
    }
}

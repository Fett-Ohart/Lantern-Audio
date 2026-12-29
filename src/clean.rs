// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! "Remove background noise" on a channel: feeds its sound to nnnoiseless
//! (crates/nnnoiseless, a small trained model that tells a voice from a fan,
//! a room or a keyboard, with a step of ours in it for even hiss) and blends
//! the result in and out.
//!
//! The model hears 10 ms at a time at 48 kHz and answers 10 ms later, so a
//! channel using it plays about 20 ms late. That delay is put in once, with
//! a short blend, and then stays until the helper lets go of the channel:
//! putting it in and out again would be heard.
//!
//! It runs on PipeWire's sound thread, like src/dsp.rs: nothing here
//! allocates, locks or waits once it's made. It only ever takes sound away;
//! when it's turned off the noise comes back in the usual small steps.

use crate::dsp::{ease, gain};
use nnnoiseless::DenoiseState;

const FRAME: usize = DenoiseState::FRAME_SIZE;
/// The sample rate can be this many times 48 kHz.
const MOST: usize = 4;
/// Taps of the filter for each of those times (one less in all).
const TAPS: usize = 32;
/// Enough for the longest delay, and a power of two.
const DELAY: usize = 8192;
/// The untouched sound counts as gone this far down (dB).
const GONE: f32 = -40.0;
/// How long the model listens before it's heard, in its own frames.
const WARM: u32 = 10;

/// One ear's sound on its way to the model and back.
struct Ear {
    model: Box<DenoiseState<'static>>,
    into: [f32; FRAME],
    out: [f32; FRAME],
    /// The last samples at the sound system's rate, and those coming back.
    down: [f32; TAPS * MOST],
    up: [f32; TAPS],
}

pub struct Cleaner {
    ears: [Ear; 2],
    /// The sound as it came, to play while the model isn't wanted.
    dry: Vec<[f32; 2]>,
    at: usize,
    rate: f32,
    /// How many times 48 kHz (or nearly) the rate is.
    times: usize,
    filter: [f32; TAPS * MOST],
    taps: usize,
    /// Where in a model frame, and between two of its samples, this is.
    pos: usize,
    phase: usize,
    /// Asked for at least once: the delay goes in, and stays.
    used: bool,
    /// From the sound straight (0) to the delayed one (1).
    late: f32,
    /// How much of the untouched sound is heard (dB), once it's delayed.
    keep: f32,
    /// Model frames since it began to listen.
    heard: u32,
    listening: bool,
}

impl Default for Cleaner {
    fn default() -> Self {
        let ear = || Ear { model: DenoiseState::new(), into: [0.0; FRAME], out: [0.0; FRAME], down: [0.0; TAPS * MOST], up: [0.0; TAPS] };
        let mut c = Cleaner {
            ears: [ear(), ear()],
            dry: vec![[0.0; 2]; DELAY],
            at: 0,
            rate: 0.0,
            times: 1,
            filter: [0.0; TAPS * MOST],
            taps: 1,
            pos: 0,
            phase: 0,
            used: false,
            late: 0.0,
            keep: 0.0,
            heard: 0,
            listening: false,
        };
        c.set_rate(48000.0);
        c
    }
}

impl Cleaner {
    /// Start over at another sample rate. What was blended in stays so.
    pub fn set_rate(&mut self, rate: f32) {
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        self.times = ((rate / 48000.0).round() as usize).clamp(1, MOST);
        self.taps = if self.times == 1 { 1 } else { TAPS * self.times - 1 };
        self.filter = [0.0; TAPS * MOST];
        self.filter[0] = 1.0;
        if self.times > 1 {
            // Lets through what the model's rate can hold, and nothing over
            // it: a windowed sinc.
            let mid = (self.taps - 1) as f32 / 2.0;
            let cut = 0.94 / self.times as f32;
            let mut sum = 0.0;
            for (i, f) in self.filter[..self.taps].iter_mut().enumerate() {
                let x = i as f32 - mid;
                let sinc = if x == 0.0 { cut } else { (std::f32::consts::PI * cut * x).sin() / (std::f32::consts::PI * x) };
                let w = std::f32::consts::PI * (i + 1) as f32 / (self.taps + 1) as f32;
                *f = sinc * (0.42 - 0.5 * (2.0 * w).cos() + 0.08 * (4.0 * w).cos());
                sum += *f;
            }
            self.filter[..self.taps].iter_mut().for_each(|f| *f /= sum);
        }
        self.dry.fill([0.0; 2]);
        self.forget();
    }

    fn forget(&mut self) {
        for e in &mut self.ears {
            e.model.clear();
            e.into.fill(0.0);
            e.out.fill(0.0);
            e.down.fill(0.0);
            e.up.fill(0.0);
        }
        (self.pos, self.phase, self.heard, self.listening) = (0, 0, 0, false);
    }

    /// How late the sound plays once this has been used, in frames.
    pub fn delay(&self) -> usize {
        2 * FRAME * self.times + self.taps - 1
    }

    /// Work on stereo frames in place. `on` is whether the noise should go.
    pub fn run(&mut self, sound: &mut [f32], on: bool) {
        self.run_down_to(sound, on, GONE);
    }

    /// The same, with some of the noise left: `least` is how quiet the
    /// untouched sound gets (dB; at `GONE` it's gone).
    pub fn run_down_to(&mut self, sound: &mut [f32], on: bool, least: f32) {
        let least = if least.is_finite() { least.clamp(GONE, 0.0) } else { GONE };
        if !on && !self.used {
            return;
        }
        self.used = true;
        // The model rests while only the untouched sound is heard.
        let wanted = on || self.keep < 0.0;
        if self.listening && !wanted {
            self.forget();
        }
        self.listening = wanted;
        let secs = 1.0 / self.rate;
        let delay = self.delay();
        for f in sound.chunks_exact_mut(2) {
            let x = [clean(f[0]), clean(f[1])];
            self.dry[self.at] = x;
            let dry = self.dry[(self.at + DELAY - delay) % DELAY];
            self.at = (self.at + 1) % DELAY;
            let wet = if wanted { self.model(x) } else { dry };
            // The model is heard once it has listened for a while, and the
            // delayed sound once all of the delay has something in it.
            let ready = self.heard >= WARM;
            self.keep = ease(self.keep, if on && ready { least } else { 0.0 }, 25.0 * secs, 200.0 * secs);
            if on && ready || self.late > 0.0 {
                self.late = (self.late + secs / 0.02).min(1.0);
            }
            let keep = if self.keep <= GONE { 0.0 } else { gain(self.keep) };
            for ear in 0..2 {
                let late = wet[ear] + (dry[ear] - wet[ear]) * keep;
                f[ear] = if self.late >= 1.0 { late } else { x[ear] + (late - x[ear]) * self.late };
            }
        }
    }

    /// One frame in, and the one from `delay()` frames ago out, cleaned.
    fn model(&mut self, x: [f32; 2]) -> [f32; 2] {
        let n = self.times;
        let mut out = [0.0; 2];
        for (ear, e) in self.ears.iter_mut().enumerate() {
            if n == 1 {
                out[ear] = e.out[self.pos] / 32768.0;
                e.into[self.pos] = x[ear] * 32768.0;
                continue;
            }
            e.down.copy_within(1..self.taps, 0);
            e.down[self.taps - 1] = x[ear];
            if self.phase == 0 {
                e.up.copy_within(0..TAPS - 1, 1);
                e.up[0] = e.out[self.pos] / 32768.0;
                let low: f32 = e.down[..self.taps].iter().zip(&self.filter[..self.taps]).map(|(a, b)| a * b).sum();
                e.into[self.pos] = low * 32768.0;
            }
            // Between two of the model's samples the filter fills in.
            let sum: f32 = e.up.iter().zip(self.filter[self.phase..self.taps].iter().step_by(n)).map(|(a, b)| a * b).sum();
            out[ear] = sum * n as f32;
        }
        self.phase += 1;
        if self.phase >= n {
            self.phase = 0;
            self.pos += 1;
        }
        if self.pos >= FRAME {
            self.pos = 0;
            self.heard = self.heard.saturating_add(1);
            for e in &mut self.ears {
                e.model.process_frame(&mut e.out, &e.into);
                if e.out.iter().any(|x| !x.is_finite()) {
                    e.model.clear();
                    e.out.fill(0.0);
                }
            }
        }
        out
    }
}

/// Nothing but ordinary numbers reaches the model, and nothing far louder
/// than sound can be. (Numbers too small to hear are silence: they'd take the
/// processor many times as long.)
fn clean(x: f32) -> f32 {
    if x.is_finite() && x.abs() > 1e-15 { x.clamp(-16.0, 16.0) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::db;

    fn noise(seed: &mut u32) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }
    fn hiss(rate: f32, secs: f32, amp: f32) -> Vec<f32> {
        let mut seed = 5;
        (0..(rate * secs) as usize).flat_map(|_| [noise(&mut seed) * amp; 2]).collect()
    }
    /// Something like a voice: a buzz with the throat's bumps in it, on and
    /// off like syllables.
    fn voice(rate: f32, secs: f32) -> Vec<f32> {
        let mut turn = 0.0f32;
        (0..(rate * secs) as usize)
            .flat_map(|i| {
                let t = i as f32 / rate;
                let f = 120.0 + 20.0 * (t * 3.0).sin();
                turn = (turn + f / rate).fract();
                let mut v = 0.0;
                for h in 1..30 {
                    let g = f * h as f32;
                    let bump = |at: f32, wide: f32| 1.0 / (1.0 + ((g - at) / wide).powi(2));
                    v += (bump(600.0, 200.0) + 0.6 * bump(1500.0, 250.0) + 0.3 * bump(2600.0, 300.0)) * (std::f32::consts::TAU * turn * h as f32).sin();
                }
                [v * (t * 12.6).sin().max(0.0).sqrt() * 0.08; 2]
            })
            .collect()
    }
    fn level(s: &[f32]) -> f32 {
        db((s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt())
    }
    /// In uneven pieces, as PipeWire may ask.
    fn go(c: &mut Cleaner, s: &mut [f32], on: bool) {
        let mut at = 0;
        for n in [256usize, 1, 777, 1024].into_iter().cycle() {
            let end = (at + n * 2).min(s.len());
            c.run(&mut s[at..end], on);
            at = end;
            if at == s.len() {
                break;
            }
        }
    }

    #[test]
    fn never_used_it_changes_nothing() {
        let mut c = Cleaner::default();
        let mut s = hiss(48000.0, 0.2, 0.5);
        let before = s.clone();
        go(&mut c, &mut s, false);
        assert!(s == before);
    }

    #[test]
    fn noise_goes_and_a_voice_stays() {
        for rate in [48000.0, 96000.0] {
            // The same hiss from several places on: it has to go every time.
            for skip in [0, 1234, 40_000, 99_999] {
                let mut c = Cleaner::default();
                c.set_rate(rate);
                let mut s = hiss(rate, 7.0, 0.06).split_off(skip * 2);
                let before = level(&s);
                go(&mut c, &mut s, true);
                let left = level(&s[s.len() * 4 / 5..]);
                assert!(left < before - 25.0, "{rate} {skip}: {before} dB of hiss, {left} dB left");
            }
            let mut c = Cleaner::default();
            c.set_rate(rate);
            let mut s = voice(rate, 3.0);
            let before = level(&s[s.len() / 3..]);
            go(&mut c, &mut s, true);
            let left = level(&s[s.len() / 3..]);
            assert!((left - before).abs() < 1.5, "{rate}: a voice of {before} dB came out at {left} dB");
        }
    }

    #[test]
    fn off_again_the_sound_is_whole_only_later() {
        for rate in [44100.0, 48000.0, 96000.0, 192_000.0] {
            let mut c = Cleaner::default();
            c.set_rate(rate);
            let mut s = hiss(rate, 1.0, 0.03);
            go(&mut c, &mut s, true);
            // Long enough for the noise to be back.
            go(&mut c, &mut hiss(rate, 2.0, 0.03), false);
            let given = voice(rate, 0.5);
            let mut s = given.clone();
            go(&mut c, &mut s, false);
            let d = c.delay() * 2;
            assert!(s[d..] == given[..given.len() - d], "{rate}");
            assert!(d as f32 / 2.0 / rate < 0.023, "{rate}: {} s late", d as f32 / 2.0 / rate);
        }
    }

    /// The model's side and the untouched one line up, or a blend of the two
    /// would sound hollow. A voice comes through the model nearly unchanged.
    #[test]
    fn both_sides_of_the_blend_line_up() {
        for rate in [48000.0, 96000.0, 192_000.0] {
            let mut c = Cleaner::default();
            c.set_rate(rate);
            let given = voice(rate, 2.0);
            let mut s = given.clone();
            go(&mut c, &mut s, true);
            let d = c.delay() * 2;
            let half = given.len() / 2;
            let (a, b) = (&given[half - d..given.len() - d], &s[half..]);
            let off: Vec<f32> = a.iter().zip(b).map(|(a, b)| a - b).collect();
            assert!(level(&off) < level(a) - 10.0, "{rate}: {} against {}", level(&off), level(a));
        }
    }

    #[test]
    fn nothing_gets_louder_than_it_came_and_noise_comes_back_in_steps() {
        let mut c = Cleaner::default();
        let mut s = hiss(48000.0, 4.0, 0.1);
        go(&mut c, &mut s, true);
        let mut back = hiss(48000.0, 3.0, 0.1);
        go(&mut c, &mut back, false);
        let given = level(&hiss(48000.0, 1.0, 0.1));
        let most = s.chunks(960 * 2).chain(back.chunks(960 * 2)).map(level).fold(-200.0, f32::max);
        assert!(most < given + 1.0, "{given} dB became {most} dB");
        let l: Vec<f32> = back.chunks(960 * 2).map(level).collect();
        // From where it's as good as gone (-40 dB under itself) upwards.
        let rise = l.windows(7).filter(|w| w[0] > l[l.len() - 1] - 38.0).map(|w| w[6] - w[0]).fold(0.0f32, f32::max);
        assert!(rise < 5.0, "{rise} dB in 120 ms");
        assert!((l[l.len() - 1] - given).abs() < 0.5);
    }

    #[test]
    fn odd_sound_and_new_rates_are_safe() {
        let mut c = Cleaner::default();
        let mut s = hiss(48000.0, 0.5, 0.5);
        (s[100], s[5000], s[9001]) = (f32::NAN, f32::INFINITY, 1e30);
        go(&mut c, &mut s, true);
        assert!(s.iter().all(|x| x.is_finite() && x.abs() <= 17.0));
        for rate in [8000.0, 96000.0, 44100.0, 192_000.0, 48000.0] {
            c.set_rate(rate);
            let mut s = hiss(rate, 0.3, 0.5);
            go(&mut c, &mut s, true);
            assert!(s.iter().all(|x| x.is_finite() && x.abs() < 1.5));
        }
    }
}

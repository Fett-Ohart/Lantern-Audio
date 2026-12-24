// SPDX-License-Identifier: BSD-3-Clause
// Copyright (C) 2026 Lantern Audio contributors
//! Turns down what stays the same, like a hiss that's always there. (Ours,
//! not part of nnnoiseless.)
//!
//! The trained model knows fans and rooms well, but a perfectly even hiss it
//! takes for a voice one moment and for noise the next, so it goes away in
//! one try and hardly at all in another. Even noise is easy to know without
//! a model: each band of the sound is nearly always at the same level, while
//! a voice goes up and down. The parts of a voice that don't, like a held
//! vowel, repeat themselves some hundred times a second, which hiss doesn't.

use crate::NB_BANDS;

/// The quietest moments are remembered for this many parts of `PART` frames
/// (10 ms each). Noise that gets louder is known again after about 5 seconds.
const PARTS: usize = 8;
const PART: usize = 40;
/// Even noise has this many times the energy of its quietest moments. A band
/// is down at its even noise while it's under `NEAR` times that.
const OVER_LEAST: f32 = 1.6;
const NEAR: f32 = 1.6;
/// Up to the first of these (times the even noise's energy) there's nothing
/// but noise in a band, and from the second on something else counts.
const ONLY_NOISE: f32 = 2.5;
const MORE: f32 = 8.0;
/// A band that's down there for less than the first part of the time has no
/// even noise: those were only quiet moments of a voice that doesn't pause.
/// From the second on it's sure.
const RARELY: f32 = 0.5;
const OFTEN: f32 = 0.8;
/// How fast that's learned, for each frame.
const LEARN: f32 = 0.012;
/// The lower bands, where a voice repeats itself, and from how much of that
/// on (1 is all the same again) it's a voice. Hiss stays under 0.45.
const LOW: usize = 10;
const VOICED: f32 = 0.6;
/// What's left of a band with nothing but even noise in it (-34 dB).
const LEFT: f32 = 0.02;

#[derive(Clone)]
pub(crate) struct Steady {
    started: bool,
    /// Each band's energy, evened out over some 100 ms and some 20 ms.
    slow: [f32; NB_BANDS],
    fast: [f32; NB_BANDS],
    /// The least of `slow` in each part of the last seconds.
    least: [[f32; NB_BANDS]; PARTS],
    part: usize,
    frames: usize,
    /// How much of the time lately each band was down at its even noise.
    there: [f32; NB_BANDS],
    last: [f32; NB_BANDS],
}

impl Steady {
    pub(crate) fn new() -> Steady {
        Steady {
            started: false,
            slow: [0.0; NB_BANDS],
            fast: [0.0; NB_BANDS],
            least: [[f32::MAX; NB_BANDS]; PARTS],
            part: 0,
            frames: 0,
            there: [0.0; NB_BANDS],
            last: [1.0; NB_BANDS],
        }
    }

    /// How much of each band to keep, from the energy in it in this frame and
    /// how much of it is the same again one pitch period earlier.
    pub(crate) fn gains(&mut self, energy: &[f32; NB_BANDS], again: &[f32; NB_BANDS]) -> [f32; NB_BANDS] {
        let voiced = again[..LOW].iter().sum::<f32>() / LOW as f32 >= VOICED;
        if !self.started {
            self.started = true;
            self.slow = *energy;
            self.fast = *energy;
        }
        if self.frames >= PART {
            self.frames = 0;
            self.part = (self.part + 1) % PARTS;
            self.least[self.part] = [f32::MAX; NB_BANDS];
        }
        self.frames += 1;
        for (b, &e) in energy.iter().enumerate() {
            self.slow[b] = crate::util::no_dust(self.slow[b] + (e - self.slow[b]) * 0.1);
            self.fast[b] = crate::util::no_dust(self.fast[b] + (e - self.fast[b]) * 0.4);
            let here = &mut self.least[self.part][b];
            *here = here.min(self.slow[b]);
            let noise = self.least.iter().map(|l| l[b]).fold(f32::MAX, f32::min) * OVER_LEAST;
            let there = if self.slow[b] < noise * NEAR && !voiced { 1.0 } else { 0.0 };
            self.there[b] = crate::util::no_dust(self.there[b] + (there - self.there[b]) * LEARN);
            let sure = ((self.there[b] - RARELY) / (OFTEN - RARELY)).clamp(0.0, 1.0);
            // (A sudden sound counts at once.)
            let over = self.fast[b].max(e * 0.4) / (noise + 1e-9);
            let more = ((over / ONLY_NOISE).max(1.0).ln() / (MORE / ONLY_NOISE).ln()).min(1.0);
            // Up at once, and down over some frames.
            self.last[b] = LEFT.powf((1.0 - more) * sure).max(self.last[b] * 0.7);
        }
        self.last
    }
}

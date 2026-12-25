// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Surround sound in plain headphones: eight channels (7.1, as games send
//! them) turned into two, so that each speaker is heard from its own side.
//!
//! What a sound from each direction becomes at each ear was measured by the
//! University of York with a dummy head (SADIE II, see assets/surround).
//! Every speaker's sound is run through the pair for its direction and added
//! up per ear.
//!
//! It runs on PipeWire's sound thread, like src/dsp.rs: nothing here
//! allocates, locks or waits once it's made. Moving between this and a plain
//! mixdown takes a second, so neither ever cuts in.

/// The surround output's channels, in the device file's order
/// (src/pw_config.rs): front left and right, centre, bass, rear left and
/// right, side left and right.
pub const CHANNELS: usize = 8;
const BASS: usize = 3;
/// The speakers in the table: all but the bass, which has no direction.
const SPEAKERS: [usize; 7] = [0, 1, 2, 4, 5, 6, 7];

/// For each speaker the left ear's samples and then the right one's, 32-bit
/// floats at 48 kHz (tools/surround/make_table.py).
static TABLE: &[u8] = include_bytes!("../assets/surround/sadie-ii-d1.f32");
const TAPS: usize = 256;
/// The rates there's a table for. Any other uses the nearest.
const RATES: [f32; 6] = [44100.0, 48000.0, 88200.0, 96000.0, 176_400.0, 192_000.0];
/// `TAPS` at the highest of them.
const MOST: usize = TAPS * 4;
/// Sound is worked on in pieces of at most this many frames.
const PIECE: usize = 256;

/// A plain mixdown, the way PipeWire does it: the sides, the back and the
/// centre 3 dB down, the bass 9 dB down in each ear (measured).
const HALF_POWER: f32 = std::f32::consts::FRAC_1_SQRT_2;
const PLAIN: [[f32; 2]; CHANNELS] =
    [[1.0, 0.0], [0.0, 1.0], [HALF_POWER; 2], [HALF_POWER / 2.0; 2], [HALF_POWER, 0.0], [0.0, HALF_POWER], [HALF_POWER, 0.0], [0.0, HALF_POWER]];
/// The bass, in each ear.
const BASS_GAIN: f32 = 0.5;
/// From the one to the other.
const BLEND_S: f32 = 1.0;

/// The table at one sample rate.
struct Ears {
    taps: usize,
    /// Per speaker and ear, one after the other.
    all: Vec<f32>,
}

pub struct Surround {
    rates: [Ears; RATES.len()],
    using: usize,
    rate: f32,
    /// Each channel's last sound, with the piece being worked on after it.
    past: Vec<[f32; MOST + PIECE]>,
    /// How long each channel has been silent, in frames.
    silent: [usize; CHANNELS],
    /// From the plain mixdown (0) to surround (1).
    blend: f32,
}

fn table() -> Vec<f32> {
    TABLE.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

/// The same sound at another rate, by filling in between its samples.
fn at_rate(x: &[f32], rate: f32) -> Vec<f32> {
    if rate == 48000.0 {
        return x.to_vec();
    }
    let by = f64::from(rate) / 48000.0;
    // Nothing over half the lower of the two rates.
    let cut = by.min(1.0);
    let wide = 24.0 / cut;
    (0..(x.len() as f64 * by).ceil() as usize)
        .map(|n| {
            let t = n as f64 / by;
            let from = (t - wide).ceil().max(0.0) as usize;
            let to = ((t + wide).floor() as usize + 1).min(x.len());
            let sum: f64 = (from..to)
                .map(|i| {
                    let d = t - i as f64;
                    let s = if d == 0.0 { cut } else { (std::f64::consts::PI * cut * d).sin() / (std::f64::consts::PI * d) };
                    let w = (std::f64::consts::FRAC_PI_2 * d / wide).cos();
                    f64::from(x[i]) * s * w * w
                })
                .sum();
            // More samples a second, each worth less.
            (sum / by) as f32
        })
        .collect()
}

impl Default for Surround {
    fn default() -> Self {
        let t = table();
        let rates = RATES.map(|r| {
            let each: Vec<Vec<f32>> = t.chunks_exact(TAPS).map(|x| at_rate(x, r)).collect();
            Ears { taps: each[0].len().min(MOST), all: each.into_iter().flatten().collect() }
        });
        let mut s = Surround { rates, using: 0, rate: 0.0, past: vec![[0.0; MOST + PIECE]; CHANNELS], silent: [MOST; CHANNELS], blend: 0.0 };
        s.set_rate(48000.0);
        s
    }
}

impl Surround {
    pub fn set_rate(&mut self, rate: f32) {
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        let far = |r: f32| (r / rate).ln().abs();
        self.using = (0..RATES.len()).min_by(|a, b| far(RATES[*a]).total_cmp(&far(RATES[*b]))).unwrap_or(1);
        self.past.iter_mut().for_each(|p| p.fill(0.0));
        self.silent = [MOST; CHANNELS];
    }

    /// Work on `sound`, which holds frames of eight channels, and leave as
    /// many frames of two at its start. With `on` it's surround, otherwise a
    /// plain mixdown.
    pub fn run(&mut self, sound: &mut [f32], on: bool) {
        let frames = sound.len() / CHANNELS;
        let mut at = 0;
        while at < frames {
            let n = (frames - at).min(PIECE);
            let mut out = [[0.0f32; PIECE]; 2];
            self.piece(&sound[at * CHANNELS..(at + n) * CHANNELS], &mut out, n, on);
            // (Two for eight, so this never reaches what's still to come.)
            for (i, f) in sound[at * 2..(at + n) * 2].chunks_exact_mut(2).enumerate() {
                (f[0], f[1]) = (out[0][i], out[1][i]);
            }
            at += n;
        }
    }

    fn piece(&mut self, sound: &[f32], out: &mut [[f32; PIECE]; 2], n: usize, on: bool) {
        let ears = &self.rates[self.using];
        let taps = ears.taps;
        let mut plain = [[0.0f32; PIECE]; 2];
        for ch in 0..CHANNELS {
            let past = &mut self.past[ch];
            let mut heard = false;
            for i in 0..n {
                let x = sound[i * CHANNELS + ch];
                // Ordinary numbers only, and none too small to hear: those
                // make some processors very slow.
                let x = if x.is_finite() && x.abs() > 1e-15 { x.clamp(-16.0, 16.0) } else { 0.0 };
                heard |= x != 0.0;
                past[MOST + i] = x;
            }
            self.silent[ch] = if heard { 0 } else { (self.silent[ch] + n).min(MOST * 2) };
            if self.silent[ch] >= MOST + PIECE {
                continue; // (nothing of it left to be heard)
            }
            for ear in 0..2 {
                let g = PLAIN[ch][ear];
                if g != 0.0 {
                    plain[ear][..n].iter_mut().zip(&past[MOST..]).for_each(|(o, x)| *o += g * x);
                }
            }
            if on || self.blend > 0.0 {
                if ch == BASS {
                    for o in out.iter_mut() {
                        o[..n].iter_mut().zip(&past[MOST..]).for_each(|(o, x)| *o += BASS_GAIN * x);
                    }
                } else if let Some(s) = SPEAKERS.iter().position(|c| *c == ch) {
                    for (ear, o) in out.iter_mut().enumerate() {
                        let h = &ears.all[(s * 2 + ear) * taps..][..taps];
                        for (k, h) in h.iter().enumerate() {
                            // (A loop the compiler does several of at once.)
                            o[..n].iter_mut().zip(&past[MOST - k..]).for_each(|(o, x)| *o += h * x);
                        }
                    }
                }
            }
            past.copy_within(n.., 0);
        }
        let step = if on { 1.0 } else { -1.0 } / (BLEND_S * self.rate);
        for i in 0..n {
            self.blend = (self.blend + step).clamp(0.0, 1.0);
            for ear in 0..2 {
                let p = plain[ear][i];
                out[ear][i] = p + (out[ear][i] - p) * self.blend;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::db;

    fn noise(rate: f32, secs: f32, on: &[usize]) -> Vec<f32> {
        let mut seed = 9u32;
        (0..(rate * secs) as usize)
            .flat_map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let x = (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
                std::array::from_fn::<f32, CHANNELS, _>(|c| if on.contains(&c) { x * 0.5 } else { 0.0 })
            })
            .collect()
    }
    /// Uneven pieces, as PipeWire may ask; gives two channels.
    fn go(s: &mut Surround, sound: &[f32], on: bool) -> Vec<f32> {
        let (mut at, mut out) = (0, Vec::new());
        for n in [256usize, 1, 777, 1024].into_iter().cycle() {
            let end = (at + n * CHANNELS).min(sound.len());
            let mut b = sound[at..end].to_vec();
            s.run(&mut b, on);
            out.extend_from_slice(&b[..(end - at) / 4]);
            at = end;
            if at == sound.len() {
                return out;
            }
        }
        out
    }
    fn level(s: &[f32], ear: usize) -> f32 {
        let v: Vec<f32> = s[s.len() / 2..].chunks(2).map(|f| f[ear] * f[ear]).collect();
        db((v.iter().sum::<f32>() / v.len() as f32).sqrt())
    }
    fn there(rate: f32) -> Surround {
        let mut s = Surround::default();
        s.set_rate(rate);
        s.blend = 1.0;
        s
    }

    #[test]
    fn the_table_is_whole() {
        let t = table();
        assert_eq!(t.len(), SPEAKERS.len() * 2 * TAPS);
        assert!(t.iter().all(|x| x.is_finite() && x.abs() < 2.0));
    }

    #[test]
    fn each_speaker_is_louder_and_sooner_in_the_ear_on_its_side() {
        let t = table();
        let ear = |s: usize, e: usize| &t[(s * 2 + e) * TAPS..][..TAPS];
        let loud = |h: &[f32]| db(h.iter().map(|x| x * x).sum::<f32>().sqrt());
        let first = |h: &[f32]| {
            let most = h.iter().fold(0.0f32, |a, x| a.max(x.abs()));
            h.iter().position(|x| x.abs() > most * 0.3).unwrap()
        };
        for (s, ch) in SPEAKERS.iter().enumerate() {
            let (l, r) = (ear(s, 0), ear(s, 1));
            match ch {
                2 => assert!((loud(l) - loud(r)).abs() < 1.5 && first(l).abs_diff(first(r)) <= 2, "the centre"),
                // Left ones have even numbers here, except for the centre.
                c => {
                    let (near, far) = if c % 2 == 0 { (l, r) } else { (r, l) };
                    assert!(loud(near) > loud(far) + 2.0, "{c}: {} and {}", loud(near), loud(far));
                    assert!(first(near) + 5 < first(far), "{c}: {} and {}", first(near), first(far));
                }
            }
        }
    }

    #[test]
    fn off_its_the_mixdown_pipewire_makes() {
        let mut s = Surround::default();
        let sound = noise(48000.0, 0.1, &[0, 2, 3, 4, 7]);
        let out = go(&mut s, &sound, false);
        for (f, o) in sound.chunks(CHANNELS).zip(out.chunks(2)) {
            let mid = f[2] + f[BASS] / 2.0;
            let (l, r) = (f[0] + 0.707_106_77 * (mid + f[4] + f[6]), f[1] + 0.707_106_77 * (mid + f[5] + f[7]));
            assert!((o[0] - l).abs() < 1e-6 && (o[1] - r).abs() < 1e-6);
        }
    }

    #[test]
    fn it_sounds_the_same_at_every_rate() {
        for ch in SPEAKERS {
            let at = |rate: f32| {
                // A tone, as noise has more in it at a higher rate.
                let mut turn = 0.0f32;
                let tone: Vec<f32> = (0..(rate * 0.2) as usize)
                    .flat_map(|_| {
                        turn = (turn + 1000.0 / rate).fract();
                        std::array::from_fn::<f32, CHANNELS, _>(|c| if c == ch { (std::f32::consts::TAU * turn).sin() * 0.3 } else { 0.0 })
                    })
                    .collect();
                let out = go(&mut there(rate), &tone, true);
                [level(&out, 0), level(&out, 1)]
            };
            let want = at(48000.0);
            for rate in [44100.0, 96000.0, 192_000.0] {
                let got = at(rate);
                assert!((0..2).all(|e| (got[e] - want[e]).abs() < 0.2), "{ch} at {rate}: {got:?}, not {want:?}");
            }
        }
    }

    /// Turned on or off while something plays it moves over a second, and
    /// nothing comes out much louder than the plain mixdown.
    #[test]
    fn it_never_jumps_and_is_about_as_loud_as_without() {
        for on in [vec![0, 1], vec![2], vec![0, 1, 2, 4, 5, 6, 7]] {
            let sound = noise(48000.0, 1.6, &on);
            let plain = go(&mut Surround::default(), &sound, false);
            let mut s = Surround::default();
            let first = go(&mut s, &sound, true);
            let l: Vec<f32> = first.chunks(960 * 2).map(|c| level(c, 0).max(level(c, 1))).collect();
            let rise = l.windows(7).map(|w| w[6] - w[0]).fold(0.0f32, f32::max);
            assert!(rise < 3.0, "{on:?}: {rise} dB in 120 ms");
            let more = level(&first[first.len() * 3 / 4..], 0).max(level(&first[first.len() * 3 / 4..], 1)) - level(&plain, 0).max(level(&plain, 1));
            assert!(more < 1.0, "{on:?}: {more} dB louder");
            let back = go(&mut s, &sound, false);
            assert!((level(&back[back.len() * 3 / 4..], 0) - level(&plain, 0)).abs() < 0.3);
        }
    }

    #[test]
    fn odd_sound_and_new_rates_are_safe_and_silence_is_silent() {
        let mut s = there(48000.0);
        let mut sound = noise(48000.0, 0.05, &[0, 1, 2, 3, 4, 5, 6, 7]);
        (sound[9], sound[100], sound[301]) = (f32::NAN, f32::INFINITY, 1e30);
        assert!(go(&mut s, &sound, true).iter().all(|x| x.is_finite() && x.abs() < 100.0));
        for rate in [96000.0, 8000.0, 192_000.0, 50000.0] {
            s.set_rate(rate);
            assert!(go(&mut s, &noise(rate, 0.02, &[0, 5]), true).iter().all(|x| x.is_finite() && x.abs() < 4.0));
        }
        let end = go(&mut s, &vec![0.0; CHANNELS * 8000], true);
        assert!(end[end.len() - 200..].iter().all(|x| *x == 0.0));
    }
}

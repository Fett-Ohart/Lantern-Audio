#![deny(missing_docs)]

//! `nnnoiseless` is a crate for removing noise from audio. The main entry point is
//! [`DenoiseState`].
//!
//! [`DenoiseState`]: struct.DenoiseState.html

use std::sync::OnceLock;

mod fft;
mod steady;
mod util;

mod denoise;
mod features;
mod pitch;
mod rnn;

pub use denoise::DenoiseState;
pub use features::DenoiseFeatures;
pub use rnn::RnnModel;

#[doc(hidden)]
pub const FRAME_SIZE_SHIFT: usize = 2;
#[doc(hidden)]
pub const FRAME_SIZE: usize = 120 << FRAME_SIZE_SHIFT;
pub(crate) const WINDOW_SIZE: usize = 2 * FRAME_SIZE;
#[doc(hidden)]
pub const FREQ_SIZE: usize = FRAME_SIZE + 1;

pub(crate) const PITCH_MIN_PERIOD: usize = 60;
pub(crate) const PITCH_MAX_PERIOD: usize = 768;
pub(crate) const PITCH_FRAME_SIZE: usize = 960;
pub(crate) const PITCH_BUF_SIZE: usize = PITCH_MAX_PERIOD + PITCH_FRAME_SIZE;

#[doc(hidden)]
pub const NB_BANDS: usize = 22;
pub(crate) const CEPS_MEM: usize = 8;
const NB_DELTA_CEPS: usize = 6;
#[doc(hidden)]
pub const NB_FEATURES: usize = NB_BANDS + 3 * NB_DELTA_CEPS + 2;
#[doc(hidden)]
pub const EBAND_5MS: [usize; 22] = [
    // 0  200 400 600 800  1k 1.2 1.4 1.6  2k 2.4 2.8 3.2  4k 4.8 5.6 6.8  8k 9.6 12k 15.6 20k*/
    0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 14, 16, 20, 24, 28, 34, 40, 48, 60, 78, 100,
];
use fft::Complex;

/// Computes the correlation between two frequency-domain signals, and aggregates the correlation
/// into bands.
///
/// `out` is the output (duh), and it has length `NB_BANDS`.
pub(crate) fn compute_band_corr(out: &mut [f32], x: &[Complex], p: &[Complex]) {
    for y in out.iter_mut() {
        *y = 0.0;
    }

    for i in 0..(NB_BANDS - 1) {
        let band_size = (EBAND_5MS[i + 1] - EBAND_5MS[i]) << FRAME_SIZE_SHIFT;
        for j in 0..band_size {
            let frac = j as f32 / band_size as f32;
            let idx = (EBAND_5MS[i] << FRAME_SIZE_SHIFT) + j;
            let corr = x[idx].re * p[idx].re + x[idx].im * p[idx].im;
            out[i] += (1.0 - frac) * corr;
            out[i + 1] += frac * corr;
        }
    }
    out[0] *= 2.0;
    out[NB_BANDS - 1] *= 2.0;
}

fn interp_band_gain(out: &mut [f32], band_e: &[f32]) {
    for y in out.iter_mut() {
        *y = 0.0;
    }

    for i in 0..(NB_BANDS - 1) {
        let band_size = (EBAND_5MS[i + 1] - EBAND_5MS[i]) << FRAME_SIZE_SHIFT;
        for j in 0..band_size {
            let frac = j as f32 / band_size as f32;
            let idx = (EBAND_5MS[i] << FRAME_SIZE_SHIFT) + j;
            out[idx] = (1.0 - frac) * band_e[i] + frac * band_e[i + 1];
        }
    }
}

struct CommonState {
    window: [f32; WINDOW_SIZE],
    dct_table: [f32; NB_BANDS * NB_BANDS],
    wnorm: f32,
}

static COMMON: OnceLock<CommonState> = OnceLock::new();

fn common() -> &'static CommonState {
    if COMMON.get().is_none() {
        let pi = std::f64::consts::PI;
        let mut window = [0.0; WINDOW_SIZE];
        for i in 0..FRAME_SIZE {
            let sin = (0.5 * pi * (i as f64 + 0.5) / FRAME_SIZE as f64).sin();
            window[i] = (0.5 * pi * sin * sin).sin() as f32;
            window[WINDOW_SIZE - i - 1] = (0.5 * pi * sin * sin).sin() as f32;
        }
        let wnorm = 1_f32 / window.iter().map(|x| x * x).sum::<f32>();

        let mut dct_table = [0.0; NB_BANDS * NB_BANDS];
        for i in 0..NB_BANDS {
            for j in 0..NB_BANDS {
                dct_table[i * NB_BANDS + j] =
                    ((i as f64 + 0.5) * j as f64 * pi / NB_BANDS as f64).cos() as f32;
                if j == 0 {
                    dct_table[i * NB_BANDS + j] *= 0.5f32.sqrt();
                }
            }
        }

        let _ = COMMON.set(CommonState {
            window,
            dct_table,
            wnorm,
        });
    }
    COMMON.get().unwrap()
}

/// A brute-force DCT (discrete cosine transform) of size NB_BANDS.
pub(crate) fn dct(out: &mut [f32], x: &[f32]) {
    let c = common();
    for i in 0..NB_BANDS {
        let mut sum = 0.0;
        for j in 0..NB_BANDS {
            sum += x[j] * c.dct_table[j * NB_BANDS + i];
        }
        out[i] = (sum as f64 * (2.0 / NB_BANDS as f64).sqrt()) as f32;
    }
}

fn apply_window(output: &mut [f32], input: &[f32]) {
    let c = common();
    for (x, &y, &w) in util::zip3(output, input, &c.window[..]) {
        *x = y * w;
    }
}

fn apply_window_in_place(xs: &mut [f32]) {
    let c = common();
    for (x, &w) in xs.iter_mut().zip(&c.window[..]) {
        *x *= w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: &mut u32) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    fn run(d: &mut DenoiseState, sound: &[f32]) -> Vec<f32> {
        let mut out = vec![0.0; sound.len()];
        for (o, i) in out.chunks_exact_mut(FRAME_SIZE).zip(sound.chunks_exact(FRAME_SIZE)) {
            d.process_frame(o, i);
        }
        out
    }

    /// With nothing taken out, the way in and out again only delays the sound.
    #[test]
    fn the_way_through_gives_back_the_same_sound() {
        let mut f = DenoiseFeatures::new();
        let mut seed = 7;
        let sound: Vec<f32> = (0..FRAME_SIZE * 8).map(|_| noise(&mut seed) * 8000.0).collect();
        let mut out = vec![0.0; sound.len()];
        for (o, i) in out.chunks_exact_mut(FRAME_SIZE).zip(sound.chunks_exact(FRAME_SIZE)) {
            f.shift_input(i);
            f.compute_frame_features();
            f.frame_synthesis(o);
        }
        for (a, b) in sound.iter().zip(&out[FRAME_SIZE..]) {
            assert!((a - b).abs() < 1.0, "{} {}", a, b);
        }
    }

    /// Once a sound has ended, only true silence is left to work on: the very
    /// smallest numbers would take the processor far too long.
    #[test]
    fn nothing_tiny_is_left_after_a_sound_ends() {
        let mut f = DenoiseFeatures::new();
        let mut seed = 9;
        let mut out = [0.0; FRAME_SIZE];
        for turn in 0..220 {
            let sound: Vec<f32> = (0..FRAME_SIZE).map(|_| if turn < 20 { noise(&mut seed) * 8000.0 } else { 0.0 }).collect();
            f.shift_and_filter_input(&sound);
            f.compute_frame_features();
            f.frame_synthesis(&mut out);
        }
        assert!(f.is_silent());
        assert!(out.iter().all(|x| *x == 0.0));
    }

    /// Even hiss goes whatever its level and however it falls: the model alone
    /// takes away 30 dB of it in one try and 2 dB in the next.
    #[test]
    fn even_hiss_goes_every_time() {
        for soft in [0.0, 0.8] {
            for amp in [6000.0, 1500.0, 300.0] {
                for seed in 1..7 {
                    let (mut s, mut last) = (seed * 7919, 0.0);
                    let hiss: Vec<f32> = (0..48_000 * 6).map(|_| {
                        last = last * soft + noise(&mut s) * amp;
                        last
                    }).collect();
                    let out = run(&mut DenoiseState::new(), &hiss);
                    let left = rms(&out[48_000 * 5..]) / rms(&hiss);
                    assert!(left < 0.05, "{} of the hiss is left ({} {} {})", left, soft, amp, seed);
                }
            }
        }
    }

    /// Somebody talking for `secs` without once pausing: vowel after vowel,
    /// each with its own pitch, loudness and sound, and an s here and there.
    fn talk(seed: u32, secs: usize) -> Vec<f32> {
        let mut s = seed;
        let (mut out, mut turn, mut last) = (Vec::new(), 0.0f32, 0.0);
        while out.len() < 48_000 * secs {
            let mut some = |least: f32, more: f32| least + more * (noise(&mut s) + 0.5);
            let len = some(4800.0, 7700.0);
            let (pitch, loud) = (some(105.0, 45.0), some(0.5, 0.5));
            let bumps = [(some(300.0, 500.0), 90.0, 1.0), (some(900.0, 1300.0), 120.0, 0.5), (2700.0, 200.0, 0.25)];
            let hisses = some(0.0, 1.0) > 0.5;
            for i in 0..len as usize {
                turn = (turn + pitch / 48_000.0).fract();
                let mut v = 0.0;
                for h in 1..50 {
                    let f = pitch * h as f32;
                    let g: f32 = bumps.iter().map(|(at, wide, g)| g / (1.0 + ((f - at) / wide).powi(2))).sum();
                    v += (g + 0.02) * (std::f32::consts::TAU * turn * h as f32).sin();
                }
                out.push(v * loud * (std::f32::consts::PI * i as f32 / len).sin().powf(0.6) * 5000.0);
            }
            for i in 0..if hisses { 3600 } else { 0 } {
                let w = noise(&mut s);
                out.push((w - last) * 2000.0 * (std::f32::consts::PI * i as f32 / 3600.0).sin());
                last = w;
            }
        }
        out
    }

    /// A held vowel that wavers a little.
    fn aah(secs: usize) -> Vec<f32> {
        let mut turn = 0.0f32;
        (0..48_000 * secs)
            .map(|i| {
                let t = i as f32 / 48_000.0;
                turn = (turn + 130.0 * (1.0 + 0.01 * (t * 32.0).sin()) / 48_000.0).fract();
                (1..30).map(|h| (std::f32::consts::TAU * turn * h as f32).sin() / h as f32).sum::<f32>() * 3000.0
            })
            .collect()
    }

    /// What the step for even hiss does to a voice: next to nothing, also to
    /// one that never pauses, holds a vowel, or was there from the start.
    #[test]
    fn a_voice_is_no_even_noise() {
        for (name, sound) in [("talk", talk(11, 12)), ("more talk", talk(5, 12)), ("a vowel", aah(12))] {
            let mut f = DenoiseFeatures::new();
            let mut steady = crate::steady::Steady::new();
            let (mut all, mut kept) = (0.0, 0.0);
            let (mut run, mut longest) = (0, 0);
            for frame in sound.chunks_exact(FRAME_SIZE) {
                f.shift_and_filter_input(frame);
                f.compute_frame_features();
                let g = steady.gains(&f.ex, &f.exp);
                let e: f32 = f.ex.iter().sum();
                let k: f32 = f.ex.iter().zip(&g).map(|(e, g)| e * g * g).sum();
                all += e;
                kept += k;
                run = if k < e * 0.5 && e > 1e3 { run + 1 } else { 0 };
                longest = longest.max(run);
            }
            assert!(kept > all * 0.98, "{}: {} of it kept", name, kept / all);
            assert!(longest < 5, "{}: turned down for {} frames", name, longest);
        }
    }

    #[test]
    fn steady_noise_goes_and_clear_starts_again() {
        let mut seed = 3;
        let hiss: Vec<f32> = (0..48_000 * 5).map(|_| noise(&mut seed) * 1200.0).collect();
        let mut d = DenoiseState::new();
        let first = run(&mut d, &hiss);
        let left = rms(&first[48_000 * 4..]) / rms(&hiss);
        assert!(left < 0.1, "{} of the hiss is left", left);
        d.clear();
        assert_eq!(run(&mut d, &hiss), first);
    }
}

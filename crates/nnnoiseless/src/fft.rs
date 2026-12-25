// SPDX-License-Identifier: BSD-3-Clause
// Copyright (C) 2026 Lantern Audio contributors
//! A small Fourier transform for the one size this crate needs
//! (`WINDOW_SIZE`, 960 samples), in place of the easyfft library. Nothing
//! is allocated once `prepare` has run.

use crate::{FREQ_SIZE, WINDOW_SIZE};
use std::ops::{Add, Mul};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    pub re: f32,
    pub im: f32,
}

impl Add for Complex {
    type Output = Complex;
    fn add(self, o: Complex) -> Complex {
        Complex { re: self.re + o.re, im: self.im + o.im }
    }
}

impl Mul for Complex {
    type Output = Complex;
    fn mul(self, o: Complex) -> Complex {
        Complex { re: self.re * o.re - self.im * o.im, im: self.re * o.im + self.im * o.re }
    }
}

/// The frequencies of a real signal, from 0 up to half the sample rate.
pub type Spectrum = [Complex; FREQ_SIZE];

/// 960 = 4 * 4 * 4 * 3 * 5, the biggest steps last.
const STEPS: [usize; 5] = [4, 4, 4, 3, 5];

/// exp(-2 pi i k / WINDOW_SIZE) for every k.
static TURNS: OnceLock<[Complex; WINDOW_SIZE]> = OnceLock::new();

fn turns() -> &'static [Complex; WINDOW_SIZE] {
    TURNS.get_or_init(|| {
        let mut t = [Complex::default(); WINDOW_SIZE];
        for (k, t) in t.iter_mut().enumerate() {
            let a = -2.0 * std::f64::consts::PI * k as f64 / WINDOW_SIZE as f64;
            *t = Complex { re: a.cos() as f32, im: a.sin() as f32 };
        }
        t
    })
}

/// Make the table now, so the first transform doesn't have to.
pub fn prepare() {
    turns();
}

/// The transform of `input[0]`, `input[skip]`, `input[2 * skip]` and so on
/// into `out`: split into `STEPS[0]` parts, each done the same way, and put
/// together.
fn split(input: &[Complex; WINDOW_SIZE], from: usize, skip: usize, out: &mut [Complex], steps: &[usize]) {
    let Some((&r, rest)) = steps.split_first() else {
        out[0] = input[from];
        return;
    };
    let t = turns();
    let m = out.len() / r;
    for (i, part) in out.chunks_exact_mut(m).enumerate() {
        split(input, from + i * skip, skip * r, part, rest);
    }
    for k in 0..m {
        let mut x = [Complex::default(); 5];
        for i in 0..r {
            // (skip * out.len() is WINDOW_SIZE, so this is the right turn.)
            x[i] = out[i * m + k] * t[(i * k * skip) % WINDOW_SIZE];
        }
        for q in 0..r {
            let mut sum = x[0];
            for i in 1..r {
                sum = sum + x[i] * t[(i * q * (WINDOW_SIZE / r)) % WINDOW_SIZE];
            }
            out[q * m + k] = sum;
        }
    }
}

/// Neither way is scaled: there and back gives `WINDOW_SIZE` times as much.
pub fn forward(x: &[f32; WINDOW_SIZE], out: &mut Spectrum) {
    let mut input = [Complex::default(); WINDOW_SIZE];
    for (c, x) in input.iter_mut().zip(x) {
        c.re = *x;
    }
    let mut all = [Complex::default(); WINDOW_SIZE];
    split(&input, 0, 1, &mut all, &STEPS);
    out.copy_from_slice(&all[..FREQ_SIZE]);
}

pub fn backward(x: &Spectrum, out: &mut [f32; WINDOW_SIZE]) {
    // The other half of a real signal's spectrum mirrors the first, and
    // turning everything round swaps the way the transform goes.
    let mut input = [Complex::default(); WINDOW_SIZE];
    for (k, c) in x.iter().enumerate() {
        input[k] = Complex { re: c.re, im: -c.im };
        if k > 0 && k < FREQ_SIZE - 1 {
            input[WINDOW_SIZE - k] = *c;
        }
    }
    input[0].im = 0.0;
    input[FREQ_SIZE - 1].im = 0.0;
    let mut all = [Complex::default(); WINDOW_SIZE];
    split(&input, 0, 1, &mut all, &STEPS);
    for (o, c) in out.iter_mut().zip(&all) {
        *o = c.re;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_matches_the_formula_and_comes_back() {
        let mut x = [0.0f32; WINDOW_SIZE];
        let mut seed = 1u32;
        for v in x.iter_mut() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *v = seed as f32 / u32::MAX as f32 - 0.5;
        }
        let mut f = [Complex::default(); FREQ_SIZE];
        forward(&x, &mut f);
        for (k, c) in f.iter().enumerate() {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (n, v) in x.iter().enumerate() {
                let a = -2.0 * std::f64::consts::PI * ((k * n) % WINDOW_SIZE) as f64 / WINDOW_SIZE as f64;
                re += f64::from(*v) * a.cos();
                im += f64::from(*v) * a.sin();
            }
            assert!((re - f64::from(c.re)).abs() < 2e-3 && (im - f64::from(c.im)).abs() < 2e-3, "{} {:?} {} {}", k, c, re, im);
        }
        let mut back = [0.0; WINDOW_SIZE];
        backward(&f, &mut back);
        for (a, b) in x.iter().zip(&back) {
            assert!((a - b / WINDOW_SIZE as f32).abs() < 1e-5);
        }
    }
}

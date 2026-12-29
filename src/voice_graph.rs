// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The picture of your voice behind the mic's EQ: how loud each pitch is
//! right now, in what the Beacn mic sends to the computer (so after its own
//! EQ and effects, as others get it). It only looks: nothing is kept, sent
//! or played, and it runs only while the Mic page is on screen.

use crate::link_audio::Capture;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WHO: (&str, &str) = ("lantern_audio.voice_graph", "Voice picture (Lantern Audio)");
const RATE: f32 = 48_000.0;
/// About 12 Hz apart: enough to tell a low voice's notes from rumble.
const SIZE: usize = 4096;
/// Points across the picture, spread like the EQ's axis (20 Hz to 20 kHz).
pub const POINTS: usize = 96;
const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;
/// The quietest a point gets.
pub const FLOOR: f32 = -100.0;
/// A point falls this fast once its sound is gone.
const FALL_DB_S: f32 = 45.0;
/// Quieter than this (a loudest sample) counts as nothing.
const SILENT: f32 = 0.0002;
/// With no sound at all for this long, the picture says so.
const QUIET_FOR: Duration = Duration::from_secs(4);
/// With nothing arriving for this long, it's opened again.
const STUCK: Duration = Duration::from_millis(2500);

/// What the picture shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Heard {
    /// Not listening (yet): no mic, or it doesn't send anything.
    #[default]
    Nothing,
    /// The mic is listened to, and has been silent for a while.
    Silence,
    Sound,
}

#[derive(Default)]
struct Shown {
    points: Vec<f32>,
    heard: Heard,
}

/// The frequency at a point of the picture.
pub fn freq_at(i: usize) -> f32 {
    LOW * (HIGH / LOW).powf(i as f32 / (POINTS - 1) as f32)
}

/// A radix-2 Fourier transform in place.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -2.0 * std::f64::consts::PI / len as f64;
        for k in 0..len / 2 {
            let (s, c) = (a * k as f64).sin_cos();
            let (c, s) = (c as f32, s as f32);
            for at in (k..n).step_by(len) {
                let to = at + len / 2;
                let (r, i) = (re[to] * c - im[to] * s, re[to] * s + im[to] * c);
                (re[to], im[to]) = (re[at] - r, im[at] - i);
                re[at] += r;
                im[at] += i;
            }
        }
        len <<= 1;
    }
}

/// How loud each point is in the last [`SIZE`] samples, in dB (a full-scale
/// tone is 0).
pub fn points(samples: &[f32]) -> Vec<f32> {
    let n = samples.len();
    let mut re: Vec<f32> = samples.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos())).collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    // (Half the samples' weight is in the window, half of it at each side.)
    let size: Vec<f32> = (0..n / 2).map(|i| re[i].hypot(im[i]) * 4.0 / n as f32).collect();
    let step = RATE / n as f32;
    let half = (HIGH / LOW).powf(0.5 / (POINTS - 1) as f32);
    (0..POINTS)
        .map(|p| {
            let f = freq_at(p);
            let (from, to) = (f / half / step, f * half / step);
            let loud = if to - from < 1.0 {
                // Between two of the transform's own steps.
                let (at, rest) = ((f / step) as usize, (f / step).fract());
                size[at] * (1.0 - rest) + size[at + 1] * rest
            } else {
                let end = (to.ceil() as usize).min(size.len());
                size[from.ceil() as usize..end].iter().copied().fold(0.0, f32::max)
            };
            (20.0 * loud.max(1e-6).log10()).max(FLOOR)
        })
        .collect()
}

/// Listens on a thread of its own until dropped.
pub struct VoiceGraph {
    stop: Arc<AtomicBool>,
    shown: Arc<Mutex<Shown>>,
    node: Arc<Mutex<String>>,
}

impl VoiceGraph {
    pub fn new(node: &str) -> Self {
        let v = VoiceGraph { stop: Arc::default(), shown: Arc::default(), node: Arc::new(Mutex::new(node.into())) };
        let (stop, shown, node) = (v.stop.clone(), v.shown.clone(), v.node.clone());
        let run = move || {
            while !stop.load(Ordering::Relaxed) {
                let name = node.lock().map(|n| n.clone()).unwrap_or_default();
                if !name.is_empty() {
                    listen(&name, &node, &shown, &stop);
                }
                if let Ok(mut s) = shown.lock() {
                    *s = Shown::default();
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        };
        let _ = std::thread::Builder::new().name("lantern-voice".into()).spawn(run);
        v
    }

    /// Listen to this mic from now on ("" for none).
    pub fn aim(&self, node: &str) {
        if let Ok(mut n) = self.node.lock()
            && *n != node
        {
            *n = node.into();
        }
    }

    /// What to draw now.
    pub fn now(&self) -> (Heard, Vec<f32>) {
        self.shown.lock().map(|s| (s.heard, s.points.clone())).unwrap_or_default()
    }
}

impl Drop for VoiceGraph {
    fn drop(&mut self) {
        // The thread ends within a moment and lets go of the mic by itself.
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Listens until told to stop, aimed at another mic, or cut off.
fn listen(name: &str, wanted: &Mutex<String>, shown: &Mutex<Shown>, stop: &AtomicBool) {
    let Some(mut cap) = Capture::named(name, crate::fx::is_sink(name), WHO) else { return };
    let mut heard: Vec<f32> = vec![0.0; SIZE];
    let (mut fresh, mut came, mut loud_at, mut drawn) = (0, Instant::now(), None::<Instant>, Instant::now());
    let mut held = vec![FLOOR; POINTS];
    let began = Instant::now();
    while !stop.load(Ordering::Relaxed) && cap.alive() && came.elapsed() < STUCK && wanted.lock().is_ok_and(|w| *w == name) {
        while let Some(block) = cap.take_block() {
            came = Instant::now();
            // The first two of a Beacn mic's channels are the finished voice.
            for f in block.as_chunks::<2>().0 {
                let s = (f32::from(f[0]) + f32::from(f[1])) / 65536.0;
                if s.abs() > SILENT {
                    loud_at = Some(came);
                }
                heard.push(s);
                fresh += 1;
            }
        }
        // About 25 pictures a second.
        if fresh >= 1920 {
            fresh = 0;
            heard.drain(..heard.len() - SIZE);
            let fall = FALL_DB_S * drawn.elapsed().as_secs_f32().min(0.5);
            drawn = Instant::now();
            for (h, p) in held.iter_mut().zip(points(&heard)) {
                *h = p.max(*h - fall).max(FLOOR);
            }
            let quiet = loud_at.unwrap_or(began).elapsed() > QUIET_FOR;
            if let Ok(mut s) = shown.lock() {
                *s = Shown { points: held.clone(), heard: if quiet { Heard::Silence } else { Heard::Sound } };
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, size: f32) -> Vec<f32> {
        (0..SIZE).map(|i| size * (2.0 * std::f32::consts::PI * hz * i as f32 / RATE).sin()).collect()
    }

    #[test]
    fn a_tone_shows_at_its_place_and_loudness() {
        for (hz, size, db) in [(110.0, 0.5, -6.0), (1000.0, 1.0, 0.0), (9000.0, 0.1, -20.0)] {
            let p = points(&tone(hz, size));
            let (at, top) = p.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            assert!((freq_at(at) / hz).ln().abs() < 0.08, "{hz} Hz shows at {} Hz", freq_at(at));
            assert!((top - db).abs() < 2.0, "{hz} Hz shows {top} dB");
            // Two octaves away there's next to nothing.
            let off = p.iter().enumerate().filter(|(i, _)| (freq_at(*i) / hz).log2().abs() > 2.0).map(|(_, d)| *d).fold(FLOOR, f32::max);
            assert!(off < top - 50.0, "{hz} Hz spills {off} dB far away");
        }
    }

    #[test]
    fn silence_is_the_floor() {
        assert_eq!(points(&vec![0.0; SIZE]), vec![FLOOR; POINTS]);
    }

    #[test]
    fn the_points_span_the_eq() {
        assert!((freq_at(0) - 20.0).abs() < 0.01 && (freq_at(POINTS - 1) - 20_000.0).abs() < 1.0);
    }

    /// Run by tests/pipewire_check.sh inside a private PipeWire, with a
    /// pretend mic that plays a tone: closed and opened as the pages do.
    #[test]
    #[ignore]
    fn live_the_voice_picture_comes_back() {
        let node = std::env::var("VOICE_NODE").unwrap_or_else(|_| "lantern_audio.mic.stream".into());
        for round in 0..10 {
            let from = Instant::now();
            let v = VoiceGraph::new(&node);
            while v.now().0 != Heard::Sound {
                assert!(from.elapsed().as_secs() < 8, "round {round}: no picture of {node}");
                std::thread::sleep(Duration::from_millis(20));
            }
            println!("VOICE round {round}: after {} ms, loudest {:.1} dB", from.elapsed().as_millis(), v.now().1.iter().copied().fold(FLOOR, f32::max));
        }
        let v = VoiceGraph::new("no.such.mic");
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(v.now().0, Heard::Nothing, "no mic, no picture");
        println!("VOICE PASSED");
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Plays short sounds the app made itself on one output, from
//! cpp/pw_player.cpp: the soft beeps of the ear tuning test, and
//! the person's own mic test recording.

use std::ffi::{CString, c_char, c_void};

/// Samples per second, for each of the two sides.
pub const RATE: usize = 48_000;

unsafe extern "C" {
    fn lantern_player_new(target: *const c_char, description: *const c_char) -> *mut c_void;
    fn lantern_player_play(handle: *mut c_void, samples: *const f32, frames: usize, again: i32);
    fn lantern_player_stop(handle: *mut c_void);
    #[cfg(test)]
    fn lantern_player_busy(handle: *mut c_void) -> i32;
    fn lantern_player_alive(handle: *mut c_void) -> i32;
    fn lantern_player_free(handle: *mut c_void);
    #[cfg(test)]
    fn lantern_player_offline() -> *mut c_void;
    #[cfg(test)]
    fn lantern_player_render(handle: *mut c_void, out: *mut f32, frames: usize);
}

/// A stream to one output. Use from one thread.
pub struct Player {
    handle: *mut c_void,
}

impl Player {
    /// None if PipeWire isn't there or the name can't be used.
    pub fn new(output: &str, label: &str) -> Option<Self> {
        if output.is_empty() || output.chars().any(char::is_control) {
            return None;
        }
        let (output, label) = (CString::new(output).ok()?, CString::new(label).ok()?);
        // SAFETY: valid C strings; returns null or a handle we own.
        let handle = unsafe { lantern_player_new(output.as_ptr(), label.as_ptr()) };
        (!handle.is_null()).then_some(Player { handle })
    }

    /// Play this sound (left and right taking turns), once or over and over.
    /// A sound still playing fades out first.
    pub fn play(&mut self, samples: &[f32], again: bool) {
        // SAFETY: a valid slice; `frames` pairs are inside it, and it's copied.
        unsafe { lantern_player_play(self.handle, samples.as_ptr(), samples.len() / 2, again as i32) }
    }

    pub fn stop(&mut self) {
        // SAFETY: our own live handle.
        unsafe { lantern_player_stop(self.handle) }
    }

    /// True while something plays or waits to.
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        // SAFETY: our own live handle.
        unsafe { lantern_player_busy(self.handle) != 0 }
    }

    /// False once the output went away (it never moves to another one).
    pub fn alive(&self) -> bool {
        // SAFETY: our own live handle.
        unsafe { lantern_player_alive(self.handle) != 0 }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: freed once, here.
        unsafe { lantern_player_free(self.handle) }
    }
}

/// A soft beep in one ear: three short pulses, each fading in and out so
/// there's no click. `db` is below full scale.
pub fn beep(left: bool, pitch: f64, db: f64) -> Vec<f32> {
    const PULSE: usize = RATE / 4; // 250 ms
    const GAP: usize = RATE / 10; // 100 ms
    const EDGE: usize = RATE / 25; // 40 ms
    let loud = 10f64.powf(db.min(0.0) / 20.0);
    let mut out = vec![0f32; (3 * PULSE + 2 * GAP) * 2];
    for n in 0..3 {
        let start = n * (PULSE + GAP);
        for i in 0..PULSE {
            let near = i.min(PULSE - 1 - i) as f64 / EDGE as f64;
            let edge = if near < 1.0 { 0.5 - 0.5 * (std::f64::consts::PI * near).cos() } else { 1.0 };
            let x = (std::f64::consts::TAU * pitch * i as f64 / RATE as f64).sin() * loud * edge;
            out[(start + i) * 2 + usize::from(!left)] = x as f32;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beep_is_in_one_ear_as_loud_as_asked_and_has_soft_edges() {
        for left in [true, false] {
            let b = beep(left, 1000.0, -40.0);
            assert_eq!(b.len() / 2, RATE * 95 / 100);
            let side = |s: usize| b.iter().skip(s).step_by(2).copied().collect::<Vec<f32>>();
            let (on, off) = if left { (side(0), side(1)) } else { (side(1), side(0)) };
            assert!(off.iter().all(|x| *x == 0.0), "the other ear stays silent");
            let peak = on.iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!((peak - 0.01).abs() < 0.0002, "{peak}");
            assert!(on[..48].iter().all(|x| x.abs() < 0.0005), "no click at the start");
            assert!(on[on.len() - 48..].iter().all(|x| x.abs() < 0.0005), "or at the end");
        }
        assert!(beep(true, 1000.0, 60.0).iter().all(|x| x.abs() <= 1.0), "never past full scale");
    }

    fn render(p: &Player, frames: usize) -> Vec<f32> {
        let mut out = vec![9f32; frames * 2];
        // SAFETY: `out` holds `frames` pairs.
        unsafe { lantern_player_render(p.handle, out.as_mut_ptr(), frames) };
        out
    }

    #[test]
    fn sounds_play_once_loop_and_fade_out_without_a_click() {
        // SAFETY: a player with no stream, freed by Drop.
        let handle = unsafe { lantern_player_offline() };
        if handle.is_null() {
            return; // built without PipeWire's headers
        }
        let mut p = Player { handle };
        assert!(render(&p, 100).iter().all(|x| *x == 0.0), "silence at first");
        p.play(&[0.5; 200], false);
        assert!(p.busy());
        let out = render(&p, 150);
        assert!(out[..200].iter().all(|x| *x == 0.5) && out[200..].iter().all(|x| *x == 0.0));
        assert!(!p.busy(), "once");
        p.play(&[0.5; 200], true);
        assert!(render(&p, 1000).iter().all(|x| *x == 0.5), "over and over");
        // Another sound waits until this one has faded out, in 10 ms.
        p.play(&[0.25; 2000], false);
        let out = render(&p, 1000);
        let change = out.chunks(2).position(|f| f[0] == 0.25).unwrap();
        assert!((470..=490).contains(&change), "{change}");
        assert!(out[..change * 2].chunks(2).collect::<Vec<_>>().windows(2).all(|w| (0.0..0.003).contains(&(w[0][0] - w[1][0]))), "a smooth way down");
        p.stop();
        let out = render(&p, 1000);
        assert!(out[1000..].iter().all(|x| *x == 0.0) && !p.busy());
        // Whatever it's given stays inside full scale.
        p.play(&[f32::NAN, 7.0, -7.0, f32::INFINITY], false);
        assert_eq!(render(&p, 2), vec![0.0, 1.0, -1.0, 0.0]);
    }

    #[test]
    fn odd_names_are_refused() {
        assert!(Player::new("", "x").is_none());
        assert!(Player::new("a\nb", "x").is_none());
        assert!(Player::new("nul\0", "x").is_none());
    }

    /// Run by tests/pipewire_check.sh inside a private PipeWire: play a beep
    /// into the pretend headphones and hear it there, on the left only.
    #[test]
    #[ignore]
    fn live_player_on_a_real_pipewire() {
        use crate::link_audio::Capture;
        let mut p = Player::new("pretend_headphones", "Lantern Audio test").expect("PipeWire should be there");
        let mut hear = Capture::new("pretend_headphones", true).expect("a capture of the headphones");
        std::thread::sleep(std::time::Duration::from_millis(700));
        while hear.take_block().is_some() {}
        // Anything else playing there would be counted as the beep.
        std::thread::sleep(std::time::Duration::from_millis(200));
        let other = std::iter::from_fn(|| hear.take_block()).flatten().map(|s| (s as i32).abs()).max();
        assert!(other.is_none_or(|x| x < 4), "the headphones should be silent first: {other:?}");
        p.play(&beep(true, 1000.0, -20.0), false);
        assert!(p.busy());
        let (mut left, mut right) = (0i32, 0i32);
        for _ in 0..300 {
            while let Some(b) = hear.take_block() {
                for s in b.chunks(2) {
                    left = left.max((s[0] as i32).abs());
                    right = right.max((s[1] as i32).abs());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        println!("PLAYER heard left {left}, right {right}, busy {}, alive {}", p.busy(), p.alive());
        assert!((2900..3500).contains(&left), "-20 dB is about 3277: {left}");
        assert!(right < 4, "nothing in the right ear: {right}");
        assert!(!p.busy() && p.alive());
        // Over and over until stopped.
        p.play(&beep(false, 500.0, -20.0), true);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(p.busy());
        p.stop();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!p.busy());
        // An output that isn't there: the stream ends, on no other output.
        let missing = Player::new("not_there", "Lantern Audio test").expect("a stream is made");
        for _ in 0..400 {
            if !missing.alive() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!missing.alive(), "it never moves to another output");
        println!("PLAYER PASSED");
    }
}

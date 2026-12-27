// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Plays short sounds the app made itself on one output, from
//! cpp/pw_player.cpp: the soft beeps of the ear tuning test, and
//! the person's own mic test recording.

use std::ffi::{CString, c_char, c_void};

/// Samples per second, for each of the two sides.
pub const RATE: usize = 48_000;

// SAFETY: the handle is used by one thread at a time; the C++ side guards
// what it shares with the sound thread.
unsafe impl Send for Player {}

unsafe extern "C" {
    fn lantern_player_new(target: *const c_char, description: *const c_char) -> *mut c_void;
    fn lantern_player_play(handle: *mut c_void, samples: *const f32, frames: usize, again: i32);
    fn lantern_player_feed(handle: *mut c_void, samples: *const f32, frames: usize);
    fn lantern_player_stop(handle: *mut c_void);
    fn lantern_player_volume(handle: *mut c_void, volume: f32);
    #[cfg(test)]
    fn lantern_player_busy(handle: *mut c_void) -> i32;
    fn lantern_player_alive(handle: *mut c_void) -> i32;
    fn lantern_player_ready(handle: *mut c_void) -> i32;
    fn lantern_player_free(handle: *mut c_void);
    #[cfg(test)]
    fn lantern_player_offline() -> *mut c_void;
    #[cfg(test)]
    fn lantern_player_where(handle: *mut c_void, out: *mut c_char, size: usize);
    #[cfg(test)]
    fn lantern_player_tell(handle: *mut c_void, what: c_char, id: u32, from: u32, to: u32, name: *const c_char) -> i32;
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

    /// Sound that keeps coming, a little at a time (from another PC).
    pub fn feed(&mut self, samples: &[f32]) {
        // SAFETY: a valid slice; `frames` pairs are inside it, and it's copied.
        unsafe { lantern_player_feed(self.handle, samples.as_ptr(), samples.len() / 2) }
    }

    pub fn stop(&mut self) {
        // SAFETY: our own live handle.
        unsafe { lantern_player_stop(self.handle) }
    }

    /// How loud from now on, 0 to 1. It glides there while something plays.
    /// (Not for sound that keeps coming.)
    pub fn volume(&mut self, volume: f32) {
        // SAFETY: our own live handle.
        unsafe { lantern_player_volume(self.handle, volume) }
    }

    /// True while something plays or waits to.
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        // SAFETY: our own live handle.
        unsafe { lantern_player_busy(self.handle) != 0 }
    }

    /// True while what's played really goes to its output.
    pub fn ready(&self) -> bool {
        // SAFETY: our own live handle.
        unsafe { lantern_player_ready(self.handle) != 0 }
    }

    /// False once the output went away, or when the stream isn't linked to
    /// it within a few seconds. No sound is ever sent to another one.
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

/// Three soft notes going up, for "does it work?". Quiet enough (-22 dB) for
/// headphones that are turned up.
pub fn notes() -> Vec<f32> {
    let each = RATE * 2 / 5;
    let mut out = vec![0.0; (3 * each + RATE) * 2];
    for (k, pitch) in [523.25, 659.25, 783.99].into_iter().enumerate() {
        for i in 0..RATE {
            let t = i as f64 / RATE as f64;
            // In within a hundredth of a second, then dying away.
            let size = 0.08 * (t / 0.01).min(1.0) * (-t * 5.0).exp() * (1.0 - t);
            let v = (size * (std::f64::consts::TAU * pitch * t).sin()) as f32;
            let at = (k * each + i) * 2;
            out[at] += v;
            out[at + 1] += v;
        }
    }
    out
}

/// Half a second of a plain tone in both ears that goes round without a
/// seam (whole waves only). `db` is below full scale.
pub fn tone(pitch: f64, db: f64) -> Vec<f32> {
    let pitch = (pitch / 2.0).round() * 2.0;
    let loud = 10f64.powf(db.min(0.0) / 20.0);
    (0..RATE / 2).flat_map(|i| [((std::f64::consts::TAU * pitch * i as f64 / RATE as f64).sin() * loud) as f32; 2]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sound that comes in bursts, from a PC whose clock isn't quite this
    /// one's, plays without a hole.
    #[test]
    fn sound_that_keeps_coming_plays_evenly() {
        for (each, name) in [(1025usize, "a bit fast"), (1024, "even"), (1023, "a bit slow")] {
            // SAFETY: an offline player of our own, freed by Drop.
            let mut p = Player { handle: unsafe { lantern_player_offline() } };
            let (mut n, mut silent, mut worst, mut last) = (0usize, 0, 0f32, None::<f32>);
            for round in 0..2000 {
                // Two at once, every other time, like Wi-Fi.
                if round % 2 == 0 {
                    let s: Vec<f32> = (0..each * 2)
                        .flat_map(|i| {
                            let v = ((n + i) as f32 / 48_000.0 % 1.0 * 200.0 * std::f32::consts::TAU).sin() * 0.5;
                            [v, v]
                        })
                        .collect();
                    n += each * 2;
                    p.feed(&s);
                }
                let mut out = vec![0f32; 2048];
                // SAFETY: room for 1024 pairs.
                unsafe { lantern_player_render(p.handle, out.as_mut_ptr(), 1024) };
                if round < 60 {
                    continue;
                }
                for v in out.iter().step_by(2) {
                    if let Some(l) = last {
                        worst = worst.max((v - l).abs());
                    }
                    last = Some(*v);
                }
                silent += usize::from(out.iter().all(|v| v.abs() < 0.01));
            }
            assert_eq!(silent, 0, "{name}");
            // The tone's own steepest step is 0.013; a step left out, 0.026.
            assert!(worst < 0.03, "{name}: a click of {worst}");
        }
    }

    #[test]
    fn a_tone_goes_round_without_a_seam() {
        let t = tone(1000.0, -20.0);
        assert_eq!(t.len(), RATE);
        let peak = t.iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!((peak - 0.1).abs() < 0.001);
        // The step from the end to the start is the same as inside.
        assert!(((t[0] - t[t.len() - 2]) - (t[2] - t[0])).abs() < 1e-4 && t[0] == t[1]);
    }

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
    fn the_volume_glides_while_it_plays() {
        // SAFETY: a player with no stream, freed by Drop.
        let mut p = Player { handle: unsafe { lantern_player_offline() } };
        p.volume(0.5);
        render(&p, 10);
        p.play(&vec![0.8; RATE * 2], true);
        assert!(render(&p, 100).iter().all(|x| (x - 0.4).abs() < 1e-6), "set before it starts, it starts there");
        p.volume(0.0);
        let down = render(&p, RATE / 50);
        assert!(down.windows(3).all(|w| (w[0] - w[2]).abs() < 0.003), "no click");
        assert!(down[RATE / 25 - 2].abs() < 1e-6);
        p.volume(7.0);
        assert!((render(&p, RATE / 50)[RATE / 25 - 2] - 0.8).abs() < 1e-5, "never above how it was recorded");
        p.volume(f32::NAN);
        assert!((render(&p, 10)[0] - 0.8).abs() < 1e-5);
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
    fn sound_is_let_out_only_into_its_own_output() {
        // SAFETY: a player with no stream, freed by Drop.
        let handle = unsafe { lantern_player_offline() };
        if handle.is_null() {
            return; // built without PipeWire's headers
        }
        let mut p = Player { handle };
        // The stream is node 7. SAFETY: our own handle and valid C strings.
        let tell = |what: u8, id, from, to, name: &std::ffi::CStr| unsafe { lantern_player_tell(handle, what as c_char, id, from, to, name.as_ptr()) };
        assert_eq!(tell(b't', 0, 0, 0, c"beacn"), 0);
        p.play(&[0.5; 2000], false);
        assert!(render(&p, 100).iter().all(|x| *x == 0.0), "not linked yet");
        tell(b'n', 1, 0, 0, c"speakers");
        tell(b'n', 2, 0, 0, c"beacn");
        assert_eq!(tell(b'l', 20, 9, 2, c""), 0, "someone else's link");
        assert_eq!(tell(b'l', 21, 7, 1, c""), 0, "sent to the speakers");
        assert!(render(&p, 100).iter().all(|x| *x == 0.0), "so nothing is played");
        assert_eq!(tell(b'l', 22, 7, 2, c""), 0, "both is wrong too");
        assert_eq!(tell(b'r', 21, 0, 0, c""), 1);
        assert!(render(&p, 100).iter().all(|x| *x == 0.5), "the sound waited for the right output");
        assert!(p.ready() && p.alive());
        // Moved away, then back.
        assert_eq!(tell(b'r', 22, 0, 0, c""), 0);
        assert!(render(&p, 100).iter().all(|x| *x == 0.0));
        assert_eq!(tell(b'l', 23, 7, 2, c""), 1);
        // Unplugged: silent, and over.
        tell(b'r', 23, 0, 0, c"");
        assert_eq!(tell(b'r', 2, 0, 0, c""), 2);
        assert!(!p.alive() && !p.ready());
        assert!(render(&p, 100).iter().all(|x| *x == 0.0));
    }

    #[test]
    fn a_beep_needs_its_own_side_and_one_stopped_never_comes_back() {
        // SAFETY: a player with no stream, freed by Drop.
        let handle = unsafe { lantern_player_offline() };
        if handle.is_null() {
            return; // built without PipeWire's headers
        }
        let mut p = Player { handle };
        // SAFETY: our own handle and valid C strings.
        let tell = |what: u8, id, from, to, name: &std::ffi::CStr| unsafe { lantern_player_tell(handle, what as c_char, id, from, to, name.as_ptr()) };
        tell(b't', 0, 0, 0, c"beacn");
        tell(b'n', 2, 0, 0, c"beacn");
        tell(b'p', 30, 7, 0, c"");
        tell(b'p', 31, 7, 0, c"");
        tell(b'p', 32, 9, 0, c"");
        assert_eq!(tell(b'l', 40, 7, 2, c"30"), 0, "the right side has no link");
        assert_eq!(tell(b'l', 41, 7, 2, c"31"), 1);
        p.play(&[0.5; 2000], false);
        assert!(render(&p, 100).iter().all(|x| *x == 0.5));
        // The right side goes; the beep is stopped; then it's back.
        assert_eq!(tell(b'r', 41, 0, 0, c""), 0);
        p.stop();
        render(&p, 100);
        assert_eq!(tell(b'l', 42, 7, 2, c"31"), 1);
        assert!(render(&p, 100).iter().all(|x| *x == 0.0), "none of the old beep");
        assert!(!p.busy());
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
        let mut hear = Capture::opened("pretend_headphones", true);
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
        let place = |p: &Player| {
            let mut out = vec![0u8; 1000];
            // SAFETY: `out` holds that many bytes; the text ends with a NUL.
            unsafe { lantern_player_where(p.handle, out.as_mut_ptr().cast(), out.len()) };
            String::from_utf8_lossy(&out).trim_end_matches('\0').to_string()
        };
        // Until this player ends: how long it took, and the loudest thing
        // heard in the pretend headphones meanwhile.
        let mut until_over = |p: &Player| {
            let (began, mut loudest) = (std::time::Instant::now(), 0i32);
            while p.alive() && began.elapsed().as_secs() < 6 {
                while let Some(b) = hear.take_block() {
                    loudest = b.iter().map(|s| (*s as i32).abs()).fold(loudest, i32::max);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            (began.elapsed(), loudest)
        };
        assert!(p.ready());
        println!("PLAYER on its output: {}", place(&p));
        drop(p);
        // An output that isn't there: the stream ends, and nothing is heard
        // on another one, wherever the session manager puts it.
        let mut missing = Player::new("not_there", "Lantern Audio test").expect("a stream is made");
        missing.play(&beep(true, 1000.0, -20.0), true);
        std::thread::sleep(std::time::Duration::from_millis(1000));
        println!("PLAYER missing output after 1 s: {}", place(&missing));
        assert!(!missing.ready(), "it should know that nobody hears it: {}", place(&missing));
        let (took, loudest) = until_over(&missing);
        println!("PLAYER missing output: over after {took:?} more, heard elsewhere {loudest}: {}", place(&missing));
        assert!(!missing.alive(), "a player with no output should end: {}", place(&missing));
        assert!(loudest < 4, "heard on another output ({loudest}): {}", place(&missing));
        drop(missing);
        // An output that's unplugged while it plays.
        use crate::sound_graph::{Real, Tools, parse};
        let run = |args: &[&str]| std::process::Command::new("pw-cli").args(args).output().map(|o| o.status.success()).unwrap_or(false);
        let made = run(&["create-node", "adapter", "{ factory.name = support.null-audio-sink node.name = pretend_unplugged media.class = Audio/Sink object.linger = true audio.position = [ FL FR ] }"]);
        std::thread::sleep(std::time::Duration::from_millis(1000));
        let node = || parse(&Real::default().dump().unwrap_or_default()).by_name("pretend_unplugged").map(|n| n.id);
        let id = node().unwrap_or_else(|| panic!("the output to unplug wasn't made (pw-cli said {made})"));
        let mut p = Player::new("pretend_unplugged", "Lantern Audio test").expect("a stream is made");
        p.play(&beep(true, 1000.0, -20.0), true);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let (before, playing) = (place(&p), p.alive());
        // (Asks again if PipeWire missed it.)
        for _ in 0..10 {
            run(&["destroy", &id.to_string()]);
            std::thread::sleep(std::time::Duration::from_millis(100));
            if node().is_none() {
                break;
            }
        }
        let (took, loudest) = until_over(&p);
        println!("PLAYER unplugged: before [{before}], over after {took:?}, heard elsewhere {loudest}: {}", place(&p));
        assert!(playing && before.contains("let out: yes"), "it should play until it's unplugged: {before}");
        assert!(!p.alive() && took.as_millis() < 2500, "it should end when unplugged ({took:?}): {}", place(&p));
        assert!(loudest < 4, "heard on another output ({loudest}): {}", place(&p));
        println!("PLAYER PASSED");
    }
}

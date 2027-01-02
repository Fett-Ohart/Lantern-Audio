// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! On PawOS "All sound" is the PC's own volume: the one in its volume panel
//! and of the keyboard's volume keys. Move one and the other follows
//! (qml/PcVolume.qml). So Your mix plays at full level there
//! (src/paw_sound.rs) and the sound card makes it louder or quieter, once.
//!
//! A thread of its own looks five times a second, because a card can take a
//! moment to answer.
#![cfg_attr(not(windows), allow(dead_code))]

use std::time::{Duration, Instant};

/// How long a hand has to rest before a card that only knows a few steps
/// says which one it took.
const REST: Duration = Duration::from_millis(700);
const SAME: f32 = 0.004;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volume {
    pub level: f32,
    pub muted: bool,
}

/// Who moved it last, and what the window should show.
#[derive(Debug, Default)]
pub struct Watch {
    /// What the window asked for and the card hasn't heard yet.
    wanted: Option<Volume>,
    /// How the card answered last, and what it was told then.
    seen: Option<Volume>,
    told: Option<(Volume, Instant)>,
    /// Goes up whenever the window should take over `seen`.
    turn: u32,
}

impl Watch {
    pub fn want(&mut self, v: Volume) {
        self.wanted = Some(v);
    }
    /// One look at the card through `card`, which sets it first if told to.
    pub fn look(&mut self, now: Instant, wanted: Option<Volume>, is: Option<Volume>) {
        let Some(is) = is else {
            self.seen = None;
            return;
        };
        if let Some(w) = wanted {
            self.told = Some((w, now));
            self.seen = Some(is);
            return;
        }
        let other = |a: Volume, b: Volume| (a.level - b.level).abs() > SAME || a.muted != b.muted;
        let moved = self.seen.is_none_or(|s| other(s, is));
        let settled = self.told.is_some_and(|(w, at)| now.duration_since(at) >= REST && other(w, is));
        if moved || settled {
            self.turn += 1;
        }
        if moved || self.told.is_some_and(|(_, at)| now.duration_since(at) >= REST) {
            self.told = None;
        }
        self.seen = Some(is);
    }
    /// {turn, level, muted}, or {} while there's no sound card.
    fn state(&self) -> String {
        self.seen.filter(|_| self.turn > 0).map_or_else(|| "{}".into(), |v| serde_json::json!({ "turn": self.turn, "level": v.level, "muted": v.muted }).to_string())
    }
}

#[cfg(windows)]
mod real {
    use super::*;
    use std::sync::{Mutex, MutexGuard, Once};

    #[link(name = "winmm")]
    unsafe extern "C" {}
    unsafe extern "C" {
        fn lantern_pc_volume(set: bool, level: *mut f32, muted: *mut bool) -> bool;
    }

    static WATCH: Mutex<Watch> = Mutex::new(Watch { wanted: None, seen: None, told: None, turn: 0 });
    fn watch() -> MutexGuard<'static, Watch> {
        WATCH.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run() {
        loop {
            let wanted = watch().wanted.take();
            let mut v = wanted.unwrap_or(Volume { level: 0.0, muted: false });
            // SAFETY: two values of our own, only used during the call.
            let there = unsafe { lantern_pc_volume(wanted.is_some(), &mut v.level, &mut v.muted) };
            watch().look(Instant::now(), wanted, there.then_some(v));
            std::thread::sleep(Duration::from_millis(if wanted.is_some() { 40 } else { 200 }));
        }
    }

    pub fn state() -> String {
        static START: Once = Once::new();
        START.call_once(|| {
            if let Err(e) = std::thread::Builder::new().name("lantern-pc-volume".into()).spawn(run) {
                log::warn!("the PC's volume: {e}");
            }
        });
        watch().state()
    }
    pub fn set(level: f32, muted: bool) {
        if level.is_finite() {
            watch().want(Volume { level: level.clamp(0.0, 1.0), muted });
        }
    }
}
#[cfg(windows)]
pub use real::{set, state};

#[cfg(not(windows))]
pub fn state() -> String {
    "{}".into()
}
#[cfg(not(windows))]
pub fn set(_: f32, _: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(level: f32) -> Volume {
        Volume { level, muted: false }
    }

    #[test]
    fn the_window_follows_the_pc_but_not_itself() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut w = Watch::default();
        assert_eq!(w.state(), "{}");
        w.look(at(0), None, Some(v(0.79)));
        assert_eq!(w.turn, 1, "the PC's own counts at the start");
        w.look(at(200), None, Some(v(0.79)));
        assert_eq!(w.turn, 1);
        // Moved in the window; the card only knows steps.
        w.look(at(400), Some(v(0.5)), Some(v(0.51)));
        w.look(at(600), None, Some(v(0.51)));
        assert_eq!(w.turn, 1, "not pulled back under the hand");
        w.look(at(1200), None, Some(v(0.51)));
        assert_eq!(w.turn, 2, "then shows what the card took");
        w.look(at(2200), None, Some(v(0.51)));
        assert_eq!(w.turn, 2);
        // The volume keys.
        w.look(at(2400), None, Some(v(0.6)));
        assert_eq!(w.turn, 3);
        w.look(at(2600), None, Some(Volume { level: 0.6, muted: true }));
        assert_eq!(w.turn, 4);
        // A headset was plugged in: its own volume counts.
        w.look(at(2800), None, None);
        assert_eq!(w.state(), "{}");
        w.look(at(3000), None, Some(v(0.3)));
        assert_eq!(w.turn, 5);
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The little scene a Mix or Mix Create greets you with when Lantern Audio
//! takes over its screen: a small flame flickers, our lantern drops in,
//! gulps it down, lights up, and fades into the mixer.
//!
//! It's sent like every other picture (see [`crate::mix_deck`]). The
//! device's own start-up picture and its firmware have nothing to do with
//! it. Knobs, buttons and sound don't wait for it, and the first knob or
//! button ends it.
//!
//! This file keeps the time; what the scene looks like at each moment is in
//! cpp/mix_screen.cpp.

use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// How long the scene is, and when the mixer starts to come through (the
/// drawing in cpp/mix_screen.cpp is done by then).
const LENGTH: Duration = Duration::from_millis(2400);
const MIXER_FROM: Duration = Duration::from_millis(2100);
/// A new picture this often. It's one picture at a time, so still fewer than
/// the level meters send (four, ten times a second).
const FRAME: Duration = Duration::from_millis(50);
/// The mixer comes through in bigger steps, since all of the screen changes.
const MIXER_FRAME: Duration = Duration::from_millis(100);
/// The most one look moves the scene on: when the computer is busy (starting
/// up, say), it waits instead of jumping ahead.
const MOST: Duration = Duration::from_millis(120);
/// However slow the computer is, the mixer shows after this.
const LONGEST: Duration = Duration::from_millis(4000);
/// A device back this soon was only away for a moment (a loose plug, or the
/// computer slept), and isn't greeted again.
pub const SHORT_BREAK: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
pub struct Greeting {
    /// How far the scene is, and the moment of it that's on the screen.
    at: Duration,
    shown: Duration,
    /// When it began, and when it was last looked at.
    began: Option<(Instant, Instant)>,
}

impl Greeting {
    /// Move on. `busy` is true while the device still has pictures waiting:
    /// then it keeps the one it has, and a slow screen shows fewer of them.
    /// False when it's over.
    pub fn go_on(&mut self, now: Instant, busy: bool) -> bool {
        let (first, last) = self.began.unwrap_or((now, now));
        self.began = Some((first, now));
        self.at += now.saturating_duration_since(last).min(MOST);
        if self.at >= LENGTH || now.saturating_duration_since(first) >= LONGEST {
            return false;
        }
        let every = if self.at >= MIXER_FROM { MIXER_FRAME } else { FRAME };
        let frame = every * (self.at.as_millis() / every.as_millis()) as u32;
        if !busy {
            self.shown = frame;
        }
        true
    }

    /// How far the mixer has come through, in percent.
    fn mixer(&self) -> u32 {
        let steps = (LENGTH - MIXER_FROM).as_millis() / MIXER_FRAME.as_millis() + 1;
        let step = if self.shown < MIXER_FROM { 0 } else { (self.shown - MIXER_FROM).as_millis() / MIXER_FRAME.as_millis() + 1 };
        (100 * step / steps) as u32
    }

    /// The five parts of the screen as cpp/mix_screen.cpp needs them, from
    /// the mixer's own. The third is None: it's in the wide second one. The
    /// others only change while the mixer comes through.
    pub fn over(&self, parts: [Value; 5]) -> [Option<Value>; 5] {
        let mixer = self.mixer();
        let [a, left, right, d, foot] = parts;
        let faint = |mut v: Value| {
            v["mixer"] = json!(mixer);
            Some(v)
        };
        // The mixer isn't drawn under the scene until it's needed.
        let under = if mixer > 0 { json!([left, right]) } else { Value::Null };
        let scene = json!({ "kind": "greeting", "at": self.shown.as_millis() as u64, "mixer": mixer, "under": under, "pal": left["pal"] });
        [faint(a), Some(scene), None, faint(d), faint(foot)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two middle columns as one picture.
    const WIDE: usize = 1;

    fn parts() -> [Value; 5] {
        std::array::from_fn(|i| json!({ "kind": "column", "name": i, "pal": {} }))
    }

    #[test]
    fn it_plays_through_fades_and_ends() {
        let t = Instant::now();
        let mut g = Greeting::default();
        let mut seen: Vec<[Option<Value>; 5]> = Vec::new();
        let mut pictures = 0;
        let mut now = t;
        while g.go_on(now, false) {
            let p = g.over(parts());
            if let Some(last) = seen.last() {
                pictures += p.iter().zip(last).filter(|(a, b)| a != b).count();
            }
            seen.push(p);
            now += Duration::from_millis(10);
        }
        assert!(now - t <= Duration::from_millis(2500), "{:?}", now - t);
        assert_eq!(seen[0][0].as_ref().unwrap()["mixer"], 0, "starts without the mixer");
        let mixers: Vec<u64> = seen.iter().map(|p| p[WIDE].as_ref().unwrap()["mixer"].as_u64().unwrap()).collect();
        assert!(mixers.is_sorted() && mixers.last() == Some(&75), "{mixers:?}");
        assert!(seen.iter().all(|p| p[2].is_none()));
        // The outer parts stay the same until the mixer comes through.
        let still = seen.iter().take_while(|p| p[WIDE].as_ref().unwrap()["mixer"] == 0).count();
        assert!(seen[..still].iter().all(|p| p[0] == seen[0][0] && p[4] == seen[0][4]));
        // Fewer pictures than the meters send in that time.
        assert!(pictures < 24 * 4, "{pictures}");
    }

    #[test]
    fn a_slow_screen_gets_fewer_pictures_and_a_busy_computer_loses_nothing() {
        let t = Instant::now();
        let mut g = Greeting::default();
        assert!(g.go_on(t, false) && g.go_on(t + FRAME, true));
        assert_eq!(g.shown, Duration::ZERO, "the device hasn't taken the last pictures yet");
        assert!(g.go_on(t + FRAME * 2, false));
        assert_eq!(g.shown, FRAME * 2, "then it's on time again");
        // The window took a whole second to open.
        assert!(g.go_on(t + Duration::from_millis(1100), false));
        assert_eq!(g.shown, Duration::from_millis(200));
        assert!(!g.go_on(t + LONGEST, true), "but never longer than this");
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Looking after the listener's ears while the headphone EQ changes.
//!
//! Two rules, the same two limits the official app uses:
//!
//! - a band turned up past [`BOOST_WARN_DB`] by hand gets a short note,
//!   because a big boost makes the headphones louder overall;
//! - with a separate EQ per ear, the same band is never more than
//!   [`EAR_GAP_DB`] apart between the ears.
//!
//! This file only knows which settings those are and works out the numbers;
//! `src/hub.rs` puts them on the device.

/// Turning a headphone EQ band up past this by hand shows a note.
pub const BOOST_WARN_DB: f64 = 6.0;
/// The most the same band may differ between the left and right ear.
pub const EAR_GAP_DB: f64 = 4.0;

pub const LINKED: &str = "headphones.eq.linked";
const LEFT: &str = "headphones.eq.left.band";
const RIGHT: &str = "headphones.eq.right.band";

/// A setting of one ear's EQ band: which ear, which band (1 to 9), and what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EarBand<'a> {
    pub left: bool,
    pub band: usize,
    pub what: &'a str,
}

/// Take a key like `headphones.eq.left.band3.gain` apart.
pub fn ear_band(key: &str) -> Option<EarBand<'_>> {
    let (left, rest) = match key.strip_prefix(LEFT) {
        Some(r) => (true, r),
        None => (false, key.strip_prefix(RIGHT)?),
    };
    let (n, what) = rest.split_once('.')?;
    let band = n.parse().ok().filter(|n| (1..=crate::schema::EQ_BANDS).contains(n))?;
    Some(EarBand { left, band, what })
}

/// The key for one ear's band.
pub fn ear_key(left: bool, band: usize, what: &str) -> String {
    format!("{}{band}.{what}", if left { LEFT } else { RIGHT })
}

/// True for a setting that makes part of the headphone sound louder as it
/// goes up (newer firmware's band gains, older firmware's three tones).
pub fn is_headphone_gain(key: &str) -> bool {
    ear_band(key).is_some_and(|b| b.what == "gain")
        || matches!(key, "headphones.eq.bass.amount" | "headphones.eq.mids.amount" | "headphones.eq.treble.amount")
}

/// True when a change by hand from `before` to `after` crosses the point
/// where a note about loudness is due.
pub fn big_boost(key: &str, before: f64, after: f64) -> bool {
    is_headphone_gain(key) && after > BOOST_WARN_DB && after > before
}

/// One ear's band as it sounds: what it adds, and whether its gain can be
/// moved (it's on, and its shape has a gain).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sounding {
    pub gain: f64,
    pub movable: bool,
}

impl Sounding {
    /// `shape` is the band's shape number: bell and the shelves (4 to 6)
    /// have a gain, the cuts and the notch don't.
    pub fn new(on: f64, shape: f64, gain: f64) -> Self {
        let movable = on > 0.5 && (4.0..=6.0).contains(&shape);
        Self { gain: if movable { gain } else { 0.0 }, movable }
    }
}

/// Bring two ears' bands within [`EAR_GAP_DB`]. `kept` is the ear that was
/// just changed: the other one follows it. When the other ear's band has
/// nothing to move (off, or a cut), the changed one is held back instead.
/// Gives the new gain for (kept, other), `None` where nothing changes.
pub fn close_gap(kept: Sounding, other: Sounding) -> (Option<f64>, Option<f64>) {
    let toward = |fixed: f64, moving: f64| moving.clamp(fixed - EAR_GAP_DB, fixed + EAR_GAP_DB);
    if (kept.gain - other.gain).abs() <= EAR_GAP_DB + 1e-9 {
        (None, None)
    } else if other.movable {
        (None, Some(toward(kept.gain, other.gain)))
    } else {
        (Some(toward(other.gain, kept.gain)), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_come_apart_and_go_back_together() {
        for left in [true, false] {
            for band in 1..=9 {
                let k = ear_key(left, band, "gain");
                assert_eq!(ear_band(&k), Some(EarBand { left, band, what: "gain" }));
                assert!(crate::schema::spec(&k).is_some(), "{k} is a real setting");
                assert!(is_headphone_gain(&k));
            }
        }
        for k in ["eq.band1.gain", "headphones.eq.left.band0.gain", "headphones.eq.left.band10.gain", "headphones.eq.linked", "headphones.eq.left.band.gain"] {
            assert_eq!(ear_band(k), None, "{k}");
        }
        assert!(!is_headphone_gain("headphones.eq.left.band1.freq"));
        assert!(!is_headphone_gain("eq.band1.gain"), "the mic's own EQ isn't in the headphones");
        assert!(is_headphone_gain("headphones.eq.bass.amount"));
        assert!(crate::schema::spec(LINKED).is_some());
    }

    #[test]
    fn a_note_is_due_only_past_six_and_going_up() {
        let k = "headphones.eq.left.band2.gain";
        assert!(!big_boost(k, 0.0, 6.0));
        assert!(big_boost(k, 0.0, 6.1));
        assert!(big_boost(k, 6.1, 7.0));
        assert!(!big_boost(k, 12.0, 8.0), "turning it down is fine");
        assert!(!big_boost("eq.band2.gain", 0.0, 12.0));
    }

    #[test]
    fn the_other_ear_follows_and_never_ends_more_than_four_apart() {
        let on = |g| Sounding::new(1.0, 4.0, g);
        assert_eq!(close_gap(on(4.0), on(0.0)), (None, None));
        assert_eq!(close_gap(on(12.0), on(0.0)), (None, Some(8.0)));
        assert_eq!(close_gap(on(-6.0), on(3.0)), (None, Some(-2.0)));
        let off = Sounding::new(0.0, 4.0, 9.0);
        assert_eq!(off, Sounding { gain: 0.0, movable: false }, "a band that's off adds nothing");
        assert_eq!(close_gap(on(12.0), off), (Some(4.0), None));
        assert_eq!(close_gap(off, on(12.0)), (None, Some(4.0)));
        assert_eq!(Sounding::new(1.0, 2.0, 12.0).gain, 0.0, "a low cut has no gain");
        assert_eq!(close_gap(off, off), (None, None));
    }
}

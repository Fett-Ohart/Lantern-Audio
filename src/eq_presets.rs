// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Ready-made EQs: starting points for the headphones and for your voice.
//!
//! Every curve here is our own, put together from everyday EQ know-how (cut
//! the mud round 300 Hz, lift 3 to 5 kHz for clear words, and so on). They
//! are starting points to change by ear, not a target anyone measured.
//!
//! The headphone ones all share one layout ([`HEADPHONE_BANDS`]), so a
//! hearing profile (`src/ear_tuning.rs`) can be added on top band by band.

use crate::schema::EQ_BANDS;

/// One band: shape (see `schema::EQ_TYPES`), frequency, gain and width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub shape: f64,
    pub freq: f64,
    pub gain: f64,
    pub q: f64,
}

const LOW_CUT: f64 = 2.0;
const BELL: f64 = 4.0;
const LOW_SHELF: f64 = 5.0;
const HIGH_SHELF: f64 = 6.0;

/// Which EQ a preset is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum For {
    /// What you hear in the headphones (both ears).
    Headphones,
    /// Your voice, as others hear it.
    Voice,
}

impl For {
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "headphones" => Some(For::Headphones),
            "voice" => Some(For::Voice),
            _ => None,
        }
    }

    pub fn presets(self) -> &'static [Preset] {
        match self {
            For::Headphones => HEADPHONES,
            For::Voice => VOICE,
        }
    }

    pub fn find(self, name: &str) -> Option<&'static Preset> {
        self.presets().iter().find(|p| p.name == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub name: &'static str,
    /// One plain sentence on what it's for.
    pub about: &'static str,
    pub bands: [Band; EQ_BANDS],
}

/// Frequency of each headphone band: about an octave apart.
pub const HEADPHONE_BANDS: [f64; EQ_BANDS] = [60.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 14000.0];

/// A headphone EQ in the shared layout with these gains.
pub const fn headphone_curve(gains: [f64; EQ_BANDS]) -> [Band; EQ_BANDS] {
    let mut out = [Band { shape: BELL, freq: 0.0, gain: 0.0, q: 1.0 }; EQ_BANDS];
    let mut i = 0;
    while i < EQ_BANDS {
        out[i].freq = HEADPHONE_BANDS[i];
        out[i].gain = gains[i];
        i += 1;
    }
    out[0].shape = LOW_SHELF;
    out[0].q = 0.71;
    out[EQ_BANDS - 1].shape = HIGH_SHELF;
    out[EQ_BANDS - 1].q = 0.71;
    out
}

/// The headphone presets. None lifts a band past +5 dB, so picking one
/// never makes a sound jump far (and gains rise a little at a time anyway).
static HEADPHONES: &[Preset] = &[
    Preset { name: "Flat", about: "No changes: your headphones as they are.", bands: headphone_curve([0.0; EQ_BANDS]) },
    Preset { name: "More bass", about: "Deeper, fuller lows.", bands: headphone_curve([5.0, 3.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]) },
    Preset { name: "Less bass", about: "Lighter lows, so voices stand out more.", bands: headphone_curve([-6.0, -4.0, -1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]) },
    Preset { name: "Clear speech", about: "For podcasts, calls and voice chat.", bands: headphone_curve([-3.0, -2.0, -2.0, -0.5, 1.0, 2.5, 3.0, 1.0, 0.0]) },
    Preset { name: "Brighter highs", about: "Lifts high sounds, for detail you might be missing.", bands: headphone_curve([0.0, -0.5, -1.5, -1.0, 0.0, 1.5, 3.0, 4.0, 4.0]) },
    Preset { name: "Games", about: "Brings out footsteps and other small sounds.", bands: headphone_curve([-2.0, -1.5, -1.0, 0.0, 1.0, 3.0, 3.5, 1.5, 0.0]) },
    Preset { name: "Music", about: "A little more low and high, a little less middle.", bands: headphone_curve([2.5, 1.5, -0.5, -1.0, 0.0, 0.5, 1.0, 1.5, 2.0]) },
    Preset { name: "Movies", about: "Bigger lows, with speech still clear.", bands: headphone_curve([3.0, 2.0, 0.0, 0.5, 1.5, 1.5, 1.0, 0.5, 0.0]) },
];

const fn v(cut: f64, bells: [(f64, f64, f64); 7], air: (f64, f64)) -> [Band; EQ_BANDS] {
    let mut out = [Band { shape: LOW_CUT, freq: cut, gain: 0.0, q: 0.71 }; EQ_BANDS];
    let mut i = 0;
    while i < 7 {
        let (freq, gain, q) = bells[i];
        out[i + 1] = Band { shape: BELL, freq, gain, q };
        i += 1;
    }
    out[EQ_BANDS - 1] = Band { shape: HIGH_SHELF, freq: air.0, gain: air.1, q: 0.71 };
    out
}

/// The voice presets: a low cut (rumble and desk bumps), seven bells and a
/// gentle top shelf.
static VOICE: &[Preset] = &[
    Preset {
        name: "Natural",
        about: "Your voice as it is, with rumble taken out.",
        bands: v(80.0, [(160.0, 0.0, 0.71), (315.0, 0.0, 0.71), (630.0, 0.0, 0.71), (1250.0, 0.0, 0.71), (2500.0, 0.0, 0.71), (5000.0, 0.0, 0.71), (8000.0, 0.0, 0.71)], (12000.0, 0.0)),
    },
    Preset {
        name: "Deeper voice",
        about: "Less boom and clearer words, for a low voice.",
        bands: v(70.0, [(140.0, -2.0, 1.0), (300.0, -3.0, 1.2), (600.0, -1.0, 1.0), (1500.0, 0.5, 1.0), (3500.0, 3.0, 0.9), (5500.0, 1.5, 1.0), (8000.0, 0.0, 1.0)], (11000.0, 2.0)),
    },
    Preset {
        name: "Middle voice",
        about: "A bit of body and a bit of clarity.",
        bands: v(85.0, [(170.0, 1.0, 1.0), (350.0, -2.5, 1.2), (700.0, -0.5, 1.0), (1500.0, 0.0, 1.0), (3000.0, 2.0, 0.9), (6000.0, 1.5, 1.0), (8000.0, 0.0, 1.0)], (12000.0, 1.5)),
    },
    Preset {
        name: "Higher voice",
        about: "More body and softer edges, for a high voice.",
        bands: v(110.0, [(220.0, 2.0, 0.9), (450.0, -2.0, 1.2), (900.0, 0.0, 1.0), (1800.0, 0.5, 1.0), (3200.0, -1.5, 1.4), (5000.0, 1.5, 1.0), (8000.0, 0.0, 1.0)], (12000.0, 1.5)),
    },
    Preset {
        name: "Radio",
        about: "Big lows and crisp highs, like a radio host.",
        bands: v(60.0, [(110.0, 3.0, 0.9), (350.0, -3.0, 1.1), (700.0, -1.0, 1.0), (1500.0, 0.0, 1.0), (4000.0, 3.0, 0.8), (6500.0, 1.0, 1.0), (8000.0, 0.0, 1.0)], (10000.0, 2.5)),
    },
    Preset {
        name: "Warm",
        about: "Soft and close, with gentler highs.",
        bands: v(70.0, [(180.0, 2.5, 0.8), (320.0, 0.5, 1.0), (600.0, -1.0, 1.0), (1500.0, 0.0, 1.0), (3000.0, 0.5, 1.0), (5500.0, -1.5, 1.0), (8000.0, -1.0, 1.0)], (11000.0, -2.0)),
    },
    Preset {
        name: "Crisp",
        about: "Bright and clear, to cut through music or games.",
        bands: v(90.0, [(200.0, -2.0, 1.0), (400.0, -2.0, 1.1), (800.0, 0.0, 1.0), (2500.0, 2.0, 1.0), (5000.0, 3.5, 0.9), (6500.0, 0.0, 1.0), (8000.0, 0.0, 1.0)], (11000.0, 3.0)),
    },
];

/// The nearest bass, mids and treble (older firmware) to a headphone curve.
pub fn as_tones(bands: &[Band; EQ_BANDS]) -> [f64; 3] {
    let mean = |r: std::ops::Range<usize>| {
        let n = r.len() as f64;
        let m = bands[r].iter().map(|b| b.gain).sum::<f64>() / n;
        (m * 2.0).round() / 2.0
    };
    [mean(0..2), mean(3..6), mean(6..EQ_BANDS)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{EQ_TYPES, spec};

    #[test]
    fn every_preset_fits_the_settings_it_goes_into() {
        for which in [For::Headphones, For::Voice] {
            let prefix = if which == For::Voice { "eq" } else { "headphones.eq.left" };
            for p in which.presets() {
                for (i, b) in p.bands.iter().enumerate() {
                    for (what, x) in [("type", b.shape), ("freq", b.freq), ("gain", b.gain), ("q", b.q)] {
                        let s = spec(&format!("{prefix}.band{}.{what}", i + 1)).unwrap();
                        assert_eq!(s.validate(x), Ok(x), "{} band {} {what}", p.name, i + 1);
                    }
                }
                assert!(p.bands.windows(2).all(|w| w[0].freq < w[1].freq), "{}: bands go from low to high", p.name);
                assert!(!p.about.is_empty() && p.about.ends_with('.'));
            }
            let mut names: Vec<_> = which.presets().iter().map(|p| p.name).collect();
            let n = names.len();
            names.sort();
            names.dedup();
            assert_eq!(names.len(), n, "names are different");
        }
        assert_eq!(EQ_TYPES[LOW_CUT as usize], "Low cut");
        assert_eq!(EQ_TYPES[BELL as usize], "Bell");
        assert_eq!(EQ_TYPES[LOW_SHELF as usize], "Low shelf");
        assert_eq!(EQ_TYPES[HIGH_SHELF as usize], "High shelf");
    }

    #[test]
    fn no_headphone_preset_is_a_big_boost() {
        for p in HEADPHONES {
            assert!(p.bands.iter().all(|b| b.gain <= 5.0), "{}", p.name);
            assert!(p.bands.iter().zip(HEADPHONE_BANDS).all(|(b, f)| b.freq == f), "{} uses the shared layout", p.name);
        }
        assert!(HEADPHONES[0].bands.iter().all(|b| b.gain == 0.0), "Flat is flat");
    }

    #[test]
    fn older_firmware_gets_the_nearest_tones() {
        let t = |n| as_tones(&For::Headphones.find(n).unwrap().bands);
        assert_eq!(t("Flat"), [0.0; 3]);
        assert_eq!(t("More bass"), [4.5, 0.0, 0.0]);
        assert_eq!(t("Less bass"), [-5.0, 0.0, 0.0]);
        let speech = t("Clear speech");
        assert!(speech[0] < 0.0 && speech[1] > 0.0 && speech[2] > 0.0, "{speech:?}");
        for p in HEADPHONES {
            for x in as_tones(&p.bands) {
                assert_eq!(spec("headphones.eq.bass.amount").unwrap().validate(x), Ok(x));
            }
        }
    }
}

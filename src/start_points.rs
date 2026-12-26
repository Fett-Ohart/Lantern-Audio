// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Starting points for a voice: a whole set of Mic settings in one press,
//! for someone who wants to begin again.
//!
//! None of these is a factory reset: nobody outside Beacn knows what a
//! brand-new Mic holds, so the words never say "factory".
//! What the person had is kept first (`Hub::use_start_point`), so one press
//! brings it back.
//!
//! Only what other people hear is in here. How loud things are in the
//! person's own headphones, the lights and the mute stay as they are.

use crate::device_api::DeviceKind;

/// One starting point.
pub struct StartPoint {
    pub code: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    values: &'static [(&'static str, f64)],
}

/// The parts any starting point can share, our own choice: an EQ that only
/// cuts the rumble below a voice, a gentle gate, a medium compressor, a little
/// taming of sharp S sounds, and no effects.
const SHARED: &[(&str, f64)] = &[
    ("eq.band1.type", 2.0),
    ("eq.band1.freq", 80.0),
    ("eq.band1.q", 0.7),
    ("eq.band1.on", 1.0),
    ("eq.band2.on", 0.0),
    ("eq.band3.on", 0.0),
    ("eq.band4.on", 0.0),
    ("eq.band5.on", 0.0),
    ("eq.band6.on", 0.0),
    ("eq.band7.on", 0.0),
    ("eq.band8.on", 0.0),
    ("eq.band9.on", 0.0),
    ("gate.on", 1.0),
    ("gate.threshold", -55.0),
    ("gate.ratio", 2.0),
    ("gate.attack", 5.0),
    ("gate.release", 200.0),
    ("compressor.on", 1.0),
    ("compressor.ratio", 4.0),
    ("compressor.attack", 10.0),
    ("compressor.release", 200.0),
    ("deesser.on", 1.0),
    ("deesser.amount", 20.0),
    ("exciter.on", 0.0),
    ("bass.on", 0.0),
    ("subwoofer.on", 0.0),
    ("suppressor.on", 1.0),
];

/// For a Mic. A Studio takes any microphone, so no set of numbers suits it.
static MIC: [StartPoint; 1] = [
    // Gain, threshold, make-up and noise removal were found by ear and by
    // measuring on a real Mic, Dec 25 2026. The whole set and its Undo
    // were tried on that Mic the same evening.
    StartPoint {
        code: "lantern",
        label: "Lantern's suggestion",
        about: "Louder and steadier, with a plain equaliser and no effects. Good for a quiet voice.",
        values: &[
            ("mic.gain", 16.0),
            ("mic.output_gain", 5.0),
            ("compressor.threshold", -28.0),
            ("compressor.makeup", 10.0),
            ("suppressor.amount", 70.0),
        ],
    },
];

impl StartPoint {
    /// Every setting it sets, quiet parts first.
    pub fn values(&self) -> impl Iterator<Item = (&'static str, f64)> + '_ {
        SHARED.iter().chain(self.values).copied()
    }
}

pub fn all(kind: DeviceKind) -> &'static [StartPoint] {
    if kind == DeviceKind::Mic { &MIC } else { &[] }
}

pub fn find(kind: DeviceKind, code: &str) -> Option<&'static StartPoint> {
    all(kind).iter().find(|p| p.code == code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::spec_for;

    #[test]
    fn every_value_fits_the_mic() {
        for p in all(DeviceKind::Mic) {
            let mut seen = std::collections::HashSet::new();
            for (k, v) in p.values() {
                let s = spec_for(DeviceKind::Mic, k).unwrap_or_else(|| panic!("{k}"));
                let kept = s.validate(v).unwrap_or_else(|e| panic!("{k}: {e:?}"));
                assert!((kept - v).abs() < 1e-9, "{}: {k} {v} became {kept}", p.code);
                assert!(seen.insert(k), "{k} twice");
            }
        }
        assert!(all(DeviceKind::Studio).is_empty(), "a Studio's microphone could be anything");
    }

    #[test]
    fn the_headphones_lights_and_mute_are_left_alone_and_nothing_says_factory() {
        for p in all(DeviceKind::Mic) {
            assert!(p.values().all(|(k, _)| !k.starts_with("headphones.") && !k.starts_with("light.") && k != "mic.mute" && !k.ends_with(".mode")));
            assert!(!format!("{} {}", p.label, p.about).to_lowercase().contains("factory"));
        }
    }
}

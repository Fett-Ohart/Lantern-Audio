// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Every setting a device has: its key, label, range and default.
//!
//! The screens look settings up here by key, so a control always knows its
//! range and units, and the tests check that every key a screen uses exists.
//! Labels are our own wording. Ranges are sensible working ranges for the
//! foundation; when the real hardware backend arrives, each key gets mapped
//! to the device's own message and the ranges are checked against it.

use crate::device_api::{DeviceError, DeviceKind};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpecKind {
    /// A number between `min` and `max`, in steps of `step` (0 = any value).
    Float { min: f64, max: f64, step: f64, unit: &'static str },
    /// Off (0) or on (1).
    Bool,
    /// One of a list of options, stored as the option's index.
    Choice(&'static [&'static str]),
    /// A colour as `0xRRGGBB`.
    Color,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingSpec {
    pub key: &'static str,
    pub label: &'static str,
    /// The section of a page the setting belongs to (for example "compressor").
    pub group: &'static str,
    pub kind: SpecKind,
    pub default: f64,
}

impl SettingSpec {
    /// Check a value for this setting. Returns the value to store (snapped to
    /// the step), or `OutOfRange`.
    pub fn validate(&self, v: f64) -> Result<f64, DeviceError> {
        let bad = || DeviceError::OutOfRange { key: self.key.to_string(), value: v };
        if !v.is_finite() {
            return Err(bad());
        }
        match self.kind {
            SpecKind::Float { min, max, step, .. } => {
                if v < min || v > max {
                    return Err(bad());
                }
                if step > 0.0 {
                    let snapped = min + ((v - min) / step).round() * step;
                    // Round away float noise so values read back exactly.
                    let snapped = (snapped * 1e6).round() / 1e6;
                    Ok(snapped.clamp(min, max))
                } else {
                    Ok(v)
                }
            }
            SpecKind::Bool => (v == 0.0 || v == 1.0).then_some(v).ok_or_else(bad),
            SpecKind::Choice(opts) => {
                (v.fract() == 0.0 && v >= 0.0 && (v as usize) < opts.len()).then_some(v).ok_or_else(bad)
            }
            SpecKind::Color => (v.fract() == 0.0 && (0.0..=16_777_215.0).contains(&v)).then_some(v).ok_or_else(bad),
        }
    }

    /// The spec as JSON for the window.
    pub fn to_json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({
            "key": self.key, "label": self.label, "group": self.group, "default": self.default,
        });
        let o = j.as_object_mut().unwrap();
        match self.kind {
            SpecKind::Float { min, max, step, unit } => {
                o.insert("type".into(), "float".into());
                o.insert("min".into(), min.into());
                o.insert("max".into(), max.into());
                o.insert("step".into(), step.into());
                o.insert("unit".into(), unit.into());
            }
            SpecKind::Bool => {
                o.insert("type".into(), "bool".into());
            }
            SpecKind::Choice(opts) => {
                o.insert("type".into(), "choice".into());
                o.insert("options".into(), opts.to_vec().into());
            }
            SpecKind::Color => {
                o.insert("type".into(), "color".into());
            }
        }
        j
    }
}

/// Fixed frequencies of the headphone EQ's ten bands, in Hz.
pub const HEADPHONE_BANDS: [u32; 10] = [31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// Number of bands in the mic EQ.
pub const MIC_EQ_BANDS: usize = 6;

const EQ_TYPES: &[&str] = &["Bell", "Low shelf", "High shelf", "Low cut", "High cut", "Notch"];
const VOICE_PRESETS: &[&str] = &["Natural", "Broadcast", "Bright", "Warm", "Custom"];
const LIGHT_MODES: &[&str] = &["Solid", "Two-tone", "Follows your voice", "Rainbow", "Breathing", "Off"];
const MUTE_LIGHT: &[&str] = &["Turn red", "Turn off", "No change"];
const HEADPHONE_TYPES: &[&str] = &["Closed back", "Open back", "In-ear", "Gaming headset"];
const STUDIO_INPUTS: &[&str] = &["Microphone (XLR)", "Instrument / line"];
const SUPPRESS_STYLES: &[&str] = &["Gentle", "Balanced", "Strong"];
const DIM_AFTER: &[&str] = &["Never", "1 minute", "5 minutes", "15 minutes"];

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[allow(clippy::too_many_arguments)] // one line per setting reads best in the table below
fn f(key: &'static str, label: &'static str, group: &'static str, min: f64, max: f64, step: f64, unit: &'static str, default: f64) -> SettingSpec {
    SettingSpec { key, label, group, kind: SpecKind::Float { min, max, step, unit }, default }
}
fn b(key: &'static str, label: &'static str, group: &'static str, default: bool) -> SettingSpec {
    SettingSpec { key, label, group, kind: SpecKind::Bool, default: if default { 1.0 } else { 0.0 } }
}
fn c(key: &'static str, label: &'static str, group: &'static str, opts: &'static [&'static str], default: usize) -> SettingSpec {
    SettingSpec { key, label, group, kind: SpecKind::Choice(opts), default: default as f64 }
}
fn col(key: &'static str, label: &'static str, group: &'static str, default: u32) -> SettingSpec {
    SettingSpec { key, label, group, kind: SpecKind::Color, default: default as f64 }
}

/// Voice processing, headphones and lighting: shared by the Mic and Studio.
fn voice_specs() -> Vec<SettingSpec> {
    let mut v = vec![
        f("mic.gain", "Input gain", "mic", 0.0, 60.0, 1.0, "dB", 30.0),
        c("mic.preset", "Voice preset", "mic", VOICE_PRESETS, 0),
        b("mic.mute", "Mute", "mic", false),
        b("eq.on", "Equaliser", "eq", true),
    ];
    // Six-band mic EQ, spread across the voice range by default.
    let defaults: [(usize, f64, f64); MIC_EQ_BANDS] =
        [(3, 80.0, 0.0), (1, 160.0, 0.0), (0, 400.0, 0.0), (0, 1500.0, 0.0), (0, 4000.0, 0.0), (2, 9000.0, 0.0)];
    for (i, (ty, freq, gain)) in defaults.into_iter().enumerate() {
        let n = i + 1;
        v.push(SettingSpec {
            key: leak(format!("eq.band{n}.on")),
            label: leak(format!("Band {n}")),
            group: "eq",
            kind: SpecKind::Bool,
            default: 1.0,
        });
        v.push(SettingSpec { key: leak(format!("eq.band{n}.type")), label: "Shape", group: "eq", kind: SpecKind::Choice(EQ_TYPES), default: ty as f64 });
        v.push(SettingSpec {
            key: leak(format!("eq.band{n}.freq")),
            label: "Frequency",
            group: "eq",
            kind: SpecKind::Float { min: 20.0, max: 20000.0, step: 1.0, unit: "Hz" },
            default: freq,
        });
        v.push(SettingSpec {
            key: leak(format!("eq.band{n}.gain")),
            label: "Gain",
            group: "eq",
            kind: SpecKind::Float { min: -12.0, max: 12.0, step: 0.1, unit: "dB" },
            default: gain,
        });
        v.push(SettingSpec {
            key: leak(format!("eq.band{n}.q")),
            label: "Width",
            group: "eq",
            kind: SpecKind::Float { min: 0.1, max: 10.0, step: 0.01, unit: "" },
            default: 0.71,
        });
    }
    v.extend([
        b("gate.on", "Noise gate", "gate", true),
        f("gate.threshold", "Threshold", "gate", -90.0, 0.0, 0.5, "dB", -50.0),
        f("gate.ratio", "Ratio", "gate", 1.0, 10.0, 0.1, ":1", 3.0),
        f("gate.attack", "Attack", "gate", 1.0, 200.0, 1.0, "ms", 10.0),
        f("gate.release", "Release", "gate", 10.0, 2000.0, 1.0, "ms", 200.0),
        b("compressor.on", "Compressor", "compressor", true),
        f("compressor.threshold", "Threshold", "compressor", -60.0, 0.0, 0.5, "dB", -18.0),
        f("compressor.ratio", "Ratio", "compressor", 1.0, 20.0, 0.1, ":1", 3.0),
        f("compressor.attack", "Attack", "compressor", 1.0, 200.0, 1.0, "ms", 5.0),
        f("compressor.release", "Release", "compressor", 10.0, 1000.0, 1.0, "ms", 120.0),
        f("compressor.makeup", "Make-up gain", "compressor", 0.0, 24.0, 0.5, "dB", 4.0),
        b("deesser.on", "De-esser", "deesser", true),
        f("deesser.amount", "Amount", "deesser", 0.0, 100.0, 1.0, "%", 35.0),
        b("exciter.on", "Sparkle", "exciter", false),
        f("exciter.amount", "Amount", "exciter", 0.0, 100.0, 1.0, "%", 25.0),
        f("exciter.freq", "From", "exciter", 1000.0, 10000.0, 10.0, "Hz", 5000.0),
        b("bass.on", "Low boost", "bass", false),
        f("bass.amount", "Amount", "bass", 0.0, 100.0, 1.0, "%", 30.0),
        b("suppressor.on", "Background noise removal", "suppressor", true),
        f("suppressor.amount", "Amount", "suppressor", 0.0, 100.0, 1.0, "%", 50.0),
        c("suppressor.style", "Style", "suppressor", SUPPRESS_STYLES, 1),
        b("limiter.on", "Limiter", "limiter", true),
        f("limiter.threshold", "Ceiling", "limiter", -30.0, 0.0, 0.5, "dB", -3.0),
        // Headphones
        f("headphones.level", "Headphone volume", "headphones", 0.0, 100.0, 1.0, "%", 60.0),
        f("headphones.monitor", "Hear your mic", "headphones", 0.0, 100.0, 1.0, "%", 15.0),
        f("headphones.balance", "Balance", "headphones", -100.0, 100.0, 1.0, "", 0.0),
        b("headphones.mono", "Mono", "headphones", false),
        c("headphones.type", "Headphone type", "headphones", HEADPHONE_TYPES, 0),
        b("headphones.eq.on", "Headphone EQ", "headphones.eq", false),
        b("headphones.eq.linked", "Same EQ for both ears", "headphones.eq", true),
    ]);
    for ear in ["left", "right"] {
        for hz in HEADPHONE_BANDS {
            v.push(SettingSpec {
                key: leak(format!("headphones.eq.{ear}.{hz}")),
                label: leak(if hz >= 1000 { format!("{}k", hz / 1000) } else { hz.to_string() }),
                group: "headphones.eq",
                kind: SpecKind::Float { min: -12.0, max: 12.0, step: 0.5, unit: "dB" },
                default: 0.0,
            });
        }
    }
    v.extend([
        c("light.mode", "Light style", "light", LIGHT_MODES, 2),
        col("light.color1", "Main colour", "light", 0x3fe0ff),
        col("light.color2", "Second colour", "light", 0xff5fd2),
        f("light.brightness", "Brightness", "light", 0.0, 100.0, 1.0, "%", 70.0),
        f("light.speed", "Speed", "light", 0.0, 100.0, 1.0, "%", 40.0),
        c("light.mute", "When muted", "light", MUTE_LIGHT, 0),
        b("light.meter", "Show level on the ring", "light", true),
    ]);
    v
}

fn studio_extra() -> Vec<SettingSpec> {
    vec![
        c("studio.input", "Input", "mic", STUDIO_INPUTS, 0),
        b("studio.phantom", "Phantom power (48 V)", "mic", false),
        f("studio.line_out", "Line out level", "headphones", 0.0, 100.0, 1.0, "%", 80.0),
    ]
}

/// Screen and lights on the Mix and Mix Create.
fn mix_specs(create: bool) -> Vec<SettingSpec> {
    let mut v = vec![
        f("display.brightness", "Screen brightness", "display", 0.0, 100.0, 1.0, "%", 80.0),
        c("display.dim_after", "Dim the screen after", "display", DIM_AFTER, 2),
        col("buttons.color", "Button colour", "display", 0x3fe0ff),
        f("buttons.brightness", "Button brightness", "display", 0.0, 100.0, 1.0, "%", 70.0),
    ];
    for k in 1..=4 {
        v.push(SettingSpec {
            key: leak(format!("knob{k}.color")),
            label: leak(format!("Knob {k} colour")),
            group: "knobs",
            kind: SpecKind::Color,
            default: [0x3fe0ff, 0xff5fd2, 0x8c7bff, 0x4dffb5][k - 1] as f64,
        });
    }
    if create {
        v.push(b("faders.touch", "Touch-sensitive faders", "display", true));
    }
    v
}

static MIC: LazyLock<Vec<SettingSpec>> = LazyLock::new(voice_specs);
static STUDIO: LazyLock<Vec<SettingSpec>> = LazyLock::new(|| {
    let mut v = voice_specs();
    v.extend(studio_extra());
    v
});
static MIX: LazyLock<Vec<SettingSpec>> = LazyLock::new(|| mix_specs(false));
static MIX_CREATE: LazyLock<Vec<SettingSpec>> = LazyLock::new(|| mix_specs(true));

/// Every setting a kind of device has, in display order.
pub fn specs_for(kind: DeviceKind) -> &'static [SettingSpec] {
    match kind {
        DeviceKind::Mic => &MIC,
        DeviceKind::Studio => &STUDIO,
        DeviceKind::Mix => &MIX,
        DeviceKind::MixCreate => &MIX_CREATE,
    }
}

/// Find a setting on a kind of device.
pub fn spec_for(kind: DeviceKind, key: &str) -> Option<&'static SettingSpec> {
    specs_for(kind).iter().find(|s| s.key == key)
}

/// Find a setting on any kind of device.
pub fn spec(key: &str) -> Option<&'static SettingSpec> {
    DeviceKind::ALL.iter().find_map(|k| spec_for(*k, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_per_device() {
        for kind in DeviceKind::ALL {
            let mut keys: Vec<_> = specs_for(kind).iter().map(|s| s.key).collect();
            let n = keys.len();
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), n, "duplicate key on {kind:?}");
        }
    }

    #[test]
    fn every_default_is_valid() {
        for kind in DeviceKind::ALL {
            for s in specs_for(kind) {
                assert_eq!(s.validate(s.default), Ok(s.default), "{} default", s.key);
            }
        }
    }

    #[test]
    fn ranges_and_labels_make_sense() {
        for kind in DeviceKind::ALL {
            for s in specs_for(kind) {
                assert!(!s.label.is_empty() && !s.group.is_empty(), "{}", s.key);
                match s.kind {
                    SpecKind::Float { min, max, step, .. } => {
                        assert!(min < max && step >= 0.0 && step < max - min, "{}", s.key)
                    }
                    SpecKind::Choice(o) => assert!(o.len() >= 2, "{}", s.key),
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn same_key_means_same_thing_on_every_device() {
        for a in DeviceKind::ALL {
            for s in specs_for(a) {
                for b in DeviceKind::ALL {
                    if let Some(o) = spec_for(b, s.key) {
                        assert_eq!(o, s, "{} differs between {a:?} and {b:?}", s.key);
                    }
                }
            }
        }
    }

    #[test]
    fn studio_has_everything_the_mic_has() {
        for s in specs_for(DeviceKind::Mic) {
            assert!(spec_for(DeviceKind::Studio, s.key).is_some(), "{}", s.key);
        }
    }

    #[test]
    fn validate_snaps_and_refuses() {
        let g = spec("mic.gain").unwrap();
        assert_eq!(g.validate(30.4), Ok(30.0));
        assert_eq!(g.validate(30.6), Ok(31.0));
        assert!(g.validate(-0.1).is_err() && g.validate(60.1).is_err() && g.validate(f64::NAN).is_err());
        let q = spec("eq.band1.q").unwrap();
        assert_eq!(q.validate(0.707), Ok(0.71));
        let m = spec("light.mode").unwrap();
        assert!(m.validate(5.0).is_ok() && m.validate(6.0).is_err() && m.validate(1.5).is_err());
        let cl = spec("light.color1").unwrap();
        assert!(cl.validate(16_777_215.0).is_ok() && cl.validate(16_777_216.0).is_err());
        let on = spec("eq.on").unwrap();
        assert!(on.validate(1.0).is_ok() && on.validate(0.5).is_err());
    }

    #[test]
    fn json_has_what_the_window_needs() {
        let j = spec("compressor.ratio").unwrap().to_json();
        assert_eq!(j["type"], "float");
        assert_eq!(j["unit"], ":1");
        let j = spec("light.mode").unwrap().to_json();
        assert_eq!(j["options"].as_array().unwrap().len(), LIGHT_MODES.len());
    }

    /// Every setting key written in a screen file must exist, so a typo in a
    /// page can never ship as a control that silently does nothing.
    #[test]
    fn every_key_used_by_the_screens_exists() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("qml");
        let re_key = |line: &str| -> Vec<String> {
            let mut out = vec![];
            for marker in ["key: \"", "Key: \""] {
                let mut rest = line;
                while let Some(i) = rest.find(marker) {
                    rest = &rest[i + marker.len()..];
                    if let Some(end) = rest.find('"') {
                        out.push(rest[..end].to_string());
                        rest = &rest[end..];
                    }
                }
            }
            out
        };
        let mut checked = 0;
        for entry in walk(&dir) {
            let text = std::fs::read_to_string(&entry).unwrap();
            for line in text.lines() {
                for key in re_key(line) {
                    // A key followed by `+` is only the start of one built at run
                    // time (like "eq.band" + n + "."); the self-test checks those.
                    if key.contains('%') || key.is_empty() || line.contains(&format!("\"{key}\" +")) {
                        continue; // built at run time, checked by the self-test
                    }
                    assert!(spec(&key).is_some(), "{} uses unknown setting {key}", entry.display());
                    checked += 1;
                }
            }
        }
        assert!(checked > 20, "expected the screens to use many settings, found {checked}");
    }

    fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = vec![];
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else if p.extension().is_some_and(|x| x == "qml") {
                out.push(p);
            }
        }
        out
    }
}

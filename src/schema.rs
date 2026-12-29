// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Every setting a device has: its key, label, range and default.
//!
//! The screens look settings up here by key, so a control always knows its
//! range and units, and the tests check that every key a screen uses exists.
//! Labels are our own wording. For the Mic and Studio, the ranges and choices
//! are the devices' own (see `crate::beacn_model`, which ties each key to the
//! device message behind it). A key can differ in range or choices between
//! the Mic and the Studio (input gain, light styles), but always means the
//! same thing.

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
            "key": self.key, "label": crate::lang::t(self.label), "group": self.group, "default": self.default,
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
                // The options as they are in any language, for code.
                o.insert("codes".into(), opts.to_vec().into());
                o.insert("options".into(), opts.iter().map(|o| crate::lang::t(o)).collect::<Vec<_>>().into());
            }
            SpecKind::Color => {
                o.insert("type".into(), "color".into());
            }
        }
        j
    }
}

/// Number of bands in each EQ (the mic's, and each ear's on newer firmware).
pub const EQ_BANDS: usize = 9;

/// Band shapes, in the device's own order. Bell and the two shelves (4 to
/// 6) have a gain of their own; `qml/EqGraph.qml` follows the same order.
pub const EQ_TYPES: &[&str] = &["Not set", "High cut", "Low cut", "Notch", "Bell", "Low shelf", "High shelf"];
const SIMPLE_ADVANCED: &[&str] = &["Simple", "Advanced"];
const MIC_LIGHT_MODES: &[&str] =
    &["Solid", "Spectrum", "Gradient", "Ring follows your voice", "Meter up", "Meter down", "Random sparkle", "Sparkle meter"];
const STUDIO_LIGHT_MODES: &[&str] = &["Solid", "Peak meter", "Spectrum"];
const METER_SOURCES: &[&str] = &["Your mic", "Headphones"];
const MUTE_LIGHT: &[&str] = &["No change", "Mute color", "Lights off"];
const SLEEP_LIGHT: &[&str] = &["No change", "Lights off", "Dim"];
const HEADPHONE_TYPES: &[&str] = &["Line level", "Normal", "High impedance", "In-ear monitors"];
const SUPPRESS_STYLES: &[&str] = &["Instant", "Adaptive", "Snapshot"];
const BASS_PRESETS: &[&str] = &["Style 1", "Style 2", "Style 3", "Style 4"];
const KNOB_SPEED: &[&str] = &["1%", "2%", "4%"];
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

/// One parametric EQ: nine bands, each with on/off, shape, frequency, gain
/// and width. `prefix` is for example "eq" or "headphones.eq.left".
fn eq_bands(prefix: &str, group: &'static str) -> Vec<SettingSpec> {
    // The mic: spread across the voice range, a low cut, seven bells and a
    // gentle top shelf. The headphones: flat, so a reset takes nothing away.
    const VOICE_FREQ: [f64; EQ_BANDS] = [80.0, 160.0, 315.0, 630.0, 1250.0, 2500.0, 5000.0, 8000.0, 12000.0];
    const VOICE_TYPE: [f64; EQ_BANDS] = [2.0, 4.0, 4.0, 4.0, 4.0, 4.0, 4.0, 4.0, 6.0];
    let flat = crate::eq_presets::headphone_curve([0.0; EQ_BANDS]);
    let voice = prefix == "eq";
    let mut v = vec![];
    for i in 0..EQ_BANDS {
        let n = i + 1;
        let k = |what: &str| leak(format!("{prefix}.band{n}.{what}"));
        v.push(SettingSpec { key: k("on"), label: leak(format!("Band {n}")), group, kind: SpecKind::Bool, default: 1.0 });
        v.push(SettingSpec { key: k("type"), label: "Shape", group, kind: SpecKind::Choice(EQ_TYPES), default: if voice { VOICE_TYPE[i] } else { flat[i].shape } });
        v.push(SettingSpec {
            key: k("freq"),
            label: "Frequency",
            group,
            kind: SpecKind::Float { min: 20.0, max: 20000.0, step: 1.0, unit: "Hz" },
            default: if voice { VOICE_FREQ[i] } else { flat[i].freq },
        });
        v.push(SettingSpec {
            key: k("gain"),
            label: "Gain",
            group,
            kind: SpecKind::Float { min: -12.0, max: 12.0, step: 0.1, unit: "dB" },
            default: 0.0,
        });
        v.push(SettingSpec {
            key: k("q"),
            label: "Width",
            group,
            kind: SpecKind::Float { min: 0.1, max: 10.0, step: 0.01, unit: "" },
            default: if voice { 0.71 } else { flat[i].q },
        });
    }
    v
}

/// Voice processing, headphones and lighting on a Mic or Studio.
///
/// These follow what the devices themselves hold (from beacn-lib's list of
/// device messages): the same names, ranges and choices. `crate::beacn_model`
/// ties each key to the device's own message. `mic.mute` and the ear
/// tuning are kept by the app itself, because the device has no such
/// settings.
fn voice_specs(studio: bool) -> Vec<SettingSpec> {
    let mut v = vec![
        if studio {
            f("mic.gain", "Input gain", "mic", 0.0, 69.0, 1.0, "dB", 30.0)
        } else {
            f("mic.gain", "Input gain", "mic", 3.0, 20.0, 1.0, "dB", 12.0)
        },
        f("mic.output_gain", "Level to the computer", "mic", 0.0, 12.0, 0.5, "dB", 0.0),
        b("mic.mute", "Mute", "mic", false),
    ];
    if !studio {
        // USB compliance mode: the Mic works on a console or phone without
        // a driver. Experimental until a real Mic has been tried. Off is
        // the Mic's own way, which a computer with Beacn's app uses.
        v.push(b("mic.driverless", "No-driver mode for consoles and phones", "usb", false));
    }
    if studio {
        v.push(b("studio.phantom", "Phantom power (48 V)", "mic", false));
        // The Studio's second USB port (Beacn calls it "Link"): a second
        // computer, console or phone. Experimental until a real Studio has
        // been tried. Driverless on is what a console or phone needs.
        v.push(b("studio.driverless", "Driverless mode on the second port", "link", true));
        v.push(b("studio.link_monitor", "Hear the second port in your headphones", "link", true));
        v.push(f("studio.link_monitor_volume", "Its volume in your headphones", "link", 0.0, 100.0, 1.0, "%", 100.0));
    }
    v.push(c("eq.mode", "EQ view", "eq", SIMPLE_ADVANCED, 0));
    v.extend(eq_bands("eq", "eq"));
    v.extend([
        c("gate.mode", "Gate view", "gate", SIMPLE_ADVANCED, 0),
        b("gate.on", "Noise gate", "gate", true),
        f("gate.threshold", "Threshold", "gate", -90.0, 0.0, 0.5, "dB", -50.0),
        f("gate.ratio", "Ratio", "gate", 1.0, 10.0, 0.1, ":1", 3.0),
        f("gate.attack", "Attack", "gate", 1.0, 2000.0, 1.0, "ms", 10.0),
        f("gate.release", "Release", "gate", 1.0, 2000.0, 1.0, "ms", 200.0),
        c("compressor.mode", "Compressor view", "compressor", SIMPLE_ADVANCED, 0),
        b("compressor.on", "Compressor", "compressor", true),
        f("compressor.threshold", "Threshold", "compressor", -40.0, 0.0, 0.5, "dB", -18.0),
        f("compressor.ratio", "Ratio", "compressor", 1.0, 16.0, 0.1, ":1", 3.0),
        f("compressor.attack", "Attack", "compressor", 1.0, 2000.0, 1.0, "ms", 5.0),
        f("compressor.release", "Release", "compressor", 1.0, 2000.0, 1.0, "ms", 120.0),
        f("compressor.makeup", "Make-up gain", "compressor", 0.0, 12.0, 0.5, "dB", 4.0),
        b("deesser.on", "De-esser", "deesser", true),
        f("deesser.amount", "Amount", "deesser", 0.0, 100.0, 1.0, "%", 35.0),
        b("exciter.on", "Sparkle", "exciter", false),
        f("exciter.amount", "Amount", "exciter", 0.0, 100.0, 1.0, "%", 25.0),
        f("exciter.freq", "From", "exciter", 600.0, 5000.0, 10.0, "Hz", 3000.0),
        b("bass.on", "Low boost", "bass", false),
        f("bass.amount", "Amount", "bass", 0.0, 10.0, 0.1, "", 3.0),
        c("bass.preset", "Style", "bass", BASS_PRESETS, 0),
        b("subwoofer.on", "Deep bass", "subwoofer", false),
        f("subwoofer.amount", "Amount", "subwoofer", 0.0, 10.0, 1.0, "", 3.0),
        b("suppressor.on", "Background noise removal", "suppressor", true),
        f("suppressor.amount", "Amount", "suppressor", 0.0, 100.0, 1.0, "%", 50.0),
        c("suppressor.style", "Style", "suppressor", SUPPRESS_STYLES, 1),
        f("suppressor.sensitivity", "Sensitivity", "suppressor", -120.0, -60.0, 1.0, "dB", -90.0),
        f("suppressor.adapt", "Adapts over", "suppressor", 100.0, 5000.0, 10.0, "ms", 1000.0),
        // Headphones
        f("headphones.level", "Headphone volume", "headphones", -70.0, 0.0, 0.5, "dB", -20.0),
        f("headphones.monitor", "Hear your mic", "headphones", -100.0, 6.0, 0.5, "dB", -30.0),
        b("headphones.fx", "Hear your mic with effects", "headphones", true),
        f("headphones.balance", "Balance", "headphones", -100.0, 100.0, 1.0, "", 0.0),
        b("headphones.mono", "Mono", "headphones", false),
        c("headphones.type", "Headphone type", "headphones", HEADPHONE_TYPES, 1),
        b("headphones.eq.linked", "Same EQ for both ears", "headphones.eq", true),
        // Which saved listening test the headphone EQ includes (its number,
        // 0 for none), and how much of it (see src/ear_tuning.rs). Kept by
        // the app; what the device holds is the finished EQ.
        f("headphones.tuning", "Tuned to your ears", "headphones.eq", 0.0, u32::MAX as f64, 1.0, "", 0.0),
        f("headphones.tuning.low", "Lower sounds", "headphones.eq", 0.0, 100.0, 1.0, "%", 50.0),
        f("headphones.tuning.high", "Higher sounds", "headphones.eq", 0.0, 100.0, 1.0, "%", 50.0),
    ]);
    // Newer firmware: a nine-band EQ per ear.
    v.extend(eq_bands("headphones.eq.left", "headphones.eq"));
    v.extend(eq_bands("headphones.eq.right", "headphones.eq"));
    // Older firmware: bass, mids and treble.
    for (part, label) in [("bass", "Bass"), ("mids", "Mids"), ("treble", "Treble")] {
        v.push(b(leak(format!("headphones.eq.{part}.on")), label, "headphones.eq", false));
        v.push(f(leak(format!("headphones.eq.{part}.amount")), label, "headphones.eq", -12.0, 12.0, 0.5, "dB", 0.0));
    }
    v.extend([
        if studio {
            c("light.mode", "Light style", "light", STUDIO_LIGHT_MODES, 0)
        } else {
            c("light.mode", "Light style", "light", MIC_LIGHT_MODES, 3)
        },
        col("light.color1", "Main color", "light", 0x3fe0ff),
        col("light.color2", "Second color", "light", 0xff5fd2),
        f("light.brightness", "Brightness", "light", 0.0, 100.0, 1.0, "%", 70.0),
        f("light.speed", "Speed", "light", -10.0, 10.0, 1.0, "", 0.0),
        c("light.meter_source", "Level from", "light", METER_SOURCES, 0),
        f("light.meter_sensitivity", "Level sensitivity", "light", 0.0, 10.0, 0.1, "", 8.0),
        c("light.mute_mode", "When muted", "light", MUTE_LIGHT, 1),
        col("light.mute_color", "Mute color", "light", 0xff3b30),
        c("light.sleep_mode", "When the computer sleeps", "light", SLEEP_LIGHT, 1),
        f("light.sleep_brightness", "Sleep brightness", "light", 0.0, 100.0, 1.0, "%", 20.0),
    ]);
    v
}

/// Screen and lights on the Mix and Mix Create. These can't be read back
/// from the device, so the app keeps them itself.
fn mix_specs(create: bool) -> Vec<SettingSpec> {
    let mut v = vec![
        f("display.brightness", "Screen brightness", "display", 1.0, 100.0, 1.0, "%", 80.0),
        c("display.dim_after", "Dim the screen after", "display", DIM_AFTER, 2),
        b("display.meters", "Show sound levels", "display", true),
        b("display.greeting", "Greet me with a little lantern", "display", true),
        c("knobs.speed", "Each step of a knob", "display", KNOB_SPEED, 0),
    ];
    if !create {
        // A Mix has no buttons, so nothing to light.
        return v;
    }
    v.extend([
        col("buttons.color", "Button color", "knobs", 0x3fe0ff),
        f("buttons.brightness", "Button brightness", "display", 0.0, 100.0, 1.0, "%", 70.0),
        b("buttons.follow", "Match the channels' colors", "knobs", true),
    ]);
    for k in 1..=4 {
        v.push(SettingSpec {
            key: leak(format!("knob{k}.color")),
            label: leak(format!("Button {k} color")),
            group: "knobs",
            kind: SpecKind::Color,
            default: [0x3fe0ff, 0xff5fd2, 0x8c7bff, 0x4dffb5][k - 1] as f64,
        });
    }
    v
}

/// Any other mic (a headset's, say): the computer does the voice work itself
/// (src/voice.rs), so these are the Mic's settings without what only Beacn's
/// hardware has. The app keeps them, and nothing is ever sent to the mic.
fn other_specs() -> Vec<SettingSpec> {
    const PARTS: [&str; 8] = ["mic", "eq", "gate", "compressor", "deesser", "exciter", "bass", "subwoofer"];
    const NOISE: [&str; 2] = ["suppressor.on", "suppressor.amount"];
    let mut v: Vec<SettingSpec> = voice_specs(false).into_iter().filter(|s| PARTS.contains(&s.group) || NOISE.contains(&s.key)).collect();
    for s in &mut v {
        match s.key {
            // Made by the computer, on top of the level in the desktop's own
            // sound settings. Headsets are often far too quiet.
            "mic.gain" => (s.kind, s.default) = (SpecKind::Float { min: 0.0, max: 30.0, step: 1.0, unit: "dB" }, 0.0),
            // How loud the mic is isn't known yet, and a gate set too high
            // swallows words. The noise removal does its work already.
            "gate.on" => s.default = 0.0,
            _ => {}
        }
    }
    v
}

static OTHER: LazyLock<Vec<SettingSpec>> = LazyLock::new(other_specs);
static MIC: LazyLock<Vec<SettingSpec>> = LazyLock::new(|| voice_specs(false));
static STUDIO: LazyLock<Vec<SettingSpec>> = LazyLock::new(|| voice_specs(true));
static MIX: LazyLock<Vec<SettingSpec>> = LazyLock::new(|| mix_specs(false));
static MIX_CREATE: LazyLock<Vec<SettingSpec>> = LazyLock::new(|| mix_specs(true));

/// Every setting a kind of device has, in display order.
pub fn specs_for(kind: DeviceKind) -> &'static [SettingSpec] {
    match kind {
        DeviceKind::Mic => &MIC,
        DeviceKind::Studio => &STUDIO,
        DeviceKind::Mix => &MIX,
        DeviceKind::MixCreate => &MIX_CREATE,
        DeviceKind::Other => &OTHER,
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
        // Ranges and choices can differ by model (the Studio's gain goes
        // higher), but the label, section and kind of control never do.
        let shape = |k: &SpecKind| std::mem::discriminant(k);
        for a in DeviceKind::ALL {
            for s in specs_for(a) {
                for b in DeviceKind::ALL {
                    if let Some(o) = spec_for(b, s.key) {
                        assert_eq!((o.label, o.group, shape(&o.kind)), (s.label, s.group, shape(&s.kind)), "{} differs between {a:?} and {b:?}", s.key);
                    }
                }
            }
        }
    }

    #[test]
    fn the_models_differ_where_the_devices_do() {
        let gain = |k| spec_for(k, "mic.gain").unwrap().kind;
        assert_eq!(gain(DeviceKind::Mic), SpecKind::Float { min: 3.0, max: 20.0, step: 1.0, unit: "dB" });
        assert_eq!(gain(DeviceKind::Studio), SpecKind::Float { min: 0.0, max: 69.0, step: 1.0, unit: "dB" });
        assert!(spec_for(DeviceKind::Mic, "studio.phantom").is_none());
        let modes = |k| match spec_for(k, "light.mode").unwrap().kind {
            SpecKind::Choice(o) => o.len(),
            _ => 0,
        };
        assert_eq!((modes(DeviceKind::Mic), modes(DeviceKind::Studio)), (8, 3));
    }

    #[test]
    fn studio_has_everything_the_mic_has() {
        // But for the Mic's no-driver mode: the Studio's is on its second
        // port (studio.driverless).
        for s in specs_for(DeviceKind::Mic).iter().filter(|s| s.key != "mic.driverless") {
            assert!(spec_for(DeviceKind::Studio, s.key).is_some(), "{}", s.key);
        }
        assert!(spec_for(DeviceKind::Studio, "mic.driverless").is_none());
    }

    #[test]
    fn validate_snaps_and_refuses() {
        let g = spec_for(DeviceKind::Mic, "mic.gain").unwrap();
        assert_eq!(g.validate(12.4), Ok(12.0));
        assert_eq!(g.validate(12.6), Ok(13.0));
        assert!(g.validate(2.9).is_err() && g.validate(20.1).is_err() && g.validate(f64::NAN).is_err());
        let q = spec("eq.band1.q").unwrap();
        assert_eq!(q.validate(0.707), Ok(0.71));
        let m = spec_for(DeviceKind::Mic, "light.mode").unwrap();
        assert!(m.validate(7.0).is_ok() && m.validate(8.0).is_err() && m.validate(1.5).is_err());
        let cl = spec("light.color1").unwrap();
        assert!(cl.validate(16_777_215.0).is_ok() && cl.validate(16_777_216.0).is_err());
        let on = spec("eq.band1.on").unwrap();
        assert!(on.validate(1.0).is_ok() && on.validate(0.5).is_err());
    }

    #[test]
    fn json_has_what_the_window_needs() {
        let j = spec("compressor.ratio").unwrap().to_json();
        assert_eq!(j["type"], "float");
        assert_eq!(j["unit"], ":1");
        let j = spec_for(DeviceKind::Studio, "light.mode").unwrap().to_json();
        assert_eq!(j["options"].as_array().unwrap().len(), STUDIO_LIGHT_MODES.len());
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

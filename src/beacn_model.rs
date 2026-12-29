// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! How each Mic and Studio setting in [`crate::schema`] maps to the device's
//! own message in beacn-lib.
//!
//! A message is written here as a short path: the message group, the value's
//! name, then any parts that pick which one, for example
//! `EQMicrophone.Gain.Simple.Band3`. beacn-lib's messages turn into exactly
//! this shape through serde, so one table covers reading (a reply becomes a
//! path and a value), asking (a path becomes a "get" message) and, from
//! stage 3 on, changing (a path and a value become a "set" message).
//!
//! The EQ, noise gate and compressor each keep two sets of values, one per
//! view (Simple and Advanced). Their keys follow whichever view the device
//! is in, so a path can hold `{eq}`, `{gate}` or `{comp}`, filled in from the
//! device's current view when read.
//!
//! Nothing here talks to a device; `crate::usb_backend` does the asking.

use crate::device_api::DeviceKind;
use crate::schema::spec_for;
#[cfg(test)]
use crate::schema::{SpecKind, specs_for};
use beacn_lib::EQ_HEADPHONES_VERSION;
use beacn_lib::audio::messages::Message;
use beacn_lib::manager::DeviceType;
use beacn_lib::version::VersionNumber;
use serde_json::{Value, json};
use std::collections::HashMap;

/// How a device value turns into the app's number and back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Conv {
    /// A decimal number.
    Num,
    /// A whole number.
    Int,
    /// On or off.
    Bool,
    /// One of the device's named choices, in the same order as the app's
    /// options for that key.
    Choice(&'static [&'static str]),
    /// A colour (red, green, blue).
    Color,
}

/// One app setting and the device message behind it.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub key: &'static str,
    pub path: String,
    pub conv: Conv,
}

/// Settings the app keeps itself on a Mic or Studio, because the device has
/// no such setting.
pub const APP_KEPT: &[&str] = &["mic.mute", "headphones.tuning", "headphones.tuning.low", "headphones.tuning.high"];

/// Settings that change how the device shows up over USB (to a console,
/// phone or second computer), not how anything sounds. Only their own
/// question changes them: profiles don't keep them, and neither a group
/// reset nor the device check ever sends them.
pub const USB_MODES: [&str; 2] = ["studio.driverless", "mic.driverless"];

/// Settings Lantern Audio reads and shows but doesn't change. Changes to
/// these are refused and profiles don't keep them. Empty since the Studio's
/// second-port settings became changeable (Experimental, Dec 23 2026); kept
/// for any setting that needs its own checks before it may be changed.
pub const SHOW_ONLY: &[&str] = &[];

/// Why a show-only setting wasn't changed.
pub const NOT_CHANGEABLE_YET: &str = "Lantern Audio shows this setting but can't change it yet.";

/// Shown for a setting the device's firmware doesn't have.
pub const NOT_ON_FIRMWARE: &str = "This device's firmware doesn't have this setting.";

const VIEWS: &[&str] = &["Simple", "Advanced"];
const EQ_TYPES: &[&str] =
    &["NotSet", "LowPassFilter", "HighPassFilter", "NotchFilter", "BellBand", "LowShelf", "HighShelf"];
const MIC_LIGHTS: &[&str] = &[
    "Solid",
    "Spectrum",
    "Gradient",
    "ReactiveRing",
    "ReactiveMeterUp",
    "ReactiveMeterDown",
    "SparkleRandom",
    "SparkleMeter",
];
const STUDIO_LIGHTS: &[&str] = &["Solid", "PeakMeter", "SolidSpectrum"];
const METER_SOURCES: &[&str] = &["Microphone", "Headphones"];
const MUTE_MODES: &[&str] = &["Nothing", "Solid", "Off"];
const SLEEP_MODES: &[&str] = &["Nothing", "Off", "Brightness"];
const HEADPHONE_TYPES: &[&str] = &["LineLevel", "NormalPower", "HighImpedance", "InEarMonitors"];
const SUPPRESS_STYLES: &[&str] = &["Instant", "Adaptive", "Snapshot"];
const BASS_PRESETS: &[&str] = &["Preset1", "Preset2", "Preset3", "Preset4"];

/// Where each part's current view is read from.
const VIEW_SLOTS: [(&str, &str); 3] =
    [("{eq}", "EQMicrophone.Mode"), ("{gate}", "Expander.Mode"), ("{comp}", "Compressor.Mode")];

/// The beacn-lib name for a kind of device.
pub fn device_type(kind: DeviceKind) -> DeviceType {
    match kind {
        DeviceKind::Mic => DeviceType::BeacnMic,
        DeviceKind::Studio => DeviceType::BeacnStudio,
        DeviceKind::Mix => DeviceType::BeacnMix,
        DeviceKind::MixCreate => DeviceType::BeacnMixCreate,
        // Never asked: nothing is ever sent to another mic.
        DeviceKind::Other => DeviceType::BeacnMixCreate,
    }
}

/// Read a firmware version as the window shows it ("1.3.2.40").
pub fn parse_version(s: &str) -> Option<VersionNumber> {
    let p: Vec<u32> = s.split('.').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    match p[..] {
        [a, b, c, d] => Some(VersionNumber(a, b, c, d)),
        [a, b, c] => Some(VersionNumber(a, b, c, 0)),
        _ => None,
    }
}

/// True when the device has the newer nine-band EQ per ear (and balance and
/// mono); older firmware has bass, mids and treble instead. This matches how
/// beacn-lib decides which one a reply is.
pub fn has_ear_eq(v: VersionNumber) -> bool {
    v > EQ_HEADPHONES_VERSION
}

fn e(key: &'static str, path: impl Into<String>, conv: Conv) -> Entry {
    Entry { key, path: path.into(), conv }
}

fn eq_entries(out: &mut Vec<Entry>, prefix: &str, group: &str, pick: &str) {
    for n in 1..=crate::schema::EQ_BANDS {
        for (what, name, conv) in [
            ("on", "Enabled", Conv::Bool),
            ("type", "Type", Conv::Choice(EQ_TYPES)),
            ("freq", "Frequency", Conv::Num),
            ("gain", "Gain", Conv::Num),
            ("q", "Q", Conv::Num),
        ] {
            let key = spec_key(&format!("{prefix}.band{n}.{what}"));
            out.push(e(key, format!("{group}.{name}.{pick}.Band{n}"), conv));
        }
    }
}

/// The app's own copy of a key, so entries can hold `&'static str`.
fn spec_key(k: &str) -> &'static str {
    crate::schema::spec(k).map(|s| s.key).unwrap_or_else(|| panic!("no setting called {k}"))
}

/// Every app key a kind of device could map, before checking what this
/// firmware has.
fn all_entries(kind: DeviceKind, v: VersionNumber) -> Vec<Entry> {
    use Conv::*;
    let studio = kind == DeviceKind::Studio;
    if !kind.has_audio() {
        return vec![];
    }
    let mut out = vec![
        if studio { e("mic.gain", "MicSetup.StudioMicGain", Int) } else { e("mic.gain", "MicSetup.MicGain", Int) },
        e("mic.output_gain", "Headphones.MicOutputGain", Num),
        e("eq.mode", "EQMicrophone.Mode", Choice(VIEWS)),
    ];
    if !studio {
        // Only firmware 1.2.0.188 and newer has it; `entries` leaves it out
        // for older firmware.
        out.push(e("mic.driverless", "Headphones.MicClassCompliant", Bool));
    }
    if studio {
        out.push(e("studio.phantom", "MicSetup.StudioPhantomPower", Bool));
        out.extend([
            e("studio.driverless", "Headphones.StudioDriverless", Bool),
            e("studio.link_monitor", "Headphones.StudioMonitorLink1", Bool),
            e("studio.link_monitor_volume", "Headphones.StudioMonitorLink1Volume", Num),
        ]);
    }
    eq_entries(&mut out, "eq", "EQMicrophone", "{eq}");
    out.extend([
        e("gate.mode", "Expander.Mode", Choice(VIEWS)),
        e("gate.on", "Expander.Enabled.{gate}", Bool),
        e("gate.threshold", "Expander.Threshold.{gate}", Num),
        e("gate.ratio", "Expander.Ratio.{gate}", Num),
        e("gate.attack", "Expander.Attack.{gate}", Num),
        e("gate.release", "Expander.Release.{gate}", Num),
        e("compressor.mode", "Compressor.Mode", Choice(VIEWS)),
        e("compressor.on", "Compressor.Enabled.{comp}", Bool),
        e("compressor.threshold", "Compressor.Threshold.{comp}", Num),
        e("compressor.ratio", "Compressor.Ratio.{comp}", Num),
        e("compressor.attack", "Compressor.Attack.{comp}", Num),
        e("compressor.release", "Compressor.Release.{comp}", Num),
        e("compressor.makeup", "Compressor.MakeupGain.{comp}", Num),
        e("deesser.on", "DeEsser.Enabled", Bool),
        e("deesser.amount", "DeEsser.Amount", Num),
        e("exciter.on", "Exciter.Enabled", Bool),
        e("exciter.amount", "Exciter.Amount", Num),
        e("exciter.freq", "Exciter.Frequency", Num),
        e("bass.on", "BassEnhancement.Enabled", Bool),
        e("bass.amount", "BassEnhancement.Amount", Num),
        e("bass.preset", "BassEnhancement.Preset", Choice(BASS_PRESETS)),
        e("subwoofer.on", "Subwoofer.Enabled", Bool),
        e("subwoofer.amount", "Subwoofer.Amount", Int),
        e("suppressor.on", "Suppressor.Enabled", Bool),
        e("suppressor.amount", "Suppressor.Amount", Num),
        e("suppressor.style", "Suppressor.Style", Choice(SUPPRESS_STYLES)),
        e("suppressor.sensitivity", "Suppressor.Sensitivity", Num),
        e("suppressor.adapt", "Suppressor.AdaptTime", Num),
        e("headphones.level", "Headphones.HeadphoneLevel", Num),
        if studio {
            e("headphones.monitor", "Headphones.StudioMicMonitor", Num)
        } else {
            e("headphones.monitor", "Headphones.MicMonitor", Num)
        },
        e("headphones.fx", "Headphones.FXEnabled", Bool),
        e("headphones.type", "Headphones.HeadphoneType", Choice(HEADPHONE_TYPES)),
    ]);
    if has_ear_eq(v) {
        out.extend([
            e("headphones.balance", "Controls.Balance", Int),
            e("headphones.mono", "Controls.Mono", Bool),
            e("headphones.eq.linked", "EQHeadphones.Linked", Bool),
        ]);
        eq_entries(&mut out, "headphones.eq.left", "EQHeadphones", "Left");
        eq_entries(&mut out, "headphones.eq.right", "EQHeadphones", "Right");
    } else {
        for (part, name) in [("bass", "Bass"), ("mids", "Mids"), ("treble", "Treble")] {
            out.push(e(spec_key(&format!("headphones.eq.{part}.on")), format!("EQHPLegacy.Enabled.{name}"), Bool));
            out.push(e(spec_key(&format!("headphones.eq.{part}.amount")), format!("EQHPLegacy.Amount.{name}"), Num));
        }
    }
    out.extend([
        if studio {
            e("light.mode", "Lighting.StudioMode", Choice(STUDIO_LIGHTS))
        } else {
            e("light.mode", "Lighting.Mode", Choice(MIC_LIGHTS))
        },
        e("light.color1", "Lighting.Colour1", Color),
        e("light.color2", "Lighting.Colour2", Color),
        e("light.brightness", "Lighting.Brightness", Int),
        e("light.speed", "Lighting.Speed", Int),
        e("light.meter_source", "Lighting.MeterSource", Choice(METER_SOURCES)),
        e("light.meter_sensitivity", "Lighting.MeterSensitivity", Num),
        e("light.mute_mode", "Lighting.MuteMode", Choice(MUTE_MODES)),
        e("light.mute_color", "Lighting.MuteColour", Color),
        e("light.sleep_mode", "Lighting.SuspendMode", Choice(SLEEP_MODES)),
        e("light.sleep_brightness", "Lighting.SuspendBrightness", Int),
    ]);
    out
}

/// Every path a path with a view in it stands for (both views), or just
/// the path itself.
fn expand(path: &str) -> Vec<String> {
    for (slot, _) in VIEW_SLOTS {
        if path.contains(slot) {
            return VIEWS.iter().map(|v| path.replace(slot, v)).collect();
        }
    }
    vec![path.to_string()]
}

/// The settings a device of this kind and firmware has, each with its
/// message. Keys whose message the firmware doesn't have are left out.
///
/// Building the list turns a few hundred messages through serde, which is
/// slow, and it's asked for on every read and change. So each (kind,
/// firmware) list is built once and kept.
pub fn entries(kind: DeviceKind, v: VersionNumber) -> Vec<Entry> {
    type Cached = (DeviceKind, VersionNumber, Vec<Entry>);
    static CACHE: std::sync::Mutex<Vec<Cached>> = std::sync::Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, _, list)) = cache.iter().find(|(k, w, _)| *k == kind && *w == v) {
        return list.clone();
    }
    let t = device_type(kind);
    let list: Vec<Entry> = all_entries(kind, v)
        .into_iter()
        .filter(|en| expand(&en.path).iter().all(|p| getter(p).is_some_and(|m| m.is_valid_for(t, v))))
        .collect();
    cache.push((kind, v, list.clone()));
    list
}

/// True when a device of this kind and firmware has this setting, either
/// on the device or kept by the app.
pub fn has_key(kind: DeviceKind, v: VersionNumber, key: &str) -> bool {
    if spec_for(kind, key).is_none() {
        return false;
    }
    !kind.has_audio() || APP_KEPT.contains(&key) || entries(kind, v).iter().any(|en| en.key == key)
}

/// The JSON beacn-lib's messages turn into, for a path and (for a "set"
/// message) a value.
fn message_json(path: &str, value: Option<Value>) -> Option<Value> {
    let mut parts = path.split('.');
    let group = parts.next()?;
    let name = parts.next()?;
    let args: Vec<Value> = parts.map(|a| Value::String(a.to_string())).collect();
    let inner = match value {
        None => {
            let get = format!("Get{name}");
            match args.len() {
                0 => Value::String(get),
                1 => json!({ get: args[0] }),
                _ => json!({ get: args }),
            }
        }
        Some(v) if args.is_empty() => json!({ name: v }),
        Some(v) => {
            let mut a = args;
            a.push(v);
            json!({ name: a })
        }
    };
    Some(json!({ group: inner }))
}

/// The "get" message for a path, or None if beacn-lib has no such message.
pub fn getter(path: &str) -> Option<Message> {
    serde_json::from_value(message_json(path, None)?).ok()
}

/// The "set" message for a path and a device value, or None if it doesn't
/// fit.
fn setter(path: &str, value: Value) -> Option<Message> {
    serde_json::from_value(message_json(path, Some(value))?).ok()
}

/// A device reply as a path and its value. None for anything that isn't a
/// value (a "get" message).
pub fn path_and_value(m: &Message) -> Option<(String, Value)> {
    let j = serde_json::to_value(m).ok()?;
    let (group, inner) = j.as_object()?.iter().next()?;
    let (name, payload) = inner.as_object()?.iter().next()?;
    match payload {
        Value::Array(a) => {
            let (val, args) = a.split_last()?;
            let mut path = format!("{group}.{name}");
            for x in args {
                path.push('.');
                path.push_str(x.as_str()?);
            }
            Some((path, val.clone()))
        }
        other => Some((format!("{group}.{name}"), other.clone())),
    }
}

/// A device value as the app's number.
pub fn to_app(conv: Conv, v: &Value) -> Option<f64> {
    match conv {
        Conv::Num | Conv::Int => v.as_f64().filter(|x| x.is_finite()).map(|x| (x * 1e4).round() / 1e4),
        Conv::Bool => v.as_bool().map(|b| if b { 1.0 } else { 0.0 }),
        Conv::Choice(names) => names.iter().position(|n| Some(*n) == v.as_str()).map(|i| i as f64),
        Conv::Color => {
            let ch = |k: &str| v.get(k)?.as_u64().filter(|x| *x <= 255);
            Some(((ch("red")? << 16) | (ch("green")? << 8) | ch("blue")?) as f64)
        }
    }
}

/// The app's number as a device value.
pub fn to_device(conv: Conv, x: f64) -> Option<Value> {
    if !x.is_finite() {
        return None;
    }
    Some(match conv {
        Conv::Num => json!(x),
        Conv::Int => json!(x.round() as i64),
        Conv::Bool => json!(x != 0.0),
        Conv::Choice(names) => json!(names.get(x as usize)?),
        Conv::Color => {
            let n = x as u32;
            json!({ "red": (n >> 16) & 255, "green": (n >> 8) & 255, "blue": n & 255, "alpha": 0 })
        }
    })
}

/// Settings read from one Mic or Studio, as the device holds them.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceSettings {
    pub kind: DeviceKind,
    pub firmware: VersionNumber,
    /// Every value the device answered, by path.
    pub values: HashMap<String, Value>,
    /// How many settings the device couldn't give.
    pub missing: usize,
}

impl DeviceSettings {
    pub fn new(kind: DeviceKind, firmware: VersionNumber) -> Self {
        Self { kind, firmware, values: HashMap::new(), missing: 0 }
    }

    /// Store one reply from the device.
    pub fn record(&mut self, m: &Message) {
        if let Some((p, v)) = path_and_value(m) {
            self.values.insert(p, v);
        }
    }

    /// The device's path for a key right now, with any view filled in.
    fn current_path(&self, en: &Entry) -> Option<String> {
        let mut path = en.path.clone();
        for (slot, mode_path) in VIEW_SLOTS {
            if path.contains(slot) {
                let view = self.values.get(mode_path)?.as_str()?;
                if !VIEWS.contains(&view) {
                    return None;
                }
                path = path.replace(slot, view);
            }
        }
        Some(path)
    }

    /// The device's path for a key, in the view the device is in.
    pub fn path_of(&self, key: &str) -> Option<String> {
        self.current_path(&entries(self.kind, self.firmware).into_iter().find(|en| en.key == key)?)
    }

    /// One setting's value, if the device gave it.
    pub fn read(&self, key: &str) -> Option<f64> {
        let en = entries(self.kind, self.firmware).into_iter().find(|en| en.key == key)?;
        to_app(en.conv, self.values.get(&self.current_path(&en)?)?)
    }
}

/// Every device path to ask a device of this kind and firmware for. Both
/// views of the EQ, gate and compressor are asked for, so switching views
/// later needs no new reads.
pub fn fetch_paths(kind: DeviceKind, v: VersionNumber) -> Vec<String> {
    let mut paths: Vec<String> = vec![];
    for en in entries(kind, v) {
        for p in expand(&en.path) {
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
    }
    paths
}

/// Everything to ask a device of this kind and firmware for, as "get"
/// messages (see [`fetch_paths`]).
pub fn fetch_list(kind: DeviceKind, v: VersionNumber) -> Vec<Message> {
    fetch_paths(kind, v).iter().filter_map(|p| getter(p)).collect()
}

/// The change that puts one path back to exactly what `s` holds for it,
/// unrounded, or None if that can't be checked. For a value the device gave
/// us itself, so it may sit between the app's own steps; the message still
/// has to be one this device has, at an address we read from it.
pub fn put_back_path(s: &DeviceSettings, path: &str) -> Option<Change> {
    let en = entries(s.kind, s.firmware).into_iter().find(|en| expand(&en.path).iter().any(|p| p == path))?;
    let value = s.values.get(path)?;
    let message = setter(path, value.clone())?;
    if !message.is_device_message_set() || !message.is_valid_for(device_type(s.kind), s.firmware) {
        return None;
    }
    // beacn-lib stops the program on a value outside the device's range.
    let spec = spec_for(s.kind, en.key)?;
    if spec.validate(to_app(en.conv, value)?).is_err() {
        return None;
    }
    let (back_path, back) = path_and_value(&message)?;
    if back_path != path || (to_app(en.conv, &back)? - to_app(en.conv, value)?).abs() > 1e-3 {
        return None;
    }
    let addr = message.to_beacn_key(s.firmware);
    if !fetch_list(s.kind, s.firmware).iter().any(|m| m.to_beacn_key(s.firmware) == addr) {
        return None;
    }
    Some(Change { key: en.key.to_string(), path: path.to_string(), message })
}

/// [`put_back_path`] for a key, in the view the device is in.
pub fn put_back_change(s: &DeviceSettings, key: &str) -> Option<Change> {
    let en = entries(s.kind, s.firmware).into_iter().find(|en| en.key == key)?;
    put_back_path(s, &s.current_path(&en)?)
}

/// The "set" message that puts a key to a value, in the view the device is
/// in now. Has no safety checks of its own: changes for a real device go
/// through [`checked_change`]. For tests.
#[cfg(test)]
pub fn set_message(s: &DeviceSettings, key: &str, x: f64) -> Option<Message> {
    let en = entries(s.kind, s.firmware).into_iter().find(|en| en.key == key)?;
    setter(&s.current_path(&en)?, to_device(en.conv, x)?)
}

/// One change, checked and ready to send to a Mic or Studio.
#[derive(Debug, Clone)]
pub struct Change {
    /// The app's key, for example `"mic.gain"`.
    pub key: String,
    /// The device path it changes (the key in the current view).
    pub path: String,
    /// The "set" message to send.
    pub message: Message,
}

impl PartialEq for Change {
    fn eq(&self, o: &Self) -> bool {
        self.key == o.key && self.path == o.path && same_message(&self.message, &o.message)
    }
}

/// beacn-lib messages can't be compared directly; compare what they say.
pub fn same_message(a: &Message, b: &Message) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

/// Why a change wasn't made. Each is a plain sentence for the window.
pub const CHANGE_REFUSED: &str = "Lantern Audio didn't send this change, because it couldn't check that it's safe for this device.";

/// Build the message for a change and check it every way we can before it
/// may be sent:
///
/// - the value is inside the app's own range for this device;
/// - the setting is one the device keeps (not one the app keeps) and its
///   firmware has it;
/// - beacn-lib agrees the message is valid for this model and firmware;
/// - the message, read back, sets the same setting to the same value;
/// - the device address it writes to is one of the settings we read from
///   it, never anything else.
///
/// The packet guard in beacn-lib checks the packet's shape again on the way
/// out, and refuses anything to do with firmware whatever happens here.
pub fn checked_change(s: &DeviceSettings, key: &str, x: f64) -> Result<Change, &'static str> {
    let spec = spec_for(s.kind, key).ok_or(CHANGE_REFUSED)?;
    let x = spec.validate(x).map_err(|_| CHANGE_REFUSED)?;
    if SHOW_ONLY.contains(&key) {
        return Err(NOT_CHANGEABLE_YET);
    }
    if APP_KEPT.contains(&key) || !s.kind.has_audio() {
        return Err(CHANGE_REFUSED);
    }
    let en = entries(s.kind, s.firmware).into_iter().find(|en| en.key == key).ok_or(NOT_ON_FIRMWARE)?;
    let path = s.current_path(&en).ok_or(CHANGE_REFUSED)?;
    let message = setter(&path, to_device(en.conv, x).ok_or(CHANGE_REFUSED)?).ok_or(CHANGE_REFUSED)?;
    if !message.is_device_message_set() || !message.is_valid_for(device_type(s.kind), s.firmware) {
        return Err(CHANGE_REFUSED);
    }
    let (back_path, back) = path_and_value(&message).ok_or(CHANGE_REFUSED)?;
    let back = to_app(en.conv, &back).ok_or(CHANGE_REFUSED)?;
    if back_path != path || (back - x).abs() > 1e-3 || spec.validate(back).is_err() {
        return Err(CHANGE_REFUSED);
    }
    let addr = message.to_beacn_key(s.firmware);
    if !fetch_list(s.kind, s.firmware).iter().any(|m| m.to_beacn_key(s.firmware) == addr) {
        return Err(CHANGE_REFUSED);
    }
    Ok(Change { key: key.to_string(), path, message })
}

/// What a simulated device holds when it's plugged in: every setting at its
/// default, in both views, as the three key bytes and four value bytes the
/// device answers a read with.
pub fn sim_registers(kind: DeviceKind, v: VersionNumber) -> Vec<([u8; 3], [u8; 4])> {
    let mut out = vec![];
    for en in entries(kind, v) {
        let Some(spec) = spec_for(kind, en.key) else { continue };
        for p in expand(&en.path) {
            let Some(m) = to_device(en.conv, spec.default).and_then(|val| setter(&p, val)) else { continue };
            out.push((m.to_beacn_key(v), read_bytes(&m, v)));
        }
    }
    out
}

/// The register a simulated device keeps one setting in, holding `x`, so
/// the self-test can change it as another computer would. Only settings
/// with one view (the EQ, gate and compressor have two).
pub fn sim_register_for(kind: DeviceKind, v: VersionNumber, key: &str, x: f64) -> Option<([u8; 3], [u8; 4])> {
    let en = entries(kind, v).into_iter().find(|e| e.key == key && !e.path.contains('{'))?;
    let x = spec_for(kind, key)?.validate(x).ok()?;
    let m = to_device(en.conv, x).and_then(|val| setter(&en.path, val))?;
    Some((m.to_beacn_key(v), read_bytes(&m, v)))
}

/// Settings as a device at its defaults would give them, for tests.
#[cfg(test)]
pub fn default_settings(kind: DeviceKind, v: VersionNumber) -> DeviceSettings {
    let mut s = DeviceSettings::new(kind, v);
    for en in entries(kind, v) {
        let Some(spec) = spec_for(kind, en.key) else { continue };
        for p in expand(&en.path) {
            if let Some(m) = to_device(en.conv, spec.default).and_then(|val| setter(&p, val)) {
                s.record(&m);
            }
        }
    }
    s
}

/// The four bytes a device answers a read with for this value. Almost
/// always what a "set" sends; balance is the one setting beacn-lib sends as
/// a decimal number but reads back as a whole one.
pub fn read_bytes(m: &Message, v: VersionNumber) -> [u8; 4] {
    if let Some((p, val)) = path_and_value(m)
        && p == "Controls.Balance"
        && let Some(x) = val.as_i64()
    {
        return (x as i32).to_le_bytes();
    }
    m.to_beacn_value(v)
}

/// Check a spec range fits the device's range: true when the app's lowest,
/// default and highest values all turn into a device message.
#[cfg(test)]
fn fits(kind: DeviceKind, v: VersionNumber, en: &Entry) -> Result<(), String> {
    let spec = spec_for(kind, en.key).ok_or("no spec")?;
    let values: Vec<f64> = match spec.kind {
        SpecKind::Float { min, max, .. } => vec![min, spec.default, max],
        SpecKind::Bool => vec![0.0, 1.0],
        SpecKind::Choice(o) => (0..o.len()).map(|i| i as f64).collect(),
        SpecKind::Color => vec![0.0, spec.default, 16_777_215.0],
    };
    for p in expand(&en.path) {
        for x in &values {
            let val = to_device(en.conv, *x).ok_or(format!("{x} has no device value"))?;
            let m = setter(&p, val.clone()).ok_or(format!("{p} = {val} isn't a device message"))?;
            // Encoding checks the device's range (beacn-lib refuses values
            // outside it), then decode it the way a reply is decoded.
            let bytes = std::panic::catch_unwind(|| (m.to_beacn_key(v), read_bytes(&m, v)))
                .map_err(|_| format!("{p} = {val} is outside the device's range"))?;
            let mut reply = [0u8; 8];
            reply[..3].copy_from_slice(&bytes.0);
            reply[3] = 0xa4;
            reply[4..].copy_from_slice(&bytes.1);
            let back = std::panic::catch_unwind(|| Message::from_beacn_message(reply, device_type(kind), v))
                .map_err(|_| format!("{p} = {val} can't be read back"))?;
            let (bp, bv) = path_and_value(&back).ok_or("reply has no value")?;
            if bp != p {
                return Err(format!("{p} reads back as {bp}"));
            }
            let got = to_app(en.conv, &bv).ok_or(format!("{p}: reply {bv} isn't a value"))?;
            if (got - x).abs() > 1e-3 {
                return Err(format!("{p}: wrote {x}, read back {got}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: VersionNumber = VersionNumber(1, 2, 1, 50);
    const BOUNDARY: VersionNumber = VersionNumber(1, 3, 0, 0);
    const NEW: VersionNumber = VersionNumber(1, 3, 2, 40);
    const ALL: [VersionNumber; 3] = [OLD, BOUNDARY, NEW];
    const AUDIO: [DeviceKind; 2] = [DeviceKind::Mic, DeviceKind::Studio];

    #[test]
    fn kept_entries_match_a_fresh_build() {
        for kind in AUDIO {
            for v in ALL {
                let t = device_type(kind);
                let fresh: Vec<Entry> = all_entries(kind, v)
                    .into_iter()
                    .filter(|en| expand(&en.path).iter().all(|p| getter(p).is_some_and(|m| m.is_valid_for(t, v))))
                    .collect();
                // The first call builds the list, the second comes from the
                // kept copy; both must be the same as building it fresh.
                assert_eq!(entries(kind, v), fresh, "{kind:?} {v:?}");
                assert_eq!(entries(kind, v), fresh, "{kind:?} {v:?} (kept)");
            }
        }
    }

    #[test]
    fn every_entry_is_a_real_device_message() {
        for kind in AUDIO {
            for v in ALL {
                for en in all_entries(kind, v) {
                    for p in expand(&en.path) {
                        assert!(getter(&p).is_some(), "{kind:?}: {} -> {p} isn't a beacn-lib message", en.key);
                    }
                }
            }
        }
    }

    #[test]
    fn every_setting_is_on_the_device_or_kept_by_the_app() {
        for kind in AUDIO {
            for s in specs_for(kind) {
                let mapped = ALL.iter().any(|v| entries(kind, *v).iter().any(|en| en.key == s.key));
                assert!(mapped || APP_KEPT.contains(&s.key), "{kind:?}: {} has no device message", s.key);
                assert!(!(mapped && APP_KEPT.contains(&s.key)), "{} is both", s.key);
            }
        }
    }

    #[test]
    fn ranges_and_choices_match_the_device() {
        for kind in AUDIO {
            for v in ALL {
                for en in entries(kind, v) {
                    if let Err(why) = fits(kind, v, &en) {
                        panic!("{kind:?} {v}: {}: {why}", en.key);
                    }
                    if let (Conv::Choice(names), Some(SpecKind::Choice(opts))) = (en.conv, spec_for(kind, en.key).map(|s| s.kind)) {
                        assert_eq!(names.len(), opts.len(), "{}: device and app choices differ in number", en.key);
                    }
                }
            }
        }
    }

    #[test]
    fn firmware_decides_the_headphone_eq() {
        for kind in AUDIO {
            assert!(has_key(kind, NEW, "headphones.eq.left.band9.q"));
            assert!(has_key(kind, NEW, "headphones.balance"));
            assert!(!has_key(kind, NEW, "headphones.eq.bass.amount"));
            for v in [OLD, BOUNDARY] {
                assert!(has_key(kind, v, "headphones.eq.treble.amount"));
                assert!(!has_key(kind, v, "headphones.eq.left.band1.on"));
                assert!(!has_key(kind, v, "headphones.eq.linked"));
                assert!(!has_key(kind, v, "headphones.mono"));
            }
        }
        assert!(has_key(DeviceKind::Studio, NEW, "studio.phantom"));
        assert!(!has_key(DeviceKind::Mic, NEW, "studio.phantom"));
        assert!(has_key(DeviceKind::Mic, NEW, "mic.mute"), "kept by the app");
        assert!(has_key(DeviceKind::Mix, NEW, "display.brightness"));
    }

    #[test]
    fn the_fetch_list_asks_once_for_each_value() {
        for kind in AUDIO {
            for v in ALL {
                let list = fetch_list(kind, v);
                let t = device_type(kind);
                assert!(list.iter().all(|m| m.is_valid_for(t, v)));
                let mut keys: Vec<_> = list.iter().map(|m| m.to_beacn_key(v)).collect();
                let n = keys.len();
                keys.sort();
                keys.dedup();
                assert_eq!(keys.len(), n, "{kind:?} {v}: two reads of the same value");
                // Both views of the 9-band EQ, gate and compressor.
                assert!(n > 2 * 9 * 5 + 2 * 5 + 2 * 6, "{kind:?} {v}: only {n} reads");
            }
        }
    }

    #[test]
    fn simulated_registers_read_back_as_the_defaults() {
        for kind in AUDIO {
            for v in ALL {
                let mut s = DeviceSettings::new(kind, v);
                let regs: HashMap<_, _> = sim_registers(kind, v).into_iter().collect();
                for m in fetch_list(kind, v) {
                    let key = m.to_beacn_key(v);
                    let value = regs.get(&key).unwrap_or_else(|| panic!("{kind:?}: nothing seeded for {m:?}"));
                    let mut reply = [0u8; 8];
                    reply[..3].copy_from_slice(&key);
                    reply[3] = 0xa4;
                    reply[4..].copy_from_slice(value);
                    s.record(&Message::from_beacn_message(reply, device_type(kind), v));
                }
                assert_eq!(s.missing, 0);
                for en in entries(kind, v) {
                    let want = spec_for(kind, en.key).unwrap().default;
                    assert_eq!(s.read(en.key), Some(want), "{kind:?} {v}: {}", en.key);
                }
            }
        }
    }

    #[test]
    fn view_keys_follow_the_devices_view() {
        let mut s = DeviceSettings::new(DeviceKind::Mic, NEW);
        let put = |s: &mut DeviceSettings, p: &str, v: Value| {
            s.values.insert(p.to_string(), v);
        };
        put(&mut s, "EQMicrophone.Gain.Simple.Band3", json!(2.5));
        put(&mut s, "EQMicrophone.Gain.Advanced.Band3", json!(-4.0));
        assert_eq!(s.read("eq.band3.gain"), None, "no view known yet");
        put(&mut s, "EQMicrophone.Mode", json!("Simple"));
        assert_eq!(s.read("eq.band3.gain"), Some(2.5));
        put(&mut s, "EQMicrophone.Mode", json!("Advanced"));
        assert_eq!(s.read("eq.band3.gain"), Some(-4.0));
        assert_eq!(s.read("eq.mode"), Some(1.0));
        put(&mut s, "EQMicrophone.Mode", json!("Sideways"));
        assert_eq!(s.read("eq.band3.gain"), None, "an unknown view reads as missing");
        assert_eq!(s.read("eq.mode"), None);
    }

    #[test]
    fn conversions_are_careful() {
        assert_eq!(to_app(Conv::Num, &json!(0.71f32)), Some(0.71));
        assert_eq!(to_app(Conv::Num, &json!("x")), None);
        assert_eq!(to_app(Conv::Choice(VIEWS), &json!("Advanced")), Some(1.0));
        assert_eq!(to_app(Conv::Choice(VIEWS), &json!("Nope")), None);
        assert_eq!(to_app(Conv::Color, &json!({"red": 0x12, "green": 0x34, "blue": 0x56, "alpha": 0})), Some(0x123456 as f64));
        assert_eq!(to_app(Conv::Color, &json!({"red": 300, "green": 0, "blue": 0})), None);
        assert_eq!(to_device(Conv::Choice(VIEWS), 2.0), None);
        assert_eq!(to_device(Conv::Num, f64::NAN), None);
        assert_eq!(to_device(Conv::Color, 0x123456 as f64), Some(json!({"red": 0x12, "green": 0x34, "blue": 0x56, "alpha": 0})));
        assert_eq!(parse_version("1.3.2.40"), Some(NEW));
        assert_eq!(parse_version("1.2"), None);
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("1.x.0.0"), None);
    }

    #[test]
    fn changes_are_checked_before_they_can_be_sent() {
        for kind in [DeviceKind::Mic, DeviceKind::Studio] {
            for v in [NEW, OLD] {
                let s = default_settings(kind, v);
                for spec in specs_for(kind) {
                    if !has_key(kind, v, spec.key) || APP_KEPT.contains(&spec.key) || SHOW_ONLY.contains(&spec.key) {
                        assert!(checked_change(&s, spec.key, spec.default).is_err(), "{} {}", kind.label(), spec.key);
                        continue;
                    }
                    let good = match spec.kind {
                        SpecKind::Float { min, max, .. } => vec![min, max, spec.validate((min + max) / 2.0).unwrap()],
                        SpecKind::Bool => vec![0.0, 1.0],
                        SpecKind::Choice(o) => (0..o.len()).map(|i| i as f64).collect(),
                        SpecKind::Color => vec![0.0, 16_777_215.0, 0x3fe0ff as f64],
                    };
                    for x in good {
                        let c = checked_change(&s, spec.key, x).unwrap_or_else(|e| panic!("{} {} = {x}: {e}", kind.label(), spec.key));
                        assert!(c.message.is_device_message_set());
                        assert_eq!(c.key, spec.key);
                    }
                    let bad = match spec.kind {
                        SpecKind::Float { min, max, .. } => vec![min - 1.0, max + 1.0, f64::NAN, f64::INFINITY],
                        SpecKind::Bool => vec![2.0, -1.0, 0.5],
                        SpecKind::Choice(o) => vec![o.len() as f64, -1.0, 0.5],
                        SpecKind::Color => vec![-1.0, 16_777_216.0, 1.5],
                    };
                    for x in bad {
                        assert!(checked_change(&s, spec.key, x).is_err(), "{} {} accepted {x}", kind.label(), spec.key);
                    }
                }
            }
        }
    }

    #[test]
    fn a_change_needs_the_view_to_be_known() {
        let mut s = default_settings(DeviceKind::Mic, NEW);
        s.values.remove("EQMicrophone.Mode");
        assert!(checked_change(&s, "eq.band1.gain", 1.0).is_err());
        s.values.insert("EQMicrophone.Mode".into(), json!("Sideways"));
        assert!(checked_change(&s, "eq.band1.gain", 1.0).is_err());
        assert!(checked_change(&s, "mic.gain", 10.0).is_ok(), "settings without views still work");
    }

    #[test]
    fn set_messages_use_the_current_view() {
        let mut s = DeviceSettings::new(DeviceKind::Studio, NEW);
        s.values.insert("Compressor.Mode".into(), json!("Advanced"));
        let m = set_message(&s, "compressor.ratio", 4.0).unwrap();
        assert_eq!(path_and_value(&m), Some(("Compressor.Ratio.Advanced".into(), json!(4.0))));
        assert!(set_message(&s, "mic.mute", 1.0).is_none(), "kept by the app, never sent");
        assert!(set_message(&s, "light.mode", 9.0).is_none(), "not a choice");
    }
}

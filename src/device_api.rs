// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The device interface: the one boundary every Beacn device reaches the app
//! through.
//!
//! The screens never talk to USB or to beacn-lib directly. They ask a
//! [`DeviceBackend`] which devices are there, read and change settings by
//! their key (for example `"compressor.threshold"`), and listen for events.
//! Today two backends exist:
//!
//! - `DemoBackend` (pretend devices kept in memory, for demo mode and tests)
//! - `ScanBackend` (real devices found by the live USB watcher: their
//!   settings are read, and checked changes are sent to them)
//!
//! The screens don't care which backend a device comes from, and the shared
//! checks in [`contract`] run against every backend.
//!
//! Every setting is a plain number (`f64`). On/off settings are 0 or 1, a
//! choice is the index of the option, and a colour is `0xRRGGBB`. Each
//! setting's range, step and meaning is described by its [`SettingSpec`] in
//! [`crate::schema`].

use std::fmt;

/// The four kinds of Beacn hardware, and any other mic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    Mic,
    Studio,
    Mix,
    MixCreate,
    /// A mic that isn't Beacn's, once the person picked it for the mixer.
    /// The computer does its voice work (src/voice.rs).
    Other,
}

impl DeviceKind {
    pub const ALL: [DeviceKind; 5] = [DeviceKind::Mic, DeviceKind::Studio, DeviceKind::Mix, DeviceKind::MixCreate, DeviceKind::Other];

    /// Name shown in the window. "Beacn" only describes the hardware.
    pub fn label(self) -> &'static str {
        match self {
            DeviceKind::Mic => "Beacn Mic",
            DeviceKind::Studio => "Beacn Studio",
            DeviceKind::Mix => "Beacn Mix",
            DeviceKind::MixCreate => "Beacn Mix Create",
            DeviceKind::Other => "Other mic",
        }
    }

    /// Short id used in JSON for the window.
    pub fn code(self) -> &'static str {
        match self {
            DeviceKind::Mic => "mic",
            DeviceKind::Studio => "studio",
            DeviceKind::Mix => "mix",
            DeviceKind::MixCreate => "mixcreate",
            DeviceKind::Other => "other",
        }
    }

    /// Anything the person talks into.
    pub fn has_mic(self) -> bool {
        self.has_audio() || self == DeviceKind::Other
    }

    /// Mic and Studio carry the voice processing, headphones and lighting.
    pub fn has_audio(self) -> bool {
        matches!(self, DeviceKind::Mic | DeviceKind::Studio)
    }
}

/// One device as the app sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    /// Stable id for this run, unique across all backends (for example
    /// `demo:mic-1` or `usb:1-4`).
    pub id: String,
    pub kind: DeviceKind,
    pub serial: String,
    pub firmware: String,
    /// True for demo devices. Nothing is ever sent to hardware for them.
    pub pretend: bool,
    /// True when the backend can change settings on this device.
    pub writable: bool,
    /// Set when the device was found but can't be opened (for example no
    /// permission). The window shows this instead of the settings.
    pub problem: Option<String>,
}

/// What can go wrong when reading or changing a setting.
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceError {
    /// No device with that id (it may have been unplugged).
    UnknownDevice(String),
    /// This kind of device has no setting with that key.
    UnknownSetting(String),
    /// The value is outside the setting's range, or isn't a valid choice.
    OutOfRange { key: String, value: f64 },
    /// The backend can't do this yet (for example real hardware before the
    /// driver work starts).
    Unsupported(String),
    /// Talking to the device failed. (Used by the hardware backend, which
    /// comes after the foundation.)
    #[allow(dead_code)]
    Io(String),
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeviceError::UnknownDevice(id) => write!(f, "no device called {id} is connected"),
            DeviceError::UnknownSetting(k) => write!(f, "this device has no setting called {k}"),
            DeviceError::OutOfRange { key, value } => write!(f, "{value} is outside the range for {key}"),
            DeviceError::Unsupported(why) => write!(f, "{why}"),
            DeviceError::Io(why) => write!(f, "couldn't talk to the device: {why}"),
        }
    }
}

impl std::error::Error for DeviceError {}

/// Something that happened, for the window to react to.
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceEvent {
    Attached(DeviceInfo),
    Removed(String),
    /// A setting changed, by the app or on the device itself.
    Changed { id: String, key: String, value: f64 },
}

/// The interface every device backend implements.
///
/// Rules every backend must follow (checked by [`contract`]):
/// - ids are unique and stable while a device stays plugged in;
/// - every key `keys` lists reads back a valid value, and every other key in
///   the device's schema fails with `Unsupported` (older firmware, or a
///   setting a real device didn't give);
/// - `write` checks the value against the schema first, and a refused write
///   changes nothing;
/// - `write` returns the value actually stored (snapped to the setting's step);
/// - an unplugged device's id gives `UnknownDevice` from then on.
pub trait DeviceBackend: Send {
    /// Short name for logs.
    fn name(&self) -> &'static str;

    /// Devices this backend has right now.
    fn devices(&self) -> Vec<DeviceInfo>;

    /// Read one setting.
    fn read(&self, id: &str, key: &str) -> Result<f64, DeviceError>;

    /// Change one setting. Returns the value stored.
    fn write(&mut self, id: &str, key: &str, value: f64) -> Result<f64, DeviceError>;

    /// Take any events that happened since the last call.
    fn poll(&mut self) -> Vec<DeviceEvent>;

    /// Find one device by id.
    fn device(&self, id: &str) -> Option<DeviceInfo> {
        self.devices().into_iter().find(|d| d.id == id)
    }

    /// The settings this device has right now, in schema order. Usually
    /// every key in its kind's schema; a real device can have fewer (older
    /// firmware, or settings it didn't give when it was read).
    fn keys(&self, id: &str) -> Result<Vec<&'static str>, DeviceError> {
        let dev = self.device(id).ok_or_else(|| DeviceError::UnknownDevice(id.to_string()))?;
        Ok(crate::schema::specs_for(dev.kind).iter().map(|s| s.key).collect())
    }

    /// Read every setting the device has, in schema order.
    #[allow(dead_code)] // for profiles (stage 4)
    fn read_all(&self, id: &str) -> Result<Vec<(&'static str, f64)>, DeviceError> {
        self.keys(id)?.into_iter().map(|k| self.read(id, k).map(|v| (k, v))).collect()
    }
}

/// Shared checks that every backend must pass. The demo backend runs them in
/// its tests today; the real hardware backend will run the same ones.
#[cfg(test)]
pub mod contract {
    use super::*;
    use crate::schema::{SettingSpec, SpecKind, spec_for};

    /// Run every check on one backend that already has at least one device.
    pub fn check_all(b: &mut dyn DeviceBackend) {
        read_all_matches_single_reads(b);
        ids_are_unique(b);
        unknown_device_is_refused(b);
        unknown_setting_is_refused(b);
        reads_are_valid(b);
        writes_round_trip(b);
        refused_writes_change_nothing(b);
    }

    pub fn read_all_matches_single_reads(b: &dyn DeviceBackend) {
        for d in b.devices() {
            if let Ok(all) = b.read_all(&d.id) {
                assert_eq!(all.len(), b.keys(&d.id).unwrap().len());
                for (k, v) in all {
                    assert_eq!(b.read(&d.id, k).unwrap(), v);
                }
            }
        }
    }

    pub fn ids_are_unique(b: &dyn DeviceBackend) {
        let devs = b.devices();
        let mut ids: Vec<_> = devs.iter().map(|d| d.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), devs.len(), "{}: device ids must be unique", b.name());
        for d in &devs {
            assert!(!d.id.is_empty(), "{}: empty device id", b.name());
        }
    }

    pub fn unknown_device_is_refused(b: &mut dyn DeviceBackend) {
        assert!(matches!(b.read("no-such-device", "mic.gain"), Err(DeviceError::UnknownDevice(_))));
        assert!(matches!(b.write("no-such-device", "mic.gain", 1.0), Err(DeviceError::UnknownDevice(_))));
    }

    pub fn unknown_setting_is_refused(b: &mut dyn DeviceBackend) {
        for d in b.devices() {
            assert!(
                matches!(b.read(&d.id, "no.such.key"), Err(DeviceError::UnknownSetting(_) | DeviceError::Unsupported(_))),
                "{}: unknown key on {} must be refused",
                b.name(),
                d.id
            );
            assert!(matches!(
                b.write(&d.id, "no.such.key", 0.0),
                Err(DeviceError::UnknownSetting(_) | DeviceError::Unsupported(_))
            ));
        }
    }

    pub fn reads_are_valid(b: &dyn DeviceBackend) {
        for d in b.devices() {
            let keys = b.keys(&d.id).unwrap();
            let specs = crate::schema::specs_for(d.kind);
            for k in &keys {
                assert!(specs.iter().any(|s| s.key == *k), "{}: {} lists {k}, which isn't in its schema", b.name(), d.id);
            }
            for s in specs {
                match b.read(&d.id, s.key) {
                    Ok(v) => {
                        assert!(keys.contains(&s.key), "{}: {} reads {} but doesn't list it", b.name(), d.id, s.key);
                        assert!(
                            s.validate(v).is_ok_and(|ok| ok == v),
                            "{}: {} read {v} for {}, which its own schema refuses",
                            b.name(),
                            d.id,
                            s.key
                        );
                    }
                    Err(DeviceError::Unsupported(_)) => {
                        assert!(!keys.contains(&s.key), "{}: {} lists {} but can't read it", b.name(), d.id, s.key)
                    }
                    Err(e) => panic!("{}: reading {} on {} failed: {e}", b.name(), s.key, d.id),
                }
            }
        }
    }

    pub fn writes_round_trip(b: &mut dyn DeviceBackend) {
        for d in b.devices().into_iter().filter(|d| d.writable) {
            for s in b.keys(&d.id).unwrap().into_iter().filter_map(|k| spec_for(d.kind, k)) {
                let before = b.read(&d.id, s.key).unwrap();
                if crate::beacn_model::SHOW_ONLY.contains(&s.key) {
                    // Shown but not changeable yet: refused, and nothing changes.
                    for v in sample_values(s) {
                        assert!(b.write(&d.id, s.key, v).is_err(), "{}: {} is show-only but took {v}", b.name(), s.key);
                        assert_eq!(b.read(&d.id, s.key).unwrap(), before, "{}: refused {} still changed", b.name(), s.key);
                    }
                    continue;
                }
                for v in sample_values(s) {
                    let stored = b.write(&d.id, s.key, v).unwrap_or_else(|e| panic!("{}: write {} = {v}: {e}", b.name(), s.key));
                    assert_eq!(b.read(&d.id, s.key).unwrap(), stored, "{}: {} didn't read back", b.name(), s.key);
                }
                b.write(&d.id, s.key, before).unwrap();
            }
        }
    }

    pub fn refused_writes_change_nothing(b: &mut dyn DeviceBackend) {
        for d in b.devices().into_iter().filter(|d| d.writable) {
            for s in b.keys(&d.id).unwrap().into_iter().filter_map(|k| spec_for(d.kind, k)) {
                let before = b.read(&d.id, s.key).unwrap();
                for bad in bad_values(s) {
                    assert!(
                        matches!(b.write(&d.id, s.key, bad), Err(DeviceError::OutOfRange { .. })),
                        "{}: {} accepted bad value {bad}",
                        b.name(),
                        s.key
                    );
                    assert_eq!(b.read(&d.id, s.key).unwrap(), before, "{}: refused write changed {}", b.name(), s.key);
                }
            }
        }
    }

    /// Good values for a setting: its ends and middle.
    pub fn sample_values(s: &SettingSpec) -> Vec<f64> {
        match s.kind {
            SpecKind::Float { min, max, .. } => vec![min, max, s.validate((min + max) / 2.0).unwrap()],
            SpecKind::Bool => vec![0.0, 1.0],
            SpecKind::Choice(opts) => (0..opts.len()).map(|i| i as f64).collect(),
            SpecKind::Color => vec![0.0, 16_777_215.0, 0x3fe0ff as f64],
        }
    }

    /// Values a setting must refuse.
    pub fn bad_values(s: &SettingSpec) -> Vec<f64> {
        let mut v = vec![f64::NAN, f64::INFINITY];
        match s.kind {
            SpecKind::Float { min, max, .. } => v.extend([min - 1.0, max + 1.0]),
            SpecKind::Bool => v.extend([2.0, -1.0, 0.5]),
            SpecKind::Choice(opts) => v.extend([-1.0, opts.len() as f64, 0.5]),
            SpecKind::Color => v.extend([-1.0, 16_777_216.0, 1.5]),
        }
        v
    }
}

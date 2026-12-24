// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The window's side of a device's own settings kept as a profile (see
//! `Hub::keep_own`), and self-test helpers that change a setting on a
//! simulated device the way another computer would, and unplug it and plug it
//! straight back in.
//!
//! The note says which kind of device it was and the two profiles' names,
//! never a serial number.

use crate::device_hub::qobject;
use crate::hub::Kept;
use cxx_qt_lib::QString;
use std::pin::Pin;

/// The note for the window: the kept profile, the device's short name and
/// the profile that went on it anyway.
pub fn kept_json(k: &Kept) -> String {
    let device = k.kind.label().trim_start_matches("Beacn ");
    serde_json::json!({ "profile": k.profile, "device": device, "active": k.active, "full": k.full }).to_string()
}

impl qobject::DeviceHub {
    /// The note was closed: the next one waiting, if any, shows.
    pub fn clear_kept(mut self: Pin<&mut Self>) {
        let next = self.as_mut().hub_mut().take_kept().map(|k| kept_json(&k)).unwrap_or_default();
        self.set_kept_json(QString::from(&next));
    }

    /// One of the profiles shown was renamed (to `new`) or deleted (None):
    /// the note showing follows it, or closes if its profile was deleted
    /// (so "Use those settings" can't point at a profile that's gone). The
    /// notes waiting their turn follow it in `Hub`. Pretend profiles change
    /// nothing: no note is about them.
    pub(crate) fn kept_note_follow(self: Pin<&mut Self>, old: &str, new: Option<&str>) {
        if !self.hub().own_profiles_shown() {
            return;
        }
        let Ok(mut note) = serde_json::from_str::<serde_json::Value>(&self.kept_json().to_string()) else { return };
        let Some(new) = new else {
            if note["profile"] == old {
                self.clear_kept();
            }
            return;
        };
        let mut changed = false;
        for field in ["profile", "active"] {
            if note[field] == old {
                note[field] = new.into();
                changed = true;
            }
        }
        if changed {
            self.set_kept_json(QString::from(&note.to_string()));
        }
    }

    pub fn sim_set_setting(self: Pin<&mut Self>, serial: &QString, key: &QString, value: f64) -> bool {
        let Some(dev) = sim_device(&serial.to_string()) else { return false };
        let kind = crate::usb_backend::kind_of(dev.kind());
        match crate::beacn_model::sim_register_for(kind, dev.firmware(), &key.to_string(), value) {
            Some((k, v)) => {
                dev.set_register(k, v);
                true
            }
            None => false,
        }
    }

    pub fn sim_kept_full(self: Pin<&mut Self>) -> bool {
        if beacn_lib::sim::current().is_none() {
            return false;
        }
        let active = self.hub().shown_profiles().active_name().to_string();
        let k = Kept { profile: String::new(), kind: crate::device_api::DeviceKind::Mic, active, full: true };
        self.set_kept_json(QString::from(&kept_json(&k)));
        true
    }

    pub fn sim_replug(self: Pin<&mut Self>, serial: &QString) -> bool {
        let (Some(bus), Some(dev)) = (beacn_lib::sim::current(), sim_device(&serial.to_string())) else { return false };
        let spec = dev.spec();
        dev.unplug();
        bus.plug(spec);
        true
    }
}

/// The plugged-in simulated device with this serial.
fn sim_device(serial: &str) -> Option<beacn_lib::sim::SimDevice> {
    beacn_lib::sim::current()?.devices().into_iter().find(|d| d.serial() == serial && d.is_plugged())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_api::DeviceKind;

    #[test]
    fn the_note_names_the_kind_and_the_profiles_only() {
        let k = Kept { profile: "On device: Mic".into(), kind: DeviceKind::Mic, active: "My settings".into(), full: false };
        let v: serde_json::Value = serde_json::from_str(&kept_json(&k)).unwrap();
        assert_eq!(v, serde_json::json!({ "profile": "On device: Mic", "device": "Mic", "active": "My settings", "full": false }));
    }
}

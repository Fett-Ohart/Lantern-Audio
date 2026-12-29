// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Pretend devices for demo mode and tests.
//!
//! They live only in memory: nothing here touches USB or any real device.
//! Every setting starts at its default, with a few changed so the screens
//! look lived-in.

use crate::device_api::{DeviceBackend, DeviceError, DeviceEvent, DeviceInfo, DeviceKind};
use crate::beacn_model::{NOT_ON_FIRMWARE, has_key, parse_version};
use crate::schema::{spec_for, specs_for};
use std::collections::HashMap;

pub struct DemoBackend {
    devices: Vec<DeviceInfo>,
    values: HashMap<(String, &'static str), f64>,
    events: Vec<DeviceEvent>,
    next: u32,
}

impl Default for DemoBackend {
    fn default() -> Self {
        Self::with_devices(&[DeviceKind::Mic, DeviceKind::Studio, DeviceKind::MixCreate])
    }
}

impl DemoBackend {
    /// An empty backend with no devices.
    pub fn empty() -> Self {
        Self { devices: vec![], values: HashMap::new(), events: vec![], next: 1 }
    }

    pub fn with_devices(kinds: &[DeviceKind]) -> Self {
        let mut b = Self::empty();
        for k in kinds {
            b.plug(*k);
        }
        b.events.clear(); // the starting devices aren't news
        b
    }

    /// Add a pretend device, as if it was just plugged in. Returns its id.
    pub fn plug(&mut self, kind: DeviceKind) -> String {
        let n = self.next;
        self.next += 1;
        let id = format!("demo:{}-{n}", kind.code());
        let info = DeviceInfo {
            id: id.clone(),
            kind,
            serial: format!("DEMO-{}-{n:02}", kind.code().to_uppercase()),
            // The same versions the simulated devices report, so demo mode
            // shows the settings that firmware has.
            firmware: match kind {
                DeviceKind::Mic => "1.3.2.40",
                DeviceKind::Studio => "1.3.0.12",
                DeviceKind::Mix | DeviceKind::MixCreate => "1.1.4.7",
                // (Never shown.)
                DeviceKind::Other => "1.0.0.0",
            }
            .to_string(),
            pretend: true,
            writable: true,
            problem: None,
        };
        let fw = parse_version(&info.firmware).expect("demo firmware is a version");
        for s in specs_for(kind).iter().filter(|s| has_key(kind, fw, s.key)) {
            self.values.insert((id.clone(), s.key), s.default);
        }
        // A lived-in look: a gentle voice EQ curve, a bit of headphone EQ
        // and more gain.
        for (k, v) in [
            ("eq.band2.gain", 2.5),
            ("eq.band3.gain", -3.0),
            ("eq.band4.gain", 1.5),
            ("eq.band5.gain", 3.0),
            ("eq.band5.q", 1.2),
            ("mic.gain", if kind == DeviceKind::Studio { 34.0 } else { 14.0 }),
            ("headphones.eq.left.band2.gain", 2.0),
            ("headphones.eq.left.band8.gain", -1.5),
            ("headphones.eq.right.band2.gain", 2.0),
            ("headphones.eq.right.band8.gain", -1.5),
            // A pretend second computer is on the Studio's second port
            // (`crate::second_port::demo`), which needs driverless mode off.
            ("studio.driverless", 0.0),
            ("studio.link_monitor_volume", 80.0),
        ] {
            let key = (id.clone(), k);
            if let Some(slot) = self.values.get_mut(&key) {
                *slot = v;
            }
        }
        self.devices.push(info.clone());
        self.events.push(DeviceEvent::Attached(info));
        id
    }

    /// Remove a pretend device, as if it was unplugged.
    pub fn unplug(&mut self, id: &str) -> bool {
        let before = self.devices.len();
        self.devices.retain(|d| d.id != id);
        if self.devices.len() == before {
            return false;
        }
        self.values.retain(|(dev, _), _| dev != id);
        self.events.push(DeviceEvent::Removed(id.to_string()));
        true
    }

    fn kind_of(&self, id: &str) -> Result<DeviceKind, DeviceError> {
        self.devices.iter().find(|d| d.id == id).map(|d| d.kind).ok_or_else(|| DeviceError::UnknownDevice(id.to_string()))
    }
}

impl DeviceBackend for DemoBackend {
    fn name(&self) -> &'static str {
        "demo"
    }

    fn devices(&self) -> Vec<DeviceInfo> {
        self.devices.clone()
    }

    fn keys(&self, id: &str) -> Result<Vec<&'static str>, DeviceError> {
        let kind = self.kind_of(id)?;
        Ok(specs_for(kind).iter().map(|s| s.key).filter(|k| self.values.contains_key(&(id.to_string(), *k))).collect())
    }

    fn read(&self, id: &str, key: &str) -> Result<f64, DeviceError> {
        let kind = self.kind_of(id)?;
        let s = spec_for(kind, key).ok_or_else(|| DeviceError::UnknownSetting(key.to_string()))?;
        self.values.get(&(id.to_string(), s.key)).copied().ok_or_else(|| DeviceError::Unsupported(NOT_ON_FIRMWARE.into()))
    }

    fn write(&mut self, id: &str, key: &str, value: f64) -> Result<f64, DeviceError> {
        let kind = self.kind_of(id)?;
        let s = spec_for(kind, key).ok_or_else(|| DeviceError::UnknownSetting(key.to_string()))?;
        if !self.values.contains_key(&(id.to_string(), s.key)) {
            return Err(DeviceError::Unsupported(NOT_ON_FIRMWARE.into()));
        }
        let stored = s.validate(value)?;
        if crate::beacn_model::SHOW_ONLY.contains(&s.key) {
            return Err(DeviceError::Unsupported(crate::beacn_model::NOT_CHANGEABLE_YET.into()));
        }
        let old = self.values.insert((id.to_string(), s.key), stored);
        if old != Some(stored) {
            self.events.push(DeviceEvent::Changed { id: id.to_string(), key: s.key.to_string(), value: stored });
        }
        Ok(stored)
    }

    fn poll(&mut self) -> Vec<DeviceEvent> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_api::contract;

    #[test]
    fn passes_the_shared_device_checks() {
        let mut b = DemoBackend::with_devices(&DeviceKind::ALL);
        contract::check_all(&mut b);
    }

    #[test]
    fn default_demo_has_mic_studio_and_mix_create() {
        let kinds: Vec<_> = DemoBackend::default().devices().iter().map(|d| d.kind).collect();
        assert_eq!(kinds, vec![DeviceKind::Mic, DeviceKind::Studio, DeviceKind::MixCreate]);
        assert!(DemoBackend::default().devices().iter().all(|d| d.pretend && d.serial.starts_with("DEMO-")));
    }

    #[test]
    fn plug_and_unplug_send_events() {
        let mut b = DemoBackend::empty();
        let id = b.plug(DeviceKind::Mic);
        assert!(matches!(b.poll().as_slice(), [DeviceEvent::Attached(d)] if d.id == id));
        assert!(b.poll().is_empty(), "events are only given once");
        assert!(b.unplug(&id));
        assert_eq!(b.poll(), vec![DeviceEvent::Removed(id.clone())]);
        assert!(matches!(b.read(&id, "mic.gain"), Err(DeviceError::UnknownDevice(_))));
        assert!(!b.unplug(&id), "unplugging twice does nothing");
    }

    #[test]
    fn a_change_sends_one_event_and_a_repeat_sends_none() {
        let mut b = DemoBackend::with_devices(&[DeviceKind::Mic]);
        let id = b.devices()[0].id.clone();
        b.write(&id, "compressor.ratio", 4.0).unwrap();
        b.write(&id, "compressor.ratio", 4.0).unwrap();
        assert_eq!(b.poll(), vec![DeviceEvent::Changed { id, key: "compressor.ratio".into(), value: 4.0 }]);
    }

    #[test]
    fn ids_stay_unique_after_replugging() {
        let mut b = DemoBackend::empty();
        let a = b.plug(DeviceKind::Mic);
        b.unplug(&a);
        let c = b.plug(DeviceKind::Mic);
        assert_ne!(a, c);
    }

    #[test]
    fn devices_keep_their_own_settings() {
        let mut b = DemoBackend::with_devices(&[DeviceKind::Mic, DeviceKind::Mic]);
        let ids: Vec<_> = b.devices().into_iter().map(|d| d.id).collect();
        b.write(&ids[0], "mic.gain", 10.0).unwrap();
        assert_eq!(b.read(&ids[1], "mic.gain").unwrap(), 14.0);
    }

    #[test]
    fn mix_has_no_voice_settings() {
        let b = DemoBackend::with_devices(&[DeviceKind::Mix]);
        let id = b.devices()[0].id.clone();
        assert!(matches!(b.read(&id, "mic.gain"), Err(DeviceError::UnknownSetting(_))));
        assert!(b.read(&id, "display.brightness").is_ok());
    }

    #[test]
    fn many_random_writes_never_break_the_rules() {
        // A small fixed-seed shuffle of good and bad values over every setting.
        let mut b = DemoBackend::with_devices(&DeviceKind::ALL);
        let mut seed: u64 = 0x5eed;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let devs = b.devices();
        for _ in 0..20_000 {
            let d = &devs[(rnd() % devs.len() as u64) as usize];
            let keys = b.keys(&d.id).unwrap();
            let s = spec_for(d.kind, keys[(rnd() % keys.len() as u64) as usize]).unwrap();
            let v = (rnd() % 40_000) as f64 / 3.0 - 6_000.0;
            let before = b.read(&d.id, s.key).unwrap();
            match b.write(&d.id, s.key, v) {
                Ok(stored) => assert_eq!(s.validate(stored), Ok(stored)),
                Err(_) => assert_eq!(b.read(&d.id, s.key).unwrap(), before),
            }
        }
        contract::reads_are_valid(&b);
    }

    #[test]
    fn demo_devices_have_what_their_firmware_has() {
        let b = DemoBackend::with_devices(&[DeviceKind::Mic, DeviceKind::Studio]);
        let ids: Vec<_> = b.devices().into_iter().map(|d| d.id).collect();
        // Newer firmware: an EQ for each ear, not the older bass/mids/treble.
        for id in &ids {
            assert!(b.read(id, "headphones.eq.left.band2.gain").is_ok());
            assert_eq!(b.read(id, "headphones.eq.bass.amount"), Err(DeviceError::Unsupported(NOT_ON_FIRMWARE.into())));
        }
        assert_eq!(b.read(&ids[1], "studio.phantom"), Ok(0.0));
        assert!(matches!(b.read(&ids[0], "studio.phantom"), Err(DeviceError::UnknownSetting(_))));
    }
}

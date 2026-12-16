// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The hub joins every backend into one list for the window: real devices
//! found by the read-only scan, plus pretend ones while demo mode is on.
//!
//! It also remembers which device each page is showing. It's plain Rust with
//! no Qt in it, so all of it is covered by `cargo test`.

use crate::beacn_model::{APP_KEPT, DeviceSettings, NOT_ON_FIRMWARE, has_key};
use crate::demo_backend::DemoBackend;
use crate::device_api::{DeviceBackend, DeviceError, DeviceEvent, DeviceInfo};
use crate::schema::{spec_for, specs_for};
use std::collections::HashMap;

/// Real devices found by the live watcher, with the settings read from
/// each Mic and Studio (stage 2). Read-only for now: changing settings on
/// real hardware is stage 3, so every write says so plainly.
#[derive(Default)]
pub struct ScanBackend {
    devices: Vec<DeviceInfo>,
    settings: HashMap<String, DeviceSettings>,
    events: Vec<DeviceEvent>,
}

/// Shown for every change to a real device until stage 3.
pub const CHANGE_NOT_YET: &str = "Lantern Audio can read this device's settings, but changing them isn't ready yet";

/// Shown for a setting the device didn't give when it was read.
pub const NOT_READ: &str = "This device didn't give this setting when it was read. Press Look again to read it again.";

impl ScanBackend {
    /// Replace the list with a new scan, sending plug and unplug events for
    /// what changed. Devices from a scan bring no settings.
    pub fn set_devices(&mut self, fresh: Vec<DeviceInfo>) {
        for old in &self.devices {
            if !fresh.iter().any(|d| d.id == old.id) {
                self.events.push(DeviceEvent::Removed(old.id.clone()));
            }
        }
        for new in &fresh {
            if !self.devices.iter().any(|d| d.id == new.id) {
                self.events.push(DeviceEvent::Attached(new.clone()));
            }
        }
        self.settings.retain(|id, _| fresh.iter().any(|d| &d.id == id));
        self.devices = fresh;
    }

    /// Add a device the watcher found, or replace it after it was read again.
    /// Settings read before are dropped when the new read brings none.
    pub fn upsert(&mut self, info: DeviceInfo, settings: Option<DeviceSettings>) {
        match settings {
            Some(st) if info.problem.is_none() && st.kind == info.kind => {
                self.settings.insert(info.id.clone(), st);
            }
            _ => {
                self.settings.remove(&info.id);
            }
        }
        match self.devices.iter_mut().find(|d| d.id == info.id) {
            Some(old) => *old = info,
            None => {
                self.events.push(DeviceEvent::Attached(info.clone()));
                self.devices.push(info);
            }
        }
    }

    /// Forget an unplugged device.
    pub fn remove(&mut self, id: &str) {
        let before = self.devices.len();
        self.devices.retain(|d| d.id != id);
        self.settings.remove(id);
        if self.devices.len() != before {
            self.events.push(DeviceEvent::Removed(id.to_string()));
        }
    }

    /// Where a setting's value comes from on this device: the settings read
    /// from it, or the app (Mix settings, and the few a Mic or Studio
    /// doesn't keep itself), or nowhere with the reason why.
    fn value(&self, dev: &DeviceInfo, key: &str) -> Result<f64, DeviceError> {
        let spec = spec_for(dev.kind, key).ok_or_else(|| DeviceError::UnknownSetting(key.to_string()))?;
        if let Some(p) = &dev.problem {
            return Err(DeviceError::Unsupported(p.clone()));
        }
        if !dev.kind.has_audio() || APP_KEPT.contains(&key) {
            // Kept by the app; saving them comes with profiles (stage 4).
            return Ok(spec.default);
        }
        let st = self.settings.get(&dev.id).ok_or_else(|| DeviceError::Unsupported(NOT_READ.into()))?;
        if !has_key(dev.kind, st.firmware, key) {
            return Err(DeviceError::Unsupported(NOT_ON_FIRMWARE.into()));
        }
        // A value the app's own range can't hold is treated as unread rather
        // than shown wrong.
        st.read(key).and_then(|v| spec.validate(v).ok()).ok_or_else(|| DeviceError::Unsupported(NOT_READ.into()))
    }
}

impl DeviceBackend for ScanBackend {
    fn name(&self) -> &'static str {
        "scan"
    }
    fn devices(&self) -> Vec<DeviceInfo> {
        self.devices.clone()
    }
    fn keys(&self, id: &str) -> Result<Vec<&'static str>, DeviceError> {
        let dev = self.device(id).ok_or_else(|| DeviceError::UnknownDevice(id.to_string()))?;
        Ok(specs_for(dev.kind).iter().map(|s| s.key).filter(|k| self.value(&dev, k).is_ok()).collect())
    }
    fn read(&self, id: &str, key: &str) -> Result<f64, DeviceError> {
        let dev = self.device(id).ok_or_else(|| DeviceError::UnknownDevice(id.to_string()))?;
        self.value(&dev, key)
    }
    fn write(&mut self, id: &str, key: &str, _value: f64) -> Result<f64, DeviceError> {
        let dev = self.device(id).ok_or_else(|| DeviceError::UnknownDevice(id.to_string()))?;
        spec_for(dev.kind, key).ok_or_else(|| DeviceError::UnknownSetting(key.to_string()))?;
        Err(DeviceError::Unsupported(CHANGE_NOT_YET.into()))
    }
    fn poll(&mut self) -> Vec<DeviceEvent> {
        std::mem::take(&mut self.events)
    }
}

#[derive(Default)]
pub struct Hub {
    pub scan: ScanBackend,
    demo: Option<DemoBackend>,
    /// The device the device pages are showing.
    current: Option<String>,
    /// True once the person picked a device themselves; until then a better
    /// one (a working Mic or Studio) that shows up later is picked instead.
    picked_by_hand: bool,
}


impl Hub {
    pub fn demo_on(&self) -> bool {
        self.demo.is_some()
    }

    /// Turn demo mode on or off. Turning it off removes the pretend devices.
    pub fn set_demo(&mut self, on: bool) {
        if on && self.demo.is_none() {
            self.demo = Some(DemoBackend::default());
        } else if !on {
            self.demo = None;
        }
        self.fix_current();
    }

    pub fn demo_mut(&mut self) -> Option<&mut DemoBackend> {
        self.demo.as_mut()
    }

    pub fn set_scanned(&mut self, devices: Vec<DeviceInfo>) {
        self.scan.set_devices(devices);
        self.fix_current();
    }

    /// A device the live watcher found or read again.
    pub fn usb_found(&mut self, info: DeviceInfo, settings: Option<DeviceSettings>) {
        self.scan.upsert(info, settings);
        self.fix_current();
    }

    /// A device the live watcher saw unplugged.
    pub fn usb_gone(&mut self, id: &str) {
        self.scan.remove(id);
        self.fix_current();
    }

    /// Every device, real ones first.
    pub fn devices(&self) -> Vec<DeviceInfo> {
        let mut all = self.scan.devices();
        if let Some(d) = &self.demo {
            all.extend(d.devices());
        }
        all
    }

    pub fn current(&self) -> Option<DeviceInfo> {
        let id = self.current.as_deref()?;
        self.devices().into_iter().find(|d| d.id == id)
    }

    /// Pick the device the pages show. Returns false for an unknown id.
    pub fn select(&mut self, id: &str) -> bool {
        if self.devices().iter().any(|d| d.id == id) {
            self.current = Some(id.to_string());
            self.picked_by_hand = true;
            true
        } else {
            false
        }
    }

    /// Keep the selection pointing at a device that exists, preferring a Mic
    /// or Studio, since most pages are about them.
    fn fix_current(&mut self) {
        let devs = self.devices();
        let best = |d: &&DeviceInfo| d.kind.has_audio() && d.problem.is_none();
        match self.current.as_ref().and_then(|c| devs.iter().find(|d| &d.id == c)) {
            // The person's own pick stays while it's plugged in.
            Some(_) if self.picked_by_hand => return,
            Some(cur) if best(&cur) || !devs.iter().any(|d| best(&d)) => return,
            Some(_) => {}
            None => self.picked_by_hand = false,
        }
        self.current = devs
            .iter()
            .find(best)
            .or_else(|| devs.first())
            .map(|d| d.id.clone());
    }

    fn backend_for(&self, id: &str) -> Result<&dyn DeviceBackend, DeviceError> {
        if let Some(d) = &self.demo
            && d.device(id).is_some()
        {
            return Ok(d);
        }
        if self.scan.device(id).is_some() {
            return Ok(&self.scan);
        }
        Err(DeviceError::UnknownDevice(id.to_string()))
    }

    pub fn read(&self, id: &str, key: &str) -> Result<f64, DeviceError> {
        self.backend_for(id)?.read(id, key)
    }

    pub fn write(&mut self, id: &str, key: &str, value: f64) -> Result<f64, DeviceError> {
        let backend: &mut dyn DeviceBackend = match &mut self.demo {
            Some(d) if d.device(id).is_some() => d,
            _ if self.scan.device(id).is_some() => &mut self.scan,
            _ => return Err(DeviceError::UnknownDevice(id.to_string())),
        };
        log::debug!("{}: {id} {key} = {value}", backend.name());
        backend.write(id, key, value)
    }

    /// Put every setting in one group (for example "compressor") back to its
    /// default on a device. Returns how many settings changed.
    pub fn reset_group(&mut self, id: &str, group: &str) -> Result<usize, DeviceError> {
        let backend = self.backend_for(id)?;
        let kind = backend.device(id).map(|d| d.kind).ok_or_else(|| DeviceError::UnknownDevice(id.into()))?;
        let keys = backend.keys(id)?;
        let mut changed = 0;
        for s in specs_for(kind).iter().filter(|s| s.group == group && keys.contains(&s.key)) {
            if self.read(id, s.key)? != s.default {
                self.write(id, s.key, s.default)?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    pub fn poll(&mut self) -> Vec<DeviceEvent> {
        let mut ev = self.scan.poll();
        if let Some(d) = &mut self.demo {
            ev.extend(d.poll());
        }
        ev
    }

    /// The device list as JSON for the window.
    pub fn devices_json(&self) -> String {
        let list: Vec<_> = self
            .devices()
            .into_iter()
            .map(|d| {
                serde_json::json!({
                    "id": d.id, "kind": d.kind.code(), "model": d.kind.label(),
                    "serial": d.serial, "firmware": d.firmware, "demo": d.pretend,
                    "writable": d.writable, "error": d.problem.unwrap_or_default(),
                })
            })
            .collect();
        serde_json::Value::Array(list).to_string()
    }

    /// Every setting of a device with its current value, as a JSON object
    /// keyed by setting key.
    pub fn settings_json(&self, id: &str) -> String {
        let Some(dev) = self.devices().into_iter().find(|d| d.id == id) else {
            return "{}".into();
        };
        let mut map = serde_json::Map::new();
        for s in specs_for(dev.kind) {
            let mut j = s.to_json();
            if let Ok(v) = self.read(id, s.key) {
                j["value"] = v.into();
            }
            map.insert(s.key.to_string(), j);
        }
        serde_json::Value::Object(map).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_api::{DeviceKind, contract};

    fn real(loc: &str, kind: DeviceKind) -> DeviceInfo {
        DeviceInfo { id: format!("usb:{loc}"), kind, serial: "S".into(), firmware: "1".into(), pretend: false, writable: false, problem: None }
    }

    #[test]
    fn scan_backend_without_settings_passes_the_shared_checks() {
        let mut s = ScanBackend::default();
        s.set_devices(vec![real("1-1", DeviceKind::Mic), real("1-2", DeviceKind::Mix)]);
        contract::check_all(&mut s);
    }

    fn mic_settings() -> DeviceSettings {
        crate::beacn_model::default_settings(DeviceKind::Mic, beacn_lib::version::VersionNumber(1, 3, 2, 40))
    }

    #[test]
    fn scan_backend_with_settings_passes_the_shared_checks() {
        let mut s = ScanBackend::default();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        s.upsert(real("1-2", DeviceKind::Mix), None);
        let mut broken = real("1-3", DeviceKind::Studio);
        broken.problem = Some("busy".into());
        s.upsert(broken, None);
        contract::check_all(&mut s);
    }

    #[test]
    fn settings_read_from_a_device_are_shown_and_changes_wait() {
        let mut s = ScanBackend::default();
        let mut st = mic_settings();
        // The device holds a different gain than the default.
        let m = crate::beacn_model::set_message(&st, "mic.gain", 17.0).unwrap();
        st.record(&m);
        s.upsert(real("1-1", DeviceKind::Mic), Some(st));
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(17.0));
        assert_eq!(s.read("usb:1-1", "mic.preset"), Ok(0.0), "kept by the app");
        assert_eq!(s.write("usb:1-1", "mic.gain", 12.0), Err(DeviceError::Unsupported(CHANGE_NOT_YET.into())));
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(17.0), "a refused change changes nothing");
        assert_eq!(s.read("usb:1-1", "headphones.eq.bass.amount"), Err(DeviceError::Unsupported(NOT_ON_FIRMWARE.into())));
        assert!(matches!(s.read("usb:1-1", "studio.phantom"), Err(DeviceError::UnknownSetting(_))));
    }

    #[test]
    fn missing_or_strange_values_are_never_shown() {
        let mut s = ScanBackend::default();
        let mut st = mic_settings();
        st.values.retain(|p, _| !p.starts_with("Compressor.Threshold"));
        // Out of the app's range: treated as unread, not shown wrong.
        let m = crate::beacn_model::set_message(&st, "gate.threshold", -50.0).unwrap();
        let (path, _) = crate::beacn_model::path_and_value(&m).unwrap();
        st.values.insert(path, serde_json::json!(-400.0));
        s.upsert(real("1-1", DeviceKind::Mic), Some(st));
        assert_eq!(s.read("usb:1-1", "compressor.threshold"), Err(DeviceError::Unsupported(NOT_READ.into())));
        assert_eq!(s.read("usb:1-1", "gate.threshold"), Err(DeviceError::Unsupported(NOT_READ.into())));
        assert!(!s.keys("usb:1-1").unwrap().contains(&"gate.threshold"));
        assert!(s.read("usb:1-1", "compressor.ratio").is_ok(), "the rest still reads");
    }

    #[test]
    fn a_device_with_a_problem_or_no_read_shows_no_settings() {
        let mut s = ScanBackend::default();
        let mut busy = real("1-1", DeviceKind::Mic);
        busy.problem = Some("busy".into());
        s.upsert(busy, Some(mic_settings()));
        assert_eq!(s.read("usb:1-1", "mic.gain"), Err(DeviceError::Unsupported("busy".into())));
        assert!(s.keys("usb:1-1").unwrap().is_empty());
        // Read again with no problem but no settings: the old ones are gone.
        s.upsert(real("1-1", DeviceKind::Mic), None);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Err(DeviceError::Unsupported(NOT_READ.into())));
        // Settings for another kind of device are never used.
        s.upsert(real("1-1", DeviceKind::Studio), Some(mic_settings()));
        assert!(s.read("usb:1-1", "mic.gain").is_err());
        s.remove("usb:1-1");
        assert!(s.settings.is_empty());
    }

    #[test]
    fn mix_settings_are_kept_by_the_app() {
        let mut s = ScanBackend::default();
        s.upsert(real("1-1", DeviceKind::Mix), None);
        let b = crate::schema::spec_for(DeviceKind::Mix, "display.brightness").unwrap();
        assert_eq!(s.read("usb:1-1", "display.brightness"), Ok(b.default));
    }

    #[test]
    fn rescans_report_plug_and_unplug() {
        let mut s = ScanBackend::default();
        s.set_devices(vec![real("1-1", DeviceKind::Mic)]);
        assert_eq!(s.poll().len(), 1);
        s.set_devices(vec![real("1-1", DeviceKind::Mic)]);
        assert!(s.poll().is_empty(), "same scan, no news");
        s.set_devices(vec![real("1-2", DeviceKind::Studio)]);
        let ev = s.poll();
        assert!(ev.contains(&DeviceEvent::Removed("usb:1-1".into())));
        assert!(ev.iter().any(|e| matches!(e, DeviceEvent::Attached(d) if d.id == "usb:1-2")));
    }

    #[test]
    fn hub_passes_the_shared_checks_through_both_backends() {
        // The hub isn't a backend, but it must keep the same promises.
        let mut h = Hub::default();
        h.set_demo(true);
        h.set_scanned(vec![real("1-1", DeviceKind::Studio)]);
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_settings()));
        for d in h.devices() {
            let keys = h.backend_for(&d.id).unwrap().keys(&d.id).unwrap();
            for s in crate::schema::specs_for(d.kind) {
                match h.read(&d.id, s.key) {
                    Ok(v) => assert!(keys.contains(&s.key) && s.validate(v) == Ok(v)),
                    Err(DeviceError::Unsupported(why)) => {
                        assert!(!keys.contains(&s.key));
                        assert!(why == NOT_ON_FIRMWARE || (!d.pretend && why == NOT_READ), "{} {}: {why}", d.id, s.key);
                    }
                    Err(e) => panic!("{} {}: {e}", d.id, s.key),
                }
            }
        }
    }

    #[test]
    fn demo_mode_adds_and_removes_pretend_devices() {
        let mut h = Hub::default();
        assert!(h.devices().is_empty() && h.current().is_none());
        h.set_demo(true);
        assert_eq!(h.devices().len(), 3);
        assert_eq!(h.current().unwrap().kind, DeviceKind::Mic, "a Mic is picked first");
        h.set_demo(false);
        assert!(h.devices().is_empty() && h.current().is_none());
    }

    #[test]
    fn turning_demo_on_twice_keeps_changes() {
        let mut h = Hub::default();
        h.set_demo(true);
        let id = h.current().unwrap().id;
        h.write(&id, "mic.gain", 12.0).unwrap();
        h.set_demo(true);
        assert_eq!(h.read(&id, "mic.gain").unwrap(), 12.0);
    }

    #[test]
    fn real_devices_come_first_and_keep_selection() {
        let mut h = Hub::default();
        h.set_demo(true);
        let demo_mic = h.current().unwrap().id;
        h.set_scanned(vec![real("1-1", DeviceKind::Mic)]);
        assert_eq!(h.devices()[0].id, "usb:1-1");
        assert_eq!(h.current().unwrap().id, demo_mic, "a rescan doesn't steal the page");
        assert!(h.select("usb:1-1"));
        h.set_scanned(vec![]);
        assert_eq!(h.current().unwrap().id, demo_mic, "unplugging moves to another device");
        assert!(!h.select("usb:9-9"));
    }

    #[test]
    fn writes_go_to_the_right_device() {
        let mut h = Hub::default();
        h.set_demo(true);
        h.set_scanned(vec![real("1-1", DeviceKind::Mic)]);
        let mic = h.devices().into_iter().find(|d| d.pretend && d.kind == DeviceKind::Mic).unwrap().id;
        assert_eq!(h.write(&mic, "gate.threshold", -40.2).unwrap(), -40.0);
        assert!(matches!(h.write("usb:1-1", "gate.threshold", -40.0), Err(DeviceError::Unsupported(_))));
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(h.read("usb:1-1", "gate.threshold"), Ok(-50.0));
        assert_eq!(h.read(&mic, "gate.threshold"), Ok(-40.0), "the demo Mic keeps its own value");
        assert!(matches!(h.write("usb:7-7", "gate.threshold", -40.0), Err(DeviceError::UnknownDevice(_))));
    }

    #[test]
    fn reset_group_restores_defaults() {
        let mut h = Hub::default();
        h.set_demo(true);
        let id = h.current().unwrap().id;
        h.write(&id, "compressor.ratio", 9.0).unwrap();
        h.write(&id, "compressor.makeup", 10.0).unwrap();
        h.write(&id, "gate.ratio", 5.0).unwrap();
        assert_eq!(h.reset_group(&id, "compressor").unwrap(), 2);
        assert_eq!(h.read(&id, "compressor.ratio").unwrap(), 3.0);
        assert_eq!(h.read(&id, "gate.ratio").unwrap(), 5.0, "other groups untouched");
    }

    #[test]
    fn json_for_the_window() {
        let mut h = Hub::default();
        h.set_demo(true);
        let list: serde_json::Value = serde_json::from_str(&h.devices_json()).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 3);
        assert_eq!(list[0]["demo"], true);
        let id = h.current().unwrap().id;
        let s: serde_json::Value = serde_json::from_str(&h.settings_json(&id)).unwrap();
        assert_eq!(s["mic.gain"]["value"], 14.0);
        assert_eq!(s["mic.gain"]["max"], 20.0);
        assert_eq!(h.settings_json("nope"), "{}");
    }

    #[test]
    fn live_plug_and_unplug_keep_the_list_right() {
        let mut h = Hub::default();
        h.usb_found(real("sim.1", DeviceKind::Mix), None);
        h.usb_found(real("sim.2", DeviceKind::Mic), None);
        assert_eq!(h.current().unwrap().id, "usb:sim.2", "a Mic is picked over a Mix");
        let mut again = real("sim.2", DeviceKind::Mic);
        again.serial = "NEW".into();
        h.usb_found(again, None);
        assert_eq!(h.devices().len(), 2, "reading a device again doesn't add it twice");
        assert_eq!(h.current().unwrap().serial, "NEW");
        let ev = h.poll();
        assert_eq!(ev.iter().filter(|e| matches!(e, DeviceEvent::Attached(_))).count(), 2);
        h.usb_gone("usb:sim.2");
        h.usb_gone("usb:sim.9");
        assert_eq!(h.poll(), vec![DeviceEvent::Removed("usb:sim.2".into())]);
        assert_eq!(h.current().unwrap().id, "usb:sim.1");
    }
}

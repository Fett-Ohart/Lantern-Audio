// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The hub joins every backend into one list for the window: real devices
//! found by the read-only scan, plus pretend ones while demo mode is on.
//!
//! It also remembers which device each page is showing. It's plain Rust with
//! no Qt in it, so all of it is covered by `cargo test`.

use crate::beacn_model::{self, APP_KEPT, Change, DeviceSettings, NOT_ON_FIRMWARE, has_key, path_and_value};
use crate::demo_backend::DemoBackend;
use crate::device_api::{DeviceBackend, DeviceError, DeviceEvent, DeviceInfo};
use crate::schema::{spec_for, specs_for};
use beacn_lib::audio::messages::Message;
use serde_json::Value;
use std::collections::HashMap;

/// Real devices found by the live watcher, with the settings read from
/// each Mic and Studio.
///
/// A change to a Mic or Studio is checked (see
/// [`beacn_model::checked_change`]), shown at once, and queued for the USB
/// thread to send. When the device answers, its own answer is kept; when it
/// doesn't take the change, the last value it confirmed comes back and a
/// plain note says so. Mix settings, and the few a Mic or Studio doesn't
/// keep itself, are kept by the app (saving them comes with profiles).
#[derive(Default)]
pub struct ScanBackend {
    devices: Vec<DeviceInfo>,
    settings: HashMap<String, DeviceSettings>,
    /// Settings the app keeps itself, by device and key.
    kept: HashMap<(String, String), f64>,
    /// For each device path with a change on its way: the value the device
    /// last confirmed, and the number of the newest change sent.
    in_flight: HashMap<(String, String), (Option<Value>, u64)>,
    next_seq: u64,
    outbox: Vec<Outgoing>,
    notice: Option<String>,
    events: Vec<DeviceEvent>,
}

/// A checked change waiting for the USB thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Outgoing {
    pub id: String,
    pub change: Change,
    /// Numbers changes so an answer to an older one is never mistaken for
    /// the newest.
    pub seq: u64,
}

/// What the USB thread says about one change it sent.
#[derive(Debug, Clone)]
pub struct Sent {
    pub seq: u64,
    pub path: String,
    /// The device's own answer, or the plain reason it didn't take it.
    pub result: Result<Message, String>,
}

impl PartialEq for Sent {
    fn eq(&self, o: &Self) -> bool {
        self.seq == o.seq
            && self.path == o.path
            && match (&self.result, &o.result) {
                (Ok(a), Ok(b)) => beacn_model::same_message(a, b),
                (Err(a), Err(b)) => a == b,
                _ => false,
            }
    }
}

/// Shown for a setting the device didn't give when it was read.
pub const NOT_READ: &str = "This device didn't give this setting when it was read. Press Look again to read it again.";

/// Shown when a device didn't take a change, after the old value is back.
pub fn not_taken(kind_label: &str, why: &str) -> String {
    format!("The {kind_label} didn't take that change, so its setting was put back. {why}")
}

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
        // A fresh read replaces what was shown, changes on their way included.
        self.in_flight.retain(|(id, _), _| id != &info.id);
        let mut info = info;
        match settings {
            Some(st) if info.problem.is_none() && st.kind == info.kind => {
                self.settings.insert(info.id.clone(), st);
            }
            _ => {
                self.settings.remove(&info.id);
            }
        }
        // Changes are possible once a Mic or Studio was read, and always on a
        // Mix (whose settings the app keeps).
        info.writable = info.problem.is_none() && (!info.kind.has_audio() || self.settings.contains_key(&info.id));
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
        self.kept.retain(|(d, _), _| d != id);
        self.in_flight.retain(|(d, _), _| d != id);
        self.outbox.retain(|o| o.id != id);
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
            return Ok(self.kept.get(&(dev.id.clone(), key.to_string())).copied().unwrap_or(spec.default));
        }
        let st = self.settings.get(&dev.id).ok_or_else(|| DeviceError::Unsupported(NOT_READ.into()))?;
        if !has_key(dev.kind, st.firmware, key) {
            return Err(DeviceError::Unsupported(NOT_ON_FIRMWARE.into()));
        }
        // A value the app's own range can't hold is treated as unread rather
        // than shown wrong.
        st.read(key).and_then(|v| spec.validate(v).ok()).ok_or_else(|| DeviceError::Unsupported(NOT_READ.into()))
    }

    /// Checked changes waiting to be sent, oldest first.
    pub fn take_outbox(&mut self) -> Vec<Outgoing> {
        std::mem::take(&mut self.outbox)
    }

    /// A plain note about a change a device didn't take, once.
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    /// Changes sent and not yet answered.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn in_flight(&self) -> usize {
        self.in_flight.len()
    }

    /// The USB thread's answers for one device. Only the newest change to a
    /// setting counts: an answer to an older one is ignored, because a
    /// newer value is already on its way.
    pub fn sent(&mut self, id: &str, answers: Vec<Sent>) {
        let Some(label) = self.device(id).map(|d| d.kind.label()) else { return };
        let mut failed: Option<String> = None;
        for a in answers {
            let slot = (id.to_string(), a.path.clone());
            let Some((confirmed, newest)) = self.in_flight.get(&slot).cloned() else { continue };
            if a.seq != newest {
                continue;
            }
            self.in_flight.remove(&slot);
            let Some(st) = self.settings.get_mut(id) else { continue };
            match a.result {
                // Keep what the device itself says it holds now.
                Ok(reply) => match path_and_value(&reply) {
                    Some((p, v)) if p == a.path => {
                        st.values.insert(p, v);
                    }
                    _ => {
                        if let Some(c) = confirmed {
                            st.values.insert(a.path, c);
                        }
                    }
                },
                Err(why) => {
                    match confirmed {
                        Some(c) => st.values.insert(a.path, c),
                        None => st.values.remove(&a.path),
                    };
                    failed.get_or_insert(why);
                }
            }
        }
        if let Some(why) = failed {
            self.notice = Some(not_taken(label, &why));
        }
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
    fn write(&mut self, id: &str, key: &str, value: f64) -> Result<f64, DeviceError> {
        let dev = self.device(id).ok_or_else(|| DeviceError::UnknownDevice(id.to_string()))?;
        let spec = spec_for(dev.kind, key).ok_or_else(|| DeviceError::UnknownSetting(key.to_string()))?;
        // Only a setting the device showed can be changed (this also refuses
        // devices with a problem, and settings the firmware lacks).
        self.value(&dev, key)?;
        let value = spec.validate(value)?;
        if !dev.kind.has_audio() || APP_KEPT.contains(&key) {
            self.kept.insert((id.to_string(), key.to_string()), value);
            return Ok(value);
        }
        let st = self.settings.get_mut(id).ok_or_else(|| DeviceError::Unsupported(NOT_READ.into()))?;
        let change = beacn_model::checked_change(st, key, value).map_err(|why| DeviceError::Unsupported(why.into()))?;
        let slot = (id.to_string(), change.path.clone());
        let confirmed = match self.in_flight.get(&slot) {
            Some((c, _)) => c.clone(),
            None => st.values.get(&change.path).cloned(),
        };
        st.record(&change.message);
        self.next_seq += 1;
        let seq = self.next_seq;
        self.in_flight.insert(slot, (confirmed, seq));
        self.outbox.push(Outgoing { id: id.to_string(), change, seq });
        Ok(value)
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
    /// Checked changes for real devices, for the USB thread to send.
    pub fn take_outbox(&mut self) -> Vec<Outgoing> {
        self.scan.take_outbox()
    }

    /// The USB thread's answers about changes it sent to one device.
    pub fn usb_sent(&mut self, id: &str, answers: Vec<Sent>) {
        self.scan.sent(id, answers);
    }

    /// A plain note about a change a device didn't take, once.
    pub fn take_notice(&mut self) -> Option<String> {
        self.scan.take_notice()
    }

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
    fn settings_read_from_a_device_are_shown() {
        let mut s = ScanBackend::default();
        let mut st = mic_settings();
        // The device holds a different gain than the default.
        let m = crate::beacn_model::set_message(&st, "mic.gain", 17.0).unwrap();
        st.record(&m);
        s.upsert(real("1-1", DeviceKind::Mic), Some(st));
        assert!(s.device("usb:1-1").unwrap().writable);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(17.0));
        assert_eq!(s.read("usb:1-1", "mic.preset"), Ok(0.0), "kept by the app");
        assert_eq!(s.read("usb:1-1", "headphones.eq.bass.amount"), Err(DeviceError::Unsupported(NOT_ON_FIRMWARE.into())));
        assert!(matches!(s.read("usb:1-1", "studio.phantom"), Err(DeviceError::UnknownSetting(_))));
    }

    /// The device's own answer to a change, as the USB thread would give it.
    fn answer(o: &Outgoing) -> Sent {
        Sent { seq: o.seq, path: o.change.path.clone(), result: Ok(o.change.message) }
    }

    #[test]
    fn a_change_shows_at_once_and_waits_to_be_sent() {
        let mut s = ScanBackend::default();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(s.write("usb:1-1", "mic.gain", 12.0), Ok(12.0));
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(12.0), "shown at once");
        let out = s.take_outbox();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "usb:1-1");
        assert_eq!(out[0].change.key, "mic.gain");
        assert!(s.take_outbox().is_empty(), "taken once");
        s.sent("usb:1-1", vec![answer(&out[0])]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(12.0));
        assert_eq!(s.in_flight(), 0);
        assert_eq!(s.take_notice(), None);
    }

    #[test]
    fn the_device_answer_is_what_shows() {
        let mut s = ScanBackend::default();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        s.write("usb:1-1", "mic.gain", 12.0).unwrap();
        let out = s.take_outbox();
        // The device settled on 11 dB instead.
        let st = mic_settings();
        let said = crate::beacn_model::set_message(&st, "mic.gain", 11.0).unwrap();
        s.sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Ok(said) }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(11.0));
        // An answer about some other setting is never stored under this one.
        s.write("usb:1-1", "mic.gain", 15.0).unwrap();
        let out = s.take_outbox();
        let other = crate::beacn_model::set_message(&st, "deesser.amount", 20.0).unwrap();
        s.sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Ok(other) }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(11.0), "back to what the device last confirmed");
        assert_ne!(s.read("usb:1-1", "deesser.amount"), Ok(20.0));
    }

    #[test]
    fn a_change_the_device_refuses_is_put_back_with_a_note() {
        let mut s = ScanBackend::default();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        let before = s.read("usb:1-1", "mic.gain").unwrap();
        s.write("usb:1-1", "mic.gain", 12.0).unwrap();
        s.write("usb:1-1", "mic.gain", 13.0).unwrap();
        let out = s.take_outbox();
        assert_eq!(out.len(), 2);
        // The older answer is ignored; the newest decides.
        s.sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Err("gone".into()) }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(13.0));
        assert_eq!(s.take_notice(), None);
        s.sent("usb:1-1", vec![Sent { seq: out[1].seq, path: out[1].change.path.clone(), result: Err("It was unplugged.".into()) }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(before), "the value the device last confirmed is back");
        let note = s.take_notice().unwrap();
        assert!(note.contains("Beacn Mic") && note.contains("put back") && note.contains("It was unplugged."), "{note}");
        assert_eq!(s.take_notice(), None, "said once");
    }

    #[test]
    fn changes_that_cant_be_checked_are_never_queued() {
        let mut s = ScanBackend::default();
        let mut st = mic_settings();
        st.values.remove("EQMicrophone.Mode");
        s.upsert(real("1-1", DeviceKind::Mic), Some(st));
        assert!(s.write("usb:1-1", "eq.band1.gain", 2.0).is_err(), "view unknown, so not shown and not changed");
        assert!(matches!(s.write("usb:1-1", "mic.gain", 99.0), Err(DeviceError::OutOfRange { .. })));
        assert!(matches!(s.write("usb:1-1", "headphones.eq.bass.amount", 1.0), Err(DeviceError::Unsupported(_))));
        assert!(s.take_outbox().is_empty());
        let mut busy = real("1-2", DeviceKind::Studio);
        busy.problem = Some("busy".into());
        s.upsert(busy, None);
        assert!(!s.device("usb:1-2").unwrap().writable);
        assert_eq!(s.write("usb:1-2", "mic.gain", 20.0), Err(DeviceError::Unsupported("busy".into())));
        assert!(s.take_outbox().is_empty());
    }

    #[test]
    fn app_kept_settings_change_without_being_sent() {
        let mut s = ScanBackend::default();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        s.upsert(real("1-2", DeviceKind::Mix), None);
        assert!(s.device("usb:1-2").unwrap().writable);
        assert_eq!(s.write("usb:1-1", "mic.preset", 2.0), Ok(2.0));
        assert_eq!(s.write("usb:1-2", "display.brightness", 40.0), Ok(40.0));
        assert_eq!(s.read("usb:1-1", "mic.preset"), Ok(2.0));
        assert_eq!(s.read("usb:1-2", "display.brightness"), Ok(40.0));
        assert!(s.take_outbox().is_empty(), "nothing goes to a device");
        s.remove("usb:1-2");
        s.upsert(real("1-2", DeviceKind::Mix), None);
        let b = crate::schema::spec_for(DeviceKind::Mix, "display.brightness").unwrap();
        assert_eq!(s.read("usb:1-2", "display.brightness"), Ok(b.default), "forgotten once unplugged");
    }

    #[test]
    fn a_fresh_read_replaces_changes_on_their_way() {
        let mut s = ScanBackend::default();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        s.write("usb:1-1", "mic.gain", 12.0).unwrap();
        let out = s.take_outbox();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(s.in_flight(), 0);
        let fresh = s.read("usb:1-1", "mic.gain").unwrap();
        s.sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Err("late".into()) }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(fresh), "a late answer can't undo a fresh read");
        assert_eq!(s.take_notice(), None);
    }

    #[test]
    fn switching_view_shows_that_view_and_changes_go_there() {
        let mut s = ScanBackend::default();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        s.write("usb:1-1", "eq.band1.gain", 3.0).unwrap();
        let simple = s.take_outbox();
        assert!(simple[0].change.path.contains("Simple"));
        s.write("usb:1-1", "eq.mode", 1.0).unwrap();
        assert_ne!(s.read("usb:1-1", "eq.band1.gain"), Ok(3.0), "the Advanced view has its own values");
        s.write("usb:1-1", "eq.band1.gain", -2.0).unwrap();
        let out = s.take_outbox();
        assert_eq!(out.len(), 2);
        assert!(out[1].change.path.contains("Advanced"), "{}", out[1].change.path);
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

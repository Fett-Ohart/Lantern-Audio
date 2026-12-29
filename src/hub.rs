// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The hub joins every backend into one list for the window: real devices
//! found by the live USB watcher, plus pretend ones while demo mode is on.
//!
//! It also remembers which device each page is showing, and keeps the
//! profiles: every change goes into the active profile, and a profile's
//! settings are put back on a device when it's plugged in or the profile is
//! picked (see [`crate::profiles`]). It's plain Rust with no Qt in it, so all
//! of it is covered by `cargo test`.

use crate::beacn_model::{self, APP_KEPT, Change, DeviceSettings, NOT_ON_FIRMWARE, has_key, path_and_value};
use crate::demo_backend::DemoBackend;
use crate::device_api::{DeviceBackend, DeviceError, DeviceEvent, DeviceInfo, DeviceKind};
use crate::device_names::DeviceNames;
use crate::ear_tuning::{self, Tunings};
use crate::eq_presets::{Band, For, HEADPHONE_BANDS, as_tones, headphone_curve};
use crate::hearing;
use crate::profiles::{Profile, ProfileStore, keepable};
use crate::schema::{spec_for, specs_for};
use crate::second_port::{self, SecondPort};
use crate::twins::{Place, Twins};
use beacn_lib::audio::messages::Message;
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Real devices found by the live watcher, with the settings read from
/// each Mic and Studio.
///
/// A change to a Mic or Studio is checked (see
/// [`beacn_model::checked_change`]), shown at once, and queued for the USB
/// thread to send. When the device answers, its own answer is kept; when it
/// doesn't take the change, the last value it confirmed comes back and a
/// plain note says so. Mix settings, and the few a Mic or Studio doesn't
/// keep itself, are kept by the app and saved in the active profile.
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
    /// Changes queued now go out only once these have been taken (see
    /// [`Outgoing::after`]).
    after: Vec<u64>,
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
    /// The numbers of the changes that turn a volume down first. Unless the
    /// device took every one, this change isn't sent: it could be loud.
    pub after: Vec<u64>,
}

/// What the USB thread says about one change it sent.
#[derive(Debug, Clone)]
pub struct Sent {
    pub seq: u64,
    pub path: String,
    /// The device's own answer, or the plain reason it didn't take it.
    pub result: Result<Message, String>,
    /// When it didn't take it: what it says it holds, if it said.
    pub held: Option<Message>,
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

/// Shown when a device didn't take a change. The window then shows what the
/// device says it holds, or the value from before if it didn't say.
pub fn not_taken(kind_label: &str, why: &str) -> String {
    format!("The {kind_label} didn't take that change. Lantern Audio shows what it's set to now. {why}")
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
    ///
    /// A device read again while changes to it are still on their way (the
    /// read was queued before them, so it saw the old values) keeps showing
    /// those changes, and the device's answer to each still counts. If a
    /// change isn't taken, the freshly read value comes back.
    pub fn upsert(&mut self, info: DeviceInfo, settings: Option<DeviceSettings>) {
        let mut info = info;
        match settings {
            Some(mut st) if info.problem.is_none() && st.kind == info.kind => {
                let id = info.id.clone();
                let same = self.settings.get(&id).filter(|old| old.kind == st.kind && old.firmware == st.firmware);
                match same {
                    Some(old) if self.devices.iter().any(|d| d.id == id) => {
                        for ((dev, path), (confirmed, _)) in self.in_flight.iter_mut() {
                            if *dev != id {
                                continue;
                            }
                            let fresh = st.values.get(path).cloned();
                            if let Some(v) = old.values.get(path) {
                                st.values.insert(path.clone(), v.clone());
                            }
                            if fresh.is_some() {
                                *confirmed = fresh;
                            }
                        }
                    }
                    // A new device, or one whose earlier read can't be
                    // matched: nothing of its own is on its way.
                    _ => self.in_flight.retain(|(d, _), _| *d != id),
                }
                self.settings.insert(id, st);
            }
            _ => {
                self.in_flight.retain(|(d, _), _| *d != info.id);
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
        // The mute is made in PipeWire, not sent to the device, so it works
        // while the device can't be reached over USB too (the person must
        // always be able to mute).
        if let Some(p) = &dev.problem
            && !(key == MUTE && dev.kind.has_mic())
        {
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

    /// True while a change to this setting is on its way to the device.
    fn waiting(&self, id: &str, key: &str) -> bool {
        self.settings.get(id).and_then(|st| st.path_of(key)).is_some_and(|p| self.in_flight.contains_key(&(id.to_string(), p)))
    }

    /// Something may have been left changed on this device: show nothing of
    /// it until it's read again, and then put the profile on it.
    pub fn distrust(&mut self, id: &str) {
        self.settings.remove(id);
        self.in_flight.retain(|(d, _), _| d != id);
        self.outbox.retain(|o| o.id != id);
        if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
            d.writable = false;
        }
    }

    /// True while this change is the newest one sent for its setting and
    /// not answered yet: its answer is the one that counts.
    fn is_newest(&self, id: &str, path: &str, seq: u64) -> bool {
        self.in_flight.get(&(id.to_string(), path.to_string())).is_some_and(|(_, newest)| *newest == seq)
    }

    /// The number of the newest change queued so far.
    fn last_seq(&self) -> u64 {
        self.next_seq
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
                    let held = a.held.as_ref().and_then(path_and_value).filter(|(p, _)| *p == a.path).map(|(_, v)| v);
                    match held.or(confirmed) {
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
        self.outbox.push(Outgoing { id: id.to_string(), change, seq, after: self.after.clone() });
        Ok(value)
    }
    fn poll(&mut self) -> Vec<DeviceEvent> {
        std::mem::take(&mut self.events)
    }
}

#[derive(Default)]
pub struct Hub {
    pub scan: ScanBackend,
    /// Settings saved before a firmware update, until they're back.
    before_update: crate::before_update::BeforeUpdate,
    demo: Option<DemoBackend>,
    /// The person's own profiles (saved to disk by the window's hub).
    profiles: ProfileStore,
    /// Pretend profiles while demo mode is on. They change only pretend
    /// devices and are never saved, so trying demo mode never touches the
    /// person's own profiles or gear.
    demo_profiles: Option<ProfileStore>,
    /// Which is the first and which the second of two of the same device,
    /// for real ones (remembered on disk) and pretend ones.
    twins: Twins,
    demo_twins: Twins,
    /// The place each plugged-in device has: its serial and place, by id.
    places: HashMap<String, (String, u8)>,
    /// The device the device pages are showing.
    current: Option<String>,
    /// True once the person picked a device themselves; until then a better
    /// one (a working Mic or Studio) that shows up later is picked instead.
    picked_by_hand: bool,
    /// Headphone settings on their way up, a few dB at a time (see
    /// `step_ramp`): the volume, "Hear your mic", and headphone EQ gains. One entry per
    /// device and setting, so a profile put on two devices raises both.
    ramp: Vec<Rise>,
    /// True while many settings go on a device at once, so the ears are
    /// brought together once at the end and not half-way through.
    bulk: bool,
    /// Devices whose ears were being brought together gently: not tried
    /// again when that ends, in case a device refuses it.
    gap_rising: Vec<String>,
    /// What the listening test turned off for a while on each device, as it
    /// was. The profile keeps these, so an unplugged device or a crash
    /// gets them back.
    lent: HashMap<String, Vec<(String, f64)>>,
    /// The profile that was in use when a device check was asked for.
    check_profile: Option<String>,
    /// The EQ a ready-made one replaced, for Undo: per device, and per EQ.
    eq_before: HashMap<(String, For), Vec<(String, f64)>>,
    /// Each device's voice settings from before a starting point was put on,
    /// while the same profile is on: what Undo goes back to.
    start_before: HashMap<String, Vec<(String, f64)>>,
    /// Finished listening tests: the person's own, and the ones made on
    /// pretend devices (kept only while demo mode is on).
    tunings: Tunings,
    demo_tunings: Tunings,
    /// What the computer calls the picked mic that isn't Beacn's.
    other_label: String,
    /// The last one was muted when it went.
    other_muted: bool,
    /// What the person calls their devices (src/device_names.rs).
    names: DeviceNames,
    demo_names: DeviceNames,
    /// Profiles that want phantom power on: each device and the profile's
    /// name. They wait for the person to say yes in the window. One entry
    /// per device, so a profile put on two Studios asks for both.
    phantom_ask: Vec<(String, String)>,
    /// What each real Studio last said about its second port, by device id.
    ports: HashMap<String, SecondPort>,
    /// The pretend second computers of pretend Studios, once changed.
    demo_ports: HashMap<String, SecondPort>,
    /// Mics and Studios to look over when they're next read, because the
    /// computer slept (see [`Hub::woke`]), and when it woke. Only for
    /// [`WAKE_LOOK`]: a read much later is an ordinary one.
    after_wake: Vec<(String, Instant)>,
    /// The changes that put settings back after a wake: device, the first
    /// and last change number, and the profile's values they put back. One
    /// the device didn't take gets its own note, and the profile keeps the
    /// person's value for it, so picking the profile again tries again.
    wake_sent: Vec<(String, u64, u64, Vec<(String, f64)>)>,
    /// A device that came in holding settings of its own, kept as a
    /// profile before the active one went on it: said once in the window.
    kept: Vec<Kept>,
    /// The person's choice to turn the light ring off when Lantern Audio
    /// closes (see [`Hub::lights_out_changes`]). A ring that reads as off
    /// when a device comes in then doesn't count as a setting of its own.
    lights_out: bool,
    /// Settings Lantern Audio was still raising on a Mic or Studio when it
    /// was unplugged: the device holds a step on the way, not a setting of
    /// its own, so they don't count when it comes back. By kind and serial:
    /// with two of a kind, only the one that was rising.
    rose: Vec<(DeviceKind, String, String)>,
    /// Lantern Audio is closing and has turned the light rings off: what
    /// the devices say from now on isn't kept in the profile.
    closing: bool,
    /// Devices whose next read isn't what they hold of their own: a device
    /// check didn't end clean, or a firmware job had them. Never kept as
    /// "On device".
    unsure: Vec<String>,
    /// Devices that went while being looked over after a wake (a USB reset
    /// across the sleep), and when the computer woke.
    slept_gone: Vec<(String, Instant)>,
    /// What a device didn't take back after a wake, and changes that never
    /// reached it (see [`NOT_TRIED`]): device, setting and the person's
    /// value. The device still holds what it held before, so these aren't copied from it into the profile (any other change or read of
    /// that device would otherwise replace the person's value) until the
    /// profile goes on again, the device is plugged in again, the setting
    /// is changed, or the device holds the person's value after all.
    not_back: Vec<(String, String, f64)>,
    /// Roughly when the computer last went to sleep and woke (see
    /// [`crate::wake::latest_sleep`]), as told before each USB event.
    sleep: crate::wake::Sleep,
    /// Mics and Studios that went: when they went (as the USB plug thread
    /// first heard it), and when the window heard it. One that went after a
    /// sleep began and no later than [`RESET_AFTER_WAKE`] after it woke,
    /// and comes back within [`WAKE_LOOK`] of that sleep and of being heard
    /// gone, was reset across the sleep (usually in the first seconds after
    /// waking, before [`Hub::woke`]), so what it comes back with isn't its
    /// own.
    gone_at: Vec<(String, Instant, Instant)>,
    /// The latest device check: when it began, and when it ended (None
    /// while it runs).
    check: Option<(Instant, Option<Instant>)>,
}

/// A firmware job has the devices. In the tests, which run side by side, a
/// job of another test doesn't count here.
fn firmware_job() -> bool {
    !cfg!(test) && (crate::fw_update::updating() || crate::firmware_switch::device_in_firmware_mode())
}

/// A device's own settings, kept as a profile when it was plugged in (see
/// [`Hub::usb_found`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// The profile they're in now (empty when they couldn't be kept).
    pub profile: String,
    pub kind: DeviceKind,
    /// The profile that went on the device anyway.
    pub active: String,
    /// The profile list was full, so they couldn't be kept.
    pub full: bool,
}

/// Said when a device didn't take back a setting after the computer woke.
pub const NOT_BACK_AFTER_WAKE: &str = "After your computer woke up, a Beacn device didn't take back all of its settings. Pick your profile again, or unplug the device and plug it back in.";

/// How much louder headphones get per step when a profile raises them.
pub const RAMP_STEP_DB: f64 = 3.0;

/// "Mute the mic".
const MUTE: &str = "mic.mute";
/// A profile picked by hand has the mic on, and it was muted.
const MIC_ON: &str = "Your mic is on now. It was muted, but this profile has it on.";
/// Simple or Advanced view of a part that has both.
/// The id of the picked mic that isn't Beacn's (there's only ever one).
pub const OTHER_MIC: &str = "other:mic";
const VIEWS: [&str; 3] = ["eq.mode", "gate.mode", "compressor.mode"];
/// The light ring's brightness on a Mic or Studio.
const LIGHT: &str = "light.brightness";

/// A profile picked while the listening test runs.
pub const IN_TEST: &str = "Finish the listening test or the mic check first, then pick a profile.";

/// Answers for changes that never reached the device: a firmware update runs,
/// nothing watches for devices, it was unplugged, another app has it, it
/// couldn't be opened, or its volume had to come down first and didn't.
pub const NOT_TRIED: [&str; 8] = [
    crate::usb_backend::NOT_SENT_UPDATING,
    crate::usb_backend::NOT_SENT_GONE,
    crate::usb_backend::NOT_SENT_LOUD,
    crate::usb_backend::PROBLEM_PERMISSION,
    crate::usb_backend::PROBLEM_BUSY,
    crate::usb_backend::PROBLEM_GONE,
    crate::usb_backend::PROBLEM_NO_ANSWER,
    NOT_WATCHING,
];
/// Nothing is watching for devices (the USB thread isn't running).
pub const NOT_WATCHING: &str = "Lantern Audio isn't watching for devices right now. Press Look again on the Devices page.";
/// The headphone volume setting.
const LEVEL: &str = "headphones.level";
/// Settings a person can change on a Mic or Studio itself (its knob). After
/// a wake, a difference in one of these can be the person's own doing; any
/// other difference is the device having forgotten. (The mute is the app's
/// own, kept through a sleep.) Check on real gear whether the knob can also
/// change the gain.
const ON_DEVICE: [&str; 1] = [LEVEL];
/// How long after a wake a device's next read is still looked over as the
/// read after waking.
pub const WAKE_LOOK: Duration = Duration::from_secs(60);
/// A Mic or Studio that loses power across a sleep goes in the first
/// seconds after waking (some USB hubs take several seconds to drop and
/// find it again); one that goes later than this after the wake was
/// unplugged by the person (and may come back as another Mic in the same
/// port, with settings of its own). Check the time on real gear.
const RESET_AFTER_WAKE: Duration = Duration::from_secs(20);
/// How loud the person's own mic is in the headphones.
const MONITOR: &str = "headphones.monitor";

/// How the headphones are set during the listening test: each ear its own
/// sound, as loud as the other, and no mic to drown the beeps.
const FOR_TEST: [(&str, f64); 3] = [("headphones.mono", 0.0), ("headphones.balance", 0.0), (MONITOR, -100.0)];

/// The settings that make headphones louder all at once, so a profile or a
/// reset only ever raises them in steps.
pub const RISES: [&str; 3] = [LEVEL, MONITOR, PORT_VOLUME];

/// How loud a Studio's second port plays in the headphones (0 to 100), and
/// whether it does.
const PORT_VOLUME: &str = "studio.link_monitor_volume";
const PORT_HEARD: &str = "studio.link_monitor";

/// How far the volume goes down first when a profile changes something else
/// that can make headphones louder at once (see [`jumps`]). EQ gains rise in
/// steps of their own.
const DIP_DB: f64 = 24.0;

/// The settings that say which listening test is used, and how much of it.
const TUNING_KEYS: [&str; 3] = ["headphones.tuning", "headphones.tuning.low", "headphones.tuning.high"];

/// A gain for every headphone EQ band, left ear then right.
type EarGains = [[f64; crate::schema::EQ_BANDS]; 2];
const NO_TUNING: EarGains = [[0.0; crate::schema::EQ_BANDS]; 2];

/// One headphone setting on its way up.
#[derive(Debug, Clone, PartialEq)]
struct Rise {
    id: String,
    key: String,
    to: f64,
    /// The level it last asked the device for. A device that reads below it
    /// at the next step didn't take the step, and the rise stops rather than
    /// ask again for ever.
    wrote: Option<f64>,
}

/// Settings that only ever go up a few dB at a time when Lantern changes
/// them by itself: [`RISES`] and the headphone EQ's gains.
fn rises_gently(key: &str) -> bool {
    RISES.contains(&key) || hearing::is_headphone_gain(key)
}

/// A headphone setting (not a volume or a gain) whose change can make them
/// louder at once: their type, the balance, mono, one EQ or two, an EQ band
/// switched or given another shape, and where a band works.
fn jumps(key: &str) -> bool {
    matches!(key, "headphones.type" | "headphones.balance" | "headphones.mono")
        || (key.starts_with("headphones.eq.") && !hearing::is_headphone_gain(key))
}

/// A voice setting whose change can make the person's own voice louder in
/// their headphones at once, while they hear their mic there.
fn voice_jumps(key: &str, cur: f64, to: f64) -> bool {
    let up = to > cur + RAMP_STEP_DB;
    match key {
        "mic.gain" | "compressor.makeup" | "compressor.threshold" | "bass.amount" | "subwoofer.amount" => up,
        "compressor.ratio" => to < cur,
        "headphones.fx" | "compressor.on" | "bass.on" | "subwoofer.on" | "exciter.on" => cur != to,
        _ => match key.strip_prefix("eq.band").and_then(|k| k.split_once('.')) {
            Some((_, "gain")) => up,
            Some(_) => (cur - to).abs() > 1e-9,
            None => false,
        },
    }
}

/// A change made by hand that the window should say something about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EarNote {
    /// A headphone EQ band went up past [`hearing::BOOST_WARN_DB`].
    Boost,
    /// The other ear's band was moved along, or this one held back, to keep
    /// the ears within [`hearing::EAR_GAP_DB`].
    Gap,
}


impl Hub {
    pub fn demo_on(&self) -> bool {
        self.demo.is_some()
    }

    /// Turn demo mode on or off. Turning it off removes the pretend devices.
    pub fn set_demo(&mut self, on: bool) {
        if on && self.demo.is_none() {
            self.demo = Some(DemoBackend::default());
            self.demo_profiles = Some(demo_profiles());
            self.demo_twins = Twins::default();
            let first = self.demo_profiles.as_ref().map(|s| s.active().clone());
            if let Some(p) = first {
                self.apply(&p, true);
            }
        } else if !on {
            self.demo = None;
            self.demo_profiles = None;
            self.forget_places();
            self.demo_tunings = Tunings::default();
            self.demo_names = DeviceNames::default();
            self.lent.retain(|id, _| !id.starts_with("demo:"));
        }
        self.fix_current();
    }

    // ---- Two of the same device ----

    /// Use what was remembered about which device is which.
    pub fn set_twins(&mut self, twins: Twins) {
        self.twins = twins;
    }

    /// Which one of its kind a device is. A device keeps its place while
    /// it's plugged in.
    fn place(&mut self, dev: &DeviceInfo) -> Place {
        if let Some((serial, nth)) = self.places.get(&dev.id)
            && *serial == dev.serial
        {
            return Place { kind: dev.kind, nth: *nth };
        }
        self.forget_places();
        let there: Vec<(String, u8)> = self
            .devices()
            .into_iter()
            .filter(|d| d.id != dev.id && d.kind == dev.kind && d.pretend == dev.pretend)
            .filter_map(|d| self.places.get(&d.id).cloned())
            .collect();
        let twins = if dev.pretend { &mut self.demo_twins } else { &mut self.twins };
        let nth = if dev.kind == DeviceKind::Other { twins.place_of_its_own(dev.kind, &dev.serial) } else { twins.place(dev.kind, &dev.serial, &there) };
        self.places.insert(dev.id.clone(), (dev.serial.clone(), nth));
        Place { kind: dev.kind, nth }
    }

    /// Make a device number 1 of its kind, and the one that was number 1
    /// take its number: the settings each has in every profile go with the
    /// numbers. For when Lantern met them the wrong way round.
    pub fn make_first(&mut self, id: &str) -> bool {
        let Some(dev) = self.devices().into_iter().find(|d| d.id == id && d.problem.is_none()) else { return false };
        let mine = self.place(&dev).nth;
        let first = self.devices().into_iter().find(|d| d.id != id && d.kind == dev.kind && d.pretend == dev.pretend && self.places.get(&d.id).is_some_and(|(_, n)| *n == 1));
        let Some(first) = first.filter(|_| mine > 1) else { return false };
        let twins = if dev.pretend { &mut self.demo_twins } else { &mut self.twins };
        if !twins.swap(dev.kind, &dev.serial, &first.serial) {
            return false;
        }
        self.places.insert(dev.id.clone(), (dev.serial.clone(), 1));
        self.places.insert(first.id.clone(), (first.serial.clone(), mine));
        let profile = self.store_for(dev.pretend).active().clone();
        for d in [dev, first] {
            if d.writable && profile.has_kind(self.place(&d)) {
                self.apply_to(&d, &profile);
            }
        }
        true
    }

    /// Give every device that says who it is a place, first plugged in
    /// first, so the window can number two of the same.
    pub fn settle_places(&mut self) {
        for d in self.devices() {
            if !d.serial.is_empty() {
                self.place(&d);
            }
        }
    }

    fn forget_places(&mut self) {
        let ids: Vec<String> = self.devices().into_iter().map(|d| d.id).collect();
        self.places.retain(|id, _| ids.contains(id));
    }

    pub fn demo_mut(&mut self) -> Option<&mut DemoBackend> {
        self.demo.as_mut()
    }

    pub fn set_scanned(&mut self, mut devices: Vec<DeviceInfo>) {
        // (The picked mic that isn't Beacn's doesn't come from the USB
        // watcher, so a new look there says nothing about it.)
        devices.extend(self.scan.device(OTHER_MIC));
        self.ports.retain(|id, _| devices.iter().any(|d| &d.id == id));
        self.scan.set_devices(devices);
        self.fix_current();
    }

    /// The mixer's mic when it isn't Beacn's: a code that says which one, and
    /// what the computer calls it. None while there's none. It's a device
    /// like any other from then on, whose settings the app keeps itself and
    /// in the profiles; src/voice.rs does what they say.
    pub fn other_is(&mut self, mic: Option<(&str, &str)>) {
        let now = self.scan.device(OTHER_MIC).map(|d| d.serial);
        self.other_label = mic.map(|(_, label)| label.to_string()).unwrap_or_default();
        if now.as_deref() == mic.map(|(code, _)| code) {
            return;
        }
        // Muted when the one before went: the next one doesn't go live by
        // itself, whatever its own settings say.
        let muted = self.devices().iter().any(|d| !d.pretend && d.kind.has_mic() && self.read(&d.id, MUTE).is_ok_and(|v| v > 0.5));
        if now.is_some() {
            self.other_muted = muted;
            self.usb_gone_at(OTHER_MIC, Instant::now());
        }
        if let Some((code, _)) = mic {
            self.usb_found(DeviceInfo { id: OTHER_MIC.into(), kind: DeviceKind::Other, serial: code.into(), firmware: String::new(), pretend: false, writable: true, problem: None }, None);
            if (muted || self.other_muted)
                && let Err(e) = self.put_just_one(OTHER_MIC, MUTE, 1.0)
            {
                log::warn!("muting the picked mic: {e}");
            }
        }
    }

    /// The voice work that mic is to have, as src/voice.rs takes it.
    pub fn other_voice(&self) -> Option<crate::voice::VoiceSet> {
        self.scan.device(OTHER_MIC).map(|_| crate::voice::VoiceSet::read(|k| self.read(OTHER_MIC, k).ok()))
    }

    /// A device the live watcher found or read again.
    /// A device newly plugged in (or shown with its settings for the first
    /// time, say after another app let go of it) gets the active profile's
    /// settings back (or, if the profile has none for this kind of device
    /// yet, the device's own settings go into the profile). A device that
    /// was already showing its settings and is only read again ("Look
    /// again") keeps what it holds now, changes made on the device itself
    /// included, and that goes into the profile.
    pub fn usb_found(&mut self, info: DeviceInfo, settings: Option<DeviceSettings>) {
        let id = info.id.clone();
        let across_sleep = self.gone_across_sleep(&id);
        let was_shown = self.scan.device(&id).is_some_and(|d| d.writable);
        // Muted while it couldn't be reached: it never goes live by itself
        // when it can be again (see the end).
        let muted_unreachable = self.scan.device(&id).is_some_and(|d| d.problem.is_some()) && self.scan.kept.get(&(id.clone(), MUTE.to_string())).is_some_and(|v| *v > 0.5);
        // Settings the window could already show; one that wasn't read
        // before ("Press Look again to read it again") still gets the
        // profile's value when it's read now.
        let known: Vec<&'static str> = if was_shown { self.scan.keys(&id).unwrap_or_default() } else { Vec::new() };
        // Read for the first time since the computer woke up (not long ago).
        self.after_wake.retain(|(_, at)| at.elapsed() < WAKE_LOOK);
        let woke = settings.is_some() && self.after_wake.iter().any(|(d, _)| *d == id);
        // Not the device's own settings: what it holds after a sleep, a
        // device check that didn't end clean, or a firmware job.
        self.slept_gone.retain(|(_, at)| at.elapsed() < WAKE_LOOK);
        if firmware_job() && !self.unsure.contains(&id) {
            self.unsure.push(id.clone());
        }
        let not_its_own = woke || across_sleep || self.unsure.contains(&id) || self.slept_gone.iter().any(|(d, _)| *d == id);
        if settings.is_some() {
            self.after_wake.retain(|(d, _)| *d != id);
            self.slept_gone.retain(|(d, _)| *d != id);
            self.gone_at.retain(|(d, ..)| *d != id);
            if !firmware_job() {
                self.unsure.retain(|d| *d != id);
            }
        }
        let settings_read = settings.is_some();
        self.scan.upsert(info, settings);
        if !was_shown && self.scan.device(&id).is_some_and(|d| d.writable) {
            // Still running after all (the self-test does this): what the
            // devices say counts again.
            self.closing = false;
        }
        // Not reachable over USB: its other settings wait, but the mute is
        // made in PipeWire, so the profile's mute is on it at once (it never
        // goes live because USB can't be reached).
        // A mute already kept for it (set while it couldn't be reached, or
        // before) stays: looking again never changes it.
        if let Some(dev) = self.scan.device(&id).filter(|d| d.problem.is_some() && d.kind.has_audio() && !d.pretend)
            && !self.scan.kept.contains_key(&(id.clone(), MUTE.to_string()))
            && let Some(place) = self.known_place(&dev)
            && let Some((_, m)) = self.profiles.active().values(place).into_iter().find(|(k, _)| k == MUTE)
        {
            self.scan.kept.insert((id.clone(), MUTE.to_string()), m);
        }
        if let Some(dev) = self.scan.device(&id).filter(|d| d.writable) {
            let profile = self.profiles.active().clone();
            let place = self.place(&dev);
            if settings_read && dev.kind.has_audio() && self.before_update.needs(place) {
                // What it holds may be from Beacn's app: none of it is kept.
                self.put_back(&dev, &profile);
            } else if was_shown {
                if profile.has_kind(place) {
                    // After a sleep: what the device forgot comes back too.
                    let forgot = if woke { self.forgotten(&dev, &profile) } else { Vec::new() };
                    let from = self.scan.last_seq();
                    self.put_on(&dev, &profile, |k| !known.contains(&k) || forgot.iter().any(|f| f == k));
                    if woke && self.scan.last_seq() > from {
                        let wanted: Vec<(String, f64)> = profile.values(place).into_iter().filter(|(k, _)| forgot.contains(k)).collect();
                        self.wake_sent.retain(|(d, ..)| *d != id);
                        self.wake_sent.push((id.clone(), from + 1, self.scan.last_seq(), wanted));
                    }
                }
                self.snapshot(&dev);
            } else if profile.has_kind(place) {
                if !not_its_own {
                    self.keep_own(&dev, &profile);
                }
                self.apply_to(&dev, &profile);
            } else {
                self.snapshot(&dev);
            }
        }
        if muted_unreachable && self.scan.device(&id).is_some_and(|d| d.problem.is_none()) && self.read(&id, MUTE).is_ok_and(|v| v < 0.5) {
            // It goes on muted; unmuting is the person's to do.
            let _ = self.put_one(&id, MUTE, 1.0);
        }
        self.all_back();
        self.fix_current();
    }

    // ---- Around a firmware update (src/before_update.rs) ----

    /// Use what an update that was cut short left behind.
    pub fn set_before_update(&mut self, b: crate::before_update::BeforeUpdate) {
        self.before_update = b;
    }

    /// A firmware update is about to start: save the settings of every real
    /// Mic and Studio. Beacn's app may change them all, not only the one
    /// being updated. An error means it must not start.
    pub fn save_before_update(&mut self) -> Result<(), &'static str> {
        use crate::before_update as b;
        if !self.lent.is_empty() {
            return Err(b::IN_TEST);
        }
        // Devices from the last update that don't have theirs back yet keep
        // those: they're the person's, not what the device holds now.
        let mut saved = self.before_update.saved().cloned().unwrap_or_default();
        let mut trusted = vec![];
        for dev in self.scan.devices().into_iter().filter(|d| d.kind.has_audio() && d.writable && d.problem.is_none()) {
            let place = self.place(&dev);
            if self.before_update.needs(place) {
                continue;
            }
            trusted.push(dev.id.clone());
            for key in self.scan.keys(&dev.id).unwrap_or_default().into_iter().filter(|k| *k != MUTE) {
                // Where it's heading, if it's still rising.
                if let Some(v) = self.aim(&dev.id, key) {
                    saved.put(place, key, v);
                }
            }
        }
        if trusted.is_empty() {
            // Nothing new to save.
            return Ok(());
        }
        self.before_update.save(saved).map_err(|e| {
            log::warn!("couldn't save the settings before a firmware update: {e}");
            b::NOT_SAVED
        })?;
        // From here on what they hold counts only once it's read again.
        for id in trusted {
            if !self.unsure.contains(&id) {
                self.unsure.push(id);
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn settings_waiting(&self) -> bool {
        self.before_update.waiting()
    }

    /// The update ended, well or not. Nothing the devices held before counts
    /// any more: they're to be read again (the caller asks for that), and
    /// `usb_found` then puts the settings back.
    pub fn after_update(&mut self) {
        if !self.before_update.waiting() {
            return;
        }
        let ids: Vec<String> = self.scan.devices().into_iter().filter(|d| d.kind.has_audio()).map(|d| d.id).collect();
        for id in ids {
            self.distrust(&id);
        }
    }

    /// Put a device's settings back after an update: the profile's, and for
    /// any it doesn't have, the ones saved before the update.
    fn put_back(&mut self, dev: &DeviceInfo, profile: &Profile) {
        let place = self.place(dev);
        let mut all = profile.clone();
        for (k, v) in self.before_update.saved().map(|s| s.values(place)).unwrap_or_default() {
            if !profile.values(place).iter().any(|(have, _)| *have == k) {
                all.put(place, &k, v);
            }
        }
        let from = self.scan.last_seq();
        self.apply_to(dev, &all);
        // As after a sleep: one that isn't taken stays in the profile.
        self.wake_sent.retain(|(d, ..)| *d != dev.id);
        self.wake_sent.push((dev.id.clone(), from + 1, self.scan.last_seq(), all.values(place)));
    }

    /// A device whose settings have all gone out and been answered, with no
    /// firmware job running, has them back: its saved ones have done their
    /// work.
    fn all_back(&mut self) {
        if !self.before_update.waiting() || firmware_job() {
            return;
        }
        for dev in self.scan.devices().into_iter().filter(|d| d.kind.has_audio() && d.writable) {
            let busy = self.scan.in_flight.keys().any(|(d, _)| *d == dev.id) || self.ramp.iter().any(|r| r.id == dev.id);
            let place = self.place(&dev);
            if !busy && !self.unsure.contains(&dev.id) && self.before_update.needs(place) {
                self.before_update.done(place);
                log::info!("the {}'s settings are back after the firmware update", dev.kind.code());
            }
        }
    }

    /// A device's place without giving it one (one that can't be reached
    /// may not have said its serial): the one it had, or the only one of
    /// its kind.
    fn known_place(&self, dev: &DeviceInfo) -> Option<Place> {
        match self.places.get(&dev.id) {
            Some((serial, nth)) if *serial == dev.serial || dev.serial.is_empty() => Some(Place { kind: dev.kind, nth: *nth }),
            _ => {
                let alone = !self.devices().iter().any(|o| o.id != dev.id && o.kind == dev.kind && o.pretend == dev.pretend);
                alone.then_some(Place { kind: dev.kind, nth: 1 })
            }
        }
    }

    /// A Mic or Studio just plugged in may hold settings of its own, made on
    /// another computer or with another app. Before the active profile goes
    /// on it, those are kept as the profile "On device: Mic" (one for each
    /// kind of device, replaced each time), so nothing is lost. Nothing is
    /// kept when they're the same as the profile, when the active profile
    /// is that kept one, or for settings the app keeps itself. Nor when
    /// it holds nothing but the spec's defaults, or differs only in what its
    /// knob changes (the headphone level, turned all the time): those
    /// aren't settings of its own. The knob's level is kept along with the
    /// rest when something else differs.
    fn keep_own(&mut self, dev: &DeviceInfo, profile: &Profile) {
        if dev.pretend || !dev.kind.has_audio() || profile.from_device == Some(dev.kind) {
            return;
        }
        let Ok(keys) = self.scan.keys(&dev.id) else { return };
        let own: Vec<(&str, f64)> = keys
            .into_iter()
            .filter(|k| keepable(dev.kind, k) && *k != MUTE && !APP_KEPT.contains(k))
            .filter_map(|k| self.read(&dev.id, k).ok().map(|v| (k, v)))
            .collect();
        let place = self.place(dev);
        let mine = |(k, serial, _): &(DeviceKind, String, String)| *k == dev.kind && *serial == dev.serial;
        let rose: Vec<String> = self.rose.iter().filter(|r| mine(r)).map(|(_, _, key)| key.clone()).collect();
        self.rose.retain(|r| !mine(r));
        let own: Vec<(&str, f64)> = own.into_iter().filter(|(k, _)| !rose.iter().any(|r| r == k)).collect();
        let want: HashMap<String, f64> = profile.values(place).into_iter().collect();
        // Lantern Audio turned the ring off when it last closed.
        let counts = |k: &str, v: f64| !(self.lights_out && k == LIGHT && v == 0.0) && !ON_DEVICE.contains(&k);
        let differs = own.iter().any(|(k, v)| counts(k, *v) && want.get(*k).is_some_and(|w| (w - v).abs() > 1e-6));
        let defaults = own.iter().all(|(k, v)| !counts(k, *v) || spec_for(dev.kind, k).is_none_or(|s| (s.default - v).abs() <= 1e-6));
        if !differs || defaults {
            return;
        }
        let own: Vec<(&str, f64)> = own.into_iter().filter(|(k, v)| !(self.lights_out && *k == LIGHT && *v == 0.0)).collect();
        let kept = match self.profiles.keep_from_device(place, &own) {
            Ok(name) => {
                log::info!("a {} came in with settings of its own; kept them as a profile", dev.kind.code());
                Kept { profile: name, kind: dev.kind, active: profile.name.clone(), full: false }
            }
            Err(e) => {
                log::warn!("a {}'s own settings couldn't be kept as a profile: {e}", dev.kind.code());
                if e != crate::profiles::msg::TOO_MANY {
                    return;
                }
                // Said, so the person knows they're gone and why.
                Kept { profile: String::new(), kind: dev.kind, active: profile.name.clone(), full: true }
            }
        };
        // One note each (two devices can come in together); the same one
        // again replaces the one still waiting.
        self.kept.retain(|k| !(k.kind == kept.kind && k.profile == kept.profile && k.full == kept.full));
        self.kept.push(kept);
    }

    /// Said once: a device's own settings were kept as a profile (or
    /// couldn't be). The oldest first, one at a time.
    pub fn take_kept(&mut self) -> Option<Kept> {
        (!self.kept.is_empty()).then(|| self.kept.remove(0))
    }

    /// Lantern Audio is closing in the middle of a listening test: what the
    /// test turned off goes straight back, as there's no time for steps.
    /// (None of it is the headphone volume.) Never while a firmware job has
    /// the devices. Returns how many devices it was.
    pub fn give_back(&mut self, firmware_busy: bool) -> usize {
        if firmware_busy {
            return 0;
        }
        let lent = std::mem::take(&mut self.lent);
        for (id, was) in &lent {
            self.ramp.retain(|r| r.id != *id || !was.iter().any(|(k, _)| *k == r.key));
            for (key, v) in was {
                if let Err(e) = self.scan.write(id, key, *v) {
                    log::warn!("closing: {key} couldn't be put back after the listening test: {e}");
                }
            }
        }
        lent.len()
    }

    /// The person's choice about the light ring at closing (settings.json).
    pub fn set_lights_out(&mut self, on: bool) {
        self.lights_out = on;
    }

    /// Lantern Audio is closing: turn the light ring off on every real Mic
    /// and Studio that works, if the person chose that in Settings. The
    /// profile keeps the brightness it had, so the next start puts the
    /// lights back as the profile says. Never while a firmware job has the
    /// devices. Returns how many rings were turned off.
    pub fn lights_out(&mut self, firmware_busy: bool) -> usize {
        if !self.lights_out || firmware_busy {
            return 0;
        }
        // From here on nothing a device says goes into the profile.
        self.closing = true;
        self.ramp.clear();
        let devs: Vec<DeviceInfo> = self.scan.devices().into_iter().filter(|d| d.kind.has_audio() && d.writable && d.problem.is_none()).collect();
        let mut n = 0;
        for d in devs {
            if self.read(&d.id, LIGHT).is_ok_and(|v| v > 0.0) && self.scan.write(&d.id, LIGHT, 0.0).is_ok() {
                n += 1;
            }
        }
        n
    }

    /// A device the live watcher saw unplugged.
    /// Checked changes for real devices, for the USB thread to send.
    pub fn take_outbox(&mut self) -> Vec<Outgoing> {
        self.scan.take_outbox()
    }

    /// The USB thread's answers about changes it sent to one device.
    pub fn usb_sent(&mut self, id: &str, answers: Vec<Sent>) {
        let wake = |seq: u64| self.wake_sent.iter().any(|(d, from, to, _)| d == id && (*from..=*to).contains(&seq));
        // (Only answers that still count: one already replaced by a newer
        // change, made by hand, say, isn't the wake's to explain.)
        let after_wake = answers.iter().any(|a| a.result.is_err() && wake(a.seq) && self.scan.is_newest(id, &a.path, a.seq));
        // What the wake meant to put back, while the profile still wants it.
        let mut wanted: Vec<(String, f64)> = if after_wake {
            let place = self.scan.device(id).map(|d| self.place(&d));
            let now: HashMap<String, f64> = place.map(|p| self.profiles.active().values(p).into_iter().collect()).unwrap_or_default();
            self.wake_sent
                .iter()
                .filter(|(d, ..)| d == id)
                .flat_map(|(.., w)| w.iter().cloned())
                .filter(|(k, v)| now.get(k).is_some_and(|n| (n - v).abs() <= 1e-9))
                .collect()
        } else {
            Vec::new()
        };
        let last = answers.iter().map(|a| a.seq).max();
        let untried: Vec<&str> =
            answers.iter().filter(|a| matches!(&a.result, Err(e) if NOT_TRIED.contains(&e.as_str())) && self.scan.is_newest(id, &a.path, a.seq)).map(|a| a.path.as_str()).collect();
        if !untried.is_empty()
            && let (Some(dev), Some(st)) = (self.scan.device(id), self.scan.settings.get(id))
        {
            let paths: Vec<(&str, Option<String>)> = self.scan.keys(id).unwrap_or_default().into_iter().map(|k| (k, st.path_of(k))).collect();
            let place = self.place(&dev);
            let tried = |k: &str| !paths.iter().any(|(key, p)| *key == k && p.as_deref().is_some_and(|p| untried.contains(&p)));
            wanted.extend(self.profiles.active().values(place).into_iter().filter(|(k, _)| k != MUTE && !tried(k) && !self.is_lent(id, k)));
        }
        self.scan.sent(id, answers);
        if after_wake {
            // Said once, in words about the wake rather than about a change
            // the person made.
            let updated = self.scan.device(id).map(|d| self.place(&d)).is_some_and(|p| self.before_update.needs(p));
            self.scan.notice = Some(if updated { crate::before_update::NOT_ALL_BACK } else { NOT_BACK_AFTER_WAKE }.to_string());
        }
        if let Some(last) = last {
            self.wake_sent.retain(|(d, _, to, _)| d != id || *to > last);
        }
        // A change the device didn't take was put back: keep the profile
        // matching what the device really holds, so it isn't tried again at
        // the next plug-in.
        if let Some(dev) = self.scan.device(id).filter(|d| d.writable && d.problem.is_none()) {
            self.snapshot(&dev);
            // But not for what a wake put back (the device forgot it, the
            // person didn't change it), nor for what never reached the
            // device. The profile keeps those, so picking the profile again
            // (or a replug) tries again.
            let place = self.place(&dev);
            for (k, v) in wanted {
                if self.read(id, &k).is_ok_and(|now| (now - v).abs() > 1e-9) {
                    self.profiles.record(place, &k, v);
                    self.not_back.retain(|(d, key, _)| !(d == id && *key == k));
                    self.not_back.push((id.to_string(), k, v));
                }
            }
        }
        self.all_back();
    }

    /// A device check is about to start.
    pub fn check_asked(&mut self) {
        self.check_profile = Some(self.profiles.active_name().to_string());
    }

    /// The settings of a device just before a check tries them, as it holds
    /// them right then. They go into the profile now, so a check that's cut
    /// short is put right at the next plug-in.
    /// Another profile picked meanwhile keeps its own values.
    pub fn usb_before_check(&mut self, id: &str, now: DeviceSettings) {
        if self.check_profile.take().is_some_and(|p| p != self.profiles.active_name()) {
            return;
        }
        let Some(dev) = self.scan.device(id).filter(|d| d.writable && d.problem.is_none()) else { return };
        let Some(st) = self.scan.settings.get_mut(id).filter(|st| st.kind == now.kind) else { return };
        for (path, v) in now.values {
            if !self.scan.in_flight.contains_key(&(id.to_string(), path.clone())) {
                st.values.insert(path, v);
            }
        }
        self.snapshot(&dev);
    }

    /// A plain note about a change a device didn't take, once.
    pub fn take_notice(&mut self) -> Option<String> {
        self.scan.take_notice()
    }

    /// What a real Studio said about its second port.
    pub fn usb_second_port(&mut self, id: &str, port: SecondPort) {
        if self.scan.device(id).is_some_and(|d| d.kind == DeviceKind::Studio) {
            self.ports.insert(id.to_string(), port);
        }
    }

    /// The second port of a device as JSON for the window. Only a Studio
    /// has one; a pretend Studio shows a pretend second computer.
    pub fn second_port_json(&self, id: &str) -> String {
        let Some(dev) = self.devices().into_iter().find(|d| d.id == id && d.kind == DeviceKind::Studio) else {
            return second_port::unknown_json().to_string();
        };
        if dev.pretend {
            return self.demo_ports.get(id).cloned().unwrap_or_else(second_port::demo).to_json().to_string();
        }
        match self.ports.get(id) {
            Some(p) if dev.problem.is_none() => p.to_json().to_string(),
            _ => second_port::unknown_json().to_string(),
        }
    }

    /// Move an app on a Studio's second computer to another channel (0
    /// main, 1 to 4 Link 1 to 4). A pretend Studio's moves happen here; for
    /// a real one this gives the name to send, and shows the move at once
    /// until the Studio is read again.
    /// `sendable` says whether a real Studio can be told now: when it can't,
    /// nothing is shown as moved.
    pub fn move_port_app(&mut self, id: &str, shown: &str, channel: u8, sendable: bool) -> Result<Option<String>, &'static str> {
        let dev = self.devices().into_iter().find(|d| d.id == id && d.kind == DeviceKind::Studio).ok_or(second_port::APP_GONE)?;
        if second_port::channel_from(channel).is_none() || dev.problem.is_some() {
            return Err(second_port::NOT_MOVED);
        }
        if dev.pretend {
            let p = self.demo_ports.entry(id.to_string()).or_insert_with(second_port::demo);
            return if p.moved(shown, channel) { Ok(None) } else { Err(second_port::APP_GONE) };
        }
        let p = self.ports.get_mut(id).ok_or(second_port::APP_GONE)?;
        let raw = p.app_to_move(shown).ok_or(second_port::APP_GONE)?.raw.clone();
        if !sendable {
            return Err(NOT_WATCHING);
        }
        p.moved(shown, channel);
        p.note = None;
        Ok(Some(raw))
    }

    /// What the wake watcher says about the latest sleep, told before each
    /// USB event (see [`Self::gone_at`]).
    pub fn sleep_seen(&mut self, sleep: crate::wake::Sleep) {
        self.sleep = sleep;
    }

    /// The device went between the latest sleep beginning and the first
    /// moments after waking from it, and that sleep was lately: it was reset
    /// across the sleep, not unplugged by the person. A sleep not woken from
    /// (or that never happened) has no "after waking". While a device check
    /// runs the USB thread hears nothing else, so a reset at a wake that
    /// came during a check, or just before one began, is heard only once
    /// the check ends: the first moments after waking are counted from
    /// then.
    fn gone_across_sleep(&mut self, id: &str) -> bool {
        // Kept from when it was heard: it may have waited a long while
        // behind a device check.
        self.gone_at.retain(|(.., heard)| heard.elapsed() < WAKE_LOOK);
        let Some(slept) = self.sleep.began else { return false };
        let Some(woke) = self.sleep.woke.filter(|w| *w >= slept) else { return false };
        let heard = match self.check {
            // Running at some time from the wake to the end of its first moments.
            Some((from, until)) if from <= woke + RESET_AFTER_WAKE && until.is_none_or(|u| u >= woke) => until.unwrap_or_else(Instant::now).max(woke),
            _ => woke,
        };
        if heard.elapsed() >= WAKE_LOOK {
            return false;
        }
        self.gone_at.iter().any(|(d, went, _)| d == id && *went >= slept && *went <= heard + RESET_AFTER_WAKE)
    }

    /// A device was unplugged just now.
    #[cfg(test)]
    pub fn usb_gone(&mut self, id: &str) {
        self.usb_gone_at(id, Instant::now());
    }

    /// A device was unplugged at about `went` (when the USB plug thread
    /// heard it; the window may hear it much later).
    pub fn usb_gone_at(&mut self, id: &str, went: Instant) {
        if self.scan.device(id).is_some_and(|d| d.kind.has_audio() && d.writable) {
            self.gone_at.retain(|(d, ..)| d != id);
            self.gone_at.push((id.to_string(), went, Instant::now()));
        }
        if let Some(dev) = self.scan.device(id) {
            let rising: Vec<String> = self.ramp.iter().filter(|r| r.id == id).map(|r| r.key.clone()).collect();
            self.rose.retain(|(k, serial, _)| !(*k == dev.kind && *serial == dev.serial));
            // What the listening test turned off isn't the person's either.
            let lent = self.lent.get(id).into_iter().flatten().map(|(k, _)| k.clone());
            self.rose.extend(rising.into_iter().chain(lent).map(|key| (dev.kind, dev.serial.clone(), key)));
        }
        if let Some((_, at)) = self.after_wake.iter().find(|(d, _)| d == id) {
            self.slept_gone.retain(|(d, _)| d != id);
            self.slept_gone.push((id.to_string(), *at));
        }
        if firmware_job() && !self.unsure.iter().any(|d| d == id) {
            self.unsure.push(id.to_string());
        }
        self.after_wake.retain(|(d, _)| d != id);
        self.wake_sent.retain(|(d, ..)| d != id);
        self.not_back.retain(|(d, ..)| d != id);
        self.ports.remove(id);
        self.scan.remove(id);
        self.forget_places();
        self.ramp.retain(|r| r.id != id);
        self.gap_rising.retain(|d| d != id);
        // The profile still has these, and puts them back at the next
        // plug-in.
        self.lent.remove(id);
        self.eq_before.retain(|(d, _), _| d != id);
        self.start_before.remove(id);
        // A question about phantom power is about this device and this
        // profile: asked again if it's plugged in with a profile that wants it.
        self.phantom_ask.retain(|(d, _)| d != id);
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
        let best = |d: &&DeviceInfo| d.kind.has_mic() && d.problem.is_none();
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

    /// A change made by hand. Like [`Self::write`], and says when the change
    /// is one to mention for the listener's ears.
    pub fn write_by_hand(&mut self, id: &str, key: &str, value: f64) -> Result<Option<EarNote>, DeviceError> {
        if rises_gently(key) {
            // Changing it by hand stops a gentle rise under way for it.
            self.stop_rise(id, key);
        }
        if let Some(l) = self.lent.get_mut(id) {
            l.retain(|(k, _)| k != key);
        }
        if let Some(which) = TUNING_KEYS.iter().position(|k| *k == key) {
            // More or less of the listening test changes the EQ with it.
            let stored = spec_for(self.kind_of(id)?, key).ok_or_else(|| DeviceError::UnknownSetting(key.into()))?.validate(value)?;
            let mut v = [0.0; 3];
            for (slot, k) in v.iter_mut().zip(TUNING_KEYS) {
                *slot = self.read(id, k)?;
            }
            v[which] = stored;
            self.use_tuning(id, v[0] as u32, v[1], v[2]);
            return Ok(None);
        }
        let before = self.read(id, key).unwrap_or(0.0);
        let stored = self.put_one(id, key, value)?;
        self.by_hand(id);
        if self.after_change(id, key) {
            return Ok(Some(EarNote::Gap));
        }
        Ok(hearing::big_boost(key, before, stored).then_some(EarNote::Boost))
    }

    /// Put a setting back to what it was before Lantern moved it. What makes
    /// headphones louder comes back a little at a time.
    pub fn ease_back(&mut self, id: &str, key: &str, value: f64) -> Result<(), DeviceError> {
        let cur = self.read(id, key)?;
        if rises_gently(key) && value > cur + RAMP_STEP_DB {
            self.start_rise(id, key, value);
            return Ok(());
        }
        // More gain on the voice is louder in the person's own headphones
        // too, while they hear their mic there: that's turned down first.
        if voice_jumps(key, cur, value)
            && self.read(id, MONITOR).is_ok()
            && let Some(dev) = self.devices().into_iter().find(|d| d.id == id && d.writable)
        {
            let value = spec_for(dev.kind, key).ok_or_else(|| DeviceError::UnknownSetting(key.into()))?.validate(value)?;
            self.by_hand(id);
            self.put_values(&dev, vec![(key.to_string(), value)], "By hand");
            return Ok(());
        }
        self.write_by_hand(id, key, value).map(|_| ())
    }

    pub fn write(&mut self, id: &str, key: &str, value: f64) -> Result<f64, DeviceError> {
        let stored = self.put_one(id, key, value)?;
        self.by_hand(id);
        self.after_change(id, key);
        Ok(stored)
    }

    /// The person changed a real device (a control in the window, a
    /// ready-made EQ, a reset...): the active profile is theirs now, so a
    /// kept "On device" one is never replaced by the next device's own
    /// settings. Not while a profile itself is going on.
    fn by_hand(&mut self, id: &str) {
        if !self.bulk && self.scan.device(id).is_some() {
            self.profiles.make_active_own();
        }
    }

    /// Keep the ears together after a change to the headphone EQ. True when
    /// a band had to move.
    fn after_change(&mut self, id: &str, key: &str) -> bool {
        if self.bulk {
            return false;
        }
        match hearing::ear_band(key) {
            Some(b) if matches!(b.what, "gain" | "on" | "type") => !self.eq_rising(id) && self.close_ear_gap(id, b.band, b.left, b.what != "gain"),
            _ if key == hearing::LINKED => self.close_ear_gaps(id),
            _ => false,
        }
    }

    /// Every band of a device, with the left ear leading. Waits while gains
    /// are still rising; the end of the rise looks again.
    fn close_ear_gaps(&mut self, id: &str) -> bool {
        if self.eq_rising(id) {
            return false;
        }
        let mut moved = false;
        for band in 1..=crate::schema::EQ_BANDS {
            moved |= self.close_ear_gap(id, band, true, true);
        }
        if self.eq_rising(id) {
            self.gap_rising.push(id.to_string());
        }
        moved
    }

    /// Bring one band's gains within [`hearing::EAR_GAP_DB`] of each other,
    /// when the ears have an EQ each. `left_leads`: the left ear was just
    /// changed, so the right one follows. `gently`: a gain that goes up does
    /// so in steps (not while a hand is moving the other ear's).
    fn close_ear_gap(&mut self, id: &str, band: usize, left_leads: bool, gently: bool) -> bool {
        // Not there on older firmware, and one EQ for both ears has no gap.
        if !self.read(id, hearing::LINKED).is_ok_and(|v| v < 0.5) {
            return false;
        }
        let ear = |left: bool| -> Option<hearing::Sounding> {
            let get = |what| self.read(id, &hearing::ear_key(left, band, what)).ok();
            Some(hearing::Sounding::new(get("on")?, get("type")?, get("gain")?))
        };
        let (Some(lead), Some(follow)) = (ear(left_leads), ear(!left_leads)) else { return false };
        let (a, b) = hearing::close_gap(lead, follow);
        let mut moved = false;
        for (left, gain) in [(left_leads, a), (!left_leads, b)] {
            if let Some(g) = gain {
                let key = hearing::ear_key(left, band, "gain");
                if gently && self.read(id, &key).is_ok_and(|cur| g > cur + RAMP_STEP_DB) {
                    self.start_rise(id, &key, g);
                    moved = true;
                } else {
                    moved |= self.put_one(id, &key, g).is_ok();
                }
            }
        }
        moved
    }

    /// False for a headphone EQ change nobody hears: where an ear's band
    /// works while that band is off, or one EQ becoming two alike.
    fn is_heard(&self, id: &str, key: &str) -> bool {
        let get = |left, band, what| self.read(id, &hearing::ear_key(left, band, what)).ok();
        if key == hearing::LINKED {
            return (1..=crate::schema::EQ_BANDS).any(|b| ["on", "type", "freq", "gain", "q"].iter().any(|w| get(true, b, w) != get(false, b, w)));
        }
        match hearing::ear_band(key) {
            Some(b) if matches!(b.what, "freq" | "q") => get(b.left, b.band, "on") != Some(0.0),
            _ => true,
        }
    }

    fn eq_rising(&self, id: &str) -> bool {
        self.ramp.iter().any(|r| r.id == id && hearing::is_headphone_gain(&r.key))
    }

    /// Send one change to its device and remember it in the profile. "Mute
    /// the mic" goes to every mic there is: it's made in PipeWire for all of
    /// them at once, so one showing "not muted" while another is muted (or
    /// the other way round) would be wrong, and unplugging the muted one
    /// must not unmute the rest.
    fn put_one(&mut self, id: &str, key: &str, value: f64) -> Result<f64, DeviceError> {
        let stored = self.put_just_one(id, key, value)?;
        if key == MUTE {
            let Some(me) = self.devices().into_iter().find(|d| d.id == id) else { return Ok(stored) };
            for d in self.devices() {
                // (One that can't be reached over USB too: see `value`.)
                let other = d.id != id && d.kind.has_mic() && d.pretend == me.pretend;
                if other && let Err(e) = self.put_just_one(&d.id, key, value) {
                    log::warn!("muting {}: {e}", d.id);
                }
            }
        }
        Ok(stored)
    }

    fn put_just_one(&mut self, id: &str, key: &str, value: f64) -> Result<f64, DeviceError> {
        let backend: &mut dyn DeviceBackend = match &mut self.demo {
            Some(d) if d.device(id).is_some() => d,
            _ if self.scan.device(id).is_some() => &mut self.scan,
            _ => return Err(DeviceError::UnknownDevice(id.to_string())),
        };
        log::debug!("{}: {id} {key} = {value}", backend.name());
        let was = backend.read(id, key).ok();
        let stored = backend.write(id, key, value)?;
        // What Undo remembers belongs to the view it was made in: put back
        // in the other one, it would replace what the person made there.
        if VIEWS.contains(&key) && was != Some(stored) {
            self.start_before.remove(id);
            if key == "eq.mode" {
                self.eq_before.remove(&(id.to_string(), For::Voice));
            }
        }
        // Changed again (by hand, a profile, a reset): what's sent now is
        // what counts.
        self.not_back.retain(|(d, k, _)| !(d == id && k == key));
        if key == "studio.phantom" {
            // Setting phantom power by hand answers a profile's question
            // for that device.
            self.phantom_ask.retain(|(ask, _)| ask != id);
        }
        if let Some(dev) = backend.device(id)
            && !self.is_lent(id, key)
        {
            // (One that can't be reached isn't given a place for it.)
            let place = if dev.problem.is_some() { self.known_place(&dev) } else { Some(self.place(&dev)) };
            match place {
                Some(place) => self.store_for(dev.pretend).record(place, key, stored),
                // Its place isn't known, but the mute is every mic's: the
                // profile hears it all the same.
                None if key == MUTE => self.store_for(dev.pretend).record_mute_everywhere(stored),
                None => {}
            }
        }
        Ok(stored)
    }

    fn is_lent(&self, id: &str, key: &str) -> bool {
        self.lent.get(id).is_some_and(|l| l.iter().any(|(k, _)| k == key))
    }

    /// Set the headphones up for the listening test, remembering how they
    /// were (where they were heading, if something was still rising).
    pub fn lend_for_test(&mut self, id: &str) {
        let Some(dev) = self.backend_for(id).ok().and_then(|b| b.device(id)) else { return };
        let mut values = vec![];
        for (key, v) in FOR_TEST {
            let Some(was) = self.aim(id, key) else { continue };
            if !self.is_lent(id, key) && was != v {
                let place = self.place(&dev);
                self.store_for(dev.pretend).record(place, key, was);
                self.lent.entry(id.to_string()).or_default().push((key.to_string(), was));
            }
            values.push((key.to_string(), v));
        }
        self.put_values(&dev, values, "the listening test");
    }

    /// Change one setting for a while (the mic check): the profile keeps
    /// what it was until [`Self::keep_lent`], so neither an unplug nor a
    /// crash in the middle makes this the person's own.
    pub fn lend(&mut self, id: &str, key: &str, value: f64) -> Result<(), DeviceError> {
        let dev = self.backend_for(id)?.device(id).ok_or_else(|| DeviceError::UnknownDevice(id.into()))?;
        let value = spec_for(dev.kind, key).ok_or_else(|| DeviceError::UnknownSetting(key.into()))?.validate(value)?;
        let was = match self.aim(id, key) {
            Some(v) => v,
            None => self.read(id, key)?,
        };
        if was == value {
            return Ok(());
        }
        if !self.is_lent(id, key) {
            let place = self.place(&dev);
            self.store_for(dev.pretend).record(place, key, was);
            self.lent.entry(id.to_string()).or_default().push((key.to_string(), was));
        }
        self.put_values(&dev, vec![(key.to_string(), value)], "the mic check");
        Ok(())
    }

    /// What was lent on this device stays, as if set by hand.
    pub fn keep_lent(&mut self, id: &str) {
        let Some(lent) = self.lent.remove(id) else { return };
        let Some(dev) = self.backend_for(id).ok().and_then(|b| b.device(id)) else { return };
        self.by_hand(id);
        for (key, _) in lent {
            if let Some(now) = self.aim(id, &key) {
                let place = self.place(&dev);
                self.store_for(dev.pretend).record(place, &key, now);
            }
        }
    }

    /// The listening test is over: everything back as it was, gently.
    pub fn end_test(&mut self, id: &str) {
        let Some(was) = self.lent.remove(id) else { return };
        if let Some(dev) = self.backend_for(id).ok().and_then(|b| b.device(id)) {
            self.put_values(&dev, was, "the listening test");
        }
    }

    /// Whether a mute was set for this device (by the person, a profile or
    /// the shortcut), rather than only read as the default.
    pub fn mute_was_set(&self, id: &str) -> bool {
        self.scan.kept.contains_key(&(id.to_string(), MUTE.to_string()))
    }

    pub fn in_test(&self, id: &str) -> bool {
        self.lent.contains_key(id)
    }

    /// Whether the headphones are set up for the listening test yet: None
    /// while a change is on its way or a volume is coming back up, false
    /// when the device didn't take one or never said how one is set.
    pub fn test_ready(&self, id: &str) -> Option<bool> {
        if self.ramp.iter().any(|r| r.id == id) || FOR_TEST.iter().any(|(k, _)| self.scan.waiting(id, k)) {
            return None;
        }
        // One the device doesn't have can't spoil the test.
        let lacks = |k| self.scan.settings.get(id).is_none_or(|st| !has_key(st.kind, st.firmware, k));
        Some(FOR_TEST.iter().all(|(k, v)| self.read(id, k).map_or_else(|_| lacks(k), |cur| (cur - v).abs() < 0.6)))
    }

    // ---- Profiles ----

    /// The profiles a device's changes go into: pretend ones for pretend
    /// devices (while demo mode is on), the person's own otherwise.
    fn store_for(&mut self, pretend: bool) -> &mut ProfileStore {
        match (&mut self.demo_profiles, pretend) {
            (Some(d), true) => d,
            _ => &mut self.profiles,
        }
    }

    /// The profiles the window shows: pretend ones in demo mode.
    pub fn shown_profiles(&self) -> &ProfileStore {
        self.demo_profiles.as_ref().unwrap_or(&self.profiles)
    }

    pub(crate) fn shown_profiles_mut(&mut self) -> &mut ProfileStore {
        let demo = self.demo_profiles.is_some();
        self.store_for(demo)
    }

    /// Use the person's own profiles from now on (loaded from disk).
    pub fn set_profiles(&mut self, store: ProfileStore) {
        self.profiles = store;
    }

    /// Save the person's own profiles if anything changed.
    pub fn save_profiles(&mut self) {
        if let Err(e) = self.profiles.save() {
            log::warn!("couldn't save profiles: {e}");
        }
    }

    /// Put a profile's settings on one device. Only settings the device has
    /// and that differ are changed, and every change goes through the same
    /// checks as one made by hand.
    ///
    /// Two settings get extra care. Headphones are made louder a few dB at a
    /// time, so a profile never makes them jump. Phantom power is only turned
    /// off by a profile; turning it on waits for the person's yes, since some
    /// microphones can be harmed by it.
    fn apply_to(&mut self, dev: &DeviceInfo, profile: &Profile) {
        self.not_back.retain(|(d, ..)| *d != dev.id);
        self.ramp.retain(|r| r.id != dev.id);
        self.phantom_ask.retain(|(id, _)| *id != dev.id);
        // What was there before belongs to the profile before.
        self.eq_before.retain(|(id, _), _| *id != dev.id);
        self.start_before.remove(&dev.id);
        self.gap_rising.retain(|id| *id != dev.id);
        self.lent.remove(&dev.id);
        let mut values = profile.values(self.place(dev));
        // A profile from before listening tests has an EQ without one. The
        // test of the profile before mustn't seem to be in it.
        if !values.iter().any(|(k, _)| k == TUNING_KEYS[0]) && self.read(&dev.id, TUNING_KEYS[0]).is_ok_and(|v| v != 0.0) {
            values.push((TUNING_KEYS[0].to_string(), 0.0));
        }
        self.put_values(dev, values, &profile.name);
    }

    /// Put the profile's values for the keys `want` picks on one device,
    /// with the same care as [`Self::apply_to`], keeping any rise or phantom
    /// question already under way for other keys.
    fn put_on(&mut self, dev: &DeviceInfo, profile: &Profile, want: impl Fn(&str) -> bool) {
        let values = profile.values(self.place(dev)).into_iter().filter(|(k, _)| want(k)).collect();
        self.put_values(dev, values, &profile.name);
    }

    /// Put many values on one device, with that care. `from` names what
    /// they came from (a profile) for the phantom power question.
    fn put_values(&mut self, dev: &DeviceInfo, values: Vec<(String, f64)>, from: &str) {
        if values.is_empty() {
            return;
        }
        let was = std::mem::replace(&mut self.bulk, true);
        // Some changes can be much louder at the same volume. Turn the volume
        // down first, then let it rise. The same for the person's own voice
        // in their headphones, if they hear their mic there.
        let differs = |k: &str, v: f64| self.read(&dev.id, k).ok().filter(|cur| (cur - v).abs() > 1e-9);
        let louder = values.iter().any(|(k, v)| jumps(k) && differs(k, *v).is_some() && self.is_heard(&dev.id, k));
        let voice = values.iter().any(|(k, v)| differs(k, *v).is_some_and(|cur| voice_jumps(k, cur, *v)));
        let mut dipped = vec![];
        // What's turned down first, and the number of that change: what
        // could be loud waits until the device has really taken it.
        let mut turned_down: Vec<(&str, u64)> = vec![];
        for (key, needed) in [(LEVEL, louder), (MONITOR, voice)] {
            let Ok(cur) = self.read(&dev.id, key) else { continue };
            let Some(crate::schema::SpecKind::Float { min, .. }) = spec_for(dev.kind, key).map(|s| s.kind) else { continue };
            if !needed || cur <= min {
                continue;
            }
            // A rise under way was heading somewhere: still go there.
            let to = values.iter().find(|(k, _)| k == key).map(|(_, v)| *v).or_else(|| self.aim(&dev.id, key)).unwrap_or(cur);
            self.stop_rise(&dev.id, key);
            if self.put_one(&dev.id, key, (cur.min(to) - DIP_DB).max(min)).is_ok() {
                turned_down.push((key, self.scan.next_seq));
                self.start_rise(&dev.id, key, to);
                dipped.push(key);
            }
        }
        // A Studio's second port starting to play in the headphones comes in
        // from silence too.
        let port_on = values.iter().any(|(k, v)| k == PORT_HEARD && *v > 0.5) && self.read(&dev.id, PORT_HEARD).is_ok_and(|cur| cur < 0.5);
        let mut port_to = None;
        if port_on && let Ok(cur) = self.read(&dev.id, PORT_VOLUME) {
            port_to = Some(values.iter().find(|(k, _)| k == PORT_VOLUME).map_or(cur, |(_, v)| *v));
            if cur > 0.0 {
                match self.write(&dev.id, PORT_VOLUME, 0.0) {
                    Ok(_) => turned_down.push((PORT_VOLUME, self.scan.next_seq)),
                    Err(e) => {
                        log::warn!("the second port couldn't be turned down first on {}: {e}", dev.id);
                        port_to = None;
                    }
                }
            }
        }
        for (key, v) in values {
            if dipped.contains(&key.as_str()) || (port_on && key == PORT_VOLUME) {
                continue;
            }
            if port_on && port_to.is_none() && key == PORT_HEARD {
                continue; // never on at an unknown volume
            }
            if rises_gently(&key) {
                self.stop_rise(&dev.id, &key);
            }
            match self.read(&dev.id, &key) {
                Ok(cur) if key == "studio.phantom" && v > 0.5 && cur < 0.5 => {
                    self.phantom_ask.retain(|(id, _)| *id != dev.id);
                    self.phantom_ask.push((dev.id.clone(), from.to_string()));
                }
                Ok(cur) if rises_gently(&key) && v > cur + RAMP_STEP_DB => self.start_rise(&dev.id, &key, v),
                Ok(cur) if (cur - v).abs() > 1e-9 => {
                    self.scan.after = turned_down
                        .iter()
                        .filter(|(quiet, _)| match *quiet {
                            LEVEL => jumps(&key),
                            MONITOR => voice_jumps(&key, cur, v),
                            _ => key == PORT_HEARD,
                        })
                        .map(|(_, seq)| *seq)
                        .collect();
                    let written = self.write(&dev.id, &key, v);
                    self.scan.after.clear();
                    if let Err(e) = written {
                        log::warn!("{from:?}: {key} wasn't put on {}: {e}", dev.id);
                    }
                }
                _ => {}
            }
        }
        if let Some(to) = port_to {
            self.start_rise(&dev.id, PORT_VOLUME, to);
        }
        self.bulk = was;
        self.close_ear_gaps(&dev.id);
    }

    // ---- Ready-made EQs (src/eq_presets.rs) ----

    /// Where a setting is heading: the end of its rise, or what it is now.
    fn aim(&self, id: &str, key: &str) -> Option<f64> {
        self.ramp.iter().find(|r| r.id == id && r.key == key).map(|r| r.to).or_else(|| self.read(id, key).ok())
    }

    /// The settings that make up one EQ on this device, empty when it has
    /// none of them.
    fn eq_keys(&self, id: &str, which: For) -> Vec<&'static str> {
        let Ok(keys) = self.backend_for(id).and_then(|b| b.keys(id)) else { return Vec::new() };
        let mine = |k: &str| match which {
            For::Voice => k.starts_with("eq.band"),
            For::Headphones => k != hearing::LINKED && k.starts_with("headphones.eq."),
        };
        keys.into_iter().filter(|k| mine(k)).collect()
    }

    /// The values that put these bands on this device's EQ.
    fn eq_values(&self, id: &str, which: For, bands: &[Band]) -> Vec<(String, f64)> {
        let tones = |k: &str, t: [f64; 3]| {
            let (i, on) = match k.strip_prefix("headphones.eq.")? {
                "bass.amount" => (0, false),
                "mids.amount" => (1, false),
                "treble.amount" => (2, false),
                "bass.on" => (0, true),
                "mids.on" => (1, true),
                "treble.on" => (2, true),
                _ => return None,
            };
            Some(if on { (t[i] != 0.0) as i32 as f64 } else { t[i] })
        };
        let whole: Option<&[Band; crate::schema::EQ_BANDS]> = bands.try_into().ok();
        // Tuned to the person's ears: that stays on top of a ready-made EQ.
        let tuned = if which == For::Headphones { self.tuning_gains(id) } else { NO_TUNING };
        self.eq_keys(id, which)
            .into_iter()
            .filter_map(|k| {
                let banded = k.split_once(".band").and_then(|(_, rest)| {
                    let (n, what) = rest.split_once('.')?;
                    let b = bands.get(n.parse::<usize>().ok()?.checked_sub(1)?)?;
                    Some(match what {
                        "on" => 1.0,
                        "type" => b.shape,
                        "freq" => b.freq,
                        "gain" => match hearing::ear_band(k) {
                            Some(e) => (b.gain + tuned[usize::from(!e.left)][e.band - 1]).clamp(-12.0, 12.0),
                            None => b.gain,
                        },
                        "q" => b.q,
                        _ => return None,
                    })
                });
                Some((k.to_string(), banded.or_else(|| tones(k, as_tones(whole?)))?))
            })
            .collect()
    }

    /// Put EQ values on a device: what gets quieter first, then the shapes,
    /// then what gets louder, so nothing is loud on the way.
    fn put_eq(&mut self, id: &str, mut values: Vec<(String, f64)>, from: &str) -> bool {
        let Some(dev) = self.backend_for(id).ok().and_then(|b| b.device(id)).filter(|d| d.writable) else { return false };
        values.sort_by_key(|(k, v)| match self.read(id, k) {
            Ok(cur) if k.ends_with(".gain") || k.ends_with(".amount") => if *v <= cur { 0 } else { 2 },
            _ => 1,
        });
        self.put_values(&dev, values, from);
        true
    }

    /// The ready-made EQ this device has now, or none when it's the
    /// person's own.
    pub fn eq_preset(&self, id: &str, which: For) -> Option<&'static str> {
        which.presets().iter().find(|p| {
            let want = self.eq_values(id, which, &p.bands);
            !want.is_empty() && want.iter().all(|(k, v)| self.aim(id, k).is_some_and(|x| (x - v).abs() < 0.02))
        }).map(|p| p.name)
    }

    /// Put a ready-made EQ on a device. The person's own EQ is remembered
    /// for [`Self::undo_eq`].
    pub fn use_eq_preset(&mut self, id: &str, which: For, name: &str) -> bool {
        let Some(p) = which.find(name) else { return false };
        let values = self.eq_values(id, which, &p.bands);
        if values.is_empty() {
            return false;
        }
        if self.eq_preset(id, which).is_none() {
            self.remember_eq(id, which);
        }
        self.by_hand(id);
        self.put_eq(id, values, name)
    }

    /// Keep the EQ as it is now, for [`Self::undo_eq`].
    fn remember_eq(&mut self, id: &str, which: For) {
        let mut keys = self.eq_keys(id, which);
        if which == For::Headphones {
            keys.extend(TUNING_KEYS);
            // Whether both ears share it is part of what was there.
            keys.push(hearing::LINKED);
        }
        let own = keys.into_iter().filter_map(|k| Some((k.to_string(), self.aim(id, k)?))).collect();
        self.eq_before.insert((id.to_string(), which), own);
    }

    /// True while [`Self::undo_eq`] has something to go back to.
    pub fn can_undo_eq(&self, id: &str, which: For) -> bool {
        self.eq_before.contains_key(&(id.to_string(), which))
    }

    /// Go back to the EQ from before a ready-made one was picked.
    pub fn undo_eq(&mut self, id: &str, which: For) -> bool {
        match self.eq_before.remove(&(id.to_string(), which)) {
            Some(own) => {
                self.by_hand(id);
                self.put_eq(id, own, "Undo")
            }
            None => false,
        }
    }

    // ---- Tuned to the person's ears (src/ear_tuning.rs) ----

    /// Use the person's saved listening tests (loaded from disk).
    pub fn set_tunings(&mut self, t: Tunings) {
        self.tunings = t;
    }

    /// Use the names given to devices (loaded from disk).
    pub fn set_names(&mut self, n: DeviceNames) {
        self.names = n;
    }

    /// Name a device on this computer; nothing is sent to it.
    pub fn name_device(&mut self, id: &str, raw: &str) -> Result<(), String> {
        let d = self.backend_for(id).ok().and_then(|b| b.device(id)).ok_or(crate::device_names::NO_SERIAL)?;
        let (serial, model, pretend) = (d.serial.clone(), d.kind.label(), d.pretend);
        let names = if pretend { &mut self.demo_names } else { &mut self.names };
        names.set(&serial, model, raw).map_err(String::from)
    }

    fn kind_of(&self, id: &str) -> Result<DeviceKind, DeviceError> {
        self.backend_for(id)?.device(id).map(|d| d.kind).ok_or_else(|| DeviceError::UnknownDevice(id.into()))
    }

    fn is_pretend(&self, id: &str) -> bool {
        self.backend_for(id).ok().and_then(|b| b.device(id)).is_some_and(|d| d.pretend)
    }

    /// The listening tests for this device: pretend devices have their own.
    pub fn tunings(&self, id: &str) -> &Tunings {
        if self.is_pretend(id) { &self.demo_tunings } else { &self.tunings }
    }

    pub fn tunings_mut(&mut self, id: &str) -> &mut Tunings {
        if self.is_pretend(id) { &mut self.demo_tunings } else { &mut self.tunings }
    }

    /// What the picked listening test adds to each band now. Nothing when
    /// none is picked, or it was deleted.
    fn tuning_gains(&self, id: &str) -> EarGains {
        let get = |k| self.read(id, k).unwrap_or(0.0);
        match self.tunings(id).get(get(TUNING_KEYS[0]) as u32) {
            Some(t) => ear_tuning::at_strength(&ear_tuning::correction(&t.ears), get(TUNING_KEYS[1]), get(TUNING_KEYS[2])),
            None => NO_TUNING,
        }
    }

    /// One ear's headphone EQ as it is now, on newer firmware.
    fn ear_eq(&self, id: &str, left: bool) -> Option<Vec<(bool, Band)>> {
        (1..=crate::schema::EQ_BANDS)
            .map(|n| {
                let get = |what| self.aim(id, &hearing::ear_key(left, n, what));
                Some((get("on")? > 0.5, Band { shape: get("type")?, freq: get("freq")?, gain: get("gain")?, q: get("q")? }))
            })
            .collect()
    }

    /// What the headphone EQ adds at each pitch of the listening test, left
    /// ear then right, so the test can allow for it.
    pub fn ear_eq_at_pitches(&self, id: &str) -> [[f64; 7]; 2] {
        [true, false].map(|left| match self.ear_eq(id, left) {
            Some(bands) => ear_tuning::PITCHES.map(|f| ear_tuning::eq_db(&bands, f)),
            None => [0.0; 7],
        })
    }

    /// Pick a listening test for the headphones (0 for none), and how much
    /// of it to use for the lower and the higher sounds (0 to 100). The EQ
    /// under it stays as it was. False when the device has no EQ per ear.
    pub fn use_tuning(&mut self, id: &str, tuning: u32, low: f64, high: f64) -> bool {
        let (Some(l), Some(r)) = (self.ear_eq(id, true), self.ear_eq(id, false)) else { return false };
        if tuning != 0 && self.tunings(id).get(tuning).is_none() {
            return false;
        }
        let before = self.tuning_gains(id);
        let was_on = self.read(id, TUNING_KEYS[0]).unwrap_or(0.0);
        if tuning == 0 && was_on == 0.0 {
            // None before and none now: the EQ is the person's own.
            return self.write(id, TUNING_KEYS[1], low).is_ok() && self.write(id, TUNING_KEYS[2], high).is_ok();
        }
        if tuning as f64 != was_on && self.eq_preset(id, For::Headphones).is_none() {
            self.remember_eq(id, For::Headphones);
        }
        // The person's own EQ, without the tuning that was on.
        let layout = headphone_curve([0.0; crate::schema::EQ_BANDS]);
        let same = |e: &[(bool, Band)]| e.iter().zip(&layout).all(|((on, b), w)| *on && b.shape == w.shape && (b.freq - w.freq).abs() < 1.0 && (b.q - w.q).abs() < 0.02);
        let ears = [&l, &r];
        let in_layout = ears.iter().all(|e| same(e));
        let base = [0, 1].map(|e: usize| {
            let mut g = [0.0; crate::schema::EQ_BANDS];
            for (b, slot) in g.iter_mut().enumerate() {
                *slot = if in_layout {
                    ears[e][b].1.gain - before[e][b]
                } else {
                    // Bands set up another way: the nearest curve in the
                    // tuning's own layout.
                    (ear_tuning::eq_db(ears[e], HEADPHONE_BANDS[b]) * 10.0).round() / 10.0 - before[e][b]
                };
            }
            g
        });
        let mut values = vec![(TUNING_KEYS[0].to_string(), tuning as f64), (TUNING_KEYS[1].to_string(), low), (TUNING_KEYS[2].to_string(), high)];
        for (k, v) in &values {
            if self.write(id, k, *v).is_err() {
                return false;
            }
        }
        values.clear();
        let after = self.tuning_gains(id);
        for (e, left) in [true, false].into_iter().enumerate() {
            for (b, w) in layout.iter().enumerate() {
                let gain = ((base[e][b] + after[e][b]).clamp(-12.0, 12.0) * 10.0).round() / 10.0;
                for (what, v) in [("on", 1.0), ("type", w.shape), ("freq", w.freq), ("q", w.q), ("gain", gain)] {
                    values.push((hearing::ear_key(left, b + 1, what), v));
                }
            }
        }
        // Ears tuned apart need an EQ each. With no tuning and the same EQ
        // in both, one for both again.
        let apart = base[0].iter().zip(&base[1]).any(|(l, r)| (l - r).abs() > 0.05);
        values.push((hearing::LINKED.to_string(), if tuning == 0 && !apart { 1.0 } else { 0.0 }));
        self.by_hand(id);
        self.put_eq(id, values, "Tuned to your ears")
    }

    /// One EQ for both ears, or one each. Turning it on copies the left ear
    /// to the right, so what's shown is what both ears get; a listening test
    /// gives each ear its own, so that means going without it.
    pub fn link_ears(&mut self, id: &str, on: bool) -> bool {
        if on && self.read(id, TUNING_KEYS[0]).is_ok_and(|v| v != 0.0) {
            let get = |k| self.read(id, k).unwrap_or(50.0);
            let (low, high) = (get(TUNING_KEYS[1]), get(TUNING_KEYS[2]));
            if !self.use_tuning(id, 0, low, high) {
                return false;
            }
        }
        let mut values = vec![(hearing::LINKED.to_string(), f64::from(on))];
        if on {
            for band in 1..=crate::schema::EQ_BANDS {
                for what in ["on", "type", "freq", "gain", "q"] {
                    let Some(v) = self.aim(id, &hearing::ear_key(true, band, what)) else { return false };
                    values.push((hearing::ear_key(true, band, what), v));
                    values.push((hearing::ear_key(false, band, what), v));
                }
            }
        }
        self.by_hand(id);
        self.put_eq(id, values, "Same EQ for both ears")
    }

    /// Delete a listening test. A device using it goes back to the EQ
    /// without it first. Nothing changes when the deletion can't be saved.
    pub fn delete_tuning(&mut self, id: &str, tuning: u32) -> Result<(), &'static str> {
        self.tunings(id).delete_saved(tuning)?;
        let pretend = self.is_pretend(id);
        let using: Vec<String> = self
            .devices()
            .into_iter()
            .filter(|d| d.pretend == pretend && self.read(&d.id, TUNING_KEYS[0]).is_ok_and(|v| v == tuning as f64))
            .map(|d| d.id)
            .collect();
        for dev in using {
            let get = |k| self.read(&dev, k).unwrap_or(50.0);
            let (low, high) = (get(TUNING_KEYS[1]), get(TUNING_KEYS[2]));
            self.use_tuning(&dev, 0, low, high);
        }
        // Undo must not bring the deleted test's boosts back.
        self.eq_before.retain(|_, own| !own.iter().any(|(k, v)| k == TUNING_KEYS[0] && *v == tuning as f64));
        self.tunings_mut(id).forget(tuning);
        Ok(())
    }

    /// Start raising one setting, and take the first step.
    fn start_rise(&mut self, id: &str, key: &str, to: f64) {
        self.stop_rise(id, key);
        self.ramp.push(Rise { id: id.into(), key: key.into(), to, wrote: None });
        self.step_one(id, key);
        // While it waits, the profile still wants where it's heading.
        if self.ramp.iter().any(|r| r.id == id && r.key == key)
            && let Some(dev) = self.backend_for(id).ok().and_then(|b| b.device(id))
        {
            let place = self.place(&dev);
            self.store_for(dev.pretend).record(place, key, to);
        }
    }

    fn stop_rise(&mut self, id: &str, key: &str) {
        self.ramp.retain(|r| !(r.id == id && r.key == key));
    }

    /// Put a profile on every device it's for: pretend devices for demo
    /// profiles, real ones otherwise. Devices the profile has nothing for
    /// keep their settings, and those go into the profile.
    fn apply(&mut self, profile: &Profile, pretend: bool) {
        // One that can't be reached over USB still takes the profile's mute
        // (it's PipeWire's): it never goes live when it's back.
        let unreachable: Vec<DeviceInfo> = self.devices().into_iter().filter(|d| d.pretend == pretend && d.problem.is_some() && d.kind.has_audio()).collect();
        for dev in unreachable {
            if let Some(place) = self.known_place(&dev)
                && let Some((_, m)) = profile.values(place).into_iter().find(|(k, _)| k == MUTE)
            {
                self.scan.kept.insert((dev.id.clone(), MUTE.to_string()), m);
            }
        }
        let devs: Vec<DeviceInfo> =
            self.devices().into_iter().filter(|d| d.pretend == pretend && d.writable && d.problem.is_none()).collect();
        for dev in devs {
            // The person's values were kept for the profile before.
            self.not_back.retain(|(d, ..)| *d != dev.id);
            let place = self.place(&dev);
            if profile.has_kind(place) {
                self.apply_to(&dev, profile);
            } else {
                // The profile before may have left a rise or a phantom power
                // question for this device; they belong to that profile.
                self.ramp.retain(|r| r.id != dev.id);
                self.phantom_ask.retain(|(id, _)| *id != dev.id);
                self.snapshot(&dev);
            }
        }
    }

    /// Copy a device's current settings into the active profile.
    ///
    /// Two settings are left out while the profile is still on its way to
    /// them: phantom power while the window is asking about it (the device
    /// is off but the profile wants it on), and headphone volume and EQ gains
    /// while they are still rising. Otherwise the half-way state would replace what the
    /// profile asked for.
    fn snapshot(&mut self, dev: &DeviceInfo) {
        if self.closing {
            return;
        }
        let Ok(keys) = self.backend_for(&dev.id).and_then(|b| b.keys(&dev.id)) else { return };
        let asking = self.phantom_ask.iter().any(|(id, _)| *id == dev.id);
        let rising: Vec<&str> = self.ramp.iter().filter(|r| r.id == dev.id).map(|r| r.key.as_str()).collect();
        // A setting the device didn't take back after a wake that it now
        // holds as the person had it needs no more looking after.
        let reads = |k: &str| self.read(&dev.id, k).ok();
        let held: Vec<String> = self.not_back.iter().filter(|(d, k, v)| *d == dev.id && reads(k).is_some_and(|now| (now - v).abs() <= 1e-9)).map(|(_, k, _)| k.clone()).collect();
        self.not_back.retain(|(d, k, _)| !(*d == dev.id && held.contains(k)));
        let not_back: Vec<&str> = self.not_back.iter().filter(|(d, ..)| *d == dev.id).map(|(_, k, _)| k.as_str()).collect();
        let values: Vec<(&str, f64)> = keys
            .into_iter()
            .filter(|k| keepable(dev.kind, k) && *k != MUTE)
            .filter(|k| !(asking && *k == "studio.phantom") && !rising.contains(k) && !self.is_lent(&dev.id, k) && !not_back.contains(k))
            .filter_map(|k| self.read(&dev.id, k).ok().map(|v| (k, v)))
            // A ring that's dark while Lantern turns rings off at closing
            // may be dark from that, not the person's choice (as in
            // `keep_own`).
            .filter(|(k, v)| !(self.lights_out && *k == LIGHT && *v == 0.0))
            .collect();
        let place = self.place(dev);
        let store = self.store_for(dev.pretend);
        for (k, v) in values {
            store.record(place, k, v);
        }
        // The mute is the whole profile's: a device new to it is muted along
        // with the rest. Nobody asked for anything here, so it's never
        // unmuted: a muted one makes the profile say muted instead.
        let kept = store.active().muted() == Some(true);
        if let Ok(v) = self.read(&dev.id, MUTE) {
            let on = kept || v > 0.5;
            if on && v <= 0.5 {
                let _ = self.put_one(&dev.id, MUTE, 1.0);
            }
            self.store_for(dev.pretend).record(place, MUTE, f64::from(u8::from(on)));
        }
    }

    /// One step of a headphone volume rise. True while there's more to do;
    /// the window calls this on a short timer while `ramping()`.
    /// Every device that is rising takes one step.
    pub fn step_ramp(&mut self) -> bool {
        let rises: Vec<(String, String)> = self.ramp.iter().map(|r| (r.id.clone(), r.key.clone())).collect();
        let eq: Vec<String> = self.ramp.iter().filter(|r| hearing::is_headphone_gain(&r.key)).map(|r| r.id.clone()).collect();
        for (id, key) in rises {
            self.step_one(&id, &key);
        }
        for id in eq {
            if !self.eq_rising(&id) {
                let tried = self.gap_rising.contains(&id);
                self.gap_rising.retain(|d| *d != id);
                if !tried {
                    self.close_ear_gaps(&id);
                }
            }
        }
        self.all_back();
        self.ramping()
    }

    /// One step for one setting; it leaves the list once it gets there or a
    /// step fails. Each step waits until the device has confirmed the one
    /// before, so steps never pile up (while the device is busy, say) and
    /// arrive as one jump.
    fn step_one(&mut self, id: &str, key: &str) {
        let Some(i) = self.ramp.iter().position(|r| r.id == id && r.key == key) else { return };
        if self.scan.waiting(id, key) {
            return;
        }
        // One kind at a time, so together they're no more than a step: EQ
        // gains, then the volume, then what else plays in the headphones.
        let volume_rising = self.ramp.iter().any(|r| r.id == id && r.key == LEVEL);
        if RISES.contains(&key) && (self.eq_rising(id) || (key != LEVEL && volume_rising)) {
            return;
        }
        let Rise { to, wrote, .. } = self.ramp[i].clone();
        // What the device kept instead, when a step wasn't taken.
        let mut stuck = None;
        let done = match self.read(id, key) {
            // The device didn't take the last step (it put the old level
            // back): stop, rather than ask again every step for ever. A
            // device's own rounding doesn't count.
            Ok(cur) if wrote.is_some_and(|w| cur < w - 0.3) => {
                stuck = Some(cur);
                true
            }
            Ok(cur) if cur >= to || wrote.is_some_and(|w| w >= to) => true,
            Ok(cur) => {
                let next = (cur + RAMP_STEP_DB).min(to);
                match self.put_one(id, key, next) {
                    Ok(shown) => {
                        self.ramp[i].wrote = Some(shown);
                        // The last step counts once the device has taken it.
                        next >= to && !self.scan.waiting(id, key)
                    }
                    Err(_) => {
                        stuck = Some(cur);
                        true
                    }
                }
            }
            Err(_) => true,
        };
        if done {
            self.stop_rise(id, key);
            // The profile keeps what the device really holds, so the refused
            // level isn't tried again at the next plug-in. (Not for a step
            // that never reached the device: that level is still wanted.)
            if let Some(cur) = stuck
                && !self.not_back.iter().any(|(d, k, _)| d == id && k == key)
                && !self.is_lent(id, key)
                && let Some(dev) = self.backend_for(id).ok().and_then(|b| b.device(id))
            {
                // (Its own place: with two of a kind, never the first one's.)
                let place = self.place(&dev);
                self.store_for(dev.pretend).record(place, key, cur);
            }
        } else if let Some(dev) = self.backend_for(id).ok().and_then(|b| b.device(id)) {
            // The step's own change put the half-way level in the profile;
            // the profile still wants the level it's heading for.
            let place = self.place(&dev);
            self.store_for(dev.pretend).record(place, key, to);
        }
    }

    pub fn ramping(&self) -> bool {
        !self.ramp.is_empty()
    }

    /// Stop one setting of one device from rising. Others keep rising.
    #[cfg(test)]
    pub fn stop_ramp(&mut self, id: &str, key: &str) {
        self.stop_rise(id, key);
    }

    /// The computer slept and woke up. Every Mic and Studio showing its
    /// settings is looked over when it's next read (the window reads them
    /// all again at once), if that's within [`WAKE_LOOK`]: whatever differs
    /// from the profile gets the profile's value back, with the same care as
    /// at a plug-in, since the device forgot it (it may come back with its
    /// factory values, which aren't always the spec's defaults). Only the
    /// headphone knob ([`ON_DEVICE`]) can have been changed on the device
    /// after it woke: one that doesn't read as its default, and isn't
    /// louder than the profile's, is kept and goes into the profile. A device plugged in again across the sleep gets the
    /// whole profile, as at any plug-in. Pretend devices never forget.
    pub fn woke(&mut self) {
        let shown: Vec<String> = self.scan.devices().into_iter().filter(|d| d.kind.has_audio() && d.writable && d.problem.is_none()).map(|d| d.id).collect();
        let now = Instant::now();
        for id in shown {
            self.after_wake.retain(|(d, _)| *d != id);
            self.after_wake.push((id, now));
        }
    }

    /// A device check is starting (see [`Self::check_ended`]).
    pub fn check_started(&mut self) {
        self.check = Some((Instant::now(), None));
    }

    /// A device check just ended. A wake that came while it ran waited for
    /// it (the USB thread reads the devices only after the check), so its
    /// [`WAKE_LOOK`] starts now: however long the check took, the read
    /// that follows is still the one after waking. A wake from before the
    /// check was read before it began: that one keeps its own time, and is
    /// dropped once it's older than [`WAKE_LOOK`], so an old wake whose
    /// read never came with settings can't count again after a check.
    pub fn check_ended(&mut self) {
        let now = Instant::now();
        let from = self.check.filter(|(_, until)| until.is_none()).map(|(from, _)| from);
        if let Some(c) = self.check.as_mut() {
            c.1 = Some(now);
        }
        for list in [&mut self.after_wake, &mut self.slept_gone] {
            list.retain(|(_, at)| from.is_some_and(|f| *at >= f) || at.elapsed() < WAKE_LOOK);
            for w in list.iter_mut().filter(|(_, at)| from.is_some_and(|f| *at >= f)) {
                w.1 = now;
            }
        }
    }

    /// True while some device is still to be looked over after a wake.
    #[cfg(test)]
    pub fn waking(&self) -> bool {
        !self.after_wake.is_empty()
    }

    /// The settings a device forgot while the computer slept: whatever
    /// reads differently from the profile, except the headphone knob turned
    /// on the device since (one that doesn't read as its default). A
    /// headphone level louder than the profile's isn't kept even then: it
    /// may be what the device came back with by itself, and going back down
    /// to the profile's is always safe.
    fn forgotten(&mut self, dev: &DeviceInfo, profile: &Profile) -> Vec<String> {
        let place = self.place(dev);
        profile
            .values(place)
            .into_iter()
            .filter(|(k, want)| {
                let Some(spec) = spec_for(dev.kind, k) else { return false };
                let Ok(now) = self.read(&dev.id, k) else { return false };
                let knob = ON_DEVICE.contains(&k.as_str()) && (now - spec.default).abs() > 1e-9 && now <= *want;
                !APP_KEPT.contains(&k.as_str()) && !self.is_lent(&dev.id, k) && (want - now).abs() > 1e-9 && !knob
            })
            .map(|(k, _)| k)
            .collect()
    }

    /// A check of this device ended without everything being back as it was
    /// (see [`ScanBackend::distrust`]).
    pub fn distrust(&mut self, id: &str) {
        self.ramp.retain(|r| r.id != id);
        self.scan.distrust(id);
        if !self.unsure.iter().any(|d| d == id) {
            self.unsure.push(id.to_string());
        }
    }

    /// The profile waiting to turn phantom power on, if any.
    /// Hidden once phantom power already reads on (for example the person
    /// turned it on by hand), so "Leave it off" can't turn it off again.
    pub fn phantom_question(&self) -> Option<&str> {
        self.phantom_ask.iter().find(|(id, _)| self.phantom_reads_off(id)).map(|(_, p)| p.as_str())
    }

    fn phantom_reads_off(&self, id: &str) -> bool {
        self.read(id, "studio.phantom").is_ok_and(|v| v < 0.5)
    }

    /// The person's answer, for every device that is waiting: turn phantom
    /// power on, or leave it off (and the profile then keeps it off).
    /// Devices whose phantom power already reads on are left as they are.
    /// Every device is tried; the first failure is returned.
    pub fn answer_phantom(&mut self, on: bool) -> Result<(), DeviceError> {
        let asks = std::mem::take(&mut self.phantom_ask);
        let mut result = Ok(());
        for (id, _) in asks {
            if !self.phantom_reads_off(&id) {
                continue;
            }
            let written = self.write(&id, "studio.phantom", if on { 1.0 } else { 0.0 });
            if result.is_ok() {
                result = written.map(|_| ());
            }
        }
        result
    }

    /// Pick a profile and put it on the devices.
    pub fn switch_profile(&mut self, name: &str) -> Result<(), &'static str> {
        // The listening test has the headphones set up for its beeps: a
        // profile going on now would spoil it (and be spoiled by it).
        if !self.lent.is_empty() {
            // The one that's on already: nothing to do, and putting it on
            // again would undo the test's setup.
            return if self.shown_profiles().active_name() == name { Ok(()) } else { Err(IN_TEST) };
        }
        let demo = self.demo_profiles.is_some();
        let muted = self.shown_profiles().active().muted() == Some(true);
        let p = self.shown_profiles_mut().switch(name)?.clone();
        self.apply(&p, demo);
        // (Said, so nobody talks into a mic they think is muted.)
        if muted && p.muted() == Some(false) && self.devices().iter().any(|d| d.pretend == demo && d.kind.has_mic()) {
            self.scan.notice = Some(MIC_ON.into());
        }
        Ok(())
    }

    /// Keep the active profile as it is now, to go back to later.
    pub fn take_snapshot(&mut self, name: &str) -> Result<String, &'static str> {
        self.shown_profiles_mut().take_snapshot(name, now())
    }

    /// Go back to a snapshot of the active profile, on the devices too.
    pub fn go_back(&mut self, name: &str) -> Result<(), &'static str> {
        if !self.lent.is_empty() {
            return Err(IN_TEST);
        }
        let demo = self.demo_profiles.is_some();
        let p = self.shown_profiles_mut().go_back(name, now())?.clone();
        self.apply(&p, demo);
        Ok(())
    }

    pub fn delete_snapshot(&mut self, name: &str) -> Result<(), &'static str> {
        self.shown_profiles_mut().delete_snapshot(name)
    }

    /// A new profile, as a copy of the active one, made active.
    pub fn create_profile(&mut self, name: &str) -> Result<String, &'static str> {
        self.shown_profiles_mut().create(name)
    }

    pub fn rename_profile(&mut self, old: &str, new: &str) -> Result<String, &'static str> {
        let new = self.shown_profiles_mut().rename(old, new)?;
        self.kept_follow(old, Some(&new));
        Ok(new)
    }

    /// Delete a profile. If it was the active one, the next is put on the
    /// devices; a mic that's muted stays muted.
    pub fn delete_profile(&mut self, name: &str) -> Result<(), &'static str> {
        if !self.lent.is_empty() && self.shown_profiles().active_name() == name {
            return Err(IN_TEST);
        }
        let demo = self.demo_profiles.is_some();
        let muted = self.shown_profiles().active().muted() == Some(true);
        let next = self.shown_profiles_mut().delete(name)?.is_some();
        self.kept_follow(name, None);
        if next {
            if muted {
                self.shown_profiles_mut().record_mute_everywhere(1.0);
            }
            let p = self.shown_profiles().active().clone();
            self.apply(&p, demo);
        }
        Ok(())
    }

    /// The profiles shown are the person's own, not demo mode's pretend
    /// ones.
    pub fn own_profiles_shown(&self) -> bool {
        self.demo_profiles.is_none()
    }

    /// One of the profiles shown was renamed (to `new`) or deleted (None):
    /// the notes about kept settings still to show follow it, and one about
    /// a deleted profile is dropped. Pretend profiles change none: no note
    /// is about them.
    fn kept_follow(&mut self, old: &str, new: Option<&str>) {
        if !self.own_profiles_shown() {
            return;
        }
        match new {
            None => self.kept.retain(|k| k.profile != old),
            Some(new) => {
                for k in self.kept.iter_mut() {
                    for name in [&mut k.profile, &mut k.active] {
                        if name == old {
                            *name = new.to_string();
                        }
                    }
                }
            }
        }
    }

    /// Back up the person's own profiles to one file.
    pub fn backup_profiles(&self, to: &std::path::Path) -> Result<usize, &'static str> {
        self.profiles.backup(to)
    }

    /// Add the profiles from a backup file to the person's own.
    pub fn restore_profiles(&mut self, from: &std::path::Path) -> Result<crate::profiles::Restored, &'static str> {
        self.profiles.restore(from)
    }

    /// Put every setting in one group (for example "compressor") back to its
    /// default on a device. Returns how many settings changed.
    ///
    /// The mute is left as it is, so a reset never opens a muted mic. A
    /// headphone volume that the default makes louder rises a few dB at a
    /// time, as it does for a profile; one the default makes quieter changes
    /// at once and stops any rise.
    pub fn reset_group(&mut self, id: &str, group: &str) -> Result<usize, DeviceError> {
        let backend = self.backend_for(id)?;
        let kind = backend.device(id).map(|d| d.kind).ok_or_else(|| DeviceError::UnknownDevice(id.into()))?;
        let keys = backend.keys(id)?;
        let dev = backend.device(id).ok_or_else(|| DeviceError::UnknownDevice(id.into()))?;
        let values: Vec<(String, f64)> = specs_for(kind)
            .iter()
            .filter(|s| s.group == group && keys.contains(&s.key))
            // Driverless and no-driver mode change how the device shows up
            // over USB; only their own question changes them.
            .filter(|s| s.key != "mic.mute" && !crate::beacn_model::USB_MODES.contains(&s.key))
            // Which view the person looks at isn't sound: a reset must work
            // on that one, not swap it for the other, untouched one.
            .filter(|s| !VIEWS.contains(&s.key))
            .filter(|s| self.aim(id, s.key).is_some_and(|v| v != s.default) || self.read(id, s.key).is_ok_and(|v| v != s.default))
            .map(|s| (s.key.to_string(), s.default))
            .collect();
        let changed = values.len();
        if changed > 0 {
            self.by_hand(id);
        }
        self.put_values(&dev, values, "Reset");
        Ok(changed)
    }

    /// Put a starting point for the voice (see `start_points`) on a device.
    /// What was there is remembered for [`Self::undo_start_point`]; a second
    /// press doesn't replace it. The profile is kept too, as its automatic
    /// snapshot, for after a restart. False when the device has none by that
    /// name.
    pub fn use_start_point(&mut self, id: &str, code: &str) -> bool {
        // Not during a listening test, which has the settings.
        if !self.lent.is_empty() {
            return false;
        }
        let Some(dev) = self.devices().into_iter().find(|d| d.id == id && d.writable) else { return false };
        let Some(p) = crate::start_points::find(dev.kind, code) else { return false };
        let values: Vec<(String, f64)> = p.values().filter(|(k, v)| self.read(id, k).is_ok_and(|cur| (cur - v).abs() > 1e-9)).map(|(k, v)| (k.to_string(), v)).collect();
        if values.is_empty() {
            return true; // on already
        }
        if !self.start_before.contains_key(id) {
            let own = p.values().filter_map(|(k, _)| Some((k.to_string(), self.aim(id, k)?))).collect();
            self.start_before.insert(id.to_string(), own);
            self.shown_profiles_mut().keep_before(now());
        }
        self.by_hand(id);
        self.put_values(&dev, values, "Starting point");
        true
    }

    /// True while [`Self::undo_start_point`] has something to go back to.
    pub fn can_undo_start_point(&self, id: &str) -> bool {
        self.start_before.contains_key(id)
    }

    /// Put the voice settings back as they were before the first starting
    /// point. Everything else stays as it is now.
    pub fn undo_start_point(&mut self, id: &str) -> bool {
        if !self.lent.is_empty() {
            return false;
        }
        let Some(dev) = self.devices().into_iter().find(|d| d.id == id && d.writable) else { return false };
        let Some(own) = self.start_before.remove(id) else { return false };
        self.by_hand(id);
        self.put_values(&dev, own, "Undo");
        true
    }

    /// The name of the profile holding what this kind of device came in
    /// with, or "".
    pub fn came_with(&self, id: &str) -> String {
        let kind = self.devices().into_iter().find(|d| d.id == id).map(|d| d.kind);
        kind.and_then(|k| self.shown_profiles().from_device(k)).map(|p| p.name.clone()).unwrap_or_default()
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
        let all = self.devices();
        let list: Vec<_> = all
            .iter()
            .cloned()
            .map(|d| {
                // With two of the same device each says which one it is, and
                // the second still does when it's plugged in alone.
                let nth = self.places.get(&d.id).map_or(1, |(_, n)| *n);
                let twin = nth > 1 || all.iter().any(|o| o.id != d.id && o.kind == d.kind && o.pretend == d.pretend && self.places.contains_key(&o.id));
                // Swapping needs number 1 here too, and known.
                let swap = nth > 1
                    && d.problem.is_none()
                    && all.iter().any(|o| o.kind == d.kind && o.pretend == d.pretend && o.problem.is_none() && !o.serial.is_empty() && self.places.get(&o.id).is_some_and(|(_, n)| *n == 1));
                let name = if d.pretend { self.demo_names.get(&d.serial) } else { self.names.get(&d.serial) };
                let title = if !name.is_empty() { name.to_string() } else if twin && self.places.contains_key(&d.id) { format!("{} {nth}", d.kind.label()) } else if d.id == OTHER_MIC && !self.other_label.is_empty() { self.other_label.clone() } else { d.kind.label().to_string() };
                let newer = if d.pretend { None } else { crate::firmware_news::newer_than(d.kind, &d.firmware) };
                serde_json::json!({
                    "newer": newer.unwrap_or_default(), "newerAsOf": crate::firmware_news::AS_OF,
                    "upToDate": !d.pretend && crate::firmware_news::up_to_date(d.kind, &d.firmware),
                    "id": d.id, "kind": d.kind.code(), "model": d.kind.label(), "name": name, "title": title, "swap": swap, "twin": twin,
                    "serial": d.serial, "firmware": d.firmware, "demo": d.pretend,
                    "writable": d.writable, "error": crate::lang::t(&d.problem.unwrap_or_default()),
                })
            })
            .collect();
        serde_json::Value::Array(list).to_string()
    }

    /// The Mix and Mix Creates that work now, with their settings by key,
    /// for `MixDeck`: [{id, kind, settings}].
    pub fn mixes_json(&self) -> String {
        let list: Vec<_> = self
            .devices()
            .into_iter()
            .filter(|d| matches!(d.kind, DeviceKind::Mix | DeviceKind::MixCreate) && d.problem.is_none())
            .map(|d| {
                let settings: serde_json::Map<String, Value> =
                    specs_for(d.kind).iter().filter_map(|s| Some((s.key.to_string(), self.read(&d.id, s.key).ok()?.into()))).collect();
                // Which connection this is: one opened again knows nothing
                // of what was sent before, and the change here says so.
                let link = crate::mix_link::out(&d.id).map_or((0, 0), |o| o.round());
                // (`again` changes when a Mix is to be sent everything again
                // after the computer slept, so the window passes it on.)
                serde_json::json!({ "id": d.id, "kind": d.kind.code(), "link": link.0, "again": link.1, "settings": settings })
            })
            .collect();
        Value::Array(list).to_string()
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

/// Seconds since 1970, for when a snapshot was made.
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Three pretend profiles for demo mode, different enough to see the change.
fn demo_profiles() -> ProfileStore {
    let names = ["Evening stream", "Quiet work", "Game night"];
    let mut s = ProfileStore::in_memory(&names);
    // The first starts as the pretend devices are (it's filled from them
    // when demo mode starts); the other two differ.
    let looks: [(f64, f64, f64, f64); 2] = [(8.0, 24.0, 0x4dffb5 as f64, 40.0), (16.0, 38.0, 0xff5fd2 as f64, 100.0)];
    for (name, (mic_gain, studio_gain, colour, bright)) in names[1..].iter().zip(looks) {
        let _ = s.switch(name);
        for kind in [DeviceKind::Mic, DeviceKind::Studio] {
            s.record(kind, "mic.gain", if kind == DeviceKind::Mic { mic_gain } else { studio_gain });
            s.record(kind, "light.color1", colour);
            s.record(kind, "compressor.on", if *name == "Quiet work" { 0.0 } else { 1.0 });
        }
        for kind in [DeviceKind::Mix, DeviceKind::MixCreate] {
            s.record(kind, "display.brightness", bright);
            // Only a Mix Create has lights; a Mix leaves this out.
            s.record(kind, "buttons.color", colour);
        }
    }
    let _ = s.switch(names[0]);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_api::contract;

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
        assert_eq!(s.read("usb:1-1", "mic.mute"), Ok(0.0), "kept by the app");
        assert_eq!(s.read("usb:1-1", "headphones.eq.bass.amount"), Err(DeviceError::Unsupported(NOT_ON_FIRMWARE.into())));
        assert!(matches!(s.read("usb:1-1", "studio.phantom"), Err(DeviceError::UnknownSetting(_))));
    }

    /// The device's own answer to a change, as the USB thread would give it.
    fn answer(o: &Outgoing) -> Sent {
        Sent { seq: o.seq, path: o.change.path.clone(), result: Ok(o.change.message), held: None }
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
        s.sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Ok(said), held: None }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(11.0));
        // An answer about some other setting is never stored under this one.
        s.write("usb:1-1", "mic.gain", 15.0).unwrap();
        let out = s.take_outbox();
        let other = crate::beacn_model::set_message(&st, "deesser.amount", 20.0).unwrap();
        s.sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Ok(other), held: None }]);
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
        s.sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Err("gone".into()), held: None }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(13.0));
        assert_eq!(s.take_notice(), None);
        s.sent("usb:1-1", vec![Sent { seq: out[1].seq, path: out[1].change.path.clone(), result: Err("It was unplugged.".into()), held: None }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(before), "the value the device last confirmed is back");
        let note = s.take_notice().unwrap();
        assert!(note.contains("Beacn Mic") && note.contains("what it's set to now") && note.contains("It was unplugged."), "{note}");
        assert_eq!(s.take_notice(), None, "said once");
        // One that says what it holds instead is believed.
        s.write("usb:1-1", "mic.gain", 14.0).unwrap();
        let out = s.take_outbox();
        let held = beacn_model::checked_change(&mic_settings(), "mic.gain", 9.0).unwrap().message;
        s.sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Err("no".into()), held: Some(held) }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(9.0));
        assert!(s.take_notice().is_some());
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
        assert_eq!(s.write("usb:1-1", "mic.mute", 1.0), Ok(1.0));
        assert_eq!(s.write("usb:1-2", "display.brightness", 40.0), Ok(40.0));
        assert_eq!(s.read("usb:1-1", "mic.mute"), Ok(1.0));
        assert_eq!(s.read("usb:1-2", "display.brightness"), Ok(40.0));
        assert!(s.take_outbox().is_empty(), "nothing goes to a device");
        s.remove("usb:1-2");
        s.upsert(real("1-2", DeviceKind::Mix), None);
        let b = crate::schema::spec_for(DeviceKind::Mix, "display.brightness").unwrap();
        assert_eq!(s.read("usb:1-2", "display.brightness"), Ok(b.default), "forgotten once unplugged");
    }

    #[test]
    fn a_fresh_read_keeps_changes_on_their_way() {
        // Look again's read was queued before the change, so it saw the old
        // gain; the change is still on its way and stays shown.
        let mut s = ScanBackend::default();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        let fresh = s.read("usb:1-1", "mic.gain").unwrap();
        s.write("usb:1-1", "mic.gain", 12.0).unwrap();
        let out = s.take_outbox();
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(s.in_flight(), 1);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(12.0), "the change on its way still shows");
        // The device's answer to it is honoured.
        s.sent("usb:1-1", vec![answer(&out[0])]);
        assert_eq!(s.in_flight(), 0);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(12.0));
        // A refused change after a fresh read puts back the freshly read value.
        let mut st = mic_settings();
        st.record(&crate::beacn_model::set_message(&st, "mic.gain", 7.0).unwrap());
        s.write("usb:1-1", "mic.gain", 20.0).unwrap();
        let out = s.take_outbox();
        s.upsert(real("1-1", DeviceKind::Mic), Some(st));
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(20.0));
        s.sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Err("no".into()), held: None }]);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(7.0), "the device's own value comes back");
        assert!(s.take_notice().is_some());
        // A replug (unplug first) still drops everything on its way.
        s.write("usb:1-1", "mic.gain", 3.0).unwrap();
        s.remove("usb:1-1");
        s.upsert(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(s.in_flight(), 0);
        assert_eq!(s.read("usb:1-1", "mic.gain"), Ok(fresh));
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
        // Only the mute, which is made in PipeWire.
        assert_eq!(s.keys("usb:1-1").unwrap(), ["mic.mute"]);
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

    /// Only picking a profile by hand may switch a muted mic on.
    #[test]
    fn going_back_or_deleting_a_profile_keeps_a_muted_mic_muted() {
        let mut h = studio_hub();
        h.write("usb:1-1", MUTE, 0.0).unwrap();
        h.take_snapshot("On").unwrap();
        h.write("usb:1-1", MUTE, 1.0).unwrap();
        h.go_back("On").unwrap();
        assert_eq!(h.read("usb:1-1", MUTE), Ok(1.0));
        assert_eq!(h.profiles.active().muted(), Some(true), "also at the next start");
        h.write("usb:1-1", MUTE, 0.0).unwrap();
        h.create_profile("New").unwrap();
        h.write("usb:1-1", MUTE, 1.0).unwrap();
        h.delete_profile("New").unwrap();
        assert_eq!(h.read("usb:1-1", MUTE), Ok(1.0));
        assert_eq!(h.profiles.active().muted(), Some(true));
    }

    #[test]
    fn reset_keeps_a_muted_mic_muted() {
        let mut h = studio_hub();
        h.write("usb:1-1", "mic.mute", 1.0).unwrap();
        let mic_group = specs_for(DeviceKind::Studio).iter().find(|s| s.key == "mic.mute").unwrap().group;
        h.reset_group("usb:1-1", mic_group).unwrap();
        assert_eq!(h.read("usb:1-1", "mic.mute"), Ok(1.0));
    }

    #[test]
    fn reset_raises_headphones_a_few_db_at_a_time() {
        let mut h = studio_hub();
        let spec = specs_for(DeviceKind::Studio).iter().find(|s| s.key == "headphones.level").unwrap();
        h.write("usb:1-1", "headphones.level", spec.default - 40.0).unwrap();
        settle(&mut h);
        h.reset_group("usb:1-1", spec.group).unwrap();
        let first = h.read("usb:1-1", "headphones.level").unwrap();
        assert!(first <= spec.default - 40.0 + RAMP_STEP_DB + 1e-9, "no jump: {first}");
        assert!(h.ramping());
        let mut steps = 0;
        while step(&mut h) {
            steps += 1;
            assert!(steps < 100);
        }
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(spec.default));
    }

    #[test]
    fn reset_that_lowers_headphones_is_at_once_and_stops_a_rise() {
        let mut h = studio_hub();
        let spec = specs_for(DeviceKind::Studio).iter().find(|s| s.key == "headphones.level").unwrap();
        // A profile starts a rise well past the default...
        h.write("usb:1-1", "headphones.level", spec.default + 15.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "headphones.level", spec.default - 1.0).unwrap();
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        assert!(h.ramping());
        let mid = h.read("usb:1-1", "headphones.level").unwrap();
        assert!(mid > spec.default);
        // ...and Reset brings it down at once and the rise ends.
        h.reset_group("usb:1-1", spec.group).unwrap();
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(spec.default));
        assert!(!h.ramping());
        assert!(!h.step_ramp());
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(spec.default));
    }

    #[test]
    fn a_studios_second_port_shows_only_for_that_studio() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Studio), None);
        h.usb_found(real("1-2", DeviceKind::Mic), None);
        let unknown: Value = serde_json::from_str(&h.second_port_json("usb:1-1")).unwrap();
        assert_eq!(unknown["known"], false);
        let p = SecondPort::from_links(Some(vec![beacn_lib::audio::LinkedApp {
            channel: beacn_lib::audio::LinkChannel::Link2,
            name: "Game".into(),
        }]));
        h.usb_second_port("usb:1-1", p.clone());
        h.usb_second_port("usb:1-2", p.clone()); // a Mic has none
        let j: Value = serde_json::from_str(&h.second_port_json("usb:1-1")).unwrap();
        assert_eq!((j["known"].clone(), j["connected"].clone(), j["apps"][0]["channelName"].clone()), (true.into(), true.into(), "Link 2".into()));
        let mic: Value = serde_json::from_str(&h.second_port_json("usb:1-2")).unwrap();
        assert_eq!(mic["known"], false);
        // Unplugged: forgotten, and a new Studio at the same place starts
        // with nothing known.
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-1", DeviceKind::Studio), None);
        let again: Value = serde_json::from_str(&h.second_port_json("usb:1-1")).unwrap();
        assert_eq!(again["known"], false);
        // A pretend Studio shows a pretend second computer, whose apps move.
        h.set_demo(true);
        let id = h.demo_mut().unwrap().plug(DeviceKind::Studio);
        let demo: Value = serde_json::from_str(&h.second_port_json(&id)).unwrap();
        assert_eq!(demo["connected"], true);
        assert_eq!(demo["apps"].as_array().unwrap().len(), 3);
        assert_eq!(h.move_port_app(&id, "Game", 4, true), Ok(None));
        let demo: Value = serde_json::from_str(&h.second_port_json(&id)).unwrap();
        assert_eq!(demo["apps"][0]["channelName"], "Link 4");
        assert!(h.move_port_app(&id, "Game", 5, true).is_err() && h.move_port_app(&id, "Nobody", 1, true).is_err());
        // A real Studio: the name to send is the one the second computer
        // sent; the move shows at once.
        h.usb_second_port("usb:1-1", p.clone());
        // Nothing that can tell the Studio: it isn't shown as moved.
        assert_eq!(h.move_port_app("usb:1-1", "Game", 3, false), Err(NOT_WATCHING));
        let j: Value = serde_json::from_str(&h.second_port_json("usb:1-1")).unwrap();
        assert_ne!(j["apps"][0]["channel"], 3);
        assert_eq!(h.move_port_app("usb:1-1", "Game", 3, true), Ok(Some("Game".to_string())));
        let j: Value = serde_json::from_str(&h.second_port_json("usb:1-1")).unwrap();
        assert_eq!(j["apps"][0]["channel"], 3);
        assert!(h.move_port_app("usb:1-2", "Game", 1, true).is_err(), "a Mic has no second port");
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

    // ---- Profiles ----

    #[test]
    fn a_new_device_fills_an_empty_profile_with_its_own_settings() {
        let mut h = Hub::default();
        let mut st = mic_settings();
        st.record(&crate::beacn_model::set_message(&st, "mic.gain", 17.0).unwrap());
        h.usb_found(real("1-1", DeviceKind::Mic), Some(st));
        let p = h.shown_profiles().active();
        assert!(p.values(DeviceKind::Mic).contains(&("mic.gain".into(), 17.0)));
        assert!(p.values(DeviceKind::Mic).iter().any(|(k, _)| k == "mic.mute"), "mute is kept too");
        assert!(h.take_outbox().is_empty(), "nothing was sent");
    }

    #[test]
    fn a_replugged_device_gets_the_profile_back() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 14.0).unwrap();
        h.write("usb:1-1", "eq.mode", 1.0).unwrap();
        let _ = h.take_outbox();
        h.usb_gone("usb:1-1");
        // Plugged back in after something else reset it to the defaults.
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(h.read("usb:1-2", "mic.gain"), Ok(14.0));
        let out = h.take_outbox();
        let keys: Vec<&str> = out.iter().map(|o| o.change.key.as_str()).collect();
        assert_eq!(keys.first(), Some(&"eq.mode"), "the view is put back first: {keys:?}");
        assert!(keys.contains(&"mic.gain"));
        assert_eq!(keys.len(), 2, "only what differs is sent");
    }

    fn mic_with(changes: &[(&str, f64)]) -> DeviceSettings {
        let mut st = mic_settings();
        for (k, v) in changes {
            st.record(&crate::beacn_model::set_message(&st, k, *v).unwrap());
        }
        st
    }

    #[test]
    fn a_device_holding_settings_of_its_own_keeps_them_as_a_profile() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        assert_eq!(h.take_kept(), None, "the first time, its settings fill the profile");
        h.usb_gone("usb:1-1");
        // Used on another computer in the meantime.
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 17.0), ("light.color1", 0x123456 as f64)])));
        let kept = h.take_kept().expect("said once");
        assert_eq!(kept, Kept { profile: "On device: Mic".into(), kind: DeviceKind::Mic, active: "My settings".into(), full: false });
        assert_eq!(h.take_kept(), None, "only once");
        let store = h.shown_profiles();
        assert_eq!(store.active_name(), "My settings", "the active profile stays active");
        let own = store.from_device(DeviceKind::Mic).unwrap().values(DeviceKind::Mic);
        assert!(own.contains(&("mic.gain".into(), 17.0)) && own.contains(&("light.color1".into(), 0x123456 as f64)), "{own:?}");
        assert!(!own.iter().any(|(k, _)| k == "mic.mute"), "the mute isn't kept there");
        // ...and the active profile still goes on the device, as before.
        assert_eq!(h.read("usb:1-2", "mic.gain"), Ok(14.0));
        assert!(h.take_outbox().iter().any(|o| o.change.key == "mic.gain"));
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("mic.gain".into(), 14.0)), "the active profile is unchanged");

        // Next time: the same one profile, replaced.
        h.usb_gone("usb:1-2");
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 5.0)])));
        assert!(h.take_kept().is_some());
        let store = h.shown_profiles();
        assert_eq!(store.names(), vec!["My settings".to_string(), "On device: Mic".to_string()]);
        let own = store.from_device(DeviceKind::Mic).unwrap().values(DeviceKind::Mic);
        assert!(own.contains(&("mic.gain".into(), 5.0)) && own.contains(&("light.color1".into(), 0x3fe0ff as f64)), "replaced, not added to: {own:?}");
    }

    #[test]
    fn a_note_still_to_show_follows_its_profile_when_renamed_or_deleted() {
        let kept_once = |h: &mut Hub| {
            h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
            h.usb_gone("usb:1-1");
            h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 17.0)])));
        };
        // Renamed before its note showed: the note names the new one.
        let mut h = Hub::default();
        kept_once(&mut h);
        h.rename_profile("On device: Mic", "Friend's mic").unwrap();
        h.rename_profile("My settings", "Mine").unwrap();
        assert_eq!(h.take_kept(), Some(Kept { profile: "Friend's mic".into(), kind: DeviceKind::Mic, active: "Mine".into(), full: false }));
        // Deleted before its note showed: no note about a profile that's gone.
        let mut h = Hub::default();
        kept_once(&mut h);
        h.delete_profile("On device: Mic").unwrap();
        assert_eq!(h.take_kept(), None);
        // Deleting another profile leaves the note.
        let mut h = Hub::default();
        kept_once(&mut h);
        h.create_profile("Spare").unwrap();
        h.delete_profile("Spare").unwrap();
        assert!(h.take_kept().is_some());
    }

    #[test]
    fn a_kept_profile_not_in_use_is_deleted_without_going_on_the_device() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 17.0)])));
        assert!(h.take_kept().is_some());
        take_all(&mut h, "usb:1-2");
        // (The profile menu's "Delete another profile".)
        h.delete_profile("On device: Mic").unwrap();
        assert!(h.take_outbox().is_empty(), "nothing goes on the Mic");
        assert_eq!(h.shown_profiles().active_name(), "My settings");
        assert_eq!(h.shown_profiles().names(), vec!["My settings".to_string()]);
        assert_eq!(h.read("usb:1-2", "mic.gain"), Ok(14.0));
    }

    #[test]
    fn nothing_is_kept_when_the_device_already_matches_or_only_its_mute_differs() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        assert_eq!(h.take_kept(), None);
        // The profile says muted; a device coming in unmuted isn't holding a
        // setting of its own.
        h.write("usb:1-2", "mic.mute", 1.0).unwrap();
        h.usb_gone("usb:1-2");
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        assert_eq!(h.take_kept(), None, "a mute isn't a setting of its own");
        assert_eq!(h.shown_profiles().names().len(), 1);
    }

    #[test]
    fn a_device_that_only_holds_defaults_or_a_check_s_leftovers_keeps_nothing() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0), ("compressor.ratio", 5.0)])));
        h.usb_gone("usb:1-1");
        // Someone else's Mic, kept.
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 9.0)])));
        assert!(h.take_kept().is_some());
        let before = h_kept(&h_store(&h));
        // A Mic straight from the box (every setting at its default).
        h.usb_gone("usb:1-2");
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(h.take_kept(), None, "nothing of its own to keep");
        // A device check that didn't end clean: read again, it holds the
        // check's leftovers.
        take_all(&mut h, "usb:1-3");
        h.distrust("usb:1-3");
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 3.0), ("eq.band2.gain", 6.0)])));
        assert_eq!(h.take_kept(), None, "a check's leftovers aren't the device's own");
        assert_eq!(h.read("usb:1-3", "mic.gain"), Ok(14.0), "the profile goes back on");
        // USB reset while the computer slept: it went and came back.
        take_all(&mut h, "usb:1-3");
        h.woke();
        h.usb_gone("usb:1-3");
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 4.0), ("light.mode", 1.0)])));
        assert_eq!(h.take_kept(), None, "what it holds after a sleep isn't its own");
        assert_eq!(h.read("usb:1-3", "mic.gain"), Ok(14.0));
        // A read that failed right after waking, then a good one.
        take_all(&mut h, "usb:1-3");
        h.woke();
        let mut busy = real("1-3", DeviceKind::Mic);
        busy.problem = Some("busy".into());
        h.usb_found(busy, None);
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 4.0)])));
        assert_eq!(h.take_kept(), None);
        assert_eq!(h_kept(&h_store(&h)), before, "the earlier kept profile is untouched");
    }

    fn h_store(h: &Hub) -> ProfileStore {
        h.shown_profiles().clone()
    }
    fn h_kept(s: &ProfileStore) -> Vec<(String, f64)> {
        s.from_device(DeviceKind::Mic).map(|p| p.values(DeviceKind::Mic)).unwrap_or_default()
    }

    #[test]
    fn the_headphone_knob_alone_isnt_a_setting_of_its_own() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0), ("headphones.level", -35.0)])));
        assert_eq!(h.take_kept(), None);
        while h.ramping() {
            h.step_ramp();
            take_all(&mut h, "usb:1-2");
        }
        // With something else, the knob's level is kept along with it.
        h.usb_gone("usb:1-2");
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 8.0), ("headphones.level", -35.0)])));
        assert!(h.take_kept().is_some());
        let own = h_kept(&h_store(&h));
        assert!(own.contains(&("headphones.level".into(), -35.0)) && own.contains(&("mic.gain".into(), 8.0)), "{own:?}");
    }

    #[test]
    fn a_kept_profile_the_person_uses_is_theirs_and_never_replaced() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 17.0)])));
        assert!(h.take_kept().is_some());
        // Picked and changed by hand.
        h.switch_profile("On device: Mic").unwrap();
        h.write("usb:1-2", "mic.gain", 10.0).unwrap();
        h.switch_profile("My settings").unwrap();
        take_all(&mut h, "usb:1-2");
        h.usb_gone("usb:1-2");
        // Another Mic with settings of its own: kept in a new one.
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 5.0)])));
        assert_eq!(h.take_kept().map(|k| k.profile), Some("On device: Mic (2)".into()));
        h.switch_profile("On device: Mic").unwrap();
        assert_eq!(h.read("usb:1-3", "mic.gain"), Ok(10.0), "the person's edit stays");
        h.switch_profile("My settings").unwrap();
        // Active without being picked (the active one was deleted), and
        // changed by hand: theirs too.
        h.delete_profile("On device: Mic").unwrap();
        h.delete_profile("My settings").unwrap();
        assert_eq!(h.shown_profiles().active_name(), "On device: Mic (2)");
        take_all(&mut h, "usb:1-3");
        assert!(h.shown_profiles().from_device(DeviceKind::Mic).is_some());
        // (The window's own controls go through write_by_hand.)
        h.write_by_hand("usb:1-3", "mic.gain", 7.0).unwrap();
        assert!(h.shown_profiles().from_device(DeviceKind::Mic).is_none(), "changed by hand, it's the person's own");
    }

    #[test]
    fn every_change_the_person_makes_in_the_window_makes_a_kept_profile_theirs() {
        // A kept "On device" profile becomes the active one without being
        // picked (the active one was deleted), then the person changes it.
        let kept_and_active = || {
            let mut h = Hub::default();
            h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
            h.usb_gone("usb:1-1");
            h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 17.0), ("eq.band2.gain", 3.0)])));
            assert!(h.take_kept().is_some());
            h.delete_profile("My settings").unwrap();
            assert_eq!(h.shown_profiles().active_name(), "On device: Mic");
            take_all(&mut h, "usb:1-2");
            assert!(h.shown_profiles().from_device(DeviceKind::Mic).is_some());
            h
        };
        let ways: [(&str, fn(&mut Hub)); 3] = [
            ("a control", |h| {
                h.write_by_hand("usb:1-2", "compressor.ratio", 5.0).unwrap();
            }),
            ("a ready-made EQ", |h| assert!(h.use_eq_preset("usb:1-2", For::Voice, For::Voice.presets()[0].name))),
            ("a reset", |h| assert!(h.reset_group("usb:1-2", "eq").unwrap() > 0)),
        ];
        for (what, change) in ways {
            let mut h = kept_and_active();
            change(&mut h);
            assert!(h.shown_profiles().from_device(DeviceKind::Mic).is_none(), "{what}: it's the person's own now");
        }
    }

    #[test]
    fn two_devices_coming_in_together_each_get_their_note() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.usb_found(real("1-5", DeviceKind::Studio), Some(forgot(DeviceKind::Studio, &[("mic.gain", 40.0)])));
        h.usb_gone("usb:1-1");
        h.usb_gone("usb:1-5");
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 9.0)])));
        h.usb_found(real("1-5", DeviceKind::Studio), Some(forgot(DeviceKind::Studio, &[("mic.gain", 50.0)])));
        let a = h.take_kept().map(|k| k.kind);
        let b = h.take_kept().map(|k| k.kind);
        assert_eq!((a, b), (Some(DeviceKind::Mic), Some(DeviceKind::Studio)));
        assert_eq!(h.take_kept(), None);
    }

    #[test]
    fn a_full_profile_list_says_a_device_s_own_settings_couldnt_be_kept() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        while h.shown_profiles().names().len() < crate::profiles::MAX_PROFILES {
            let n = h.shown_profiles().names().len();
            h.create_profile(&format!("P{n}")).unwrap();
        }
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 9.0)])));
        let k = h.take_kept().expect("said");
        assert!(k.full && k.kind == DeviceKind::Mic && k.profile.is_empty(), "{k:?}");
    }

    #[test]
    fn a_kept_profile_picked_by_the_person_keeps_the_next_device_s_own_settings_apart() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 17.0)])));
        h.switch_profile("On device: Mic").unwrap();
        h.usb_gone("usb:1-2");
        let _ = h.take_kept();
        // Picked, it's the person's own: another Mic's own settings go into
        // a new one, and the picked one goes on it like any other.
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 4.0)])));
        assert_eq!(h.take_kept().map(|k| (k.profile, k.active)), Some(("On device: Mic (2)".into(), "On device: Mic".into())));
        assert_eq!(h.read("usb:1-3", "mic.gain"), Ok(17.0));
        // Renamed, it's the person's own too.
        h.switch_profile("My settings").unwrap();
        h.rename_profile("On device: Mic (2)", "Old mic").unwrap();
        h.usb_gone("usb:1-3");
        h.usb_found(real("1-4", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 9.0)])));
        assert_eq!(h.take_kept().map(|k| k.profile), Some("On device: Mic (2)".into()));
        let old = h.shown_profiles().names();
        assert!(old.contains(&"Old mic".to_string()) && old.len() == 4, "{old:?}");
    }

    #[test]
    fn a_device_unplugged_while_its_volume_was_rising_isnt_holding_a_setting_of_its_own() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("headphones.level", -20.0)])));
        h.usb_gone("usb:1-1");
        // Quieter now: the profile raises it a step at a time, and it's
        // unplugged half-way.
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("headphones.level", -40.0)])));
        assert_eq!(h.take_kept(), None, "the headphone knob alone isn't a setting of its own");
        assert!(h.ramping());
        h.usb_gone("usb:1-2");
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("headphones.level", -37.0)])));
        assert_eq!(h.take_kept(), None, "the step on the way doesn't count");
        // With two Mics: another one unplugged afterwards (not rising)
        // leaves the first one's note alone.
        let mut h = Hub::default();
        h.usb_found(DeviceInfo { serial: "A".into(), ..real("1-1", DeviceKind::Mic) }, Some(mic_with(&[("headphones.level", -20.0)])));
        h.usb_found(DeviceInfo { serial: "B".into(), ..real("1-2", DeviceKind::Mic) }, Some(mic_settings()));
        settle(&mut h);
        h.usb_gone("usb:1-1");
        h.usb_found(DeviceInfo { serial: "A".into(), ..real("1-1", DeviceKind::Mic) }, Some(mic_with(&[("headphones.level", -40.0)])));
        assert!(h.ramping());
        h.usb_gone("usb:1-1");
        h.usb_gone("usb:1-2");
        h.usb_found(DeviceInfo { serial: "A".into(), ..real("1-1", DeviceKind::Mic) }, Some(mic_with(&[("headphones.level", -37.0)])));
        assert_eq!(h.take_kept(), None, "still a step on the way");
    }

    #[test]
    fn closing_turns_the_rings_off_only_when_chosen_and_keeps_the_profile() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.usb_found(real("1-2", DeviceKind::Studio), Some(crate::beacn_model::default_settings(DeviceKind::Studio, beacn_lib::version::VersionNumber(1, 3, 2, 40))));
        h.usb_found(DeviceInfo { problem: Some("busy".into()), ..real("1-3", DeviceKind::Mic) }, None);
        h.usb_found(real("1-4", DeviceKind::Mix), None);
        let _ = h.take_outbox();
        assert_eq!(h.lights_out(false), 0, "off unless chosen");
        assert!(h.take_outbox().is_empty());
        h.set_lights_out(true);
        assert_eq!(h.lights_out(true), 0, "never during a firmware job");
        assert!(h.take_outbox().is_empty());
        assert_eq!(h.lights_out(false), 2, "the Mic and the Studio that work");
        let out = h.take_outbox();
        assert!(out.iter().all(|o| o.change.key == LIGHT) && out.len() == 2, "{out:?}");
        for o in &out {
            h.usb_sent(&o.id, vec![answer(o)]);
        }
        for kind in [DeviceKind::Mic, DeviceKind::Studio] {
            assert!(h.shown_profiles().active().values(kind).contains(&(LIGHT.into(), 70.0)), "the profile keeps its brightness");
        }
    }

    #[test]
    fn a_ring_lantern_turned_off_at_closing_isnt_a_setting_of_its_own() {
        let mut h = Hub::default();
        h.set_lights_out(true);
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("light.brightness", 0.0)])));
        assert_eq!(h.take_kept(), None);
        assert_eq!(h.read("usb:1-2", "light.brightness"), Ok(70.0), "the profile puts the lights back");
        // Without the choice, a dark ring is the device's own.
        h.set_lights_out(false);
        h.usb_gone("usb:1-2");
        h.usb_found(real("1-3", DeviceKind::Mic), Some(mic_with(&[("light.brightness", 0.0)])));
        assert!(h.take_kept().is_some());
        // A second Mic the profile has nothing for yet: its dark ring isn't
        // copied into the profile either.
        let mut h = Hub::default();
        h.set_lights_out(true);
        h.usb_found(DeviceInfo { serial: "A".into(), ..real("1-1", DeviceKind::Mic) }, Some(mic_settings()));
        h.usb_found(DeviceInfo { serial: "B".into(), ..real("1-2", DeviceKind::Mic) }, Some(mic_with(&[("light.brightness", 0.0)])));
        let second = Place { kind: DeviceKind::Mic, nth: 2 };
        let vals = h.shown_profiles().active().values(second);
        assert!(!vals.is_empty() && !vals.iter().any(|(k, v)| k == LIGHT && *v == 0.0), "{vals:?}");
    }

    #[test]
    fn look_again_keeps_changes_made_on_the_device() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "headphones.level", -20.0).unwrap();
        let out = h.take_outbox();
        // The device took it (the answer comes before any later read)...
        h.usb_sent("usb:1-1", vec![answer(&out[0])]);
        // ...then it was turned down on the device itself, and Look again
        // reads that.
        let mut st = mic_settings();
        st.record(&crate::beacn_model::set_message(&st, "headphones.level", -50.0).unwrap());
        h.usb_found(real("1-1", DeviceKind::Mic), Some(st));
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-50.0), "the device's own change stays");
        assert!(!h.ramping(), "no climb back up");
        assert!(h.take_outbox().is_empty(), "nothing is sent");
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("headphones.level".into(), -50.0)));
        // A real unplug and replug still puts the profile back.
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-50.0));
        assert!(!h.take_outbox().is_empty());
    }

    /// A Mic or Studio as it is after forgetting everything (its defaults),
    /// with some settings changed on the device itself.
    fn forgot(kind: DeviceKind, changed: &[(&str, f64)]) -> DeviceSettings {
        let mut st = crate::beacn_model::default_settings(kind, beacn_lib::version::VersionNumber(1, 3, 2, 40));
        for (k, v) in changed {
            st.record(&crate::beacn_model::set_message(&st, k, *v).unwrap());
        }
        st
    }

    /// Answer every change waiting, as a device that takes them all.
    fn take_all(h: &mut Hub, id: &str) -> Vec<String> {
        let out = h.take_outbox();
        let keys = out.iter().map(|o| o.change.key.clone()).collect();
        h.usb_sent(id, out.iter().map(answer).collect());
        keys
    }

    #[test]
    fn after_a_sleep_what_a_device_forgot_comes_back_gently() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        for (k, v) in [("mic.gain", 15.0), ("eq.mode", 1.0), ("headphones.level", -8.0), ("mic.mute", 1.0)] {
            h.write("usb:1-1", k, v).unwrap();
        }
        take_all(&mut h, "usb:1-1");
        h.woke();
        assert!(h.waking());
        // Read again after waking: it forgot it all.
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        assert!(!h.waking());
        let sent = take_all(&mut h, "usb:1-1");
        assert_eq!(sent.first().map(String::as_str), Some("eq.mode"), "the view first: {sent:?}");
        assert!(sent.iter().any(|s| s == "mic.gain"), "the gain is put back: {sent:?}");
        assert!(h.read("usb:1-1", "headphones.level").unwrap() <= -20.0 + RAMP_STEP_DB, "the headphones don't jump back up");
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(15.0));
        // (The mute is the app's own, kept through the sleep.)
        assert_eq!(h.read("usb:1-1", "mic.mute"), Ok(1.0));
        assert!(h.ramping(), "the headphones climb back a step at a time");
        let mut steps = 0;
        while h.ramping() {
            let before = h.read("usb:1-1", "headphones.level").unwrap();
            h.step_ramp();
            take_all(&mut h, "usb:1-1");
            let after = h.read("usb:1-1", "headphones.level").unwrap();
            assert!(after - before <= RAMP_STEP_DB + 1e-9, "{before} to {after}");
            steps += 1;
            assert!(steps < 20);
        }
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-8.0));
        let p = h.shown_profiles().active().values(DeviceKind::Mic);
        assert!(p.contains(&("headphones.level".into(), -8.0)) && p.contains(&("mic.gain".into(), 15.0)), "the profile is unchanged");
        assert_eq!(h.take_notice(), None, "nothing to say about a normal wake");
    }

    #[test]
    fn after_a_sleep_a_change_made_on_the_device_is_kept() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        h.write("usb:1-1", "headphones.level", -30.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        // Its headphone level was turned on the device after it woke, and
        // its gain was forgotten.
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("headphones.level", -45.0)])));
        let sent = take_all(&mut h, "usb:1-1");
        assert_eq!(sent, vec!["mic.gain".to_string()], "only what it forgot");
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-45.0), "the person's own change stays");
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("headphones.level".into(), -45.0)), "and goes into the profile");
        // Only the first read after waking is looked over: later ones keep
        // what the device holds, as Look again always does.
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("headphones.level", -45.0)])));
        assert!(h.take_outbox().is_empty(), "no fight with the device");
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(12.0));
    }

    #[test]
    fn after_a_sleep_headphones_louder_than_the_profile_go_back_down() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "headphones.level", -30.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        // Back with a louder level that isn't the spec's default (the
        // device's own after a power loss, say).
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("headphones.level", -10.0)])));
        assert_eq!(take_all(&mut h, "usb:1-1"), vec!["headphones.level".to_string()]);
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-30.0), "down to the profile's at once");
        assert!(!h.ramping());
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("headphones.level".into(), -30.0)), "the profile keeps the person's level");
    }

    #[test]
    fn after_a_sleep_a_put_back_the_device_refused_stays_in_the_profile() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        h.write("usb:1-1", "compressor.ratio", 6.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        // It takes the ratio back but not the gain.
        let out = h.take_outbox();
        h.usb_sent("usb:1-1", out.iter().map(|o| if o.change.key == "mic.gain" { Sent { seq: o.seq, path: o.change.path.clone(), result: Err("no".into()), held: None } } else { answer(o) }).collect());
        assert_eq!(h.take_notice().as_deref(), Some(NOT_BACK_AFTER_WAKE));
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(12.0), "the device holds its default");
        let p = h.shown_profiles().active().values(DeviceKind::Mic);
        assert!(p.contains(&("mic.gain".into(), 15.0)) && p.contains(&("compressor.ratio".into(), 6.0)), "the person's settings stay in the profile: {p:?}");
        // Another change to that device, taken, and a Look again don't
        // copy the default it still holds into the profile.
        h.write_by_hand("usb:1-1", "eq.band2.gain", 2.0).unwrap();
        take_all(&mut h, "usb:1-1");
        let gain = |h: &Hub| h.shown_profiles().active().values(DeviceKind::Mic).into_iter().find(|(k, _)| k == "mic.gain").map(|(_, v)| v);
        assert_eq!(gain(&h), Some(15.0), "still the person's gain after another change");
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("compressor.ratio", 6.0), ("eq.band2.gain", 2.0)])));
        take_all(&mut h, "usb:1-1");
        assert_eq!(gain(&h), Some(15.0), "and after Look again");
        // So picking the profile again really tries again.
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert!(h.take_outbox().iter().any(|o| o.change.key == "mic.gain"));
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(15.0));
    }

    #[test]
    fn a_setting_not_taken_back_after_a_sleep_is_the_person_s_once_they_change_it() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        let out = h.take_outbox();
        h.usb_sent("usb:1-1", out.iter().map(|o| Sent { seq: o.seq, path: o.change.path.clone(), result: Err("no".into()), held: None }).collect());
        let gain = |h: &Hub| h.shown_profiles().active().values(DeviceKind::Mic).into_iter().find(|(k, _)| k == "mic.gain").map(|(_, v)| v);
        assert_eq!(gain(&h), Some(15.0));
        // Changed by hand: theirs, and kept as the device then holds it.
        h.write_by_hand("usb:1-1", "mic.gain", 13.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.write_by_hand("usb:1-1", "eq.band2.gain", 2.0).unwrap();
        take_all(&mut h, "usb:1-1");
        assert_eq!(gain(&h), Some(13.0));
        // Changed on the device itself after that and read again: that
        // counts, as for any Look again.
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("mic.gain", 11.0), ("eq.band2.gain", 2.0)])));
        assert_eq!(gain(&h), Some(11.0));
    }

    #[test]
    fn a_setting_not_taken_back_after_a_sleep_counts_again_after_a_replug() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        let out = h.take_outbox();
        h.usb_sent("usb:1-1", out.iter().map(|o| Sent { seq: o.seq, path: o.change.path.clone(), result: Err("no".into()), held: None }).collect());
        assert!(!h.not_back.is_empty());
        h.usb_gone("usb:1-1");
        assert!(h.not_back.is_empty(), "plugged in again, it gets the whole profile");
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        assert!(take_all(&mut h, "usb:1-1").contains(&"mic.gain".to_string()));
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(15.0));
        assert!(h.not_back.is_empty());
    }

    #[test]
    fn after_a_sleep_only_the_headphone_knob_counts_as_changed_on_the_device() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "headphones.level", -30.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        // Back from a power loss with values that aren't the spec's
        // defaults (its own factory ones, say), and its knob turned.
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("compressor.ratio", 7.0), ("eq.band3.gain", 4.0), ("headphones.level", -45.0)])));
        let sent = take_all(&mut h, "usb:1-1");
        assert!(sent.contains(&"compressor.ratio".to_string()) && sent.contains(&"eq.band3.gain".to_string()), "put back: {sent:?}");
        assert_eq!(h.read("usb:1-1", "compressor.ratio"), Ok(3.0));
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-45.0), "the knob turned on the device stays");
        let p = h.shown_profiles().active().values(DeviceKind::Mic);
        assert!(p.contains(&("compressor.ratio".into(), 3.0)) && p.contains(&("eq.band3.gain".into(), 0.0)), "the profile isn't overwritten: {p:?}");
        assert!(p.contains(&("headphones.level".into(), -45.0)));
    }

    #[test]
    fn a_wake_look_left_waiting_doesnt_last_for_ever() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        // The read after waking failed, and much later the person sets the
        // gain to its default on purpose (another app) and looks again.
        for w in h.after_wake.iter_mut() {
            w.1 = std::time::Instant::now().checked_sub(WAKE_LOOK * 2).unwrap_or(w.1);
        }
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        assert!(h.take_outbox().is_empty(), "read as Look again always does");
        assert!(!h.waking());
    }

    #[test]
    fn a_wake_that_waited_for_a_long_device_check_is_still_looked_over() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        // A device check under way took longer than the wake look...
        h.check = Instant::now().checked_sub(WAKE_LOOK * 3).map(|from| (from, None));
        h.woke();
        for w in h.after_wake.iter_mut() {
            w.1 = std::time::Instant::now().checked_sub(WAKE_LOOK * 2).unwrap_or(w.1);
        }
        // ...and the read after waking comes only once it ends.
        h.check_ended();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        assert_eq!(take_all(&mut h, "usb:1-1"), vec!["mic.gain".to_string()], "what it forgot comes back");
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("mic.gain".into(), 15.0)));
    }

    #[test]
    fn a_reset_at_a_wake_during_a_long_device_check_is_heard_after_it_and_keeps_nothing() {
        let ago = |s| Instant::now().checked_sub(Duration::from_secs(s));
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        // A check of the other Mic began two minutes ago; the computer
        // slept and woke while it ran, and the first Mic lost power. The USB
        // thread hears that only now, as the check ends.
        h.check = ago(120).map(|from| (from, None));
        h.check_ended();
        h.sleep_seen(crate::wake::Sleep { began: ago(101), woke: ago(100) });
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("compressor.ratio", 7.0)])));
        assert_eq!(h.take_kept(), None, "not settings of its own");
        assert!(take_all(&mut h, "usb:1-1").contains(&"mic.gain".to_string()), "the profile goes on");
        // A check that ended before the wake changes nothing: a swap long
        // after waking is an ordinary plug-in.
        h.check = ago(300).map(|from| (from, ago(200)));
        h.sleep_seen(crate::wake::Sleep { began: ago(40), woke: ago(30) });
        h.usb_gone("usb:1-2");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 9.0)])));
        assert!(h.take_kept().is_some(), "its own settings are kept");
    }

    #[test]
    fn a_reset_heard_after_a_check_started_just_after_waking_keeps_nothing() {
        let ago = |s| Instant::now().checked_sub(Duration::from_secs(s));
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        // Woke 130 s ago; 2 s later the person started a check of the other
        // Mic, and a second after that the first Mic lost power. Its going
        // and coming back wait for the check, which ends now.
        h.check = ago(128).map(|from| (from, None));
        h.check_ended();
        h.sleep_seen(crate::wake::Sleep { began: ago(131), woke: ago(130) });
        h.usb_gone_at("usb:1-1", ago(127).unwrap());
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("compressor.ratio", 7.0)])));
        assert_eq!(h.take_kept(), None, "not settings of its own");
        assert!(take_all(&mut h, "usb:1-1").contains(&"mic.gain".to_string()), "the profile goes on");
        // A check started well after waking changes nothing: a swap during
        // it is an ordinary plug-in.
        h.check = ago(100).map(|from| (from, None));
        h.check_ended();
        h.sleep_seen(crate::wake::Sleep { began: ago(131), woke: ago(130) });
        h.usb_gone_at("usb:1-2", ago(90).unwrap());
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 9.0)])));
        assert!(h.take_kept().is_some(), "its own settings are kept");
    }

    #[test]
    fn an_old_wake_doesnt_count_again_after_a_device_check() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        take_all(&mut h, "usb:1-2");
        h.woke();
        // Long ago: the first Mic's read after waking never came with its
        // settings, and the second went while it was looked over.
        h.usb_gone("usb:1-2");
        let long_ago = std::time::Instant::now().checked_sub(WAKE_LOOK * 2);
        for w in h.after_wake.iter_mut().chain(h.slept_gone.iter_mut()) {
            w.1 = long_ago.unwrap_or(w.1);
        }
        // Now a device check runs and ends.
        h.check_started();
        h.check_ended();
        assert!(!h.waking(), "the old wake is dropped");
        // The person sets the gain to its default in another app and
        // looks again: read as Look again always does.
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        assert!(h.take_outbox().is_empty(), "nothing put back");
        // A Mic plugged in on the second one's port has its own settings.
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 9.0)])));
        assert!(h.take_kept().is_some(), "its own settings are kept");
    }

    #[test]
    fn a_refused_put_back_already_replaced_by_hand_says_nothing_about_the_wake() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        let wake = h.take_outbox();
        // The person sets it by hand straight after; then the older one is
        // refused and the newer one taken.
        h.write("usb:1-1", "mic.gain", 16.0).unwrap();
        let hand = h.take_outbox();
        let mut answers: Vec<Sent> = wake.iter().map(|o| Sent { seq: o.seq, path: o.change.path.clone(), result: Err("no".into()), held: None }).collect();
        answers.extend(hand.iter().map(answer));
        h.usb_sent("usb:1-1", answers);
        assert_eq!(h.take_notice(), None);
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(16.0));
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("mic.gain".into(), 16.0)));
    }

    #[test]
    fn after_a_sleep_nothing_is_sent_to_a_device_that_remembered() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("mic.gain", 15.0)])));
        assert!(h.take_outbox().is_empty());
        assert!(!h.waking());
    }

    #[test]
    fn after_a_sleep_phantom_power_asks_first_and_a_refusal_says_so_once() {
        let mut h = Hub::default();
        let studio = || real("1-5", DeviceKind::Studio);
        h.usb_found(studio(), Some(forgot(DeviceKind::Studio, &[])));
        h.write("usb:1-5", "studio.phantom", 1.0).unwrap();
        h.write("usb:1-5", "mic.gain", 40.0).unwrap();
        take_all(&mut h, "usb:1-5");
        h.woke();
        h.usb_found(studio(), Some(forgot(DeviceKind::Studio, &[])));
        assert!(h.phantom_question().is_some(), "phantom power going on asks first, as at a plug-in");
        assert_eq!(h.read("usb:1-5", "studio.phantom"), Ok(0.0));
        let out = h.take_outbox();
        assert!(out.iter().all(|o| o.change.key != "studio.phantom"));
        // The Studio doesn't take its gain back.
        let refused = out.iter().map(|o| Sent { seq: o.seq, path: o.change.path.clone(), result: Err("no".into()), held: None }).collect();
        h.usb_sent("usb:1-5", refused);
        assert_eq!(h.take_notice().as_deref(), Some(NOT_BACK_AFTER_WAKE));
        assert_eq!(h.take_notice(), None, "said once");
        // A later change by hand that isn't taken has the usual words.
        h.write("usb:1-5", "mic.gain", 41.0).unwrap();
        let out = h.take_outbox();
        h.usb_sent("usb:1-5", out.iter().map(|o| Sent { seq: o.seq, path: o.change.path.clone(), result: Err("no".into()), held: None }).collect());
        assert!(h.take_notice().is_some_and(|n| n.starts_with("The Beacn Studio didn't take that change")));
    }

    #[test]
    fn a_device_plugged_in_again_across_a_sleep_gets_the_whole_profile() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        h.woke();
        // USB was reset while asleep: it went and came back.
        h.usb_gone("usb:1-1");
        assert!(!h.waking());
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[])));
        assert_eq!(take_all(&mut h, "usb:1-1"), vec!["mic.gain".to_string()]);
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(15.0));
    }

    #[test]
    fn a_device_reset_in_the_first_moments_after_waking_gets_the_profile_and_keeps_nothing() {
        // The usual order on a real computer: the Mic loses power while
        // asleep, goes and is found again straight after waking, and only
        // then (once things have settled) is the hub told of the wake.
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        take_all(&mut h, "usb:1-1");
        // (Each USB event looks at the clocks first, so the wake is known.)
        h.sleep_seen(crate::wake::Sleep { began: Some(Instant::now()), woke: Some(Instant::now()) });
        h.usb_gone("usb:1-1");
        // Back with its factory values, which aren't the spec's defaults.
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("compressor.ratio", 7.0), ("eq.band3.gain", 4.0)])));
        h.woke();
        assert_eq!(h.take_kept(), None, "not settings of its own");
        assert!(h.shown_profiles().from_device(DeviceKind::Mic).is_none());
        let sent = take_all(&mut h, "usb:1-1");
        assert!(sent.contains(&"mic.gain".to_string()) && sent.contains(&"compressor.ratio".to_string()), "the profile goes on: {sent:?}");
        // The read after the wake has nothing left to do.
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("mic.gain", 15.0)])));
        assert!(h.take_outbox().is_empty());
        let p = h.shown_profiles().active().values(DeviceKind::Mic);
        assert!(p.contains(&("mic.gain".into(), 15.0)) && p.contains(&("compressor.ratio".into(), 3.0)), "{p:?}");
    }

    #[test]
    fn a_device_unplugged_before_a_sleep_or_long_after_it_is_an_ordinary_plug_in() {
        let own = || Some(mic_with(&[("mic.gain", 9.0)]));
        // Unplugged before the computer went to sleep.
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.usb_gone("usb:1-1");
        h.sleep_seen(crate::wake::Sleep { began: Some(Instant::now()), woke: Some(Instant::now()) });
        h.usb_found(real("1-1", DeviceKind::Mic), own());
        assert!(h.take_kept().is_some(), "its own settings are kept");
        // A sleep long ago.
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        let long_ago = Instant::now().checked_sub(WAKE_LOOK * 2);
        h.sleep_seen(crate::wake::Sleep { began: long_ago, woke: long_ago });
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-1", DeviceKind::Mic), own());
        assert!(h.take_kept().is_some());
    }

    #[test]
    fn a_mic_swapped_in_the_same_port_after_waking_keeps_its_own_settings() {
        let own = || Some(mic_with(&[("mic.gain", 9.0)]));
        let ago = |s| Instant::now().checked_sub(Duration::from_secs(s));
        // Woke half a minute ago; now the person unplugs their Mic and
        // plugs in another one (a friend's) in the same port.
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.sleep_seen(crate::wake::Sleep { began: ago(35), woke: ago(30) });
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-1", DeviceKind::Mic), own());
        assert!(h.take_kept().is_some(), "its own settings are kept");
        assert!(h.shown_profiles().from_device(DeviceKind::Mic).is_some());
        // logind said it was going to sleep, but it never woke (the sleep
        // was cancelled, and so forgotten): an ordinary unplug and plug-in.
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.sleep_seen(crate::wake::Sleep { began: ago(5), woke: ago(3600) });
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-1", DeviceKind::Mic), own());
        assert!(h.take_kept().is_some(), "not woken from that sleep: its own settings are kept");
        // Reset a few seconds after waking: not its own.
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.sleep_seen(crate::wake::Sleep { began: ago(8), woke: ago(5) });
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-1", DeviceKind::Mic), own());
        assert_eq!(h.take_kept(), None);
    }

    #[test]
    fn a_reset_counts_from_when_the_mic_went_not_when_the_window_heard_it() {
        let ago = |s| Instant::now().checked_sub(Duration::from_secs(s));
        // The Mic went 3 s after waking, but the USB thread was busy reading
        // every device again (and the window drawing Mix screens), so the
        // window hears of it 25 s after waking.
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.sleep_seen(crate::wake::Sleep { began: ago(28), woke: ago(25) });
        h.usb_gone_at("usb:1-1", ago(22).unwrap());
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("compressor.ratio", 7.0)])));
        assert_eq!(h.take_kept(), None, "not settings of its own");
        // One that went 25 s after waking was unplugged by the person, even
        // if the window heard it at once.
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.sleep_seen(crate::wake::Sleep { began: ago(28), woke: ago(25) });
        h.usb_gone_at("usb:1-1", Instant::now());
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 9.0)])));
        assert!(h.take_kept().is_some(), "its own settings are kept");
        // Heard long after it went (behind a long device check that ran over
        // the wake): still counts, as it comes back as soon as it's heard.
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.check = ago(200).map(|from| (from, None));
        h.check_ended();
        h.sleep_seen(crate::wake::Sleep { began: ago(101), woke: ago(100) });
        h.usb_gone_at("usb:1-1", ago(98).unwrap());
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("compressor.ratio", 7.0)])));
        assert_eq!(h.take_kept(), None, "not settings of its own");
    }

    #[test]
    fn a_mic_that_drops_late_after_waking_is_still_reset() {
        // Some USB hubs take several seconds after waking before a device
        // that lost power drops and comes back, and the USB thread may be
        // busy reading every device again first.
        let ago = |s| Instant::now().checked_sub(Duration::from_secs(s));
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("mic.gain", 14.0)])));
        h.sleep_seen(crate::wake::Sleep { began: ago(18), woke: ago(15) });
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-1", DeviceKind::Mic), Some(forgot(DeviceKind::Mic, &[("compressor.ratio", 7.0)])));
        assert_eq!(h.take_kept(), None, "not settings of its own");
        assert!(take_all(&mut h, "usb:1-1").contains(&"mic.gain".to_string()), "the profile goes on");
    }

    #[test]
    fn a_device_read_for_the_first_time_after_a_problem_gets_the_profile() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        h.usb_gone("usb:1-1");
        // Plugged back in while another app holds it, then Look again.
        let mut busy = real("1-1", DeviceKind::Mic);
        busy.problem = Some("busy".into());
        h.usb_found(busy, None);
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(15.0));
    }

    #[test]
    fn a_change_the_device_refused_is_not_kept_in_the_profile() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        let before = h.read("usb:1-1", "mic.gain").unwrap();
        h.write("usb:1-1", "mic.gain", 19.0).unwrap();
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("mic.gain".into(), 19.0)));
        let out = h.take_outbox();
        h.usb_sent("usb:1-1", vec![Sent { seq: out[0].seq, path: out[0].change.path.clone(), result: Err("no".into()), held: None }]);
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(before));
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("mic.gain".into(), before)), "the profile follows the device");
    }

    #[test]
    fn a_mix_gets_its_screen_and_lights_back_after_a_replug() {
        let mut h = Hub::default();
        h.usb_found(real("2-1", DeviceKind::Mix), None);
        h.write("usb:2-1", "display.brightness", 30.0).unwrap();
        h.usb_gone("usb:2-1");
        h.usb_found(real("2-1", DeviceKind::Mix), None);
        assert_eq!(h.read("usb:2-1", "display.brightness"), Ok(30.0));
    }

    #[test]
    fn switching_profiles_changes_the_devices_and_back() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 9.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.write("usb:1-1", "mic.gain", 18.0).unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(9.0));
        h.switch_profile("loud").unwrap();
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(18.0));
        assert_eq!(h.switch_profile("nope"), Err(crate::profiles::msg::NO_SUCH));
        // Deleting the active profile puts the next one on.
        h.delete_profile("Loud").unwrap();
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(9.0));
    }

    /// A long random session: devices come and go, demo mode turns on and
    /// off, settings change, the devices answer late, out of order or say
    /// no, profiles are made, switched, renamed and removed, rises step and
    /// the phantom power question is answered. Nothing may panic, every
    /// value shown must be one the setting allows, and once everything is
    /// answered nothing is left waiting.
    #[test]
    fn a_long_random_session_keeps_every_rule() {
        // LANTERN_RANDOM_SEED tries another session by hand.
        let mut seed: u64 = std::env::var("LANTERN_RANDOM_SEED").ok().and_then(|s| s.parse().ok()).filter(|s| *s != 0).unwrap_or(0x1a77_e125);
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let kinds = [DeviceKind::Mic, DeviceKind::Studio, DeviceKind::Mix, DeviceKind::MixCreate];
        let firmware = beacn_lib::version::VersionNumber(1, 3, 2, 40);
        let mut h = Hub::default();
        let mut waiting: Vec<Outgoing> = Vec::new();
        let names = ["Stream", "Quiet", "  Late night  ", "\u{1F3AE} Games", "A very long profile name that goes on and on"];
        for round in 0..10_000u32 {
            // Now and then the computer sleeps (without using up a number,
            // so the rest of the session stays the same).
            if round % 97 == 13 {
                h.woke();
            }
            match rnd() % 16 {
                0 => {
                    let k = kinds[(rnd() % 4) as usize];
                    let loc = format!("{}-{}", 1 + rnd() % 2, 1 + rnd() % 3);
                    let settings = if matches!(k, DeviceKind::Mic | DeviceKind::Studio) && rnd() % 4 != 0 {
                        Some(crate::beacn_model::default_settings(k, firmware))
                    } else {
                        None
                    };
                    h.usb_found(real(&loc, k), settings);
                }
                1 => {
                    let ids: Vec<String> = h.devices().into_iter().filter(|d| !d.pretend).map(|d| d.id).collect();
                    if !ids.is_empty() {
                        let id = ids[(rnd() % ids.len() as u64) as usize].clone();
                        h.usb_gone(&id);
                        waiting.retain(|o| o.id != id);
                    }
                }
                2 => h.set_demo(rnd() % 2 == 0),
                3 => {
                    if let Some(d) = h.demo_mut() {
                        if rnd() % 2 == 0 {
                            d.plug(kinds[(rnd() % 4) as usize]);
                        } else if let Some(x) = d.devices().first().map(|x| x.id.clone()) {
                            d.unplug(&x);
                        }
                    }
                }
                4 => {
                    let ids: Vec<String> = h.devices().into_iter().map(|d| d.id).collect();
                    if !ids.is_empty() {
                        h.select(&ids[(rnd() % ids.len() as u64) as usize]);
                    }
                }
                5..=8 => {
                    let devs = h.devices();
                    if !devs.is_empty() {
                        let d = &devs[(rnd() % devs.len() as u64) as usize];
                        let specs = crate::schema::specs_for(d.kind);
                        let sp = &specs[(rnd() % specs.len() as u64) as usize];
                        let v = (rnd() % 60_000) as f64 / 7.0 - 4_000.0;
                        let _ = h.write(&d.id, sp.key, if rnd() % 3 == 0 { sp.default } else { v });
                    }
                }
                9 | 10 => {
                    waiting.extend(h.take_outbox());
                    // Answer some, in any order; some are refused.
                    let n = (rnd() % 4) as usize;
                    for _ in 0..n.min(waiting.len()) {
                        let o = waiting.remove((rnd() % waiting.len() as u64) as usize);
                        let result = if rnd() % 5 == 0 { Err("no".to_string()) } else { Ok(o.change.message) };
                        h.usb_sent(&o.id, vec![Sent { seq: o.seq, path: o.change.path.clone(), result, held: None }]);
                    }
                }
                11 => {
                    h.step_ramp();
                }
                12 => {
                    if h.phantom_question().is_some() {
                        let _ = h.answer_phantom(rnd() % 2 == 0);
                    }
                }
                13 => {
                    let _ = h.create_profile(names[(rnd() % names.len() as u64) as usize]);
                }
                14 => {
                    let all: Vec<String> = h.shown_profiles().names();
                    let pick = all[(rnd() % all.len() as u64) as usize].clone();
                    match rnd() % 3 {
                        0 => {
                            let _ = h.switch_profile(&pick);
                        }
                        1 => {
                            let _ = h.rename_profile(&pick, names[(rnd() % names.len() as u64) as usize]);
                        }
                        _ => {
                            let _ = h.delete_profile(&pick);
                        }
                    }
                }
                _ => {
                    let _ = h.poll();
                    let _ = h.take_notice();
                }
            }
            if round % 500 == 0 {
                for d in h.devices() {
                    for sp in crate::schema::specs_for(d.kind) {
                        if let Ok(v) = h.read(&d.id, sp.key) {
                            assert_eq!(sp.validate(v), Ok(v), "{} on {} shows {v} (round {round})", sp.key, d.id);
                        }
                    }
                }
                if let Some(c) = h.current() {
                    assert!(h.devices().iter().any(|d| d.id == c.id), "the picked device is listed (round {round})");
                }
            }
        }
        // Answer everything; let every rise finish.
        for _ in 0..2_000 {
            waiting.extend(h.take_outbox());
            for o in waiting.drain(..) {
                h.usb_sent(&o.id, vec![answer(&o)]);
            }
            let rising = h.step_ramp();
            let more = h.take_outbox();
            if !rising && more.is_empty() {
                break;
            }
            waiting.extend(more);
        }
        waiting.extend(h.take_outbox());
        for o in waiting.drain(..) {
            h.usb_sent(&o.id, vec![answer(&o)]);
        }
        assert!(!h.ramping(), "every rise finishes");
        assert_eq!(h.take_outbox().len(), 0);
        assert_eq!(h.scan.in_flight(), 0, "every change sent got its answer");
    }

    /// The device takes everything sent to it so far.
    fn settle(h: &mut Hub) {
        for o in h.take_outbox() {
            h.usb_sent(&o.id, vec![answer(&o)]);
        }
    }

    /// The device answers, then the window's timer ticks.
    fn step(h: &mut Hub) -> bool {
        settle(h);
        h.step_ramp()
    }

    /// The USB thread sends only the newest of the changes waiting for it.
    /// While the device is busy, steps must not pile up into one jump.
    #[test]
    fn a_rise_waits_for_the_device() {
        let mut h = studio_hub();
        h.write("usb:1-1", "headphones.level", -6.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "headphones.level", -40.0).unwrap();
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        for _ in 0..50 {
            assert!(h.step_ramp(), "still rising");
        }
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-37.0), "one step, however often the timer ticks");
        while step(&mut h) {}
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-6.0));
    }

    /// The last step counts once the device has taken it, so another kind
    /// never starts to rise beside it.
    #[test]
    fn the_last_step_of_a_rise_waits_for_the_device() {
        let mut h = studio_hub();
        h.write("usb:1-1", "headphones.level", -20.0).unwrap();
        settle(&mut h);
        h.start_rise("usb:1-1", "headphones.level", -18.0);
        assert!(h.step_ramp(), "on its way");
        for o in h.take_outbox() {
            h.usb_sent(&o.id, vec![answer(&o)]);
        }
        assert!(!h.step_ramp());
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-18.0));
    }

    /// The listening test waits until the device has taken its settings, and
    /// doesn't start when it refused one.
    #[test]
    fn the_listening_test_waits_until_the_headphones_are_set_up() {
        for takes in [true, false] {
            let mut h = studio_hub();
            h.write("usb:1-1", "headphones.monitor", -20.0).unwrap();
            settle(&mut h);
            h.lend_for_test("usb:1-1");
            assert_eq!(h.test_ready("usb:1-1"), None);
            for _ in 0..60 {
                for o in h.take_outbox() {
                    let mut a = answer(&o);
                    if !takes && o.change.key == "headphones.monitor" {
                        a.result = Err("no".into());
                    }
                    h.usb_sent(&o.id, vec![a]);
                }
                h.step_ramp();
            }
            assert_eq!(h.test_ready("usb:1-1"), Some(takes));
        }
        // Nor when the device never said whether both ears get the same.
        let mut h = studio_hub();
        let st = h.scan.settings.get_mut("usb:1-1").unwrap();
        let path = st.path_of("headphones.mono").unwrap();
        st.values.remove(&path);
        h.lend_for_test("usb:1-1");
        let_rise(&mut h);
        assert_eq!(h.test_ready("usb:1-1"), Some(false));
    }

    /// No profile goes on while the listening test has the headphones.
    #[test]
    fn no_other_profile_goes_on_during_the_listening_test() {
        let mut h = studio_hub();
        h.create_profile("Other").unwrap();
        let here = h.shown_profiles().active_name().to_string();
        h.lend_for_test("usb:1-1");
        // (A new profile is made the active one.)
        assert_eq!(here, "Other");
        assert_eq!(h.switch_profile(crate::profiles::FIRST_PROFILE), Err(IN_TEST));
        assert_eq!(h.delete_profile(&here), Err(IN_TEST));
        assert_eq!(h.shown_profiles().active_name(), here);
        // Picking the one that's already on changes nothing and is fine.
        assert_eq!(h.switch_profile(&here), Ok(()));
        assert!(h.in_test("usb:1-1"), "the test's setup is left as it is");
    }

    /// What a device holds just before a check goes into the profile, also
    /// when it was never read before or has changed since.
    #[test]
    fn what_a_check_reads_first_is_kept() {
        let mut h = studio_hub();
        let mut now = h.scan.settings["usb:1-1"].clone();
        let path = now.path_of("mic.gain").unwrap();
        h.scan.settings.get_mut("usb:1-1").unwrap().values.remove(&path);
        now.values.insert(path, 33.0.into());
        let volume = now.path_of("headphones.level").unwrap();
        now.values.insert(volume, (-47.0).into());
        h.check_asked();
        h.usb_before_check("usb:1-1", now.clone());
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-47.0));
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(33.0));
        assert!(h.shown_profiles().active().values(DeviceKind::Studio).contains(&("mic.gain".into(), 33.0)));
        // Unless another profile was picked in the meantime.
        h.check_asked();
        h.create_profile("Other").unwrap();
        h.write("usb:1-1", "mic.gain", 20.0).unwrap();
        settle(&mut h);
        h.usb_before_check("usb:1-1", now);
        assert!(h.shown_profiles().active().values(DeviceKind::Studio).contains(&("mic.gain".into(), 20.0)));
    }

    #[test]
    fn hearing_your_mic_rises_gently_too() {
        let mut h = studio_hub();
        h.write("usb:1-1", "headphones.monitor", 0.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "headphones.monitor", -50.0).unwrap();
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        assert_eq!(h.read("usb:1-1", "headphones.monitor"), Ok(-47.0));
        let mut last = -47.0;
        while step(&mut h) {
            let now = h.read("usb:1-1", "headphones.monitor").unwrap();
            assert!(now - last <= RAMP_STEP_DB + 1e-9);
            last = now;
        }
        assert_eq!(h.read("usb:1-1", "headphones.monitor"), Ok(0.0));
        assert!(h.shown_profiles().active().values(DeviceKind::Studio).contains(&("headphones.monitor".into(), 0.0)));
    }

    /// A profile that starts playing the Studio's second port in the
    /// headphones brings it in from silence.
    #[test]
    fn a_profile_brings_the_second_port_in_gently() {
        let mut h = studio_hub();
        h.write("usb:1-1", PORT_VOLUME, 80.0).unwrap();
        h.write("usb:1-1", PORT_HEARD, 1.0).unwrap();
        settle(&mut h);
        h.create_profile("Quiet").unwrap();
        h.write("usb:1-1", PORT_HEARD, 0.0).unwrap();
        settle(&mut h);
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        let out = h.take_outbox();
        let sent: Vec<&str> = out.iter().map(|o| o.change.key.as_str()).collect();
        assert_eq!(sent, [PORT_VOLUME, PORT_HEARD], "silent before it's heard");
        assert_eq!(h.read("usb:1-1", PORT_VOLUME), Ok(0.0));
        for o in &out {
            h.usb_sent(&o.id, vec![answer(o)]);
        }
        let mut last = 0.0;
        while h.ramping() {
            step(&mut h);
            let now = h.read("usb:1-1", PORT_VOLUME).unwrap();
            assert!(now - last <= RAMP_STEP_DB + 1e-9, "{last} to {now}");
            last = now;
        }
        assert_eq!(last, 80.0);
        assert!(h.shown_profiles().active().values(DeviceKind::Studio).contains(&(PORT_VOLUME.into(), 80.0)));
        // A reset leaves driverless mode alone.
        h.write("usb:1-1", "studio.driverless", 0.0).unwrap();
        settle(&mut h);
        h.reset_group("usb:1-1", "link").unwrap();
        assert_eq!(h.read("usb:1-1", "studio.driverless"), Ok(0.0));
    }

    #[test]
    fn a_mic_s_no_driver_mode_is_changed_only_by_hand() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.create_profile("Other").unwrap();
        h.write("usb:1-1", "mic.driverless", 1.0).unwrap();
        settle(&mut h);
        assert!(!h.shown_profiles().active().values(DeviceKind::Mic).iter().any(|(k, _)| k == "mic.driverless"), "never in a profile");
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert!(!h.take_outbox().iter().any(|o| o.change.key == "mic.driverless"), "a profile switch leaves it");
        assert_eq!(h.reset_group("usb:1-1", "usb"), Ok(0), "a reset leaves it");
        assert_eq!(h.read("usb:1-1", "mic.driverless"), Ok(1.0));
        // A Mic coming in with it on isn't holding a setting of its own to keep.
        h.usb_gone("usb:1-1");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_with(&[("mic.driverless", 1.0)])));
        assert_eq!(h.take_kept(), None);
        assert_eq!(h.read("usb:1-2", "mic.driverless"), Ok(1.0));
    }

    /// Another headphone type, or an EQ band going on, can be much louder at
    /// the same volume. (EQ gains rise in steps of their own.)
    #[test]
    fn a_profile_with_another_headphone_type_dips_the_volume_first() {
        for (key, v) in [("headphones.type", 2.0), ("headphones.eq.left.band3.on", 1.0)] {
            let mut h = studio_hub();
            h.write("usb:1-1", "headphones.level", -20.0).unwrap();
            h.write("usb:1-1", key, v).unwrap();
            h.create_profile("Loud").unwrap();
            h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
            h.write("usb:1-1", key, if key == "headphones.type" { 1.0 } else { 0.0 }).unwrap();
            settle(&mut h);
            h.switch_profile("Loud").unwrap();
            let out = h.take_outbox();
            assert_eq!(out[0].change.key, "headphones.level", "the volume goes down before anything else");
            assert_eq!(out.iter().find(|o| o.change.key == key).unwrap().after, [out[0].seq], "and has to be down first");
            assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-44.0));
            assert!(h.step_ramp(), "waits for that to arrive");
            assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-44.0));
            for o in &out {
                h.usb_sent(&o.id, vec![answer(o)]);
            }
            while step(&mut h) {}
            assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-20.0), "and comes back");
            assert_eq!(h.read("usb:1-1", key), Ok(v));
            assert!(h.shown_profiles().active().values(DeviceKind::Studio).contains(&("headphones.level".into(), -20.0)));
        }
    }

    /// After a check that couldn't put everything back, what the device
    /// holds never gets into the profile; the profile goes onto the device.
    #[test]
    fn a_device_left_changed_by_a_check_gets_its_profile_back() {
        let mut h = studio_hub();
        h.write("usb:1-1", "mic.gain", 22.0).unwrap();
        settle(&mut h);
        h.distrust("usb:1-1");
        assert!(h.read("usb:1-1", "mic.gain").is_err());
        let v = beacn_lib::version::VersionNumber(1, 3, 2, 40);
        h.usb_found(real("1-1", DeviceKind::Studio), Some(crate::beacn_model::default_settings(DeviceKind::Studio, v)));
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(22.0), "the profile's value, not the one left behind");
    }

    fn studio_hub() -> Hub {
        let mut h = Hub::default();
        let studio = real("1-1", DeviceKind::Studio);
        h.usb_found(studio, Some(crate::beacn_model::default_settings(DeviceKind::Studio, beacn_lib::version::VersionNumber(1, 3, 2, 40))));
        h
    }

    /// A reset puts the view the person looks at back to its defaults and
    /// stays on it.
    #[test]
    fn a_reset_keeps_the_view() {
        let mut h = studio_hub();
        for (group, view, key, v) in [("compressor", "compressor.mode", "compressor.ratio", 9.0), ("gate", "gate.mode", "gate.ratio", 5.0)] {
            h.write("usb:1-1", view, 1.0).unwrap();
            let there = h.read("usb:1-1", key).unwrap();
            h.write("usb:1-1", key, v).unwrap();
            assert!(h.reset_group("usb:1-1", group).unwrap() > 0);
            assert_eq!(h.read("usb:1-1", view), Ok(1.0));
            assert_ne!(h.read("usb:1-1", key), Ok(v), "it was {there}");
        }
    }

    #[test]
    fn a_profile_puts_back_mute_and_lowers_headphones_at_once() {
        let mut h = studio_hub();
        h.write("usb:1-1", "mic.mute", 0.0).unwrap();
        h.write("usb:1-1", "headphones.level", -30.0).unwrap();
        h.create_profile("Quiet").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "mic.mute", 1.0).unwrap();
        h.write("usb:1-1", "headphones.level", -10.0).unwrap();
        h.switch_profile("Quiet").unwrap();
        assert_eq!(h.read("usb:1-1", "mic.mute"), Ok(0.0));
        assert_eq!(h.take_notice().as_deref(), Some(MIC_ON));
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-30.0), "quieter happens at once");
        assert!(!h.ramping());
    }

    /// A device that refuses every step (it puts the old level back) ends
    /// the rise: it isn't asked again every step for ever.
    #[test]
    fn a_rise_the_device_refuses_stops() {
        let mut h = studio_hub();
        h.write("usb:1-1", "headphones.level", -6.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "headphones.level", -40.0).unwrap();
        for o in h.take_outbox() {
            h.usb_sent(&o.id, vec![answer(&o)]);
        }
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        let mut steps = 0;
        while h.ramping() && steps < 50 {
            for o in h.take_outbox() {
                h.usb_sent(&o.id, vec![Sent { seq: o.seq, path: o.change.path.clone(), result: Err("no".into()), held: None }]);
            }
            h.step_ramp();
            steps += 1;
        }
        assert!(!h.ramping(), "the rise stopped");
        assert!(steps <= 3, "after the first refused step ({steps})");
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-40.0));
        assert!(h.shown_profiles().active().values(DeviceKind::Studio).contains(&("headphones.level".into(), -40.0)), "not tried again at the next plug-in");
    }

    #[test]
    fn a_profile_raises_headphones_a_few_db_at_a_time() {
        let mut h = studio_hub();
        h.write("usb:1-1", "headphones.level", -6.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "headphones.level", -40.0).unwrap();
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        assert!(h.ramping());
        let mut seen = vec![h.read("usb:1-1", "headphones.level").unwrap()];
        while step(&mut h) {
            seen.push(h.read("usb:1-1", "headphones.level").unwrap());
        }
        seen.push(h.read("usb:1-1", "headphones.level").unwrap());
        assert_eq!(seen.first(), Some(&-37.0), "the first step is small");
        assert_eq!(seen.last(), Some(&-6.0), "and it gets there");
        assert!(seen.windows(2).all(|w| w[1] - w[0] <= RAMP_STEP_DB + 1e-9), "{seen:?}");
        // Turning the volume by hand stops a rise.
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-40.0));
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        h.stop_ramp("usb:1-1", "headphones.level");
        assert!(!h.step_ramp());
        assert!(h.read("usb:1-1", "headphones.level").unwrap() < -30.0);
    }

    /// Switching to a profile that has nothing for a device takes back the
    /// rise and the phantom power question the profile before left for it.
    #[test]
    fn a_profile_with_nothing_for_a_device_ends_the_last_ones_rise_and_question() {
        let mut h = studio_hub();
        h.write("usb:1-1", "studio.phantom", 1.0).unwrap();
        h.write("usb:1-1", "headphones.level", -6.0).unwrap();
        h.create_profile("Condenser").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "studio.phantom", 0.0).unwrap();
        h.write("usb:1-1", "headphones.level", -40.0).unwrap();
        let dir = std::env::temp_dir().join(format!("lantern-hub-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("backup.json");
        crate::profiles::ProfileStore::in_memory(&["Empty"]).backup(&file).unwrap();
        h.restore_profiles(&file).unwrap();
        h.switch_profile("Condenser").unwrap();
        assert_eq!(h.phantom_question(), Some("Condenser"));
        assert!(h.ramping());
        h.switch_profile("Empty").unwrap();
        assert_eq!(h.phantom_question(), None, "no question on the old profile's behalf");
        assert!(!h.ramping(), "no rise toward the old profile's level");
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(0.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_phantom_question_goes_with_the_device_when_it_is_unplugged() {
        let mut h = studio_hub();
        h.write("usb:1-1", "studio.phantom", 1.0).unwrap();
        h.create_profile("Condenser").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "studio.phantom", 0.0).unwrap();
        let dir = std::env::temp_dir().join(format!("lantern-hub-ask-gone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("backup.json");
        crate::profiles::ProfileStore::in_memory(&["Empty"]).backup(&file).unwrap();
        h.restore_profiles(&file).unwrap();
        h.switch_profile("Condenser").unwrap();
        assert_eq!(h.phantom_question(), Some("Condenser"));
        // Unplugged, another profile with nothing for a Studio, plugged in
        // again: nobody asked for phantom power now.
        h.usb_gone("usb:1-1");
        h.switch_profile("Empty").unwrap();
        h.usb_found(real("1-1", DeviceKind::Studio), Some(crate::beacn_model::default_settings(DeviceKind::Studio, beacn_lib::version::VersionNumber(1, 3, 2, 40))));
        assert_eq!(h.phantom_question(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_profile_asks_before_turning_phantom_power_on() {
        let mut h = studio_hub();
        h.write("usb:1-1", "studio.phantom", 1.0).unwrap();
        h.create_profile("Condenser").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "studio.phantom", 0.0).unwrap();
        h.create_profile("Ribbon").unwrap();
        h.switch_profile("Condenser").unwrap();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(0.0), "not on until the person says so");
        assert_eq!(h.phantom_question(), Some("Condenser"));
        h.answer_phantom(true).unwrap();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(1.0));
        assert_eq!(h.phantom_question(), None);
        // Turning it off needs no question.
        h.switch_profile("Ribbon").unwrap();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(0.0));
        assert_eq!(h.phantom_question(), None);
        // Saying no leaves it off, and the profile keeps it off from then on.
        h.switch_profile("Condenser").unwrap();
        h.answer_phantom(false).unwrap();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(0.0));
        h.switch_profile("Ribbon").unwrap();
        h.switch_profile("Condenser").unwrap();
        assert_eq!(h.phantom_question(), None);
    }

    #[test]
    fn a_profile_raises_headphones_on_every_device() {
        let mut h = studio_hub();
        h.usb_found(real("1-2", DeviceKind::Studio), Some(crate::beacn_model::default_settings(DeviceKind::Studio, beacn_lib::version::VersionNumber(1, 3, 2, 40))));
        h.write("usb:1-1", "headphones.level", -6.0).unwrap();
        h.write("usb:1-2", "headphones.level", -6.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "headphones.level", -40.0).unwrap();
        h.write("usb:1-2", "headphones.level", -40.0).unwrap();
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        assert!(h.ramping());
        let mut steps = 0;
        while step(&mut h) {
            steps += 1;
            assert!(steps < 100);
        }
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-6.0), "the first device gets there too");
        assert_eq!(h.read("usb:1-2", "headphones.level"), Ok(-6.0));
        assert!(h.shown_profiles().active().values(DeviceKind::Studio).contains(&("headphones.level".into(), -6.0)));
    }

    #[test]
    fn a_device_answer_mid_way_does_not_change_the_profile() {
        let mut h = studio_hub();
        h.write("usb:1-1", "headphones.level", -6.0).unwrap();
        h.write("usb:1-1", "studio.phantom", 1.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "headphones.level", -40.0).unwrap();
        h.write("usb:1-1", "studio.phantom", 0.0).unwrap();
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        assert!(h.ramping());
        assert_eq!(h.phantom_question(), Some("Loud"));
        // The device answers while the volume is half-way and the question
        // is still showing.
        h.usb_sent("usb:1-1", vec![]);
        let kept = h.shown_profiles().active().values(DeviceKind::Studio);
        assert!(kept.contains(&("headphones.level".into(), -6.0)), "{kept:?}");
        assert!(kept.contains(&("studio.phantom".into(), 1.0)), "{kept:?}");
    }

    /// Two Mics with their own serials, plugged in one after the other.
    fn two_mics() -> Hub {
        let mut h = Hub::default();
        for (loc, serial) in [("1.4", "A"), ("1.5", "B")] {
            h.usb_found(DeviceInfo { serial: serial.into(), ..real(loc, DeviceKind::Mic) }, Some(mic_settings()));
        }
        h
    }

    #[test]
    fn two_mics_keep_their_own_settings_in_every_profile() {
        let mut h = two_mics();
        h.write("usb:1.4", "mic.gain", 5.0).unwrap();
        h.write("usb:1.5", "mic.gain", 15.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.write("usb:1.4", "mic.gain", 6.0).unwrap();
        h.write("usb:1.5", "mic.gain", 16.0).unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        let gain = |h: &Hub, id: &str| h.read(id, "mic.gain").unwrap();
        assert_eq!((gain(&h, "usb:1.4"), gain(&h, "usb:1.5")), (5.0, 15.0));
        h.switch_profile("Loud").unwrap();
        assert_eq!((gain(&h, "usb:1.4"), gain(&h, "usb:1.5")), (6.0, 16.0));

        // Unplugged and plugged back into each other's ports: the settings
        // follow the device, not the port.
        h.usb_gone("usb:1.4");
        h.usb_gone("usb:1.5");
        h.usb_found(DeviceInfo { serial: "B".into(), ..real("1.4", DeviceKind::Mic) }, Some(mic_settings()));
        h.usb_found(DeviceInfo { serial: "A".into(), ..real("1.5", DeviceKind::Mic) }, Some(mic_settings()));
        assert_eq!((gain(&h, "usb:1.4"), gain(&h, "usb:1.5")), (16.0, 6.0));

        // Nothing about the devices themselves goes in a backup.
        let d = std::env::temp_dir().join(format!("lantern-two-mics-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        h.backup_profiles(&d.join("b.json")).unwrap();
        let text = std::fs::read_to_string(d.join("b.json")).unwrap();
        assert!(text.contains("\"mic#2\"") && !text.contains("twins") && !text.contains("serial"));
        let mut other = Hub::default();
        other.restore_profiles(&d.join("b.json")).unwrap();
        other.switch_profile("Loud").unwrap();
        assert!(other.shown_profiles().active().values(Place { kind: DeviceKind::Mic, nth: 2 }).contains(&("mic.gain".into(), 16.0)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_refused_rise_on_the_second_mic_stays_in_its_own_place() {
        let mut h = two_mics();
        let level = "headphones.level";
        h.write("usb:1.4", level, -40.0).unwrap();
        h.write("usb:1.5", level, -40.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.write("usb:1.5", level, -6.0).unwrap();
        for o in h.take_outbox() {
            h.usb_sent(&o.id, vec![answer(&o)]);
        }
        settle(&mut h);
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        for o in h.take_outbox() {
            h.usb_sent(&o.id, vec![answer(&o)]);
        }
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        let mut steps = 0;
        while h.ramping() && steps < 50 {
            for o in h.take_outbox() {
                h.usb_sent(&o.id, vec![Sent { seq: o.seq, path: o.change.path.clone(), result: Err("no".into()), held: None }]);
            }
            h.step_ramp();
            steps += 1;
        }
        assert!(!h.ramping(), "the rise stopped");
        let at = |h: &Hub, nth: u8| h.shown_profiles().active().values(Place { kind: DeviceKind::Mic, nth }).iter().find(|(k, _)| k.as_str() == level).map(|(_, v)| *v);
        assert_eq!(at(&h, 1), Some(-40.0), "the first Mic's own level is left alone");
        assert_eq!(at(&h, 2), Some(-40.0), "the second one keeps what it really holds");
    }

    #[test]
    fn a_profile_picked_while_nothing_can_reach_the_device_keeps_its_own_settings() {
        for why in NOT_TRIED {
            let mut h = Hub::default();
            h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
            h.write("usb:1-1", "mic.gain", 10.0).unwrap();
            for o in h.take_outbox() {
                h.usb_sent(&o.id, vec![answer(&o)]);
            }
            h.create_profile("B").unwrap();
            h.write("usb:1-1", "mic.gain", 20.0).unwrap();
            for o in h.take_outbox() {
                h.usb_sent(&o.id, vec![answer(&o)]);
            }
            h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
            for o in h.take_outbox() {
                h.usb_sent(&o.id, vec![answer(&o)]);
            }
            // A firmware update starts (or the USB thread stops): B is
            // picked, and none of its changes can be sent.
            h.switch_profile("B").unwrap();
            for o in h.take_outbox() {
                h.usb_sent(&o.id, vec![Sent { seq: o.seq, path: o.change.path.clone(), result: Err(why.into()), held: None }]);
            }
            let gain = h_store(&h).active().values(DeviceKind::Mic).into_iter().find(|(k, _)| k == "mic.gain").map(|(_, v)| v);
            assert_eq!(gain, Some(20.0), "{why}: B keeps its own gain");
        }
    }

    #[test]
    fn a_profile_keeps_what_never_reached_the_device_and_learns_what_it_refused() {
        for why in NOT_TRIED {
            let mut h = Hub::default();
            h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
            for (name, gain, ratio, band) in [("B", 20.0, 5.0, 3.0), ("C", 9.0, 7.0, -3.0)] {
                h.create_profile(name).unwrap();
                h.write("usb:1-1", "mic.gain", gain).unwrap();
                h.write("usb:1-1", "compressor.ratio", ratio).unwrap();
                h.write("usb:1-1", "eq.band2.gain", band).unwrap();
                take_all(&mut h, "usb:1-1");
            }
            // B is picked: one setting goes on, one the device turns down,
            // and one never gets there.
            h.switch_profile("B").unwrap();
            let out = h.take_outbox();
            let said = |o: &Outgoing| -> Sent {
                match o.change.key.as_str() {
                    "mic.gain" => Sent { seq: o.seq, path: o.change.path.clone(), result: Err(why.into()), held: None },
                    "compressor.ratio" => Sent { seq: o.seq, path: o.change.path.clone(), result: Err("no".into()), held: None },
                    _ => answer(o),
                }
            };
            h.usb_sent("usb:1-1", out.iter().map(said).collect());
            let of = |h: &Hub, key: &str| h_store(h).active().values(DeviceKind::Mic).into_iter().find(|(k, _)| k == key).map(|(_, v)| v);
            assert_eq!(of(&h, "mic.gain"), Some(20.0), "{why}: B keeps its own gain");
            assert_eq!(of(&h, "compressor.ratio"), Some(7.0), "{why}: refused, so B follows the device");
            assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(9.0), "{why}: the device still holds C's");
            // A later change doesn't lose it either, and a replug puts it on.
            h.write("usb:1-1", "eq.band2.gain", 1.0).unwrap();
            take_all(&mut h, "usb:1-1");
            assert_eq!(of(&h, "mic.gain"), Some(20.0), "{why}: still there after another change");
            h.usb_gone("usb:1-1");
            h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
            take_all(&mut h, "usb:1-1");
            assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(20.0), "{why}: on the device after a replug");
        }
    }

    #[test]
    fn a_level_that_rises_in_steps_stays_in_the_profile_when_a_step_never_got_there() {
        for why in NOT_TRIED {
            let mut h = Hub::default();
            h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
            for (name, level) in [("B", -10.0), ("C", -40.0)] {
                h.create_profile(name).unwrap();
                h.write("usb:1-1", "headphones.level", level).unwrap();
                take_all(&mut h, "usb:1-1");
            }
            h.switch_profile("B").unwrap();
            assert!(h.ramping(), "it comes up in steps");
            for _ in 0..40 {
                for o in h.take_outbox() {
                    h.usb_sent(&o.id, vec![Sent { seq: o.seq, path: o.change.path.clone(), result: Err(why.into()), held: None }]);
                }
                h.step_ramp();
            }
            assert!(!h.ramping());
            let level = h_store(&h).active().values(DeviceKind::Mic).into_iter().find(|(k, _)| k == "headphones.level").map(|(_, v)| v);
            assert_eq!(level, Some(-10.0), "{why}: B keeps its own volume");
        }
    }

    #[test]
    fn mute_is_one_answer_for_every_mic() {
        let mut h = two_mics();
        let both = |h: &Hub| ["usb:1.4", "usb:1.5"].map(|i| h.read(i, "mic.mute").unwrap());
        h.write("usb:1.5", "mic.mute", 1.0).unwrap();
        assert_eq!(both(&h), [1.0; 2]);
        // Another profile, and back: muted for both again.
        h.create_profile("Open").unwrap();
        h.write("usb:1.4", "mic.mute", 0.0).unwrap();
        assert_eq!(both(&h), [0.0; 2]);
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert_eq!(both(&h), [1.0; 2]);
        // Neither unplugging one, nor one coming back or arriving for the
        // first time with its own "not muted", unmutes anything.
        h.usb_gone("usb:1.4");
        assert_eq!(h.read("usb:1.5", "mic.mute"), Ok(1.0));
        h.usb_found(DeviceInfo { serial: "A".into(), ..real("1.4", DeviceKind::Mic) }, Some(mic_settings()));
        assert_eq!(both(&h), [1.0; 2]);
        h.usb_found(DeviceInfo { serial: "C".into(), ..real("1.6", DeviceKind::Mic) }, Some(mic_settings()));
        assert_eq!(h.read("usb:1.6", "mic.mute"), Ok(1.0));
        assert_eq!(both(&h), [1.0; 2]);
    }

    #[test]
    fn a_mic_first_met_unmuted_is_never_unmuted_by_itself() {
        // The Studio arrives after the Mic, both not muted.
        let start = || {
            let mut h = Hub::default();
            h.usb_found(DeviceInfo { serial: "A".into(), ..real("1.4", DeviceKind::Mic) }, Some(mic_settings()));
            h.usb_found(studio(), Some(studio_settings()));
            h
        };
        fn studio() -> DeviceInfo {
            DeviceInfo { serial: "S".into(), ..real("1.5", DeviceKind::Studio) }
        }
        fn studio_settings() -> DeviceSettings {
            crate::beacn_model::default_settings(DeviceKind::Studio, beacn_lib::version::VersionNumber(1, 3, 2, 40))
        }
        let muted = |h: &Hub, id: &str| h.read(id, "mic.mute").unwrap();

        // Muted while the Studio is away: it comes back muted, and stays so
        // when the Mic goes.
        let mut h = start();
        h.usb_gone("usb:1.5");
        h.write("usb:1.4", "mic.mute", 1.0).unwrap();
        h.usb_found(studio(), Some(studio_settings()));
        assert_eq!(muted(&h, "usb:1.5"), 1.0);
        h.usb_gone("usb:1.4");
        h.usb_sent("usb:1.5", vec![]);
        assert_eq!(muted(&h, "usb:1.5"), 1.0);

        // A muted profile, one that isn't, and then any other change.
        let mut h = start();
        h.create_profile("P2").unwrap();
        h.usb_gone("usb:1.4");
        h.write("usb:1.5", "mic.mute", 1.0).unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert_eq!(muted(&h, "usb:1.5"), 0.0, "that profile isn't muted, and it was picked by hand");
        h.switch_profile("P2").unwrap();
        assert_eq!(muted(&h, "usb:1.5"), 1.0);
        h.write("usb:1.5", "mic.gain", 9.0).unwrap();
        h.usb_sent("usb:1.5", vec![]);
        assert_eq!(muted(&h, "usb:1.5"), 1.0);
    }

    #[test]
    fn two_mics_met_the_wrong_way_round_can_change_places() {
        let mut h = two_mics();
        h.write("usb:1.4", "mic.gain", 5.0).unwrap();
        h.write("usb:1.5", "mic.gain", 15.0).unwrap();
        let gains = |h: &Hub| ["usb:1.4", "usb:1.5"].map(|i| h.read(i, "mic.gain").unwrap());
        assert!(!h.make_first("usb:1.4") && !h.make_first("usb:9"));
        let offered = |h: &Hub| serde_json::from_str::<Value>(&h.devices_json()).unwrap().as_array().unwrap().iter().map(|d| d["swap"] == true).collect::<Vec<_>>();
        assert_eq!(offered(&h), [false, true]);
        assert!(h.make_first("usb:1.5"));
        assert_eq!(gains(&h), [15.0, 5.0]);
        assert_eq!(h.shown_profiles().active().values(DeviceKind::Mic).iter().find(|(k, _)| k == "mic.gain").unwrap().1, 5.0, "the profile itself is as it was");
        // It lasts, and isn't offered with only one of them here.
        h.usb_gone("usb:1.5");
        assert_eq!(offered(&h), [false]);
        h.usb_gone("usb:1.4");
        h.usb_found(DeviceInfo { serial: "A".into(), ..real("1.4", DeviceKind::Mic) }, Some(mic_settings()));
        h.usb_found(DeviceInfo { serial: "B".into(), ..real("1.5", DeviceKind::Mic) }, Some(mic_settings()));
        assert_eq!(gains(&h), [15.0, 5.0]);
        // Headphones rise gently after a swap, never at once.
        h.write("usb:1.4", "headphones.level", -60.0).unwrap();
        settle(&mut h);
        h.write("usb:1.5", "headphones.level", -10.0).unwrap();
        settle(&mut h);
        assert!(h.make_first("usb:1.4"));
        assert!(h.ramping() && h.read("usb:1.4", "headphones.level").unwrap() < -40.0);
    }

    #[test]
    fn a_second_mic_never_gets_the_first_ones_settings_and_says_which_it_is() {
        let mut h = Hub::default();
        let titles = |h: &Hub| -> Vec<String> {
            let v: Value = serde_json::from_str(&h.devices_json()).unwrap();
            v.as_array().unwrap().iter().map(|d| d["title"].as_str().unwrap().to_string()).collect()
        };
        h.usb_found(DeviceInfo { serial: "A".into(), ..real("1.4", DeviceKind::Mic) }, Some(mic_settings()));
        assert_eq!(titles(&h), ["Beacn Mic"]);
        h.write("usb:1.4", "mic.gain", 3.0).unwrap();
        h.usb_found(DeviceInfo { serial: "B".into(), ..real("1.5", DeviceKind::Mic) }, Some(mic_settings()));
        assert_ne!(h.read("usb:1.5", "mic.gain").unwrap(), 3.0);
        assert_eq!(titles(&h), ["Beacn Mic 1", "Beacn Mic 2"]);
        // Look again changes neither.
        h.usb_found(DeviceInfo { serial: "A".into(), ..real("1.4", DeviceKind::Mic) }, Some(mic_settings()));
        assert_eq!(titles(&h), ["Beacn Mic 1", "Beacn Mic 2"]);
        // One that can't be opened (no serial) doesn't mix them up.
        h.usb_found(DeviceInfo { serial: String::new(), problem: Some("busy".into()), ..real("1.6", DeviceKind::Mic) }, None);
        assert_eq!(titles(&h), ["Beacn Mic 1", "Beacn Mic 2", "Beacn Mic"]);
        h.usb_gone("usb:1.4");
        h.usb_gone("usb:1.6");
        assert_eq!(titles(&h), ["Beacn Mic 2"]);
    }

    #[test]
    fn two_pretend_mics_have_their_own_settings_too() {
        let mut h = Hub::default();
        h.set_demo(true);
        let first = h.devices().iter().find(|d| d.kind == DeviceKind::Mic).unwrap().id.clone();
        let second = h.demo_mut().unwrap().plug(DeviceKind::Mic);
        h.write(&second, "mic.gain", 4.0).unwrap();
        h.write(&first, "mic.gain", 9.0).unwrap();
        h.switch_profile("Quiet work").unwrap();
        h.switch_profile("Evening stream").unwrap();
        assert_eq!((h.read(&first, "mic.gain").unwrap(), h.read(&second, "mic.gain").unwrap()), (9.0, 4.0));
    }

    fn two_studio_hub() -> Hub {
        let mut h = studio_hub();
        h.usb_found(real("1-2", DeviceKind::Studio), Some(crate::beacn_model::default_settings(DeviceKind::Studio, beacn_lib::version::VersionNumber(1, 3, 2, 40))));
        h
    }

    /// Two Studios both off, a profile that wants phantom on, switched to.
    fn two_studios_asking() -> Hub {
        let mut h = two_studio_hub();
        h.write("usb:1-1", "studio.phantom", 1.0).unwrap();
        h.write("usb:1-2", "studio.phantom", 1.0).unwrap();
        h.create_profile("Condenser").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "studio.phantom", 0.0).unwrap();
        h.write("usb:1-2", "studio.phantom", 0.0).unwrap();
        h.switch_profile("Condenser").unwrap();
        h
    }

    #[test]
    fn phantom_question_covers_every_studio() {
        let mut h = two_studios_asking();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(0.0));
        assert_eq!(h.read("usb:1-2", "studio.phantom"), Ok(0.0));
        assert_eq!(h.phantom_question(), Some("Condenser"));
        // While the question shows, neither device's answer writes phantom
        // off into the profile.
        h.usb_sent("usb:1-1", vec![]);
        h.usb_sent("usb:1-2", vec![]);
        let kept = h.shown_profiles().active().values(DeviceKind::Studio);
        assert!(kept.contains(&("studio.phantom".into(), 1.0)), "{kept:?}");
        // One yes turns both on.
        h.answer_phantom(true).unwrap();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(1.0));
        assert_eq!(h.read("usb:1-2", "studio.phantom"), Ok(1.0));
        assert_eq!(h.phantom_question(), None);
    }

    #[test]
    fn phantom_by_hand_on_one_studio_leaves_the_other_asking() {
        let mut h = two_studios_asking();
        h.write("usb:1-1", "studio.phantom", 1.0).unwrap();
        assert_eq!(h.phantom_question(), Some("Condenser"), "the second Studio still waits");
        // Its snapshot still leaves phantom out.
        h.usb_sent("usb:1-2", vec![]);
        let kept = h.shown_profiles().active().values(DeviceKind::Studio);
        assert!(kept.contains(&("studio.phantom".into(), 1.0)), "{kept:?}");
        h.write("usb:1-2", "studio.phantom", 1.0).unwrap();
        assert_eq!(h.phantom_question(), None);
        // A late "Leave it off" changes neither.
        h.answer_phantom(false).unwrap();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(1.0));
        assert_eq!(h.read("usb:1-2", "studio.phantom"), Ok(1.0));
    }

    #[test]
    fn look_again_keeps_the_phantom_question_and_the_profile() {
        let mut h = two_studios_asking();
        let st = h.scan.settings.get("usb:1-1").cloned();
        h.usb_found(real("1-1", DeviceKind::Studio), st);
        assert_eq!(h.phantom_question(), Some("Condenser"));
        let kept = h.shown_profiles().active().values(DeviceKind::Studio);
        assert!(kept.contains(&("studio.phantom".into(), 1.0)), "{kept:?}");
        h.answer_phantom(true).unwrap();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(1.0));
    }

    #[test]
    fn leaving_phantom_off_covers_every_studio() {
        let mut h = two_studios_asking();
        h.answer_phantom(false).unwrap();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(0.0));
        assert_eq!(h.read("usb:1-2", "studio.phantom"), Ok(0.0));
        assert_eq!(h.phantom_question(), None);
        let kept = h.shown_profiles().active().values(DeviceKind::Studio);
        assert!(kept.contains(&("studio.phantom".into(), 0.0)), "{kept:?}");
    }

    #[test]
    fn stopping_one_devices_rise_leaves_the_others() {
        let mut h = studio_hub();
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_settings()));
        assert!(h.read("usb:1-2", "headphones.level").is_ok(), "the Mic has headphones too");
        h.write("usb:1-1", "headphones.level", -6.0).unwrap();
        h.write("usb:1-2", "headphones.level", -6.0).unwrap();
        h.create_profile("Loud").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "headphones.level", -40.0).unwrap();
        h.write("usb:1-2", "headphones.level", -40.0).unwrap();
        settle(&mut h);
        h.switch_profile("Loud").unwrap();
        assert!(h.ramping());
        // The person turns the Studio's volume by hand.
        h.stop_ramp("usb:1-1", "headphones.level");
        h.write("usb:1-1", "headphones.level", -30.0).unwrap();
        let mut steps = 0;
        while step(&mut h) {
            steps += 1;
            assert!(steps < 100);
        }
        assert_eq!(h.read("usb:1-1", "headphones.level"), Ok(-30.0));
        assert_eq!(h.read("usb:1-2", "headphones.level"), Ok(-6.0), "the Mic still gets there");
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("headphones.level".into(), -6.0)));
    }

    #[test]
    fn phantom_turned_on_by_hand_answers_the_question() {
        let mut h = studio_hub();
        h.write("usb:1-1", "studio.phantom", 1.0).unwrap();
        h.create_profile("Condenser").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        h.write("usb:1-1", "studio.phantom", 0.0).unwrap();
        h.switch_profile("Condenser").unwrap();
        assert_eq!(h.phantom_question(), Some("Condenser"));
        h.write("usb:1-1", "studio.phantom", 1.0).unwrap();
        assert_eq!(h.phantom_question(), None);
        // A late "Leave it off" can't turn it off again.
        h.answer_phantom(false).unwrap();
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(1.0));
    }

    #[test]
    fn demo_profiles_only_touch_pretend_devices() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        let before = h.read("usb:1-1", "mic.gain").unwrap();
        let _ = h.take_outbox();
        h.set_demo(true);
        assert_eq!(h.shown_profiles().names(), vec!["Evening stream", "Quiet work", "Game night"]);
        let pretend = h.devices().into_iter().find(|d| d.pretend && d.kind == DeviceKind::Mic).unwrap();
        assert_eq!(h.read(&pretend.id, "mic.gain"), Ok(14.0), "the pretend devices start as they are");
        h.switch_profile("Game night").unwrap();
        assert_eq!(h.read(&pretend.id, "mic.gain"), Ok(16.0));
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(before), "real gear isn't touched");
        assert!(h.take_outbox().is_empty());
        // Pretend changes stay out of the person's own profiles.
        h.write(&pretend.id, "mic.gain", 10.0).unwrap();
        h.set_demo(false);
        assert_eq!(h.shown_profiles().names(), vec![crate::profiles::FIRST_PROFILE]);
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("mic.gain".into(), before)));
    }

    #[test]
    fn a_device_with_a_problem_is_left_alone() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 15.0).unwrap();
        let _ = h.take_outbox();
        let mut busy = real("1-2", DeviceKind::Mic);
        busy.problem = Some("busy".into());
        h.usb_found(busy, None);
        assert!(h.take_outbox().is_empty());
    }

    #[test]
    fn a_change_made_while_look_again_reads_is_kept() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.write("usb:1-1", "mic.gain", 18.0).unwrap();
        let out = h.take_outbox();
        // Look again's read saw the old gain.
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        let gain = |h: &Hub| h.shown_profiles().active().values(DeviceKind::Mic).into_iter().find(|(k, _)| k == "mic.gain").map(|(_, v)| v);
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(18.0));
        assert_eq!(gain(&h), Some(18.0));
        assert!(h.take_outbox().is_empty(), "nothing extra is sent");
        h.usb_sent("usb:1-1", vec![answer(&out[0])]);
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(18.0));
        assert_eq!(gain(&h), Some(18.0));
    }

    #[test]
    fn a_profile_switch_while_look_again_reads_is_kept() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.create_profile("Game night").unwrap();
        h.write("usb:1-1", "mic.gain", 18.0).unwrap();
        h.write("usb:1-1", "compressor.on", 0.0).unwrap();
        let _ = h.take_outbox();
        h.switch_profile("My settings").unwrap();
        let _ = h.take_outbox();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.switch_profile("Game night").unwrap();
        let out = h.take_outbox();
        // The two, and "Hear your mic" going down first.
        assert_eq!(out.iter().map(|o| o.change.key.as_str()).filter(|k| *k != MONITOR).count(), 2);
        assert_eq!(out[0].change.key, MONITOR);
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        let vals = h.shown_profiles().active().values(DeviceKind::Mic);
        assert!(vals.contains(&("mic.gain".into(), 18.0)), "{vals:?}");
        assert!(vals.contains(&("compressor.on".into(), 0.0)), "{vals:?}");
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(18.0));
    }

    #[test]
    fn phantom_turned_on_while_look_again_reads_shows_on() {
        let fw = beacn_lib::version::VersionNumber(1, 3, 0, 12);
        let mut h = Hub::default();
        let mut on = crate::beacn_model::default_settings(DeviceKind::Studio, fw);
        on.record(&crate::beacn_model::set_message(&on, "studio.phantom", 1.0).unwrap());
        h.usb_found(real("1-1", DeviceKind::Studio), Some(on));
        h.usb_gone("usb:1-1");
        let off = crate::beacn_model::default_settings(DeviceKind::Studio, fw);
        h.usb_found(real("1-1", DeviceKind::Studio), Some(off.clone()));
        assert!(h.phantom_question().is_some());
        h.answer_phantom(true).unwrap();
        let out = h.take_outbox();
        h.usb_found(real("1-1", DeviceKind::Studio), Some(off));
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(1.0), "48 V is on its way, not off");
        h.usb_sent("usb:1-1", vec![answer(&out[0])]);
        assert_eq!(h.read("usb:1-1", "studio.phantom"), Ok(1.0));
        assert!(h.shown_profiles().active().values(DeviceKind::Studio).contains(&("studio.phantom".into(), 1.0)));
        assert_eq!(h.phantom_question(), None);
    }

    #[test]
    fn a_setting_first_read_by_look_again_gets_the_profile_value() {
        let mut h = Hub::default();
        let mut st = mic_settings();
        st.record(&crate::beacn_model::set_message(&st, "compressor.threshold", -30.0).unwrap());
        h.usb_found(real("1-1", DeviceKind::Mic), Some(st));
        h.usb_gone("usb:1-1");
        // Plugged in again, but the threshold wasn't read.
        let mut partial = mic_settings();
        partial.values.retain(|p, _| !p.starts_with("Compressor.Threshold"));
        partial.missing = 1;
        h.usb_found(real("1-1", DeviceKind::Mic), Some(partial));
        let _ = h.take_outbox();
        assert!(h.read("usb:1-1", "compressor.threshold").is_err());
        // Look again reads it (at the device's default).
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(h.read("usb:1-1", "compressor.threshold"), Ok(-30.0));
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("compressor.threshold".into(), -30.0)));
        let out = h.take_outbox();
        assert_eq!(out.len(), 1, "only the newly read setting is sent");
        // Settings that were already shown keep what the device holds.
        let mut moved = mic_settings();
        moved.record(&crate::beacn_model::set_message(&moved, "compressor.threshold", -30.0).unwrap());
        moved.record(&crate::beacn_model::set_message(&moved, "mic.gain", 5.0).unwrap());
        h.usb_sent("usb:1-1", vec![answer(&out[0])]);
        h.usb_found(real("1-1", DeviceKind::Mic), Some(moved));
        assert_eq!(h.read("usb:1-1", "mic.gain"), Ok(5.0));
        assert!(h.take_outbox().is_empty());
    }

    // ---- Hearing safety ----

    fn mic_hub() -> Hub {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h
    }

    fn gains(h: &Hub, band: usize) -> (f64, f64) {
        let g = |left| h.read("usb:1-1", &hearing::ear_key(left, band, "gain")).unwrap();
        (g(true), g(false))
    }

    #[test]
    fn a_big_headphone_boost_by_hand_is_worth_a_note() {
        let mut h = mic_hub();
        assert_eq!(h.write_by_hand("usb:1-1", "headphones.eq.left.band3.gain", 6.0), Ok(None));
        assert_eq!(h.write_by_hand("usb:1-1", "headphones.eq.left.band3.gain", 7.0), Ok(Some(EarNote::Boost)));
        assert_eq!(h.write_by_hand("usb:1-1", "headphones.eq.left.band3.gain", 6.5), Ok(None), "going down is fine");
        assert_eq!(h.write_by_hand("usb:1-1", "eq.band3.gain", 12.0), Ok(None), "the mic's EQ isn't in the headphones");
    }

    #[test]
    fn ears_with_their_own_eq_stay_within_four_db() {
        let mut h = mic_hub();
        // One EQ for both ears: nothing to keep together.
        h.write_by_hand("usb:1-1", "headphones.eq.left.band3.gain", 6.0).unwrap();
        assert_eq!(gains(&h, 3), (6.0, 0.0));
        // An EQ each: brought together at once, left leading.
        assert_eq!(h.write_by_hand("usb:1-1", hearing::LINKED, 0.0), Ok(Some(EarNote::Gap)));
        assert_eq!(gains(&h, 3), (6.0, 2.0));
        assert_eq!(h.write_by_hand("usb:1-1", "headphones.eq.right.band3.gain", -5.0), Ok(Some(EarNote::Gap)));
        assert_eq!(gains(&h, 3), (-1.0, -5.0), "the ear just changed leads");
        assert_eq!(h.write_by_hand("usb:1-1", "headphones.eq.right.band3.gain", -2.0), Ok(None));
        // A band that's off can't follow, so the other one is held back.
        h.write_by_hand("usb:1-1", "headphones.eq.right.band4.on", 0.0).unwrap();
        assert_eq!(h.write_by_hand("usb:1-1", "headphones.eq.left.band4.gain", 12.0), Ok(Some(EarNote::Gap)));
        assert_eq!(gains(&h, 4), (4.0, 0.0));
        // Turning a band off counts as well.
        h.write_by_hand("usb:1-1", "headphones.eq.left.band5.gain", 8.0).unwrap();
        assert_eq!(gains(&h, 5), (8.0, 4.0));
        assert_eq!(h.write_by_hand("usb:1-1", "headphones.eq.right.band5.on", 0.0), Ok(Some(EarNote::Gap)));
        assert_eq!(gains(&h, 5).0, 4.0);
        // What the profile keeps is what the device has.
        assert!(h.shown_profiles().active().values(DeviceKind::Mic).contains(&("headphones.eq.left.band5.gain".into(), 4.0)));
    }

    #[test]
    fn a_profile_raises_the_headphone_eq_gently_and_keeps_the_ears_together() {
        let mut h = mic_hub();
        h.write("usb:1-1", hearing::LINKED, 0.0).unwrap();
        h.write("usb:1-1", "headphones.eq.left.band3.gain", 11.0).unwrap();
        h.write("usb:1-1", "headphones.eq.right.band3.gain", 9.0).unwrap();
        h.create_profile("Flat").unwrap();
        h.reset_group("usb:1-1", "headphones.eq").unwrap();
        assert_eq!(gains(&h, 3), (0.0, 0.0), "quieter at once");
        h.write("usb:1-1", hearing::LINKED, 0.0).unwrap();
        h.write("usb:1-1", "headphones.eq.right.band3.gain", -4.0).unwrap();
        settle(&mut h);
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert_eq!(gains(&h, 3), (3.0, -1.0));
        assert!(h.step_ramp());
        assert_eq!(gains(&h, 3), (3.0, -1.0), "the next step waits for the device");
        let mut last = gains(&h, 3);
        while step(&mut h) {
            let now = gains(&h, 3);
            assert!(now.0 - last.0 <= RAMP_STEP_DB + 1e-9 && now.1 - last.1 <= RAMP_STEP_DB + 1e-9, "{last:?} to {now:?}");
            last = now;
        }
        assert_eq!(gains(&h, 3), (11.0, 9.0));
        // A profile with the ears far apart (from an older version, or
        // written by hand) is brought together once it's on.
        h.create_profile("Lopsided").unwrap();
        h.shown_profiles_mut().record(DeviceKind::Mic, "headphones.eq.right.band3.gain", -9.0);
        h.switch_profile("Lopsided").unwrap();
        while step(&mut h) {}
        assert_eq!(gains(&h, 3), (11.0, 7.0));
    }

    /// How loud each pitch is in each ear: the volume, and what the EQ adds.
    fn loudness(h: &Hub, id: &str) -> Vec<f64> {
        let level = h.read(id, LEVEL).unwrap();
        // The right ear plays the left one's EQ while they share one.
        let linked = h.read(id, hearing::LINKED) == Ok(1.0);
        [true, false]
            .into_iter()
            .flat_map(|left| {
                let left = left || linked;
                let bands: Vec<(bool, Band)> = (1..=crate::schema::EQ_BANDS)
                    .map(|n| {
                        let get = |what| h.read(id, &hearing::ear_key(left, n, what)).unwrap();
                        (get("on") > 0.5, Band { shape: get("type"), freq: get("freq"), gain: get("gain"), q: get("q") })
                    })
                    .collect();
                ear_tuning::PITCHES.map(|f| level + ear_tuning::eq_db(&bands, f))
            })
            .collect()
    }

    /// Whatever a profile changes, the headphones never get much louder in
    /// one go. A pitch the EQ was cutting out may come in at once, but no
    /// louder than the loudest one was before, or well under the volume.
    #[test]
    fn no_profile_makes_headphones_jump() {
        let id = "usb:1-1";
        let mut seed = 20_261_223u64;
        let mut random = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..10 {
            let mut h = mic_hub();
            h.create_profile("Other").unwrap();
            for left in [true, false] {
                for band in 1..=crate::schema::EQ_BANDS {
                    if random(2) == 0 {
                        let mut set = |what, v| h.shown_profiles_mut().record(DeviceKind::Mic, &hearing::ear_key(left, band, what), v);
                        set("on", random(2) as f64);
                        set("type", random(6) as f64);
                        set("gain", random(25) as f64 - 12.0);
                    }
                }
            }
            h.shown_profiles_mut().record(DeviceKind::Mic, hearing::LINKED, random(2) as f64);
            h.shown_profiles_mut().record(DeviceKind::Mic, LEVEL, -(random(40) as f64));
            for name in ["Other", crate::profiles::FIRST_PROFILE, "Other"] {
                // What the device plays, message by message.
                settle(&mut h);
                while step(&mut h) {}
                let mut heard = loudness(&h, id);
                let top = heard.iter().copied().fold(h.read(id, LEVEL).unwrap() - 10.0, f64::max);
                h.switch_profile(name).unwrap();
                loop {
                    settle(&mut h);
                    let now = loudness(&h, id);
                    for (n, was) in now.iter().zip(&heard) {
                        // Three neighbouring bands may each take a step.
                        assert!(n - was <= 9.0 || *n <= top + 0.1, "{name}: {was} to {n}, before {top}");
                    }
                    heard = now;
                    if !h.step_ramp() {
                        break;
                    }
                }
                settle(&mut h);
            }
        }
    }

    #[test]
    fn a_reset_dips_before_it_changes_the_headphone_type() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        h.write(id, "headphones.type", 3.0).unwrap();
        settle(&mut h);
        h.reset_group(id, "headphones").unwrap();
        let out = h.take_outbox();
        assert_eq!(out[0].change.key, LEVEL);
        assert!(h.read(id, LEVEL).unwrap() <= -44.0);
        for o in &out {
            h.usb_sent(&o.id, vec![answer(o)]);
        }
        let_rise(&mut h);
        assert_eq!((h.read(id, LEVEL), h.read(id, "headphones.type")), (Ok(-20.0), Ok(1.0)));
    }

    #[test]
    fn a_profile_brings_your_own_voice_back_gently() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        h.write(id, MONITOR, -10.0).unwrap();
        h.write(id, "mic.gain", 20.0).unwrap();
        settle(&mut h);
        h.create_profile("Soft").unwrap();
        h.write(id, "mic.gain", 3.0).unwrap();
        settle(&mut h);
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        let out = h.take_outbox();
        assert_eq!(out[0].change.key, MONITOR);
        assert_eq!(h.read(id, MONITOR), Ok(-34.0));
        for o in &out {
            h.usb_sent(&o.id, vec![answer(o)]);
        }
        let_rise(&mut h);
        assert_eq!(h.read(id, MONITOR), Ok(-10.0));
        // Not hearing the mic: nothing to turn down.
        h.write(id, MONITOR, -100.0).unwrap();
        settle(&mut h);
        h.switch_profile("Soft").unwrap();
        settle(&mut h);
        assert!(!h.step_ramp() || h.read(id, MONITOR).unwrap() > -100.0);
    }

    /// A typed gain (or its default) is one big step: the person's own voice
    /// in their headphones is turned down for it, as for a profile.
    #[test]
    fn a_typed_gain_never_makes_your_own_voice_jump() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        h.write(id, "mic.gain", 3.0).unwrap();
        h.write(id, MONITOR, -10.0).unwrap();
        settle(&mut h);
        h.ease_back(id, "mic.gain", 20.0).unwrap();
        let out = h.take_outbox();
        assert_eq!(out[0].change.key, MONITOR);
        assert_eq!(h.read(id, MONITOR), Ok(-34.0));
        for o in &out {
            h.usb_sent(&o.id, vec![answer(o)]);
        }
        let_rise(&mut h);
        assert_eq!((h.read(id, "mic.gain"), h.read(id, MONITOR)), (Ok(20.0), Ok(-10.0)));
        assert!(h.ease_back(id, "mic.gain", 90.0).is_err(), "out of range is still refused");
    }

    /// Undo gives the person their own voice settings, however often a
    /// starting point was pressed, and only those.
    #[test]
    fn a_starting_point_can_always_be_undone() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        h.write(id, "compressor.threshold", -5.0).unwrap();
        h.write(id, "mic.gain", 9.0).unwrap();
        settle(&mut h);
        assert!(!h.can_undo_start_point(id));
        assert!(h.use_start_point(id, "lantern"));
        settle(&mut h);
        assert_eq!(h.read(id, "mic.gain"), Ok(16.0));
        // Pressed again, also after a change by hand.
        assert!(h.use_start_point(id, "lantern"));
        h.write(id, "mic.gain", 12.0).unwrap();
        settle(&mut h);
        assert!(h.use_start_point(id, "lantern"));
        h.write(id, LEVEL, -50.0).unwrap();
        settle(&mut h);
        assert!(h.undo_start_point(id));
        settle(&mut h);
        assert_eq!((h.read(id, "mic.gain"), h.read(id, "compressor.threshold")), (Ok(9.0), Ok(-5.0)));
        assert_eq!(h.read(id, LEVEL), Ok(-50.0), "the headphones aren't the voice's to undo");
        assert!(!h.can_undo_start_point(id) && !h.undo_start_point(id));
        // Another profile: nothing of the one before to put on it.
        assert!(h.use_start_point(id, "lantern"));
        settle(&mut h);
        h.create_profile("Other").unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert!(!h.can_undo_start_point(id));
    }

    /// The listening test turns things off for a while; the profile keeps
    /// how they were, also through an unplug or a crash.
    #[test]
    fn the_listening_test_gives_everything_back() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        for (k, v) in [("headphones.mono", 1.0), ("headphones.balance", 40.0), (MONITOR, -20.0)] {
            h.write(id, k, v).unwrap();
        }
        settle(&mut h);
        let all = |h: &Hub| ["headphones.mono", "headphones.balance", MONITOR].map(|k| h.read(id, k).unwrap());
        let kept = |h: &Hub| {
            let v = h.shown_profiles().active().values(DeviceKind::Mic);
            ["headphones.mono", "headphones.balance", MONITOR].map(|k| v.iter().find(|(x, _)| x == k).unwrap().1)
        };
        h.lend_for_test(id);
        settle(&mut h);
        assert_eq!(all(&h), [0.0, 0.0, -100.0]);
        assert_eq!(kept(&h), [1.0, 40.0, -20.0]);
        // Closing in the middle of it: all of it goes back at once.
        assert_eq!(h.give_back(true), 0, "never during a firmware job");
        assert_eq!(h.give_back(false), 1);
        settle(&mut h);
        assert_eq!((all(&h), h.in_test(id)), ([1.0, 40.0, -20.0], false));
        h.lend_for_test(id);
        settle(&mut h);
        // Unplugged in the middle of it: the device comes back as the test
        // had it, and that isn't settings of its own.
        let held = mic_with(&[("headphones.mono", 0.0), ("headphones.balance", 0.0), (MONITOR, -100.0)]);
        h.usb_gone(id);
        h.usb_found(real("1-1", DeviceKind::Mic), Some(held));
        assert_eq!(h.take_kept(), None, "no profile is made of it");
        let_rise(&mut h);
        assert_eq!(all(&h), [1.0, 40.0, -20.0]);
        h.lend_for_test(id);
        settle(&mut h);
        let_rise(&mut h);
        h.end_test(id);
        settle(&mut h);
        step(&mut h);
        // Another test straight away remembers how it was, not half-way.
        h.lend_for_test(id);
        settle(&mut h);
        assert_eq!(kept(&h), [1.0, 40.0, -20.0]);
        h.end_test(id);
        let_rise(&mut h);
        assert_eq!(all(&h), [1.0, 40.0, -20.0]);
        assert!(!h.in_test(id));
        // Unplugged in the middle: the profile puts it back.
        h.lend_for_test(id);
        settle(&mut h);
        h.usb_gone(id);
        let mut st = mic_settings();
        st.record(&crate::beacn_model::set_message(&st, MONITOR, -100.0).unwrap());
        h.usb_found(real("1-2", DeviceKind::Mic), Some(st));
        let_rise(&mut h);
        assert_eq!(h.read("usb:1-2", MONITOR), Ok(-20.0));
        assert_eq!(h.read("usb:1-2", "headphones.balance"), Ok(40.0));
    }

    /// The mic check changes the mic for a while: the profile never hears
    /// of it before Keep, whatever happens in between.
    #[test]
    fn the_mic_check_is_only_kept_when_asked() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        h.create_profile("Other").unwrap();
        for (k, v) in [("gate.on", 1.0), ("mic.output_gain", 2.0)] {
            h.write(id, k, v).unwrap();
        }
        settle(&mut h);
        let kept = |h: &Hub, k: &str| h.shown_profiles().active().values(DeviceKind::Mic).iter().find(|(x, _)| x == k).unwrap().1;
        h.lend(id, "gate.on", 0.0).unwrap();
        h.lend(id, "mic.output_gain", 5.0).unwrap();
        settle(&mut h);
        assert_eq!((h.read(id, "gate.on"), kept(&h, "gate.on"), kept(&h, "mic.output_gain")), (Ok(0.0), 1.0, 2.0));
        assert_eq!(h.switch_profile(crate::profiles::FIRST_PROFILE), Err(IN_TEST));
        h.end_test(id);
        settle(&mut h);
        assert_eq!((h.read(id, "gate.on"), h.read(id, "mic.output_gain")), (Ok(1.0), Ok(2.0)));
        // Unplugged in the middle: the person's own come back.
        h.lend(id, "gate.on", 0.0).unwrap();
        settle(&mut h);
        h.usb_gone(id);
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_with(&[("gate.on", 0.0)])));
        settle(&mut h);
        assert_eq!((h.read(id, "gate.on"), kept(&h, "gate.on")), (Ok(1.0), 1.0));
        // Kept: now it's theirs.
        h.lend(id, "mic.output_gain", 5.0).unwrap();
        settle(&mut h);
        h.keep_lent(id);
        settle(&mut h);
        assert_eq!((h.read(id, "mic.output_gain"), kept(&h, "mic.output_gain"), h.in_test(id)), (Ok(5.0), 5.0, false));
    }

    #[test]
    fn choosing_no_listening_test_again_leaves_the_eq_alone() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        h.write(id, "headphones.eq.left.band2.freq", 333.0).unwrap();
        settle(&mut h);
        assert!(h.use_tuning(id, 0, 50.0, 50.0));
        assert!(h.take_outbox().is_empty());
        assert_eq!(h.read(id, "headphones.eq.left.band2.freq"), Ok(333.0));
    }

    #[test]
    fn your_own_voice_comes_back_gently_after_a_listening_test() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        h.write_by_hand(id, "headphones.monitor", -100.0).unwrap();
        settle(&mut h);
        h.ease_back(id, "headphones.monitor", -10.0).unwrap();
        assert_eq!(h.read(id, "headphones.monitor"), Ok(-97.0));
        let_rise(&mut h);
        assert_eq!(h.read(id, "headphones.monitor"), Ok(-10.0));
        h.ease_back(id, "headphones.mono", 1.0).unwrap();
        assert_eq!(h.read(id, "headphones.mono"), Ok(1.0));
    }

    #[test]
    fn a_device_that_is_only_read_is_left_as_it_is() {
        let mut st = mic_settings();
        st.values.insert("EQHeadphones.Linked".into(), serde_json::json!(false));
        st.values.insert("EQHeadphones.Gain.Left.Band2".into(), serde_json::json!(10.0));
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(st.clone()));
        assert_eq!(gains(&h, 2), (10.0, 0.0));
        h.usb_found(real("1-1", DeviceKind::Mic), Some(st));
        assert!(h.take_outbox().is_empty(), "reading a device never changes it");
    }

    // ---- Ready-made EQs ----

    fn let_rise(h: &mut Hub) {
        for _ in 0..60 {
            if !step(h) {
                return;
            }
        }
        panic!("the rise never ended");
    }

    #[test]
    fn ready_made_eqs_go_on_are_recognised_and_undo() {
        for which in [For::Voice, For::Headphones] {
            let own = if which == For::Voice { "eq.band3.gain" } else { "headphones.eq.left.band3.gain" };
            for linked in [1.0, 0.0] {
                let mut h = mic_hub();
                let id = "usb:1-1";
                h.write(id, hearing::LINKED, linked).unwrap();
                h.write(id, own, 3.3).unwrap();
                assert_eq!(h.eq_preset(id, which), None, "the person's own");
                assert!(!h.can_undo_eq(id, which));
                for p in which.presets() {
                    assert!(h.use_eq_preset(id, which, p.name));
                    assert_eq!(h.eq_preset(id, which), Some(p.name), "shown at once, while it rises");
                    let_rise(&mut h);
                    assert_eq!(h.eq_preset(id, which), Some(p.name), "and after");
                }
                assert!(h.can_undo_eq(id, which));
                assert!(h.undo_eq(id, which));
                let_rise(&mut h);
                assert_eq!(h.read(id, own), Ok(3.3), "back to the person's own, not the preset before");
                assert_eq!(h.eq_preset(id, which), None);
                assert!(!h.undo_eq(id, which));
                assert!(!h.use_eq_preset(id, which, "No such"));
            }
        }
    }

    #[test]
    fn ready_made_headphone_eqs_work_on_older_firmware_and_not_on_a_mix() {
        let old = beacn_lib::version::VersionNumber(1, 2, 1, 50);
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(crate::beacn_model::default_settings(DeviceKind::Mic, old)));
        h.usb_found(real("1-2", DeviceKind::Mix), None);
        assert!(h.use_eq_preset("usb:1-1", For::Headphones, "More bass"));
        let_rise(&mut h);
        assert_eq!(h.read("usb:1-1", "headphones.eq.bass.amount"), Ok(4.5));
        assert_eq!(h.read("usb:1-1", "headphones.eq.bass.on"), Ok(1.0));
        assert_eq!(h.read("usb:1-1", "headphones.eq.mids.on"), Ok(0.0));
        assert_eq!(h.eq_preset("usb:1-1", For::Headphones), Some("More bass"));
        assert!(!h.use_eq_preset("usb:1-2", For::Headphones, "More bass"));
        assert_eq!(h.eq_preset("usb:1-2", For::Voice), None);
    }

    /// Undo in the other view would replace the EQ made there.
    #[test]
    fn switching_the_view_forgets_the_undo() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        h.write(id, "eq.mode", 1.0).unwrap();
        h.write(id, "eq.band1.gain", 5.0).unwrap();
        h.write(id, "eq.mode", 0.0).unwrap();
        h.write(id, "eq.band1.gain", 2.0).unwrap();
        settle(&mut h);
        let name = For::Voice.presets()[1].name;
        assert!(h.use_eq_preset(id, For::Voice, name) && h.can_undo_eq(id, For::Voice));
        h.write(id, "eq.mode", 0.0).unwrap();
        assert!(h.can_undo_eq(id, For::Voice), "the same view again changes nothing");
        assert!(h.use_start_point(id, "lantern") && h.can_undo_start_point(id));
        h.write(id, "eq.mode", 1.0).unwrap();
        settle(&mut h);
        assert!(!h.can_undo_eq(id, For::Voice) && !h.can_undo_start_point(id));
        assert_eq!(h.read(id, "eq.band1.gain"), Ok(5.0), "the other view's own EQ is as it was");
    }

    #[test]
    fn unplugging_or_switching_profile_forgets_the_undo() {
        let mut h = mic_hub();
        h.write("usb:1-1", "eq.band3.gain", 3.0).unwrap();
        h.use_eq_preset("usb:1-1", For::Voice, "Radio");
        assert!(h.can_undo_eq("usb:1-1", For::Voice));
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert!(!h.can_undo_eq("usb:1-1", For::Voice));
        h.write("usb:1-1", "eq.band3.gain", 3.0).unwrap();
        h.use_eq_preset("usb:1-1", For::Voice, "Warm");
        h.usb_gone("usb:1-1");
        assert!(!h.can_undo_eq("usb:1-1", For::Voice));
    }

    #[test]
    fn going_back_to_a_snapshot_changes_the_device_with_the_same_care() {
        let mut h = mic_hub();
        let id = "usb:1-1";
        h.write(id, "headphones.level", -10.0).unwrap();
        h.write(id, "mic.gain", 15.0).unwrap();
        h.take_snapshot("Nice").unwrap();
        h.write(id, "headphones.level", -40.0).unwrap();
        h.write(id, "mic.gain", 5.0).unwrap();
        settle(&mut h);
        h.go_back("Nice").unwrap();
        assert_eq!(h.read(id, "mic.gain"), Ok(15.0));
        assert_eq!(h.read(id, "headphones.level"), Ok(-40.0 + RAMP_STEP_DB), "never a jump");
        let_rise(&mut h);
        assert_eq!(h.read(id, "headphones.level"), Ok(-10.0));
        h.go_back(crate::profiles::BEFORE_GOING_BACK).unwrap();
        assert_eq!(h.read(id, "headphones.level"), Ok(-40.0));
        assert_eq!(h.go_back("Nope"), Err(crate::profiles::msg::SNAPSHOT_GONE));
        h.delete_snapshot("Nice").unwrap();
    }

    // ---- Tuned to the person's ears ----

    /// Someone who hears high sounds less well in the right ear.
    fn uneven_ears() -> [ear_tuning::Ear; 2] {
        let l = [Some(-60.0), Some(-73.0), Some(-79.5), Some(-85.0), Some(-86.0), Some(-81.0), Some(-73.0)];
        let mut r = l;
        r[5] = Some(-69.0);
        r[6] = Some(-55.0);
        [l, r]
    }

    fn all_gains(h: &Hub) -> Vec<(f64, f64)> {
        (1..=9).map(|b| gains(h, b)).collect()
    }

    #[test]
    fn a_tuning_goes_on_top_of_the_eq_and_comes_off_again() {
        let id = "usb:1-1";
        let mut h = mic_hub();
        h.use_eq_preset(id, For::Headphones, "More bass");
        let_rise(&mut h);
        let plain = all_gains(&h);
        let t = h.tunings_mut(id).add("Me", uneven_ears(), 1, 77).unwrap();
        assert!(h.use_tuning(id, t, 100.0, 100.0));
        let_rise(&mut h);
        let tuned = all_gains(&h);
        assert!(tuned[7].1 > plain[7].1 + 3.0, "the right ear gets more highs: {tuned:?}");
        assert!(tuned.iter().all(|(l, r)| (l - r).abs() <= hearing::EAR_GAP_DB + 1e-9));
        assert_eq!(h.read(id, hearing::LINKED), Ok(0.0), "an EQ for each ear");
        assert_eq!(h.eq_preset(id, For::Headphones), Some("More bass"), "still More bass underneath");
        // Another ready-made EQ keeps the tuning on top.
        assert!(h.use_eq_preset(id, For::Headphones, "Flat"));
        let_rise(&mut h);
        assert!(gains(&h, 8).1 > 3.0);
        assert_eq!(h.eq_preset(id, For::Headphones), Some("Flat"));
        // Less of it, for the high sounds only.
        assert!(h.use_tuning(id, t, 100.0, 0.0));
        assert_eq!(gains(&h, 8), (0.0, 0.0));
        // Off: exactly the EQ under it, for both ears together.
        assert!(h.use_tuning(id, 0, 100.0, 0.0));
        let_rise(&mut h);
        assert!(all_gains(&h).iter().all(|g| *g == (0.0, 0.0)));
        assert_eq!(h.read(id, hearing::LINKED), Ok(1.0));
        assert!(!h.use_tuning(id, 12345, 50.0, 50.0), "one that isn't there");
    }

    #[test]
    fn a_tuning_keeps_the_shape_of_the_persons_own_eq() {
        let id = "usb:1-1";
        let mut h = mic_hub();
        for (k, v) in [("band4.freq", 700.0), ("band4.gain", -6.0)] {
            for ear in ["left", "right"] {
                h.write(id, &format!("headphones.eq.{ear}.{k}"), v).unwrap();
            }
        }
        let before = h.ear_eq_at_pitches(id);
        let t = h.tunings_mut(id).add("Me", uneven_ears(), 1, 77).unwrap();
        h.use_tuning(id, t, 0.0, 0.0);
        let_rise(&mut h);
        let after = h.ear_eq_at_pitches(id);
        for p in 0..7 {
            assert!((before[0][p] - after[0][p]).abs() < 3.0, "about the same curve: {before:?} {after:?}");
        }
        assert!(h.can_undo_eq(id, For::Headphones));
        h.undo_eq(id, For::Headphones);
        let_rise(&mut h);
        assert_eq!(h.read(id, "headphones.eq.left.band4.freq"), Ok(700.0));
        assert_eq!(h.read(id, "headphones.tuning"), Ok(0.0), "and the tuning is off");
    }

    #[test]
    fn undoing_an_eq_brings_the_shared_ears_back_and_never_a_deleted_test() {
        let id = "usb:1-1";
        let mut h = mic_hub();
        let t = h.tunings_mut(id).add("Me", uneven_ears(), 1, 77).unwrap();
        // The person's own EQ, not a ready-made one.
        h.write(id, &hearing::ear_key(true, 1, "gain"), 2.0).unwrap();
        assert!(h.link_ears(id, true));
        let_rise(&mut h);
        let own = all_gains(&h);
        assert!(h.use_tuning(id, t, 100.0, 100.0));
        let_rise(&mut h);
        assert_eq!(h.read(id, hearing::LINKED), Ok(0.0));
        assert!(h.undo_eq(id, For::Headphones));
        let_rise(&mut h);
        assert_eq!((h.read(id, hearing::LINKED), all_gains(&h)), (Ok(1.0), own), "one EQ for both ears again");
        // Deleted: Undo has nothing of it to bring back.
        assert!(h.use_tuning(id, t, 100.0, 100.0));
        let_rise(&mut h);
        h.delete_tuning(id, t).unwrap();
        let_rise(&mut h);
        h.undo_eq(id, For::Headphones);
        let_rise(&mut h);
        assert_eq!(h.read(id, "headphones.tuning"), Ok(0.0));
    }

    #[test]
    fn a_profile_keeps_its_tuning_and_deleting_one_takes_it_off() {
        let id = "usb:1-1";
        let mut h = mic_hub();
        let t = h.tunings_mut(id).add("Me", uneven_ears(), 1, 77).unwrap();
        h.use_tuning(id, t, 100.0, 100.0);
        let_rise(&mut h);
        let tuned = all_gains(&h);
        h.create_profile("Plain").unwrap();
        h.use_tuning(id, 0, 100.0, 100.0);
        let_rise(&mut h);
        assert!(all_gains(&h).iter().all(|g| *g == (0.0, 0.0)));
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        let_rise(&mut h);
        assert_eq!(all_gains(&h), tuned);
        assert_eq!(h.read(id, "headphones.tuning"), Ok(t as f64));
        // A replug brings it back too.
        h.usb_gone(id);
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        let_rise(&mut h);
        assert_eq!(all_gains(&h), tuned);
        // A deletion that can't be saved changes nothing.
        let dir = std::env::temp_dir().join(format!("lantern-hub-tunings-{}", std::process::id()));
        let file = dir.join("ear-tunings.json");
        std::fs::create_dir_all(file.with_extension("json.saving").join("in the way")).unwrap();
        let kept = std::mem::take(&mut h.tunings);
        h.tunings = kept.at(file.clone());
        assert!(h.delete_tuning(id, t).is_err());
        let_rise(&mut h);
        assert_eq!(all_gains(&h), tuned);
        assert_eq!(h.read(id, "headphones.tuning"), Ok(t as f64));
        std::fs::remove_dir_all(&dir).unwrap();
        h.delete_tuning(id, t).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let_rise(&mut h);
        assert!(all_gains(&h).iter().all(|g| *g == (0.0, 0.0)));
        assert!(h.tunings(id).all().is_empty());
    }

    #[test]
    fn no_tuning_on_older_firmware_and_pretend_devices_keep_their_own() {
        let old = beacn_lib::version::VersionNumber(1, 2, 1, 50);
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(crate::beacn_model::default_settings(DeviceKind::Mic, old)));
        let t = h.tunings_mut("usb:1-1").add("Me", uneven_ears(), 1, 77).unwrap();
        assert!(!h.use_tuning("usb:1-1", t, 50.0, 50.0));
        assert_eq!(h.ear_eq_at_pitches("usb:1-1"), [[0.0; 7]; 2]);
        h.set_demo(true);
        let demo = h.devices().into_iter().find(|d| d.pretend && d.kind == DeviceKind::Mic).unwrap().id;
        assert!(h.tunings(&demo).all().is_empty());
        h.tunings_mut(&demo).add("Pretend", uneven_ears(), 1, 78).unwrap();
        assert_eq!(h.tunings("usb:1-1").all().len(), 1);
        h.set_demo(false);
        h.set_demo(true);
        let demo = h.devices().into_iter().find(|d| d.pretend && d.kind == DeviceKind::Mic).unwrap().id;
        assert!(h.tunings(&demo).all().is_empty(), "gone with demo mode");
    }

    #[test]
    fn device_names_follow_the_serial_and_reach_nothing_else() {
        let mut h = Hub::default();
        h.usb_found(real("1-1", DeviceKind::Mic), Some(mic_settings()));
        h.name_device("usb:1-1", "Desk mic").unwrap();
        let name = |h: &Hub, pretend: bool| {
            let v: serde_json::Value = serde_json::from_str(&h.devices_json()).unwrap();
            v.as_array().unwrap().iter().find(|d| d["demo"] == pretend && d["kind"] == "mic").unwrap()["name"].as_str().unwrap().to_string()
        };
        assert_eq!(name(&h, false), "Desk mic");
        assert!(h.take_outbox().is_empty(), "nothing is sent to the device");
        // Plugged into another port, it's still the same device.
        h.usb_gone("usb:1-1");
        h.usb_found(real("2-4", DeviceKind::Mic), Some(mic_settings()));
        assert_eq!(name(&h, false), "Desk mic");
        // Pretend devices have their own names, gone with demo mode.
        h.set_demo(true);
        let demo = h.devices().into_iter().find(|d| d.pretend && d.kind == DeviceKind::Mic).unwrap().id;
        assert_eq!(name(&h, true), "");
        h.name_device(&demo, "Pretend one").unwrap();
        assert_eq!((name(&h, true).as_str(), name(&h, false).as_str()), ("Pretend one", "Desk mic"));
        h.set_demo(false);
        h.set_demo(true);
        assert_eq!(name(&h, true), "");
        assert!(h.name_device("usb:9-9", "x").is_err());
    }

    #[test]
    fn another_mic_is_a_device_whose_settings_the_profiles_keep() {
        let mut h = Hub::default();
        assert_eq!(h.other_voice(), None);
        h.other_is(Some(("0123456789abcdef", "Razer Barracuda X")));
        assert!(h.current().is_some_and(|d| d.id == OTHER_MIC && d.writable));
        let j: Value = serde_json::from_str(&h.devices_json()).unwrap();
        assert_eq!((j[0]["title"].as_str(), j[0]["kind"].as_str()), (Some("Razer Barracuda X"), Some("other")));
        assert_eq!(h.other_voice(), Some(crate::voice::VoiceSet::default()));
        h.write(OTHER_MIC, "mic.gain", 9.0).unwrap();
        h.write(OTHER_MIC, "gate.on", 1.0).unwrap();
        let set = h.other_voice();
        assert_ne!(set, Some(crate::voice::VoiceSet::default()));
        // Looking for Beacn devices again says nothing about it.
        h.set_scanned(vec![]);
        assert_eq!(h.other_voice(), set);
        // Unplugged and back, or another one: the profile's settings.
        h.other_is(None);
        assert!(h.devices().is_empty() && h.other_voice().is_none());
        h.other_is(Some(("0123456789abcdef", "")));
        assert_eq!(h.other_voice(), set);
        h.other_is(Some(("fedcba9876543210", "")));
        assert_eq!(h.other_voice(), Some(crate::voice::VoiceSet::default()), "another mic starts with settings of its own");
        // Muted: the next one doesn't go live by itself.
        h.write(OTHER_MIC, "mic.mute", 1.0).unwrap();
        h.other_is(Some(("0123456789abcdef", "")));
        assert_eq!((h.other_voice(), h.read(OTHER_MIC, "mic.mute")), (set, Ok(1.0)));
        h.other_is(None);
        h.other_is(Some(("00000000000000aa", "")));
        assert_eq!(h.read(OTHER_MIC, "mic.mute"), Ok(1.0));
        h.write(OTHER_MIC, "mic.mute", 0.0).unwrap();
        h.other_is(None);
        h.other_is(Some(("00000000000000ab", "")));
        assert_eq!(h.read(OTHER_MIC, "mic.mute"), Ok(0.0));
        // Nothing is ever sent to it.
        assert!(h.take_outbox().is_empty());
        // The mute reaches a Beacn mic too, and the other way round.
        h.usb_found(real("1-2", DeviceKind::Mic), Some(mic_settings()));
        h.write(OTHER_MIC, "mic.mute", 1.0).unwrap();
        assert_eq!(h.read("usb:1-2", "mic.mute"), Ok(1.0));
        h.write("usb:1-2", "mic.mute", 0.0).unwrap();
        assert_eq!(h.read(OTHER_MIC, "mic.mute"), Ok(0.0));
    }
}

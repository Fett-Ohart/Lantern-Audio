// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The bridge between the device interface and the Qt window.
//!
//! `DeviceHub` is one shared Qt object (a QML singleton) that every page
//! uses. Pages read settings with `value(key)` and change them with
//! `set_value(key, v)`, always on the device picked with `select(id)`.
//! `revision` goes up after every change, so QML bindings that mention it
//! read fresh values. Real hardware is scanned on a background thread so the
//! window never freezes.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QString, devices_json)]
        #[qproperty(QString, current_id)]
        #[qproperty(QString, current_kind)]
        #[qproperty(bool, current_writable)]
        #[qproperty(bool, scanning)]
        #[qproperty(bool, demo)]
        #[qproperty(i32, revision)]
        #[qproperty(QString, last_error)]
        #[qproperty(QString, notice)]
        #[qproperty(QString, profiles_json)]
        #[qproperty(QString, active_profile)]
        #[qproperty(QString, profile_message)]
        #[qproperty(bool, ramping)]
        #[qproperty(QString, phantom_question)]
        #[qproperty(i32, real_mic_mute)]
        #[qproperty(QString, check_id)]
        #[qproperty(bool, checking)]
        #[qproperty(f64, check_progress)]
        #[qproperty(bool, check_good)]
        #[qproperty(QString, check_summary)]
        #[qproperty(QString, check_report)]
        #[qproperty(QString, second_port_json)]
        /// The Mix and Mix Creates that work now, with their settings
        /// (see `Hub::mixes_json`), for MixDeck.
        #[qproperty(QString, mixes_json)]
        /// How often the devices were looked over after the computer woke.
        #[qproperty(i32, wakes)]
        /// A device's own settings kept as a profile when it came in, once,
        /// as JSON (see src/device_kept.rs); "" when there's nothing to say.
        #[qproperty(QString, kept_json)]
        type DeviceHub = super::DeviceHubRust;

        /// "Check this device" on the picked Mic or Studio: looking only, or
        /// also trying each setting and putting it back.
        #[qinvokable]
        fn check_device(self: Pin<&mut DeviceHub>, try_settings: bool) -> bool;

        /// Stop the check. Settings it was trying are still put back.
        #[qinvokable]
        fn stop_check(self: Pin<&mut DeviceHub>);

        /// A knob turned (`turn`, knob 0 to 3, steps) or a button pressed or
        /// let go (its number, 1 or 0) on a plugged-in Mix or Mix Create.
        #[qsignal]
        fn mix_input(self: Pin<&mut DeviceHub>, id: QString, turn: bool, index: i32, value: i32);

        /// Self-test only: turn a knob or push a button on a simulated Mix.
        #[qinvokable]
        fn sim_mix_input(self: Pin<&mut DeviceHub>, serial: &QString, turn: bool, index: i32, value: i32) -> bool;

        /// Self-test only: what a simulated Mix's screen and lights show, as
        /// JSON.
        #[qinvokable]
        fn sim_mix_state(self: &DeviceHub, serial: &QString) -> QString;

        /// One step of a profile raising headphone volume gently. The window
        /// calls this on a short timer while `ramping` is true.
        #[qinvokable]
        fn step_ramp(self: Pin<&mut DeviceHub>);

        /// The answer to "turn phantom power on for this profile?".
        #[qinvokable]
        fn answer_phantom(self: Pin<&mut DeviceHub>, on: bool);

        /// Look for connected devices again.
        #[qinvokable]
        fn refresh(self: Pin<&mut DeviceHub>);

        /// Ask the picked Studio again which apps on the computer on its
        /// second port are playing. The answer updates `second_port_json`.
        #[qinvokable]
        fn check_second_port(self: Pin<&mut DeviceHub>);

        /// Move an app on the picked Studio's second computer (by the name
        /// shown) to a channel: 0 main, 1 to 4 Link 1 to 4. False with
        /// `last_error` when it can't be. Experimental.
        #[qinvokable]
        fn move_port_app(self: Pin<&mut DeviceHub>, name: &QString, channel: i32) -> bool;

        /// Turn demo mode (pretend devices) on or off.
        #[qinvokable]
        fn set_demo_mode(self: Pin<&mut DeviceHub>, on: bool);

        /// Show this device on the device pages.
        #[qinvokable]
        fn select(self: Pin<&mut DeviceHub>, id: &QString) -> bool;

        /// Current value of a setting on the picked device (0 if it can't be read).
        #[qinvokable]
        fn value(self: &DeviceHub, key: &QString) -> f64;

        /// True when the picked device has this setting and it can be read.
        #[qinvokable]
        fn has(self: &DeviceHub, key: &QString) -> bool;

        /// Change a setting on the picked device. Returns false and sets
        /// `last_error` if the device refused it.
        #[qinvokable]
        fn set_value(self: Pin<&mut DeviceHub>, key: &QString, value: f64) -> bool;

        /// Mute (1), unmute (0) or toggle (-1) every mic of the person that's plugged
        /// in, whichever device the pages show; pretend ones in demo mode
        /// when there's no real one. Returns 1 for muted now, 0 for not, or
        /// -1 when there's no mic to mute (or it didn't take it).
        #[qinvokable]
        fn mute_mics(self: Pin<&mut DeviceHub>, how: i32) -> i32;

        /// The mixer's mic when it isn't Beacn's, from `SoundHub.other_mic`
        /// (empty while there's none): it's a device here from then on.
        #[qinvokable]
        fn other_mic_is(self: Pin<&mut DeviceHub>, json: &QString);

        /// The voice work that mic is to have, for `SoundHub.set_voice`
        /// (empty while there's none).
        #[qinvokable]
        fn other_voice(self: &DeviceHub) -> QString;

        /// Put a setting back after Lantern moved it for a while (for the
        /// listening test). Louder comes back a little at a time.
        #[qinvokable]
        fn ease_back(self: Pin<&mut DeviceHub>, key: &QString, value: f64);

        /// Set the picked device's headphones up for the listening test
        /// (no mono, balance or own mic), remembering how they were.
        #[qinvokable]
        fn lend_for_test(self: Pin<&mut DeviceHub>);

        /// Change one setting of the picked device for a while (the mic
        /// check): the profile keeps what it was until `keep_lent`.
        /// `end_test` puts it back.
        #[qinvokable]
        fn lend(self: Pin<&mut DeviceHub>, key: &QString, value: f64);

        /// What was lent on this device stays, and goes into the profile.
        #[qinvokable]
        fn keep_lent(self: Pin<&mut DeviceHub>, id: &QString);

        /// Whether the headphones are set up for it yet: 1 for yes, -1
        /// while the device is still changing, 0 when it didn't take one.
        #[qinvokable]
        fn test_ready(self: &DeviceHub) -> i32;

        /// The picked device's own serial, "" when it isn't known: tells
        /// its sound apart from another Beacn device's.
        #[qinvokable]
        fn current_serial(self: &DeviceHub) -> QString;

        /// The listening test on this device is over: put back what
        /// `lend_for_test` changed, louder things a little at a time.
        #[qinvokable]
        fn end_test(self: Pin<&mut DeviceHub>, id: &QString);

        /// One headphone EQ for both ears (the left one's), or one each.
        #[qinvokable]
        fn link_ears(self: Pin<&mut DeviceHub>, on: bool) -> bool;

        /// A change made by hand needs a word about the listener's ears:
        /// "boost" (an EQ band went up a lot, which makes the headphones
        /// louder) or "gap" (the other ear's band was moved along, so the
        /// ears stay close).
        #[qsignal]
        fn ear_warning(self: Pin<&mut DeviceHub>, what: QString);

        /// The ready-made EQs for "headphones" or "voice", as a JSON list of
        /// names and what each is for.
        #[qinvokable]
        fn eq_presets(self: &DeviceHub, which: &QString) -> QString;

        /// The ready-made EQ the picked device has now, or "" when it's the
        /// person's own.
        #[qinvokable]
        fn eq_preset(self: &DeviceHub, which: &QString) -> QString;

        /// Put a ready-made EQ on the picked device.
        #[qinvokable]
        fn use_eq_preset(self: Pin<&mut DeviceHub>, which: &QString, name: &QString) -> bool;

        /// Starting points for the voice on the picked device, as a JSON
        /// list of {code, label, about}. Empty when there are none for it.
        #[qinvokable]
        fn start_points(self: &DeviceHub) -> QString;

        /// Put a starting point on the picked device. What was there is
        /// kept as the snapshot "Before going back" first.
        #[qinvokable]
        fn use_start_point(self: Pin<&mut DeviceHub>, code: &QString) -> bool;

        /// Whether a starting point can be undone on the picked device.
        #[qinvokable]
        fn can_undo_start_point(self: &DeviceHub) -> bool;

        /// Put the voice back as it was before the starting point.
        #[qinvokable]
        fn undo_start_point(self: Pin<&mut DeviceHub>) -> bool;

        /// The profile holding what the picked device came in with, or "".
        #[qinvokable]
        fn came_with(self: &DeviceHub) -> QString;

        /// Go back to the EQ from before a ready-made one was picked.
        #[qinvokable]
        fn can_undo_eq(self: &DeviceHub, which: &QString) -> bool;

        #[qinvokable]
        fn undo_eq(self: Pin<&mut DeviceHub>, which: &QString) -> bool;

        /// The saved listening tests for the picked device (JSON: id, name,
        /// made, and each ear's results).
        #[qinvokable]
        fn tunings(self: &DeviceHub) -> QString;

        /// Keep a finished test (`EarTest.results()`) and start using it.
        /// Gives back what's wrong, or "" when it's done.
        #[qinvokable]
        fn save_tuning(self: Pin<&mut DeviceHub>, name: &QString, results: &QString) -> QString;

        #[qinvokable]
        fn rename_device(self: Pin<&mut DeviceHub>, id: &QString, name: &QString) -> QString;

        #[qinvokable]
        fn rename_tuning(self: Pin<&mut DeviceHub>, id: f64, name: &QString) -> QString;

        #[qinvokable]
        fn delete_tuning(self: Pin<&mut DeviceHub>, id: f64);

        /// Use a saved listening test for the headphones (0 for none), with
        /// how much of it for the lower and the higher sounds (0 to 100).
        #[qinvokable]
        fn use_tuning(self: Pin<&mut DeviceHub>, id: f64, low: f64, high: f64) -> bool;

        /// What the headphone EQ adds at each pitch of the listening test.
        #[qinvokable]
        fn ear_eq(self: &DeviceHub) -> QString;

        /// Make this device number 1 of its kind, with number 1's settings;
        /// the other takes its number and settings.
        #[qinvokable]
        fn make_first(self: Pin<&mut DeviceHub>, id: &QString) -> bool;

        /// Put a group of settings back to their defaults.
        #[qinvokable]
        fn reset_group(self: Pin<&mut DeviceHub>, group: &QString) -> i32;

        /// A setting's description (range, unit, options) as JSON.
        #[qinvokable]
        fn spec(self: &DeviceHub, key: &QString) -> QString;

        /// Every setting of the picked device, with values, as JSON.
        #[qinvokable]
        fn settings_json(self: &DeviceHub) -> QString;

        /// For tests in demo mode: plug in a pretend device ("mic", "studio",
        /// "mix" or "mixcreate"). Returns its id.
        #[qinvokable]
        fn demo_plug(self: Pin<&mut DeviceHub>, kind: &QString) -> QString;

        /// For tests in demo mode: unplug a pretend device.
        #[qinvokable]
        fn demo_unplug(self: Pin<&mut DeviceHub>, id: &QString) -> bool;

        /// Self-test only, with simulated USB on (`LANTERN_SIM`): plug in a
        /// simulated device ("mic", "studio", "mix" or "mixcreate", with an
        /// optional fault such as "mic:busy"). Returns its serial, or "" when
        /// simulated USB is off.
        #[qinvokable]
        fn sim_plug(self: Pin<&mut DeviceHub>, spec: &QString) -> QString;

        /// Self-test only: unplug a simulated device by serial.
        #[qinvokable]
        fn sim_unplug(self: Pin<&mut DeviceHub>, serial: &QString) -> bool;

        /// Self-test only: clear a simulated device's faults (as if the
        /// person closed the other app).
        #[qinvokable]
        fn sim_fix(self: Pin<&mut DeviceHub>, serial: &QString) -> bool;

        /// Self-test only: make a simulated device ignore setting changes.
        #[qinvokable]
        fn sim_ignore_changes(self: Pin<&mut DeviceHub>, serial: &QString, on: bool) -> bool;

        /// Self-test only: the computer sleeps and wakes. Simulated devices
        /// with the "forgets" fault forget their settings, then everyone is
        /// told at once, as after a real wake once things have settled.
        /// The number of devices that forgot, or -1 without simulated USB.
        #[qinvokable]
        fn sim_sleep(self: Pin<&mut DeviceHub>) -> i32;

        /// Hide the note about a change a device didn't take.
        #[qinvokable]
        fn clear_notice(self: Pin<&mut DeviceHub>);

        /// Pick a profile and put its settings on the devices.
        #[qinvokable]
        fn switch_profile(self: Pin<&mut DeviceHub>, name: &QString) -> bool;

        /// The profile the "next profile" key goes to: the one after the
        /// active one, passing over kept "On device" ones nobody picked.
        /// "" when there's no other.
        #[qinvokable]
        fn next_profile(&self) -> QString;

        /// Make a new profile (a copy of the active one) and pick it.
        /// False with `profile_message` saying why when it can't.
        #[qinvokable]
        fn create_profile(self: Pin<&mut DeviceHub>, name: &QString) -> bool;

        #[qinvokable]
        fn rename_profile(self: Pin<&mut DeviceHub>, old: &QString, name: &QString) -> bool;

        #[qinvokable]
        fn delete_profile(self: Pin<&mut DeviceHub>, name: &QString) -> bool;
        /// The profile the devices get when the one in use is deleted.
        #[qinvokable]
        fn profile_after_delete(self: &DeviceHub) -> QString;

        /// The active profile's snapshots, newest first, as a JSON list of
        /// names and when each was made (seconds since 1970).
        #[qinvokable]
        fn snapshots(self: &DeviceHub) -> QString;

        /// Keep the active profile as it is now, to go back to later.
        #[qinvokable]
        fn take_snapshot(self: Pin<&mut DeviceHub>, name: &QString) -> bool;

        /// Put a snapshot's settings back. What was there is kept as a
        /// snapshot of its own.
        #[qinvokable]
        fn go_back(self: Pin<&mut DeviceHub>, name: &QString) -> bool;

        #[qinvokable]
        fn delete_snapshot(self: Pin<&mut DeviceHub>, name: &QString) -> bool;

        /// Ask where to save a backup of every profile, and save it there.
        #[qinvokable]
        fn back_up_profiles(self: Pin<&mut DeviceHub>) -> bool;

        /// Ask for a backup file and add its profiles.
        #[qinvokable]
        fn restore_profiles(self: Pin<&mut DeviceHub>) -> bool;

        /// Self-test only: back up to, or restore from, a path given here.
        #[qinvokable]
        fn back_up_profiles_to(self: Pin<&mut DeviceHub>, path: &QString) -> bool;

        #[qinvokable]
        fn restore_profiles_from(self: Pin<&mut DeviceHub>, path: &QString) -> bool;

        /// Save profile changes to disk now (the window calls this every few
        /// seconds and on quit).
        #[qinvokable]
        fn save_profiles(self: Pin<&mut DeviceHub>);

        /// Save every Mic's and Studio's settings, just before a firmware
        /// update. "" when it may start, or plain words why not.
        #[qinvokable]
        fn save_before_update(self: Pin<&mut DeviceHub>) -> QString;

        /// The update ended, well or not: put those settings back.
        #[qinvokable]
        fn after_update(self: Pin<&mut DeviceHub>);

        // ---- src/device_kept.rs ----

        /// Hide the note about a device's own settings kept as a profile.
        #[qinvokable]
        fn clear_kept(self: Pin<&mut DeviceHub>);

        /// Self-test only: change a setting stored on a simulated Mic or
        /// Studio, as another computer or app would. Only settings with one
        /// view (not the EQ, gate or compressor). False without simulated
        /// USB or for an unknown setting.
        #[qinvokable]
        fn sim_set_setting(self: Pin<&mut DeviceHub>, serial: &QString, key: &QString, value: f64) -> bool;

        /// Self-test only: unplug a simulated device and plug it straight
        /// back in, holding what it holds (and anything `sim_set_setting`
        /// changed).
        #[qinvokable]
        fn sim_replug(self: Pin<&mut DeviceHub>, serial: &QString) -> bool;

        /// Self-test only: show the note that a Mic's own settings couldn't
        /// be kept because the profile list is full (the list itself is
        /// checked in `src/hub.rs`'s tests). False without simulated USB.
        #[qinvokable]
        fn sim_kept_full(self: Pin<&mut DeviceHub>) -> bool;

        // ---- src/lights_out.rs ----

        /// The person's choice: light rings off when Lantern Audio closes.
        #[qinvokable]
        fn set_lights_out(self: Pin<&mut DeviceHub>, on: bool);

        /// Lantern Audio is closing (Quit, or logging out): turn the light
        /// rings off if that was chosen, never during a firmware job. How
        /// many were turned off.
        #[qinvokable]
        fn lights_out_now(self: Pin<&mut DeviceHub>) -> i32;

        /// Self-test only: whether a simulated Mic or Studio holds this
        /// value for a setting (settings with one view only).
        #[qinvokable]
        fn sim_holds(self: &DeviceHub, serial: &QString, key: &QString, value: f64) -> bool;
    }

    impl cxx_qt::Threading for DeviceHub {}
}

use crate::device_api::DeviceKind;
use crate::device_names;
use crate::ear_tuning;
use crate::eq_presets::For;
use crate::hub::{EarNote, Hub};
use crate::profiles::ProfileStore;
use std::path::{Path, PathBuf};

/// Plain answers about profile backups.
const DEMO_BACKUP: &str = "Turn off demo mode to back up or restore your own profiles.";

/// What the window says after a restore.
fn restore_message(r: crate::profiles::Restored) -> String {
    let mut text = match r.added {
        0 => "That backup had no profiles to add.".to_string(),
        1 => "Added 1 profile. Pick it from the Profile list to use it.".to_string(),
        n => format!("Added {n} profiles. Pick one from the Profile list to use it."),
    };
    match r.left_out {
        0 => {}
        1 => text.push_str(" 1 more didn't fit, because you have 100 profiles now, the most Lantern Audio keeps."),
        n => text.push_str(&format!(" {n} more didn't fit, because you have 100 profiles now, the most Lantern Audio keeps.")),
    }
    match r.snapshots_left_out {
        0 => {}
        1 => text.push_str(" 1 of their snapshots didn't fit, so keep the backup file."),
        n => text.push_str(&format!(" {n} of their snapshots didn't fit, so keep the backup file.")),
    }
    text
}

/// Why a change wasn't made while "Check this device" is under way.
const WAIT_FOR_CHECK: &str = "Lantern Audio is checking this device. Try again when the check is done.";

/// Why a change wasn't sent when the device watcher isn't running.
use crate::hub::NOT_WATCHING;
use crate::mix_link::MixInput;
use crate::usb_backend::{UsbEvent, UsbWatcher};
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

pub struct DeviceHubRust {
    devices_json: QString,
    current_id: QString,
    current_kind: QString,
    current_writable: bool,
    scanning: bool,
    demo: bool,
    revision: i32,
    last_error: QString,
    notice: QString,
    profiles_json: QString,
    active_profile: QString,
    profile_message: QString,
    ramping: bool,
    phantom_question: QString,
    /// "Mute the mic" across the real Mics and Studios plugged in: -1 when
    /// there are none, 1 when any of them is set to muted, else 0. SoundHub
    /// follows it, so a profile change reaches PipeWire whichever device
    /// the pages show.
    real_mic_mute: i32,
    /// "Check this device": the device's id, whether it's under way, how far
    /// it is, and what it found.
    check_id: QString,
    checking: bool,
    check_progress: f64,
    check_good: bool,
    check_summary: QString,
    check_report: QString,
    second_port_json: QString,
    mixes_json: QString,
    wakes: i32,
    kept_json: QString,
    hub: Hub,
    usb: Option<UsbWatcher>,
    /// Listening for the computer waking up (see src/wake.rs).
    wake_heard: bool,
}

impl Drop for DeviceHubRust {
    fn drop(&mut self) {
        self.hub.save_profiles();
    }
}

impl Default for DeviceHubRust {
    fn default() -> Self {
        Self {
            devices_json: QString::from("[]"),
            current_id: QString::default(),
            current_kind: QString::default(),
            current_writable: false,
            scanning: false,
            demo: false,
            revision: 0,
            last_error: QString::default(),
            notice: QString::default(),
            profiles_json: QString::from("[]"),
            active_profile: QString::default(),
            profile_message: QString::default(),
            ramping: false,
            phantom_question: QString::default(),
            real_mic_mute: -1,
            check_id: QString::default(),
            checking: false,
            check_progress: 0.0,
            check_good: false,
            check_summary: QString::default(),
            check_report: QString::default(),
            second_port_json: QString::from("{\"known\":false,\"connected\":false,\"apps\":[],\"problem\":\"\"}"),
            mixes_json: QString::from("[]"),
            wakes: 0,
            kept_json: QString::default(),
            hub: {
                let mut hub = Hub::default();
                if let Some(path) = crate::profiles::profiles_path() {
                    hub.set_profiles(ProfileStore::load(path));
                }
                if let Some(path) = crate::before_update::path() {
                    hub.set_before_update(crate::before_update::BeforeUpdate::load(path));
                }
                if let Some(path) = crate::twins::twins_path() {
                    hub.set_twins(crate::twins::Twins::load(path));
                }
                if let Some(path) = ear_tuning::tunings_path() {
                    hub.set_tunings(ear_tuning::Tunings::load(path));
                }
                if let Some(path) = device_names::names_path() {
                    hub.set_names(device_names::DeviceNames::load(path));
                }
                hub
            },
            usb: None,
            wake_heard: false,
        }
    }
}

/// -1 with no real mic, 1 when any real one is set to muted, else 0.
/// A Mic or Studio whose settings weren't read (yet) never counts as
/// unmuted: its mute would read as the default (off), which would unmute
/// the mic in PipeWire even though the profile says muted. A mute kept for
/// it still counts, since muting is the safe way.
fn real_mic_mute(hub: &Hub) -> i32 {
    let mut out = -1;
    for d in hub.devices() {
        if d.pretend || !d.kind.has_mic() {
            continue;
        }
        match hub.read(&d.id, "mic.mute") {
            Ok(v) if v > 0.5 => return 1,
            // `writable` is set once a Mic's or Studio's settings were read.
            // One that can't be reached over USB counts once a mute was set
            // for it (unmuted by the person, say): the mute is PipeWire's.
            Ok(_) if d.writable || (d.problem.is_some() && hub.mute_was_set(&d.id)) => out = 0,
            _ => {}
        }
    }
    out
}

/// See `mute_mics` above.
fn mute_every_mic(hub: &mut Hub, how: i32) -> i32 {
    let mut mics: Vec<_> = hub.devices().into_iter().filter(|d| d.kind.has_mic()).collect();
    // A real mic another app is using is still a real mic: never mute a
    // pretend one in its place and say it's done.
    let real = mics.iter().any(|d| !d.pretend);
    // (One that can't be reached over USB is muted too: the mute is made in
    // PipeWire, not on the device.)
    mics.retain(|d| d.pretend != real);
    let muted = |hub: &Hub, d: &crate::device_api::DeviceInfo| hub.read(&d.id, "mic.mute").is_ok_and(|v| v > 0.5);
    let on = match how {
        0 => false,
        1 => true,
        _ => !mics.iter().any(|d| muted(hub, d)),
    };
    // One write reaches them all (see `Hub::put_one`).
    let Some(first) = mics.first() else { return -1 };
    if hub.write(&first.id, "mic.mute", f64::from(u8::from(on))).is_err() || mics.iter().any(|d| muted(hub, d) != on) {
        return -1;
    }
    i32::from(on)
}

impl qobject::DeviceHub {
    pub(crate) fn hub(&self) -> &Hub {
        &self.rust().hub
    }

    pub(crate) fn hub_mut(self: Pin<&mut Self>) -> &mut Hub {
        // SAFETY: Hub is Unpin; only the Qt side needs a stable address.
        unsafe { &mut self.rust_mut().get_unchecked_mut().hub }
    }

    /// Copy the hub's state into the Qt properties and bump `revision`.
    /// Changes waiting for a real device go to the USB thread here.
    pub(crate) fn publish(mut self: Pin<&mut Self>) {
        let _ = self.as_mut().hub_mut().poll();
        self.as_mut().hub_mut().settle_places();
        let out = self.as_mut().hub_mut().take_outbox();
        if !out.is_empty() {
            match self.rust().usb.as_ref().filter(|w| w.running()) {
                Some(w) => w.write(out),
                None => {
                    // Nothing can send them, so they're put back at once.
                    for o in out {
                        let sent = crate::hub::Sent { seq: o.seq, path: o.change.path.clone(), result: Err(NOT_WATCHING.into()), held: None };
                        self.as_mut().hub_mut().usb_sent(&o.id, vec![sent]);
                    }
                }
            }
        }
        // One note at a time: the next shows once this one is closed.
        if self.kept_json().is_empty()
            && let Some(k) = self.as_mut().hub_mut().take_kept()
        {
            let json = crate::device_kept::kept_json(&k);
            self.as_mut().set_kept_json(QString::from(&json));
        }
        if let Some(note) = self.as_mut().hub_mut().take_notice() {
            // Cleared first so the same note shows again if it happens again.
            self.as_mut().set_notice(QString::default());
            self.as_mut().set_notice(QString::from(&crate::lang::t(&note)));
        }
        let json = self.hub().devices_json();
        let cur = self.hub().current();
        let demo = self.hub().demo_on();
        self.as_mut().set_devices_json(QString::from(&json));
        self.as_mut().set_demo(demo);
        self.as_mut().set_current_id(QString::from(cur.as_ref().map(|d| d.id.as_str()).unwrap_or("")));
        self.as_mut().set_current_kind(QString::from(cur.as_ref().map(|d| d.kind.code()).unwrap_or("")));
        self.as_mut().set_current_writable(cur.as_ref().is_some_and(|d| d.writable));
        let shown = self.hub().shown_profiles();
        let names = serde_json::to_string(&shown.names()).unwrap_or_else(|_| "[]".into());
        let active = shown.active_name().to_string();
        self.as_mut().set_profiles_json(QString::from(&names));
        self.as_mut().set_active_profile(QString::from(&active));
        let ramping = self.hub().ramping();
        self.as_mut().set_ramping(ramping);
        let ask = self.hub().phantom_question().unwrap_or("").to_string();
        self.as_mut().set_phantom_question(QString::from(&ask));
        let mute = real_mic_mute(self.hub());
        self.as_mut().set_real_mic_mute(mute);
        let port = cur.as_ref().map(|d| self.hub().second_port_json(&d.id)).unwrap_or_else(|| crate::second_port::unknown_json().to_string());
        if *self.second_port_json() != QString::from(&port) {
            self.as_mut().set_second_port_json(QString::from(&port));
        }
        let mixes = self.hub().mixes_json();
        self.as_mut().set_mixes_json(QString::from(&mixes));
        let r = *self.revision();
        self.as_mut().set_revision(r.wrapping_add(1));
    }

    fn current(&self) -> Option<String> {
        self.hub().current().map(|d| d.id)
    }

    pub fn refresh(mut self: Pin<&mut Self>) {
        // Tests and the sandbox can skip USB entirely.
        if std::env::var("LANTERN_NO_SCAN").is_ok_and(|v| v == "1") {
            self.publish();
            return;
        }
        self.as_mut().set_scanning(true);
        // Already watching: read every device again (for "Look again" after
        // closing another app). Plugging and unplugging show up by themselves.
        if let Some(w) = &self.rust().usb
            && w.running()
        {
            w.recheck();
            return;
        }
        // Start (or restart) the live watcher. A stopped watcher's list may
        // be out of date, so it starts from empty.
        // SAFETY: the watcher field is Unpin; only the Qt side needs a stable address.
        unsafe { self.as_mut().rust_mut().get_unchecked_mut().usb = None };
        self.as_mut().hub_mut().set_scanned(vec![]);
        let qt_thread = self.qt_thread();
        let watcher = UsbWatcher::start(move |ev| {
            // If the window has closed in the meantime, there is nothing to update.
            let _ = qt_thread.queue(move |mut hub| {
                if let UsbEvent::Mix(id, i) = ev {
                    let (turn, index, value) = match i {
                        MixInput::Turn(k, n) => (true, k, i32::from(n)),
                        MixInput::Button(b, down) => (false, b, i32::from(down)),
                    };
                    hub.mix_input(QString::from(&id), turn, i32::from(index), value);
                    return;
                }
                match ev {
                    UsbEvent::Checking(_, p) => {
                        // Many of these: only the bar moves.
                        hub.as_mut().set_check_progress(p);
                        return;
                    }
                    UsbEvent::BeforeCheck(id, now) => hub.as_mut().hub_mut().usb_before_check(&id, now),
                    UsbEvent::Checked(_, result) => hub.as_mut().check_done(result),
                    UsbEvent::Found(info, settings) => {
                        hub.as_mut().hub_mut().sleep_seen(crate::wake::latest_sleep());
                        hub.as_mut().hub_mut().usb_found(info, settings);
                    }
                    UsbEvent::Gone(id, at) => {
                        hub.as_mut().hub_mut().sleep_seen(crate::wake::latest_sleep());
                        hub.as_mut().hub_mut().usb_gone_at(&id, at);
                    }
                    UsbEvent::Sent(id, answers) => hub.as_mut().hub_mut().usb_sent(&id, answers),
                    UsbEvent::SecondPort(id, port) => hub.as_mut().hub_mut().usb_second_port(&id, port),
                    UsbEvent::Settled => hub.as_mut().set_scanning(false),
                    UsbEvent::Mix(..) => {}
                    UsbEvent::Stopped => {
                        log::warn!("Stopped watching for devices; Look again starts again");
                        hub.as_mut().set_scanning(false);
                        if *hub.checking() {
                            hub.as_mut().check_done(Err(NOT_WATCHING.into()));
                        }
                    }
                }
                hub.publish();
            });
        });
        // SAFETY: as above.
        unsafe { self.as_mut().rust_mut().get_unchecked_mut().usb = Some(watcher) };
        self.as_mut().hear_wakes();
        self.publish();
    }

    /// Be told when the computer wakes up (once; the watcher starts here,
    /// on the window's thread).
    fn hear_wakes(mut self: Pin<&mut Self>) {
        if self.rust().wake_heard {
            return;
        }
        // SAFETY: a plain field; only the Qt side needs a stable address.
        unsafe { self.as_mut().rust_mut().get_unchecked_mut().wake_heard = true };
        let qt_thread = self.qt_thread();
        crate::wake::on_wake(move || {
            // A firmware job has the devices: nothing is read or redrawn
            // until it's done.
            if crate::fw_update::updating() || crate::firmware_switch::device_in_firmware_mode() {
                return crate::wake::Heard::NotNow;
            }
            match qt_thread.queue(|hub| hub.woke()) {
                Ok(()) => crate::wake::Heard::Done,
                Err(_) => crate::wake::Heard::Gone,
            }
        });
        crate::wake::start();
    }

    /// The computer woke up and things have settled. Every device is read
    /// again at once: a Mic or Studio that forgot settings gets the active
    /// profile's back (see `Hub::woke`), a Studio is asked about its second
    /// port, and each Mix is sent its screen and lights again. Nothing is
    /// said unless something couldn't be put back.
    fn woke(mut self: Pin<&mut Self>) {
        if crate::fw_update::updating() || crate::firmware_switch::device_in_firmware_mode() {
            // Began in the meantime: once it's done, the devices are read
            // again anyway.
            return;
        }
        self.as_mut().hub_mut().woke();
        let mixes = crate::mix_link::start_over_all();
        log::info!("after waking: reading the devices again ({mixes} Mix screens to draw again)");
        let n = *self.wakes();
        self.as_mut().set_wakes(n.wrapping_add(1));
        let running = self.rust().usb.as_ref().is_some_and(|w| w.running());
        if !running {
            // Starting to watch again reads them all.
            self.refresh();
            return;
        }
        // "Looking…" while they're read, as for Look again. A device check
        // under way finishes first: the USB thread reads them only after it.
        self.as_mut().set_scanning(true);
        if let Some(w) = &self.rust().usb {
            w.recheck();
        }
        self.publish();
    }

    pub fn check_second_port(self: Pin<&mut Self>) {
        let Some(id) = self.current() else { return };
        if let Some(w) = &self.rust().usb
            && w.running()
        {
            w.check_second_port(&id);
        }
        self.publish();
    }

    pub fn move_port_app(mut self: Pin<&mut Self>, name: &QString, channel: i32) -> bool {
        let Some(id) = self.current() else { return false };
        let Ok(channel) = u8::try_from(channel) else { return false };
        let sendable = self.rust().usb.as_ref().is_some_and(|w| w.running());
        let result = self.as_mut().hub_mut().move_port_app(&id, &name.to_string(), channel, sendable);
        let ok = match result {
            Ok(None) => true,
            Ok(Some(raw)) => match &self.rust().usb {
                Some(w) if w.running() => {
                    w.move_port_app(&id, &raw, channel);
                    true
                }
                _ => {
                    self.as_mut().set_last_error(QString::from(&crate::lang::t(NOT_WATCHING)));
                    false
                }
            },
            Err(why) => {
                self.as_mut().set_last_error(QString::from(&crate::lang::t(why)));
                false
            }
        };
        if ok {
            self.as_mut().set_last_error(QString::default());
        }
        self.publish();
        ok
    }

    pub fn set_demo_mode(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().hub_mut().set_demo(on);
        self.publish();
    }

    pub fn select(mut self: Pin<&mut Self>, id: &QString) -> bool {
        let ok = self.as_mut().hub_mut().select(&id.to_string());
        self.publish();
        ok
    }

    pub fn value(&self, key: &QString) -> f64 {
        let Some(id) = self.current() else { return 0.0 };
        self.hub().read(&id, &key.to_string()).unwrap_or(0.0)
    }

    pub fn has(&self, key: &QString) -> bool {
        let Some(id) = self.current() else { return false };
        self.hub().read(&id, &key.to_string()).is_ok()
    }

    pub fn check_device(mut self: Pin<&mut Self>, try_settings: bool) -> bool {
        let Some(dev) = self.hub().current() else { return false };
        // Not while a profile is still changing the device.
        if *self.checking() || dev.pretend || dev.problem.is_some() || !dev.kind.has_audio() || self.hub().ramping() || self.hub().phantom_question().is_some() || self.hub().in_test(&dev.id) {
            return false;
        }
        self.as_mut().set_check_id(QString::from(&dev.id));
        self.as_mut().set_check_progress(0.0);
        self.as_mut().set_check_summary(QString::default());
        self.as_mut().set_check_report(QString::default());
        self.as_mut().hub_mut().check_started();
        self.as_mut().hub_mut().check_asked();
        match self.rust().usb.as_ref().filter(|w| w.running()) {
            Some(w) => w.check(&dev.id, try_settings),
            None => {
                self.as_mut().check_done(Err(NOT_WATCHING.into()));
                return false;
            }
        }
        self.as_mut().set_checking(true);
        true
    }

    pub fn stop_check(self: Pin<&mut Self>) {
        if let Some(w) = &self.rust().usb {
            w.stop_check();
        }
    }

    fn check_done(mut self: Pin<&mut Self>, result: Result<crate::gear_check::Report, String>) {
        // A wake during the check is read only now.
        self.as_mut().hub_mut().check_ended();
        if result.as_ref().is_ok_and(|r| r.left_off) {
            // Read again and put the profile back on it before showing or
            // keeping any of its settings.
            let id = self.check_id().to_string();
            self.as_mut().hub_mut().distrust(&id);
        }
        let (good, summary, report) = match result {
            Ok(r) => (r.good(), r.summary(), r.text()),
            Err(why) => (false, why, String::new()),
        };
        self.as_mut().set_check_good(good);
        self.as_mut().set_check_summary(QString::from(&crate::lang::t(&summary)));
        self.as_mut().set_check_report(QString::from(&report));
        self.as_mut().set_checking(false);
    }

    pub fn step_ramp(mut self: Pin<&mut Self>) {
        self.as_mut().hub_mut().step_ramp();
        self.publish();
    }

    pub fn answer_phantom(mut self: Pin<&mut Self>, on: bool) {
        if let Err(e) = self.as_mut().hub_mut().answer_phantom(on) {
            log::warn!("phantom power: {e}");
            self.as_mut().set_last_error(QString::from(&crate::lang::t(&e.to_string())));
        }
        self.publish();
    }

    pub fn set_value(mut self: Pin<&mut Self>, key: &QString, value: f64) -> bool {
        let Some(id) = self.current() else {
            self.as_mut().set_last_error(QString::from(&crate::lang::t("No device is picked")));
            return false;
        };
        let key = key.to_string();
        // Changes would wait in line behind a check and arrive all at once
        // after it. (The mute isn't sent to the device, so it always works.)
        if *self.checking() && *self.check_id() == QString::from(&id) && key != "mic.mute" {
            self.as_mut().set_last_error(QString::from(&crate::lang::t(WAIT_FOR_CHECK)));
            self.publish();
            return false;
        }
        let result = self.as_mut().hub_mut().write_by_hand(&id, &key, value);
        match result {
            Ok(note) => {
                self.as_mut().set_last_error(QString::default());
                self.as_mut().publish();
                match note {
                    Some(EarNote::Boost) => self.ear_warning(QString::from("boost")),
                    Some(EarNote::Gap) => self.ear_warning(QString::from("gap")),
                    None => {}
                }
                true
            }
            Err(e) => {
                log::warn!("setting {key} on {id}: {e}");
                self.as_mut().set_last_error(QString::from(&crate::lang::t(&e.to_string())));
                false
            }
        }
    }

    pub fn make_first(mut self: Pin<&mut Self>, id: &QString) -> bool {
        let ok = self.as_mut().hub_mut().make_first(&id.to_string());
        self.publish();
        ok
    }

    pub fn mute_mics(mut self: Pin<&mut Self>, how: i32) -> i32 {
        let now = mute_every_mic(self.as_mut().hub_mut(), how);
        self.publish();
        now
    }

    pub fn other_mic_is(mut self: Pin<&mut Self>, json: &QString) {
        let v: serde_json::Value = serde_json::from_str(&json.to_string()).unwrap_or_default();
        let text = |k: &str| v.get(k).and_then(|x| x.as_str()).filter(|s| !s.is_empty());
        let mic = text("code").map(|c| (c, text("label").unwrap_or("")));
        self.as_mut().hub_mut().other_is(mic);
        self.publish();
    }

    pub fn other_voice(&self) -> QString {
        QString::from(&self.hub().other_voice().map(|v| v.to_json().to_string()).unwrap_or_default())
    }

    pub fn ease_back(mut self: Pin<&mut Self>, key: &QString, value: f64) {
        let Some(id) = self.current() else { return };
        // As for a change by hand: not while the device is being checked.
        if *self.checking() && *self.check_id() == QString::from(&id) {
            self.as_mut().set_last_error(QString::from(WAIT_FOR_CHECK));
            self.publish();
            return;
        }
        if let Err(e) = self.as_mut().hub_mut().ease_back(&id, &key.to_string(), value) {
            log::warn!("putting {key} back on {id}: {e}");
        }
        self.publish();
    }

    pub fn lend_for_test(mut self: Pin<&mut Self>) {
        let Some(id) = self.current() else { return };
        self.as_mut().hub_mut().lend_for_test(&id);
        self.publish();
    }

    pub fn lend(mut self: Pin<&mut Self>, key: &QString, value: f64) {
        let Some(id) = self.current() else { return };
        if let Err(e) = self.as_mut().hub_mut().lend(&id, &key.to_string(), value) {
            log::warn!("changing {key} on {id} for a while: {e}");
        }
        self.publish();
    }

    pub fn keep_lent(mut self: Pin<&mut Self>, id: &QString) {
        self.as_mut().hub_mut().keep_lent(&id.to_string());
        self.publish();
    }

    pub fn current_serial(&self) -> QString {
        QString::from(self.hub().current().map_or(String::new(), |d| d.serial).as_str())
    }

    pub fn test_ready(&self) -> i32 {
        match self.current().and_then(|id| self.hub().test_ready(&id)) {
            Some(ready) => ready.into(),
            None => -1,
        }
    }

    pub fn end_test(mut self: Pin<&mut Self>, id: &QString) {
        self.as_mut().hub_mut().end_test(&id.to_string());
        self.publish();
    }

    pub fn link_ears(mut self: Pin<&mut Self>, on: bool) -> bool {
        let Some(id) = self.current() else { return false };
        let ok = self.as_mut().hub_mut().link_ears(&id, on);
        self.publish();
        ok
    }

    pub fn eq_presets(&self, which: &QString) -> QString {
        let list = For::from_code(&which.to_string()).map(For::presets).unwrap_or_default();
        let list: Vec<_> = list.iter().map(|p| serde_json::json!({ "name": p.name, "label": crate::lang::t(p.name), "about": crate::lang::t(p.about) })).collect();
        QString::from(&serde_json::Value::Array(list).to_string())
    }

    pub fn start_points(&self) -> QString {
        let kind = self.hub().current().map(|d| d.kind);
        let list: Vec<_> = kind.map(crate::start_points::all).unwrap_or_default().iter()
            .map(|p| serde_json::json!({ "code": p.code, "label": crate::lang::t(p.label), "about": crate::lang::t(p.about) })).collect();
        QString::from(&serde_json::Value::Array(list).to_string())
    }

    pub fn use_start_point(mut self: Pin<&mut Self>, code: &QString) -> bool {
        let Some(id) = self.current() else { return false };
        let ok = self.as_mut().hub_mut().use_start_point(&id, &code.to_string());
        self.publish();
        ok
    }

    pub fn can_undo_start_point(&self) -> bool {
        self.current().is_some_and(|id| self.hub().can_undo_start_point(&id))
    }

    pub fn undo_start_point(mut self: Pin<&mut Self>) -> bool {
        let Some(id) = self.current() else { return false };
        let ok = self.as_mut().hub_mut().undo_start_point(&id);
        self.publish();
        ok
    }

    pub fn came_with(&self) -> QString {
        QString::from(&self.current().map(|id| self.hub().came_with(&id)).unwrap_or_default())
    }

    pub fn eq_preset(&self, which: &QString) -> QString {
        let found = self.current().zip(For::from_code(&which.to_string())).and_then(|(id, w)| self.hub().eq_preset(&id, w));
        QString::from(found.unwrap_or(""))
    }

    pub fn use_eq_preset(mut self: Pin<&mut Self>, which: &QString, name: &QString) -> bool {
        let Some((id, w)) = self.current().zip(For::from_code(&which.to_string())) else { return false };
        let ok = self.as_mut().hub_mut().use_eq_preset(&id, w, &name.to_string());
        self.publish();
        ok
    }

    pub fn can_undo_eq(&self, which: &QString) -> bool {
        self.current().zip(For::from_code(&which.to_string())).is_some_and(|(id, w)| self.hub().can_undo_eq(&id, w))
    }

    pub fn undo_eq(mut self: Pin<&mut Self>, which: &QString) -> bool {
        let Some((id, w)) = self.current().zip(For::from_code(&which.to_string())) else { return false };
        let ok = self.as_mut().hub_mut().undo_eq(&id, w);
        self.publish();
        ok
    }

    pub fn tunings(&self) -> QString {
        let Some(id) = self.current() else { return QString::from("[]") };
        let list = self.hub().tunings(&id).all().iter();
        let list: Vec<_> = list.map(|t| serde_json::json!({ "id": t.id, "name": t.name, "made": t.made, "ears": t.ears })).collect();
        QString::from(&serde_json::Value::Array(list).to_string())
    }

    pub fn save_tuning(mut self: Pin<&mut Self>, name: &QString, results: &QString) -> QString {
        let Some(id) = self.current() else { return QString::from("No device is picked") };
        let Ok(ears) = serde_json::from_str(&results.to_string()) else { return QString::from(ear_tuning::msg::NOT_DONE) };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let added = self.as_mut().hub_mut().tunings_mut(&id).add(&name.to_string(), ears, now.as_secs(), now.as_nanos() as u64);
        match added {
            Ok(t) => {
                let get = |k: &str| self.hub().read(&id, k).unwrap_or(50.0);
                let (low, high) = (get("headphones.tuning.low"), get("headphones.tuning.high"));
                self.use_tuning(t as f64, low, high);
                QString::default()
            }
            Err(why) => QString::from(why),
        }
    }

    pub fn rename_device(mut self: Pin<&mut Self>, id: &QString, name: &QString) -> QString {
        let r = self.as_mut().hub_mut().name_device(&id.to_string(), &name.to_string());
        self.publish();
        QString::from(&r.err().unwrap_or_default())
    }

    pub fn rename_tuning(mut self: Pin<&mut Self>, tuning: f64, name: &QString) -> QString {
        let Some(id) = self.current() else { return QString::default() };
        let r = self.as_mut().hub_mut().tunings_mut(&id).rename(tuning as u32, &name.to_string());
        self.publish();
        QString::from(r.err().unwrap_or(""))
    }

    pub fn delete_tuning(mut self: Pin<&mut Self>, tuning: f64) {
        if let Some(id) = self.current() {
            if let Err(why) = self.as_mut().hub_mut().delete_tuning(&id, tuning as u32) {
                self.as_mut().set_last_error(QString::from(why));
            }
        }
        self.publish();
    }

    pub fn use_tuning(mut self: Pin<&mut Self>, tuning: f64, low: f64, high: f64) -> bool {
        let Some(id) = self.current() else { return false };
        let ok = self.as_mut().hub_mut().use_tuning(&id, tuning as u32, low, high);
        self.publish();
        ok
    }

    pub fn ear_eq(&self) -> QString {
        let eq = self.current().map(|id| self.hub().ear_eq_at_pitches(&id)).unwrap_or_default();
        QString::from(&serde_json::json!(eq).to_string())
    }

    pub fn reset_group(mut self: Pin<&mut Self>, group: &QString) -> i32 {
        let Some(id) = self.current() else { return 0 };
        let n = self.as_mut().hub_mut().reset_group(&id, &group.to_string()).unwrap_or(0);
        self.publish();
        n as i32
    }

    pub fn spec(&self, key: &QString) -> QString {
        let key = key.to_string();
        let kind = self.hub().current().map(|d| d.kind);
        let s = match kind {
            // A setting the picked device doesn't have (a Studio-only one on
            // a Mic, say) still gets its shape, so its control can show as off.
            Some(k) => crate::schema::spec_for(k, &key).or_else(|| crate::schema::spec(&key)),
            None => crate::schema::spec(&key),
        };
        QString::from(&s.map(|s| s.to_json().to_string()).unwrap_or_else(|| "{}".into()))
    }

    pub fn settings_json(&self) -> QString {
        let Some(id) = self.current() else { return QString::from("{}") };
        QString::from(&self.hub().settings_json(&id))
    }

    pub fn demo_plug(mut self: Pin<&mut Self>, kind: &QString) -> QString {
        let kind = match kind.to_string().as_str() {
            "mic" => DeviceKind::Mic,
            "studio" => DeviceKind::Studio,
            "mix" => DeviceKind::Mix,
            "mixcreate" => DeviceKind::MixCreate,
            "other" => DeviceKind::Other,
            _ => return QString::default(),
        };
        let id = self.as_mut().hub_mut().demo_mut().map(|d| d.plug(kind));
        self.as_mut().publish();
        QString::from(id.as_deref().unwrap_or(""))
    }

    pub fn demo_unplug(mut self: Pin<&mut Self>, id: &QString) -> bool {
        let id = id.to_string();
        if !id.starts_with("demo:") {
            return false; // never for real devices
        }
        let ok = self.as_mut().hub_mut().demo_mut().is_some_and(|d| d.unplug(&id));
        // The hub moves the page to another device if this one was showing.
        self.as_mut().hub_mut().set_demo(true);
        self.publish();
        ok
    }

    pub fn sim_plug(self: Pin<&mut Self>, spec: &QString) -> QString {
        let Some(bus) = beacn_lib::sim::current() else { return QString::default() };
        let Some(spec) = crate::usb_backend::parse_sim_list(&spec.to_string()).into_iter().next() else {
            return QString::default();
        };
        // Serials must differ, so number past the ones already plugged in.
        let taken: Vec<String> = bus.devices().iter().map(|d| d.serial()).collect();
        let base = spec.serial.trim_end_matches(char::is_numeric).to_string();
        let serial = (1..).map(|n| format!("{base}{n:04}")).find(|s| !taken.contains(s)).expect("a free serial");
        let dev = bus.plug(spec.serial(&serial));
        QString::from(&dev.serial())
    }

    pub fn sim_unplug(self: Pin<&mut Self>, serial: &QString) -> bool {
        let serial = serial.to_string();
        let Some(bus) = beacn_lib::sim::current() else { return false };
        bus.devices().iter().filter(|d| d.serial() == serial && d.is_plugged()).map(|d| d.unplug()).count() > 0
    }

    pub fn sim_fix(self: Pin<&mut Self>, serial: &QString) -> bool {
        let serial = serial.to_string();
        let Some(bus) = beacn_lib::sim::current() else { return false };
        bus.devices().iter().filter(|d| d.serial() == serial).map(|d| d.set_faults(Default::default())).count() > 0
    }

    pub fn sim_ignore_changes(self: Pin<&mut Self>, serial: &QString, on: bool) -> bool {
        let serial = serial.to_string();
        let Some(bus) = beacn_lib::sim::current() else { return false };
        bus.devices()
            .iter()
            .filter(|d| d.serial() == serial)
            .map(|d| d.set_faults(beacn_lib::sim::Faults { ignore_changes: on, ..Default::default() }))
            .count()
            > 0
    }

    pub fn sim_sleep(self: Pin<&mut Self>) -> i32 {
        let Some(bus) = beacn_lib::sim::current() else { return -1 };
        let forgot = bus.sleep_and_wake();
        crate::wake::tell_now();
        i32::try_from(forgot).unwrap_or(i32::MAX)
    }

    pub fn sim_mix_input(self: Pin<&mut Self>, serial: &QString, turn: bool, index: i32, value: i32) -> bool {
        use beacn_lib::controller::Buttons::*;
        let serial = serial.to_string();
        let Some(dev) = beacn_lib::sim::current().and_then(|b| b.devices().into_iter().find(|d| d.serial() == serial)) else { return false };
        if turn {
            dev.turn(index.clamp(0, 3) as usize, value.clamp(-127, 127) as i8);
            return true;
        }
        let buttons = [AudienceMix, PageLeft, PageRight, Dial1, Dial2, Dial3, Dial4, Audience1, Audience2, Audience3, Audience4];
        let Some(b) = buttons.into_iter().find(|b| *b as i32 == index) else { return false };
        dev.button(b, value != 0);
        true
    }

    pub fn sim_mix_state(&self, serial: &QString) -> QString {
        let serial = serial.to_string();
        let Some(dev) = beacn_lib::sim::current().and_then(|b| b.devices().into_iter().find(|d| d.serial() == serial)) else {
            return QString::from("{}");
        };
        let m = dev.mix();
        // A few spots tell pictures apart: the middle of each column's
        // colour band.
        let bands: Vec<_> = (0..4).map(|k| m.pixel(k * 200 + 100, 23)).collect();
        QString::from(
            &serde_json::json!({ "open": dev.is_claimed(), "on": m.screen_on, "brightness": m.brightness, "buttons": m.button_brightness,
                                 "lights": m.lights, "shown": m.shown, "broken": m.broken, "locked": m.locked_up, "bands": bands })
            .to_string(),
        )
    }

    pub fn clear_notice(mut self: Pin<&mut Self>) {
        self.as_mut().set_notice(QString::default());
    }

    /// Show the outcome of a profile action, then refresh the window.
    fn profile_done(mut self: Pin<&mut Self>, result: Result<String, &'static str>) -> bool {
        let (ok, text) = match result {
            Ok(t) => (true, t),
            Err(e) => (false, e.to_string()),
        };
        self.as_mut().set_profile_message(QString::from(&crate::lang::t(&text)));
        self.publish();
        ok
    }

    pub fn switch_profile(mut self: Pin<&mut Self>, name: &QString) -> bool {
        let r = self.as_mut().hub_mut().switch_profile(&name.to_string()).map(|_| String::new());
        self.profile_done(r)
    }

    pub fn next_profile(&self) -> QString {
        QString::from(self.hub().shown_profiles().next_after_active().unwrap_or_default())
    }

    pub fn create_profile(mut self: Pin<&mut Self>, name: &QString) -> bool {
        let r = self.as_mut().hub_mut().create_profile(&name.to_string()).map(|_| String::new());
        self.profile_done(r)
    }

    pub fn rename_profile(mut self: Pin<&mut Self>, old: &QString, name: &QString) -> bool {
        let old = old.to_string();
        let r = self.as_mut().hub_mut().rename_profile(&old, &name.to_string());
        if let Ok(new) = &r {
            self.as_mut().kept_note_follow(&old, Some(new));
        }
        self.profile_done(r.map(|_| String::new()))
    }

    pub fn delete_profile(mut self: Pin<&mut Self>, name: &QString) -> bool {
        let name = name.to_string();
        let r = self.as_mut().hub_mut().delete_profile(&name).map(|_| String::new());
        if r.is_ok() {
            self.as_mut().kept_note_follow(&name, None);
        }
        self.profile_done(r)
    }

    pub fn profile_after_delete(&self) -> QString {
        QString::from(self.hub().shown_profiles().after_delete())
    }

    pub fn snapshots(&self) -> QString {
        let list = &self.hub().shown_profiles().active().snapshots;
        let list: Vec<_> = list.iter().rev().map(|s| serde_json::json!({ "name": s.name, "made": s.made })).collect();
        QString::from(&serde_json::Value::Array(list).to_string())
    }

    pub fn take_snapshot(mut self: Pin<&mut Self>, name: &QString) -> bool {
        let r = self.as_mut().hub_mut().take_snapshot(&name.to_string());
        self.profile_done(r.map(|n| format!("Saved the snapshot “{n}”.")))
    }

    pub fn go_back(mut self: Pin<&mut Self>, name: &QString) -> bool {
        let r = self.as_mut().hub_mut().go_back(&name.to_string());
        self.profile_done(r.map(|()| format!("Back to “{name}”. What you had is kept as “{}”.", crate::profiles::BEFORE_GOING_BACK)))
    }

    pub fn delete_snapshot(mut self: Pin<&mut Self>, name: &QString) -> bool {
        let r = self.as_mut().hub_mut().delete_snapshot(&name.to_string()).map(|()| String::new());
        self.profile_done(r)
    }

    fn back_up_to(mut self: Pin<&mut Self>, path: &Path) -> bool {
        let r = if self.hub().demo_on() {
            Err(DEMO_BACKUP)
        } else {
            self.as_mut().hub_mut().save_profiles();
            self.hub().backup_profiles(path).map(|n| {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                format!("Saved {n} {} to {name}.", if n == 1 { "profile" } else { "profiles" })
            })
        };
        self.profile_done(r)
    }

    fn restore_from(mut self: Pin<&mut Self>, path: &Path) -> bool {
        let r = if self.hub().demo_on() {
            Err(DEMO_BACKUP)
        } else {
            self.as_mut().hub_mut().restore_profiles(path).map(restore_message)
        };
        let ok = self.as_mut().profile_done(r);
        self.as_mut().hub_mut().save_profiles();
        ok
    }

    pub fn back_up_profiles(mut self: Pin<&mut Self>) -> bool {
        if self.hub().demo_on() {
            return self.profile_done(Err(DEMO_BACKUP));
        }
        let Some(path) = crate::pick_file(true, "Back up all profiles", "lantern-audio-profiles.json") else {
            // Cancelled: nothing to say.
            self.as_mut().set_profile_message(QString::default());
            return false;
        };
        self.back_up_to(&path)
    }

    pub fn restore_profiles(mut self: Pin<&mut Self>) -> bool {
        if self.hub().demo_on() {
            return self.profile_done(Err(DEMO_BACKUP));
        }
        let Some(path) = crate::pick_file(false, "Restore profiles from a backup", "") else {
            // Cancelled: nothing to say.
            self.as_mut().set_profile_message(QString::default());
            return false;
        };
        self.restore_from(&path)
    }

    // These two skip the file window, so they only work in the self-test.
    pub fn back_up_profiles_to(self: Pin<&mut Self>, path: &QString) -> bool {
        selftest() && self.back_up_to(&PathBuf::from(path.to_string()))
    }

    pub fn restore_profiles_from(self: Pin<&mut Self>, path: &QString) -> bool {
        selftest() && self.restore_from(&PathBuf::from(path.to_string()))
    }

    pub fn save_profiles(mut self: Pin<&mut Self>) {
        self.as_mut().hub_mut().save_profiles();
    }

    pub fn save_before_update(mut self: Pin<&mut Self>) -> QString {
        self.as_mut().hub_mut().save_profiles();
        let why = self.as_mut().hub_mut().save_before_update().err().unwrap_or("");
        QString::from(&crate::lang::t(why))
    }

    pub fn after_update(mut self: Pin<&mut Self>) {
        self.as_mut().hub_mut().after_update();
        self.refresh();
    }
}

fn selftest() -> bool {
    std::env::var("LANTERN_SELFTEST").is_ok_and(|v| v == "1")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::Restored;

    /// The mic can be muted and unmuted while it can't be reached over USB
    /// (not allowed yet, or another app has it), and stays as it was set
    /// when USB comes back.
    #[test]
    fn the_mic_mutes_while_it_cant_be_reached_over_usb() {
        use crate::device_api::{DeviceInfo, DeviceKind};
        let real = |loc: &str, problem: Option<&str>| DeviceInfo { id: format!("usb:{loc}"), kind: DeviceKind::Mic, serial: "S".into(), firmware: "1".into(), pretend: false, writable: false, problem: problem.map(String::from) };
        let settings = || crate::beacn_model::default_settings(DeviceKind::Mic, beacn_lib::version::VersionNumber(1, 3, 2, 40));
        for problem in [crate::usb_backend::PROBLEM_BUSY, crate::usb_backend::PROBLEM_PERMISSION] {
            let mut h = Hub::default();
            h.usb_found(real("1-2", Some(problem)), None);
            assert_eq!(real_mic_mute(&h), -1, "nothing set yet: PipeWire is left as it is");
            h.write_by_hand("usb:1-2", "mic.mute", 1.0).unwrap();
            assert_eq!(real_mic_mute(&h), 1);
            assert_eq!(h.read("usb:1-2", "mic.mute"), Ok(1.0), "shown as muted");
            // Other settings still wait for USB.
            assert!(h.read("usb:1-2", "mic.gain").is_err());
            h.write_by_hand("usb:1-2", "mic.mute", 0.0).unwrap();
            assert_eq!(real_mic_mute(&h), 0, "and unmuted again");
            // The shortcut key reaches it too.
            assert_eq!(mute_every_mic(&mut h, -1), 1);
            assert_eq!(real_mic_mute(&h), 1);
            // USB comes back: still muted, never live by itself.
            h.usb_gone("usb:1-2");
            h.usb_found(real("1-2", None), Some(settings()));
            for _ in 0..60 {
                for o in h.take_outbox() {
                    let a = crate::hub::Sent { seq: o.seq, path: o.change.path.clone(), result: Ok(o.change.message), held: None };
                    h.usb_sent(&o.id, vec![a]);
                }
                h.step_ramp();
            }
            assert_eq!(real_mic_mute(&h), 1, "{problem}");
            assert_eq!(h.read("usb:1-2", "mic.mute"), Ok(1.0));
        }
        // Muted while fine, then another app takes it: still shown muted,
        // and the person can unmute.
        let mut h = Hub::default();
        h.usb_found(real("1-2", None), Some(settings()));
        h.write_by_hand("usb:1-2", "mic.mute", 1.0).unwrap();
        h.usb_gone("usb:1-2");
        h.usb_found(real("1-2", Some(crate::usb_backend::PROBLEM_BUSY)), None);
        assert_eq!((real_mic_mute(&h), h.read("usb:1-2", "mic.mute")), (1, Ok(1.0)));
        h.write_by_hand("usb:1-2", "mic.mute", 0.0).unwrap();
        assert_eq!(real_mic_mute(&h), 0);
        // Looking again while it still can't be reached changes nothing.
        h.write_by_hand("usb:1-2", "mic.mute", 1.0).unwrap();
        h.usb_found(real("1-2", Some(crate::usb_backend::PROBLEM_BUSY)), None);
        assert_eq!(real_mic_mute(&h), 1, "looking again never unmutes");
        // A profile picked meanwhile puts its own mute on it, as on any mic
        // (the person picked it); the one picked back puts muted back.
        h.create_profile("Unmuted").unwrap();
        h.write_by_hand("usb:1-2", "mic.mute", 0.0).unwrap();
        h.switch_profile(crate::profiles::FIRST_PROFILE).unwrap();
        assert_eq!(real_mic_mute(&h), 1);
        // Muted while it couldn't be reached, but the profile's own entry
        // says unmuted (it never heard the press): back on USB, it stays
        // muted all the same.
        h.shown_profiles_mut().record(crate::device_api::DeviceKind::Mic, "mic.mute", 0.0);
        h.usb_found(real("1-2", None), Some(settings()));
        assert_eq!(real_mic_mute(&h), 1, "never live again by itself when USB is back");
        // Two that can't be reached (so neither has a known place): a mute
        // pressed then still reaches the profile, so a third mic plugged in
        // never unmutes them.
        let mut h = Hub::default();
        h.usb_found(real("1-1", None), Some(settings()));
        h.usb_gone("usb:1-1");
        let busy = |loc: &str| DeviceInfo { serial: String::new(), ..real(loc, Some(crate::usb_backend::PROBLEM_BUSY)) };
        h.usb_found(busy("1-2"), None);
        h.usb_found(busy("1-3"), None);
        h.write_by_hand("usb:1-2", "mic.mute", 1.0).unwrap();
        h.usb_found(real("1-1", None), Some(settings()));
        assert_eq!(real_mic_mute(&h), 1);
        assert_eq!(h.read("usb:1-3", "mic.mute"), Ok(1.0));
    }

    #[test]
    fn mute_follows_every_real_mic_and_not_pretend_ones() {
        use crate::device_api::{DeviceInfo, DeviceKind};
        let real = |loc: &str, kind| DeviceInfo { id: format!("usb:{loc}"), kind, serial: "S".into(), firmware: "1".into(), pretend: false, writable: false, problem: None };
        let settings = || crate::beacn_model::default_settings(DeviceKind::Mic, beacn_lib::version::VersionNumber(1, 3, 2, 40));
        let mut h = Hub::default();
        h.set_demo(true);
        assert_eq!(real_mic_mute(&h), -1, "pretend devices don't count");
        h.usb_found(real("1-1", DeviceKind::Mix), None);
        assert_eq!(real_mic_mute(&h), -1, "a Mix has no mic");
        // A Mic found but not read: its mute reads as the default (off),
        // which must not count as unmuted.
        h.usb_found(real("1-3", DeviceKind::Mic), None);
        assert_eq!(real_mic_mute(&h), -1, "an unread mic doesn't count as unmuted");
        h.usb_found(real("1-2", DeviceKind::Mic), Some(settings()));
        assert_eq!(real_mic_mute(&h), 0);
        h.write("usb:1-2", "mic.mute", 1.0).unwrap();
        assert_eq!(real_mic_mute(&h), 1, "whichever device the pages show");
        h.write("usb:1-2", "mic.mute", 0.0).unwrap();
        assert_eq!(real_mic_mute(&h), 0);
        // A mute kept for the unread mic still counts: muting is safe.
        h.write("usb:1-3", "mic.mute", 1.0).unwrap();
        assert_eq!(real_mic_mute(&h), 1);
    }

    #[test]
    fn a_shortcut_key_mutes_every_real_mic() {
        use crate::device_api::{DeviceInfo, DeviceKind};
        let real = |loc: &str, kind| DeviceInfo { id: format!("usb:{loc}"), kind, serial: format!("S{loc}"), firmware: "1".into(), pretend: false, writable: false, problem: None };
        let settings = |k| crate::beacn_model::default_settings(k, beacn_lib::version::VersionNumber(1, 3, 2, 40));
        let mut h = Hub::default();
        assert_eq!(mute_every_mic(&mut h, 1), -1, "nothing to mute");
        h.set_demo(true);
        assert_eq!(mute_every_mic(&mut h, -1), 1, "pretend ones when there's nothing else");
        assert_eq!(mute_every_mic(&mut h, -1), 0);
        h.usb_found(real("1-1", DeviceKind::Mix), None);
        h.usb_found(real("1-2", DeviceKind::Mic), Some(settings(DeviceKind::Mic)));
        h.usb_found(real("1-3", DeviceKind::Studio), Some(settings(DeviceKind::Studio)));
        let now = |h: &Hub| ["usb:1-2", "usb:1-3"].map(|i| h.read(i, "mic.mute").unwrap());
        assert_eq!(mute_every_mic(&mut h, -1), 1);
        assert_eq!(now(&h), [1.0, 1.0]);
        assert_eq!(mute_every_mic(&mut h, -1), 0);
        assert_eq!(now(&h), [0.0, 0.0]);
        // One that isn't read yet goes along both ways, so it can't get
        // stuck muted.
        h.usb_found(real("1-4", DeviceKind::Mic), None);
        assert_eq!(mute_every_mic(&mut h, -1), 1);
        assert_eq!(h.read("usb:1-4", "mic.mute"), Ok(1.0));
        assert_eq!(mute_every_mic(&mut h, -1), 0);
        assert_eq!(h.read("usb:1-4", "mic.mute"), Ok(0.0));
        // Only a real mic that's in use elsewhere: it's muted all the same
        // (the mute is PipeWire's), and the pretend ones are left alone.
        let mut h = Hub::default();
        h.set_demo(true);
        h.usb_found(DeviceInfo { problem: Some("busy".into()), ..real("1-5", DeviceKind::Mic) }, None);
        assert_eq!(mute_every_mic(&mut h, 1), 1);
        assert_eq!(h.read("usb:1-5", "mic.mute"), Ok(1.0));
        assert!(h.devices().iter().filter(|d| d.pretend && d.kind.has_audio()).all(|d| h.read(&d.id, "mic.mute") != Ok(1.0)));
    }

    #[test]
    fn restore_says_how_many_were_left_out() {
        assert_eq!(restore_message(Restored { added: 2, left_out: 0, snapshots_left_out: 0 }), "Added 2 profiles. Pick one from the Profile list to use it.");
        let partial = restore_message(Restored { added: 1, left_out: 3, snapshots_left_out: 0 });
        assert!(partial.starts_with("Added 1 profile."), "{partial}");
        assert!(partial.contains("3 more didn't fit"), "{partial}");
        assert!(restore_message(Restored { added: 1, left_out: 0, snapshots_left_out: 2 }).contains("2 of their snapshots didn't fit"));
        assert!(restore_message(Restored { added: 4, left_out: 1, snapshots_left_out: 0 }).contains(" 1 more didn't fit"));
    }
}

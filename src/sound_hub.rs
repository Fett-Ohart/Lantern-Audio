// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The bridge between the mixer pages and PipeWire (stage 5).
//!
//! `SoundHub` is one shared Qt object (a QML singleton). It keeps the
//! mixer (names, routing, faders, mutes, colours and the like) in
//! sound.json, writes Lantern Audio's sound-device file (src/pw_config.rs)
//! when the sound part of it changes, and keeps
//! the running graph in step (src/sound_graph.rs) on a background thread,
//! so a slow or stuck PipeWire never freezes the window.
//!
//! Sound devices are off until the person turns them on in Settings. The
//! file then exists; the devices show up once PipeWire restarts, which the
//! person is asked about first (the sound stops for a moment).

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
        /// "off", "restart" (waiting for PipeWire to restart), "on",
        /// "missing" (no PipeWire found) or "starting" (not read yet).
        #[qproperty(QString, state)]
        /// What went wrong last, in plain words (empty if nothing).
        #[qproperty(QString, problem)]
        /// The device file exists (Settings' switch).
        #[qproperty(bool, enabled)]
        /// A channel was renamed; the new names show after a restart.
        #[qproperty(bool, rename_pending)]
        /// A channel was added that only plays after a restart.
        #[qproperty(bool, channel_waits)]
        /// A new or renamed channel works, but other programs still see its old
        /// name (or "Unused channel") until a restart.
        #[qproperty(bool, name_waits)]
        /// Lantern Audio updated its sound devices' files while they were
        /// loaded; the update is used after a restart.
        #[qproperty(bool, update_pending)]
        #[qproperty(bool, default_outputs)]
        /// The Voice chat mix is the computer's default mic.
        #[qproperty(bool, default_mic)]
        /// Those two are put back when something else changes them.
        #[qproperty(bool, keep_defaults)]
        /// The Beacn mic is listened to all the time, so it doesn't turn
        /// its lights off (a Mic does, about two minutes after the last
        /// program stops listening). Nothing heard is kept.
        #[qproperty(bool, mic_lights)]
        /// The Beacn mic's level is put back when another app moves it.
        #[qproperty(bool, mic_level_lock)]
        /// The channels' extras at work now, by name, with commas between.
        #[qproperty(QString, extras)]
        /// How everything sounds where the person listens: one of `SOUNDS` in
        /// src/fx.rs, how strong (0 to 1), and its switch to compare.
        #[qproperty(QString, hear_sound)]
        #[qproperty(f32, hear_strength)]
        #[qproperty(bool, hear_on)]
        /// The mixer's mic is unplugged and another Beacn mic is there: the
        /// mixer hears neither until the person picks it.
        #[qproperty(bool, mic_gone)]
        /// The mixer has no mic, and one that was let go of is still muted for
        /// every app.
        #[qproperty(bool, mic_left_muted)]
        /// The picked listening device is unplugged: Your mix is silent
        /// until it's back or another one is picked.
        #[qproperty(bool, listen_gone)]
        // Nothing picked, and the output the computer played on before isn't
        // there: Your mix plays on another one for now.
        #[qproperty(bool, listen_instead)]
        /// The mixer setups' names (a JSON list), and the one in use.
        #[qproperty(QString, setups_json)]
        #[qproperty(QString, setup)]
        /// Channels fade when they're muted or unmuted.
        #[qproperty(bool, fade)]
        /// Faders glide from one mixer setup to the next.
        #[qproperty(bool, crossfade)]
        /// A bleep covers the mic now.
        #[qproperty(bool, bleeping)]
        /// New apps are sorted into channels by what they are.
        #[qproperty(bool, sort_apps)]
        /// Real outputs: [{name, label}].
        #[qproperty(QString, outputs_json)]
        /// The output Your mix plays on now (a node name, or empty).
        #[qproperty(QString, listen_on)]
        /// The second listening device, to swap to (a node name, or empty).
        #[qproperty(QString, listen_second)]
        /// Apps playing sound: [{id, name, channel, level, muted}] (its own
        /// loudness, 0 to 1 as on a fader), channel as the mixer
        /// counts them (2 = Chat to 8 = Extra 2; 0 = not one of ours).
        #[qproperty(QString, apps_json)]
        /// The Beacn mics PipeWire has: node name and label, as JSON.
        #[qproperty(QString, mics_json)]
        /// The mixer's mic when it isn't Beacn's: its code and what the
        /// computer calls it, as JSON; empty while there's none.
        #[qproperty(QString, other_mic)]
        /// Where the mixer's mic is heard with its voice work in it.
        #[qproperty(QString, mic_heard)]
        /// The mixer's mic is muted, or all the way down, in the computer's
        /// own sound settings, and not here.
        #[qproperty(bool, mic_shut)]
        /// The node name of the one that goes into the mixer.
        #[qproperty(QString, mic_from)]
        /// The saved mixer, for the pages to start from.
        #[qproperty(QString, mixer_json)]
        /// The Studio's second port: {found, outMix, inChannel, echo}.
        /// found: the Studio's second-port devices are in PipeWire. outMix:
        /// the mix going out (0 = Your mix .. 4), -1 for none. inChannel:
        /// where its sound plays, as the mixer counts channels (2 = Chat to
        /// 8 = Extra 2), -1 for none. echo: that channel is ticked for the
        /// mix going out, so the second computer hears itself.
        #[qproperty(QString, port_json)]
        /// Other inputs for channels: {list: [{name, label}], picked:
        /// [{name, channel}]}. Channels count from Main Out (0).
        #[qproperty(QString, inputs_json)]
        #[qproperty(i32, revision)]
        type SoundHub = super::SoundHubRust;

        /// The mixer changed (names, routing, faders, mutes), as JSON.
        #[qinvokable]
        fn update_mixer(self: Pin<&mut SoundHub>, json: &QString);

        /// Turn sound devices on or off. Returns false (with `problem`) if
        /// the file couldn't be written or removed.
        #[qinvokable]
        fn set_enabled_by_user(self: Pin<&mut SoundHub>, on: bool) -> bool;

        /// Take Lantern Audio's devices away and restart the sound without
        /// them, on the output it had before.
        #[qinvokable]
        fn put_back(self: Pin<&mut SoundHub>);

        /// Three soft notes on a channel (as the mixer counts them), to hear
        /// that it works.
        #[qinvokable]
        fn test_sound(self: Pin<&mut SoundHub>, channel: i32) -> bool;

        /// Restart the computer's sound so a changed device file is used.
        #[qinvokable]
        fn restart_sound(self: Pin<&mut SoundHub>);

        /// Play Your mix on this output (a node name from `outputs_json`).
        #[qinvokable]
        fn pick_listening(self: Pin<&mut SoundHub>, name: &QString);

        /// Turn on the mixer's mic where the computer's own sound settings
        /// have it muted or all the way down (see `mic_shut`).
        #[qinvokable]
        fn open_mic(self: Pin<&mut SoundHub>);

        /// The voice work of the picked mic that isn't Beacn's, from
        /// `DeviceHub.other_voice` (empty: none).
        #[qinvokable]
        fn set_voice(self: Pin<&mut SoundHub>, json: &QString);

        /// Where this mic (a node name) is heard with its voice work in it,
        /// for a recording: the mic itself for Beacn's, which do their own.
        #[qinvokable]
        fn mic_sound(self: &SoundHub, mic: &QString) -> QString;

        /// Use this mic (a node name from `mics_json`) for the mixer's
        /// Mic channel.
        #[qinvokable]
        fn pick_mic(self: Pin<&mut SoundHub>, name: &QString);

        /// The computer's sound's sample rate: "auto" (96 kHz while a
        /// Studio's second port is there, which it needs), "48000" or
        /// "96000". Changed live; no restart.
        #[qinvokable]
        fn set_rate_choice(self: Pin<&mut SoundHub>, code: &QString);

        /// Send a mix out of the Studio's second port (0 = Your mix to 4 =
        /// Recording 3), or nothing (-1). Experimental.
        #[qinvokable]
        fn pick_port_out(self: Pin<&mut SoundHub>, mix: i32);

        /// Play the Studio's second port into a channel, as the mixer counts
        /// them (2 = Chat to 8 = Extra 2), or nowhere (-1). Experimental.
        #[qinvokable]
        fn pick_port_in(self: Pin<&mut SoundHub>, channel: i32);

        /// Play an input (a node name from `inputs_json`) into a channel, or
        /// none (""). False when that can't be: there are two already, say.
        #[qinvokable]
        fn pick_input(self: Pin<&mut SoundHub>, channel: i32, name: &QString) -> bool;

        /// Choose the second listening device ("" for none).
        #[qinvokable]
        fn pick_second_listening(self: Pin<&mut SoundHub>, name: &QString);

        /// Swap the two listening devices. Answers with the level Your mix
        /// now has (each device keeps its own), or -1 when there's no second
        /// device plugged in to swap to.
        #[qinvokable]
        fn swap_listening(self: Pin<&mut SoundHub>) -> f64;

        /// Your mix now plays on another device, which has its own level:
        /// Main Out's fader should show it.
        #[qsignal]
        fn listening_level(self: Pin<&mut SoundHub>, level: f64);

        /// The channels are being switched on with levels nobody touched
        /// yet: they start as loud as the sound was, for your ears and for
        /// others (two JSON lists, one number per mixer channel).
        #[qsignal]
        fn start_levels(self: Pin<&mut SoundHub>, you: QString, stream: QString);

        /// Turn "keep my mic's level" on or off.
        #[qinvokable]
        fn set_mic_level_lock_by_user(self: Pin<&mut SoundHub>, on: bool);

        /// Cover the mic with a bleep for everyone who hears it, or stop.
        /// False when nobody hears the mic anyway.
        #[qinvokable]
        fn bleep(self: Pin<&mut SoundHub>, who: i32, on: bool) -> bool;

        /// Lantern Audio is closing: end a bleep, and wait until the mic is
        /// back.
        #[qinvokable]
        fn finish(self: Pin<&mut SoundHub>);

        /// Self-test: in how many mixes other people hear the mic, by the
        /// graph's own mutes.
        #[qinvokable]
        fn mic_heard_now(self: &SoundHub) -> i32;

        /// Whether no mute of ours is left on the mic in the computer's
        /// sound, as last read. False while that can't be read.
        #[qinvokable]
        fn mic_open_now(self: &SoundHub) -> bool;

        /// Turn the short fade on or off.
        #[qinvokable]
        fn set_fade_by_user(self: Pin<&mut SoundHub>, on: bool);

        /// Pick how everything sounds where the person listens. It works while
        /// Lantern Audio runs, on whatever they listen on, and never makes
        /// anything louder. Recordings and other people don't get it.
        #[qinvokable]
        fn set_hear(self: Pin<&mut SoundHub>, sound: &QString, strength: f32, on: bool);

        /// Turn the crossfade between mixer setups on or off.
        #[qinvokable]
        fn set_crossfade_by_user(self: Pin<&mut SoundHub>, on: bool);

        /// The mixers to show one after another to go from one setup to
        /// another: {"every": ms, "steps": [mixer, ...], "down": how many
        /// of them go down}. `done`: steps down already taken, when it's
        /// planned again part-way (see `sound_graph::crossfade_on`). Empty
        /// if either doesn't read.
        #[qinvokable]
        fn crossfade_steps(self: &SoundHub, from: &QString, to: &QString, done: i32) -> QString;

        /// Use another mixer setup, or delete the one in use. `mixer` is the
        /// mixer as it is now, only to keep: the sound changes when the page
        /// sends what it shows next. Gives the mixer to show, or "" if that
        /// can't be done.
        #[qinvokable]
        fn switch_setup(self: Pin<&mut SoundHub>, name: &QString, mixer: &QString) -> QString;
        #[qinvokable]
        fn delete_setup(self: Pin<&mut SoundHub>, mixer: &QString) -> QString;

        /// A new setup as a copy of this one, or a new name for this one.
        /// Gives why not, in plain words, or "".
        #[qinvokable]
        fn add_setup(self: Pin<&mut SoundHub>, name: &QString, mixer: &QString) -> QString;
        #[qinvokable]
        fn rename_setup(self: Pin<&mut SoundHub>, name: &QString) -> QString;

        /// Turn "sort new apps into channels" on or off (src/app_sort.rs).
        #[qinvokable]
        fn set_sort_apps_by_user(self: Pin<&mut SoundHub>, on: bool);

        /// Send an app's sound into a channel, as the mixer counts them
        /// (2 = Chat to 8 = Extra 2; the Mic channel takes no apps), and
        /// remember it for that app.
        #[qinvokable]
        fn move_app(self: Pin<&mut SoundHub>, id: i32, channel: i32) -> bool;

        /// Whether an app is remembered for this channel.
        #[qinvokable]
        fn remembers(self: &SoundHub, channel: i32) -> bool;
        /// A channel that was away or hidden becomes a new one: the apps
        /// remembered for the old one no longer go to it.
        #[qinvokable]
        fn forget_apps_of(self: Pin<&mut SoundHub>, channel: i32);

        /// A channel was added (as the mixer counts them): the kept setups
        /// get it too (`Setups::channel_added`). `from` is where its apps
        /// played, with commas between.
        #[qinvokable]
        fn channel_added(self: Pin<&mut SoundHub>, channel: i32, fresh: bool, from: &QString);

        /// Taking these channels away (as the mixer counts them, with commas
        /// between) while others come `back`: where their apps would be
        /// heard by others in another setup but aren't now, or -1
        /// (`Setups::leaks`).
        #[qinvokable]
        fn leaks_elsewhere(self: &SoundHub, going: &QString, back: &QString) -> i32;

        /// The channel an app like this usually goes to (as the mixer counts
        /// them), or -1 when it isn't one we know.
        #[qinvokable]
        fn usual_channel(self: &SoundHub, app: &QString) -> i32;

        /// How loud one app plays, before its channel (0 to 1, as on a
        /// fader), and its own mute. The desktop's sound settings show the
        /// same ones, and the sound system remembers them for the app.
        #[qinvokable]
        fn set_app_level(self: Pin<&mut SoundHub>, id: i32, level: f64) -> bool;
        #[qinvokable]
        fn set_app_mute(self: Pin<&mut SoundHub>, id: i32, on: bool) -> bool;

        /// Listen to the Beacn mic for the picture of your voice behind its
        /// EQ, while that's on screen.
        #[qinvokable]
        fn set_voice_graph(self: Pin<&mut SoundHub>, on: bool);

        /// That picture now: "-" when the mic isn't heard, "" when it has
        /// been silent for a while, else the loudness of each pitch from
        /// 20 Hz to 20 kHz in dB, with commas between.
        #[qinvokable]
        fn voice_graph(self: Pin<&mut SoundHub>) -> QString;

        /// A channel name as it will be kept (the same cleaning as the
        /// device file), or "" when it can't be used.
        #[qinvokable]
        fn clean_channel_name(self: &SoundHub, name: &QString) -> QString;

        /// Take an app out of Lantern's channels: forget the channel kept
        /// for it, and send it back to the desktop's default output.
        #[qinvokable]
        fn forget_app(self: Pin<&mut SoundHub>, id: i32) -> bool;

        /// "Mute the mic" on a real Mic or Studio. The device has no mute of
        /// its own, so every Beacn mic is muted in PipeWire while this is on
        /// (and when one is plugged in again); nothing is sent to the device.
        #[qinvokable]
        fn set_mic_muted(self: Pin<&mut SoundHub>, on: bool);

        /// Make the System channel the computer's default output, or put
        /// back the one there was before.
        #[qinvokable]
        fn set_default_outputs_by_user(self: Pin<&mut SoundHub>, on: bool);

        /// Make the Voice chat mix the computer's default mic, or put back
        /// the one from before.
        #[qinvokable]
        fn set_default_mic_by_user(self: Pin<&mut SoundHub>, on: bool);

        /// Keep putting the default output and mic chosen above back when
        /// something else changes them.
        #[qinvokable]
        fn set_keep_defaults_by_user(self: Pin<&mut SoundHub>, on: bool);

        #[qinvokable]
        fn set_mic_lights_by_user(self: Pin<&mut SoundHub>, on: bool);

        /// Self-test only: change the default output (or mic) the way the
        /// desktop's own sound settings would. False outside the self-test.
        #[qinvokable]
        fn selftest_outside_default(self: Pin<&mut SoundHub>, mic: bool, name: &QString) -> bool;

        /// Self-test only: read PipeWire again now, rather than at the next
        /// idle look. False outside the self-test.
        #[qinvokable]
        fn selftest_look(self: Pin<&mut SoundHub>) -> bool;

        /// The computer's default mic as PipeWire last reported it (for the
        /// self-test).
        #[qinvokable]
        fn default_mic_now(self: &SoundHub) -> QString;

        /// Turn the meters' listeners on while a window that shows meters
        /// is open, and off again (they're passive, but there's no need to
        /// listen with nothing to show).
        #[qinvokable]
        fn set_metering(self: Pin<&mut SoundHub>, on: bool);

        /// The same for the screen of a Mix or Mix Create. Unless a window
        /// shows meters too, the mic isn't listened to: the desktop would
        /// show it as in use all the time.
        #[qinvokable]
        fn set_mix_metering(self: Pin<&mut SoundHub>, on: bool);

        /// Meter positions (0 to 1) since the last call, as a JSON list (-1
        /// for one that isn't listening to its device yet):
        /// Main Out (Your mix), Mic, Chat to Extra 2, then the Stream mix.
        #[qinvokable]
        fn levels(self: Pin<&mut SoundHub>) -> QString;

        /// How loud each app was in that same look, as {"id": 0 to 1}; the
        /// silent ones are left out.
        #[qinvokable]
        fn app_levels(self: &SoundHub) -> QString;

        /// The headphones of the Beacn device with this serial as PipeWire
        /// names them, or "" when they aren't there: where the ear tuning
        /// test plays.
        #[qinvokable]
        fn beacn_output(self: &SoundHub, serial: &QString) -> QString;

        /// The Beacn mic as PipeWire names it, or "" when there's none: what
        /// a mic test records.
        #[qinvokable]
        fn beacn_mic(self: &SoundHub, serial: &QString) -> QString;

        /// Main Out's listening volume on the headphones of the Beacn device
        /// with this serial (0 to 1, as the fader), whether or not Your mix
        /// plays there now; -1 when they aren't there.
        #[qinvokable]
        fn level_on_beacn(self: &SoundHub, serial: &QString) -> f64;

        /// Where this computer's sound is heard now (a node name from
        /// `outputs_json`), or "" when that's nowhere: the default output,
        /// or the listening device when the default is a Lantern channel.
        #[qinvokable]
        fn heard_on(self: &SoundHub) -> QString;

        /// How loud a sound may be on this output (0 to 1, as a fader).
        #[qinvokable]
        fn level_on(self: &SoundHub, output: &QString) -> f64;

        /// The device file as it is on disk (for the self-test).
        #[qinvokable]
        fn saved_config(self: &SoundHub) -> QString;

        /// The computer's default output as PipeWire last reported it (for
        /// the self-test).
        #[qinvokable]
        fn default_output(self: &SoundHub) -> QString;
        /// The real output this computer's sound is heard on now, or "".
        #[qinvokable]
        fn heard_output(self: &SoundHub) -> QString;
    }

    impl cxx_qt::Threading for SoundHub {}
}

use crate::player::Player;
use crate::voice_graph::{Heard, VoiceGraph};
use crate::meters::{self, Meters, Target};
use crate::pw_config;
use crate::sound_graph::{self as sg, Change, Graph, Listen, Mixer, SoundSaved, Tools};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The mixer as the window sends it.
/// The mic's way into a mix that other people hear.
/// The mixer's mic is unplugged and there are others to pick from. (One that
/// isn't Beacn's may be missed with any other left. With Beacn's gone, a
/// webcam is no reason to ask. A Beacn Headset is: up to 1.0.2 it was the
/// mixer's mic without being picked.)
fn mic_gone(g: &Graph, picked: Option<&str>) -> bool {
    let other = picked.is_some_and(|p| !sg::is_beacn_mic(p));
    g.my_mic().is_none() && g.nodes.iter().any(|n| sg::could_be_my_mic(n) && (other || sg::is_beacn(n)))
}

fn is_mic_out(name: &str) -> bool {
    pw_config::MIXES[1..].iter().any(|m| name == format!("{}route.mic.{m}.out", pw_config::PREFIX))
}

fn read_mixer(text: &QString) -> Option<Mixer> {
    serde_json::from_str(&text.to_string()).ok().map(|v| Mixer::from_json(&v))
}

/// What the background thread is asked to do.
enum Job {
    /// Bring the running graph in line with this.
    Sync { mixer: Box<Mixer>, listen: Listen, apps: std::collections::BTreeMap<String, usize>, mic_muted: bool, port: Port, rate: sg::RateChoice, mic_from: Option<String>, mic_lock: Option<std::collections::BTreeMap<String, f32>>, fade: bool, gentle: Gentle, ways: Vec<String> },
    Change(Change),
    Restart,
    /// Look at PipeWire now.
    Look,
    /// Answer once everything asked for before this is done.
    Done(mpsc::SyncSender<()>),
}

/// How a change comes into the person's own ears.
#[derive(Debug, Clone, Default, PartialEq)]
struct Gentle {
    /// Not by their hand on a fader: what gets louder does so in small steps.
    climb: bool,
    /// The channels to bring up from silence, as something new plays there.
    from_silence: Vec<usize>,
    /// In every mix, not only Your mix: what's new there (apps from a
    /// channel that was taken away) isn't heard by others all at once.
    everyone: bool,
}

impl Gentle {
    fn and(&mut self, o: Gentle) {
        self.climb |= o.climb;
        self.everyone |= o.everyone;
        self.from_silence.extend(o.from_silence);
    }
}

/// How long after the last word of it small steps are kept to, at least.
const CLIMB_FOR: Duration = Duration::from_secs(1);
/// How long a helper from before gets to finish.
const FINISHING: Duration = Duration::from_secs(12);
const CLIMB_STEP: Duration = Duration::from_millis(120);

/// A bleep covers the mic: whatever the mixer says, nobody else gets it.
/// (One mixer to a program, so one switch.)
static HUSHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn hushed() -> bool {
    HUSHED.load(std::sync::atomic::Ordering::SeqCst)
}

/// Mute the mic's ways to everyone else at once, without waiting for the
/// worker, which may be busy with a long list of changes.
fn hush_now(ids: Vec<u32>, done: mpsc::Sender<Job>) {
    let work = move || {
        let mut tools = sg::Real::default();
        for id in ids {
            if hushed()
                && let Err(e) = tools.apply(&Change::Mute { id, on: true })
            {
                log::warn!("sound change (bleep): {e}");
            }
        }
        // If the bleep ended meanwhile, this puts it right.
        let _ = done.send(Job::Look);
    };
    if std::thread::Builder::new().name("lantern-bleep".into()).spawn(work).is_err() {
        log::warn!("the bleep's thread couldn't start");
    }
}

/// The Studio's second-port choices: the mix going out (a place in
/// `pw_config::MIXES`) and the channel its sound plays into (the device
/// file's numbering).
type Port = (Option<usize>, Option<usize>, Vec<(String, usize)>);

/// What the background thread tells the window.
struct Report {
    graph: Option<Graph>,
    problem: Option<String>,
    /// The computer's sound was just restarted (and that worked).
    restarted: bool,
    /// The restart was moments ago: PipeWire may still be starting, so a
    /// failed read or missing devices mean "still restarting".
    settling: bool,
    /// Holding the sample rate was given up (see `RateHold::given_up`).
    rate_given_up: bool,
    /// The sound didn't start with Lantern Audio's devices, so they were
    /// taken away.
    undone: bool,
}

/// A note about the sample rate shown in the window is over once the rate
/// is being held again (PipeWire restarted, or another rate was picked).
fn rate_note_over(shown: &str, given_up: bool) -> bool {
    !given_up && [sg::RATE_LEFT, sg::RATE_NOT_KEPT].iter().any(|n| shown == crate::lang::t(n))
}

/// The second port's state for the window (see `port_json` above).
fn port_json(g: &Graph, s: &SoundSaved) -> String {
    let found = g.studio_link(true, 1).is_some() || g.studio_link(false, 1).is_some();
    let echo = match (s.port_out_mix, s.port_in_channel) {
        (Some(m), Some(c)) => s.mixer.routed(m, c + 1),
        _ => false,
    };
    json!({
        "found": found,
        // The rate Lantern Audio holds the computer's sound at (0: none),
        // and the person's choice.
        "rate": sg::wanted_rate(g, s.rate),
        "rateChoice": s.rate.code(),
        "outMix": s.port_out_mix.map_or(-1, |m| m as i64),
        "inChannel": s.port_in_channel.map_or(-1, |c| c as i64 + 1),
        "echo": echo,
    })
    .to_string()
}

/// The other inputs, for the Channel page.
fn inputs_json(g: &Graph, s: &SoundSaved) -> String {
    let list: Vec<_> = sg::inputs(g).iter().map(|n| json!({ "name": n.name, "label": if n.description.is_empty() { &n.name } else { &n.description } })).collect();
    let picked: Vec<_> = s.inputs.iter().map(|(n, c)| json!({ "name": n, "channel": c + 1 })).collect();
    json!({ "list": list, "picked": picked }).to_string()
}

/// How long the sound system may take to write down that a mic was muted.
const MUTE_SAVED: Duration = Duration::from_millis(1500);
/// How long after a restart PipeWire is given to come back.
const SETTLE: Duration = Duration::from_secs(15);

/// How many meters: Main Out, Mic, the seven other channels, Stream mix.
const METERS: usize = 10;

/// The most apps that get a listener of their own. Each is one more stream
/// in the sound system, so there are few, and only for apps that share a
/// channel: one that's alone on its channel is as loud as that.
const APP_METERS: usize = 8;

/// Which apps' own sound to listen to (by serial), each staying in its place
/// so that one coming or going never opens the others' again.
fn app_aims(g: &Graph, before: &[Option<u64>; APP_METERS]) -> [Option<u64>; APP_METERS] {
    let apps = g.apps();
    let shared: Vec<u64> = apps.iter().filter(|a| alone_on(&apps, a).is_none() && a.serial > 0 && !a.muted.unwrap_or(false)).map(|a| a.serial).collect();
    let mut now = before.map(|b| b.filter(|s| shared.contains(s)));
    for s in shared {
        if !now.contains(&Some(s))
            && let Some(free) = now.iter_mut().find(|n| n.is_none())
        {
            *free = Some(s);
        }
    }
    now
}

/// The channel an app has to itself (the device file's numbering).
fn alone_on(apps: &[&sg::Node], a: &sg::Node) -> Option<usize> {
    let c = sg::app_channel(a)?;
    (apps.iter().filter(|b| sg::app_channel(b) == Some(c)).count() == 1).then_some(c)
}

/// The mixer's mic, with its voice work in it.
fn mic_target(g: &Graph) -> Target {
    Target { node: g.mic_heard().unwrap_or_default().0, sink: false, awake: g.has_lantern() }
}

/// What each meter listens to, in the order `levels` gives them. Only
/// nodes that are there now; the rest get no listener.
fn meter_targets(g: &Graph) -> Vec<Target> {
    let sink = |name: String| Target { sink: true, awake: false, node: if g.by_name(&name).is_some() { name } else { String::new() } };
    let mut out = Vec::with_capacity(METERS);
    out.push(sink(pw_config::mix_node(0)));
    out.push(mic_target(g));
    for i in 1..pw_config::CHANNELS.len() {
        out.push(sink(pw_config::channel_node(i)));
    }
    // The Stream mix as apps record it: after Main Out's Stream fader and
    // mute, so a muted Stream mix shows no level.
    let stream = pw_config::mix_mic_node(1);
    out.push(Target { sink: false, awake: false, node: if g.by_name(&stream).is_some() { stream } else { String::new() } });
    out
}

/// Only a Mix's screen shows meters now. It has the mic on a lantern too, so
/// the mic's bar moves whatever page the window is on, while Lantern's
/// channels are on. This keeps the mic open, and "Sound levels" in the Mix's
/// settings says so and turns it off. It doesn't show the Stream mix's own
/// level.
fn only_a_mix(targets: &mut [Target]) {
    if !targets[1].awake {
        targets[1] = Target::default();
    }
    targets[METERS - 1] = Target::default();
}

/// Whether missing devices mean "still restarting": the worker says a
/// restart that worked was moments ago, and the person hasn't turned the
/// sound devices on or off since asking for it.
fn still_restarting(settling: bool, restart_asked: bool) -> bool {
    settling && restart_asked
}

/// The state shown for the sound devices: whether they're turned on, whether
/// PipeWire has them loaded, and whether a restart is still settling.
fn shown_state(enabled: bool, loaded: bool, settling: bool) -> &'static str {
    match (enabled, loaded) {
        (true, true) => "on",
        (false, false) => "off",
        // Moments after a restart the devices may not be there yet.
        (true, false) if settling => "restarting",
        _ => "restart",
    }
}

/// The System channel, in the device file's numbering.
const SYSTEM: usize = 5;
/// The Voice chat mix, by its place in `MIXES`.
const VOICE_CHAT: usize = 2;

#[cfg(windows)]
const NOT_FOUND: &str = "PawOS's sound isn't answering. Restart the computer, then open Lantern Audio again.";
#[cfg(not(windows))]
const NOT_FOUND: &str = "Lantern Audio couldn't find PipeWire, the sound system it works with. Most Linux desktops have it; if yours doesn't, sound devices can't be used.";
const RESTART_FAILED: &str = "Your computer's sound couldn't be restarted from here. Log out and back in, and the change takes effect.";
const EXTRAS_FAILED: &str = "The channels' EQ and other extras stopped working, and so did the work on your voice if your mic isn't a Beacn, so your sound goes straight through without them. Lantern Audio tries again in a minute.";
const UNDONE: &str = "Your computer's sound didn't start with Lantern Audio's channels, so Lantern Audio took them away again and started your sound without them.";
const NO_ROOM: &str = "Your computer's sound system doesn't have room for Lantern Audio's channels, so they weren't added. Your sound stays as it was.";
const NOT_WRITTEN: &str = "Lantern Audio couldn't save its sound-device file in your home folder.";
const KEEP_STOPPED: &str = "Something else on your computer keeps changing your default sound devices, so Lantern Audio stopped putting them back. Turn \"Keep my default sound devices the way I set them\" on the Experimental page off and on to try again.";

pub struct SoundHubRust {
    state: QString,
    problem: QString,
    enabled: bool,
    rename_pending: bool,
    channel_waits: bool,
    name_waits: bool,
    update_pending: bool,
    default_outputs: bool,
    default_mic: bool,
    keep_defaults: bool,
    mic_lights: bool,
    /// Listening to this mic (its node name) only to keep its lights on.
    lights: Option<(String, crate::link_audio::Capture)>,
    /// How the defaults have been put back lately (see `sg::KeepDefaults`).
    keep: sg::KeepDefaults,
    sort_apps: bool,
    mic_level_lock: bool,
    extras: QString,
    hear_sound: QString,
    hear_strength: f32,
    hear_on: bool,
    mic_gone: bool,
    mic_left_muted: bool,
    listen_gone: bool,
    listen_instead: bool,
    setups_json: QString,
    setup: QString,
    fade: bool,
    crossfade: bool,
    bleeping: bool,
    /// Who holds it now, one bit each.
    bleepers: u8,
    bleeps: Vec<crate::player::Player>,
    outputs_json: QString,
    listen_on: QString,
    mics_json: QString,
    other_mic: QString,
    mic_heard: QString,
    mic_shut: bool,
    shut_before: bool,
    mic_from: QString,
    listen_second: QString,
    apps_json: QString,
    mixer_json: QString,
    port_json: QString,
    inputs_json: QString,
    revision: i32,
    saved: SoundSaved,
    sound_path: Option<PathBuf>,
    config: Option<PathBuf>,
    graph: Graph,
    /// PipeWire has been read at least once, so the Beacn mic and the
    /// listening device in `graph` are real.
    read: bool,
    jobs: Option<mpsc::Sender<Job>>,
    meters: Option<Meters>,
    metering: bool,
    /// The apps with a listener of their own, and what `levels` found.
    app_aims: [Option<u64>; APP_METERS],
    app_levels: QString,
    /// A window shows meters, and the screen of a Mix does.
    window_metering: bool,
    mix_metering: bool,
    /// PipeWire restarted or went away since the meters were made: their
    /// listeners belong to the old one, so they're made again.
    remeter: bool,
    voice_graph: Option<VoiceGraph>,
    /// What plays the test sound.
    chime: Option<Player>,
    /// When meters that were missing were last opened again.
    meters_tried: Option<Instant>,
    /// The person asked for a restart, and hasn't turned the sound devices
    /// on or off since. Turned on or off after it, the devices need another
    /// restart: missing devices then mean "restart", not "restarting".
    restart_asked: bool,
    /// The room for devices added by an older version was asked for already.
    room_asked: bool,
}

impl Default for SoundHubRust {
    fn default() -> Self {
        let sound_path = sg::sound_path();
        let config = pw_config::config_path();
        let mut saved = sound_path.as_deref().map(|p| sg::load_or_new(p, config.as_deref())).unwrap_or_default();
        saved.keep_ways();
        Self {
            state: QString::from("starting"),
            problem: QString::default(),
            enabled: config.as_ref().is_some_and(|c| c.exists()),
            rename_pending: false,
            channel_waits: false,
            name_waits: false,
            update_pending: false,
            default_outputs: saved.default_outputs,
            default_mic: saved.default_mic,
            keep_defaults: saved.keep_defaults,
            mic_lights: saved.mic_lights,
            lights: None,
            keep: sg::KeepDefaults::default(),
            sort_apps: saved.sort_apps,
            mic_level_lock: saved.mic_level_lock,
            extras: QString::default(),
            hear_sound: QString::from(&saved.hear.sound),
            hear_strength: saved.hear.strength,
            hear_on: saved.hear.on,
            mic_gone: false,
            mic_left_muted: false,
            listen_gone: false,
            listen_instead: false,
            setups_json: QString::from(&json!(saved.setups.names()).to_string()),
            setup: QString::from(&saved.setups.active()),
            fade: saved.fade,
            crossfade: saved.crossfade,
            bleeping: false,
            bleepers: 0,
            bleeps: Vec::new(),
            outputs_json: QString::from("[]"),
            listen_on: QString::default(),
            listen_second: QString::from(saved.listen_second.as_deref().unwrap_or("")),
            apps_json: QString::from("[]"),
            mics_json: QString::from("[]"),
            other_mic: QString::default(),
            mic_heard: QString::default(),
            mic_shut: false,
            shut_before: false,
            mic_from: QString::default(),
            mixer_json: QString::from(&saved.mixer.to_json().to_string()),
            port_json: QString::from(&port_json(&Graph::default(), &saved)),
            inputs_json: QString::from(&inputs_json(&Graph::default(), &saved)),
            revision: 0,
            saved,
            sound_path,
            config,
            graph: Graph::default(),
            read: false,
            jobs: None,
            meters: None,
            metering: false,
            app_aims: [None; APP_METERS],
            app_levels: QString::default(),
            window_metering: false,
            mix_metering: false,
            remeter: false,
            voice_graph: None,
            chime: None,
            meters_tried: None,
            restart_asked: false,
            room_asked: false,
        }
    }
}

fn selftest() -> bool {
    std::env::var("LANTERN_SELFTEST").is_ok_and(|v| v == "1")
}

/// How long PipeWire may stay unreadable after a restart from here before
/// Lantern's devices are blamed for it.
const GIVE_UP: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 60 });

/// How often starting the sound without them is tried (over 2.5 minutes).
const TRIES: u32 = 6;

/// Notices that the sound doesn't work with Lantern's devices in it, and
/// brings it back without them, trying again until it's there.
#[derive(Default)]
struct Rescue {
    /// Lantern's devices were there when the sound was last fine, or since.
    ours: bool,
    /// The number of crashes last heard, and when the recent ones were.
    crashes: Option<u32>,
    recent: Vec<Instant>,
    /// Restarted from here and not read since: when, and the failed reads.
    unread: Option<(Instant, u32)>,
    /// The devices are away and the sound isn't back yet.
    active: bool,
    /// When starting it was last tried, and how often.
    tried: Option<(Instant, u32)>,
}

impl Rescue {
    /// Look at PipeWire's health. True when the devices were taken away.
    /// `loaded`: it answered just now with Lantern's devices in it, so a
    /// service systemd calls failed isn't the one that's running.
    fn look(&mut self, tools: &mut dyn Tools, loaded: bool) -> bool {
        let h = tools.health();
        self.ours |= h.ours;
        if let Some(before) = self.crashes.replace(h.crashes) {
            // (Started by hand, the count begins at 0 again.)
            let new = h.crashes.checked_sub(before).unwrap_or(h.crashes);
            self.recent.extend((0..new.min(10)).map(|_| Instant::now()));
        }
        self.recent.retain(|t| t.elapsed() < Duration::from_secs(60));
        let never_back = self.unread.is_some_and(|(t, n)| t.elapsed() >= GIVE_UP && n >= 4);
        let broken = h.failed && !loaded || self.recent.len() >= 3 || never_back;
        let mut taken = false;
        if broken && (h.ours || self.ours && !self.active) {
            match tools.take_away() {
                Ok(()) => {
                    log::warn!("the sound doesn't work with Lantern Audio's devices; took them away and starting it without");
                    (self.active, self.tried, taken) = (true, None, true);
                    self.recent.clear();
                }
                Err(e) => log::warn!("couldn't take Lantern Audio's devices away: {e}"),
            }
        }
        // Each try waits longer than the one before, and there's an end.
        let tries = self.tried.map_or(0, |(_, n)| n);
        if self.active && tries < TRIES && self.tried.is_none_or(|(t, n)| t.elapsed() >= Duration::from_secs(10 * u64::from(n))) {
            if let Err(e) = tools.revive(tries > 0) {
                log::warn!("starting the sound without Lantern Audio's devices: {e}");
            }
            self.tried = Some((Instant::now(), tries + 1));
        }
        taken
    }

    /// The sound is on its way back.
    fn trying(&self) -> bool {
        self.active && self.tried.is_none_or(|(_, n)| n < TRIES)
    }

    /// PipeWire answered, with Lantern's devices in it or not.
    fn fine(&mut self, loaded: bool) {
        self.unread = None;
        self.ours = loaded;
        self.active &= loaded;
    }
}

/// The background thread: runs the tools, and every two seconds reads the
/// graph and puts right anything that drifted (a new app, a device that
/// came or went).
fn worker(mut tools: Box<dyn Tools>, jobs: mpsc::Receiver<Job>, report: impl Fn(Report) + Send + 'static) {
    let mut want: Option<(Mixer, Listen, std::collections::BTreeMap<String, usize>, Port)> = None;
    // Jobs taken off the queue but not done yet.
    let mut waiting: std::collections::VecDeque<Job> = std::collections::VecDeque::new();
    // The sample rate picked, and how it's held (only our own is ever
    // cleared, and one that goes away is put back once, calmly).
    let mut rate = sg::RateChoice::Auto;
    let mut rate_hold = sg::RateHold::default();
    let mut moved = Vec::new();
    // How often each app's move timed out (by serial).
    let mut timed_out: std::collections::HashMap<u64, u8> = std::collections::HashMap::new();
    // Look often while Lantern Audio's devices are loaded (apps come and
    // go), and only now and then while they aren't.
    let mut every = Duration::from_secs(2);
    // Kept until a report carries them (a read that came back garbled
    // isn't reported).
    let mut problem = None;
    let mut restarted = false;
    let mut restarted_at: Option<Instant> = None;
    let mut rescue = Rescue::default();
    // Lantern's devices were taken away (kept like `problem`).
    let mut undone = false;
    // The person's own default output, not put back yet (WirePlumber keeps
    // it, and it may still be starting), and the tries left.
    let mut defaults_later: Vec<(Change, u8)> = vec![];
    // "Mute the mic", and whether it was turned off and the mic still has to
    // be unmuted (once).
    let mut mic_muted = false;
    let mut unmute = false;
    let mut muted_at: Option<Instant> = None;
    // "Keep my mic's level".
    let mut mic_lock = None;
    let mut fade = false;
    // The ways through the extras' helper that stay in place.
    let mut ways: Vec<String> = Vec::new();
    let mut level_lock = sg::MicLevelLock::default();
    let mut mic_pick: Option<String> = None;
    let mut mic_used: Option<String> = None;
    // The cookie of the PipeWire last read: a new one means PipeWire
    // restarted (maybe not from here), so apps' serials start again.
    let mut cookie: Option<u64> = None;
    // The picked listening device is unplugged: Your mix waits in silence.
    let mut listen_gone = false;
    // The device Your mix last played on (its name and node), and whether
    // it has been looked at since the start: Your mix landing on another
    // one, or on the same one back as a new node it isn't playing on yet,
    // comes up from silence.
    let mut heard_on: Option<(String, u32)> = None;
    // The second port's level last round, to see that its climb moves.
    let mut port_before: Option<f32> = None;
    let mut heard_before = false;
    // Main Out's way out, who's picked and where it was to go, when planned:
    // looked at again right before it moves (see below).
    let mut listen_check: Option<(u32, Option<String>, Option<String>, Option<String>)>;
    // Main Out's second step this round: its node, this round's step and
    // where it's going.
    let mut you_step: Option<(u32, f32, f32)>;
    // The channels' extras, whether their helper has work, and its last
    // trouble (told once).
    let mut extras = crate::fx::Runner::default();
    let mut extras_on = false;
    let mut extras_trouble: Option<String> = None;
    let mut extras_told = false;
    // A helper from before is still finishing, since then.
    let mut finishing: Option<Instant> = None;
    // Small steps are kept to, since then; what to bring up from silence;
    // and how many steps in a row it's been.
    let mut climbing: Option<Instant> = None;
    let mut from_silence: Vec<String> = Vec::new();
    // Those on their way back from a lane that broke.
    let mut returning: Vec<String> = Vec::new();
    let mut climbs = 0;
    let mut last_step: Vec<Change> = Vec::new();
    // For the other mixes too, not only the person's own.
    let mut everyone = false;
    loop {
        you_step = None;
        // Where Your mix was heard before this round, for when this round's
        // move doesn't go through (see below).
        let heard_was = heard_on.clone();
        if waiting.is_empty() {
            let until = Instant::now() + every;
            loop {
                // While the extras' helper has work, it's looked at often:
                // if it stops, the sound goes straight again at once.
                let left = until.saturating_duration_since(Instant::now());
                match jobs.recv_timeout(if extras_on { left.min(Duration::from_millis(200)) } else { left }) {
                    Ok(j) => waiting.push_back(j),
                    Err(mpsc::RecvTimeoutError::Timeout) if extras_on && tools.extras_ok() && Instant::now() < until => continue,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
                break;
            }
        }
        // While a knob turns, changes come faster than PipeWire takes them.
        // Only the newest counts, so a mute never waits behind old levels.
        while let Ok(mut j) = jobs.try_recv() {
            if let (Some(Job::Sync { .. }), Job::Sync { gentle: new, .. }) = (waiting.back(), &mut j)
                && let Some(Job::Sync { gentle, .. }) = waiting.pop_back()
            {
                new.and(gentle);
            }
            // An app's own fader too: only where it is now counts.
            if let (Some(Job::Change(Change::Level { id: a, .. })), Job::Change(Change::Level { id: b, .. })) = (waiting.back(), &j)
                && a == b
            {
                waiting.pop_back();
            }
            waiting.push_back(j);
        }
        let job = waiting.pop_front();
        match job {
            Some(Job::Sync { mixer, listen, apps, mic_muted: m, port, rate: r, mic_from, mic_lock: l, fade: f, gentle, ways: w }) => {
                ways = w;
                if gentle != Gentle::default() || want.is_none() {
                    // (The first one too: Lantern Audio may have been closed
                    // in the middle of a climb.)
                    climbing = Some(Instant::now());
                    climbs = 0;
                    everyone |= want.is_none() || gentle.everyone;
                }
                from_silence.extend(gentle.from_silence.iter().map(|c| pw_config::CHANNELS[*c].to_string()));
                mic_lock = l;
                fade = f;
                if r != rate {
                    rate_hold.afresh(false);
                }
                rate = r;
                if mic_pick.is_some() && mic_from.is_none() {
                    // Let go of on purpose: not the one to stay with.
                    mic_used = None;
                }
                mic_pick = mic_from;
                unmute = !m && (unmute || mic_muted);
                mic_muted = m;
                want = Some((*mixer, listen, apps, port));
            }
            Some(Job::Change(c)) => {
                if let Change::Default(d) | Change::DefaultMic(d) = &c {
                    defaults_later.retain(|(l, _)| std::mem::discriminant(l) != std::mem::discriminant(&c));
                    if d.as_ref().is_none_or(|d| !d.starts_with(pw_config::PREFIX)) {
                        defaults_later.push((c.clone(), 10));
                    }
                }
                if !rescue.active && let Err(e) = tools.apply(&c) {
                    log::warn!("sound change ({}): {e}", c.kind());
                }
            }
            Some(Job::Restart) => {
                let ours = tools.health().ours;
                rescue.ours |= ours;
                if ours && !tools.room() && tools.take_away().is_ok() {
                    undone = true;
                    problem = Some(NO_ROOM.to_string());
                }
                // The sound system writes a mute down about a second after it
                // was set, and what isn't written comes back open.
                if let Some(t) = muted_at.filter(|_| mic_muted && !selftest()) {
                    std::thread::sleep(MUTE_SAVED.saturating_sub(t.elapsed()));
                }
                match if mic_muted { tools.restart_muted(mic_pick.as_deref().or(mic_used.as_deref())) } else { tools.restart() } {
                    Ok(()) => {
                        restarted = true;
                        restarted_at = Some(Instant::now());
                        rescue.unread = Some((Instant::now(), 0));
                    }
                    Err(e) => {
                        log::warn!("restarting PipeWire: {e}");
                        // (It may have taken too long and still be at it.)
                        rescue.unread = Some((Instant::now(), 0));
                        problem = Some(RESTART_FAILED.to_string());
                    }
                }
                // (Looked at sooner while the mic is muted: it comes back
                // live after a restart until it's muted again.)
                std::thread::sleep(Duration::from_millis(if selftest() { 50 } else if mic_muted { 100 } else { 1500 }));
                moved.clear();
                timed_out.clear();
            }
            Some(Job::Done(tell)) => {
                let _ = tell.send(());
                continue;
            }
            Some(Job::Look) | None => {}
        }
        let settling = restarted_at.is_some_and(|t| t.elapsed() < SETTLE);
        let mut graph = match tools.dump() {
            Ok(text) => sg::parse(&text),
            Err(e) => {
                log::debug!("reading PipeWire: {e}");
                // (No extras to watch over until it can be read again.)
                extras_on = false;
                // No sound at all, just after a restart or since the login:
                // if Lantern's devices are what it stopped on, they go.
                if let Some((_, n)) = &mut rescue.unread {
                    *n += 1;
                }
                if rescue.look(&mut *tools, false) {
                    undone = true;
                    restarted_at = Some(Instant::now());
                }
                every = every.max(Duration::from_secs(1));
                if settling || rescue.trying() {
                    // Still coming back from the restart: look again soon.
                    every = if mic_muted { Duration::from_millis(200) } else { Duration::from_secs(1) };
                }
                report(Report { graph: None, problem: problem.take(), restarted: std::mem::take(&mut restarted), settling: settling || rescue.trying(), rate_given_up: rate_hold.given_up(), undone: std::mem::take(&mut undone) });
                continue;
            }
        };
        // pw-dump can print a list that doesn't read (seen while things
        // change). A running PipeWire always lists some nodes, so an empty
        // graph is a bad read, not an empty PipeWire: look again soon,
        // rather than tell the window (and the device file) that nothing
        // is there.
        if graph.nodes.is_empty() {
            log::debug!("PipeWire's list didn't read; looking again");
            every = Duration::from_secs(1);
            continue;
        }
        // It may answer in between two crashes, too.
        if cookie != graph.cookie && rescue.look(&mut *tools, graph.has_lantern()) {
            undone = true;
            restarted_at = Some(Instant::now());
            cookie = graph.cookie;
            extras_on = false;
            every = Duration::from_secs(1);
            report(Report { graph: None, problem: problem.take(), restarted: std::mem::take(&mut restarted), settling: true, rate_given_up: rate_hold.given_up(), undone: std::mem::take(&mut undone) });
            continue;
        }
        rescue.fine(graph.has_lantern());
        // Something else than Lantern's is set: it worked, or the person
        // picked another one.
        defaults_later.retain(|(c, tries)| {
            let now = if matches!(c, Change::Default(_)) { &graph.configured_default } else { &graph.configured_mic };
            *tries > 0 && now.as_ref().is_none_or(|d| d.starts_with(pw_config::PREFIX))
        });
        if !rescue.active {
            for (c, tries) in &mut defaults_later {
                *tries -= 1;
                if let Err(e) = tools.apply(c) {
                    log::debug!("default device, again: {e}");
                }
            }
        }
        // Nothing picked: stay with the one already in use, so another one
        // plugged in never takes over (PipeWire's order isn't theirs).
        graph.mic_pick = mic_pick.clone().or(mic_used.clone());
        mic_used = graph.my_mic().map(|n| n.name.clone()).or(mic_used);
        // PipeWire restarted since the last read, even from outside (say
        // `systemctl --user restart pipewire`): its serials start again, so
        // a new app could have the serial of one handled before and be
        // skipped. Every app is looked at again.
        if graph.cookie.is_some() {
            if cookie.is_some() && cookie != graph.cookie {
                log::debug!("PipeWire restarted; looking at every app again");
                moved.clear();
                timed_out.clear();
                // Its devices play straight from the start: nothing was
                // lost that has to come back from silence.
                extras = crate::fx::Runner::default();
                // Its settings started again too: a rate it holds now isn't
                // Lantern Audio's.
                rate_hold.afresh(true);
            }
            if cookie.is_none() {
                rate_hold.recall(tools.rate_memory(), graph.cookie);
            }
            cookie = graph.cookie;
        }
        // A muted mic is looked at often while it may come back unmuted (just
        // after a restart, or while it's not there), so it's muted again
        // within a moment; one that's there and muted needs no more than
        // the usual look.
        let mic_away = sg::my_mics(&graph).next().is_none();
        every = if mic_muted && settling {
            Duration::from_millis(500)
        } else if mic_muted && mic_away {
            Duration::from_secs(1)
        } else { Duration::from_secs(if settling && !graph.has_lantern() {
            1
        } else if graph.has_lantern() || mic_muted || mic_lock.is_some() || sg::wanted_rate(&graph, rate) != 0 {
            // (Also while the sound is held at a rate: a Studio's second
            // port plugged in again gets its 96 kHz back at once.)
            2
        } else {
            10
        }) };
        // The mic's mute holds whether or not Lantern's devices are on.
        let mut changes = sg::plan_mic_mute(&graph, mic_muted, unmute);
        // (Kept until there's a mic: one that's away now may come back as it
        // was, muted.)
        unmute &= mic_away;
        if mic_muted && !changes.is_empty() {
            muted_at = Some(Instant::now());
        }
        // A mute comes before everything else in this look: letting go of the
        // extras' helper below can take it a moment.
        changes.retain(|c| {
            let now = matches!(c, Change::SourceMute { on: true, .. });
            if now && let Err(e) = tools.apply(c) {
                log::warn!("sound change ({}): {e}", c.kind());
                return true;
            }
            !now
        });
        changes.extend(level_lock.plan(&graph, mic_lock.as_ref()));
        // The sample rate holds whether or not Lantern's devices are on: a
        // Studio's second port needs 96 kHz either way.
        let rate_want = sg::wanted_rate(&graph, rate);
        let (rate_change, rate_note) = rate_hold.plan(&graph, rate_want, Instant::now());
        if let Some(c) = rate_change {
            let done = tools.apply(&c);
            if let Err(e) = &done {
                log::warn!("sound change ({}): {e}", c.kind());
            }
            rate_hold.done(&c, done.is_ok(), graph.cookie);
        }
        if let Some(n) = rate_note {
            problem = Some(n.to_string());
        }
        let mut fades = Vec::new();
        listen_check = None;
        let mut silenced: Vec<String> = Vec::new();
        // Lantern Audio was closed and opened again at once: the helper from
        // before is still letting go of the sound. It's left to finish that,
        // or two would play the same sound.
        let from_before = !tools.extras_ours() && crate::fx::helper_there(&graph);
        finishing = from_before.then(|| finishing.unwrap_or_else(Instant::now));
        let wait = finishing.is_some_and(|t| t.elapsed() < FINISHING);
        let look = match &want {
            _ if wait => crate::fx::Look { through: crate::fx::taken(&graph), soon: true, ..Default::default() },
            Some((mixer, ..)) if graph.has_lantern() => extras.look(&graph, &mixer.fx, &ways, climbing.is_some() && climbs < 20, Instant::now()),
            _ => {
                extras = crate::fx::Runner::default();
                crate::fx::Look::default()
            }
        };
        let trouble = if wait { None } else { tools.extras(&look.orders).err() };
        if trouble != extras_trouble {
            if let Some(e) = &trouble {
                log::warn!("{e}");
            }
            extras_trouble = trouble;
        }
        // Said once, as soon as it matters: when an extra that's on (not
        // only kept ready) can't do its work.
        let failing = extras_trouble.as_ref().is_some_and(|e| e.ends_with("keeps stopping")) && want.as_ref().is_some_and(|(m, ..)| m.fx.any());
        if failing && !extras_told {
            problem = Some(EXTRAS_FAILED.to_string());
        }
        extras_told = failing;
        extras_on = !look.orders.lanes.is_empty() && extras_trouble.is_none();
        if look.soon && extras_trouble.is_none() {
            every = Duration::from_millis(300);
        }
        graph.through = look.through;
        // (The mic's lane is made by the helper itself: without one there's
        // nothing to listen to, so the mic is heard straight.)
        if extras_trouble.is_some() {
            graph.through.retain(|t| t != crate::fx::MIC);
        }
        // (Also when it was lost before this app opened.)
        let stranded = crate::fx::stranded(&graph);
        if !look.lost.is_empty() || !stranded.is_empty() {
            // What an extra held down comes back from silence.
            for id in look.lost.into_iter().chain(stranded) {
                // (The surround output is heard in a channel.)
                let id = match &want {
                    Some((m, ..)) if id == crate::fx::SURROUND => m.surround_channel().map_or(id, |c| pw_config::CHANNELS[c].to_string()),
                    _ => id,
                };
                if !returning.contains(&id) {
                    returning.push(id.clone());
                }
                from_silence.push(id);
            }
            everyone = true;
            climbing = Some(Instant::now());
            climbs = 0;
        }
        if let Some((mixer, listen, apps, port)) = &want
            && graph.has_lantern()
        {
            let mic = graph.my_mic().map(|n| n.name.clone());
            let picked = listen.on.clone();
            let usual = listen.usual.clone();
            let device = sg::listening_device_or(&graph, picked.as_deref(), usual.as_deref());
            let surround = mixer.surround_channel();
            let mut mixer = mixer.clone();
            mixer.you[0] = listen.level(device.as_deref(), mixer.you[0]);
            // While the picked device is gone, Main Out rests at silence, so
            // however it comes back (here, or by the sound system itself
            // linking it again) it climbs from there.
            if device.is_none() && picked.is_some() {
                mixer.you[0] = 0.0;
            }
            if hushed() {
                mixer.hush_mic();
            }
            // Your mix on a device it wasn't playing on a moment ago (back
            // after an unplug or a sleep, picked or not, or moved to
            // another one): it starts from silence and comes up in small
            // steps, never straight to its level. (The same device back as
            // a new node the sound system already plays on at a level is
            // left as it is.)
            let now = device.as_ref().and_then(|d| graph.by_name(d).map(|n| (d.clone(), n.id)));
            let same = now.as_ref().zip(heard_on.as_ref()).is_some_and(|(a, b)| a.0 == b.0);
            let playing = graph
                .by_name(&format!("{}listen.out", pw_config::PREFIX))
                .is_some_and(|n| now.as_ref().is_some_and(|(d, _)| n.sends_to.contains(d)) && n.level.is_some_and(|l| l > 0.01));
            if now.is_some() && now != heard_on && heard_before && !(same && playing) {
                mixer.you[0] = 0.0;
                climbing = Some(Instant::now());
                climbs = 0;
            }
            heard_on = now;
            heard_before = true;
            let listen = device;
            // Back after being unplugged: Your mix comes up from silence in
            // small steps, as anything that returns does.
            if listen.is_none() && picked.is_some() {
                listen_gone = true;
            } else if listen.is_some() && std::mem::take(&mut listen_gone) {
                climbing = Some(Instant::now());
                climbs = 0;
            }
            listen_check = graph.by_name(&format!("{}listen.out", pw_config::PREFIX)).map(|n| (n.id, picked, usual, listen.clone()));
            let mut mix_changes = sg::plan(&graph, &mixer, mic.as_deref(), listen.as_deref());
            mix_changes.extend(sg::plan_port_level(&graph, &mixer, port.0));
            // (Only while it really moves: a step PipeWire keeps turning
            // down waits for the usual look.)
            let port_now = graph.by_name(&format!("{}.out", pw_config::port_out_name())).and_then(|n| n.level);
            if sg::port_rising(&graph, &mixer, port.0) && port_now != port_before {
                every = every.min(CLIMB_STEP);
            }
            port_before = port_now;
            let held = sg::hold_raise(&graph, &mut mix_changes, listen.as_deref());
            if held {
                // Moving takes PipeWire a moment; look again soon.
                every = Duration::from_millis(300);
            }
            if wait {
                // What it has sent straight already isn't sent back to it.
                mix_changes.retain(|c| !matches!(c, Change::Target { to, .. } if crate::fx::lanes().any(|id| *to == crate::fx::sink(id))));
            }
            // Only a climb that has got there ends one, never the clock: a
            // slow or failed read in the middle must not let it all go.
            // Main Out's level as wanted this round (once nothing holds its
            // rise back), for a second step below.
            let lo_id = graph.by_name(&format!("{}listen.out", pw_config::PREFIX)).map(|n| n.id);
            let you_want = lo_id.and_then(|id| mix_changes.iter().find_map(|c| match c {
                Change::Level { id: i, level } if *i == id => Some((id, *level)),
                _ => None,
            }));
            if let Some(since) = climbing {
                silenced = std::mem::take(&mut from_silence);
                let more = sg::climb(&graph, &mut mix_changes, &silenced, &returning, everyone);
                // Main Out climbing back: a second step of the same size
                // follows a moment after this round's (a round takes the
                // sound system a while to read), so it takes about three
                // seconds, never a bigger step.
                you_step = you_want.and_then(|(id, want)| {
                    let step = mix_changes.iter().find_map(|c| match c {
                        Change::Level { id: i, level } if *i == id => Some(*level),
                        _ => None,
                    })?;
                    (step < want - 0.005).then_some((id, step, want))
                });
                if more {
                    // (Once nothing gets any louder, what's left waits for
                    // a link. It's still held down, only looked at less
                    // often, and nothing else waits for it.)
                    let levels: Vec<_> = mix_changes.iter().filter(|c| matches!(c, Change::Level { .. })).cloned().collect();
                    climbs = if levels.is_empty() || levels == last_step { climbs + 1 } else { 0 };
                    last_step = levels;
                    every = if climbs < 20 { CLIMB_STEP } else { every.min(Duration::from_secs(2)) };
                } else if held {
                    // Your mix's rise waits for its move, which can take a
                    // busy PC longer than any climb: it's still to come, in
                    // steps.
                } else if since.elapsed() >= CLIMB_FOR {
                    returning.clear();
                    climbing = None;
                    everyone = false;
                } else {
                    every = every.min(CLIMB_FOR);
                }
            }
            sg::quieter_first(&graph, &mut mix_changes);
            if fade {
                fades = sg::fades(&graph, &mut mix_changes);
            }
            changes.extend(mix_changes);
            let saved = SoundSaved { port_out_mix: port.0, port_in_channel: port.1, inputs: port.2.clone(), mixer, ..SoundSaved::default() };
            changes.extend(sg::plan_port(&graph, &saved.port_routes(&graph)));
            changes.extend(sg::plan_apps(&graph, apps, surround, &mut moved));
        }
        let mut stalled = false;
        // Nodes a change failed for: the rest for them waits for the next
        // round, so a device never gets a level meant for another one. A
        // mute always goes through.
        let mut failed: Vec<u32> = vec![];
        // Main Out's move, and what goes with it, waits for the next round.
        let mut listen_waits = false;
        if !fades.is_empty() {
            // Mutes that don't fade, like the mic's, don't wait for it, and
            // a fade in waits for what gets quieter.
            let level = |id: &u32| graph.nodes.iter().find(|n| n.id == *id).and_then(|n| n.level);
            let (now, later) = changes.into_iter().partition::<Vec<_>, _>(|c| match c {
                sg::Change::Mute { on, .. } | sg::Change::SourceMute { on, .. } => *on,
                sg::Change::Level { id, level: to } => level(id).is_none_or(|l| *to < l),
                _ => false,
            });
            changes = later;
            for c in &now {
                if let Err(e) = tools.apply(c) {
                    log::warn!("sound change ({}): {e}", c.kind());
                    if let sg::Change::Level { id, .. } = c {
                        failed.extend(sg::both_ends(&graph, *id));
                    }
                }
            }
            fades.retain(|f| !failed.contains(&f.id));
            failed.extend(tools.fade(&fades));
        }
        for (i, c) in changes.iter().enumerate() {
            let node = match c {
                sg::Change::Target { id, .. } | sg::Change::Level { id, .. } | sg::Change::Mute { id, on: false } => Some(*id),
                _ => None,
            };
            if node.is_some_and(|id| failed.contains(&id)) {
                continue;
            }
            // Before Your mix moves, the devices are read again: a device
            // that went or came since this was planned (a wake, a cable)
            // must not get a move meant for before.
            if let Some((lo, picked, usual, chose)) = &listen_check
                && node == Some(*lo)
            {
                if !listen_waits
                    && matches!(c, sg::Change::Target { .. })
                    && let Ok(text) = tools.dump()
                {
                    let now = sg::parse(&text);
                    listen_waits = !now.nodes.is_empty() && sg::listening_device_or(&now, picked.as_deref(), usual.as_deref()) != *chose;
                    if listen_waits {
                        log::debug!("the listening device changed while Your mix's move was planned; planning it again");
                        every = Duration::from_millis(300);
                    }
                }
                if listen_waits {
                    continue;
                }
            }
            // A bleep began since this was planned.
            if hushed() && matches!(c, sg::Change::Mute { id, on: false } if graph.nodes.iter().any(|n| n.id == *id && is_mic_out(&n.name))) {
                continue;
            }
            if let Err(e) = tools.apply(c) {
                log::warn!("sound change ({}): {e}", c.kind());
                failed.extend(node.into_iter().flat_map(|id| sg::both_ends(&graph, id)));
                // "Mute the mic" turned off: tried again next round, or the
                // mic would stay muted while the page shows it on.
                if matches!(c, sg::Change::SourceMute { on: false, .. }) {
                    unmute = true;
                }
                if e.ends_with("took too long") {
                    // PipeWire isn't answering: don't wait a few seconds on
                    // each of the rest. The mixer's changes are planned
                    // again next time; app moves are only planned once per
                    // app, so the ones not tried are let go of to try
                    // again. The one that timed out is tried twice more,
                    // then let be, so an app PipeWire never answers for
                    // can't hold up the rest every second.
                    let mut again = i + 1;
                    if let sg::Change::Target { id, .. } = c
                        && let Some(serial) = graph.nodes.iter().find(|n| n.id == *id).map(|n| n.serial)
                    {
                        let n = timed_out.entry(serial).or_insert(0);
                        *n += 1;
                        if *n <= 2 {
                            again = i;
                        }
                    }
                    sg::retry_app_moves(&graph, &changes[again..], &mut moved);
                    if changes[i + 1..].iter().any(|c| matches!(c, sg::Change::SourceMute { on: false, .. })) {
                        unmute = true;
                    }
                    every = Duration::from_secs(1);
                    stalled = true;
                    break;
                }
            }
        }
        if stalled || !failed.is_empty() {
            // Not everything went through, so what was to start from silence
            // may not have.
            from_silence.extend(silenced);
            // Nor Your mix's move from silence, if it was Main Out's that
            // didn't: the next round starts it from silence again, never at
            // the level it had elsewhere.
            let lo = graph.by_name(&format!("{}listen.out", pw_config::PREFIX)).map(|n| n.id);
            if stalled || lo.is_some_and(|id| failed.contains(&id)) {
                heard_on = heard_was;
            }
        }
        if let Some((id, step, want)) = you_step
            && !stalled
            && !listen_waits
            && !failed.contains(&id)
        {
            std::thread::sleep(CLIMB_STEP);
            // Anything that came meanwhile (a lower level, a mute) goes
            // first: the second step would be planned from before it.
            while let Ok(mut j) = jobs.try_recv() {
                if let (Some(Job::Sync { .. }), Job::Sync { gentle: new, .. }) = (waiting.back(), &mut j)
                    && let Some(Job::Sync { gentle, .. }) = waiting.pop_back()
                {
                    new.and(gentle);
                }
                waiting.push_back(j);
            }
            if !waiting.iter().any(|j| matches!(j, Job::Sync { .. })) {
                let next = (step + sg::RISE).min(want);
                if let Err(e) = tools.apply(&Change::Level { id, level: next }) {
                    log::warn!("sound change (level): {e}");
                }
            }
        }
        // After a timeout, don't wait on PipeWire again to read it back;
        // nor while a climb goes on (the next round reads it anyway).
        if (!changes.is_empty() || !fades.is_empty())
            && !stalled
            && climbing.is_none()
            && let Ok(text) = tools.dump()
        {
            let again = sg::parse(&text);
            if !again.nodes.is_empty() {
                let through = std::mem::take(&mut graph.through);
                graph = again;
                graph.through = through;
                graph.mic_pick = mic_pick.clone().or(mic_used.clone());
            }
        }
        report(Report { graph: Some(graph), problem: problem.take(), restarted: std::mem::take(&mut restarted), settling, rate_given_up: rate_hold.given_up(), undone: std::mem::take(&mut undone) });
    }
}

impl qobject::SoundHub {
    fn rs(self: Pin<&mut Self>) -> &mut SoundHubRust {
        // SAFETY: SoundHubRust is Unpin; only the Qt side needs a stable address.
        unsafe { self.rust_mut().get_unchecked_mut() }
    }

    /// Start the background thread the first time it's needed.
    fn send(mut self: Pin<&mut Self>, job: Job) {
        if self.rust().jobs.is_none() {
            let config = self.rust().config.clone();
            let tools: Box<dyn Tools> = if selftest() { Box::new(sg::Pretend::new(config)) } else { Box::new(sg::Real::default()) };
            let (tx, rx) = mpsc::channel();
            let qt = self.qt_thread();
            let spawned = std::thread::Builder::new().name("lantern-sound".into()).spawn(move || {
                worker(tools, rx, move |r| {
                    let _ = qt.queue(move |hub| hub.take_report(r));
                })
            });
            if let Err(e) = spawned {
                log::warn!("couldn't start the sound thread: {e}");
                return;
            }
            // After the computer sleeps, the whole sound setup is looked at
            // again at once rather than at the next slow look.
            let woke = tx.clone();
            crate::wake::on_wake(move || if woke.send(Job::Look).is_ok() { crate::wake::Heard::Done } else { crate::wake::Heard::Gone });
            if !selftest() {
                // An app that starts to play is listed at once.
                let changed = tx.clone();
                crate::sound_notice::start(move || changed.send(Job::Look).is_ok());
            }
            self.as_mut().rs().jobs = Some(tx);
        }
        if let Some(tx) = &self.rust().jobs {
            let _ = tx.send(job);
        }
    }

    fn sync_job(&self) -> Job {
        let s = &self.rust().saved;
        Job::Sync {
            gentle: Gentle::default(),
            ways: s.ways(),
            mixer: Box::new(s.in_use()),
            listen: s.listen(),
            apps: s.apps.iter().filter(|(_, c)| s.has_channel(**c)).map(|(a, c)| (a.clone(), *c)).collect(),
            mic_muted: s.mic_muted,
            port: (s.port_out_mix, s.port_in_channel, s.inputs.clone()),
            rate: s.rate,
            mic_from: s.mic_from.clone(),
            mic_lock: s.mic_level_lock.then(|| s.mic_levels.clone()),
            fade: s.fade,
        }
    }

    fn save(&self) {
        if let Some(p) = &self.rust().sound_path
            && let Err(e) = sg::store(p, &self.rust().saved)
        {
            log::warn!("couldn't save sound settings to {}: {e}", p.display());
        }
    }

    /// Write the device file again if it's on (it only changes on disk if
    /// something in it changed).
    fn rewrite(self: Pin<&mut Self>) {
        self.write_devices(false);
    }

    /// `add`: the person just turned the devices on. Without it a file that
    /// isn't there stays away (taken away because the sound didn't start
    /// with it, or deleted by hand).
    fn write_devices(mut self: Pin<&mut Self>, add: bool) {
        if !*self.enabled() {
            return;
        }
        let Some(path) = self.rust().config.clone() else { return };
        let mut taken = crate::sound_room::files();
        if add {
            *taken = false;
        }
        let existed = path.exists();
        if *taken || !existed && !add {
            return;
        }
        // Until PipeWire has been read the mic and the listening device
        // aren't known, and the file there names them: it waits for the
        // first read (take_report).
        if !self.rust().read && existed {
            return;
        }
        // (Devices added by a version that didn't make room yet.)
        if existed && !selftest() && !self.rust().room_asked && crate::sound_room::path_for(&path).is_some_and(|p| !p.exists()) {
            self.as_mut().rs().room_asked = true;
            if !crate::sound_room::make(&path) && !self.rust().graph.has_lantern() {
                // The next start of the sound would crash on them.
                if let Err(e) = pw_config::remove_at(&path) {
                    log::warn!("couldn't remove {}: {e}", path.display());
                }
                drop(taken);
                if *self.default_outputs() {
                    self.as_mut().set_default_outputs_by_user(false);
                }
                if *self.default_mic() {
                    self.as_mut().set_default_mic_by_user(false);
                }
                self.as_mut().set_enabled(path.exists());
                self.as_mut().set_problem(QString::from(&crate::lang::t(NO_ROOM)));
                return;
            }
        }
        let g = &self.rust().graph;
        let mic = g.my_mic().map(|n| n.name.clone());
        let listen = self.rust().saved.listening_device(g);
        let mut layout = self.rust().saved.mixer.layout(mic, listen);
        layout.port = self.rust().saved.port_routes(g);
        let wrote = pw_config::write_at(&path, &layout);
        drop(taken);
        match wrote {
            // New guard files (say, after an update of Lantern Audio) for
            // devices that are loaded now: the running sound uses the old
            // ones until it restarts.
            Ok(w) => {
                // An earlier save that failed has now worked.
                if self.problem().to_string() == crate::lang::t(NOT_WRITTEN) {
                    self.as_mut().set_problem(QString::default());
                }
                if w.device || w.guard {
                    log::debug!("sound-device files updated (device file: {}, WirePlumber files: {})", w.device, w.guard);
                }
                if w.guard && existed && self.rust().graph.has_lantern() && !*self.update_pending() {
                    log::info!("Lantern Audio's WirePlumber files changed while its sound devices are loaded; asking for a sound restart");
                    self.as_mut().set_update_pending(true);
                }
            }
            Err(e) => {
                log::warn!("couldn't write {}: {e}", path.display());
                self.as_mut().set_problem(QString::from(&crate::lang::t(NOT_WRITTEN)));
            }
        }
    }

    fn take_report(mut self: Pin<&mut Self>, r: Report) {
        if r.restarted {
            // The restarted sound loaded the files as they are now.
            self.as_mut().set_update_pending(false);
            self.as_mut().rs().remeter = true;
        }
        if rate_note_over(&self.problem().to_string(), r.rate_given_up) {
            self.as_mut().set_problem(QString::default());
        }
        if r.undone {
            self.as_mut().set_enabled_by_user(false);
            self.as_mut().set_problem(QString::from(&crate::lang::t(UNDONE)));
        }
        if let Some(p) = r.problem {
            self.as_mut().set_problem(QString::from(&crate::lang::t(&p)));
        }
        // The restart the person asked for was moments ago (the worker only
        // says so within SETTLE of a restart that worked), so a failed read
        // or missing devices mean "still restarting". Not tied to the state
        // shown: a read that started before the click can show "on" first.
        // For missing devices, only if they weren't turned on or off since
        // the click: that restart didn't load the change, another is needed.
        let settling = still_restarting(r.settling, self.rust().restart_asked);
        let Some(g) = r.graph else {
            self.as_mut().rs().remeter = true;
            if r.settling {
                // PipeWire is still coming back from the restart.
                self.as_mut().set_state(QString::from("restarting"));
                return;
            }
            self.as_mut().set_state(QString::from("missing"));
            self.as_mut().set_problem(QString::from(&crate::lang::t(NOT_FOUND)));
            return;
        };
        if sg::pipewire_restarted(&self.rust().graph, &g) {
            // PipeWire restarted from outside (no failed read in between):
            // the meters' listeners were on the old one.
            self.as_mut().rs().remeter = true;
        }
        let mic_before = self.rust().graph.my_mic().map(|n| n.name.clone());
        let port_before = self.rust().saved.port_routes(&self.rust().graph);
        let first = !self.rust().read;
        let listen_before = self.rust().saved.listening_device(&self.rust().graph);
        let mut g = g;
        let mut keep_mic = false;
        if self.rust().saved.mic_from.is_some() {
            g.mic_pick = self.rust().saved.mic_from.clone();
        } else if sg::my_mics(&g).count() > 1 {
            // Two for the first time: the one in use stays the mixer's, also
            // after the next login, until the person picks.
            // (With that one unplugged and two others there, none is.)
            self.as_mut().rs().saved.mic_from = g.my_mic().map(|n| n.name.clone());
            keep_mic = self.rust().saved.mic_from.is_some();
        }
        self.as_mut().rs().graph = g;
        self.as_mut().rs().read = true;
        if keep_mic {
            self.save();
            let job = self.sync_job();
            self.as_mut().send(job);
        }
        let g = &self.rust().graph;
        let loaded = g.has_lantern();
        let enabled = *self.enabled();
        let state = shown_state(enabled, loaded, settling);
        // Channels in the running graph that differ from the mixer's: added,
        // taken away or with another name. The
        // device file's channel i is the mixer's channel i + 1 (the mixer
        // starts with Main Out).
        let (names, gone) = (&self.rust().saved.mixer.names, &self.rust().saved.mixer.gone);
        let renamed = loaded
            && enabled
            && (1..pw_config::CHANNELS.len()).any(|i| {
                match g.by_name(&pw_config::channel_node(i)) {
                    // (A spare one is out of the desktop's sight already.)
                    Some(n) if gone[i + 1] => n.class != pw_config::MIX_CLASS,
                    Some(n) => n.class == pw_config::MIX_CLASS || n.description != format!("{} (Lantern Audio)", names[i + 1]),
                    None => !gone[i + 1],
                }
            } || g.by_name(&pw_config::surround_node()).is_some() != self.rust().saved.mixer.layout(None, None).surround.is_some());
        let names_wait = loaded
            && enabled
            && (1..pw_config::CHANNELS.len()).any(|i| {
                !gone[i + 1]
                    && g.by_name(&pw_config::channel_node(i))
                        .is_some_and(|n| n.class == pw_config::MIX_CLASS || n.description != format!("{} (Lantern Audio)", names[i + 1]))
            });
        // Added, but the running sound devices have none for it (from before
        // spare ones were made): it can't play until a restart.
        let waits = loaded && enabled && (1..pw_config::CHANNELS.len()).any(|i| !gone[i + 1] && g.by_name(&pw_config::channel_node(i)).is_none());
        let outputs: Vec<_> = g.outputs().iter().map(|n| json!({ "name": n.name, "label": if n.description.is_empty() { &n.name } else { &n.description } })).collect();
        let listen = if loaded { g.by_name(&format!("{}listen.out", pw_config::PREFIX)).and_then(|n| n.sends_to.first().cloned()).filter(|t| !t.starts_with(pw_config::PREFIX)) } else { None };
        let apps: Vec<_> = g.apps().iter().map(|a| json!({ "id": a.id, "name": if a.app.is_empty() { &a.name } else { &a.app }, "channel": sg::app_heard_in(a, &self.rust().saved.mixer).map_or(0, |c| c + 1),
            "level": a.level.unwrap_or(1.0), "muted": a.muted.unwrap_or(false) })).collect();
        // Beacn's first, then every other one the person could pick.
        let mut mics: Vec<_> = g.nodes.iter().filter(|n| sg::could_be_my_mic(n)).collect();
        mics.sort_by_key(|n| (!sg::is_beacn_mic(&n.name), !sg::is_beacn(n)));
        let mics: Vec<_> = mics.iter().map(|n| json!({ "name": n.name, "label": if n.description.is_empty() { &n.name } else { &n.description }, "other": !sg::is_beacn_mic(&n.name) })).collect();
        let mic_gone = mic_gone(g, self.rust().saved.mic_from.as_deref());
        // Twice in a row, so a change that's still on its way isn't told.
        let shut_now = !sg::mic_shut(g, self.rust().saved.mic_muted).is_empty();
        let shut = shut_now && self.rust().shut_before;
        // The one they listen on is unplugged: Your mix plays on another, or
        // there's none at all.
        let mine = self.rust().saved.listen_on.clone().or_else(|| self.rust().saved.usual().map(String::from));
        let away = loaded && mine.is_some_and(|p| !g.outputs().iter().any(|n| n.name == p));
        let listen_gone = away && g.outputs().is_empty();
        let listen_instead = away && !listen_gone;
        let mic_after = g.my_mic().map(|n| n.name.clone());
        let port_after = self.rust().saved.port_routes(g);
        let port = port_json(g, &self.rust().saved);
        let inputs = inputs_json(g, &self.rust().saved);
        let listen_after = self.rust().saved.listening_device(g);
        if !loaded || !enabled {
            // Nothing of the update is running, or it's going away anyway.
            self.as_mut().set_update_pending(false);
        } else if (g.by_name(&format!("{}.out", pw_config::port_out_name())).is_none()
            || !self.rust().saved.inputs.is_empty() && g.by_name(&format!("{}.out", pw_config::input_name(0))).is_none()
            || self.rust().saved.in_use().fx.any() && g.by_name(&crate::fx::sink(crate::fx::STREAM)).is_none()
            || self.rust().saved.in_use().fx.lanes().contains_key(crate::fx::HEAR) && g.by_name(&crate::fx::sink(crate::fx::HEAR)).is_none())
            && !*self.update_pending()
        {
            // Loaded from a file older than the Studio's second port, other
            // inputs or the channels' extras: those appear after a restart.
            log::info!("Lantern Audio's sound devices are from an older file; asking for a sound restart");
            self.as_mut().set_update_pending(true);
        }
        // (A way that's only kept in place isn't at work.)
        let at_work = self.rust().saved.in_use().fx.lanes();
        let extras = QString::from(&self.rust().graph.through.iter().filter(|t| at_work.contains_key(*t)).cloned().collect::<Vec<_>>().join(","));
        self.as_mut().set_extras(extras);
        self.as_mut().set_state(QString::from(state));
        self.as_mut().set_rename_pending(renamed);
        self.as_mut().set_channel_waits(waits);
        self.as_mut().set_name_waits(names_wait);
        self.as_mut().set_outputs_json(QString::from(&serde_json::Value::Array(outputs).to_string()));
        self.as_mut().set_listen_on(QString::from(listen.as_deref().unwrap_or("")));
        self.as_mut().set_mics_json(QString::from(&serde_json::Value::Array(mics).to_string()));
        self.as_mut().set_mic_gone(mic_gone);
        self.as_mut().tend_left();
        self.as_mut().tell_mic();
        self.as_mut().rs().shut_before = shut_now;
        self.as_mut().set_mic_shut(shut);
        self.as_mut().set_listen_gone(listen_gone);
        self.as_mut().set_listen_instead(listen_instead);
        self.as_mut().set_mic_from(QString::from(mic_after.as_deref().unwrap_or("")));
        self.as_mut().set_apps_json(QString::from(&serde_json::Value::Array(apps).to_string()));
        self.as_mut().set_port_json(QString::from(&port));
        self.as_mut().set_inputs_json(QString::from(&inputs));
        if state != "missing" && self.problem().to_string() == crate::lang::t(NOT_FOUND) {
            self.as_mut().set_problem(QString::default());
        }
        let extras_back = !self.rust().saved.in_use().fx.any() || self.rust().graph.nodes.iter().any(|n| n.name.starts_with(&format!("{}fxrun.", pw_config::PREFIX)));
        if extras_back && self.problem().to_string() == crate::lang::t(EXTRAS_FAILED) {
            self.as_mut().set_problem(QString::default());
        }
        if std::mem::take(&mut self.as_mut().rs().remeter) && self.rust().metering && !selftest() {
            // The old listeners were on the PipeWire that went away.
            self.as_mut().rs().meters = None;
            self.as_mut().rs().meters = Meters::new();
        }
        self.as_mut().aim_meters();
        if loaded && enabled {
            self.as_mut().sort_new_apps();
        }
        if loaded && self.as_mut().follow_listening() {
            // A listening device came or went, and each has its own level.
            self.save();
            let job = self.sync_job();
            self.as_mut().send(job);
        }
        if self.rust().saved.mic_level_lock {
            // A mic not seen before keeps the level it came with.
            let mut levels = self.rust().saved.mic_levels.clone();
            if sg::learn_mic_levels(&self.rust().graph, &mut levels) {
                self.as_mut().rs().saved.mic_levels = levels;
                self.save();
                let job = self.sync_job();
                self.as_mut().send(job);
            }
        }
        if loaded && enabled {
            self.as_mut().keep_defaults_in_place();
        }
        self.as_mut().tend_mic_lights();
        if first || mic_before != mic_after || listen_before != listen_after || port_before != port_after {
            // PipeWire was read for the first time (the file now gets the
            // real mic and listening device), or the Beacn mic or the
            // listening device came or went: the file follows it for next
            // time.
            self.as_mut().rewrite();
        }
        let r = *self.revision();
        self.as_mut().set_revision(r.wrapping_add(1));
    }

    pub fn update_mixer(mut self: Pin<&mut Self>, text: &QString) {
        let Some(m) = read_mixer(text) else { return };
        let climb = text.to_string().contains("\"gentle\":true");
        if m == self.rust().saved.mixer && self.rust().jobs.is_some() {
            return;
        }
        let went: Vec<usize> = (1..pw_config::CHANNELS.len()).filter(|i| m.gone[i + 1] && !self.rust().saved.mixer.gone[i + 1]).collect();
        let back = !m.gone[SYSTEM + 1] && self.rust().saved.mixer.gone[SYSTEM + 1] && self.rust().saved.outputs_wait && *self.enabled();
        let surround_went = self.rust().saved.mixer.fx.surround && !m.fx.surround && self.rust().graph.by_name(&pw_config::surround_node()).is_some();
        self.as_mut().rs().saved.mixer = m;
        self.as_mut().rs().saved.keep_ways();
        self.save();
        self.as_mut().rewrite();
        // A routing tick can make the second port hear itself.
        let port = port_json(&self.rust().graph, &self.rust().saved);
        self.as_mut().set_port_json(QString::from(&port));
        // Apps from a channel that went play in another one, which comes up
        // from silence: they may be louder there.
        let to = if went.is_empty() { None } else { self.rust().saved.stand_in() };
        let surround_to = self.rust().saved.mixer.surround_channel();
        let on_it = surround_went && self.rust().graph.apps().iter().any(|a| sg::on_surround(a));
        let mut job = self.sync_job();
        if let Job::Sync { gentle, .. } = &mut job {
            *gentle = Gentle { climb, everyone: to.is_some(), from_silence: to.into_iter().chain(surround_to.filter(|_| on_it)).collect() };
        }
        self.as_mut().send(job);
        self.as_mut().let_go(&went, to);
        if back {
            self.as_mut().set_default_outputs_by_user(true);
        }
        if surround_went {
            self.let_go_of_surround(surround_to);
        }
    }

    /// The surround output was turned off: what plays into it goes to the
    /// channel it was heard in, rather than straight to a device once the
    /// output is gone.
    fn let_go_of_surround(mut self: Pin<&mut Self>, to: Option<usize>) {
        let g = &self.rust().graph;
        let mut changes = Vec::new();
        if g.configured_default == Some(pw_config::surround_node()) {
            changes.push(Change::Default(Some(pw_config::channel_node(SYSTEM)).filter(|_| self.rust().saved.default_outputs)));
        }
        changes.extend(g.apps().iter().filter(|a| sg::on_surround(a)).map(|a| match to {
            Some(c) => Change::Target { id: a.id, to: pw_config::channel_node(c) },
            None => Change::Forget { id: a.id },
        }));
        for c in changes {
            self.as_mut().send(Job::Change(c));
        }
    }

    /// These channels were taken away: what plays into them moves to `to`,
    /// so it never goes round the mixer's faders straight to a device. (With
    /// no channel left, back to the default output, which mustn't be one of
    /// them either.)
    fn let_go(mut self: Pin<&mut Self>, went: &[usize], to: Option<usize>) {
        if went.is_empty() {
            return;
        }
        let ours = went.contains(&SYSTEM) && self.rust().saved.default_outputs;
        if ours {
            self.as_mut().set_default_outputs_by_user(false);
            self.as_mut().rs().saved.outputs_wait = true;
            self.save();
        }
        let g = &self.rust().graph;
        let mut changes = Vec::new();
        if !ours && g.configured_default.as_ref().is_some_and(|d| went.iter().any(|i| *d == pw_config::channel_node(*i))) {
            changes.push(Change::Default(None));
        }
        changes.extend(g.apps().iter().filter(|a| sg::app_channel(a).is_some_and(|c| went.contains(&c))).map(|a| match to {
            Some(c) => Change::Target { id: a.id, to: pw_config::channel_node(c) },
            None => Change::Forget { id: a.id },
        }));
        for c in changes {
            self.as_mut().send(Job::Change(c));
        }
    }

    pub fn set_enabled_by_user(mut self: Pin<&mut Self>, on: bool) -> bool {
        let Some(path) = self.rust().config.clone() else {
            self.as_mut().set_problem(QString::from(&crate::lang::t(NOT_WRITTEN)));
            return false;
        };
        if !on && *self.default_outputs() {
            self.as_mut().set_default_outputs_by_user(false);
        }
        if !on && *self.default_mic() {
            self.as_mut().set_default_mic_by_user(false);
        }
        if !on {
            // A clean start when they're turned on again.
            let saved = &mut self.as_mut().rs().saved;
            saved.fx_kept.clear();
            saved.keep_ways();
            saved.outputs_wait = false;
            self.save();
        }
        if on && !*self.enabled() && !self.rust().graph.has_lantern() {
            let me = self.as_mut().rs();
            if me.saved.start_as_it_was(&me.graph) {
                let list = |l: &Vec<f32>| QString::from(&serde_json::to_string(l).unwrap_or_default());
                let (you, stream) = (list(&me.saved.mixer.you), list(&me.saved.mixer.stream));
                self.as_mut().start_levels(you, stream);
            }
            self.save();
        }
        self.as_mut().set_enabled(on);
        // A restart asked for before this doesn't load the change.
        self.as_mut().rs().restart_asked = false;
        if on && !path.exists() && !selftest() && !crate::sound_room::make(&path) {
            crate::sound_room::remove(&path);
            self.as_mut().set_enabled(false);
            self.as_mut().set_problem(QString::from(&crate::lang::t(NO_ROOM)));
            return false;
        }
        let result = if on {
            self.as_mut().write_devices(true);
            Ok(path.exists())
        } else {
            pw_config::remove_at(&path).map(|_| true)
        };
        let ok = matches!(result, Ok(true));
        if !ok {
            self.as_mut().set_enabled(path.exists());
            self.as_mut().set_problem(QString::from(&crate::lang::t(NOT_WRITTEN)));
        } else {
            self.as_mut().set_problem(QString::default());
        }
        let job = self.sync_job();
        self.send(job);
        ok
    }

    pub fn put_back(mut self: Pin<&mut Self>) {
        if self.as_mut().set_enabled_by_user(false) && self.rust().graph.has_lantern() {
            self.restart_sound();
        }
    }

    pub fn test_sound(mut self: Pin<&mut Self>, channel: i32) -> bool {
        let Some(c) = usize::try_from(channel).ok().filter(|c| (2..=pw_config::CHANNELS.len()).contains(c)) else { return false };
        if selftest() {
            return true;
        }
        let mut player = Player::new(&pw_config::channel_node(c - 1), "Lantern Audio test sound");
        if let Some(p) = player.as_mut() {
            p.play(&crate::player::notes(), false);
        }
        let there = player.is_some();
        self.as_mut().rs().chime = player;
        there
    }

    pub fn restart_sound(mut self: Pin<&mut Self>) {
        self.as_mut().rs().restart_asked = true;
        self.as_mut().set_problem(QString::default());
        self.as_mut().set_state(QString::from("restarting"));
        self.send(Job::Restart);
    }

    pub fn pick_listening(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        if !pw_config::usable_node_name(&name) || !self.rust().graph.outputs().iter().any(|n| n.name == name) {
            return;
        }
        let me = self.as_mut().rs();
        let before = me.saved.listening_device(&me.graph);
        if me.saved.listen_second.as_ref() == Some(&name) {
            // The second one becomes the first, so the first becomes the
            // second: there's still one to swap to.
            me.saved.listen_second = before.filter(|b| *b != name);
        }
        me.saved.listen_on = Some(name);
        let second = QString::from(me.saved.listen_second.as_deref().unwrap_or(""));
        self.as_mut().set_listen_second(second);
        // (Only a device that's there can be picked.)
        self.as_mut().set_listen_gone(false);
        self.as_mut().set_listen_instead(false);
        self.as_mut().follow_listening();
        self.save();
        self.as_mut().rewrite();
        let job = self.sync_job();
        self.send(job);
    }

    pub fn pick_mic(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        let there = self.rust().graph.nodes.iter().any(|n| n.name == name && sg::could_be_my_mic(n));
        if !name.is_empty() && !there {
            return;
        }
        let pick = Some(name).filter(|n| !n.is_empty());
        {
            let me = self.as_mut().rs();
            me.saved.leave_muted();
            me.saved.mic_from.clone_from(&pick);
            me.saved.take_back();
            me.graph.mic_pick = pick;
            me.shut_before = false;
        }
        let g = &self.rust().graph;
        let now = g.my_mic().map(|n| n.name.clone()).unwrap_or_default();
        self.as_mut().set_mic_from(QString::from(&now));
        self.as_mut().set_mic_gone(false);
        self.as_mut().set_mic_shut(false);
        self.as_mut().tell_mic();
        self.save();
        self.as_mut().aim_meters();
        self.as_mut().rewrite();
        let job = self.sync_job();
        self.send(job);
    }

    /// The mics that were left muted stay that way while the mute is on, and
    /// are unmuted once it's off.
    fn tend_left(mut self: Pin<&mut Self>) {
        let me = self.as_mut().rs();
        let before = me.saved.muted_left.len();
        let changes = me.saved.tend_left(&me.graph);
        let fewer = me.saved.muted_left.len() != before;
        // With no mic in the mixer there's no mute button either.
        let left = me.saved.mic_muted && me.graph.my_mic().is_none() && me.saved.left_there(&me.graph).next().is_some();
        self.as_mut().set_mic_left_muted(left);
        for c in changes {
            self.as_mut().send(Job::Change(c));
        }
        if fewer {
            self.save();
        }
    }

    pub fn open_mic(mut self: Pin<&mut Self>) {
        for c in sg::mic_shut(&self.rust().graph, self.rust().saved.mic_muted) {
            self.as_mut().send(Job::Change(c));
        }
        self.as_mut().rs().shut_before = false;
        self.as_mut().set_mic_shut(false);
        self.send(Job::Look);
    }

    pub fn set_voice(mut self: Pin<&mut Self>, json: &QString) {
        let v = serde_json::from_str(&json.to_string()).ok().and_then(|v| crate::voice::VoiceSet::from_json(&v));
        if self.rust().saved.voice == v {
            return;
        }
        self.as_mut().rs().saved.voice = v;
        let job = self.sync_job();
        self.send(job);
    }

    pub fn mic_sound(&self, mic: &QString) -> QString {
        if self.mic_from() == mic { self.mic_heard().clone() } else { mic.clone() }
    }

    /// Where the mixer's mic is heard now, and which one it is when it isn't
    /// Beacn's.
    fn tell_mic(mut self: Pin<&mut Self>) {
        let g = &self.rust().graph;
        let heard = g.mic_heard().unwrap_or_default().0;
        let other = g.other_mic().map(|n| json!({ "code": sg::other_code(&n.name), "label": n.description }).to_string()).unwrap_or_default();
        self.as_mut().set_mic_heard(QString::from(&heard));
        self.as_mut().set_other_mic(QString::from(&other));
    }

    pub fn set_rate_choice(mut self: Pin<&mut Self>, code: &QString) {
        let Some(r) = sg::RateChoice::from_code(&code.to_string()) else { return };
        if r == self.rust().saved.rate {
            return;
        }
        self.as_mut().rs().saved.rate = r;
        self.port_changed();
    }

    pub fn pick_port_out(mut self: Pin<&mut Self>, mix: i32) {
        let m = usize::try_from(mix).ok().filter(|m| *m < pw_config::MIXES.len());
        if m == self.rust().saved.port_out_mix {
            return;
        }
        self.as_mut().rs().saved.port_out_mix = m;
        self.port_changed();
    }

    pub fn pick_port_in(mut self: Pin<&mut Self>, channel: i32) {
        // The mixer's channel 2 (Chat) is the device file's channel 1; the
        // mic channel takes no other sound.
        let c = usize::try_from(channel).ok().and_then(|c| c.checked_sub(1)).filter(|c| (1..pw_config::CHANNELS.len()).contains(c));
        if c == self.rust().saved.port_in_channel {
            return;
        }
        self.as_mut().rs().saved.port_in_channel = c;
        self.port_changed();
    }

    pub fn pick_input(mut self: Pin<&mut Self>, channel: i32, name: &QString) -> bool {
        let name = name.to_string();
        // (Cleared also on a channel that was taken away.)
        let known = |c: &usize| self.rust().saved.has_channel(*c) || name.is_empty() && (1..pw_config::CHANNELS.len()).contains(c);
        let Some(c) = usize::try_from(channel).ok().and_then(|c| c.checked_sub(1)).filter(known) else { return false };
        if !name.is_empty() && !sg::inputs(&self.rust().graph).iter().any(|n| n.name == name) {
            return false;
        }
        // One input to a channel, and one channel to an input.
        let mut to = self.rust().saved.inputs.clone();
        to.retain(|(n, k)| *k != c && *n != name);
        if !name.is_empty() {
            // One waiting on a channel that was taken away makes room.
            if to.len() >= pw_config::INPUTS
                && let Some(i) = to.iter().position(|(_, k)| !self.rust().saved.has_channel(*k))
            {
                to.remove(i);
            }
            if to.len() >= pw_config::INPUTS {
                return false;
            }
            to.push((name, c));
        }
        self.as_mut().rs().saved.inputs = to;
        self.port_changed();
        true
    }

    fn port_changed(mut self: Pin<&mut Self>) {
        self.save();
        self.as_mut().rewrite();
        let port = port_json(&self.rust().graph, &self.rust().saved);
        self.as_mut().set_port_json(QString::from(&port));
        let inputs = inputs_json(&self.rust().graph, &self.rust().saved);
        self.as_mut().set_inputs_json(QString::from(&inputs));
        let r = *self.revision();
        self.as_mut().set_revision(r.wrapping_add(1));
        let job = self.sync_job();
        self.send(job);
    }

    /// Give Main Out the level of the device Your mix now plays on, and tell
    /// the mixer. True when anything changed.
    fn follow_listening(mut self: Pin<&mut Self>) -> bool {
        let me = self.as_mut().rs();
        let Some(now) = me.saved.listening_device(&me.graph) else { return false };
        if me.saved.listen_level_of.as_ref() == Some(&now) {
            return false;
        }
        if let Some(level) = me.saved.follow_listening(&now) {
            self.as_mut().listening_level(f64::from(level));
        }
        true
    }

    pub fn pick_second_listening(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        if !name.is_empty() && !self.rust().graph.outputs().iter().any(|n| n.name == name) {
            return;
        }
        let second = (!name.is_empty()).then_some(name.clone());
        self.as_mut().rs().saved.listen_second = second;
        self.as_mut().set_listen_second(QString::from(&name));
        self.save();
    }

    pub fn swap_listening(mut self: Pin<&mut Self>) -> f64 {
        let me = self.as_mut().rs();
        let now = me.saved.listening_device(&me.graph);
        let (Some(now), Some(next)) = (now, me.saved.listen_second.clone()) else { return -1.0 };
        if now == next || !me.graph.outputs().iter().any(|n| n.name == next) {
            return -1.0;
        }
        me.saved.follow_listening(&now);
        me.saved.listen_on = Some(next.clone());
        me.saved.listen_second = Some(now.clone());
        me.saved.follow_listening(&next);
        let level = me.saved.mixer.you[0];
        self.as_mut().set_listen_second(QString::from(&now));
        self.save();
        self.as_mut().rewrite();
        let job = self.sync_job();
        self.send(job);
        f64::from(level)
    }

    pub fn clean_channel_name(&self, name: &QString) -> QString {
        QString::from(sg::clean_name(&name.to_string()).unwrap_or_default().as_str())
    }

    pub fn usual_channel(&self, app: &QString) -> i32 {
        let name = app.to_string();
        let g = &self.rust().graph;
        let binary = g.apps().iter().find(|a| a.app == name).map(|a| a.binary.clone()).unwrap_or_default();
        crate::app_sort::channel_for(&name, &binary).map_or(-1, |c| c as i32 + 1)
    }

    pub fn remembers(&self, channel: i32) -> bool {
        self.rust().saved.apps.values().any(|c| *c as i32 + 1 == channel)
    }

    pub fn forget_apps_of(mut self: Pin<&mut Self>, channel: i32) {
        self.as_mut().rs().saved.apps.retain(|_, c| *c as i32 + 1 != channel);
        self.save();
    }

    pub fn leaks_elsewhere(&self, going: &QString, back: &QString) -> i32 {
        let list = |t: &QString| -> Vec<usize> { t.to_string().split(',').filter_map(|c| c.parse().ok()).collect() };
        let saved = &self.rust().saved;
        saved.setups.leaks(&saved.mixer, &list(going), &list(back)).map_or(-1, |c| c as i32)
    }

    pub fn channel_added(mut self: Pin<&mut Self>, channel: i32, fresh: bool, from: &QString) {
        let channels = 2..=pw_config::CHANNELS.len();
        let Some(ch) = usize::try_from(channel).ok().filter(|c| channels.contains(c)) else { return };
        let from: Vec<usize> = from.to_string().split(',').filter_map(|c| c.parse().ok()).filter(|c| channels.contains(c)).collect();
        let me = self.as_mut().rs();
        let now = me.saved.mixer.clone();
        me.saved.setups.channel_added(&now, ch, fresh, &from);
        self.save();
    }

    pub fn move_app(mut self: Pin<&mut Self>, id: i32, channel: i32) -> bool {
        // The mixer's channel 2 (Chat) is the device file's channel 1.
        let Some(ch) = usize::try_from(channel).ok().and_then(|c| c.checked_sub(1)) else { return false };
        if !self.rust().saved.has_channel(ch) || !self.rust().graph.has_lantern() {
            return false;
        }
        let Some(app) = self.rust().graph.apps().into_iter().find(|a| a.id as i32 == id).cloned() else { return false };
        if !app.app.is_empty() {
            self.as_mut().rs().saved.apps.insert(app.app.clone(), ch);
            self.save();
        }
        // Into a channel that's turned up more than where it plays now: that
        // one comes up from silence, so the app doesn't jump at anybody.
        let louder = {
            let m = &self.rust().saved.mixer;
            sg::app_heard_in(&app, m).filter(|from| *from != ch).map_or((false, false), |from| m.louder_in(from, ch))
        };
        let mut job = self.sync_job();
        if louder.0 || louder.1 {
            if let Job::Sync { gentle, .. } = &mut job {
                *gentle = Gentle { climb: false, everyone: louder.1, from_silence: vec![ch] };
            }
            self.as_mut().send(job);
            self.send(Job::Change(Change::Target { id: app.id, to: pw_config::channel_node(ch) }));
        } else {
            self.as_mut().send(Job::Change(Change::Target { id: app.id, to: pw_config::channel_node(ch) }));
            self.send(job);
        }
        true
    }

    pub fn set_voice_graph(mut self: Pin<&mut Self>, on: bool) {
        if !on || selftest() {
            self.as_mut().rs().voice_graph = None;
        } else if self.rust().voice_graph.is_none() {
            let node = self.rust().graph.mic_heard().unwrap_or_default().0;
            self.as_mut().rs().voice_graph = Some(VoiceGraph::new(&node));
        }
    }

    pub fn voice_graph(self: Pin<&mut Self>) -> QString {
        let r = self.rust();
        let Some(v) = r.voice_graph.as_ref() else { return QString::from("-") };
        v.aim(&r.graph.mic_heard().unwrap_or_default().0);
        let (heard, points) = v.now();
        QString::from(match heard {
            Heard::Nothing => "-".to_owned(),
            Heard::Silence => String::new(),
            Heard::Sound => points.iter().map(|p| format!("{p:.0}")).collect::<Vec<_>>().join(","),
        })
    }

    pub fn set_app_level(mut self: Pin<&mut Self>, id: i32, level: f64) -> bool {
        if !level.is_finite() {
            return false;
        }
        let Some(app) = self.app_with(id) else { return false };
        self.as_mut().send(Job::Change(Change::Level { id: app, level: level.clamp(0.0, 1.0) as f32 }));
        true
    }

    pub fn set_app_mute(mut self: Pin<&mut Self>, id: i32, on: bool) -> bool {
        let Some(app) = self.app_with(id) else { return false };
        self.as_mut().send(Job::Change(Change::Mute { id: app, on }));
        true
    }

    fn app_with(&self, id: i32) -> Option<u32> {
        self.rust().graph.apps().into_iter().map(|a| a.id).find(|a| *a as i32 == id)
    }

    /// Put apps that just started on the channel for their kind, once each.
    fn sort_new_apps(mut self: Pin<&mut Self>) {
        let r = self.rust();
        if !r.saved.sort_apps {
            return;
        }
        let found = crate::app_sort::plan(&r.graph, &r.saved.mixer, &r.saved.apps, &r.saved.apps_left);
        let found: Vec<(u32, String, usize)> = found.into_iter().map(|(a, ch)| (a.id, a.app.clone(), ch)).collect();
        if found.is_empty() {
            return;
        }
        for (id, app, ch) in found {
            self.as_mut().rs().saved.apps.insert(app, ch);
            self.as_mut().send(Job::Change(Change::Target { id, to: pw_config::channel_node(ch) }));
        }
        self.save();
        let job = self.sync_job();
        self.send(job);
    }

    pub fn set_mic_level_lock_by_user(mut self: Pin<&mut Self>, on: bool) {
        if on == self.rust().saved.mic_level_lock {
            return;
        }
        if on {
            // The next look at PipeWire, asked for below, fills them in: what
            // was last seen can be seconds old.
            self.as_mut().rs().saved.mic_levels.clear();
        }
        self.as_mut().rs().saved.mic_level_lock = on;
        self.as_mut().set_mic_level_lock(on);
        self.save();
        let job = self.sync_job();
        self.send(job);
    }

    pub fn bleep(mut self: Pin<&mut Self>, who: i32, on: bool) -> bool {
        // Each one that asks holds it by itself, so letting go of a shortcut
        // never ends it under a finger on the button.
        let bit = 1u8 << who.clamp(0, 7);
        let held = self.rust().bleepers;
        if !on {
            self.as_mut().rs().bleepers &= !bit;
            if self.rust().bleepers == 0 && *self.bleeping() {
                self.end_bleep();
            }
            return true;
        }
        if *self.bleeping() {
            self.as_mut().rs().bleepers |= bit;
            return true;
        }
        debug_assert_eq!(held, 0);
        let me = self.rust();
        let heard = me.saved.mixer.mic_heard_in();
        if *self.state() != QString::from("on") || me.graph.my_mic().is_none() || me.saved.mic_muted || heard.is_empty() {
            return false;
        }
        HUSHED.store(true, std::sync::atomic::Ordering::SeqCst);
        if !selftest() {
            let ids = me.graph.nodes.iter().filter(|n| is_mic_out(&n.name)).map(|n| n.id).collect();
            if let Some(jobs) = me.jobs.clone() {
                hush_now(ids, jobs);
            }
            let tone = crate::player::tone(1000.0, -20.0);
            let bleeps = heard
                .into_iter()
                .filter_map(|m| crate::player::Player::new(&pw_config::mix_node(m), "Lantern Audio bleep"))
                .map(|mut p| {
                    p.play(&tone, true);
                    p
                })
                .collect();
            self.as_mut().rs().bleeps = bleeps;
        }
        self.as_mut().rs().bleepers = bit;
        self.as_mut().set_bleeping(true);
        let job = self.sync_job();
        self.send(job);
        true
    }

    fn end_bleep(mut self: Pin<&mut Self>) {
        for p in &mut self.as_mut().rs().bleeps {
            p.stop();
        }
        // Time for it to fade out, so it ends without a click.
        if !self.rust().bleeps.is_empty() {
            std::thread::sleep(Duration::from_millis(30));
        }
        self.as_mut().rs().bleeps.clear();
        HUSHED.store(false, std::sync::atomic::Ordering::SeqCst);
        self.as_mut().set_bleeping(false);
        let job = self.sync_job();
        self.send(job);
    }

    /// Lantern Audio is closing: a mic that a bleep muted must not stay so.
    pub fn finish(mut self: Pin<&mut Self>) {
        if !*self.bleeping() {
            return;
        }
        self.as_mut().rs().bleepers = 0;
        self.as_mut().end_bleep();
        let (tx, rx) = mpsc::sync_channel(1);
        self.send(Job::Done(tx));
        let _ = rx.recv_timeout(Duration::from_secs(3));
    }

    pub fn mic_heard_now(&self) -> i32 {
        let g = &self.rust().graph;
        (1..pw_config::MIXES.len())
            .filter(|m| g.by_name(&format!("{}route.mic.{}.out", pw_config::PREFIX, pw_config::MIXES[*m])).is_some_and(|n| n.muted == Some(false) && n.sends_to.iter().any(|t| *t != pw_config::off_node())))
            .count() as i32
    }

    pub fn mic_open_now(&self) -> bool {
        let me = self.rust();
        !me.saved.mic_muted && sg::mic_open(&me.graph, &me.saved.mixer)
    }

    pub fn set_fade_by_user(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rs().saved.fade = on;
        self.as_mut().set_fade(on);
        self.save();
        let job = self.sync_job();
        self.send(job);
    }

    pub fn set_hear(mut self: Pin<&mut Self>, sound: &QString, strength: f32, on: bool) {
        // (Read like the settings file: anything odd keeps its default.)
        let h = crate::fx::Hear::from_json(&json!({ "sound": sound.to_string(), "strength": strength, "on": on }));
        self.as_mut().set_hear_sound(QString::from(&h.sound));
        self.as_mut().set_hear_strength(h.strength);
        self.as_mut().set_hear_on(h.on);
        if h == self.rust().saved.hear {
            return;
        }
        self.as_mut().rs().saved.hear = h;
        self.as_mut().rs().saved.keep_ways();
        self.save();
        let job = self.sync_job();
        self.send(job);
    }

    pub fn set_crossfade_by_user(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rs().saved.crossfade = on;
        self.as_mut().set_crossfade(on);
        self.save();
    }

    pub fn crossfade_steps(&self, from: &QString, to: &QString, done: i32) -> QString {
        let (Some(a), Some(b)) = (read_mixer(from), read_mixer(to)) else { return QString::default() };
        let (plan, down) = sg::crossfade_on(&a, &b, usize::try_from(done).unwrap_or(0));
        let steps: Vec<_> = plan.iter().map(Mixer::to_json).collect();
        QString::from(&json!({ "every": sg::CROSSFADE_STEP.as_millis() as u64, "steps": steps, "down": down }).to_string())
    }

    fn setups_changed(mut self: Pin<&mut Self>) {
        let s = &self.rust().saved.setups;
        let (names, at) = (QString::from(&json!(s.names()).to_string()), QString::from(&s.active()));
        self.as_mut().set_setups_json(names);
        self.as_mut().set_setup(at);
        self.save();
    }

    pub fn switch_setup(mut self: Pin<&mut Self>, name: &QString, mixer: &QString) -> QString {
        let Some(now) = read_mixer(mixer) else { return QString::default() };
        let m = self.as_mut().rs().saved.setups.switch(&name.to_string(), &now);
        self.setups_changed();
        m.map(|m| QString::from(&m.to_json().to_string())).unwrap_or_default()
    }

    pub fn delete_setup(mut self: Pin<&mut Self>, mixer: &QString) -> QString {
        let Some(now) = read_mixer(mixer) else { return QString::default() };
        let m = self.as_mut().rs().saved.setups.delete(&now);
        self.setups_changed();
        m.map(|m| QString::from(&m.to_json().to_string())).unwrap_or_default()
    }

    pub fn add_setup(mut self: Pin<&mut Self>, name: &QString, mixer: &QString) -> QString {
        let now = read_mixer(mixer).unwrap_or_else(|| self.rust().saved.mixer.clone());
        let r = self.as_mut().rs().saved.setups.add(&name.to_string(), &now);
        self.setups_changed();
        QString::from(&r.err().map(crate::lang::t).unwrap_or_default())
    }

    pub fn rename_setup(mut self: Pin<&mut Self>, name: &QString) -> QString {
        let s = &mut self.as_mut().rs().saved;
        let r = s.setups.rename(&name.to_string(), &s.mixer);
        self.setups_changed();
        QString::from(&r.err().map(crate::lang::t).unwrap_or_default())
    }

    pub fn set_sort_apps_by_user(mut self: Pin<&mut Self>, on: bool) {
        if on == self.rust().saved.sort_apps {
            return;
        }
        let saved = &mut self.as_mut().rs().saved;
        saved.sort_apps = on;
        if on {
            // A fresh start: apps taken out before may be sorted again.
            saved.apps_left.clear();
        }
        self.as_mut().set_sort_apps(on);
        self.save();
        if self.rust().graph.has_lantern() && *self.enabled() {
            self.sort_new_apps();
        }
    }

    pub fn forget_app(mut self: Pin<&mut Self>, id: i32) -> bool {
        if !self.rust().graph.has_lantern() {
            return false;
        }
        let Some(app) = self.rust().graph.apps().into_iter().find(|a| a.id as i32 == id).cloned() else { return false };
        let saved = &mut self.as_mut().rs().saved;
        let mut changed = saved.apps.remove(&app.app).is_some();
        if saved.sort_apps && !app.app.is_empty() && !saved.apps_left.contains(&app.app) {
            // Taken out by hand: not sorted straight back in.
            if saved.apps_left.len() >= sg::MAX_LEFT {
                saved.apps_left.remove(0);
            }
            saved.apps_left.push(app.app.clone());
            changed = true;
        }
        if changed {
            self.save();
        }
        self.as_mut().send(Job::Change(Change::Forget { id: app.id }));
        let job = self.sync_job();
        self.send(job);
        true
    }

    pub fn set_mic_muted(mut self: Pin<&mut Self>, on: bool) {
        if on == self.rust().saved.mic_muted && self.rust().jobs.is_some() {
            return;
        }
        // (Unplugged while it was muted: it may come back muted.)
        if !on && self.rust().graph.my_mic().is_none() {
            self.as_mut().rs().saved.leave_muted();
        }
        self.as_mut().rs().saved.mic_muted = on;
        self.save();
        let job = self.sync_job();
        self.as_mut().send(job);
        self.tend_left();
    }

    pub fn set_default_outputs_by_user(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rs().saved.outputs_wait = false;
        if on == self.rust().saved.default_outputs {
            self.as_mut().set_default_outputs(on);
            return;
        }
        if on && !self.rust().saved.has_channel(SYSTEM) {
            self.as_mut().set_default_outputs(false);
            return;
        }
        let put_back = sg::put_default_back(self.rust().graph.configured_default.as_deref(), self.rust().saved.previous_default.as_deref());
        let change = if on {
            // Remember what it was, unless it was already one of ours.
            let before = self.rust().graph.configured_default.clone().filter(|d| !d.starts_with(pw_config::PREFIX));
            self.as_mut().rs().saved.previous_default = before;
            Change::Default(Some(pw_config::channel_node(SYSTEM)))
        } else {
            Change::Default(self.rust().saved.previous_default.clone())
        };
        self.as_mut().rs().saved.default_outputs = on;
        self.as_mut().keep_afresh();
        self.save();
        self.as_mut().set_default_outputs(on);
        if on || put_back {
            self.send(Job::Change(change));
        }
    }

    pub fn set_default_mic_by_user(mut self: Pin<&mut Self>, on: bool) {
        if on == self.rust().saved.default_mic {
            self.as_mut().set_default_mic(on);
            return;
        }
        let put_back = sg::put_default_back(self.rust().graph.configured_mic.as_deref(), self.rust().saved.previous_mic.as_deref());
        let change = if on {
            let before = self.rust().graph.configured_mic.clone().filter(|d| !d.starts_with(pw_config::PREFIX));
            self.as_mut().rs().saved.previous_mic = before;
            Change::DefaultMic(Some(pw_config::mix_mic_node(VOICE_CHAT)))
        } else {
            Change::DefaultMic(self.rust().saved.previous_mic.clone())
        };
        self.as_mut().rs().saved.default_mic = on;
        self.as_mut().keep_afresh();
        self.save();
        self.as_mut().set_default_mic(on);
        if on || put_back {
            self.send(Job::Change(change));
        }
    }

    pub fn set_keep_defaults_by_user(mut self: Pin<&mut Self>, on: bool) {
        // Off and on again always starts afresh.
        self.as_mut().keep_afresh();
        if on == self.rust().saved.keep_defaults {
            self.as_mut().set_keep_defaults(on);
            return;
        }
        self.as_mut().rs().saved.keep_defaults = on;
        self.save();
        self.as_mut().set_keep_defaults(on);
        if on {
            // Look now rather than at the next slow look.
            self.as_mut().keep_defaults_in_place();
            self.send(Job::Look);
        }
    }

    pub fn set_mic_lights_by_user(mut self: Pin<&mut Self>, on: bool) {
        if on != self.rust().saved.mic_lights {
            self.as_mut().rs().saved.mic_lights = on;
            self.save();
        }
        self.as_mut().set_mic_lights(on);
        self.tend_mic_lights();
    }

    /// Listen to the Beacn mic there is now while its lights are to stay on,
    /// and to nothing otherwise. The sound is thrown away.
    fn tend_mic_lights(mut self: Pin<&mut Self>) {
        // Not while a firmware update has the device for itself, and the
        // self-test's pretend PipeWire has no mic to listen to.
        let on = self.rust().saved.mic_lights && !selftest() && !crate::fw_update::updating();
        let want = self.rust().graph.my_mic().filter(|n| on && sg::is_beacn_mic(&n.name)).map(|n| n.name.clone());
        if want.as_deref() == self.rust().lights.as_ref().filter(|(_, c)| c.alive()).map(|(n, _)| n.as_str()) {
            return;
        }
        // The old one first, so there's only ever one listening.
        self.as_mut().rs().lights = None;
        self.as_mut().rs().lights = want.and_then(|n| crate::link_audio::Capture::named(&n, false, crate::link_audio::MIC_LIGHTS).map(|c| (n, c)));
    }

    /// Forget the tries so far, and the note about having stopped.
    fn keep_afresh(mut self: Pin<&mut Self>) {
        self.as_mut().rs().keep = sg::KeepDefaults::default();
        if self.problem().to_string() == crate::lang::t(KEEP_STOPPED) {
            self.as_mut().set_problem(QString::default());
        }
    }

    /// "Keep putting them back": put back what something else changed.
    fn keep_defaults_in_place(mut self: Pin<&mut Self>) {
        let s = &self.rust().saved;
        if !s.keep_defaults || !*self.enabled() {
            return;
        }
        // The surround output, while it's on, is one of ours the person may
        // pick: left alone (see `SoundSaved::keep_wants`).
        let (output, also_output, mic) = s.keep_wants();
        let mut keep = std::mem::take(&mut self.as_mut().rs().keep);
        let (changes, gave_up) = keep.plan_allowing(&self.rust().graph, output.as_deref(), also_output.as_deref(), mic.as_deref(), Instant::now());
        self.as_mut().rs().keep = keep;
        for c in changes {
            log::info!("putting back the {} Lantern Audio was asked to keep", c.kind());
            self.as_mut().send(Job::Change(c));
        }
        if gave_up {
            log::warn!("something keeps changing the default sound devices; no longer putting them back");
            self.as_mut().set_problem(QString::from(&crate::lang::t(KEEP_STOPPED)));
        }
    }

    pub fn selftest_outside_default(mut self: Pin<&mut Self>, mic: bool, name: &QString) -> bool {
        if !selftest() {
            return false;
        }
        let name = Some(name.to_string()).filter(|n| !n.is_empty());
        self.as_mut().send(Job::Change(if mic { Change::DefaultMic(name) } else { Change::Default(name) }));
        self.send(Job::Look);
        true
    }

    pub fn selftest_look(self: Pin<&mut Self>) -> bool {
        if !selftest() {
            return false;
        }
        self.send(Job::Look);
        true
    }

    pub fn default_mic_now(&self) -> QString {
        QString::from(self.rust().graph.configured_mic.as_deref().unwrap_or(""))
    }

    /// Point the meters at the nodes there are now.
    fn aim_meters(mut self: Pin<&mut Self>) {
        let mut targets = meter_targets(&self.rust().graph);
        if !self.rust().window_metering {
            only_a_mix(&mut targets);
        }
        if self.rust().window_metering {
            let aims = app_aims(&self.rust().graph, &self.rust().app_aims);
            self.as_mut().rs().app_aims = aims;
            // (None at the end that nobody needs: usually none at all.)
            let last = aims.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
            targets.extend(aims[..last].iter().map(|a| Target { node: a.map(|s| s.to_string()).unwrap_or_default(), sink: false, awake: false }));
        }
        if let Some(m) = self.as_mut().rs().meters.as_mut() {
            m.set(&targets);
        }
    }

    pub fn set_metering(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rs().window_metering = on;
        self.meter_now();
    }

    pub fn set_mix_metering(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rs().mix_metering = on;
        self.meter_now();
    }

    /// Start, stop or aim the meters after either switch changed.
    fn meter_now(mut self: Pin<&mut Self>) {
        let on = self.rust().window_metering || self.rust().mix_metering;
        if on == self.rust().metering {
            self.aim_meters();
            return;
        }
        self.as_mut().rs().metering = on;
        // The self-test's pretend PipeWire has no sound to measure.
        self.as_mut().rs().meters = if on && !selftest() { Meters::new() } else { None };
        self.as_mut().rs().remeter = false;
        self.as_mut().aim_meters();
    }

    pub fn levels(mut self: Pin<&mut Self>) -> QString {
        // They couldn't be opened (the sound was restarting, say): again.
        if self.rust().metering && self.rust().meters.is_none() && !selftest() && self.rust().meters_tried.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            self.as_mut().rs().meters_tried = Some(Instant::now());
            self.as_mut().rs().meters = Meters::new();
            self.as_mut().aim_meters();
        }
        let peaks = self.as_mut().rs().meters.as_mut().map(Meters::read).unwrap_or_default();
        let v: Vec<f32> = (0..METERS).map(|i| meters::position(peaks.get(i).copied().unwrap_or(0.0))).collect();
        let r = self.rust();
        let apps = r.graph.apps();
        let each: serde_json::Map<_, _> = apps
            .iter()
            .filter(|a| !a.muted.unwrap_or(false))
            .filter_map(|a| {
                let l = match alone_on(&apps, a) {
                    // (Channel 1 of the device file is meter 2.)
                    Some(c) => v[c + 1],
                    None => meters::position(peaks.get(METERS + r.app_aims.iter().position(|s| *s == Some(a.serial))?).copied().unwrap_or(0.0)),
                };
                (l > 0.0).then(|| (a.id.to_string(), json!(l)))
            })
            .collect();
        let each = QString::from(&serde_json::Value::Object(each).to_string());
        self.as_mut().rs().app_levels = each;
        QString::from(&serde_json::to_string(&v).unwrap_or_default())
    }

    pub fn app_levels(&self) -> QString {
        self.rust().app_levels.clone()
    }

    pub fn default_output(&self) -> QString {
        QString::from(self.rust().graph.configured_default.as_deref().unwrap_or(""))
    }

    pub fn heard_output(&self) -> QString {
        QString::from(heard_on(&self.rust().graph, &self.listen_on().to_string()))
    }

    pub fn beacn_output(&self, serial: &QString) -> QString {
        QString::from(self.rust().graph.output_of(&serial.to_string()).map_or("", |n| n.name.as_str()))
    }

    pub fn level_on_beacn(&self, serial: &QString) -> f64 {
        let me = self.rust();
        let Some(out) = me.graph.output_of(&serial.to_string()) else { return -1.0 };
        f64::from(me.saved.listen().level(Some(&out.name), me.saved.mixer.you[0]))
    }

    pub fn heard_on(&self) -> QString {
        QString::from(heard_on(&self.rust().graph, &self.rust().listen_on.to_string()))
    }

    pub fn level_on(&self, output: &QString) -> f64 {
        let me = self.rust();
        let out = output.to_string();
        // Lantern's own listening device keeps Main Out's level, and so do
        // Beacn headphones, which have no volume of the computer's own.
        if (me.graph.has_lantern() && out == me.listen_on.to_string()) || me.graph.outputs().iter().any(|n| n.name == out && sg::is_beacn(n)) {
            return f64::from(me.saved.listen().level(Some(&out), me.saved.mixer.you[0]));
        }
        // Anything else has the computer's own volume on top of this.
        ELSEWHERE
    }

    pub fn beacn_mic(&self, serial: &QString) -> QString {
        QString::from(self.rust().graph.mic_of(&serial.to_string()).map_or("", |n| n.name.as_str()))
    }

    pub fn saved_config(&self) -> QString {
        let text = self.rust().config.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        QString::from(&text)
    }
}

/// "Hear yourself" on an output that isn't Lantern's: a little under what
/// music would be.
const ELSEWHERE: f64 = 0.8;

/// The output this computer's sound is heard on. Never a Lantern channel: a
/// voice test must not go out with a stream.
fn heard_on<'a>(g: &'a sg::Graph, listening: &str) -> &'a str {
    let outs = g.outputs();
    let real = |name: &str| outs.iter().find(|n| n.name == name).map(|n| n.name.as_str());
    g.default_now.as_deref().or(g.configured_default.as_deref()).and_then(real).or_else(|| real(listening)).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use crate::sound_graph::{self as sg, Pretend, Tools, parse};

    #[test]
    fn a_voice_test_is_heard_where_the_computer_plays_and_never_on_a_channel() {
        let mut p = Pretend::new(None);
        let mut g = parse(&p.dump().unwrap());
        let outs: Vec<String> = g.outputs().iter().map(|n| n.name.clone()).collect();
        assert!(outs.len() > 1);
        g.configured_default = None;
        g.default_now = Some(outs[1].clone());
        assert_eq!(super::heard_on(&g, &outs[0]), outs[1]);
        g.default_now = Some(crate::pw_config::channel_node(6));
        assert_eq!(super::heard_on(&g, &outs[0]), outs[0], "through the listening device, not the channel");
        assert_eq!(super::heard_on(&g, ""), "", "nowhere, so the page says so");
    }

    #[test]
    fn only_apps_that_share_a_channel_get_a_listener_of_their_own() {
        let app = |id: u32, ch: usize| sg::Node { id, serial: u64::from(id) + 100, name: format!("app{id}"), app: format!("app{id}"), class: "Stream/Output/Audio".into(), sends_to: vec![crate::pw_config::channel_node(ch)], ..sg::Node::default() };
        let mut g = sg::Graph { nodes: vec![app(1, 5), app(2, 5), app(3, 4)], ..Default::default() };
        assert_eq!(g.apps().len(), 3);
        let first = super::app_aims(&g, &[None; super::APP_METERS]);
        assert_eq!(first[..3], [Some(101), Some(102), None], "app 3 is as loud as its channel");
        // One goes, one comes: the other keeps its place.
        g.nodes[0] = app(4, 5);
        assert_eq!(super::app_aims(&g, &first)[..3], [Some(104), Some(102), None]);
        // A muted one isn't listened to, and there are never too many.
        g.nodes[1].muted = Some(true);
        assert_eq!(super::app_aims(&g, &first)[..2], [Some(104), None]);
        g.nodes = (1..40).map(|i| app(i, 5)).collect();
        assert!(super::app_aims(&g, &first).iter().all(Option::is_some));
    }

    #[test]
    fn meters_listen_only_to_nodes_that_are_there() {
        let mut p = Pretend::new(None);
        let g = parse(&p.dump().unwrap());
        let t = super::meter_targets(&g);
        assert_eq!(t.len(), super::METERS);
        // Without Lantern's devices loaded only the Beacn mic has a meter.
        assert_eq!(t[1].node, "alsa_input.usb-Beacn_Studio_LA0001-00.mono-fallback");
        assert!(!t[1].sink);
        assert!(t.iter().enumerate().all(|(i, x)| i == 1 || x.node.is_empty()));
    }

    #[test]
    fn a_mixs_screen_shows_the_mic_too_while_the_channels_are_on() {
        let mut p = Pretend::new(None);
        let mut g = parse(&p.dump().unwrap());
        let mut t = super::meter_targets(&g);
        super::only_a_mix(&mut t);
        assert!(t.iter().all(|x| x.node.is_empty()), "no channels, so no listening to the mic either");
        g.nodes.push(sg::Node { id: 9001, name: crate::pw_config::mix_node(0), class: "Audio/Sink".into(), ..sg::Node::default() });
        let mut t = super::meter_targets(&g);
        super::only_a_mix(&mut t);
        assert_eq!(t[1].node, "alsa_input.usb-Beacn_Studio_LA0001-00.mono-fallback");
        assert!(t[1].awake && t[super::METERS - 1].node.is_empty());
    }

    /// Runs the sound thread on these tools; its reports come back here.
    fn run_worker(tools: Box<dyn Tools>) -> (std::sync::mpsc::Sender<super::Job>, std::sync::mpsc::Receiver<super::Report>) {
        let (jobs, rx) = std::sync::mpsc::channel();
        let (tx, reports) = std::sync::mpsc::channel();
        std::thread::spawn(move || super::worker(tools, rx, move |r| drop(tx.send(r))));
        (jobs, reports)
    }

    fn sync(mic_muted: bool) -> super::Job {
        super::Job::Sync { gentle: Default::default(), ways: vec![], mixer: Box::default(), listen: Default::default(), apps: Default::default(), mic_muted, port: (None, None, vec![]), rate: sg::RateChoice::Auto, mic_from: None, mic_lock: None, fade: false }
    }

    fn pick(mic: &str) -> super::Job {
        let super::Job::Sync { mixer, listen, apps, mic_muted, port, rate, mic_lock, fade, .. } = sync(false) else { unreachable!() };
        super::Job::Sync { gentle: Default::default(), ways: vec![], mixer, listen, apps, mic_muted, port, rate, mic_lock, fade, mic_from: Some(mic.into()) }
    }

    /// The first report whose graph passes `ok`, within a few seconds.
    fn wait_for(reports: &std::sync::mpsc::Receiver<super::Report>, ok: impl Fn(&super::Report) -> bool) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while let Some(left) = end.checked_duration_since(std::time::Instant::now()) {
            match reports.recv_timeout(left) {
                Ok(r) if ok(&r) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    }

    #[test]
    fn mute_the_mic_mutes_the_beacn_mic_in_pipewire_and_unmutes_it_again() {
        let (jobs, reports) = run_worker(Box::new(Pretend::new(None)));
        let mic = |r: &super::Report| r.graph.as_ref().and_then(|g| g.my_mic()).and_then(|n| n.muted);
        jobs.send(sync(true)).unwrap();
        assert!(wait_for(&reports, |r| mic(r) == Some(true)), "muted even with Lantern's devices off");
        jobs.send(sync(false)).unwrap();
        assert!(wait_for(&reports, |r| mic(r) == Some(false)), "unmuted when turned off");
    }

    /// A PipeWire whose mic comes back open after a restart, and once more a
    /// little later, as when the sound system sets it up in steps.
    struct ComesBackOpen {
        p: Pretend,
        open_at: Vec<std::time::Instant>,
        heard: std::sync::Arc<std::sync::Mutex<std::time::Duration>>,
        since: Option<std::time::Instant>,
    }
    impl ComesBackOpen {
        fn mic(&mut self) -> Option<sg::Node> {
            sg::my_mics(&sg::parse(&self.p.dump().ok()?)).next().cloned()
        }
        fn open(&mut self) {
            let id = self.mic().unwrap().id;
            self.p.apply(&sg::Change::SourceMute { id, on: false }).unwrap();
            self.since = Some(std::time::Instant::now());
        }
    }
    impl Tools for ComesBackOpen {
        fn extras(&mut self, _: &crate::fx::Orders) -> Result<(), String> {
            Ok(())
        }
        fn dump(&mut self) -> Result<String, String> {
            if self.open_at.first().is_some_and(|t| *t <= std::time::Instant::now()) {
                self.open_at.remove(0);
                self.open();
            }
            self.p.dump()
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            if let (sg::Change::SourceMute { on: true, .. }, Some(t)) = (c, self.since.take()) {
                *self.heard.lock().unwrap() += t.elapsed();
            }
            self.p.apply(c)
        }
        fn restart(&mut self) -> Result<(), String> {
            self.p.restart()?;
            self.open();
            self.open_at = vec![std::time::Instant::now() + std::time::Duration::from_millis(150)];
            Ok(())
        }
    }

    #[test]
    fn a_muted_mic_that_comes_back_open_after_a_restart_is_muted_at_once() {
        let heard = std::sync::Arc::new(std::sync::Mutex::new(std::time::Duration::ZERO));
        let (jobs, reports) = run_worker(Box::new(ComesBackOpen { p: Pretend::new(None), open_at: vec![], heard: heard.clone(), since: None }));
        let mic = |r: &super::Report| r.graph.as_ref().and_then(|g| g.my_mic()).and_then(|n| n.muted);
        jobs.send(sync(true)).unwrap();
        assert!(wait_for(&reports, |r| mic(r) == Some(true)));
        jobs.send(super::Job::Restart).unwrap();
        assert!(wait_for(&reports, |r| r.restarted && mic(r) == Some(true)), "muted by the first look");
        let open = *heard.lock().unwrap();
        assert!(open > std::time::Duration::ZERO && open < std::time::Duration::from_millis(150), "open for {open:?} in all");
    }

    #[test]
    fn the_sound_is_held_at_96_khz_for_the_studios_second_port_and_let_go_after() {
        let (jobs, reports) = run_worker(Box::new(Pretend::new(None)));
        let rate = |r: &super::Report| r.graph.as_ref().and_then(|g| g.forced_rate);
        jobs.send(sync(false)).unwrap();
        assert!(wait_for(&reports, |r| rate(r) == Some(96000)), "96 kHz while the second port is there, even with Lantern's devices off");
        let fixed = |r| super::Job::Sync { gentle: Default::default(), ways: vec![], mixer: Box::default(), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: r };
        jobs.send(fixed(sg::RateChoice::Hz48)).unwrap();
        assert!(wait_for(&reports, |r| rate(r) == Some(48000)), "the person's own pick holds");
    }

    /// A PipeWire whose settings can be reset from the test (as some
    /// desktops do after a wake), counting how often Lantern Audio set the
    /// rate.
    struct ResetRate {
        p: Pretend,
        reset: std::sync::Arc<std::sync::atomic::AtomicBool>,
        set: std::sync::Arc<std::sync::atomic::AtomicU32>,
    }
    impl Tools for ResetRate {
        fn extras(&mut self, _: &crate::fx::Orders) -> Result<(), String> {
            Ok(())
        }
        fn dump(&mut self) -> Result<String, String> {
            if self.reset.swap(false, std::sync::atomic::Ordering::SeqCst) {
                self.p.apply(&sg::Change::ForceRate(0))?;
            }
            self.p.dump()
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            if *c == sg::Change::ForceRate(96000) {
                self.set.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            self.p.apply(c)
        }
        fn restart(&mut self) -> Result<(), String> {
            self.p.restart()
        }
    }

    #[test]
    fn after_a_wake_a_lost_96_khz_comes_back_once_and_a_fight_is_given_up() {
        use std::sync::atomic::Ordering::SeqCst;
        let reset = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let set = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let tools = ResetRate { p: Pretend::new(None), reset: reset.clone(), set: set.clone() };
        let (jobs, reports) = run_worker(Box::new(tools));
        let rate = |r: &super::Report| r.graph.as_ref().and_then(|g| g.forced_rate);
        jobs.send(sync(false)).unwrap();
        assert!(wait_for(&reports, |r| rate(r) == Some(96000)));
        assert_eq!(set.load(SeqCst), 1);
        // The computer slept, and its sound settings were reset meanwhile.
        // The wake asks for a look at once.
        reset.store(true, SeqCst);
        jobs.send(super::Job::Look).unwrap();
        assert!(wait_for(&reports, |r| set.load(SeqCst) == 2 && rate(r) == Some(96000) && r.problem.is_none()), "put back, with nothing said");
        // Reset again straight away: something keeps undoing it.
        reset.store(true, SeqCst);
        jobs.send(super::Job::Look).unwrap();
        assert!(wait_for(&reports, |r| r.problem.as_deref() == Some(sg::RATE_NOT_KEPT)), "one plain line");
        jobs.send(super::Job::Look).unwrap();
        assert!(wait_for(&reports, |r| r.graph.is_some() && r.problem.is_none() && r.rate_given_up), "the note still holds");
        assert_eq!(set.load(SeqCst), 2, "no fight");
        // A PipeWire restart starts afresh, quietly, and the note is over.
        jobs.send(super::Job::Restart).unwrap();
        assert!(wait_for(&reports, |r| set.load(SeqCst) == 3 && rate(r) == Some(96000) && r.problem.is_none() && !r.rate_given_up));
        let shown = crate::lang::t(sg::RATE_NOT_KEPT);
        assert!(super::rate_note_over(&shown, false) && !super::rate_note_over(&shown, true));
        assert!(!super::rate_note_over(&crate::lang::t(super::NOT_FOUND), false), "only the rate's own notes");
    }

    /// A PipeWire that can't be read for a while after it restarts.
    struct SlowRestart {
        p: Pretend,
        fails: u32,
    }
    impl Tools for SlowRestart {
        fn extras(&mut self, _: &crate::fx::Orders) -> Result<(), String> {
            Ok(())
        }
        fn dump(&mut self) -> Result<String, String> {
            if self.fails > 0 {
                self.fails -= 1;
                return Err("pw-dump took too long".into());
            }
            self.p.dump()
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            self.p.apply(c)
        }
        fn restart(&mut self) -> Result<(), String> {
            self.fails = 2;
            self.p.restart()
        }
    }

    #[test]
    fn a_slow_read_just_after_a_restart_means_still_restarting() {
        let (jobs, reports) = run_worker(Box::new(SlowRestart { p: Pretend::new(None), fails: 0 }));
        jobs.send(super::Job::Restart).unwrap();
        assert!(wait_for(&reports, |r| r.graph.is_none() && r.settling && r.restarted), "the first failed read says so");
        assert!(wait_for(&reports, |r| r.graph.is_some() && r.settling), "and it's read again within seconds");
    }

    /// A PipeWire that has trouble with Lantern's devices, until they're
    /// gone.
    struct Trouble {
        p: Pretend,
        how: How,
        ours: bool,
        down: bool,
        crashes: u32,
        /// Times starting it again fails first.
        stuck: u8,
        reads: u32,
        log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }
    #[derive(Clone, Copy, PartialEq)]
    enum How {
        /// systemd gives up on it.
        GivesUp,
        /// It never answers.
        Silent,
        /// It crashes every few seconds and answers in between.
        Now,
        /// One read is slow after the restart, then all is well.
        Slow,
    }
    impl Trouble {
        fn new(how: How) -> Self {
            Trouble { p: Pretend::new(None), how, ours: true, down: false, crashes: 0, stuck: 0, reads: 0, log: Default::default() }
        }
    }
    impl Tools for Trouble {
        fn dump(&mut self) -> Result<String, String> {
            if !self.down {
                return self.p.dump();
            }
            self.reads += 1;
            if self.how == How::Now {
                self.crashes += 1;
            }
            match self.how {
                How::Now if self.reads % 2 == 0 => self.p.dump(),
                How::Slow if self.reads > 1 => self.p.dump(),
                _ => Err("no PipeWire".into()),
            }
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            self.log.lock().unwrap().push(format!("{} {}", c.kind(), if self.down { "down" } else { "up" }));
            self.p.apply(c)
        }
        fn extras(&mut self, _: &crate::fx::Orders) -> Result<(), String> {
            Ok(())
        }
        fn restart(&mut self) -> Result<(), String> {
            self.down = true;
            Ok(())
        }
        fn health(&mut self) -> super::sg::Health {
            super::sg::Health { failed: self.down && self.how == How::GivesUp, crashes: self.crashes, ours: self.ours }
        }
        fn take_away(&mut self) -> Result<(), String> {
            self.log.lock().unwrap().push("away".into());
            self.ours = false;
            Ok(())
        }
        fn revive(&mut self, _again: bool) -> Result<(), String> {
            if self.stuck > 0 {
                self.stuck -= 1;
                return Err("took too long".into());
            }
            self.down = false;
            Ok(())
        }
    }

    #[test]
    fn a_sound_system_that_doesnt_start_with_our_devices_gets_them_taken_away() {
        for how in [How::GivesUp, How::Silent, How::Now] {
            let (jobs, reports) = run_worker(Box::new(Trouble::new(how)));
            assert!(wait_for(&reports, |r| r.graph.is_some() && !r.undone));
            jobs.send(super::Job::Restart).unwrap();
            let asked = std::time::Instant::now();
            while !wait_for(&reports, |r| r.undone && r.graph.is_none()) {
                assert!(asked.elapsed() < std::time::Duration::from_secs(40), "taken away");
            }
            assert!(wait_for(&reports, |r| r.graph.is_some() && !r.undone), "and the sound is back");
        }
        // Already down when Lantern Audio opens, after a login.
        let (_jobs, reports) = run_worker(Box::new(Trouble { down: true, ..Trouble::new(How::GivesUp) }));
        assert!(wait_for(&reports, |r| r.undone) && wait_for(&reports, |r| r.graph.is_some()));
    }

    #[test]
    fn it_keeps_trying_until_the_sound_is_back_and_then_sets_the_output() {
        let mut t = Trouble { down: true, stuck: 1, ..Trouble::new(How::GivesUp) };
        t.p.graph.configured_default = Some(format!("{}channel.system", super::pw_config::PREFIX));
        let log = t.log.clone();
        let (jobs, reports) = run_worker(Box::new(t));
        assert!(wait_for(&reports, |r| r.undone));
        jobs.send(super::Job::Change(super::sg::Change::Default(None))).unwrap();
        let since = std::time::Instant::now();
        while !wait_for(&reports, |r| r.graph.is_some()) {
            assert!(since.elapsed() < std::time::Duration::from_secs(40), "tried again");
        }
        let log = log.lock().unwrap();
        assert_eq!(log[..2], ["away", "default output up"], "not lost, and not sent to a sound system that's down");
    }

    #[test]
    fn devices_that_are_fine_stay() {
        // A slow start after a restart.
        let t = Trouble::new(How::Slow);
        let log = t.log.clone();
        let (jobs, reports) = run_worker(Box::new(t));
        assert!(wait_for(&reports, |r| r.graph.is_some()));
        jobs.send(super::Job::Restart).unwrap();
        assert!(wait_for(&reports, |r| r.graph.is_none() && !r.undone) && wait_for(&reports, |r| r.graph.is_some()));
        // A sound system that's down without devices of ours isn't ours to
        // start.
        let t = Trouble { down: true, ours: false, ..Trouble::new(How::GivesUp) };
        let other = t.log.clone();
        let (_jobs, reports) = run_worker(Box::new(t));
        assert!(wait_for(&reports, |r| r.graph.is_none() && !r.undone));
        for l in [log, other] {
            assert!(!l.lock().unwrap().contains(&"away".to_string()));
        }
    }

    /// By hand, on a PC whose sound may be stopped for a moment: watches the
    /// real PipeWire for LANTERN_WATCH seconds as the window does, and says
    /// what it sees. With LANTERN_RESTART it restarts the sound first.
    #[test]
    #[ignore]
    fn live_watch_of_this_pc() {
        let secs = std::env::var("LANTERN_WATCH").ok().and_then(|s| s.parse().ok()).unwrap_or(30);
        let (jobs, reports) = run_worker(Box::new(super::sg::Real::default()));
        if std::env::var_os("LANTERN_RESTART").is_some() {
            jobs.send(super::Job::Restart).unwrap();
        }
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(secs) {
            if let Ok(r) = reports.recv_timeout(std::time::Duration::from_secs(1)) {
                let what = match &r.graph {
                    None => "no answer",
                    Some(g) if g.has_lantern() => "channels there",
                    Some(_) => "sound without channels",
                };
                println!("{:6.1} s: {what}{}{}", start.elapsed().as_secs_f32(), if r.undone { ", TAKEN AWAY" } else { "" }, r.problem.map(|p| format!(", {p}")).unwrap_or_default());
            }
        }
    }

    /// A PipeWire that takes a while over everything.
    struct Slow(Pretend, std::sync::Arc<std::sync::Mutex<Vec<crate::sound_graph::Change>>>);
    impl Tools for Slow {
        fn extras(&mut self, _: &crate::fx::Orders) -> Result<(), String> {
            Ok(())
        }
        fn dump(&mut self) -> Result<String, String> {
            std::thread::sleep(std::time::Duration::from_millis(100));
            self.0.dump()
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            self.1.lock().unwrap().push(c.clone());
            self.0.apply(c)
        }
        fn restart(&mut self) -> Result<(), String> {
            self.0.restart()
        }
    }

    /// Two Beacn mics: which are plugged in now, by PipeWire's number.
    struct Mics(std::sync::Arc<std::sync::Mutex<Vec<(u32, &'static str)>>>);
    impl Tools for Mics {
        fn extras(&mut self, _: &crate::fx::Orders) -> Result<(), String> {
            Ok(())
        }
        fn dump(&mut self) -> Result<String, String> {
            let list: Vec<_> = self.0.lock().unwrap().iter().map(|(id, n)| serde_json::json!({ "id": id, "type": "PipeWire:Interface:Node", "info": { "props": { "node.name": format!("alsa_input.usb-BEACN_{n}-00.mono-fallback"), "media.class": "Audio/Source", "object.serial": id } } })).collect();
            Ok(serde_json::json!(list).to_string())
        }
        fn apply(&mut self, _: &crate::sound_graph::Change) -> Result<(), String> {
            Ok(())
        }
        fn restart(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    /// A pretend PipeWire whose listening device can be unplugged and
    /// plugged in again (as a new node, like after a wake), and whose next
    /// reads can be set one by one (there or not). Every change is kept.
    struct Plugs {
        p: Pretend,
        state: std::sync::Arc<std::sync::Mutex<PlugState>>,
    }

    #[derive(Default)]
    struct PlugState {
        gone: bool,
        next_reads: std::collections::VecDeque<bool>,
        log: Vec<crate::sound_graph::Change>,
        kept: Option<crate::sound_graph::Node>,
        /// Moves of Your mix take this many reads to happen, as the real
        /// sound system's can.
        slow_moves: usize,
        on_the_way: Vec<(usize, crate::sound_graph::Change)>,
        /// How often the sound system was read.
        reads: usize,
        /// Every change of one whole round fails, as when the sound system
        /// is busy: 1 arms it at the next read, 2 fails until the read after.
        fail_round: u8,
    }

    const PHONES: &str = "alsa_output.usb-Beacn_Studio_LA0001-00.analog-stereo";

    impl Tools for Plugs {
        fn extras(&mut self, o: &crate::fx::Orders) -> Result<(), String> {
            self.p.extras(o)
        }
        fn dump(&mut self) -> Result<String, String> {
            let mut st = self.state.lock().unwrap();
            st.reads += 1;
            st.fail_round = match st.fail_round {
                1 => 2,
                _ => 0,
            };
            let gone = st.next_reads.pop_front().unwrap_or(st.gone);
            let there = self.p.graph.by_name(PHONES).is_some();
            if gone && there {
                let i = self.p.graph.nodes.iter().position(|n| n.name == PHONES).unwrap();
                st.kept = Some(self.p.graph.nodes.remove(i));
                // (WirePlumber leaves what played there with nowhere to go.)
                self.p.graph.nodes.iter_mut().for_each(|n| n.sends_to.retain(|t| t != PHONES));
            } else if !gone && !there {
                let mut n = st.kept.take().expect("the headphones from before");
                // Back as a new node, as after a wake.
                n.id += 500;
                n.serial += 500;
                self.p.graph.nodes.push(n);
            }
            let due: Vec<crate::sound_graph::Change> = {
                st.on_the_way.iter_mut().for_each(|(n, _)| *n = n.saturating_sub(1));
                let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut st.on_the_way).into_iter().partition(|(n, _)| *n == 0);
                st.on_the_way = wait;
                due.into_iter().map(|(_, c)| c).collect()
            };
            drop(st);
            for c in due {
                let _ = self.p.apply(&c);
            }
            self.p.dump()
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            let mut st = self.state.lock().unwrap();
            if st.fail_round == 2 {
                return Err("busy".into());
            }
            st.log.push(c.clone());
            if st.slow_moves > 0
                && let crate::sound_graph::Change::Target { id, .. } = c
                && self.p.graph.nodes.iter().any(|n| n.id == *id && n.name == "lantern_audio.listen.out")
            {
                let n = st.slow_moves;
                st.on_the_way.push((n, c.clone()));
                return Ok(());
            }
            drop(st);
            self.p.apply(c)
        }
        fn restart(&mut self) -> Result<(), String> {
            self.p.restart()
        }
    }

    fn plugs(name: &str) -> (std::sync::mpsc::Sender<super::Job>, std::sync::mpsc::Receiver<super::Report>, std::sync::Arc<std::sync::Mutex<PlugState>>, std::path::PathBuf) {
        use crate::sound_graph::{Mixer, listening_device};
        let dir = std::env::temp_dir().join(format!("lantern-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let mut p = Pretend::new(Some(conf.clone()));
        let g = parse(&p.dump().unwrap());
        crate::pw_config::write_at(&conf, &Mixer::default().layout(None, listening_device(&g, None))).unwrap();
        p.restart().unwrap();
        let state = std::sync::Arc::new(std::sync::Mutex::new(PlugState::default()));
        let (jobs, reports) = run_worker(Box::new(Plugs { p, state: state.clone() }));
        (jobs, reports, state, dir)
    }

    fn listen_on_phones() -> super::Job {
        let super::Job::Sync { mixer, apps, mic_muted, port, rate, mic_lock, fade, mic_from, .. } = sync(false) else { unreachable!() };
        let listen = crate::sound_graph::Listen { on: Some(PHONES.into()), ..Default::default() };
        super::Job::Sync { gentle: Default::default(), ways: vec![], mixer, listen, apps, mic_muted, port, rate, mic_lock, fade, mic_from }
    }

    /// Where Main Out plays in a report.
    fn main_out(r: &super::Report) -> Option<Vec<String>> {
        r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out")).map(|n| n.sends_to.clone())
    }

    /// Main Out's node, once it plays on the picked headphones.
    fn main_out_id(reports: &std::sync::mpsc::Receiver<super::Report>) -> u32 {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while std::time::Instant::now() < end {
            if let Ok(r) = reports.recv_timeout(std::time::Duration::from_secs(8))
                && let Some(n) = r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out"))
                && n.sends_to == [PHONES.to_string()]
            {
                return n.id;
            }
        }
        panic!("Your mix should play on the picked headphones")
    }

    /// The moves Main Out was given, by the device's name.
    fn main_out_moves(state: &std::sync::Arc<std::sync::Mutex<PlugState>>, out: u32) -> Vec<String> {
        state.lock().unwrap().log.iter().filter_map(|c| match c {
            crate::sound_graph::Change::Target { id, to } if *id == out => Some(to.clone()),
            _ => None,
        }).collect()
    }

    #[test]
    fn unplugged_listening_headphones_move_your_mix_and_it_comes_back_in_steps() {
        use crate::sound_graph::Change;
        const SPEAKERS: &str = "alsa_output.pci-0000_00_1f.3.analog-stereo";
        let (jobs, reports, state, dir) = plugs("unplug");
        jobs.send(listen_on_phones()).unwrap();
        let out = main_out_id(&reports);
        // Unplugged: on the speakers, as the desktop would, never silence.
        state.lock().unwrap().gone = true;
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![SPEAKERS.into()])), "Your mix should play on the speakers while the headphones are gone");
        for _ in 0..3 {
            jobs.send(super::Job::Look).unwrap();
            assert!(reports.recv_timeout(std::time::Duration::from_secs(8)).is_ok_and(|r| main_out(&r) == Some(vec![SPEAKERS.into()])), "still there");
        }
        let moves = main_out_moves(&state, out);
        let off = crate::pw_config::off_node();
        assert!(moves.iter().all(|m| *m == off || m == PHONES || m == SPEAKERS), "Main Out went somewhere else: {moves:?}");
        assert!(moves.iter().any(|m| m == SPEAKERS), "{moves:?}");
        // Plugged in again (a new node): back on them, from silence in steps.
        state.lock().unwrap().log.clear();
        state.lock().unwrap().gone = false;
        jobs.send(super::Job::Look).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![PHONES.into()])), "Your mix should come back on the headphones");
        assert!(wait_for(&reports, |r| r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out")).is_some_and(|n| n.level.is_some_and(|l| (l - 0.72).abs() < 0.01))), "Main Out should get back to its level");
        let levels: Vec<f32> = state.lock().unwrap().log.iter().filter_map(|c| match c {
            Change::Level { id, level } if *id == out => Some(*level),
            _ => None,
        }).collect();
        assert!(levels.len() > 5 && levels[0] <= 0.06, "Main Out should start from silence: {levels:?}");
        assert!(levels.windows(2).all(|w| w[1] <= w[0] + 0.051), "and come up in small steps: {levels:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app's own message for Your mix, nothing picked: the mixer's
    /// level belongs to `level_of`.
    fn nothing_picked(level_of: &str, you: f32, levels: &[(&str, f32)]) -> super::Job {
        let mut j = sync(false);
        if let super::Job::Sync { mixer, listen, .. } = &mut j {
            mixer.you[0] = you;
            *listen = crate::sound_graph::Listen { on: None, usual: None, level_of: Some(level_of.into()), levels: levels.iter().map(|(k, v)| (k.to_string(), *v)).collect() };
        }
        j
    }

    /// Main Out's levels in the log since it moved onto `device`, and whether
    /// each step from silence was small.
    fn levels_after_moving_to(state: &std::sync::Arc<std::sync::Mutex<PlugState>>, out: u32, device: &str) -> Vec<f32> {
        use crate::sound_graph::Change;
        let log = state.lock().unwrap().log.clone();
        let from = log.iter().rposition(|c| matches!(c, Change::Target { id, to } if *id == out && to == device)).expect("moved there");
        // A level set right before the move counts too: it's heard there.
        let start = log[..from].iter().rposition(|c| matches!(c, Change::Level { id, .. } if *id == out)).filter(|i| from - i <= 1).unwrap_or(from);
        log[start..].iter().filter_map(|c| match c {
            Change::Level { id, level } if *id == out => Some(*level),
            _ => None,
        }).collect()
    }

    fn small_steps(levels: &[f32], to: f32) {
        assert!(levels.first().is_some_and(|l| *l <= 0.06), "starts from (near) silence: {levels:?}");
        assert!(levels.windows(2).all(|w| w[1] - w[0] <= 0.051), "small steps: {levels:?}");
        assert!(levels.iter().all(|l| *l <= to + 0.001), "never above its level: {levels:?}");
        assert!(levels.last().is_some_and(|l| (l - to).abs() < 0.01), "gets back to its level: {levels:?}");
    }

    #[test]
    fn picked_headphones_back_after_an_unplug_come_up_in_small_steps() {
        let (jobs, reports, state, dir) = plugs("back-picked");
        let level = |r: &super::Report| r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out")).and_then(|n| n.level);
        let mut job = listen_on_phones();
        if let super::Job::Sync { mixer, .. } = &mut job {
            mixer.you[0] = 0.8;
        }
        let again = || {
            let mut j = listen_on_phones();
            if let super::Job::Sync { mixer, .. } = &mut j {
                mixer.you[0] = 0.8;
            }
            j
        };
        jobs.send(job).unwrap();
        let out = main_out_id(&reports);
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)));
        state.lock().unwrap().gone = true;
        jobs.send(again()).unwrap();
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| l < 0.01)));
        state.lock().unwrap().gone = false;
        jobs.send(again()).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![PHONES.into()])));
        state.lock().unwrap().reads = 0;
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)), "back to its level");
        small_steps(&levels_after_moving_to(&state, out, PHONES), 0.8);
        // Two steps a round, and one read: about three seconds on a real
        // sound system, where a read takes a quarter of a second or more.
        let reads = state.lock().unwrap().reads;
        assert!(reads <= 12, "{reads} reads to come back from silence");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Turned down in the middle of a climb back: it never goes on up past
    /// where it was (the climb's second step waits for the new level).
    #[test]
    fn turned_down_during_a_climb_it_never_goes_higher() {
        use crate::sound_graph::Change;
        let (jobs, reports, state, dir) = plugs("climb-down");
        let level = |r: &super::Report| r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out")).and_then(|n| n.level);
        let at = |you: f32| {
            let mut j = listen_on_phones();
            if let super::Job::Sync { mixer, .. } = &mut j {
                mixer.you[0] = you;
            }
            j
        };
        jobs.send(at(0.8)).unwrap();
        let out = main_out_id(&reports);
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)));
        state.lock().unwrap().gone = true;
        jobs.send(at(0.8)).unwrap();
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| l < 0.01)));
        let back_at = {
            let mut st = state.lock().unwrap();
            st.gone = false;
            st.log.len()
        };
        jobs.send(at(0.8)).unwrap();
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| l >= 0.3)));
        let levels = |from: usize| -> Vec<f32> {
            state.lock().unwrap().log[from..].iter().filter_map(|c| match c {
                Change::Level { id, level } if *id == out => Some(*level),
                _ => None,
            }).collect()
        };
        let (sent_at, before) = {
            let n = state.lock().unwrap().log.len();
            jobs.send(at(0.2)).unwrap();
            (n, levels(back_at).into_iter().fold(0.0f32, f32::max))
        };
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.2).abs() < 0.01)));
        let after = levels(sent_at);
        assert!(after.iter().all(|l| *l <= before + 0.001), "went higher after being turned down from {before}: {after:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Back on the headphones, but the round's changes didn't go through:
    /// the next round still starts it from silence.
    #[test]
    fn a_failed_round_still_brings_your_mix_back_from_silence() {
        const SPEAKERS: &str = "alsa_output.pci-0000_00_1f.3.analog-stereo";
        let (jobs, reports, state, dir) = plugs("back-failed");
        let level = |r: &super::Report| r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out")).and_then(|n| n.level);
        jobs.send(nothing_picked(PHONES, 0.8, &[])).unwrap();
        let out = main_out_id(&reports);
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)));
        state.lock().unwrap().gone = true;
        jobs.send(nothing_picked(PHONES, 0.8, &[])).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![SPEAKERS.into()])));
        jobs.send(nothing_picked(SPEAKERS, 0.5, &[(PHONES, 0.8)])).unwrap();
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.5).abs() < 0.01)));
        // Back on the headphones, and that round's changes all fail.
        {
            let mut st = state.lock().unwrap();
            st.gone = false;
            st.fail_round = 1;
        }
        jobs.send(nothing_picked(SPEAKERS, 0.5, &[(PHONES, 0.8)])).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![PHONES.into()])));
        jobs.send(nothing_picked(PHONES, 0.8, &[(SPEAKERS, 0.5)])).unwrap();
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)), "back to its level");
        small_steps(&levels_after_moving_to(&state, out, PHONES), 0.8);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Mute the mic" turned off while the sound system is busy: tried again,
    /// never left muted while the page shows it on.
    #[test]
    fn turning_the_mic_mute_off_is_tried_again_when_it_fails() {
        let (jobs, reports, state, dir) = plugs("unmute-again");
        let muted = |r: &super::Report| r.graph.as_ref().and_then(|g| crate::sound_graph::my_mics(g).next().map(|n| n.muted == Some(true)));
        let mut on = listen_on_phones();
        if let super::Job::Sync { mic_muted, .. } = &mut on {
            *mic_muted = true;
        }
        jobs.send(on).unwrap();
        assert!(wait_for(&reports, |r| muted(r) == Some(true)), "muted first");
        state.lock().unwrap().fail_round = 1;
        jobs.send(listen_on_phones()).unwrap();
        assert!(wait_for(&reports, |r| muted(r) == Some(false)), "and unmuted in the end");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_nothing_picked_your_mix_comes_up_in_small_steps_wherever_it_goes() {
        const SPEAKERS: &str = "alsa_output.pci-0000_00_1f.3.analog-stereo";
        let (jobs, reports, state, dir) = plugs("back-unpicked");
        let level = |r: &super::Report| r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out")).and_then(|n| n.level);
        jobs.send(nothing_picked(PHONES, 0.8, &[])).unwrap();
        let out = main_out_id(&reports);
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)));
        // Unplugged: it goes to the speakers (as the desktop would), at
        // their own level and from silence.
        state.lock().unwrap().gone = true;
        jobs.send(nothing_picked(PHONES, 0.8, &[])).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![SPEAKERS.into()])));
        jobs.send(nothing_picked(SPEAKERS, 0.5, &[(PHONES, 0.8)])).unwrap();
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.5).abs() < 0.01)));
        small_steps(&levels_after_moving_to(&state, out, SPEAKERS), 0.5);
        // Back: to the headphones, from silence up to their own level.
        state.lock().unwrap().gone = false;
        jobs.send(nothing_picked(SPEAKERS, 0.5, &[(PHONES, 0.8)])).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![PHONES.into()])));
        jobs.send(nothing_picked(PHONES, 0.8, &[(SPEAKERS, 0.5)])).unwrap();
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)));
        small_steps(&levels_after_moving_to(&state, out, PHONES), 0.8);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_slow_move_never_makes_up_the_steps_it_held_back() {
        const SPEAKERS: &str = "alsa_output.pci-0000_00_1f.3.analog-stereo";
        let (jobs, reports, state, dir) = plugs("back-slow");
        let level = |r: &super::Report| r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out")).and_then(|n| n.level);
        jobs.send(nothing_picked(PHONES, 0.8, &[])).unwrap();
        let out = main_out_id(&reports);
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)));
        // Longer than a climb is waited for (CLIMB_FOR), on a busy PC.
        state.lock().unwrap().slow_moves = 12;
        state.lock().unwrap().gone = true;
        jobs.send(nothing_picked(PHONES, 0.8, &[])).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![SPEAKERS.into()])));
        jobs.send(nothing_picked(SPEAKERS, 0.5, &[(PHONES, 0.8)])).unwrap();
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.5).abs() < 0.01)));
        state.lock().unwrap().gone = false;
        jobs.send(nothing_picked(SPEAKERS, 0.5, &[(PHONES, 0.8)])).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![PHONES.into()])));
        jobs.send(nothing_picked(PHONES, 0.8, &[(SPEAKERS, 0.5)])).unwrap();
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)));
        // Every level heard on the headphones, from when they really
        // got Your mix.
        use crate::sound_graph::Change;
        let log = state.lock().unwrap().log.clone();
        let asked = log.iter().rposition(|c| matches!(c, Change::Target { id, to } if *id == out && to == PHONES)).unwrap();
        let levels: Vec<f32> = log[asked..].iter().filter_map(|c| match c { Change::Level { id, level } if *id == out => Some(*level), _ => None }).collect();
        assert!(levels.windows(2).all(|w| w[1] - w[0] <= 0.051), "small steps even after a slow move: {levels:?}");
        assert!(levels.first().is_some_and(|l| *l <= 0.06), "{levels:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn picked_headphones_that_arrive_after_the_start_come_up_in_small_steps() {
        let (jobs, reports, state, dir) = plugs("late");
        // Not there yet when Lantern Audio starts.
        state.lock().unwrap().gone = true;
        let level = |r: &super::Report| r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out")).and_then(|n| n.level);
        let job = || {
            let mut j = listen_on_phones();
            if let super::Job::Sync { mixer, .. } = &mut j {
                mixer.you[0] = 0.8;
            }
            j
        };
        jobs.send(job()).unwrap();
        assert!(wait_for(&reports, |r| main_out(r).is_some_and(|t| t != [PHONES.to_string()])), "somewhere else while they're not there");
        state.lock().unwrap().log.clear();
        state.lock().unwrap().gone = false;
        jobs.send(job()).unwrap();
        let out = main_out_id(&reports);
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)), "up to its level");
        small_steps(&levels_after_moving_to(&state, out, PHONES), 0.8);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_move_planned_while_the_headphones_were_gone_waits_once_they_are_back() {
        let (jobs, reports, state, dir) = plugs("wake");
        jobs.send(listen_on_phones()).unwrap();
        let out = main_out_id(&reports);
        state.lock().unwrap().log.clear();
        // A wake: the read the sound thread plans from comes while the
        // headphones are still away; by the time it would move Your mix
        // they're back, as a new node.
        state.lock().unwrap().next_reads = [true, false].into();
        jobs.send(super::Job::Look).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![PHONES.into()])), "Your mix should stay on the headphones");
        for _ in 0..3 {
            jobs.send(super::Job::Look).unwrap();
            let _ = reports.recv_timeout(std::time::Duration::from_secs(8));
        }
        let moves = main_out_moves(&state, out);
        assert!(moves.iter().all(|m| m == PHONES), "Main Out moved on an old reading: {moves:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_mic_plugged_in_never_takes_over_the_mixer() {
        let there = std::sync::Arc::new(std::sync::Mutex::new(vec![(60, "Mic_A")]));
        let (jobs, reports) = run_worker(Box::new(Mics(there.clone())));
        let used = |r: &super::Report| r.graph.as_ref().and_then(|g| g.my_mic()).map(|n| n.id);
        let next = || {
            jobs.send(sync(false)).unwrap();
            used(&reports.recv_timeout(std::time::Duration::from_secs(8)).expect("a report"))
        };
        assert_eq!(next(), Some(60));
        *there.lock().unwrap() = vec![(45, "Studio_B"), (60, "Mic_A")];
        assert_eq!(next(), Some(60), "a lower number doesn't make it the mixer's");
        *there.lock().unwrap() = vec![(45, "Studio_B"), (71, "Mic_A")];
        assert_eq!(next(), Some(71), "known by its name, not its number");
        // Unplugged: silence, not the other one. Plugged in again: back.
        *there.lock().unwrap() = vec![(45, "Studio_B")];
        assert_eq!(next(), None, "a mic never goes live without the person choosing it");
        *there.lock().unwrap() = vec![(45, "Studio_B"), (80, "Mic_A")];
        assert_eq!(next(), Some(80));
        // Picked by the person: that one.
        jobs.send(pick("alsa_input.usb-BEACN_Studio_B-00.mono-fallback")).unwrap();
        assert_eq!(used(&reports.recv_timeout(std::time::Duration::from_secs(8)).unwrap()), Some(45));
    }

    #[test]
    fn a_missing_mic_is_only_asked_about_when_theres_one_to_pick() {
        let there = |names: &[&str], pick: Option<&str>| {
            let nodes = names.iter().enumerate().map(|(i, n)| sg::Node { id: i as u32 + 1, name: n.to_string(), class: "Audio/Source".into(), ..sg::Node::default() }).collect();
            super::mic_gone(&sg::Graph { nodes, mic_pick: pick.map(String::from), ..sg::Graph::default() }, pick)
        };
        let (beacn, gone, cam, razer) = ("alsa_input.usb-BEACN_Mic_1-00.mono-fallback", "alsa_input.usb-BEACN_Mic_2-00.mono-fallback", "alsa_input.usb-Webcam-00.mono-fallback", "alsa_input.usb-Razer-00.mono-fallback");
        assert!(there(&[beacn], Some(gone)), "another Beacn mic");
        assert!(!there(&[cam], Some(gone)), "a webcam is no reason to ask");
        assert!(!there(&[cam], None) && !there(&[], Some(razer)));
        assert!(there(&[cam], Some(razer)));
        assert!(!there(&[cam, razer], Some(razer)));
        assert!(there(&["alsa_input.usb-BEACN_Headset_1-00.mono-fallback"], None));
    }

    #[test]
    fn a_mute_never_waits_behind_a_turning_knob() {
        use crate::sound_graph::{Change, Mixer, listening_device};
        let dir = std::env::temp_dir().join(format!("lantern-slow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let mut m = Mixer::default();
        let mut p = Pretend::new(Some(conf.clone()));
        let g = parse(&p.dump().unwrap());
        crate::pw_config::write_at(&conf, &m.layout(None, listening_device(&g, None))).unwrap();
        p.restart().unwrap();
        let music = parse(&p.dump().unwrap()).by_name("lantern_audio.route.music.you.out").unwrap().id;
        let done = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (jobs, reports) = run_worker(Box::new(Slow(p, done.clone())));
        let send = |m: &Mixer| jobs.send(super::Job::Sync { gentle: Default::default(), ways: vec![], mixer: Box::new(m.clone()), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: crate::sound_graph::RateChoice::Auto }).unwrap();
        for i in 0..40 {
            m.you[3] = 0.1 + i as f32 * 0.02;
            send(&m);
        }
        m.quiet[3] = "1000".into();
        send(&m);
        let t = std::time::Instant::now();
        assert!(
            wait_for(&reports, |r| r.graph.as_ref().is_some_and(|g| g.by_name("lantern_audio.route.music.you.out").is_some_and(|n| n.muted == Some(true)))),
            "the mute never came"
        );
        assert!(t.elapsed() < std::time::Duration::from_secs(2), "took {:?}", t.elapsed());
        let steps = done.lock().unwrap().iter().filter(|c| matches!(c, Change::Level { id, .. } if *id == music)).count();
        assert!(steps < 20, "{steps} levels set for one knob");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An app moved to a channel that's turned up more comes up gently, for
    /// whoever hears it louder there.
    #[test]
    fn a_louder_channel_is_noticed_for_each_who_hears_it() {
        let mut m = sg::Mixer::default();
        let (system, music) = (super::SYSTEM, 2);
        for c in [system, music] {
            (m.you[c + 1], m.stream[c + 1]) = (0.1, 0.1);
        }
        assert_eq!(m.louder_in(system, music), (false, false));
        m.you[music + 1] = 0.55;
        assert_eq!((m.louder_in(system, music), m.louder_in(music, system).0), ((true, false), false));
        m.stream[music + 1] = 0.55;
        assert_eq!(m.louder_in(system, music), (true, true));
        m.quiet[music + 1] = "1000".into();
        assert_eq!(m.louder_in(system, music), (false, false), "muted there");
        assert_eq!(m.louder_in(music, system), (true, true), "and out of a muted one");
    }

    /// A channel taken away: its apps play in the stand-in channel (System),
    /// which may go to mixes the old one didn't. Others hear them come up
    /// from silence too, never all at once.
    #[test]
    fn apps_from_a_channel_taken_away_come_up_from_silence_in_every_mix() {
        use crate::sound_graph::{Change, Mixer, listening_device, parse};
        let dir = std::env::temp_dir().join(format!("lantern-gone-ch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let mut m = Mixer::default();
        let mut p = Pretend::new(Some(conf.clone()));
        let g = parse(&p.dump().unwrap());
        crate::pw_config::write_at(&conf, &m.layout(None, listening_device(&g, None))).unwrap();
        p.restart().unwrap();
        let stream = parse(&p.dump().unwrap()).by_name("lantern_audio.route.system.stream.out").unwrap().id;
        let done = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (jobs, reports) = run_worker(Box::new(Slow(p, done.clone())));
        let job = |m: &Mixer, g: super::Gentle| super::Job::Sync { gentle: g, ways: vec![], mixer: Box::new(m.clone()), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: crate::sound_graph::RateChoice::Auto };
        jobs.send(job(&m, super::Gentle::default())).unwrap();
        for _ in 0..3 {
            let _ = reports.recv_timeout(std::time::Duration::from_secs(8));
        }
        done.lock().unwrap().clear();
        // Extra 2 is taken away; System is louder on the stream now.
        m.gone[8] = true;
        m.stream[super::SYSTEM + 1] = 0.9;
        jobs.send(job(&m, super::Gentle { climb: false, everyone: true, from_silence: vec![super::SYSTEM] })).unwrap();
        assert!(wait_for(&reports, |r| r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.route.system.stream.out")).and_then(|n| n.level).is_some_and(|l| (l - 0.9).abs() < 0.01)));
        let levels: Vec<f32> = done.lock().unwrap().iter().filter_map(|c| match c {
            Change::Level { id, level } if *id == stream => Some(*level),
            _ => None,
        }).collect();
        assert!(levels.first().is_some_and(|l| *l <= 0.06), "the stream hears it from silence: {levels:?}");
        assert!(levels.windows(2).all(|w| w[1] - w[0] <= 0.051), "in small steps: {levels:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The channels' extras through the real worker and a pretend graph:
    /// sound goes through the helper only while it's there and wanted.
    #[test]
    fn extras_take_the_sound_only_while_their_helper_works() {
        use crate::pw_config::{channel_node, mix_node};
        let dir = std::env::temp_dir().join(format!("lantern-extras-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let mut m = sg::Mixer::default();
        crate::pw_config::write_at(&conf, &m.layout(None, None)).unwrap();
        let mut p = sg::Pretend::new(Some(conf));
        p.restart().unwrap();
        let (jobs, reports) = run_worker(Box::new(p));
        let send = |m: &sg::Mixer| jobs.send(super::Job::Sync { gentle: Default::default(), ways: vec![], mixer: Box::new(m.clone()), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: sg::RateChoice::Auto }).unwrap();
        let from = |g: &sg::Graph, route: &str| g.nodes.iter().filter(|n| n.sends_to.iter().any(|t| t == route)).map(|n| n.name.clone()).collect::<Vec<_>>();
        let wait = |ok: &dyn Fn(&sg::Graph) -> bool| wait_for(&reports, |r| r.graph.as_ref().is_some_and(ok));
        send(&m);
        assert!(wait(&|g| g.through.is_empty() && from(g, "lantern_audio.route.chat.you.in") == [channel_node(1)]));
        m.fx.ch[2].eq[0] = 5.0;
        m.fx.limit = true;
        send(&m);
        assert!(wait(&|g| {
            from(g, "lantern_audio.route.chat.you.in") == [crate::fx::sink("chat")]
                && from(g, "lantern_audio.route.chat.stream.in") == [crate::fx::sink("chat")]
                && from(g, "lantern_audio.route.music.you.in") == [channel_node(2)]
                && g.by_name("lantern_audio.route.chat.stream.out").unwrap().sends_to == [crate::fx::sink("stream")]
                && g.by_name("lantern_audio.route.mic.stream.out").unwrap().sends_to == [crate::fx::sink("stream")]
                && g.by_name("lantern_audio.route.chat.you.out").unwrap().sends_to == [mix_node(0)]
        }));
        // Off again: straight, and the helper's streams go.
        m.fx = Default::default();
        send(&m);
        assert!(wait(&|g| {
            from(g, "lantern_audio.route.chat.you.in") == [channel_node(1)]
                && g.by_name("lantern_audio.route.mic.stream.out").unwrap().sends_to == [mix_node(1)]
                && !g.nodes.iter().any(|n| n.name.contains(".fxrun."))
        }));
        // A way that's kept stays through on and off, and goes once it isn't.
        let keep = |m: &sg::Mixer, ways: &[&str]| jobs.send(super::Job::Sync { gentle: Default::default(), ways: ways.iter().map(|w| w.to_string()).collect(), mixer: Box::new(m.clone()), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: sg::RateChoice::Auto }).unwrap();
        let through = |g: &sg::Graph| from(g, "lantern_audio.route.chat.you.in") == [crate::fx::sink("chat")];
        keep(&m, &["chat"]);
        assert!(wait(&through));
        for gain in [5.0, 0.0] {
            m.fx.ch[2].eq[0] = gain;
            keep(&m, &["chat"]);
            for _ in 0..3 {
                jobs.send(super::Job::Look).unwrap();
                let r = reports.recv_timeout(std::time::Duration::from_secs(8)).unwrap();
                assert!(r.graph.as_ref().is_some_and(through), "never moved off it");
            }
        }
        keep(&m, &[]);
        assert!(wait(&|g| from(g, "lantern_audio.route.chat.you.in") == [channel_node(1)]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A helper from before, that goes when it's told to in `old`.
    struct OldHelper(Pretend, std::sync::Arc<std::sync::atomic::AtomicBool>, bool);
    impl Tools for OldHelper {
        fn extras(&mut self, o: &crate::fx::Orders) -> Result<(), String> {
            assert!(!self.1.load(std::sync::atomic::Ordering::SeqCst), "a second helper beside the first");
            self.2 = !o.lanes.is_empty();
            self.0.extras(o)
        }
        fn extras_ours(&mut self) -> bool {
            self.2
        }
        fn dump(&mut self) -> Result<String, String> {
            if !self.2 && !self.1.load(std::sync::atomic::Ordering::SeqCst) {
                let _ = self.0.extras(&Default::default());
            }
            self.0.dump()
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            self.0.apply(c)
        }
        fn restart(&mut self) -> Result<(), String> {
            self.0.restart()
        }
    }

    #[test]
    fn a_helper_from_before_finishes_before_a_new_one_starts() {
        let dir = std::env::temp_dir().join(format!("lantern-oldhelper-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let mut m = sg::Mixer::default();
        crate::pw_config::write_at(&conf, &m.layout(None, None)).unwrap();
        let mut p = Pretend::new(Some(conf));
        p.restart().unwrap();
        // The helper from before has Chat's sound.
        m.fx.ch[2].eq[0] = -5.0;
        let mut r = crate::fx::Runner::default();
        for _ in 0..3 {
            let mut g = parse(&p.dump().unwrap());
            let look = r.look(&g, &m.fx, &[], false, std::time::Instant::now());
            p.extras(&look.orders).unwrap();
            g.through = look.through;
            for c in sg::plan(&g, &m, None, None) {
                p.apply(&c).unwrap();
            }
        }
        let old = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (jobs, reports) = run_worker(Box::new(OldHelper(p, old.clone(), false)));
        let through = |r: &super::Report| r.graph.as_ref().is_some_and(|g| crate::fx::taken(g) == ["chat"]);
        for _ in 0..4 {
            jobs.send(super::Job::Sync { gentle: Default::default(), ways: vec![], mixer: Box::new(m.clone()), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: sg::RateChoice::Auto }).unwrap();
            assert!(through(&reports.recv_timeout(std::time::Duration::from_secs(8)).unwrap()), "its sound stays where it is meanwhile");
        }
        old.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(wait_for(&reports, |r| !through(r)), "then it's gone");
        assert!(wait_for(&reports, |r| through(r) && r.graph.as_ref().is_some_and(crate::fx::helper_there)), "and the new one takes over");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A helper that dies when `dies` says so, on a PipeWire that then has
    /// its bad moments: a list that doesn't read, and a change that's slow.
    struct Dies {
        p: Pretend,
        dies: std::sync::Arc<std::sync::atomic::AtomicBool>,
        /// Links take a while from now on.
        slow: std::sync::Arc<std::sync::atomic::AtomicBool>,
        reads: u32,
        applied: u32,
        done: std::sync::Arc<std::sync::Mutex<Vec<crate::sound_graph::Change>>>,
    }
    impl Tools for Dies {
        fn extras(&mut self, o: &crate::fx::Orders) -> Result<(), String> {
            self.p.helper_fails = self.dies.load(std::sync::atomic::Ordering::SeqCst);
            self.p.extras(o)
        }
        fn extras_ok(&mut self) -> bool {
            !self.dies.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn dump(&mut self) -> Result<String, String> {
            self.p.slow_links = self.slow.load(std::sync::atomic::Ordering::SeqCst);
            if self.dies.load(std::sync::atomic::Ordering::SeqCst) {
                self.p.helper_fails = true;
                let _ = self.p.extras(&Default::default());
                self.reads += 1;
                if self.reads == 5 {
                    return Ok("[]".into());
                }
            }
            self.p.dump()
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            if self.dies.load(std::sync::atomic::Ordering::SeqCst) {
                self.applied += 1;
                match self.applied {
                    // Turning the first one down fails, so it mustn't move yet.
                    1 => return Err("wpctl wouldn't".into()),
                    60 => std::thread::sleep(std::time::Duration::from_millis(1300)),
                    90 => return Err("wpctl took too long".into()),
                    _ => {}
                }
            }
            self.done.lock().unwrap().push(c.clone());
            self.p.apply(c)
        }
        fn restart(&mut self) -> Result<(), String> {
            self.p.restart()
        }
    }

    #[test]
    fn after_a_crash_the_sound_climbs_all_the_way_in_steps_whatever_goes_wrong() {
        use crate::sound_graph::Change;
        let dir = std::env::temp_dir().join(format!("lantern-dies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let mut m = sg::Mixer::default();
        crate::pw_config::write_at(&conf, &m.layout(None, None)).unwrap();
        let mut p = Pretend::new(Some(conf));
        p.restart().unwrap();
        let g = parse(&p.dump().unwrap());
        let routes = ["chat.you", "chat.stream", "music.stream"].map(|r| g.by_name(&format!("lantern_audio.route.{r}.out")).unwrap().id);
        let voice = g.by_name("lantern_audio.route.mic.stream.out").unwrap().id;
        let (dies, done) = (std::sync::Arc::<std::sync::atomic::AtomicBool>::default(), std::sync::Arc::<std::sync::Mutex<Vec<Change>>>::default());
        let slow = std::sync::Arc::<std::sync::atomic::AtomicBool>::default();
        let (jobs, reports) = run_worker(Box::new(Dies { p, slow: slow.clone(), dies: dies.clone(), reads: 0, applied: 0, done: done.clone() }));
        (m.fx.ch[2].duck, m.fx.limit) = (true, true);
        jobs.send(super::Job::Sync { gentle: Default::default(), ways: vec![], mixer: Box::new(m.clone()), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: sg::RateChoice::Auto }).unwrap();
        assert!(wait_for(&reports, |r| r.graph.as_ref().is_some_and(|g| crate::fx::taken(g) == ["chat", "stream"])));
        // Let it settle, then the helper dies.
        std::thread::sleep(std::time::Duration::from_millis(1500));
        done.lock().unwrap().clear();
        dies.store(true, std::sync::atomic::Ordering::SeqCst);
        let there = |g: &sg::Graph| routes.iter().zip([0.55, 0.55, 0.66]).all(|(id, l)| g.nodes.iter().any(|n| n.id == *id && n.level.is_some_and(|x| (x - l).abs() < 0.01)));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !wait_for(&reports, |r| r.graph.as_ref().is_some_and(|g| crate::fx::taken(g).is_empty() && there(g) && done.lock().unwrap().len() > 30)) {
            assert!(std::time::Instant::now() < end, "it never got back to its level");
        }
        let log = done;
        let done = log.lock().unwrap();
        assert!(done.len() > 100, "everything that was to go wrong did: {}", done.len());
        for id in routes {
            let levels: Vec<f32> = done.iter().filter_map(|c| if let Change::Level { id: i, level } = c { (*i == id).then_some(*level) } else { None }).collect();
            assert!(levels[0] < 0.06 && levels.len() > 9, "from silence: {levels:?}");
            assert!(levels.windows(2).all(|w| w[1] <= w[0] + 0.055), "in steps: {levels:?}");
            let ends = sg::both_ends(&g, id);
            let (down, moved) = (done.iter().position(|c| matches!(c, Change::Level { id: i, .. } if *i == id)), done.iter().position(|c| matches!(c, Change::Target { id: i, .. } if ends.contains(i))));
            assert!(down.unwrap() < moved.unwrap(), "quiet before it moves");
        }
        assert!(!done.iter().any(|c| matches!(c, Change::Level { id, .. } if *id == voice)), "the mic's level isn't touched");
        drop(done);
        // Its lanes come back, and it dies again for a moment only, while
        // links take their time: the levels go down once and up once.
        dies.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(wait_for(&reports, |r| r.graph.as_ref().is_some_and(|g| crate::fx::taken(g) == ["chat", "stream"])));
        std::thread::sleep(std::time::Duration::from_millis(1500));
        log.lock().unwrap().clear();
        slow.store(true, std::sync::atomic::Ordering::SeqCst);
        dies.store(true, std::sync::atomic::Ordering::SeqCst);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while log.lock().unwrap().len() < 5 && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        dies.store(false, std::sync::atomic::Ordering::SeqCst);
        let _ = reports.try_iter().count();
        assert!(wait_for(&reports, |r| r.graph.as_ref().is_some_and(|g| crate::fx::taken(g) == ["chat", "stream"] && there(g))), "back on its lanes, at its levels");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let done = log.lock().unwrap();
        for id in routes {
            let levels: Vec<f32> = done.iter().filter_map(|c| if let Change::Level { id: i, level } = c { (*i == id).then_some(*level) } else { None }).collect();
            assert!(levels[0] < 0.06 && levels.windows(2).all(|w| w[1] >= w[0] - 0.001 && w[1] <= w[0] + 0.055), "down once, then up: {levels:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_output_that_never_links_holds_nothing_else_back() {
        use crate::sound_graph::Change;
        let dir = std::env::temp_dir().join(format!("lantern-nolink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let mut m = sg::Mixer::default();
        crate::pw_config::write_at(&conf, &m.layout(None, None)).unwrap();
        let mut p = Pretend::new(Some(conf));
        p.restart().unwrap();
        let g = parse(&p.dump().unwrap());
        for c in sg::plan(&g, &m, g.my_mic().map(|n| n.name.clone()).as_deref(), sg::listening_device(&g, None).as_deref()) {
            p.apply(&c).unwrap();
        }
        let out = g.by_name("lantern_audio.listen.out").unwrap().id;
        let music = g.by_name("lantern_audio.route.music.you.out").unwrap().id;
        p.never_links = Some(out);
        p.graph.nodes.iter_mut().find(|n| n.id == out).unwrap().sends_to.clear();
        let done = std::sync::Arc::<std::sync::Mutex<Vec<Change>>>::default();
        let (jobs, reports) = run_worker(Box::new(Dies { p, dies: Default::default(), slow: std::sync::Arc::new(true.into()), reads: 0, applied: 0, done: done.clone() }));
        let send = |m: &sg::Mixer| jobs.send(super::Job::Sync { gentle: Default::default(), ways: vec!["chat".into(), "stream".into()], mixer: Box::new(m.clone()), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: sg::RateChoice::Auto }).unwrap();
        send(&m);
        assert!(wait_for(&reports, |r| r.graph.as_ref().is_some_and(|g| crate::fx::taken(g) == ["chat", "stream"])), "its ways are put in place all the same");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let levels: Vec<Change> = std::mem::take(&mut *done.lock().unwrap()).into_iter().filter(|c| matches!(c, Change::Level { .. })).collect();
        assert!(matches!(levels[..], [Change::Level { id, level }] if id == out && level < 0.06), "only the output itself waits, told once: {levels:?}");
        // A fader raised by hand gets there in its small steps, not slower.
        m.you[3] = 1.0;
        send(&m);
        let t = std::time::Instant::now();
        assert!(wait_for(&reports, |r| r.graph.as_ref().is_some_and(|g| g.nodes.iter().any(|n| n.id == music && n.level.is_some_and(|l| l > 0.99)))));
        assert!(t.elapsed() < std::time::Duration::from_secs(6), "took {:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opening_with_a_kept_way_never_touches_a_level() {
        use crate::sound_graph::Change;
        let dir = std::env::temp_dir().join(format!("lantern-opening-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let m = sg::Mixer::default();
        crate::pw_config::write_at(&conf, &m.layout(None, None)).unwrap();
        let mut p = Pretend::new(Some(conf));
        p.restart().unwrap();
        let g = parse(&p.dump().unwrap());
        for c in sg::plan(&g, &m, g.my_mic().map(|n| n.name.clone()).as_deref(), sg::listening_device(&g, None).as_deref()) {
            p.apply(&c).unwrap();
        }
        let done = std::sync::Arc::<std::sync::Mutex<Vec<Change>>>::default();
        let (jobs, reports) = run_worker(Box::new(Dies { p, dies: Default::default(), slow: std::sync::Arc::new(true.into()), reads: 0, applied: 0, done: done.clone() }));
        jobs.send(super::Job::Sync { gentle: Default::default(), ways: vec!["chat".into(), "stream".into()], mixer: Box::new(m), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: sg::RateChoice::Auto }).unwrap();
        assert!(wait_for(&reports, |r| r.graph.as_ref().is_some_and(|g| crate::fx::taken(g) == ["chat", "stream"])), "its ways are put in place");
        std::thread::sleep(std::time::Duration::from_millis(800));
        let done = done.lock().unwrap();
        assert!(!done.iter().any(|c| matches!(c, Change::Level { .. } | Change::Mute { .. })), "{done:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sound_left_on_a_dead_lane_comes_back_in_steps_on_opening() {
        use crate::sound_graph::Change;
        let dir = std::env::temp_dir().join(format!("lantern-stranded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let m = sg::Mixer::default();
        crate::pw_config::write_at(&conf, &m.layout(None, None)).unwrap();
        let mut p = Pretend::new(Some(conf));
        p.restart().unwrap();
        // Everything at its level, Chat's sound at a lane nobody works on.
        let mut g = parse(&p.dump().unwrap());
        g.through = vec!["chat".into()];
        for c in sg::plan(&g, &m, None, None) {
            p.apply(&c).unwrap();
        }
        let id = g.by_name("lantern_audio.route.chat.you.out").unwrap().id;
        let music = g.by_name("lantern_audio.route.music.you.out").unwrap().id;
        assert_eq!(crate::fx::stranded(&parse(&p.dump().unwrap())), ["chat"]);
        let done = std::sync::Arc::<std::sync::Mutex<Vec<Change>>>::default();
        let (jobs, reports) = run_worker(Box::new(Dies { p, dies: Default::default(), slow: std::sync::Arc::new(true.into()), reads: 0, applied: 0, done: done.clone() }));
        jobs.send(sync(false)).unwrap();
        assert!(wait_for(&reports, |r| r.graph.as_ref().is_some_and(|g| crate::fx::taken(g).is_empty() && g.nodes.iter().any(|n| n.id == id && n.level.is_some_and(|l| (l - 0.55).abs() < 0.01)))));
        let done = done.lock().unwrap();
        let levels = |id: u32| done.iter().filter_map(|c| if let Change::Level { id: i, level } = c { (*i == id).then_some(*level) } else { None }).collect::<Vec<_>>();
        assert!(levels(id)[0] < 0.06 && levels(id).windows(2).all(|w| w[1] <= w[0] + 0.055) && levels(music).is_empty(), "{:?}", levels(id));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The extras' helper never starts.
    struct NoHelper(Pretend);
    impl Tools for NoHelper {
        fn extras(&mut self, o: &crate::fx::Orders) -> Result<(), String> {
            if o.lanes.is_empty() { Ok(()) } else { Err("the sound extras' helper keeps stopping".into()) }
        }
        fn dump(&mut self) -> Result<String, String> {
            self.0.dump()
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            self.0.apply(c)
        }
        fn restart(&mut self) -> Result<(), String> {
            self.0.restart()
        }
    }

    #[test]
    fn a_helper_that_fails_is_told_once_and_only_when_an_extra_is_on() {
        let dir = std::env::temp_dir().join(format!("lantern-nohelper-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("50-lantern-audio.conf");
        let mut m = sg::Mixer::default();
        crate::pw_config::write_at(&conf, &m.layout(None, None)).unwrap();
        let mut p = Pretend::new(Some(conf));
        p.restart().unwrap();
        let (jobs, reports) = run_worker(Box::new(NoHelper(p)));
        let told = |m: &sg::Mixer| {
            jobs.send(super::Job::Sync { gentle: Default::default(), ways: vec!["stream".into()], mixer: Box::new(m.clone()), listen: Default::default(), apps: Default::default(), mic_muted: false, mic_from: None, mic_lock: None, fade: false, port: (None, None, vec![]), rate: sg::RateChoice::Auto }).unwrap();
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            jobs.send(super::Job::Done(tx)).unwrap();
            rx.recv_timeout(std::time::Duration::from_secs(8)).unwrap();
            reports.try_iter().filter(|r| r.problem.as_deref() == Some(super::EXTRAS_FAILED)).count()
        };
        assert_eq!((told(&m), told(&m)), (0, 0), "nothing the person turned on is missing");
        m.fx.limit = true;
        assert_eq!((told(&m), told(&m)), (1, 0), "said at once, and once");
        m.fx.limit = false;
        assert_eq!(told(&m), 0);
        m.fx.limit = true;
        assert_eq!(told(&m), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A PipeWire read from a script: Lantern's devices loaded and one app
    /// (serial 40) playing on the speakers. `cookie` is PipeWire's cookie.
    struct Scripted {
        cookie: std::sync::Arc<std::sync::Mutex<u64>>,
        moves: std::sync::Arc<std::sync::Mutex<Vec<u32>>>,
        /// This many app moves time out before one goes through.
        stall: u32,
    }
    impl Tools for Scripted {
        fn extras(&mut self, _: &crate::fx::Orders) -> Result<(), String> {
            Ok(())
        }
        fn dump(&mut self) -> Result<String, String> {
            let c = *self.cookie.lock().unwrap();
            let you = crate::pw_config::mix_node(0);
            let music = crate::pw_config::channel_node(2);
            Ok(format!(
                r#"[{{"id":0,"type":"PipeWire:Interface:Core","info":{{"cookie":{c}}}}},
                    {{"id":31,"type":"PipeWire:Interface:Node","info":{{"props":{{"node.name":"{you}","media.class":"Audio/Sink","object.serial":31}}}}}},
                    {{"id":32,"type":"PipeWire:Interface:Node","info":{{"props":{{"node.name":"{music}","media.class":"Audio/Sink","object.serial":32}}}}}},
                    {{"id":33,"type":"PipeWire:Interface:Node","info":{{"props":{{"node.name":"alsa_output.pci-0000_00_1f.3.analog-stereo","media.class":"Audio/Sink","object.serial":33}}}}}},
                    {{"id":40,"type":"PipeWire:Interface:Node","info":{{"props":{{"node.name":"pretend.music","application.name":"Music player","media.class":"Stream/Output/Audio","object.serial":40}}}}}},
                    {{"id":90,"type":"PipeWire:Interface:Link","info":{{"output-node-id":40,"input-node-id":33}}}}]"#
            ))
        }
        fn apply(&mut self, c: &crate::sound_graph::Change) -> Result<(), String> {
            if let crate::sound_graph::Change::Target { id, .. } = c {
                self.moves.lock().unwrap().push(*id);
                if self.stall > 0 {
                    self.stall -= 1;
                    return Err("pw-metadata took too long".into());
                }
            }
            Ok(())
        }
        fn restart(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    /// After PipeWire restarts from outside, serials start again: a new app
    /// with the serial of one handled before still goes to its channel.
    #[test]
    fn apps_are_looked_at_again_after_pipewire_restarts_from_outside() {
        let cookie = std::sync::Arc::new(std::sync::Mutex::new(1u64));
        let moves = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (jobs, reports) = run_worker(Box::new(Scripted { cookie: cookie.clone(), moves: moves.clone(), stall: 0 }));
        let job = || super::Job::Sync { gentle: Default::default(), ways: vec![], mixer: Box::default(), listen: Default::default(), apps: [("Music player".to_string(), 2usize)].into(), mic_muted: false, port: (None, None, vec![]), rate: sg::RateChoice::Auto, mic_from: None, mic_lock: None, fade: false };
        let next = || reports.recv_timeout(std::time::Duration::from_secs(8)).expect("a report");
        jobs.send(job()).unwrap();
        next();
        assert_eq!(*moves.lock().unwrap(), [40], "the app goes to its channel");
        // Read again with the same PipeWire: it was handled (moved back
        // elsewhere by hand, as far as Lantern knows), so it's left alone.
        jobs.send(job()).unwrap();
        next();
        assert_eq!(*moves.lock().unwrap(), [40]);
        // PipeWire restarted from outside: serial 40 is a new app now.
        *cookie.lock().unwrap() = 2;
        jobs.send(job()).unwrap();
        for _ in 0..3 {
            next();
            if moves.lock().unwrap().len() == 2 {
                break;
            }
        }
        assert_eq!(*moves.lock().unwrap(), [40, 40], "the new app with an old serial still goes to its channel");
    }

    /// PipeWire too slow once: the app's move is tried again and made. An
    /// app whose move always times out is tried three times, then let be.
    #[test]
    fn an_app_move_that_timed_out_is_tried_again_a_few_times() {
        for (stall, tries) in [(1u32, 2usize), (100, 3)] {
            let cookie = std::sync::Arc::new(std::sync::Mutex::new(1u64));
            let moves = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let (jobs, reports) = run_worker(Box::new(Scripted { cookie, moves: moves.clone(), stall }));
            let job = || super::Job::Sync { gentle: Default::default(), ways: vec![], mixer: Box::default(), listen: Default::default(), apps: [("Music player".to_string(), 2usize)].into(), mic_muted: false, port: (None, None, vec![]), rate: sg::RateChoice::Auto, mic_from: None, mic_lock: None, fade: false };
            for _ in 0..6 {
                jobs.send(job()).unwrap();
                reports.recv_timeout(std::time::Duration::from_secs(8)).expect("a report");
            }
            assert_eq!(moves.lock().unwrap().len(), tries, "{stall} timeouts");
        }
    }

    /// Devices turned off, Restart clicked (nothing to load), then turned on
    /// again within the settle time: that restart didn't load them, so the
    /// Restart button shows, not "Restarting..." with no button.
    #[test]
    fn turning_devices_on_after_a_restart_asks_for_another() {
        use super::{shown_state, still_restarting};
        // Moments after the restart the person asked for, devices not there yet.
        assert_eq!(shown_state(true, false, still_restarting(true, true)), "restarting");
        // Turned on (or off) since: the restart didn't load the change.
        assert_eq!(shown_state(true, false, still_restarting(true, false)), "restart");
        // Long after a restart, or one from outside.
        assert_eq!(shown_state(true, false, still_restarting(false, true)), "restart");
        assert_eq!(shown_state(false, true, still_restarting(true, false)), "restart");
        assert_eq!(shown_state(true, true, false), "on");
        assert_eq!(shown_state(false, false, true), "off");
    }

    #[test]
    fn the_system_channel_is_system() {
        assert_eq!(crate::pw_config::CHANNELS[super::SYSTEM], "system");
    }
}

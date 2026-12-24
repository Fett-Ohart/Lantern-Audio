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
        /// Lantern Audio updated its sound devices' files while they were
        /// loaded; the update is used after a restart.
        #[qproperty(bool, update_pending)]
        #[qproperty(bool, default_outputs)]
        /// Real outputs: [{name, label}].
        #[qproperty(QString, outputs_json)]
        /// The output Your mix plays on now (a node name, or empty).
        #[qproperty(QString, listen_on)]
        /// The picked listening device is unplugged: Your mix is silent
        /// until it's back or another one is picked.
        #[qproperty(bool, listen_gone)]
        /// The second listening device, to swap to (a node name, or empty).
        #[qproperty(QString, listen_second)]
        /// Apps playing sound: [{id, name, channel}], channel as the mixer
        /// counts them (2 = Chat to 8 = Extra 2; 0 = not one of ours).
        #[qproperty(QString, apps_json)]
        /// The saved mixer, for the pages to start from.
        #[qproperty(QString, mixer_json)]
        /// The Studio's second port: {found, outMix, inChannel, echo}.
        /// found: the Studio's second-port devices are in PipeWire. outMix:
        /// the mix going out (0 = Your mix .. 4), -1 for none. inChannel:
        /// where its sound plays, as the mixer counts channels (2 = Chat to
        /// 8 = Extra 2), -1 for none. echo: that channel is ticked for the
        /// mix going out, so the second computer hears itself.
        #[qproperty(QString, port_json)]
        #[qproperty(i32, revision)]
        type SoundHub = super::SoundHubRust;

        /// The mixer changed (names, routing, faders, mutes), as JSON.
        #[qinvokable]
        fn update_mixer(self: Pin<&mut SoundHub>, json: &QString);

        /// Turn sound devices on or off. Returns false (with `problem`) if
        /// the file couldn't be written or removed.
        #[qinvokable]
        fn set_enabled_by_user(self: Pin<&mut SoundHub>, on: bool) -> bool;

        /// Restart the computer's sound so a changed device file is used.
        #[qinvokable]
        fn restart_sound(self: Pin<&mut SoundHub>);

        /// Play Your mix on this output (a node name from `outputs_json`).
        #[qinvokable]
        fn pick_listening(self: Pin<&mut SoundHub>, name: &QString);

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

        /// Send an app's sound into a channel, as the mixer counts them
        /// (2 = Chat to 8 = Extra 2; the Mic channel takes no apps), and
        /// remember it for that app.
        #[qinvokable]
        fn move_app(self: Pin<&mut SoundHub>, id: i32, channel: i32) -> bool;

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

        /// The device file as it is on disk (for the self-test).
        #[qinvokable]
        fn saved_config(self: &SoundHub) -> QString;

        /// The computer's default output as PipeWire last reported it (for
        /// the self-test).
        #[qinvokable]
        fn default_output(self: &SoundHub) -> QString;
    }

    impl cxx_qt::Threading for SoundHub {}
}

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

/// What the background thread is asked to do.
enum Job {
    /// Bring the running graph in line with this.
    Sync { mixer: Box<Mixer>, listen: Listen, apps: std::collections::BTreeMap<String, usize>, mic_muted: bool, port: Port, rate: sg::RateChoice },
    Change(Change),
    Restart,
}

/// The Studio's second-port choices: the mix going out (a place in
/// `pw_config::MIXES`) and the channel its sound plays into (the device
/// file's numbering).
type Port = (Option<usize>, Option<usize>);

/// What the background thread tells the window.
struct Report {
    graph: Option<Graph>,
    problem: Option<String>,
    /// The computer's sound was just restarted (and that worked).
    restarted: bool,
    /// The restart was moments ago: PipeWire may still be starting, so a
    /// failed read or missing devices mean "still restarting".
    settling: bool,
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

/// How long after a restart PipeWire is given to come back.
const SETTLE: Duration = Duration::from_secs(15);

/// How many meters: Main Out, Mic, the seven other channels, Stream mix.
const METERS: usize = 10;

/// What each meter listens to, in the order `levels` gives them. Only
/// nodes that are there now; the rest get no listener.
fn meter_targets(g: &Graph) -> Vec<Target> {
    let sink = |name: String| Target { sink: true, node: if g.by_name(&name).is_some() { name } else { String::new() } };
    let mut out = Vec::with_capacity(METERS);
    out.push(sink(pw_config::mix_node(0)));
    out.push(Target { node: g.beacn_mic().map(|n| n.name.clone()).unwrap_or_default(), sink: false });
    for i in 1..pw_config::CHANNELS.len() {
        out.push(sink(pw_config::channel_node(i)));
    }
    // The Stream mix as apps record it: after Main Out's Stream fader and
    // mute, so a muted Stream mix shows no level.
    let stream = pw_config::mix_mic_node(1);
    out.push(Target { sink: false, node: if g.by_name(&stream).is_some() { stream } else { String::new() } });
    out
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

const NOT_FOUND: &str = "Lantern Audio couldn't find PipeWire, the sound system it works with. Most Linux desktops have it; if yours doesn't, sound devices can't be used.";
const RESTART_FAILED: &str = "Your computer's sound couldn't be restarted from here. Log out and back in, and the change takes effect.";
const NOT_WRITTEN: &str = "Lantern Audio couldn't save its sound-device file in your home folder.";

pub struct SoundHubRust {
    state: QString,
    problem: QString,
    enabled: bool,
    rename_pending: bool,
    update_pending: bool,
    default_outputs: bool,
    outputs_json: QString,
    listen_on: QString,
    listen_gone: bool,
    listen_second: QString,
    apps_json: QString,
    mixer_json: QString,
    port_json: QString,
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
    /// A window shows meters, and the screen of a Mix does.
    window_metering: bool,
    mix_metering: bool,
    /// PipeWire restarted or went away since the meters were made: their
    /// listeners belong to the old one, so they're made again.
    remeter: bool,
    /// The person asked for a restart, and hasn't turned the sound devices
    /// on or off since. Turned on or off after it, the devices need another
    /// restart: missing devices then mean "restart", not "restarting".
    restart_asked: bool,
}

impl Default for SoundHubRust {
    fn default() -> Self {
        let sound_path = sg::sound_path();
        let saved = sound_path.as_deref().map(sg::load).unwrap_or_default();
        let config = pw_config::config_path();
        Self {
            state: QString::from("starting"),
            problem: QString::default(),
            enabled: config.as_ref().is_some_and(|c| c.exists()),
            rename_pending: false,
            update_pending: false,
            default_outputs: saved.default_outputs,
            outputs_json: QString::from("[]"),
            listen_on: QString::default(),
            listen_gone: false,
            listen_second: QString::from(saved.listen_second.as_deref().unwrap_or("")),
            apps_json: QString::from("[]"),
            mixer_json: QString::from(&saved.mixer.to_json().to_string()),
            port_json: QString::from(&port_json(&Graph::default(), &saved)),
            revision: 0,
            saved,
            sound_path,
            config,
            graph: Graph::default(),
            read: false,
            jobs: None,
            meters: None,
            metering: false,
            window_metering: false,
            mix_metering: false,
            remeter: false,
            restart_asked: false,
        }
    }
}

fn selftest() -> bool {
    std::env::var("LANTERN_SELFTEST").is_ok_and(|v| v == "1")
}

/// How much Main Out comes up at each look while it climbs back, and how
/// often it looks then: from silence to full in about three seconds.
const YOU_STEP: f32 = 0.05;
const YOU_EVERY: Duration = Duration::from_millis(150);
/// A climb that hasn't got there by then (Your mix held elsewhere, say by a
/// link made by hand) goes on, only looked at at the usual pace.
const YOU_QUICKLY: Duration = Duration::from_secs(20);

/// The background thread: runs the tools, and every two seconds reads the
/// graph and puts right anything that drifted (a new app, a device that
/// came or went).
fn worker(mut tools: Box<dyn Tools>, jobs: mpsc::Receiver<Job>, report: impl Fn(Report) + Send + 'static) {
    let mut want: Option<(Mixer, Listen, std::collections::BTreeMap<String, usize>, Port)> = None;
    // Jobs taken off the queue but not done yet.
    let mut waiting: std::collections::VecDeque<Job> = std::collections::VecDeque::new();
    // The sample rate picked, and the one Lantern Audio last held PipeWire
    // at (so only our own is ever cleared).
    let mut rate = sg::RateChoice::Auto;
    let mut rate_ours: Option<u32> = None;
    let mut moved = Vec::new();
    // How often each app's move timed out (by serial).
    let mut timed_out: std::collections::HashMap<u64, u8> = std::collections::HashMap::new();
    // Look often while Lantern Audio's devices are loaded (apps come and
    // go), and only now and then while they aren't.
    let mut every = Duration::from_secs(2);
    // Main Out coming up gently: the device Your mix last played on (its
    // name and node), whether it ever played anywhere, and the level it has
    // climbed to so far.
    let mut heard_on: Option<(String, u32)> = None;
    let mut heard_before = false;
    let mut rising: Option<Instant> = None;
    let mut stepped = Instant::now();
    // Kept until a report carries them (a read that came back garbled
    // isn't reported).
    let mut problem = None;
    let mut restarted = false;
    let mut restarted_at: Option<Instant> = None;
    // "Mute the mic", and whether it was just turned off (unmute once).
    let mut mic_muted = false;
    let mut unmute = false;
    // The cookie of the PipeWire last read: a new one means PipeWire
    // restarted (maybe not from here), so apps' serials start again.
    let mut cookie: Option<u64> = None;
    loop {
        if waiting.is_empty() {
            match jobs.recv_timeout(every) {
                Ok(j) => waiting.push_back(j),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        // While a knob turns, changes come faster than PipeWire takes them.
        // Only the newest counts, so a mute never waits behind old levels.
        while let Ok(j) = jobs.try_recv() {
            if matches!((waiting.back(), &j), (Some(Job::Sync { .. }), Job::Sync { .. })) {
                waiting.pop_back();
            }
            waiting.push_back(j);
        }
        let job = waiting.pop_front();
        match job {
            Some(Job::Sync { mixer, listen, apps, mic_muted: m, port, rate: r }) => {
                rate = r;
                unmute |= mic_muted && !m;
                mic_muted = m;
                want = Some((*mixer, listen, apps, port));
            }
            Some(Job::Change(c)) => {
                if let Err(e) = tools.apply(&c) {
                    log::warn!("sound change ({}): {e}", c.kind());
                }
            }
            Some(Job::Restart) => {
                match tools.restart() {
                    Ok(()) => {
                        restarted = true;
                        restarted_at = Some(Instant::now());
                    }
                    Err(e) => {
                        log::warn!("restarting PipeWire: {e}");
                        problem = Some(RESTART_FAILED.to_string());
                    }
                }
                std::thread::sleep(Duration::from_millis(if selftest() { 50 } else { 1500 }));
                moved.clear();
                timed_out.clear();
            }
            None => {}
        }
        let settling = restarted_at.is_some_and(|t| t.elapsed() < SETTLE);
        let mut graph = match tools.dump() {
            Ok(text) => sg::parse(&text),
            Err(e) => {
                log::debug!("reading PipeWire: {e}");
                if settling {
                    // Still coming back from the restart: look again soon.
                    every = Duration::from_secs(1);
                } else {
                    // (Not faster than once a second while it can't be read.)
                    every = every.max(Duration::from_secs(1));
                }
                report(Report { graph: None, problem: problem.take(), restarted: std::mem::take(&mut restarted), settling });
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
        // PipeWire restarted since the last read, even from outside (say
        // `systemctl --user restart pipewire`): its serials start again, so
        // a new app could have the serial of one handled before and be
        // skipped. Every app is looked at again.
        if graph.cookie.is_some() {
            if cookie.is_some() && cookie != graph.cookie {
                log::debug!("PipeWire restarted; looking at every app again");
                moved.clear();
                timed_out.clear();
                rate_ours = None; // it went with the old one
            }
            cookie = graph.cookie;
        }
        // A muted mic is looked at often too, so one plugged in again is
        // muted again at once.
        every = Duration::from_secs(if settling && !graph.has_lantern() {
            1
        } else if graph.has_lantern() || mic_muted || sg::wanted_rate(&graph, rate) != 0 {
            // (Also while the sound is held at a rate: a Studio's second
            // port plugged in again gets its 96 kHz back at once.)
            2
        } else {
            10
        });
        // The mic's mute holds whether or not Lantern's devices are on.
        let mut changes = sg::plan_mic_mute(&graph, mic_muted, std::mem::take(&mut unmute));
        // The sample rate holds whether or not Lantern's devices are on: a
        // Studio's second port needs 96 kHz either way.
        let rate_want = sg::wanted_rate(&graph, rate);
        // Someone else changed it since: it isn't Lantern's to clear.
        rate_ours = rate_ours.filter(|r| graph.forced_rate == Some(*r));
        if let Some(c) = sg::plan_rate(&graph, rate_want, rate_ours) {
            match tools.apply(&c) {
                Ok(()) => rate_ours = (rate_want != 0).then_some(rate_want),
                Err(e) => log::warn!("sound change ({}): {e}", c.kind()),
            }
        }
        // Main Out's way out, who's picked and where it was to go, when
        // planned: looked at again right before it moves (see below).
        let mut listen_check: Option<(u32, Option<String>, Option<String>)> = None;
        if let Some((mixer, listen, apps, port)) = &want
            && graph.has_lantern()
        {
            let mic = graph.beacn_mic().map(|n| n.name.clone());
            let picked = listen.on.clone();
            let device = sg::listening_device(&graph, picked.as_deref());
            let mut mixer = mixer.clone();
            mixer.you[0] = listen.level(device.as_deref(), mixer.you[0]);
            // While the picked device is gone, Main Out rests at silence, so
            // the sound system linking it again by itself when it's back
            // plays nothing until Lantern sets the level.
            if device.is_none() && picked.is_some() {
                mixer.you[0] = 0.0;
            }
            // Your mix back on a device after it went (unplugged, a sleep,
            // or moved to another one): Main Out comes up from silence in
            // small steps to its level, never straight to it.
            let now = device.as_ref().and_then(|d| graph.by_name(d).map(|n| (d.clone(), n.id)));
            // (The same device as a new node, which the sound system has
            // already linked again and plays at a level: it's back as it
            // was, and isn't taken down again.)
            let same = now.as_ref().zip(heard_on.as_ref()).is_some_and(|(a, b)| a.0 == b.0);
            let playing = graph
                .by_name(&format!("{}listen.out", pw_config::PREFIX))
                .is_some_and(|n| now.as_ref().is_some_and(|(d, _)| n.sends_to.contains(d)) && n.level.is_some_and(|l| l > 0.01));
            if now.is_some() && now != heard_on && heard_before && !(same && playing) {
                rising = Some(Instant::now());
                // The first step is silence itself.
                stepped = Instant::now();
                mixer.you[0] = 0.0;
            } else if rising.is_some() {
                // Each step goes from the level Main Out really has there
                // (none while the move is still on its way), so a step held
                // back or lost is never made up in one go.
                let to = mixer.you[0];
                let at = graph
                    .by_name(&format!("{}listen.out", pw_config::PREFIX))
                    .filter(|n| device.as_ref().is_some_and(|d| n.sends_to.contains(d)))
                    .and_then(|n| n.level)
                    .unwrap_or(0.0);
                if at >= to - 0.01 {
                    rising = None;
                } else {
                    let step = if stepped.elapsed() >= YOU_EVERY {
                        stepped = Instant::now();
                        (at + YOU_STEP).min(to)
                    } else {
                        at
                    };
                    mixer.you[0] = step;
                    // (One held up for long, say by a link made by hand,
                    // still never jumps; it's only looked at less often.)
                    if rising.is_some_and(|t| t.elapsed() < YOU_QUICKLY) {
                        every = every.min(YOU_EVERY);
                    }
                }
            }
            heard_on = now;
            heard_before = true;
            let listen = device;
            listen_check = graph.by_name(&format!("{}listen.out", pw_config::PREFIX)).map(|n| (n.id, picked, listen.clone()));
            let mut mix_changes = sg::plan(&graph, &mixer, mic.as_deref(), listen.as_deref());
            if sg::hold_raise(&graph, &mut mix_changes, listen.as_deref()) {
                // Moving takes PipeWire a moment; look again soon.
                every = Duration::from_millis(300);
            }
            changes.extend(mix_changes);
            let saved = SoundSaved { port_out_mix: port.0, port_in_channel: port.1, ..SoundSaved::default() };
            changes.extend(sg::plan_port(&graph, &saved.port_routes(&graph)));
            changes.extend(sg::plan_apps(&graph, apps, &mut moved));
        }
        let mut stalled = false;
        // Nodes a change failed for: the rest for them waits for the next
        // round, so a device never gets a level meant for another one. A
        // mute always goes through.
        let mut failed: Vec<u32> = vec![];
        // Main Out's move, and what goes with it, waits for the next round.
        let mut listen_waits = false;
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
            if let Some((lo, picked, chose)) = &listen_check
                && node == Some(*lo)
            {
                if !listen_waits
                    && matches!(c, sg::Change::Target { .. })
                    && let Ok(text) = tools.dump()
                {
                    let now = sg::parse(&text);
                    listen_waits = !now.nodes.is_empty() && sg::listening_device(&now, picked.as_deref()) != *chose;
                    if listen_waits {
                        log::debug!("the listening device changed while Your mix's move was planned; planning it again");
                        every = Duration::from_millis(300);
                    }
                }
                if listen_waits {
                    continue;
                }
            }
            if let Err(e) = tools.apply(c) {
                log::warn!("sound change ({}): {e}", c.kind());
                failed.extend(node);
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
                    every = Duration::from_secs(1);
                    stalled = true;
                    break;
                }
            }
        }
        // After a timeout, don't wait on PipeWire again to read it back.
        if !changes.is_empty()
            && !stalled
            && let Ok(text) = tools.dump()
        {
            let again = sg::parse(&text);
            if !again.nodes.is_empty() {
                graph = again;
            }
        }
        report(Report { graph: Some(graph), problem: problem.take(), restarted: std::mem::take(&mut restarted), settling });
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
            let tools: Box<dyn Tools> = if selftest() { Box::new(sg::Pretend::new(config)) } else { Box::new(sg::Real) };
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
            self.as_mut().rs().jobs = Some(tx);
        }
        if let Some(tx) = &self.rust().jobs {
            let _ = tx.send(job);
        }
    }

    fn sync_job(&self) -> Job {
        let s = &self.rust().saved;
        Job::Sync {
            mixer: Box::new(s.mixer.clone()),
            listen: s.listen(),
            apps: s.apps.clone(),
            mic_muted: s.mic_muted,
            port: (s.port_out_mix, s.port_in_channel),
            rate: s.rate,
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
    fn rewrite(mut self: Pin<&mut Self>) {
        if !*self.enabled() {
            return;
        }
        let Some(path) = self.rust().config.clone() else { return };
        let existed = path.exists();
        // Until PipeWire has been read the mic and the listening device
        // aren't known, and the file there names them: it waits for the
        // first read (take_report).
        if !self.rust().read && existed {
            return;
        }
        let g = &self.rust().graph;
        let mic = g.beacn_mic().map(|n| n.name.clone());
        let listen = sg::listening_device(g, self.rust().saved.listen_on.as_deref());
        let mut layout = self.rust().saved.mixer.layout(mic, listen);
        layout.port = self.rust().saved.port_routes(g);
        match pw_config::write_at(&path, &layout) {
            // New guard files (say, after an update of Lantern Audio) for
            // devices that are loaded now: the running sound uses the old
            // ones until it restarts.
            Ok(w) => {
                // An earlier save that failed has now worked.
                if self.problem().to_string() == NOT_WRITTEN {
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
                self.as_mut().set_problem(QString::from(NOT_WRITTEN));
            }
        }
    }

    fn take_report(mut self: Pin<&mut Self>, r: Report) {
        if r.restarted {
            // The restarted sound loaded the files as they are now.
            self.as_mut().set_update_pending(false);
            self.as_mut().rs().remeter = true;
        }
        if let Some(p) = r.problem {
            self.as_mut().set_problem(QString::from(&p));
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
            self.as_mut().set_problem(QString::from(NOT_FOUND));
            return;
        };
        if sg::pipewire_restarted(&self.rust().graph, &g) {
            // PipeWire restarted from outside (no failed read in between):
            // the meters' listeners were on the old one.
            self.as_mut().rs().remeter = true;
        }
        let mic_before = self.rust().graph.beacn_mic().map(|n| n.name.clone());
        let port_before = self.rust().saved.port_routes(&self.rust().graph);
        let first = !self.rust().read;
        let listen_before = sg::listening_device(&self.rust().graph, self.rust().saved.listen_on.as_deref());
        self.as_mut().rs().graph = g;
        self.as_mut().rs().read = true;
        let g = &self.rust().graph;
        let loaded = g.has_lantern();
        let enabled = *self.enabled();
        let state = shown_state(enabled, loaded, settling);
        // Names in the running graph that differ from the mixer's. The
        // device file's channel i is the mixer's channel i + 1 (the mixer
        // starts with Main Out).
        let names = &self.rust().saved.mixer.names;
        let renamed = loaded
            && enabled
            && (1..pw_config::CHANNELS.len()).any(|i| {
                g.by_name(&pw_config::channel_node(i)).is_some_and(|n| n.description != format!("{} (Lantern Audio)", names[i + 1]))
            });
        let outputs: Vec<_> = g.outputs().iter().map(|n| json!({ "name": n.name, "label": if n.description.is_empty() { &n.name } else { &n.description } })).collect();
        let listen = if loaded { g.by_name(&format!("{}listen.out", pw_config::PREFIX)).and_then(|n| n.sends_to.first().cloned()).filter(|t| !t.starts_with(pw_config::PREFIX)) } else { None };
        let apps: Vec<_> = g.apps().iter().map(|a| json!({ "id": a.id, "name": if a.app.is_empty() { &a.name } else { &a.app }, "channel": sg::app_channel(a).map_or(0, |c| c + 1) })).collect();
        let mic_after = g.beacn_mic().map(|n| n.name.clone());
        let port_after = self.rust().saved.port_routes(g);
        let port = port_json(g, &self.rust().saved);
        let listen_after = sg::listening_device(g, self.rust().saved.listen_on.as_deref());
        let listen_gone = loaded && self.rust().saved.listen_on.as_ref().is_some_and(|p| !g.outputs().iter().any(|n| n.name == *p));
        if !loaded || !enabled {
            // Nothing of the update is running, or it's going away anyway.
            self.as_mut().set_update_pending(false);
        } else if g.by_name(&format!("{}.out", pw_config::port_out_name())).is_none() && !*self.update_pending() {
            // Loaded from a file older than the Studio's second port: its
            // routes appear after a restart.
            log::info!("Lantern Audio's sound devices are from an older file; asking for a sound restart");
            self.as_mut().set_update_pending(true);
        }
        self.as_mut().set_state(QString::from(state));
        self.as_mut().set_rename_pending(renamed);
        self.as_mut().set_outputs_json(QString::from(&serde_json::Value::Array(outputs).to_string()));
        self.as_mut().set_listen_on(QString::from(listen.as_deref().unwrap_or("")));
        self.as_mut().set_listen_gone(listen_gone);
        self.as_mut().set_apps_json(QString::from(&serde_json::Value::Array(apps).to_string()));
        self.as_mut().set_port_json(QString::from(&port));
        if state != "missing" && self.problem().to_string() == NOT_FOUND {
            self.as_mut().set_problem(QString::default());
        }
        if std::mem::take(&mut self.as_mut().rs().remeter) && self.rust().metering && !selftest() {
            // The old listeners were on the PipeWire that went away.
            self.as_mut().rs().meters = None;
            self.as_mut().rs().meters = Meters::new();
        }
        self.as_mut().aim_meters();
        if loaded && self.as_mut().follow_listening() {
            // A listening device came or went, and each has its own level.
            self.save();
            let job = self.sync_job();
            self.as_mut().send(job);
        }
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
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text.to_string()) else { return };
        let m = Mixer::from_json(&v);
        if m == self.rust().saved.mixer && self.rust().jobs.is_some() {
            return;
        }
        self.as_mut().rs().saved.mixer = m;
        self.save();
        self.as_mut().rewrite();
        // A routing tick can make the second port hear itself.
        let port = port_json(&self.rust().graph, &self.rust().saved);
        self.as_mut().set_port_json(QString::from(&port));
        let job = self.sync_job();
        self.send(job);
    }

    pub fn set_enabled_by_user(mut self: Pin<&mut Self>, on: bool) -> bool {
        let Some(path) = self.rust().config.clone() else {
            self.as_mut().set_problem(QString::from(NOT_WRITTEN));
            return false;
        };
        if !on && *self.default_outputs() {
            self.as_mut().set_default_outputs_by_user(false);
        }
        self.as_mut().set_enabled(on);
        // A restart asked for before this doesn't load the change.
        self.as_mut().rs().restart_asked = false;
        let result = if on {
            self.as_mut().rewrite();
            Ok(path.exists())
        } else {
            pw_config::remove_at(&path).map(|_| true)
        };
        let ok = matches!(result, Ok(true));
        if !ok {
            self.as_mut().set_enabled(path.exists());
            self.as_mut().set_problem(QString::from(NOT_WRITTEN));
        } else {
            self.as_mut().set_problem(QString::default());
        }
        let job = self.sync_job();
        self.send(job);
        ok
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
        let before = sg::listening_device(&me.graph, me.saved.listen_on.as_deref());
        if me.saved.listen_second.as_ref() == Some(&name) {
            // The second one becomes the first, so the first becomes the
            // second: there's still one to swap to.
            me.saved.listen_second = before.filter(|b| *b != name);
        }
        me.saved.listen_on = Some(name);
        // (Only a device that's there can be picked.)
        self.as_mut().set_listen_gone(false);
        let me = self.as_mut().rs();
        let second = QString::from(me.saved.listen_second.as_deref().unwrap_or(""));
        self.as_mut().set_listen_second(second);
        self.as_mut().follow_listening();
        self.save();
        self.as_mut().rewrite();
        let job = self.sync_job();
        self.send(job);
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

    fn port_changed(mut self: Pin<&mut Self>) {
        self.save();
        self.as_mut().rewrite();
        let port = port_json(&self.rust().graph, &self.rust().saved);
        self.as_mut().set_port_json(QString::from(&port));
        let r = *self.revision();
        self.as_mut().set_revision(r.wrapping_add(1));
        let job = self.sync_job();
        self.send(job);
    }

    /// Give Main Out the level of the device Your mix now plays on, and tell
    /// the mixer. True when anything changed.
    fn follow_listening(mut self: Pin<&mut Self>) -> bool {
        let me = self.as_mut().rs();
        let Some(now) = sg::listening_device(&me.graph, me.saved.listen_on.as_deref()) else { return false };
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
        let now = sg::listening_device(&me.graph, me.saved.listen_on.as_deref());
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

    pub fn move_app(mut self: Pin<&mut Self>, id: i32, channel: i32) -> bool {
        // The mixer's channel 2 (Chat) is the device file's channel 1.
        let Some(ch) = usize::try_from(channel).ok().and_then(|c| c.checked_sub(1)) else { return false };
        if !(1..pw_config::CHANNELS.len()).contains(&ch) || !self.rust().graph.has_lantern() {
            return false;
        }
        let Some(app) = self.rust().graph.apps().into_iter().find(|a| a.id as i32 == id).cloned() else { return false };
        if !app.app.is_empty() {
            self.as_mut().rs().saved.apps.insert(app.app.clone(), ch);
            self.save();
        }
        self.as_mut().send(Job::Change(Change::Target { id: app.id, to: pw_config::channel_node(ch) }));
        let job = self.sync_job();
        self.send(job);
        true
    }

    pub fn forget_app(mut self: Pin<&mut Self>, id: i32) -> bool {
        if !self.rust().graph.has_lantern() {
            return false;
        }
        let Some(app) = self.rust().graph.apps().into_iter().find(|a| a.id as i32 == id).cloned() else { return false };
        if self.as_mut().rs().saved.apps.remove(&app.app).is_some() {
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
        self.as_mut().rs().saved.mic_muted = on;
        self.save();
        let job = self.sync_job();
        self.send(job);
    }

    pub fn set_default_outputs_by_user(mut self: Pin<&mut Self>, on: bool) {
        if on == self.rust().saved.default_outputs {
            self.as_mut().set_default_outputs(on);
            return;
        }
        let change = if on {
            // Remember what it was, unless it was already one of ours.
            let before = self.rust().graph.configured_default.clone().filter(|d| !d.starts_with(pw_config::PREFIX));
            self.as_mut().rs().saved.previous_default = before;
            Change::Default(Some(pw_config::channel_node(SYSTEM)))
        } else {
            Change::Default(self.rust().saved.previous_default.clone())
        };
        self.as_mut().rs().saved.default_outputs = on;
        self.save();
        self.as_mut().set_default_outputs(on);
        self.send(Job::Change(change));
    }

    /// Point the meters at the nodes there are now.
    fn aim_meters(mut self: Pin<&mut Self>) {
        let mut targets = meter_targets(&self.rust().graph);
        if !self.rust().window_metering {
            // Only a Mix's screen shows meters: leave the mic alone.
            // It doesn't show the Stream mix's own level either.
            targets[1] = Target::default();
            targets[METERS - 1] = Target::default();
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
        let peaks = self.as_mut().rs().meters.as_mut().map(Meters::read).unwrap_or_default();
        let v: Vec<f32> = (0..METERS).map(|i| meters::position(peaks.get(i).copied().unwrap_or(0.0))).collect();
        QString::from(&serde_json::to_string(&v).unwrap_or_default())
    }

    pub fn default_output(&self) -> QString {
        QString::from(self.rust().graph.configured_default.as_deref().unwrap_or(""))
    }

    pub fn beacn_output(&self, serial: &QString) -> QString {
        QString::from(self.rust().graph.output_of(&serial.to_string()).map_or("", |n| n.name.as_str()))
    }

    pub fn level_on_beacn(&self, serial: &QString) -> f64 {
        let me = self.rust();
        let Some(out) = me.graph.output_of(&serial.to_string()) else { return -1.0 };
        f64::from(me.saved.listen().level(Some(&out.name), me.saved.mixer.you[0]))
    }

    pub fn beacn_mic(&self, serial: &QString) -> QString {
        QString::from(self.rust().graph.mic_of(&serial.to_string()).map_or("", |n| n.name.as_str()))
    }

    pub fn saved_config(&self) -> QString {
        let text = self.rust().config.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        QString::from(&text)
    }
}

#[cfg(test)]
mod tests {
    use crate::sound_graph::{self as sg, Pretend, Tools, parse};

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

    /// Runs the sound thread on these tools; its reports come back here.
    fn run_worker(tools: Box<dyn Tools>) -> (std::sync::mpsc::Sender<super::Job>, std::sync::mpsc::Receiver<super::Report>) {
        let (jobs, rx) = std::sync::mpsc::channel();
        let (tx, reports) = std::sync::mpsc::channel();
        std::thread::spawn(move || super::worker(tools, rx, move |r| drop(tx.send(r))));
        (jobs, reports)
    }

    fn sync(mic_muted: bool) -> super::Job {
        super::Job::Sync { mixer: Box::default(), listen: Default::default(), apps: Default::default(), mic_muted, port: (None, None), rate: sg::RateChoice::Auto }
    }

    /// The first report whose graph passes `ok`, within a few seconds.
    fn wait_for(reports: &std::sync::mpsc::Receiver<super::Report>, ok: impl Fn(&super::Report) -> bool) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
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
        let mic = |r: &super::Report| r.graph.as_ref().and_then(|g| g.beacn_mic()).and_then(|n| n.muted);
        jobs.send(sync(true)).unwrap();
        assert!(wait_for(&reports, |r| mic(r) == Some(true)), "muted even with Lantern's devices off");
        jobs.send(sync(false)).unwrap();
        assert!(wait_for(&reports, |r| mic(r) == Some(false)), "unmuted when turned off");
    }

    #[test]
    fn the_sound_is_held_at_96_khz_for_the_studios_second_port_and_let_go_after() {
        let (jobs, reports) = run_worker(Box::new(Pretend::new(None)));
        let rate = |r: &super::Report| r.graph.as_ref().and_then(|g| g.forced_rate);
        jobs.send(sync(false)).unwrap();
        assert!(wait_for(&reports, |r| rate(r) == Some(96000)), "96 kHz while the second port is there, even with Lantern's devices off");
        let fixed = |r| super::Job::Sync { mixer: Box::default(), listen: Default::default(), apps: Default::default(), mic_muted: false, port: (None, None), rate: r };
        jobs.send(fixed(sg::RateChoice::Hz48)).unwrap();
        assert!(wait_for(&reports, |r| rate(r) == Some(48000)), "the person's own pick holds");
    }

    /// A PipeWire that can't be read for a while after it restarts.
    struct SlowRestart {
        p: Pretend,
        fails: u32,
    }
    impl Tools for SlowRestart {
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

    /// A PipeWire that takes a while over everything.
    struct Slow(Pretend, std::sync::Arc<std::sync::Mutex<Vec<crate::sound_graph::Change>>>);
    impl Tools for Slow {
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
        let done = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (jobs, reports) = run_worker(Box::new(Slow(p, done.clone())));
        let send = |m: &Mixer| jobs.send(super::Job::Sync { mixer: Box::new(m.clone()), listen: Default::default(), apps: Default::default(), mic_muted: false, port: (None, None), rate: crate::sound_graph::RateChoice::Auto }).unwrap();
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
        let steps = done.lock().unwrap().iter().filter(|c| matches!(c, Change::Level { .. })).count();
        // (The first round also sets every other route to the mixer's level.)
        assert!(steps < 60, "{steps} levels set for one knob");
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
        let job = || super::Job::Sync { mixer: Box::default(), listen: Default::default(), apps: [("Music player".to_string(), 2usize)].into(), mic_muted: false, port: (None, None), rate: sg::RateChoice::Auto };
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
            let job = || super::Job::Sync { mixer: Box::default(), listen: Default::default(), apps: [("Music player".to_string(), 2usize)].into(), mic_muted: false, port: (None, None), rate: sg::RateChoice::Auto };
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
    }

    const PHONES: &str = "alsa_output.usb-Beacn_Studio_LA0001-00.analog-stereo";

    impl Tools for Plugs {
        fn dump(&mut self) -> Result<String, String> {
            let mut st = self.state.lock().unwrap();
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
        let super::Job::Sync { mixer, apps, mic_muted, port, rate, .. } = sync(false) else { unreachable!() };
        let listen = crate::sound_graph::Listen { on: Some(PHONES.into()), ..Default::default() };
        super::Job::Sync { mixer, listen, apps, mic_muted, port, rate }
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
    fn unplugged_listening_headphones_leave_your_mix_silent_until_they_are_back() {
        use crate::sound_graph::Change;
        let (jobs, reports, state, dir) = plugs("unplug");
        jobs.send(listen_on_phones()).unwrap();
        let out = main_out_id(&reports);
        let level = |r: &super::Report| r.graph.as_ref().and_then(|g| g.by_name("lantern_audio.listen.out")).and_then(|n| n.level);
        let full = {
            let t = std::time::Instant::now();
            let mut l = None;
            while l.is_none() && t.elapsed() < std::time::Duration::from_secs(8) {
                l = reports.recv_timeout(std::time::Duration::from_secs(8)).ok().and_then(|r| level(&r));
            }
            l.expect("Main Out's level")
        };
        // Unplugged: silence, never the speakers.
        state.lock().unwrap().gone = true;
        let off = crate::pw_config::off_node();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![off.clone()])), "Your mix should go silent while the headphones are gone");
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| l < 0.01)), "Main Out should rest at silence while they're gone");
        for _ in 0..3 {
            jobs.send(listen_on_phones()).unwrap();
            assert!(reports.recv_timeout(std::time::Duration::from_secs(8)).is_ok_and(|r| main_out(&r) == Some(vec![off.clone()])), "still silent");
        }
        let moves = main_out_moves(&state, out);
        assert!(moves.iter().all(|m| *m == off || m == PHONES) && moves.contains(&off), "Main Out went somewhere nobody picked: {moves:?}");
        // Plugged in again (a new node): back on them, at the level from
        // before and never above it.
        state.lock().unwrap().log.clear();
        state.lock().unwrap().gone = false;
        jobs.send(listen_on_phones()).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![PHONES.into()])), "Your mix should come back on the headphones");
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - full).abs() < 0.01)), "Main Out should get back to its level");
        let levels: Vec<f32> = state.lock().unwrap().log.iter().filter_map(|c| match c {
            Change::Level { id, level } if *id == out => Some(*level),
            _ => None,
        }).collect();
        assert!(levels.iter().all(|l| *l <= full + 0.001), "never louder than before: {levels:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app's own message for Your mix, nothing picked: the mixer's
    /// level belongs to `level_of`.
    fn nothing_picked(level_of: &str, you: f32, levels: &[(&str, f32)]) -> super::Job {
        let super::Job::Sync { mut mixer, apps, mic_muted, port, rate, .. } = sync(false) else { unreachable!() };
        mixer.you[0] = you;
        let listen = crate::sound_graph::Listen { on: None, level_of: Some(level_of.into()), levels: levels.iter().map(|(k, v)| (k.to_string(), *v)).collect() };
        super::Job::Sync { mixer, listen, apps, mic_muted, port, rate }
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
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| (l - 0.8).abs() < 0.01)), "back to its level");
        small_steps(&levels_after_moving_to(&state, out, PHONES), 0.8);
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
        state.lock().unwrap().slow_moves = 6;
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
        assert!(wait_for(&reports, |r| level(r).is_some_and(|l| l < 0.01)), "silent while they're not there");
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
        jobs.send(listen_on_phones()).unwrap();
        assert!(wait_for(&reports, |r| main_out(r) == Some(vec![PHONES.into()])), "Your mix should stay on the headphones");
        for _ in 0..3 {
            jobs.send(listen_on_phones()).unwrap();
            let _ = reports.recv_timeout(std::time::Duration::from_secs(8));
        }
        let moves = main_out_moves(&state, out);
        assert!(moves.iter().all(|m| m == PHONES), "Main Out moved on an old reading: {moves:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

}

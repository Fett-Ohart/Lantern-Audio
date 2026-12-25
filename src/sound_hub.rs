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
        /// Apps playing sound: [{id, name, channel}], channel as the mixer
        /// counts them (2 = Chat to 8 = Extra 2; 0 = not one of ours).
        #[qproperty(QString, apps_json)]
        /// The saved mixer, for the pages to start from.
        #[qproperty(QString, mixer_json)]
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

        /// Meter positions (0 to 1) since the last call, as a JSON list:
        /// Main Out (Your mix), Mic, Chat to Extra 2, then the Stream mix.
        #[qinvokable]
        fn levels(self: Pin<&mut SoundHub>) -> QString;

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
use crate::sound_graph::{self as sg, Change, Graph, Mixer, SoundSaved, Tools};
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
    Sync { mixer: Box<Mixer>, listen: Option<String>, apps: std::collections::BTreeMap<String, usize>, mic_muted: bool },
    Change(Change),
    Restart,
}

/// What the background thread tells the window.
struct Report {
    graph: Option<Graph>,
    problem: Option<String>,
    /// The computer's sound was just restarted (and that worked).
    restarted: bool,
    /// The restart was moments ago: PipeWire may still be starting, so a
    /// failed read or missing devices mean "still restarting".
    settling: bool,
    /// The sound didn't start with Lantern Audio's devices, so they were
    /// taken away.
    undone: bool,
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
const UNDONE: &str = "Your computer's sound didn't start with Lantern Audio's channels, so Lantern Audio took them away again and started your sound without them.";
const NO_ROOM: &str = "Your computer's sound system doesn't have room for Lantern Audio's channels, so they weren't added. Your sound stays as it was.";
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
    apps_json: QString,
    mixer_json: QString,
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
    /// PipeWire restarted or went away since the meters were made: their
    /// listeners belong to the old one, so they're made again.
    remeter: bool,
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
            apps_json: QString::from("[]"),
            mixer_json: QString::from(&saved.mixer.to_json().to_string()),
            revision: 0,
            saved,
            sound_path,
            config,
            graph: Graph::default(),
            read: false,
            jobs: None,
            meters: None,
            metering: false,
            remeter: false,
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
    let mut want: Option<(Mixer, Option<String>, std::collections::BTreeMap<String, usize>)> = None;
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
    let mut default_later: Option<(sg::Change, u8)> = None;
    // "Mute the mic", and whether it was just turned off (unmute once).
    let mut mic_muted = false;
    let mut unmute = false;
    // The cookie of the PipeWire last read: a new one means PipeWire
    // restarted (maybe not from here), so apps' serials start again.
    let mut cookie: Option<u64> = None;
    loop {
        let job = match jobs.recv_timeout(every) {
            Ok(j) => Some(j),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        match job {
            Some(Job::Sync { mixer, listen, apps, mic_muted: m }) => {
                unmute |= mic_muted && !m;
                mic_muted = m;
                want = Some((*mixer, listen, apps));
            }
            Some(Job::Change(c)) => {
                if let Change::Default(d) = &c {
                    let theirs = d.as_ref().is_none_or(|d| !d.starts_with(pw_config::PREFIX));
                    default_later = theirs.then(|| (c.clone(), 10));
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
                match tools.restart() {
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
                // No sound at all, just after a restart or since the login:
                // if Lantern's devices are what it stopped on, they go.
                if let Some((_, n)) = &mut rescue.unread {
                    *n += 1;
                }
                if rescue.look(&mut *tools, false) {
                    undone = true;
                    restarted_at = Some(Instant::now());
                }
                if settling || rescue.trying() {
                    // Still coming back from the restart: look again soon.
                    every = Duration::from_secs(1);
                }
                report(Report { graph: None, problem: problem.take(), restarted: std::mem::take(&mut restarted), settling: settling || rescue.trying(), undone: std::mem::take(&mut undone) });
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
            every = Duration::from_secs(1);
            report(Report { graph: None, problem: problem.take(), restarted: std::mem::take(&mut restarted), settling: true, undone: std::mem::take(&mut undone) });
            continue;
        }
        rescue.fine(graph.has_lantern());
        // Something else than Lantern's is set: it worked, or the person
        // picked another one.
        if graph.configured_default.as_ref().is_some_and(|d| !d.starts_with(pw_config::PREFIX)) {
            default_later = None;
        }
        if !rescue.active && let Some((c, tries)) = default_later.take() {
            if let Err(e) = tools.apply(&c) {
                log::debug!("default output, again: {e}");
            }
            default_later = (tries > 1).then_some((c, tries - 1));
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
            }
            cookie = graph.cookie;
        }
        // A muted mic is looked at often too, so one plugged in again is
        // muted again at once.
        every = Duration::from_secs(if settling && !graph.has_lantern() {
            1
        } else if graph.has_lantern() || mic_muted {
            2
        } else {
            10
        });
        // The mic's mute holds whether or not Lantern's devices are on.
        let mut changes = sg::plan_mic_mute(&graph, mic_muted, std::mem::take(&mut unmute));
        if let Some((mixer, listen, apps)) = &want
            && graph.has_lantern()
        {
            let mic = graph.beacn_mic().map(|n| n.name.clone());
            let listen = sg::listening_device(&graph, listen.as_deref());
            changes.extend(sg::plan(&graph, mixer, mic.as_deref(), listen.as_deref()));
            changes.extend(sg::plan_apps(&graph, apps, &mut moved));
        }
        let mut stalled = false;
        for (i, c) in changes.iter().enumerate() {
            if let Err(e) = tools.apply(c) {
                log::warn!("sound change ({}): {e}", c.kind());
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
        report(Report { graph: Some(graph), problem: problem.take(), restarted: std::mem::take(&mut restarted), settling, undone: std::mem::take(&mut undone) });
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
        Job::Sync { mixer: Box::new(s.mixer.clone()), listen: s.listen_on.clone(), apps: s.apps.clone(), mic_muted: s.mic_muted }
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
                self.as_mut().set_enabled(path.exists());
                self.as_mut().set_problem(QString::from(NO_ROOM));
                return;
            }
        }
        let g = &self.rust().graph;
        let mic = g.beacn_mic().map(|n| n.name.clone());
        let listen = sg::listening_device(g, self.rust().saved.listen_on.as_deref());
        let layout = self.rust().saved.mixer.layout(mic, listen);
        let wrote = pw_config::write_at(&path, &layout);
        drop(taken);
        match wrote {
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
        if r.undone {
            self.as_mut().set_enabled_by_user(false);
            self.as_mut().set_problem(QString::from(UNDONE));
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
        let listen_after = sg::listening_device(g, self.rust().saved.listen_on.as_deref());
        if !loaded || !enabled {
            // Nothing of the update is running, or it's going away anyway.
            self.as_mut().set_update_pending(false);
        }
        self.as_mut().set_state(QString::from(state));
        self.as_mut().set_rename_pending(renamed);
        self.as_mut().set_outputs_json(QString::from(&serde_json::Value::Array(outputs).to_string()));
        self.as_mut().set_listen_on(QString::from(listen.as_deref().unwrap_or("")));
        self.as_mut().set_apps_json(QString::from(&serde_json::Value::Array(apps).to_string()));
        if state != "missing" && self.problem().to_string() == NOT_FOUND {
            self.as_mut().set_problem(QString::default());
        }
        if std::mem::take(&mut self.as_mut().rs().remeter) && self.rust().metering && !selftest() {
            // The old listeners were on the PipeWire that went away.
            self.as_mut().rs().meters = None;
            self.as_mut().rs().meters = Meters::new();
        }
        self.as_mut().aim_meters();
        if first || mic_before != mic_after || listen_before != listen_after {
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
        if on && !path.exists() && !selftest() && !crate::sound_room::make(&path) {
            crate::sound_room::remove(&path);
            self.as_mut().set_enabled(false);
            self.as_mut().set_problem(QString::from(NO_ROOM));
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
        self.as_mut().rs().saved.listen_on = Some(name);
        self.save();
        self.as_mut().rewrite();
        let job = self.sync_job();
        self.send(job);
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
        let targets = meter_targets(&self.rust().graph);
        if let Some(m) = self.as_mut().rs().meters.as_mut() {
            m.set(&targets);
        }
    }

    pub fn set_metering(mut self: Pin<&mut Self>, on: bool) {
        if on == self.rust().metering {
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

    pub fn saved_config(&self) -> QString {
        let text = self.rust().config.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        QString::from(&text)
    }
}

#[cfg(test)]
mod tests {
    use crate::sound_graph::{Pretend, Tools, parse};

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
        super::Job::Sync { mixer: Box::default(), listen: None, apps: Default::default(), mic_muted }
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
        let job = || super::Job::Sync { mixer: Box::default(), listen: None, apps: [("Music player".to_string(), 2usize)].into(), mic_muted: false };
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
            let job = || super::Job::Sync { mixer: Box::default(), listen: None, apps: [("Music player".to_string(), 2usize)].into(), mic_muted: false };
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
        assert!(log.lock().unwrap().is_empty() && other.lock().unwrap().is_empty());
    }

    /// By hand, on a PC whose sound may be stopped for a moment: watches the
    /// real PipeWire for LANTERN_WATCH seconds as the window does, and says
    /// what it sees. With LANTERN_RESTART it restarts the sound first.
    #[test]
    #[ignore]
    fn live_watch_of_this_pc() {
        let secs = std::env::var("LANTERN_WATCH").ok().and_then(|s| s.parse().ok()).unwrap_or(30);
        let (jobs, reports) = run_worker(Box::new(super::sg::Real));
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

    #[test]
    fn the_system_channel_is_system() {
        assert_eq!(crate::pw_config::CHANNELS[super::SYSTEM], "system");
    }
}

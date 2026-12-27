// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Real devices, found live as they are plugged in and out (stage 1), read
//! (stage 2) and changed (stage 3).
//!
//! A [`UsbWatcher`] runs beacn-lib's plug-in watcher on its own threads. For
//! each Beacn device it opens the device once, reads its serial and firmware
//! version, reads every setting of a Mic or Studio, and closes it again.
//!
//! Changes the person makes arrive already checked (see
//! [`crate::beacn_model::checked_change`]) and are sent on the same thread,
//! one device at a time, newest value per setting only. The device is kept
//! open for a moment while changes keep coming (turning a dial sends many)
//! and closed again soon after, so other apps can use it. beacn-lib reads
//! every change back to confirm it, and that answer goes back to the window.
//!
//! beacn-lib's guard (`crates/beacn-lib/src/guard.rs`) checks every packet.
//! Setting changes pass only while a change is being sent; firmware commands
//! and anything else it doesn't know never pass.
//!
//! When something goes wrong, the device still shows up, with a short note in
//! plain words saying what the person can do about it.
//!
//! With `LANTERN_SIM` set, the watcher sees simulated devices instead of real
//! USB (see [`install_sim_from_env`]). That is how the tests and the self-test
//! check all four models without hardware.

use crate::beacn_model::{self, Change, DeviceSettings};
use crate::device_api::{DeviceInfo, DeviceKind};
use crate::hub::{Outgoing, Sent};
use crate::mix_link::{MixInput, MixLink};
use crate::second_port::SecondPort;
use beacn_lib::audio::messages::Message;
use beacn_lib::audio::{BeacnAudioDevice, LinkChannel};
use beacn_lib::manager::{DeviceLocation, DeviceType, HotPlugMessage, HotPlugThreadManagement, spawn_hotplug_handler};
use beacn_lib::{BeacnError, MaybeFuture, UsbError};
use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The device is there but this user isn't allowed to open it.
pub const PROBLEM_PERMISSION: &str = "Lantern Audio isn't allowed to open this device yet. Press \"Allow Lantern Audio to use your Beacn gear\" on the Devices page, then press Look again.";
/// Another program holds the device.
pub const PROBLEM_BUSY: &str = "Another app is using this device right now, for example Beacn Utility. Close that app, then press Look again.";
/// Unplugged while it was being read.
pub const PROBLEM_GONE: &str = "The device was unplugged while Lantern Audio was reading it. Plug it back in.";
/// Anything else: no answer, a cut-short answer, a USB fault.
pub const PROBLEM_NO_ANSWER: &str = "The device didn't answer. Unplug it, wait a few seconds, plug it back in, then press Look again.";

/// The app's name for a beacn-lib device type.
pub fn kind_of(t: DeviceType) -> DeviceKind {
    match t {
        DeviceType::BeacnMic => DeviceKind::Mic,
        DeviceType::BeacnStudio => DeviceKind::Studio,
        DeviceType::BeacnMix => DeviceKind::Mix,
        DeviceType::BeacnMixCreate => DeviceKind::MixCreate,
    }
}

/// The id a device keeps while it stays plugged into the same port.
pub fn device_id(loc: &DeviceLocation) -> String {
    format!("usb:{loc}")
}

/// True when the device was unplugged. While a message is on its way that
/// comes back as a transfer error rather than a USB one.
pub fn is_gone(e: &BeacnError) -> bool {
    match e {
        BeacnError::Usb(k) => matches!(k, UsbError::Disconnected | UsbError::NotFound),
        BeacnError::Other(o) => matches!(o.downcast_ref::<beacn_lib::UsbTransferError>(), Some(beacn_lib::UsbTransferError::Disconnected)),
    }
}

/// What went wrong, in words the person can act on.
pub fn plain_problem(e: &BeacnError) -> &'static str {
    match e {
        BeacnError::Usb(UsbError::PermissionDenied) => PROBLEM_PERMISSION,
        BeacnError::Usb(UsbError::Busy) => PROBLEM_BUSY,
        e if is_gone(e) => PROBLEM_GONE,
        _ => PROBLEM_NO_ANSWER,
    }
}

/// The Mic or Studio answered who it is but none of its settings.
pub const PROBLEM_NO_SETTINGS: &str = "Lantern Audio found this device but couldn't read its settings. Unplug it, wait a few seconds, plug it back in, then press Look again.";

/// Open the device once, read who it is (and, for a Mic or Studio, every
/// setting it holds), and close it again.
///
/// A Studio is also asked about its second port (see [`read_second_port`]).
pub fn identify(loc: &DeviceLocation, t: DeviceType) -> (DeviceInfo, Option<DeviceSettings>, Option<SecondPort>) {
    let mut port = None;
    let read = match t {
        DeviceType::BeacnMic | DeviceType::BeacnStudio => beacn_lib::audio::open_audio_device(loc.clone()).wait().map(|d| {
            let settings = read_settings(&*d, kind_of(t));
            if t == DeviceType::BeacnStudio && settings.as_ref().is_some_and(|s| !s.values.is_empty()) {
                port = Some(read_second_port(&*d));
            }
            (d.get_serial(), d.get_version().to_string(), settings)
        }),
        DeviceType::BeacnMix | DeviceType::BeacnMixCreate => {
            // No dial or button input wanted here, and a health channel of
            // our own so closing the device doesn't look like a fault.
            let (health_tx, _health_rx) = beacn_lib::flume::unbounded();
            beacn_lib::controller::open_control_device(loc.clone(), None, health_tx)
                .wait()
                .map(|d| (d.get_serial(), d.get_version().to_string(), None))
        }
    };
    let (serial, firmware, settings, problem) = match read {
        Ok((s, f, settings)) => {
            let problem = match &settings {
                Some(st) if st.values.is_empty() => Some(PROBLEM_NO_SETTINGS.to_string()),
                _ => None,
            };
            (s, f, settings.filter(|st| !st.values.is_empty()), problem)
        }
        Err(e) => {
            log::warn!("couldn't open the {} at {loc}: {e}", kind_of(t).label());
            (String::new(), String::new(), None, Some(plain_problem(&e).to_string()))
        }
    };
    (DeviceInfo { id: device_id(loc), kind: kind_of(t), serial, firmware, pretend: false, writable: false, problem }, settings, port)
}

/// Ask a Studio which apps on the computer on its second port are playing,
/// and on which channel. Only reads; the guard lets this one request
/// through as a read.
fn read_second_port(d: &dyn BeacnAudioDevice) -> SecondPort {
    match d.get_linked_apps().wait() {
        Ok(links) => SecondPort::from_links(links),
        Err(e) => {
            log::info!("couldn't read the Studio's second port: {e}");
            SecondPort::unread()
        }
    }
}

/// Move one app on the computer on a Studio's second port to another
/// channel, then read the list again so the window shows what the Studio
/// holds now. The move goes out only under the guard's settings scope.
fn move_port_app(loc: &DeviceLocation, open: &mut HashMap<DeviceLocation, Open>, name: &str, channel: u8) -> SecondPort {
    let Some(ch) = crate::second_port::channel_from(channel) else {
        return check_second_port(loc, open);
    };
    if !open.contains_key(loc) {
        match beacn_lib::audio::open_audio_device(loc.clone()).wait() {
            Ok(dev) => {
                open.insert(loc.clone(), Open { dev, used: Instant::now() });
            }
            Err(e) => {
                log::warn!("couldn't open the Studio to move a second-port app: {e}");
                return SecondPort { note: Some(plain_problem(&e).to_string()), ..SecondPort::unread() };
            }
        }
    }
    let Some(o) = open.get_mut(loc) else { return SecondPort::unread() };
    let sent = {
        let _scope = beacn_lib::guard::allow_settings();
        o.dev.set_linked_app(beacn_lib::audio::LinkedApp { channel: ch, name: name.to_string() }).wait()
    };
    o.used = Instant::now();
    let mut p = read_second_port(&*o.dev);
    match sent {
        Err(e) => {
            log::warn!("the Studio didn't move a second-port app: {e}");
            p.note = Some(crate::second_port::NOT_MOVED.to_string());
        }
        // The Studio said yes but its list shows the app elsewhere (or gone).
        Ok(()) if p.connected && !p.apps.iter().any(|a| a.raw == name && a.channel == channel) => {
            p.note = Some(if p.apps.iter().any(|a| a.raw == name) { crate::second_port::NOT_MOVED } else { crate::second_port::APP_GONE }.to_string());
        }
        Ok(()) => {}
    }
    p
}

/// Open a Studio just to ask about its second port again.
fn check_second_port(loc: &DeviceLocation, open: &HashMap<DeviceLocation, Open>) -> SecondPort {
    if let Some(o) = open.get(loc) {
        return read_second_port(&*o.dev);
    }
    match beacn_lib::audio::open_audio_device(loc.clone()).wait() {
        Ok(d) => read_second_port(&*d),
        Err(e) => {
            log::info!("couldn't open the Studio to check its second port: {e}");
            SecondPort::unread()
        }
    }
}

/// Give up after this many reads in a row went unanswered before any
/// worked (each one waits a few seconds, so a device that has stopped
/// answering would otherwise hold the list up for minutes).
const GIVE_UP_AT_START: usize = 3;
/// Give up after this many failed reads in a row, even after some worked.
const GIVE_UP_LATER: usize = 8;

/// Ask a Mic or Studio for every setting it has. Only "get" messages are
/// sent; the guard refuses anything else in this stage.
fn read_settings(d: &dyn BeacnAudioDevice, kind: DeviceKind) -> Option<DeviceSettings> {
    let v = d.get_version();
    let mut s = DeviceSettings::new(kind, v);
    let list = beacn_model::fetch_list(kind, v);
    let mut in_a_row = 0;
    for (i, m) in list.iter().enumerate() {
        match d.handle_message(*m).wait() {
            Ok(reply) => {
                in_a_row = 0;
                s.record(&reply);
            }
            Err(e) => {
                s.missing += 1;
                in_a_row += 1;
                log::debug!("couldn't read {m:?}: {e}");
                let unplugged = is_gone(&e);
                let limit = if s.values.is_empty() { GIVE_UP_AT_START } else { GIVE_UP_LATER };
                if unplugged || in_a_row >= limit {
                    s.missing += list.len() - i - 1;
                    log::warn!("stopped reading {} settings after {in_a_row} failed reads", kind.label());
                    break;
                }
            }
        }
    }
    if s.missing > 0 {
        log::info!("{} of {} settings couldn't be read from the {}", s.missing, list.len(), kind.label());
    }
    Some(s)
}

/// What the watcher tells the window.
#[derive(Debug, Clone, PartialEq)]
pub enum UsbEvent {
    /// A device was found, or read again. Replaces any earlier entry with
    /// the same id. A Mic or Studio that could be read brings its settings.
    Found(DeviceInfo, Option<DeviceSettings>),
    /// A device was unplugged, and when that was first heard (the USB
    /// thread may hear of it later, after reading every device, say).
    Gone(String, Instant),
    /// The devices plugged in at the start (or at a "Look again") have all
    /// been read.
    Settled,
    /// The watcher couldn't start or has stopped. "Look again" starts a new one.
    Stopped,
    /// Changes were sent to a device: what it said about each.
    Sent(String, Vec<Sent>),
    /// "Check this device" is under way: how far, from 0 to 1.
    Checking(String, f64),
    /// A check is about to try settings: every one as it is now.
    BeforeCheck(String, DeviceSettings),
    /// "Check this device" is over: what it found, or why it couldn't start.
    Checked(String, Result<crate::gear_check::Report, String>),
    /// What a Studio said about its second port. Comes after its `Found`.
    SecondPort(String, SecondPort),
    /// A knob or button on a Mix or Mix Create.
    Mix(String, MixInput),
}

/// Watches for Beacn devices until dropped.
pub struct UsbWatcher {
    mgmt: beacn_lib::flume::Sender<HotPlugThreadManagement>,
    work: beacn_lib::flume::Sender<Work>,
    hotplug: Option<JoinHandle<()>>,
    stop_check: Arc<AtomicBool>,
    /// Ends once the USB thread has let go of every device.
    finished: beacn_lib::flume::Receiver<()>,
}

/// A Mix or Mix Create stays open while it's plugged in (see
/// [`crate::mix_link`]). This keeps those connections, and opens one again
/// when it ends by itself or a firmware backup is done with the device.
#[derive(Default)]
struct Mixes {
    links: HashMap<DeviceLocation, MixLink>,
    /// To open when it's time, and how often that failed in a row.
    later: HashMap<DeviceLocation, (Instant, u32)>,
    /// How often in a row its connection ended by itself soon after opening.
    drops: HashMap<DeviceLocation, u32>,
}

/// Tries to open a Mix again after its connection ended, before leaving it to
/// "Look again".
const MIX_TRIES: u32 = 4;
/// A connection that lasted this long was fine, so the count starts again.
const MIX_STEADY: Duration = Duration::from_secs(60);
/// It opens each time but doesn't stay open.
pub const PROBLEM_KEEPS_STOPPING: &str = "Lantern Audio keeps losing its connection to this device. Unplug it, wait a few seconds, plug it back in, then press Look again.";

type Tell = Arc<Mutex<dyn FnMut(UsbEvent) + Send>>;

fn tell(to: &Tell, ev: UsbEvent) {
    (to.lock().unwrap_or_else(|p| p.into_inner()))(ev);
}

impl Mixes {
    /// Open the device, unless it's open already, and say what it is.
    fn find(&mut self, loc: &DeviceLocation, t: DeviceType, to: &Tell) -> DeviceInfo {
        let id = device_id(loc);
        let info = |serial: &str, firmware: &str, problem: Option<String>| DeviceInfo {
            id: id.clone(),
            kind: kind_of(t),
            serial: serial.into(),
            firmware: firmware.into(),
            pretend: false,
            writable: false,
            problem,
        };
        if crate::firmware_switch::device_in_firmware_mode() {
            // Only look: a backup may want it. It's opened for good after,
            // once the system has let go of it again.
            let info = identify(loc, t).0;
            self.later.insert(loc.clone(), (Instant::now() + Duration::from_secs(1), 0));
            return info;
        }
        if self.links.get(loc).is_some_and(|l| l.ended()) {
            self.links.remove(loc);
        }
        if let Some(l) = self.links.get(loc) {
            return info(&l.serial, &l.firmware, None);
        }
        self.later.remove(loc);
        let (name, on) = (id.clone(), to.clone());
        match MixLink::open(loc, &id, move |i| tell(&on, UsbEvent::Mix(name.clone(), i))) {
            Ok(l) => {
                let i = info(&l.serial, &l.firmware, None);
                self.links.insert(loc.clone(), l);
                i
            }
            // A firmware job began this very moment.
            Err(_) if crate::firmware_switch::device_in_firmware_mode() => {
                self.later.insert(loc.clone(), (Instant::now(), 0));
                identify(loc, t).0
            }
            Err(e) => {
                log::warn!("couldn't open the {} at {loc}: {e}", kind_of(t).label());
                if matches!(e, BeacnError::Usb(UsbError::Busy)) {
                    // Perhaps only for a moment, right after an update.
                    self.later.insert(loc.clone(), (Instant::now() + Duration::from_secs(1), 1));
                }
                info("", "", Some(plain_problem(&e).to_string()))
            }
        }
    }

    fn remove(&mut self, loc: &DeviceLocation) {
        self.links.remove(loc);
        self.later.remove(loc);
        self.drops.remove(loc);
    }

    /// Notice connections that ended, and open again those due. Called when
    /// the USB thread has nothing else to do.
    fn look_after(&mut self, known: &HashMap<DeviceLocation, DeviceType>, to: &Tell) {
        if crate::firmware_switch::device_in_firmware_mode() {
            return;
        }
        let ended: Vec<DeviceLocation> = self.links.iter().filter(|(_, l)| l.ended()).map(|(loc, _)| loc.clone()).collect();
        for loc in ended {
            let Some(link) = self.links.remove(&loc) else { continue };
            if link.was_let_go() {
                // For a backup: open it again at once.
                self.later.insert(loc, (Instant::now(), 0));
                continue;
            }
            // Ended by itself: give it a moment (it may be about to show as
            // unplugged), longer each time, and don't go on forever.
            let n = if link.age() >= MIX_STEADY { 0 } else { self.drops.get(&loc).copied().unwrap_or(0) };
            if n >= MIX_TRIES {
                self.drops.remove(&loc);
                log::warn!("the Mix at {loc} keeps stopping; leaving it alone until it's plugged in again or looked for");
                if let Some(t) = known.get(&loc) {
                    let info = DeviceInfo {
                        id: device_id(&loc),
                        kind: kind_of(*t),
                        serial: link.serial.clone(),
                        firmware: link.firmware.clone(),
                        pretend: false,
                        writable: false,
                        problem: Some(PROBLEM_KEEPS_STOPPING.into()),
                    };
                    tell(to, UsbEvent::Found(info, None));
                }
                continue;
            }
            self.drops.insert(loc.clone(), n + 1);
            self.later.insert(loc, (Instant::now() + Duration::from_secs(1 << n), 0));
        }
        let due: Vec<(DeviceLocation, u32)> =
            self.later.iter().filter(|(_, (at, _))| *at <= Instant::now()).map(|(loc, (_, n))| (loc.clone(), *n)).collect();
        for (loc, n) in due {
            self.later.remove(&loc);
            let Some(t) = known.get(&loc) else { continue };
            let info = self.find(&loc, *t, to);
            if info.problem.is_some() && n + 1 < MIX_TRIES {
                self.later.insert(loc, (Instant::now() + Duration::from_secs(1 << n), n + 1));
            }
            tell(to, UsbEvent::Found(info, None));
        }
    }
}

/// Jobs for the USB thread, in the order they came.
enum Work {
    Hot(HotPlugMessage),
    /// A device was unplugged, and when the plug thread heard it.
    Gone(DeviceLocation, Instant),
    Recheck,
    Write(Vec<Outgoing>),
    Check { id: String, try_settings: bool },
    /// Ask a Studio about its second port again, by device id.
    CheckPort(String),
    /// Move an app on the computer on a Studio's second port to another of
    /// its channels: device id, the app's name as the second computer sent
    /// it, and the channel (0 main, 1 to 4 Link 1 to 4).
    MovePortApp(String, String, u8),
}

/// Every change waiting, oldest first: those set aside while the devices were
/// read again come before newer ones. What isn't a change stays in `queued`.
fn all_changes(first: Vec<Outgoing>, queued: &mut std::collections::VecDeque<Work>, newer: impl Iterator<Item = Work>) -> Vec<Outgoing> {
    let mut batch = first;
    for w in std::mem::take(queued).into_iter().chain(newer) {
        match w {
            Work::Write(more) => batch.extend(more),
            other => queued.push_back(other),
        }
    }
    batch
}

/// How long the plug-in watcher must be quiet before the first round of
/// devices counts as read.
const SETTLE: Duration = Duration::from_millis(300);

/// When to try a device again that couldn't be opened because of its rights,
/// or because another program had it: this long after it was found, and after
/// each try. Linux gives the rights to a device that was just plugged in, and
/// on a busy PC that has taken over two seconds.
const AGAIN: [Duration; 7] = [Duration::from_millis(400), Duration::from_millis(600), Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4), Duration::from_secs(8), Duration::from_secs(15)];

fn worth_another_try(i: &DeviceInfo) -> bool {
    i.problem.as_deref().is_some_and(|p| p == PROBLEM_PERMISSION || p == PROBLEM_BUSY)
}

/// How long a device stays open after the last change sent to it.
const KEEP_OPEN: Duration = Duration::from_secs(2);

/// The longest quitting waits for the devices to be let go of.
const QUIT_LIMIT: Duration = Duration::from_secs(25);

/// Why a change that could be loud wasn't sent.
pub const NOT_SENT_LOUD: &str = "The volume couldn't be turned down first, and the change could have been loud.";
/// Why a change didn't reach a device that was unplugged or vanished.
pub const NOT_SENT_GONE: &str = "It was unplugged before the change reached it.";
/// A firmware update is running, so Lantern leaves every device alone.
pub const NOT_SENT_UPDATING: &str = "Lantern Audio is updating firmware. Try again when the update is done.";
/// The device answered but kept its old value.
pub const NOT_KEPT: &str = "Try again, and if it keeps happening, unplug it and plug it back in.";

/// A device kept open for changes.
struct Open {
    dev: Box<dyn BeacnAudioDevice>,
    used: Instant,
}

impl UsbWatcher {
    /// Start watching. `on_event` is called on the watcher's own thread.
    pub fn start(on_event: impl FnMut(UsbEvent) + Send + 'static) -> UsbWatcher {
        // Shared, because knobs and buttons are heard on their own threads.
        let to: Tell = Arc::new(Mutex::new(on_event));
        let on_event = {
            let to = to.clone();
            move |ev| tell(&to, ev)
        };
        let (finished_tx, finished) = beacn_lib::flume::bounded::<()>(1);
        let (hotplug_tx, hotplug_rx) = beacn_lib::flume::unbounded();
        let (mgmt_tx, mgmt_rx) = beacn_lib::flume::unbounded();
        let (work_tx, work_rx) = beacn_lib::flume::unbounded::<Work>();
        let hotplug = spawn_hotplug_handler(hotplug_tx, mgmt_rx);

        // Plug-in news joins the same queue as changes and "Look again".
        let forward = work_tx.clone();
        std::thread::Builder::new()
            .name("lantern-usb-plug".into())
            .spawn(move || {
                while let Ok(m) = hotplug_rx.recv() {
                    let stop = matches!(m, HotPlugMessage::ThreadStopped);
                    // Stamped now: the USB thread may be busy for a while.
                    let w = match m {
                        HotPlugMessage::DeviceRemoved(loc) => Work::Gone(loc, Instant::now()),
                        m => Work::Hot(m),
                    };
                    if forward.send(w).is_err() || stop {
                        return;
                    }
                }
                let _ = forward.send(Work::Hot(HotPlugMessage::ThreadStopped));
            })
            .expect("start the USB plug thread");

        let stop_check = Arc::new(AtomicBool::new(false));
        let stop = stop_check.clone();
        std::thread::Builder::new()
            .name("lantern-usb".into())
            .spawn(move || {
                let mut known: HashMap<DeviceLocation, DeviceType> = HashMap::new();
                let mut open: HashMap<DeviceLocation, Open> = HashMap::new();
                // Dropped after the connections, which tells the watcher
                // they're closed.
                let _finished = finished_tx;
                let mut mixes = Mixes::default();
                let read = |loc: &DeviceLocation, t: DeviceType, mixes: &mut Mixes| match t {
                    DeviceType::BeacnMix | DeviceType::BeacnMixCreate => (mixes.find(loc, t, &to), None, None),
                    _ => identify(loc, t),
                };
                let mut queued: VecDeque<Work> = VecDeque::new();
                let mut settled = false;
                // Read everything again once a firmware update is over: a
                // device may have come or gone, or have other firmware now.
                let mut skipped = false;
                // Devices to try again: when, and how often that was.
                let mut again: HashMap<DeviceLocation, (Instant, usize)> = HashMap::new();
                loop {
                    let updating = crate::fw_update::updating();
                    if updating {
                        skipped = true;
                    } else if skipped {
                        skipped = false;
                        queued.push_back(Work::Recheck);
                    }
                    let due = again.iter().find(|(_, (at, _))| !updating && !crate::firmware_switch::device_in_firmware_mode() && at.elapsed() > Duration::ZERO).map(|(loc, (_, n))| (loc.clone(), *n));
                    if let Some((loc, n)) = due {
                        again.remove(&loc);
                        if let Some(t) = known.get(&loc).copied() {
                            let (info, settings, port) = read(&loc, t, &mut mixes);
                            if worth_another_try(&info) {
                                if let Some(wait) = AGAIN.get(n + 1) {
                                    again.insert(loc, (Instant::now() + *wait, n + 1));
                                }
                            } else {
                                log::info!("the {} at {loc} can be used now", kind_of(t).label());
                                let id = info.id.clone();
                                on_event(UsbEvent::Found(info, settings));
                                if let Some(p) = port {
                                    on_event(UsbEvent::SecondPort(id, p));
                                }
                            }
                        }
                    }
                    let next = match queued.pop_front() {
                        Some(w) => Ok(w),
                        None => work_rx.recv_timeout(if open.is_empty() { SETTLE } else { KEEP_OPEN / 4 }),
                    };
                    match next {
                        Ok(Work::Recheck) if crate::fw_update::updating() => {
                            open.clear();
                            skipped = true;
                        }
                        Ok(Work::Recheck) => {
                            // Several presses of Look again count as one.
                            let rest: Vec<Work> = work_rx.try_iter().collect();
                            queued.extend(rest.into_iter().filter(|w| !matches!(w, Work::Recheck)));
                            open.clear();
                            again.clear();
                            for (loc, t) in &known {
                                let (info, settings, port) = read(loc, *t, &mut mixes);
                                if worth_another_try(&info) {
                                    again.insert(loc.clone(), (Instant::now() + AGAIN[0], 0));
                                }
                                let id = info.id.clone();
                                on_event(UsbEvent::Found(info, settings));
                                if let Some(p) = port {
                                    on_event(UsbEvent::SecondPort(id, p));
                                }
                            }
                            on_event(UsbEvent::Settled);
                        }
                        Ok(Work::Hot(HotPlugMessage::DeviceAttached(loc, t, _health))) if crate::fw_update::updating() => {
                            // Mid-update a device may come and go; don't open
                            // it. It is read again once the update is over.
                            open.clear();
                            known.insert(loc, t);
                            skipped = true;
                        }
                        Ok(Work::Hot(HotPlugMessage::DeviceAttached(loc, t, _health))) => {
                            open.remove(&loc);
                            mixes.remove(&loc);
                            let (info, settings, port) = read(&loc, t, &mut mixes);
                            if worth_another_try(&info) {
                                again.insert(loc.clone(), (Instant::now() + AGAIN[0], 0));
                            } else {
                                again.remove(&loc);
                            }
                            known.insert(loc, t);
                            let id = info.id.clone();
                            on_event(UsbEvent::Found(info, settings));
                            if let Some(p) = port {
                                on_event(UsbEvent::SecondPort(id, p));
                            }
                        }
                        // (The plug thread sends these as `Work::Gone`.)
                        Ok(Work::Hot(HotPlugMessage::DeviceRemoved(loc))) => queued.push_front(Work::Gone(loc, Instant::now())),
                        Ok(Work::Gone(loc, at)) => {
                            open.remove(&loc);
                            mixes.remove(&loc);
                            known.remove(&loc);
                            again.remove(&loc);
                            on_event(UsbEvent::Gone(device_id(&loc), at));
                        }
                        Ok(Work::Hot(HotPlugMessage::ThreadStopped)) | Err(beacn_lib::flume::RecvTimeoutError::Disconnected) => {
                            on_event(UsbEvent::Stopped);
                            return;
                        }
                        Ok(Work::CheckPort(id)) if crate::fw_update::updating() => {
                            // Nothing opens a device mid-update.
                            open.clear();
                            on_event(UsbEvent::SecondPort(id, SecondPort::unread()));
                        }
                        Ok(Work::MovePortApp(id, ..)) if crate::fw_update::updating() => {
                            open.clear();
                            on_event(UsbEvent::SecondPort(id, SecondPort { note: Some(NOT_SENT_UPDATING.to_string()), ..SecondPort::unread() }));
                        }
                        Ok(Work::CheckPort(id)) => {
                            let studio = known.iter().find(|(loc, t)| device_id(loc) == id && **t == DeviceType::BeacnStudio);
                            if let Some((loc, _)) = studio {
                                let p = check_second_port(loc, &open);
                                on_event(UsbEvent::SecondPort(id, p));
                            }
                        }
                        Ok(Work::MovePortApp(id, name, channel)) => {
                            let studio = known.iter().find(|(loc, t)| device_id(loc) == id && **t == DeviceType::BeacnStudio);
                            if let Some((loc, _)) = studio {
                                let p = move_port_app(loc, &mut open, &name, channel);
                                on_event(UsbEvent::SecondPort(id, p));
                            }
                        }
                        Ok(Work::Write(first)) => {
                            // Take every change already waiting, so a dial
                            // turned quickly sends only where it ended up.
                            let batch = all_changes(first, &mut queued, work_rx.try_iter());
                            for (id, answers) in send_changes(&known, &mut open, batch) {
                                on_event(UsbEvent::Sent(id, answers));
                            }
                        }
                        Ok(Work::Check { id, try_settings }) => {
                            open.clear();
                            let result = check_device(&known, &id, try_settings, &stop, &|e| on_event(e));
                            on_event(UsbEvent::Checked(id, result));
                        }
                        Err(beacn_lib::flume::RecvTimeoutError::Timeout) => {
                            open.retain(|_, o| o.used.elapsed() < KEEP_OPEN);
                            if !settled {
                                settled = true;
                                on_event(UsbEvent::Settled);
                            }
                            mixes.look_after(&known, &to);
                        }
                    }
                }
            })
            .expect("start the USB thread");

        UsbWatcher { mgmt: mgmt_tx, work: work_tx, hotplug: Some(hotplug), stop_check, finished }
    }

    /// Read every known device again (after the person closed another app,
    /// say). Ends with a `Settled` event.
    pub fn recheck(&self) {
        let _ = self.work.send(Work::Recheck);
    }

    /// Send checked changes. Answers come back as `Sent` events.
    pub fn write(&self, changes: Vec<Outgoing>) {
        if !changes.is_empty() {
            let _ = self.work.send(Work::Write(changes));
        }
    }

    /// Check one Mic or Studio (see [`crate::gear_check`]). Answers come
    /// back as `Checking` events and one `Checked`.
    pub fn check(&self, id: &str, try_settings: bool) {
        self.stop_check.store(false, Ordering::SeqCst);
        let _ = self.work.send(Work::Check { id: id.to_string(), try_settings });
    }

    /// Stop a check early. Settings it was trying are still put back.
    pub fn stop_check(&self) {
        self.stop_check.store(true, Ordering::SeqCst);
    }

    /// Ask a Studio about its second port again. The answer comes back as
    /// a `SecondPort` event; anything that isn't a plugged-in Studio is
    /// ignored.
    pub fn check_second_port(&self, id: &str) {
        let _ = self.work.send(Work::CheckPort(id.to_string()));
    }

    /// Move an app on a Studio's second computer to another channel (0
    /// main, 1 to 4 Link 1 to 4). The answer comes back as a `SecondPort`
    /// event with the list as the Studio holds it afterwards.
    pub fn move_port_app(&self, id: &str, raw_name: &str, channel: u8) {
        let _ = self.work.send(Work::MovePortApp(id.to_string(), raw_name.to_string(), channel));
    }

    /// False once the watcher has stopped.
    pub fn running(&self) -> bool {
        self.hotplug.as_ref().is_some_and(|h| !h.is_finished())
    }
}

/// A firmware backup, restore or update has the device right now.
pub const CHECK_FIRMWARE_BUSY: &str = "Lantern Audio is working on firmware right now. Try the check again when that's done.";

/// Open a device and check it, on the USB thread.
fn check_device(known: &HashMap<DeviceLocation, DeviceType>, id: &str, try_settings: bool, stop: &AtomicBool, tell: &dyn Fn(UsbEvent)) -> Result<crate::gear_check::Report, String> {
    if crate::fw_update::updating() || crate::firmware_switch::device_in_firmware_mode() {
        return Err(CHECK_FIRMWARE_BUSY.into());
    }
    let (loc, t) = known
        .iter()
        .find(|(loc, t)| device_id(loc) == id && matches!(t, DeviceType::BeacnMic | DeviceType::BeacnStudio))
        .ok_or(PROBLEM_GONE)?;
    let dev = beacn_lib::audio::open_audio_device(loc.clone()).wait().map_err(|e| plain_problem(&e).to_string())?;
    // The active profile keeps these settings, so a check that's cut short is
    // put right when the device is plugged back in.
    let mut before = |now: &DeviceSettings| {
        tell(UsbEvent::BeforeCheck(id.to_string(), now.clone()));
        true
    };
    Ok(crate::gear_check::run(&*dev, kind_of(*t), try_settings, &mut before, &|| stop.load(Ordering::SeqCst), &mut |p| tell(UsbEvent::Checking(id.to_string(), p))))
}

/// Keep only the newest change to each setting of each device, in the order
/// the settings were first changed. A volume turned down first stays, and
/// what waits for it comes after it.
fn newest_only(batch: Vec<Outgoing>) -> Vec<Outgoing> {
    let needed: Vec<u64> = batch.iter().flat_map(|o| o.after.iter().copied()).collect();
    let mut out: Vec<Outgoing> = vec![];
    for o in batch {
        match out.iter().position(|x| x.id == o.id && x.change.path == o.change.path && !needed.contains(&x.seq)) {
            Some(i) if out[i].seq < o.seq => {
                if o.after.is_empty() && !needed.contains(&o.seq) {
                    out[i] = o;
                } else {
                    out.remove(i);
                    out.push(o);
                }
            }
            Some(_) => {}
            None => out.push(o),
        }
    }
    out
}

/// True when the device now holds the value it was sent, or a lower one.
fn turned_down(asked: &Message, reply: &Message) -> bool {
    let level = |m| beacn_model::path_and_value(m).and_then(|(p, v)| Some((p, v.as_f64()?)));
    match (level(asked), level(reply)) {
        (Some((p, want)), Some((q, got))) => p == q && got <= want + 1.0,
        _ => false,
    }
}

/// How long a device gets to show a change it seemed to refuse, before each
/// look. A real Mic had taken a change (its light's sensitivity, turned
/// quickly) that Lantern Audio had already called refused.
const LOOK_AGAIN: [Duration; 3] = [Duration::from_millis(20), Duration::from_millis(60), Duration::from_millis(150)];

/// Whether the device holds what it was asked to.
fn holds(asked: &Message, reply: &Message) -> bool {
    beacn_model::same_message(asked, reply)
        || match (beacn_model::path_and_value(asked), beacn_model::path_and_value(reply)) {
            (Some((p, a)), Some((q, b))) => p == q && matches!((a.as_f64(), b.as_f64()), (Some(a), Some(b)) if (a - b).abs() < 1e-3),
            _ => false,
        }
}

/// Send one change. A device that seems to have refused it is asked again
/// before that's believed, and gets it once more. With an error comes what
/// the device says it holds.
fn send_one(dev: &dyn BeacnAudioDevice, c: &Change) -> Result<Message, (BeacnError, Option<Message>)> {
    let mut held = None;
    let mut first = None;
    for _ in 0..2 {
        let e = match dev.handle_message(c.message).wait() {
            Ok(reply) => return Ok(reply),
            Err(e) => e,
        };
        if is_gone(&e) {
            return Err((e, None));
        }
        first.get_or_insert(e);
        let Some(ask) = beacn_model::getter(&c.path) else { break };
        for wait in LOOK_AGAIN {
            std::thread::sleep(wait);
            match dev.handle_message(ask).wait() {
                Ok(reply) if holds(&c.message, &reply) => return Ok(reply),
                Ok(reply) => held = Some(reply),
                Err(e) if is_gone(&e) => return Err((e, None)),
                // It doesn't answer at all: no use asking on and on.
                Err(e) => return Err((e, held)),
            }
        }
    }
    Err((first.unwrap_or_else(|| BeacnError::Usb(UsbError::NotFound)), held))
}

/// Send a batch of changes, device by device. Every change gets an answer,
/// even when the device can't be reached, so the window never waits.
fn send_changes(
    known: &HashMap<DeviceLocation, DeviceType>,
    open: &mut HashMap<DeviceLocation, Open>,
    batch: Vec<Outgoing>,
) -> Vec<(String, Vec<Sent>)> {
    let batch = newest_only(batch);
    let updating = crate::fw_update::updating();
    if updating {
        open.clear();
    }
    let mut ids: Vec<String> = vec![];
    for o in &batch {
        if !ids.contains(&o.id) {
            ids.push(o.id.clone());
        }
    }
    let mut out = vec![];
    for id in ids {
        let changes: Vec<&Outgoing> = batch.iter().filter(|o| o.id == id).collect();
        let fail_all = |why: &str| changes.iter().map(|o| Sent { seq: o.seq, path: o.change.path.clone(), result: Err(why.to_string()), held: None }).collect();
        let target = known.iter().find(|(loc, t)| device_id(loc) == id && matches!(t, DeviceType::BeacnMic | DeviceType::BeacnStudio));
        if updating {
            out.push((id, fail_all(NOT_SENT_UPDATING)));
            continue;
        }
        let Some((loc, _)) = target else {
            out.push((id, fail_all(NOT_SENT_GONE)));
            continue;
        };
        if !open.contains_key(loc) {
            match beacn_lib::audio::open_audio_device(loc.clone()).wait() {
                Ok(dev) => {
                    open.insert(loc.clone(), Open { dev, used: Instant::now() });
                }
                Err(e) => {
                    log::warn!("couldn't open {id} to change a setting: {e}");
                    out.push((id, fail_all(plain_problem(&e))));
                    continue;
                }
            }
        }
        let Some(o) = open.get_mut(loc) else { continue };
        let mut answers = vec![];
        let mut gone = false;
        let mut quiet: Vec<u64> = vec![];
        {
            // Setting changes are allowed only while this is held.
            let _scope = beacn_lib::guard::allow_settings();
            for c in &changes {
                let mut held = None;
                let result = if gone {
                    Err(NOT_SENT_GONE.to_string())
                } else if !c.after.iter().all(|n| quiet.contains(n)) {
                    log::warn!("{id}: {} wasn't sent, because the volume couldn't be turned down first", c.change.key);
                    Err(NOT_SENT_LOUD.to_string())
                } else {
                    match send_one(o.dev.as_ref(), &c.change) {
                        Ok(reply) => {
                            if turned_down(&c.change.message, &reply) {
                                quiet.push(c.seq);
                            }
                            Ok(reply)
                        }
                        Err((e, now)) => {
                            log::warn!("{id} didn't take {}: {e}", c.change.key);
                            held = now;
                            gone = is_gone(&e);
                            Err(if gone { NOT_SENT_GONE } else { NOT_KEPT }.to_string())
                        }
                    }
                };
                answers.push(Sent { seq: c.seq, path: c.change.path.clone(), result, held });
            }
        }
        o.used = Instant::now();
        if gone {
            open.remove(loc);
        }
        out.push((id, answers));
    }
    out
}

impl Drop for UsbWatcher {
    fn drop(&mut self) {
        self.stop_check.store(true, Ordering::SeqCst);
        let _ = self.mgmt.send(HotPlugThreadManagement::Quit);
        if let Some(h) = self.hotplug.take() {
            let _ = h.join();
        }
        // A Mix must finish the picture it's being sent before the app ends,
        // or it can lock up. This is quick unless a device has gone silent.
        let _ = self.finished.recv_timeout(QUIT_LIMIT);
    }
}

/// Simulated devices for tests, the self-test and screenshots.
///
/// `LANTERN_SIM` lists them, separated by commas: `mic`, `studio`, `mix`,
/// `mixcreate`, or `all` for one of each. A model can carry a fault after a
/// colon, for example `mic:busy` or `studio:noperm` (also `pc2` and `pc2odd`
/// for a Studio with a second computer on its second port, `silent`, `short`,
/// `garbled`, `stall`, `badvalues`, `noreads`, `nochange`, `slowchange`, firmware backup reads `fwfail`, `fwshort`, `fwflaky`, and its switch into firmware mode `fwrefuse`, `fwnoswitch`, `fwstuck`, `fwvanish`, and putting a backup back `fwwritefail`, `fwpull`, `fwpower`, `fwgarble`, and `forgets` for one that forgets its settings, screen and lights while the computer sleeps), or `old` for older firmware
/// (before the headphone EQ for each ear). Simulated Mics and Studios hold
/// every setting at its default. Returns false when the variable isn't set.
///
/// Once installed, the app sees only these devices and never touches real
/// USB, so it is safe to use on a PC that has Beacn gear plugged in.
pub fn install_sim_from_env() -> bool {
    let Ok(list) = std::env::var("LANTERN_SIM") else { return false };
    let bus = beacn_lib::sim::install();
    crate::firmware_switch::SimUsb::forget_all();
    for spec in parse_sim_list(&list) {
        bus.plug(spec);
    }
    log::info!("Simulated devices are on (LANTERN_SIM={list}); real USB devices are ignored.");
    true
}

/// Firmware for `:old` simulated devices: before the headphone EQ for each
/// ear, so the older bass, mids and treble controls show instead.
pub(crate) const OLD_SIM_FIRMWARE: beacn_lib::version::VersionNumber = beacn_lib::version::VersionNumber(1, 2, 1, 50);

/// Apps on the simulated second computer for `studio:pc2`.
const SIM_PC2_APPS: &[(LinkChannel, &str)] =
    &[(LinkChannel::Link1, "Game"), (LinkChannel::System, "Music player"), (LinkChannel::Link2, "Voice chat")];

/// `studio:pc2odd`: names a careless or hostile second computer could send.
const SIM_PC2_ODD_APPS: &[(LinkChannel, &str)] = &[
    (LinkChannel::Link1, "<b>Loud</b> <img src=x>"),
    (LinkChannel::Link3, "Right\u{202e}txt.exe"),
    (LinkChannel::Link4, "Tabs\tand\nlines"),
];

pub(crate) fn parse_sim_list(list: &str) -> Vec<beacn_lib::sim::SimSpec> {
    use beacn_lib::sim::{Faults, SimSpec};
    let mut out = vec![];
    for item in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (model, fault) = item.split_once(':').unwrap_or((item, ""));
        let kinds: &[DeviceType] = match model.to_ascii_lowercase().as_str() {
            "all" => &[DeviceType::BeacnMic, DeviceType::BeacnStudio, DeviceType::BeacnMix, DeviceType::BeacnMixCreate],
            "mic" => &[DeviceType::BeacnMic],
            "studio" => &[DeviceType::BeacnStudio],
            "mix" => &[DeviceType::BeacnMix],
            "mixcreate" => &[DeviceType::BeacnMixCreate],
            other => {
                log::warn!("LANTERN_SIM: unknown model {other:?}");
                continue;
            }
        };
        let mut f = Faults::default();
        let mut old = false;
        let mut pc2: Option<&[(LinkChannel, &str)]> = None;
        match fault.to_ascii_lowercase().as_str() {
            "" => {}
            "pc2" => pc2 = Some(SIM_PC2_APPS),
            "pc2odd" => pc2 = Some(SIM_PC2_ODD_APPS),
            "busy" => f.busy = true,
            "noperm" => f.no_permission = true,
            "silent" => f.silent = true,
            "short" => f.short_info = true,
            "garbled" => f.garbled_serial = true,
            "stall" => f.stall_first_read = true,
            "badvalues" => f.bad_values = true,
            "noreads" => f.ignore_reads = true,
            "nochange" => f.ignore_changes = true,
            "slowchange" => f.late_changes = true,
            "fwfail" => f.firmware_read_fails = true,
            "fwshort" => f.firmware_read_short = true,
            "fwflaky" => f.firmware_read_flaky = true,
            "fwrefuse" => f.firmware_switch_refused = true,
            "fwnoswitch" => f.firmware_switch_ignored = true,
            "fwstuck" => f.firmware_mode_stuck = true,
            "fwvanish" => f.firmware_vanish_mid_read = true,
            "fwwritefail" => f.firmware_write_refused = true,
            "fwpull" => f.firmware_vanish_mid_write = true,
            "fwpower" => f.firmware_power_loss_mid_write = true,
            "fwgarble" => f.firmware_write_garbled = true,
            "forgets" => f.forgets_on_sleep = true,
            "old" => old = true,
            other => log::warn!("LANTERN_SIM: unknown fault {other:?}"),
        }
        for &k in kinds {
            // Each simulated device gets its own serial, so two of the same
            // model can be told apart.
            let n = out.iter().filter(|s: &&SimSpec| s.kind == k).count() + 1;
            let base = SimSpec::new(k);
            let serial = format!("{}{n:04}", base.serial.trim_end_matches(char::is_numeric));
            let mut spec = base.serial(&serial).faults(f.clone());
            if old && matches!(k, DeviceType::BeacnMic | DeviceType::BeacnStudio) {
                spec = spec.firmware(OLD_SIM_FIRMWARE);
            } else if old {
                spec = spec.firmware(beacn_lib::version::VersionNumber(1, 2, 0, 10));
            }
            if let Some(apps) = pc2
                && k == DeviceType::BeacnStudio
            {
                spec = spec.pc2(apps);
            }
            if matches!(k, DeviceType::BeacnMic | DeviceType::BeacnStudio) {
                let regs = beacn_model::sim_registers(kind_of(k), spec.firmware);
                spec = spec.registers(regs);
            }
            out.push(spec);
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn changes_go_out_in_the_order_they_were_made() {
        let st = crate::beacn_model::default_settings(DeviceKind::Mic, beacn_lib::version::VersionNumber(1, 3, 2, 40));
        let one = |seq: u64| Outgoing { id: "usb:1-1".into(), change: crate::beacn_model::Change { key: "mic.gain".into(), path: String::new(), message: crate::beacn_model::set_message(&st, "mic.gain", 5.0).unwrap() }, seq, after: vec![] };
        // Two were set aside while the devices were read again; a third came
        // in meanwhile, with another reading.
        let mut queued: std::collections::VecDeque<Work> = [Work::Write(vec![one(2)]), Work::Recheck, Work::Write(vec![one(3)])].into();
        let all = all_changes(vec![one(1)], &mut queued, [Work::Recheck, Work::Write(vec![one(4)])].into_iter());
        assert_eq!(all.iter().map(|o| o.seq).collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert_eq!(queued.len(), 2);
    }
    use beacn_lib::sim::{self, Faults, SimSpec};
    use std::sync::{Mutex, MutexGuard, mpsc};

    /// The simulated bus is shared by the whole test program, so tests that
    /// use it take turns.
    pub(crate) fn sim_turn() -> MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn watch() -> (UsbWatcher, mpsc::Receiver<UsbEvent>) {
        let (tx, rx) = mpsc::channel();
        let w = UsbWatcher::start(move |e| {
            let _ = tx.send(e);
        });
        (w, rx)
    }

    /// Collect events until `Settled` (or give up after a while).
    fn until_settled(rx: &mpsc::Receiver<UsbEvent>) -> Vec<UsbEvent> {
        let mut out = vec![];
        while let Ok(e) = rx.recv_timeout(Duration::from_secs(30)) {
            if e == UsbEvent::Settled {
                return out;
            }
            out.push(e);
        }
        panic!("never settled; got {out:?}");
    }

    fn next_event(rx: &mpsc::Receiver<UsbEvent>) -> UsbEvent {
        loop {
            match rx.recv_timeout(Duration::from_secs(10)).expect("an event") {
                UsbEvent::Settled | UsbEvent::SecondPort(..) => continue,
                e => return e,
            }
        }
    }

    fn found_with_settings(ev: &[UsbEvent]) -> Vec<(DeviceInfo, Option<DeviceSettings>)> {
        ev.iter()
            .filter_map(|e| match e {
                UsbEvent::Found(d, s) => Some((d.clone(), s.clone())),
                _ => None,
            })
            .collect()
    }

    fn found(ev: &[UsbEvent]) -> Vec<DeviceInfo> {
        ev.iter()
            .filter_map(|e| match e {
                UsbEvent::Found(d, _) => Some(d.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn all_four_models_are_found_with_serial_and_firmware() {
        let _t = sim_turn();
        let bus = sim::install();
        for spec in parse_sim_list("all") {
            bus.plug(spec);
        }
        let (_w, rx) = watch();
        let mut devs = found(&until_settled(&rx));
        devs.sort_by_key(|d| d.kind.code());
        let got: Vec<_> = devs.iter().map(|d| (d.kind, d.serial.as_str(), d.firmware.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (DeviceKind::Mic, "SIMMIC0001", "1.3.2.40"),
                (DeviceKind::Mix, "SIMMIX0001", "1.1.4.7"),
                (DeviceKind::MixCreate, "SIMMIXCREATE0001", "1.1.4.7"),
                (DeviceKind::Studio, "SIMSTUDIO0001", "1.3.0.12"),
            ]
        );
        for d in &devs {
            assert!(d.id.starts_with("usb:sim."), "{}", d.id);
            assert!(!d.writable && !d.pretend && d.problem.is_none());
        }
        // Identifying leaves a Mic or Studio free for other programs. A Mix
        // stays open, so its knobs are heard.
        for d in bus.devices() {
            assert_eq!(d.is_claimed(), !kind_of(d.kind()).has_audio(), "{:?}", d.kind());
        }
        sim::uninstall();
    }

    #[test]
    fn plugging_and_unplugging_is_seen_live() {
        let _t = sim_turn();
        let bus = sim::install();
        let (_w, rx) = watch();
        assert!(found(&until_settled(&rx)).is_empty());

        let mix = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let UsbEvent::Found(d, _) = next_event(&rx) else { panic!("expected a device") };
        assert_eq!((d.kind, d.serial.as_str()), (DeviceKind::Mix, "SIMMIX0001"));

        mix.unplug();
        assert!(matches!(next_event(&rx), UsbEvent::Gone(id, _) if id == d.id));
        sim::uninstall();
    }

    /// As on a real, busy PC: a Mix was there when Lantern started, a Mic is
    /// plugged in later, and Linux allows it only two seconds after that.
    #[test]
    fn a_device_whose_rights_come_late_is_tried_again() {
        for kind in [DeviceType::BeacnMic, DeviceType::BeacnMixCreate] {
            let _t = sim_turn();
            let bus = sim::install();
            bus.plug(SimSpec::new(DeviceType::BeacnMix));
            let (_w, rx) = watch();
            assert_eq!(found(&until_settled(&rx)).len(), 1);
            let dev = bus.plug(SimSpec::new(kind).faults(Faults { no_permission: true, ..Faults::default() }));
            let UsbEvent::Found(d, _) = next_event(&rx) else { panic!("expected a device") };
            assert_eq!(d.problem.as_deref(), Some(PROBLEM_PERMISSION));
            std::thread::sleep(Duration::from_secs(2));
            dev.set_faults(Faults::default());
            let UsbEvent::Found(now, settings) = next_event(&rx) else { panic!("expected it again") };
            assert_eq!((now.id, now.problem, settings.is_some()), (d.id, None, kind == DeviceType::BeacnMic));
            assert!(!now.serial.is_empty());
            // Pulled out before it was allowed: nothing more comes of it.
            dev.unplug();
            assert!(matches!(next_event(&rx), UsbEvent::Gone(..)));
            let dev = bus.plug(SimSpec::new(kind).faults(Faults { no_permission: true, ..Faults::default() }));
            assert!(matches!(next_event(&rx), UsbEvent::Found(..)));
            dev.unplug();
            assert!(matches!(next_event(&rx), UsbEvent::Gone(..)));
            assert!(rx.recv_timeout(Duration::from_secs(2)).is_err());
            sim::uninstall();
        }
    }

    #[test]
    fn an_unplug_heard_while_the_usb_thread_is_busy_keeps_when_it_happened() {
        let _t = sim_turn();
        let bus = sim::install();
        let mic = bus.plug(parse_sim_list("mic").remove(0));
        // Holds the USB thread for a while once, as reading every device
        // again (or a device check) does.
        let hold = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let h = hold.clone();
        let w = UsbWatcher::start(move |e| {
            let busy = e == UsbEvent::Settled && h.swap(false, Ordering::SeqCst);
            let _ = tx.send(e);
            if busy {
                std::thread::sleep(Duration::from_millis(1500));
            }
        });
        let d = found(&until_settled(&rx)).remove(0);
        hold.store(true, Ordering::SeqCst);
        w.recheck();
        until_settled(&rx);
        let unplugged = Instant::now();
        mic.unplug();
        let UsbEvent::Gone(id, went) = next_event(&rx) else { panic!("expected the Mic to go") };
        let heard = Instant::now();
        assert_eq!(id, d.id);
        assert!(went >= unplugged, "stamped after the unplug");
        assert!(went + Duration::from_millis(700) < heard, "stamped when it happened, not when the busy thread got to it: {:?}", heard - went);
        sim::uninstall();
    }

    fn ports(ev: &[UsbEvent]) -> Vec<(String, SecondPort)> {
        ev.iter()
            .filter_map(|e| match e {
                UsbEvent::SecondPort(id, p) => Some((id.clone(), p.clone())),
                _ => None,
            })
            .collect()
    }

    fn next_port(rx: &mpsc::Receiver<UsbEvent>) -> (String, SecondPort) {
        loop {
            match rx.recv_timeout(Duration::from_secs(10)).expect("an event") {
                UsbEvent::SecondPort(id, p) => return (id, p),
                _ => continue,
            }
        }
    }

    #[test]
    fn a_studio_says_who_is_on_its_second_port() {
        let _t = sim_turn();
        let bus = sim::install();
        for spec in parse_sim_list("studio:pc2,mic,studio") {
            bus.plug(spec);
        }
        let (w, rx) = watch();
        let ev = until_settled(&rx);
        let devs = found(&ev);
        let mut got = ports(&ev);
        // One answer per Studio, none for the Mic.
        assert_eq!(got.len(), 2, "{got:?}");
        got.sort_by_key(|(id, _)| devs.iter().find(|d| &d.id == id).map(|d| d.serial.clone()));
        let (with_pc, without) = (&got[0].1, &got[1].1);
        assert!(with_pc.connected && with_pc.problem.is_none());
        let names: Vec<_> = with_pc.apps.iter().map(|a| (a.name.as_str(), a.channel)).collect();
        assert_eq!(names, vec![("Game", 1), ("Music player", 0), ("Voice chat", 2)]);
        assert!(!without.connected && without.apps.is_empty() && without.problem.is_none());

        // The second computer starts playing something else: Check again sees it.
        let studio = bus.devices().into_iter().find(|d| d.serial() == "SIMSTUDIO0002").unwrap();
        studio.connect_pc2(&[(LinkChannel::Link4, "Browser")]);
        let id = devs.iter().find(|d| d.serial == "SIMSTUDIO0002").unwrap().id.clone();
        w.check_second_port(&id);
        let (back, p) = next_port(&rx);
        assert_eq!(back, id);
        assert_eq!(p.apps.iter().map(|a| (a.name.as_str(), a.channel)).collect::<Vec<_>>(), vec![("Browser", 4)]);
        // Moving an app goes to the Studio under the guard, and the list
        // comes back as the Studio holds it.
        studio.connect_pc2(&[(LinkChannel::Link4, "Browser"), (LinkChannel::System, "Game")]);
        w.move_port_app(&id, "Game", 2);
        let (_, p) = next_port(&rx);
        assert!(p.note.is_none(), "{p:?}");
        assert!(p.apps.iter().any(|a| a.name == "Game" && a.channel == 2), "{p:?}");
        assert_eq!(studio.app_links_set(), 1);
        // A Studio that ignores changes: the window says it didn't move.
        studio.set_faults(Faults { ignore_changes: true, ..Faults::default() });
        w.move_port_app(&id, "Game", 3);
        let (_, p) = next_port(&rx);
        assert_eq!(p.note.as_deref(), Some(crate::second_port::NOT_MOVED));
        studio.set_faults(Faults::default());
        // An app that has gone, and a channel that isn't there.
        w.move_port_app(&id, "Nobody", 1);
        let (_, p) = next_port(&rx);
        assert_eq!(p.note.as_deref(), Some(crate::second_port::APP_GONE));
        w.move_port_app(&id, "Game", 9);
        let (_, p) = next_port(&rx);
        assert!(p.note.is_none() && p.apps.iter().any(|a| a.name == "Game" && a.channel == 2));
        studio.connect_pc2(&[(LinkChannel::Link4, "Browser")]);
        w.check_second_port(&id);
        next_port(&rx);
        // Asking a Mic, or a device that isn't there, gives nothing.
        let mic = devs.iter().find(|d| d.kind == DeviceKind::Mic).unwrap().id.clone();
        w.check_second_port(&mic);
        w.check_second_port("usb:nowhere");
        studio.disconnect_pc2();
        w.check_second_port(&id);
        let (back, p) = next_port(&rx);
        assert_eq!(back, id);
        assert!(!p.connected);
        // Reading the second port changed nothing more on the Studio, and
        // leaves it free for other programs once the moves are done.
        assert_eq!(studio.app_links_set(), 1);
        std::thread::sleep(KEEP_OPEN + Duration::from_millis(600));
        assert!(bus.devices().iter().all(|d| !d.is_claimed()));
        sim::uninstall();
    }

    #[test]
    fn odd_names_from_the_second_computer_are_cleaned() {
        let _t = sim_turn();
        let bus = sim::install();
        for spec in parse_sim_list("studio:pc2odd") {
            bus.plug(spec);
        }
        let (_w, rx) = watch();
        let got = ports(&until_settled(&rx));
        let names: Vec<_> = got[0].1.apps.iter().map(|a| a.name.clone()).collect();
        assert_eq!(names, vec!["<b>Loud</b> <img src=x>", "Righttxt.exe", "Tabs and lines"]);
        sim::uninstall();
    }

    #[test]
    fn a_studio_that_cant_be_read_isnt_asked_about_its_second_port() {
        let _t = sim_turn();
        let bus = sim::install();
        let mut spec = parse_sim_list("studio:pc2").remove(0);
        spec = spec.faults(Faults { busy: true, ..Faults::default() });
        bus.plug(spec);
        let (_w, rx) = watch();
        assert!(ports(&until_settled(&rx)).is_empty());
        sim::uninstall();
    }

    #[test]
    fn a_studio_whose_second_port_answer_is_cut_short_says_so() {
        let _t = sim_turn();
        let bus = sim::install();
        let mut spec = parse_sim_list("studio:pc2").remove(0);
        spec = spec.faults(Faults { pc2_short_reply: true, ..Faults::default() });
        bus.plug(spec);
        let (_w, rx) = watch();
        let got = ports(&until_settled(&rx));
        assert_eq!(got.len(), 1);
        assert!(!got[0].1.connected && got[0].1.problem.is_some());
        sim::uninstall();
    }

    #[test]
    fn problems_are_shown_in_plain_words() {
        let _t = sim_turn();
        let bus = sim::install();
        let cases = [
            (Faults { no_permission: true, ..Faults::default() }, PROBLEM_PERMISSION),
            (Faults { busy: true, ..Faults::default() }, PROBLEM_BUSY),
            (Faults { silent: true, ..Faults::default() }, PROBLEM_NO_ANSWER),
            (Faults { short_info: true, ..Faults::default() }, PROBLEM_NO_ANSWER),
        ];
        for (f, _) in &cases {
            bus.plug(SimSpec::new(DeviceType::BeacnStudio).faults(f.clone()));
        }
        let (_w, rx) = watch();
        let devs = found(&until_settled(&rx));
        assert_eq!(devs.len(), cases.len());
        let mut problems: Vec<_> = devs.iter().map(|d| d.problem.clone().expect("a problem")).collect();
        let mut want: Vec<_> = cases.iter().map(|(_, w)| w.to_string()).collect();
        problems.sort();
        want.sort();
        assert_eq!(problems, want);
        for d in &devs {
            assert_eq!(d.kind, DeviceKind::Studio, "the model is still known");
        }
        sim::uninstall();
    }

    #[test]
    fn looking_again_clears_a_fixed_problem() {
        let _t = sim_turn();
        let bus = sim::install();
        let mic = bus.plug(SimSpec::new(DeviceType::BeacnMic).faults(Faults { busy: true, ..Faults::default() }));
        let (w, rx) = watch();
        let first = found(&until_settled(&rx));
        assert_eq!(first[0].problem.as_deref(), Some(PROBLEM_BUSY));

        // The person closes the other app and presses Look again.
        mic.set_faults(Faults::default());
        w.recheck();
        let again = found(&until_settled(&rx));
        assert_eq!(again.len(), 1);
        assert_eq!((again[0].id.as_str(), again[0].problem.as_ref()), (first[0].id.as_str(), None));
        assert_eq!(again[0].serial, "SIMMIC0001");
        sim::uninstall();
    }

    #[test]
    fn an_unreadable_serial_still_shows_the_device() {
        let _t = sim_turn();
        let bus = sim::install();
        bus.plug(SimSpec::new(DeviceType::BeacnMic).faults(Faults { garbled_serial: true, ..Faults::default() }));
        let (_w, rx) = watch();
        let devs = found(&until_settled(&rx));
        assert_eq!(devs.len(), 1);
        assert!(devs[0].problem.is_none());
        assert_eq!(devs[0].firmware, "1.3.2.40");
        sim::uninstall();
    }

    #[test]
    fn only_reads_are_ever_sent() {
        let _t = sim_turn();
        let bus = sim::install();
        for spec in parse_sim_list("all,mic:stall,mix:short") {
            bus.plug(spec);
        }
        let (w, rx) = watch();
        until_settled(&rx);
        w.recheck();
        until_settled(&rx);
        for d in bus.devices() {
            assert!(!d.sent().is_empty());
            for p in d.sent() {
                let class = beacn_lib::guard::classify(&p);
                // A Mix is used as a controller, so its lights are set too.
                let light = !kind_of(d.kind()).has_audio() && beacn_lib::guard::is_control(&p);
                assert!(
                    light || matches!(class, beacn_lib::guard::PacketClass::Read | beacn_lib::guard::PacketClass::Keepalive),
                    "{:?} got {class:?} {p:02x?}",
                    d.kind()
                );
            }
        }
        sim::uninstall();
    }

    #[test]
    fn every_setting_is_read_from_a_mic_or_studio() {
        let _t = sim_turn();
        let bus = sim::install();
        for spec in parse_sim_list("mic,studio,mix") {
            bus.plug(spec);
        }
        let (_w, rx) = watch();
        let mut got = found_with_settings(&until_settled(&rx));
        got.sort_by_key(|(d, _)| d.kind.code());
        assert_eq!(got.len(), 3);
        for (d, st) in &got {
            if !d.kind.has_audio() {
                assert!(st.is_none(), "a Mix keeps its settings in the app");
                continue;
            }
            let st = st.as_ref().expect("settings were read");
            assert_eq!(st.missing, 0, "{:?} left settings unread", d.kind);
            assert!(d.problem.is_none());
            // Every setting the device has reads back as the app's default.
            for en in beacn_model::entries(d.kind, st.firmware) {
                let spec = crate::schema::spec_for(d.kind, en.key).unwrap();
                assert_eq!(st.read(en.key), Some(spec.default), "{:?} {}", d.kind, en.key);
            }
        }
        // Each device was asked once for each of its settings, no more.
        for dev in bus.devices().iter().filter(|d| matches!(d.kind(), DeviceType::BeacnMic | DeviceType::BeacnStudio)) {
            let kind = kind_of(dev.kind());
            let fw = got.iter().find(|(d, _)| d.kind == kind).unwrap().1.as_ref().unwrap().firmware;
            assert_eq!(dev.reads(), beacn_model::fetch_list(kind, fw).len());
            assert!(!dev.is_claimed(), "the device is left free for other programs");
        }
        sim::uninstall();
    }

    #[test]
    fn a_change_made_elsewhere_is_seen_after_look_again() {
        let _t = sim_turn();
        let bus = sim::install();
        let mic = bus.plug(parse_sim_list("mic").remove(0));
        let (w, rx) = watch();
        let (_, st) = found_with_settings(&until_settled(&rx)).remove(0);
        let st = st.unwrap();
        assert_eq!(st.read("mic.gain"), Some(12.0));

        // Another app (or the device's own knob) sets the gain to 17.
        let m = beacn_model::set_message(&st, "mic.gain", 17.0).unwrap();
        mic.set_register(m.to_beacn_key(st.firmware), beacn_model::read_bytes(&m, st.firmware));
        w.recheck();
        let (_, again) = found_with_settings(&until_settled(&rx)).remove(0);
        assert_eq!(again.unwrap().read("mic.gain"), Some(17.0));
        sim::uninstall();
    }

    /// Beacn's app puts settings of its own on the Mic as soon as it opens,
    /// also when there's nothing to update and the Mic never leaves the bus.
    /// They never get into the profile, and the person's go back on.
    #[test]
    fn what_beacns_app_changed_around_an_update_is_put_back() {
        let _t = sim_turn();
        let bus = sim::install();
        let mic = bus.plug(parse_sim_list("mic").remove(0));
        let (w, rx) = watch();
        let mut hub = crate::hub::Hub::default();
        let feed = |hub: &mut crate::hub::Hub| {
            for (d, st) in found_with_settings(&until_settled(&rx)) {
                hub.usb_found(d, st);
            }
        };
        // Send what waits until nothing does, with the volume rising.
        let send = |hub: &mut crate::hub::Hub| {
            loop {
                let out = hub.take_outbox();
                if out.is_empty() && !hub.ramping() {
                    break;
                }
                if !out.is_empty() {
                    w.write(out);
                    let (id, a) = next_sent(&rx);
                    hub.usb_sent(&id, a);
                }
                hub.step_ramp();
            }
        };
        feed(&mut hub);
        let id = hub.devices()[0].id.clone();
        for (k, v) in [("mic.gain", 17.0), ("headphones.level", -20.0), ("compressor.threshold", -28.0)] {
            hub.write(&id, k, v).unwrap();
        }
        send(&mut hub);
        let start = crate::beacn_model::default_settings(DeviceKind::Mic, mic.firmware());
        let theirs = |k: &str, v: f64| {
            let m = beacn_model::set_message(&start, k, v).unwrap();
            mic.set_register(m.to_beacn_key(mic.firmware()), beacn_model::read_bytes(&m, mic.firmware()));
        };
        for updated in [false, true] {
            hub.save_before_update().unwrap();
            for (k, v) in [("mic.gain", 9.0), ("headphones.level", 0.0), ("compressor.threshold", -5.0)] {
                theirs(k, v);
            }
            if updated {
                // It restarted: gone and back.
                hub.usb_gone(&id);
            } else {
                // Read again too early: still nothing goes into the profile.
                w.recheck();
                for (d, st) in found_with_settings(&until_settled(&rx)) {
                    hub.usb_found(d, st);
                }
                assert!(hub.shown_profiles().active().values(DeviceKind::Mic).contains(&("mic.gain".into(), 17.0)));
                let _ = hub.take_outbox();
            }
            hub.after_update();
            w.recheck();
            feed(&mut hub);
            send(&mut hub);
            for (k, v) in [("mic.gain", 17.0), ("headphones.level", -20.0), ("compressor.threshold", -28.0)] {
                assert_eq!(hub.read(&id, k), Ok(v), "{k}");
                assert!(hub.shown_profiles().active().values(DeviceKind::Mic).contains(&(k.into(), v)), "{k} in the profile");
            }
            assert_eq!(hub.shown_profiles().names().len(), 1, "no profile was made of what Beacn's app put on");
            assert!(hub.take_kept().is_none() && hub.take_notice().is_none());
            assert!(!hub.settings_waiting(), "the saved settings have done their work");
            // The Mic itself says so too.
            w.recheck();
            let (_, st) = found_with_settings(&until_settled(&rx)).remove(0);
            assert_eq!(st.unwrap().read("mic.gain"), Some(17.0));
        }
        // A change on the device counts as the person's again.
        theirs("mic.gain", 11.0);
        w.recheck();
        feed(&mut hub);
        assert_eq!(hub.read(&id, "mic.gain"), Ok(11.0));
        assert!(hub.take_outbox().is_empty());
        sim::uninstall();
    }

    #[test]
    fn a_device_that_forgot_its_settings_in_a_sleep_gets_them_back() {
        let _t = sim_turn();
        let bus = sim::install();
        let mic = bus.plug(parse_sim_list("mic:forgets").remove(0));
        let other = bus.plug(parse_sim_list("studio").remove(0));
        let (w, rx) = watch();
        let mut hub = crate::hub::Hub::default();
        let feed = |hub: &mut crate::hub::Hub, ev: Vec<UsbEvent>| {
            for (d, st) in found_with_settings(&ev) {
                hub.usb_found(d, st);
            }
        };
        let send = |hub: &mut crate::hub::Hub| {
            let out = hub.take_outbox();
            let n = out.iter().map(|o| o.id.clone()).collect::<std::collections::HashSet<_>>().len();
            w.write(out);
            for _ in 0..n {
                let (id, a) = next_sent(&rx);
                hub.usb_sent(&id, a);
            }
        };
        feed(&mut hub, until_settled(&rx));
        let ids: Vec<(DeviceKind, String)> = hub.devices().into_iter().map(|d| (d.kind, d.id)).collect();
        let id_of = |k: DeviceKind| ids.iter().find(|(kind, _)| *kind == k).unwrap().1.clone();
        let (m, st) = (id_of(DeviceKind::Mic), id_of(DeviceKind::Studio));
        hub.write(&m, "mic.gain", 17.0).unwrap();
        hub.write(&m, "light.mode", 1.0).unwrap();
        hub.write(&st, "mic.gain", 44.0).unwrap();
        send(&mut hub);
        // Where the simulated Mic keeps its gain.
        let gain = {
            let s = crate::beacn_model::default_settings(DeviceKind::Mic, mic.firmware());
            beacn_model::set_message(&s, "mic.gain", 12.0).unwrap().to_beacn_key(mic.firmware())
        };
        let held = mic.register(gain);

        // Asleep and awake: the Mic forgot, the Studio didn't.
        assert_eq!(bus.sleep_and_wake(), 1);
        assert_ne!(mic.register(gain), held, "the simulated Mic forgot its gain");
        assert!(mic.is_plugged() && other.is_plugged(), "nothing was unplugged");
        hub.woke();
        w.recheck();
        feed(&mut hub, until_settled(&rx));
        let out = hub.take_outbox();
        assert!(out.iter().all(|o| o.id == m), "nothing is sent to the Studio, which remembered: {out:?}");
        let keys: Vec<&str> = out.iter().map(|o| o.change.key.as_str()).collect();
        assert!(keys.contains(&"mic.gain") && keys.contains(&"light.mode"), "{keys:?}");
        w.write(out);
        let (id, a) = next_sent(&rx);
        assert_eq!(id, m);
        assert!(a.iter().all(|x| x.result.is_ok()), "{a:?}");
        hub.usb_sent(&id, a);
        assert_eq!(mic.register(gain), held, "the Mic holds its gain again");
        // Read once more: it all stays, and nothing more is sent.
        w.recheck();
        feed(&mut hub, until_settled(&rx));
        assert!(hub.take_outbox().is_empty());
        assert_eq!(hub.read(&m, "mic.gain"), Ok(17.0));
        assert_eq!(hub.read(&m, "light.mode"), Ok(1.0));
        assert_eq!(hub.read(&st, "mic.gain"), Ok(44.0));
        assert_eq!(hub.take_notice(), None);
        sim::uninstall();
    }

    #[test]
    fn older_firmware_gives_the_older_headphone_eq() {
        let _t = sim_turn();
        let bus = sim::install();
        bus.plug(parse_sim_list("studio:old").remove(0));
        let (_w, rx) = watch();
        let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
        let st = st.unwrap();
        assert_eq!(d.firmware, "1.2.1.50");
        assert_eq!(st.missing, 0);
        assert_eq!(st.read("headphones.eq.bass.amount"), Some(0.0));
        assert_eq!(st.read("headphones.eq.left.band1.freq"), None);
        sim::uninstall();
    }

    #[test]
    fn unreadable_values_are_never_shown() {
        let _t = sim_turn();
        let bus = sim::install();
        bus.plug(parse_sim_list("mic:badvalues").remove(0));
        let (_w, rx) = watch();
        let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
        let mut scan = crate::hub::ScanBackend::default();
        scan.upsert(d.clone(), st);
        use crate::device_api::DeviceBackend;
        for s in crate::schema::specs_for(d.kind) {
            if let Ok(v) = scan.read(&d.id, s.key) {
                assert!(
                    crate::beacn_model::APP_KEPT.contains(&s.key) || s.validate(v) == Ok(v),
                    "{} showed {v}",
                    s.key
                );
            }
        }
        sim::uninstall();
    }

    #[test]
    fn a_device_that_ignores_reads_gives_up_quickly_with_a_plain_note() {
        let _t = sim_turn();
        let bus = sim::install();
        let mic = bus.plug(parse_sim_list("mic:noreads").remove(0));
        let (_w, rx) = watch();
        let started = std::time::Instant::now();
        let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
        assert!(started.elapsed() < Duration::from_secs(20), "took {:?}", started.elapsed());
        assert_eq!(d.problem.as_deref(), Some(PROBLEM_NO_SETTINGS));
        assert!(st.is_none());
        assert_eq!(d.serial, "SIMMIC0001", "who it is was still read");
        assert!(mic.reads() == 0, "nothing was answered");
        assert!(!mic.is_claimed());
        sim::uninstall();
    }

    /// A checked change, as the window would queue it.
    fn change(st: &DeviceSettings, id: &str, key: &str, x: f64, seq: u64) -> Outgoing {
        Outgoing { id: id.to_string(), change: beacn_model::checked_change(st, key, x).unwrap(), seq, after: vec![] }
    }

    fn next_sent(rx: &mpsc::Receiver<UsbEvent>) -> (String, Vec<Sent>) {
        loop {
            if let UsbEvent::Sent(id, a) = next_event(rx) {
                return (id, a);
            }
        }
    }

    #[test]
    fn a_mic_s_no_driver_mode_is_read_and_can_be_changed_through_the_guard() {
        let _t = sim_turn();
        let bus = sim::install();
        let mic = bus.plug(parse_sim_list("mic").remove(0));
        let (w, rx) = watch();
        let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
        let st = st.unwrap();
        assert_eq!(st.read("mic.driverless"), Some(0.0), "off is the Mic's own way");
        w.write(vec![change(&st, &d.id, "mic.driverless", 1.0, 1)]);
        let (_, a) = next_sent(&rx);
        assert!(a[0].result.is_ok(), "{a:?}");
        let key = beacn_model::sim_register_for(DeviceKind::Mic, st.firmware, "mic.driverless", 1.0).unwrap().0;
        assert_eq!(mic.register(key), Some([0, 0, 0, 0]), "the compliance mode");
        assert!(mic.sent().iter().all(|p| beacn_lib::guard::classify(p) != beacn_lib::guard::PacketClass::Unknown));
        w.write(vec![change(&st, &d.id, "mic.driverless", 0.0, 2)]);
        assert!(next_sent(&rx).1[0].result.is_ok());
        assert_eq!(mic.register(key), Some([2, 0, 0, 0]), "the Mic's own mode again");
        sim::uninstall();
        // Firmware before 1.2.0.188 doesn't have it.
        let before = beacn_lib::version::VersionNumber(1, 2, 0, 100);
        assert!(!beacn_model::has_key(DeviceKind::Mic, before, "mic.driverless"));
        assert!(beacn_model::has_key(DeviceKind::Mic, beacn_lib::MIC_CLASS_COMPLIANT_VERSION, "mic.driverless"));
        assert!(!beacn_model::has_key(DeviceKind::Studio, beacn_lib::MIC_CLASS_COMPLIANT_VERSION, "mic.driverless"));
    }

    /// What's queued when the app closes still goes out: dropping the
    /// watcher waits for it (the light rings at closing, src/lights_out.rs).
    #[test]
    fn a_change_queued_as_the_app_closes_still_reaches_the_device() {
        let _t = sim_turn();
        let bus = sim::install();
        let mic = bus.plug(parse_sim_list("mic").remove(0));
        let (w, rx) = watch();
        let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
        let st = st.unwrap();
        w.write(vec![change(&st, &d.id, "light.brightness", 0.0, 1)]);
        drop(w);
        let key = beacn_model::sim_register_for(DeviceKind::Mic, st.firmware, "light.brightness", 0.0).unwrap();
        assert_eq!(mic.register(key.0), Some(key.1), "the ring is dark");
        sim::uninstall();
    }

    #[test]
    fn changes_reach_the_device_and_are_confirmed() {
        let _t = sim_turn();
        let bus = sim::install();
        for spec in parse_sim_list("mic,studio") {
            bus.plug(spec);
        }
        let (w, rx) = watch();
        let devs = found_with_settings(&until_settled(&rx));
        let (mic, mic_st) = devs.iter().find(|(d, _)| d.kind == DeviceKind::Mic).cloned().unwrap();
        let (studio, studio_st) = devs.iter().find(|(d, _)| d.kind == DeviceKind::Studio).cloned().unwrap();
        let (mic_st, studio_st) = (mic_st.unwrap(), studio_st.unwrap());
        w.write(vec![
            change(&mic_st, &mic.id, "mic.gain", 12.0, 1),
            change(&studio_st, &studio.id, "mic.gain", 40.0, 2),
            change(&mic_st, &mic.id, "light.color1", 0x3fe0ff as f64, 3),
            change(&mic_st, &mic.id, "headphones.balance", -20.0, 4),
        ]);
        let mut answers = HashMap::new();
        while answers.len() < 2 {
            let (id, a) = next_sent(&rx);
            answers.insert(id, a);
        }
        assert_eq!(answers[&mic.id].len(), 3);
        assert!(answers[&mic.id].iter().all(|a| a.result.is_ok()), "{:?}", answers[&mic.id]);
        assert!(answers[&studio.id][0].result.is_ok());
        assert_eq!(beacn_lib::guard::mode(), beacn_lib::guard::WriteMode::ReadOnly, "changes are allowed only while sending");

        // Read everything again: the devices really hold the new values.
        w.recheck();
        let again = found_with_settings(&until_settled(&rx));
        let read = |id: &str, key: &str| again.iter().find(|(d, _)| d.id == id).unwrap().1.as_ref().unwrap().read(key);
        assert_eq!(read(&mic.id, "mic.gain"), Some(12.0));
        assert_eq!(read(&mic.id, "light.color1"), Some(0x3fe0ff as f64));
        assert_eq!(read(&mic.id, "headphones.balance"), Some(-20.0));
        assert_eq!(read(&studio.id, "mic.gain"), Some(40.0));

        // Only reads, and changes to settings that were read, were ever sent.
        for d in bus.devices() {
            let st = if d.kind() == DeviceType::BeacnMic { &mic_st } else { &studio_st };
            let known: Vec<[u8; 3]> = beacn_model::fetch_list(st.kind, st.firmware).iter().map(|m| m.to_beacn_key(st.firmware)).collect();
            for p in d.sent() {
                match beacn_lib::guard::classify(&p) {
                    beacn_lib::guard::PacketClass::Read => {}
                    beacn_lib::guard::PacketClass::Setting => assert!(known.contains(&[p[0], p[1], p[2]]), "{p:02x?}"),
                    other => panic!("{other:?} {p:02x?}"),
                }
            }
        }
        sim::uninstall();
    }

    /// A firmware backup switches a Mic into firmware mode and back: the app
    /// sees it leave and come back with the same settings at a new address,
    /// a change made meanwhile is answered as not sent, and the other device
    /// is left alone.
    #[test]
    fn a_firmware_backup_switch_is_seen_as_leave_and_come_back() {
        let _t = sim_turn();
        use crate::firmware_switch::{self as sw, SimUsb, Stage};
        SimUsb::forget_all();
        let bus = sim::install();
        for spec in parse_sim_list("mic,studio") {
            bus.plug(spec);
        }
        let (w, rx) = watch();
        let devs = found_with_settings(&until_settled(&rx));
        let (mic, mic_st) = devs.iter().find(|(d, _)| d.kind == DeviceKind::Mic).cloned().unwrap();
        let studio = devs.iter().find(|(d, _)| d.kind == DeviceKind::Studio).map(|(d, _)| d.clone()).unwrap();
        let mic_st = mic_st.unwrap();
        let addr: u8 = mic.id.rsplit('.').next().unwrap().parse().unwrap();
        let spot = SimUsb::spot_of(addr).unwrap();
        let w = std::sync::Mutex::new(w);
        let mut asked = false;
        let out = sw::read_twice(&mut SimUsb, &spot, &|| false, &mut |s| {
            if s == Stage::Reading(1) && !asked {
                asked = true;
                w.lock().unwrap().write(vec![change(&mic_st, &mic.id, "mic.gain", 12.0, 1)]);
            }
        });
        assert!(out.reads.is_ok());
        assert_eq!(out.back, sw::Back::Normal);
        // Gone, the change answered as not sent, then back.
        let mut gone = false;
        let mut answered = None;
        let mut back = None;
        while back.is_none() || answered.is_none() || !gone {
            match next_event(&rx) {
                UsbEvent::Gone(id, _) => {
                    assert_eq!(id, mic.id, "only the Mic left");
                    gone = true;
                }
                UsbEvent::Sent(id, a) => answered = Some((id, a)),
                UsbEvent::Found(d, st) => back = Some((d, st)),
                other => panic!("{other:?}"),
            }
        }
        let (id, a) = answered.unwrap();
        assert_eq!(id, mic.id);
        assert!(a.iter().all(|x| x.result.is_err()), "nothing reached a device in firmware mode");
        let (d, st) = back.unwrap();
        assert_eq!((d.kind, d.serial.as_str()), (DeviceKind::Mic, mic.serial.as_str()));
        assert_ne!(d.id, mic.id, "a new address, as real gear gets");
        let st = st.expect("settings were read again");
        assert_eq!(st.read("mic.gain"), mic_st.read("mic.gain"), "settings came back as they were");
        assert!(bus.devices().iter().any(|x| x.is_plugged() && x.serial() == studio.serial));
        sim::uninstall();
        SimUsb::forget_all();
    }

    /// A change that shows only a moment later isn't called refused, and with
    /// one that is refused comes what the device holds.
    #[test]
    fn a_change_the_mic_shows_late_counts_as_taken() {
        let _t = sim_turn();
        for (spec, taken) in [("mic:slowchange", true), ("mic:nochange", false)] {
            let bus = sim::install();
            bus.plug(parse_sim_list(spec).remove(0));
            let (w, rx) = watch();
            let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
            let st = st.unwrap();
            let asked = change(&st, &d.id, "light.meter_sensitivity", 10.0, 1);
            let message = asked.change.message;
            w.write(vec![asked]);
            let (_, a) = next_sent(&rx);
            assert_eq!(a[0].result.is_ok(), taken, "{a:?}");
            if taken {
                assert!(holds(&message, a[0].result.as_ref().unwrap()));
            } else {
                assert!(a[0].held.as_ref().is_some_and(|h| !holds(&message, h)), "{a:?}");
            }
            sim::uninstall();
        }
    }

    /// A change that could be loud goes out only after the device has really
    /// turned the volume down.
    #[test]
    fn a_loud_change_isnt_sent_when_the_volume_wouldnt_go_down() {
        let _t = sim_turn();
        for (spec, works) in [("mic", true), ("mic:nochange", false)] {
            let bus = sim::install();
            let dev = bus.plug(parse_sim_list(spec).remove(0));
            let (w, rx) = watch();
            let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
            let st = st.unwrap();
            let before = dev.sent().len();
            let after = |mut o: Outgoing, n: u64| {
                o.after = vec![n];
                o
            };
            let kind = if st.read("headphones.type") == Some(1.0) { 2.0 } else { 1.0 };
            w.write(vec![
                change(&st, &d.id, "headphones.level", -60.0, 1),
                after(change(&st, &d.id, "headphones.type", kind, 2), 1),
                change(&st, &d.id, "mic.gain", 9.0, 3),
            ]);
            let (_, a) = next_sent(&rx);
            let of = |seq| a.iter().find(|x| x.seq == seq).unwrap();
            assert_eq!(of(2).result.is_ok(), works, "{:?}", of(2));
            let key = beacn_model::checked_change(&st, "headphones.type", kind).unwrap().message.to_beacn_key(st.firmware);
            let went = dev.sent()[before..].iter().any(|p| p.len() == 8 && p[3] == 0xa4 && p[..3] == key);
            assert_eq!(went, works);
            if !works {
                assert_eq!(of(2).result.as_ref().err().map(String::as_str), Some(NOT_SENT_LOUD));
            }
            sim::uninstall();
        }
    }

    #[test]
    fn a_volume_turned_down_first_is_never_merged_away() {
        let st = DeviceSettings::new(DeviceKind::Mic, beacn_lib::version::VersionNumber(1, 3, 0, 0));
        let mut st = st;
        for (k, v) in [("headphones.level", -20.0), ("headphones.type", 0.0)] {
            let path = beacn_model::fetch_paths(st.kind, st.firmware).into_iter().find(|p| st.path_of(k).as_deref() == Some(p)).unwrap();
            st.values.insert(path, if k == "headphones.type" { "InEar".into() } else { v.into() });
        }
        let make = |key: &str, x: f64, seq: u64, after: &[u64]| Outgoing { after: after.to_vec(), ..change(&st, "a", key, x, seq) };
        let batch = vec![
            make("headphones.level", -44.0, 1, &[]),
            make("headphones.type", 1.0, 2, &[1]),
            make("headphones.level", -68.0, 3, &[]),
            make("headphones.type", 0.0, 4, &[3]),
            make("headphones.level", -30.0, 5, &[]),
            make("headphones.level", -20.0, 6, &[]),
        ];
        let seqs: Vec<u64> = newest_only(batch).iter().map(|o| o.seq).collect();
        assert_eq!(seqs, [1, 3, 4, 6]);
    }

    #[test]
    fn a_dial_turned_quickly_sends_only_where_it_ended() {
        let _t = sim_turn();
        let bus = sim::install();
        let dev = bus.plug(parse_sim_list("mic").remove(0));
        let (w, rx) = watch();
        let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
        let st = st.unwrap();
        let before = dev.sent().len();
        let batch: Vec<Outgoing> = (0..60).map(|i| change(&st, &d.id, "mic.gain", 3.0 + (i % 17) as f64, i + 1)).collect();
        let last = 3.0 + (59 % 17) as f64;
        w.write(batch);
        let (_, a) = next_sent(&rx);
        assert_eq!(a.len(), 1, "one answer for the newest value");
        assert_eq!(a[0].seq, 60);
        let sets = dev.sent()[before..].iter().filter(|p| p.len() == 8 && p[3] == 0xa4).count();
        assert_eq!(sets, 1);
        let key = beacn_model::checked_change(&st, "mic.gain", last).unwrap().message.to_beacn_key(st.firmware);
        let held = dev.register(key).unwrap();
        assert_eq!(held, beacn_model::read_bytes(&beacn_model::checked_change(&st, "mic.gain", last).unwrap().message, st.firmware));
        sim::uninstall();
    }

    #[test]
    fn a_device_that_keeps_its_old_value_says_so() {
        let _t = sim_turn();
        let bus = sim::install();
        let dev = bus.plug(parse_sim_list("studio").remove(0));
        let (w, rx) = watch();
        let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
        let st = st.unwrap();
        dev.set_faults(Faults { ignore_changes: true, ..Faults::default() });
        w.write(vec![change(&st, &d.id, "mic.gain", 50.0, 1), change(&st, &d.id, "deesser.amount", 30.0, 2)]);
        let (id, a) = next_sent(&rx);
        assert_eq!(id, d.id);
        assert_eq!(a.len(), 2);
        assert!(a.iter().all(|x| x.result.as_ref().err().map(String::as_str) == Some(NOT_KEPT)), "{a:?}");
        sim::uninstall();
    }

    #[test]
    fn changes_for_an_unplugged_or_busy_device_are_answered() {
        let _t = sim_turn();
        let bus = sim::install();
        let dev = bus.plug(parse_sim_list("mic").remove(0));
        let (w, rx) = watch();
        let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
        let st = st.unwrap();
        // Busy: another app opened it since it was read.
        dev.set_faults(Faults { busy: true, ..Faults::default() });
        w.write(vec![change(&st, &d.id, "mic.gain", 10.0, 1)]);
        let (_, a) = next_sent(&rx);
        assert_eq!(a[0].result.as_ref().err().map(String::as_str), Some(PROBLEM_BUSY));
        dev.set_faults(Faults::default());
        // Unplugged: the answer comes even though there's no device.
        dev.unplug();
        assert!(matches!(next_event(&rx), UsbEvent::Gone(id, _) if id == d.id));
        w.write(vec![change(&st, &d.id, "mic.gain", 11.0, 2)]);
        let (_, a) = next_sent(&rx);
        assert_eq!(a[0].result.as_ref().err().map(String::as_str), Some(NOT_SENT_GONE));
        // A device id that was never seen.
        w.write(vec![change(&st, "usb:9-9", "mic.gain", 11.0, 3)]);
        let (id, a) = next_sent(&rx);
        assert_eq!((id.as_str(), a[0].result.as_ref().err().map(String::as_str)), ("usb:9-9", Some(NOT_SENT_GONE)));
        sim::uninstall();
    }

    #[test]
    fn the_device_is_let_go_soon_after_the_last_change() {
        let _t = sim_turn();
        let bus = sim::install();
        let dev = bus.plug(parse_sim_list("mic").remove(0));
        let (w, rx) = watch();
        let (d, st) = found_with_settings(&until_settled(&rx)).remove(0);
        let st = st.unwrap();
        let opens = dev.opens();
        for i in 0..3 {
            w.write(vec![change(&st, &d.id, "mic.gain", 10.0 + i as f64, i + 1)]);
            next_sent(&rx);
        }
        assert_eq!(dev.opens(), opens + 1, "kept open while changes keep coming");
        assert!(dev.is_claimed());
        std::thread::sleep(KEEP_OPEN + Duration::from_secs(1));
        assert!(!dev.is_claimed(), "let go so other apps can use it");
        // Look again closes it first, then reads it fresh.
        w.write(vec![change(&st, &d.id, "mic.gain", 15.0, 9)]);
        next_sent(&rx);
        w.recheck();
        let again = found_with_settings(&until_settled(&rx));
        assert_eq!(again[0].1.as_ref().unwrap().read("mic.gain"), Some(15.0));
        assert!(again[0].0.problem.is_none(), "not busy with itself");
        sim::uninstall();
    }

    fn wait(what: &str, ok: impl Fn() -> bool) {
        let t = Instant::now();
        while !ok() {
            assert!(t.elapsed() < Duration::from_secs(12), "never happened: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_mix_stays_open_and_its_knobs_are_heard() {
        let _t = sim_turn();
        let bus = sim::install();
        let mix = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let create = bus.plug(SimSpec::new(DeviceType::BeacnMixCreate).firmware(beacn_lib::version::VersionNumber(1, 2, 1, 84)));
        let (w, rx) = watch();
        let devs = found(&until_settled(&rx));
        let id = |k| devs.iter().find(|d| d.kind == k).unwrap().id.clone();
        wait("both are awake", || mix.mix().button_brightness == 8 && create.mix().button_brightness == 8);
        std::thread::sleep(crate::mix_link::FIRST_TURNS);
        mix.turn(1, 2);
        assert_eq!(next_event(&rx), UsbEvent::Mix(id(DeviceKind::Mix), MixInput::Turn(1, 2)));
        create.button(beacn_lib::controller::Buttons::PageRight, true);
        assert_eq!(next_event(&rx), UsbEvent::Mix(id(DeviceKind::MixCreate), MixInput::Button(2, true)));

        // Look again doesn't open it a second time.
        let opens = mix.opens();
        w.recheck();
        let again = found(&until_settled(&rx));
        assert_eq!((again.len(), mix.opens()), (2, opens));
        assert!(again.iter().all(|d| d.problem.is_none() && !d.serial.is_empty()));

        drop(w);
        assert!(!mix.is_claimed() && !create.is_claimed(), "quitting lets go of them first");
        assert!(!mix.mix().screen_on && !mix.mix().locked_up);
        sim::uninstall();
    }

    #[test]
    fn a_mix_that_stops_answering_is_opened_again() {
        let _t = sim_turn();
        let bus = sim::install();
        let mix = bus.plug(SimSpec::new(DeviceType::BeacnMixCreate).firmware(beacn_lib::version::VersionNumber(1, 2, 1, 84)));
        let (_w, rx) = watch();
        until_settled(&rx);
        wait("awake", || mix.mix().button_brightness == 8);
        // It goes silent, and the library gives up on it.
        mix.set_faults(Faults { silent: true, ..Faults::default() });
        wait("the connection ends", || !mix.is_claimed());
        mix.set_faults(Faults::default());
        loop {
            // The first tries may still find it silent; one works.
            let UsbEvent::Found(d, _) = next_event(&rx) else { continue };
            if d.problem.is_none() {
                break;
            }
        }
        wait("open again", || mix.is_claimed());
        std::thread::sleep(crate::mix_link::FIRST_TURNS);
        mix.turn(0, 1);
        assert!(matches!(next_event(&rx), UsbEvent::Mix(_, MixInput::Turn(0, 1))));
        sim::uninstall();
    }

    #[test]
    fn a_mix_that_keeps_stopping_is_left_alone_until_looked_for() {
        let _t = sim_turn();
        let bus = sim::install();
        let mix = bus.plug(
            SimSpec::new(DeviceType::BeacnMixCreate)
                .firmware(beacn_lib::version::VersionNumber(1, 2, 1, 84))
                .faults(Faults { input_fails: true, ..Faults::default() }),
        );
        let (w, rx) = watch();
        let until_problem = Instant::now();
        loop {
            let ev = rx.recv_timeout(Duration::from_secs(20)).expect("an answer in the end");
            if let UsbEvent::Found(d, _) = ev
                && d.problem.as_deref() == Some(PROBLEM_KEEPS_STOPPING)
            {
                break;
            }
            assert!(until_problem.elapsed() < Duration::from_secs(40), "never gave up");
        }
        let opens = mix.opens();
        assert_eq!(opens as u32, 1 + MIX_TRIES);
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(mix.opens(), opens, "left alone");
        assert!(!mix.is_claimed() && !mix.mix().locked_up);
        mix.set_faults(Faults::default());
        w.recheck();
        wait("Look again opens it", || mix.is_claimed());
        sim::uninstall();
    }

    #[test]
    fn a_busy_mix_says_so_and_look_again_opens_it() {
        let _t = sim_turn();
        let bus = sim::install();
        let mix = bus.plug(SimSpec::new(DeviceType::BeacnMix).faults(Faults { busy: true, ..Faults::default() }));
        let (w, rx) = watch();
        assert_eq!(found(&until_settled(&rx))[0].problem.as_deref(), Some(PROBLEM_BUSY));
        mix.set_faults(Faults::default());
        w.recheck();
        assert!(found(&until_settled(&rx))[0].problem.is_none());
        assert!(mix.is_claimed());
        sim::uninstall();
    }

    #[test]
    fn a_firmware_backup_gets_the_mix_and_gives_it_back() {
        let _t = sim_turn();
        let bus = sim::install();
        let mix = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let (_w, rx) = watch();
        until_settled(&rx);
        assert!(mix.is_claimed());
        let flag = crate::firmware_switch::ModeFlag::take().expect("no backup is running");
        assert!(!mix.is_claimed(), "let go of before the backup starts");
        std::thread::sleep(Duration::from_millis(800));
        assert!(!mix.is_claimed(), "and left alone while it runs");
        drop(flag);
        wait("open again afterwards", || mix.is_claimed());
        assert!(!mix.mix().locked_up);
        sim::uninstall();
    }

    #[test]
    fn stopping_the_watcher_is_quick_and_clean() {
        let _t = sim_turn();
        let bus = sim::install();
        bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let (w, rx) = watch();
        until_settled(&rx);
        assert!(w.running());
        let started = std::time::Instant::now();
        drop(w);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(UsbEvent::Stopped));
        sim::uninstall();
    }

    #[test]
    fn the_sim_list_is_read_carefully() {
        let specs = parse_sim_list(" mic , studio:busy,mic,nonsense, mixcreate:what,all");
        let kinds: Vec<_> = specs.iter().map(|s| (s.kind, s.serial.clone())).collect();
        assert_eq!(kinds.len(), 8);
        assert_eq!(kinds[0], (DeviceType::BeacnMic, "SIMMIC0001".into()));
        assert_eq!(kinds[2], (DeviceType::BeacnMic, "SIMMIC0002".into()), "two of the same model get different serials");
        assert!(specs[1].faults.busy);
        assert_eq!(specs[3].faults, Faults::default(), "an unknown fault is ignored");
        assert!(parse_sim_list("").is_empty());
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! "Test with a PC somewhere else": Lantern Audio's side of the Link test.
//!
//! While the user has it turned on (demo mode, Link page), this copy listens
//! on UDP port 47800 for the Lantern Link test app on another PC: at home,
//! or in another home over the internet. For the second, the home router is
//! asked (UPnP) to let that one port through to this PC, only while the
//! listener is on; the way in closes again when it's turned off, and by
//! itself within an hour if Lantern Audio stops without tidying up. If the
//! router can't do that, the page shows the steps to do it by hand.
//!
//! The test app shows a pairing code, the user types it here, and this copy
//! sends a test sound (tones, music, or left-then-right). The test app
//! reports back what it hears, and the page shows that.
//!
//! Only test sounds go out; nothing from the PC's real sound. The link is
//! locked with keys (crates/lantern-lock: SPAKE2 for the code, Noise for the
//! keys and every packet). This install's secret key is kept in the user's
//! config folder, readable by them only, and never logged or reported. If
//! the lock can't be set up, Link doesn't start at all: it never falls back
//! to an unlocked connection.

use crate::link_api::*;
use crate::link_udp::UdpLink;
use lantern_link::net::{self, LINK_PORT};
use lantern_link::test_sound::{Pacer, Sound};
use serde_json::json;
use lantern_link::upnp;
use lantern_lock::NoiseLock;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The name other PCs see. Deliberately not the PC's own name, which can
/// hold a person's name.
pub const NET_NAME: &str = "Lantern Audio";

struct NetState {
    link: UdpLink,
    /// The home-network switch: lock the sound too (on by default). The
    /// pairing, the keys and every message stay locked either way.
    lock_sound: bool,
    /// A privacy-safe bug report for the last thing that went wrong, if any.
    report: String,
    sound: Sound,
    sending: bool,
    pacer: Option<Pacer>,
    /// The next block number to send, kept when the sound is switched or
    /// paused so the other PC never sees the numbers go back.
    next_seq: u32,
    /// A PC that asked to pair and shows a code to type here.
    asked: Option<LinkId>,
    paired: Option<LinkId>,
    /// A code this copy shows (when it started the pairing).
    showing: Option<String>,
    note: String,
    /// Packets from a copy of another version of Lantern Link so far, and
    /// when the last new one came (the page says so for a while, so the
    /// warning goes once the other side is updated).
    other_version: (u64, Option<Instant>),
}

/// How long the page says another version was heard from (30 s).
const OTHER_VERSION_SHOWN: Duration = Duration::from_secs(30);

fn stats_json(s: &LinkStats) -> serde_json::Value {
    let r = |x: f64| (x * 10.0).round() / 10.0;
    json!({ "received": s.received, "played": s.played, "lost": s.lost, "late": s.late, "underruns": s.underruns,
            "trimmed": s.trimmed, "delayAvg": r(s.delay_ms_avg), "delayMax": r(s.delay_ms_max),
            "roundTrip": r(s.round_trip_ms), "buffer": r(s.buffer_ms) })
}

/// Where to look for the home router.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RouterLook {
    /// Ask the routers on the home network (the normal case).
    Home,
    /// Ask this address only (a pretend router in tests).
    At(SocketAddr),
    /// Don't ask any router.
    Off,
}

/// How long the router keeps the way in open before it needs asking again.
/// If Lantern Audio stops without closing it, it closes by itself then.
const LEASE_S: u32 = 3600;
/// How often the way in is asked for again while the listener is on.
const RENEW: Duration = Duration::from_secs(1800);

/// What the router said, for the page.
#[derive(Debug, Clone, PartialEq)]
struct RouterInfo {
    /// looking, open, shared, taken, none, off
    state: &'static str,
    /// The address on the internet, when the router said it.
    outside: String,
    /// The router's own refusal, for the steps by hand.
    why: String,
    /// The way in has no time limit (the router only takes those).
    no_limit: bool,
}

impl RouterInfo {
    fn new(state: &'static str) -> RouterInfo {
        RouterInfo { state, outside: String::new(), why: String::new(), no_limit: false }
    }
}

/// The newest listener for each port. A listener that was turned off only
/// closes the way in if no newer one has started since (turning the switch
/// off and on quickly mustn't leave the new one shut out).
static NEWEST: Mutex<Vec<(u16, u64)>> = Mutex::new(Vec::new());
static NEXT_TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn newest(port: u16) -> u64 {
    NEWEST.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(p, _)| *p == port).map_or(0, |(_, t)| *t)
}

/// Ask the router to open `port`, keep it open until `stop`, then close it.
/// Runs on its own thread, so a slow router never holds up the window.
fn router_thread(look: RouterLook, port: u16, info: Arc<Mutex<RouterInfo>>, stop: Arc<AtomicBool>) {
    let turn = NEXT_TURN.fetch_add(1, Ordering::Relaxed);
    {
        let mut n = NEWEST.lock().unwrap_or_else(|e| e.into_inner());
        n.retain(|(p, _)| *p != port);
        n.push((port, turn));
    }
    let set = |f: &dyn Fn(&mut RouterInfo)| {
        let mut i = info.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut i);
    };
    let found = match look {
        RouterLook::Off => {
            set(&|i| *i = RouterInfo::new("off"));
            return;
        }
        RouterLook::Home => upnp::find_router(Duration::from_secs(3)),
        RouterLook::At(a) => upnp::find_router_at(a, Duration::from_secs(3)),
    };
    let router = match found {
        Ok(r) => r,
        Err(_) => {
            set(&|i| *i = RouterInfo::new("none"));
            return;
        }
    };
    let outside = router.external_ip().ok();
    if let Some(ip) = outside
        && upnp::shared_address(ip)
    {
        // Nobody outside can reach this address, so nothing is opened.
        set(&|i| *i = RouterInfo::new("shared"));
        return;
    }
    let outside_text = outside.map(|ip| ip.to_string()).unwrap_or_default();
    let mut opened = false;
    let mut last_ask: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        if last_ask.is_none_or(|t| t.elapsed() >= RENEW) {
            last_ask = Some(Instant::now());
            match router.open(port, LEASE_S) {
                Ok(lease) => {
                    opened = true;
                    let o = outside_text.clone();
                    set(&|i| *i = RouterInfo { state: "open", outside: o.clone(), why: String::new(), no_limit: lease == 0 });
                }
                Err(upnp::UpnpError::PortTaken) => {
                    let o = outside_text.clone();
                    set(&|i| *i = RouterInfo { state: "taken", outside: o.clone(), why: String::new(), no_limit: false });
                    return;
                }
                Err(e) if !opened => {
                    let (o, why) = (outside_text.clone(), e.to_string());
                    set(&|i| *i = RouterInfo { state: "none", outside: o.clone(), why: why.clone(), no_limit: false });
                    return;
                }
                // A renewal that fails leaves the old way in (it lasts an hour).
                Err(_) => {}
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if opened && newest(port) == turn {
        let _ = router.close(port);
    }
}

/// A paired test app that hasn't been heard from for this long has gone
/// (paired PCs ping four times a second), for example its window was closed.
/// Long enough to ride out a network change or a router restarting;
/// closing the test app's window tells this PC straight away anyway.
const GONE_US: u64 = 30_000_000;

/// Where this install's Link key is kept: next to the settings file.
pub fn key_path() -> Option<PathBuf> {
    crate::app_settings::settings_path().map(|p| p.with_file_name("link-key"))
}

/// Link couldn't set up its lock.
pub struct LockFailure {
    /// What happened, in plain words.
    pub plain: String,
    /// A privacy-safe bug report (see `failure_report`).
    pub report: String,
}

/// This install's lock: the saved key, or a new one saved for next time.
/// Tests get a fresh key each time and never touch the user's files.
pub fn app_lock() -> Result<NoiseLock, LockFailure> {
    let fail = |step: &str, kind: &str| LockFailure {
        plain: "Link couldn't set up its lock (the part that keeps the sound private), so it won't connect. Nothing was sent. \
                You can copy the details below for a bug report."
            .into(),
        report: failure_report(step, kind, None),
    };
    if cfg!(test) {
        return NoiseLock::generate().map_err(|_| fail("making the key", "no random numbers"));
    }
    let path = key_path().ok_or_else(|| fail("finding the key file", "no home folder"))?;
    lantern_lock::key_file::load_or_make(&path).map_err(|e| {
        let kind = match e.kind() {
            std::io::ErrorKind::InvalidData => "key file damaged",
            std::io::ErrorKind::PermissionDenied => "key file not readable",
            std::io::ErrorKind::NotFound => "config folder missing",
            _ => "key file couldn't be read or saved",
        };
        fail("loading the key", kind)
    })
}

/// The system's name and version, like "Linux Mint 22.1" or "SteamOS".
fn system_name() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
        .filter(|v| !v.is_empty() && v.len() < 80 && v.chars().all(|c| c.is_ascii_graphic() || c == ' '))
        .unwrap_or_else(|| "Linux (unknown)".into())
}

/// A bug report for a Link problem that's safe to post anywhere: the app
/// and system versions, the step that failed, the kind of error, the lock's
/// library versions and packet counts. Never addresses, keys, codes, PC
/// names or ids.
pub fn failure_report(step: &str, kind: &str, totals: Option<&LinkTotals>) -> String {
    let mut t = format!(
        "Lantern Audio {} on {}\nLink step: {step}\nWhat went wrong: {kind}\nLock: {}\n",
        crate::version_text(),
        system_name(),
        lantern_lock::ABOUT
    );
    if let Some(c) = totals {
        t.push_str(&format!("Packets: {} refused, {} from outside allowed networks, {} unreadable\n", c.refused, c.outside, c.malformed));
    }
    t
}

impl NetState {
    /// Stop the test with the paired PC: stop sending and tell it.
    fn end_pairing(&mut self) {
        if let Some(old) = self.paired.take() {
            let _ = self.link.forget(old);
        }
        self.sending = false;
        self.pacer = None;
        self.next_seq = 0;
    }

    /// Stop sending for now, remembering where the numbers got to.
    fn pause_sound(&mut self) {
        if let Some(p) = self.pacer.take() {
            self.next_seq = p.sent();
        }
    }

    fn tick(&mut self) {
        for ev in self.link.poll() {
            match ev {
                LinkEvent::Found(_) => {
                    // The page says what was found; only stale notes go.
                    if self.paired.is_none() && self.asked.is_none() {
                        self.note = String::new();
                    }
                }
                LinkEvent::PairingAsked(id) => {
                    // One at a time: the code being typed is for the PC named
                    // on the page. Another one's ask counts once that's over.
                    if self.asked.is_some_and(|a| a != id) {
                        self.link.put_off(id);
                        continue;
                    }
                    self.asked = Some(id);
                    self.showing = None;
                    self.note = if self.paired.is_some() {
                        "Another PC wants to pair. Only type its code if you expect it; the test that's running stops if you do.".into()
                    } else {
                        "It wants to pair: type the code it shows.".into()
                    };
                }
                LinkEvent::Paired(id) => {
                    self.report.clear();
                    // One test at a time: a new pairing ends the old one.
                    if self.paired.is_some_and(|old| old != id) {
                        self.end_pairing();
                    }
                    self.paired = Some(id);
                    self.asked = None;
                    self.showing = None;
                    // The test sound starts by itself once paired, so the
                    // other PC hears something straight away (owner's test,
                    // Dec 16 2026: an off switch read as "no sound").
                    self.sending = true;
                    self.note = "Paired. The test sound is going to the other PC now.".into();
                }
                LinkEvent::PairingFailed(id) => {
                    // The code shown here is used up too.
                    let shown = self.showing.is_some() && !self.link.peers().iter().any(|p| matches!(p.state, PeerState::ShowingCode { .. }));
                    if self.asked == Some(id) || shown {
                        self.asked = None;
                        self.showing = None;
                        self.note = "Pairing stopped: the code didn't match, or it ran out. A code is good for one try, so start pairing again to get a new one.".into();
                        self.report = failure_report("pairing", "pairing stopped before the keys were swapped", Some(&self.link.totals()));
                    }
                }
                LinkEvent::Forgotten(id) => {
                    if self.paired == Some(id) {
                        self.paired = None;
                        self.sending = false;
                        self.pacer = None;
                        self.next_seq = 0;
                        self.note = "The other PC ended the test.".into();
                    }
                }
            }
        }
        if let Some(id) = self.paired
            && self.link.quiet_us(id).is_some_and(|q| q > GONE_US)
        {
            self.end_pairing();
            self.note = "The test app stopped answering for 30 seconds (its window was closed, or the network dropped), so the test has ended.".into();
            self.report = failure_report("sending sound", "the other PC stopped answering", Some(&self.link.totals()));
        }
        match (self.sending, self.paired) {
            (true, Some(id)) => {
                let now = self.link.clock();
                let (sound, first) = (self.sound, self.next_seq);
                let p = self.pacer.get_or_insert_with(|| Pacer::continuing(sound, now, first));
                for b in p.due(now) {
                    let _ = self.link.send(id, &b);
                }
            }
            _ => self.pause_sound(),
        }
        let ov = self.link.totals().other_version;
        if ov != self.other_version.0 {
            self.other_version = (ov, Some(Instant::now()));
        }
    }

    fn snapshot(&self) -> serde_json::Value {
        let home = net::home_address();
        let peers: Vec<_> = self
            .link
            .peers()
            .into_iter()
            // A PC that went quiet (the test app was closed) drops off the
            // page, so it doesn't keep saying it was found.
            .filter(|p| p.state == PeerState::Paired || self.link.quiet_us(p.id).is_some_and(|q| q < GONE_US))
            .map(|p| {
                let kind = self.link.peer_addr(p.id).map(|a| net::kind(a.ip()));
                json!({ "name": p.name, "address": p.address,
                        "network": kind.map(|k| k.label()).unwrap_or(""),
                        "overInternet": kind.is_some_and(|k| k.over_internet()),
                        "paired": p.state == PeerState::Paired })
            })
            .collect();
        let paired = self.paired.and_then(|id| self.link.peer(id));
        let paired_addr = self.paired.and_then(|id| self.link.peer_addr(id));
        let over = paired_addr.is_some_and(|a| net::kind(a.ip()).over_internet());
        json!({
            "on": true,
            "port": LINK_PORT,
            "home": home.map(|a| a.to_string()).unwrap_or_default(),
            "peers": peers,
            "asked": self.asked.is_some(),
            "askedName": self.asked.and_then(|id| self.link.peer(id)).map(|p| p.name).unwrap_or_default(),
            // Where the ask came from, so a pairing from an unexpected PC stands out.
            "askedFrom": self.asked.and_then(|id| self.link.peer_addr(id)).map(|a| format!("{} ({})", a.ip(), net::kind(a.ip()).label())).unwrap_or_default(),
            "showing": self.showing.clone().unwrap_or_default(),
            "paired": paired.is_some(),
            "pairedName": paired.map(|p| p.name).unwrap_or_default(),
            "pairedFrom": paired_addr.map(|a| format!("{} ({})", a.ip(), net::kind(a.ip()).label())).unwrap_or_default(),
            "overInternet": over,
            "sending": self.sending && self.paired.is_some(),
            "sound": self.sound.key(),
            "sent": self.pacer.as_ref().map(|p| p.sent()).unwrap_or(0),
            "remote": self.paired.and_then(|id| self.link.remote_stats(id)).map(|s| stats_json(&s)),
            "roundTrip": self.paired.map(|id| (self.link.stats(id).round_trip_ms * 10.0).round() / 10.0).unwrap_or(0.0),
            "outside": self.link.totals().outside,
            // A copy of another version of Lantern Link spoke lately.
            "otherVersion": self.other_version.1.is_some_and(|t| t.elapsed() < OTHER_VERSION_SHOWN),
            "note": self.note,
            "report": self.report,
            "lockReal": self.link.lock_is_real(),
            "lockSound": self.lock_sound,
            // Whether the sound to the paired PC is locked right now: false
            // only when both PCs have the home switch off and they're at home.
            "soundLocked": self.paired.and_then(|id| self.link.sound_locked(id)).unwrap_or(true),
        })
    }
}

/// The running test listener: the copy and the thread that runs it.
pub struct LinkNet {
    state: Arc<Mutex<NetState>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    router: Arc<Mutex<RouterInfo>>,
    /// Says when the router thread has closed the way in.
    router_done: Option<Receiver<()>>,
}

impl LinkNet {
    /// Listen on Link's port on every network this PC is on, and ask the
    /// home router to let the test app in from the internet. `port` is
    /// `LINK_PORT` except in tests.
    pub fn start(port: u16, router: RouterLook) -> Result<LinkNet, LinkError> {
        let lock = app_lock().map_err(|f| LinkError::Io(f.plain))?;
        Self::start_locked(port, router, lock, |_| {})
    }

    /// Start with this lock (from `app_lock`).
    pub fn start_locked(port: u16, router: RouterLook, lock: NoiseLock, setup: impl FnOnce(&mut UdpLink)) -> Result<LinkNet, LinkError> {
        let link = UdpLink::with_lock(NET_NAME, &format!("0.0.0.0:{port}"), Box::new(lock)).map_err(|e| match e {
            LinkError::Io(m) if m.contains("in use") => {
                LinkError::Io(format!("Port {port} is already in use. Is the Lantern Link app or another copy of Lantern Audio open on this PC?"))
            }
            other => other,
        })?;
        let mut link = link;
        // The test app may be in another home.
        link.set_allow_internet(true);
        // This side only sends the test sound: it tells paired PCs to send
        // it nothing.
        link.only_wanted_sound();
        setup(&mut link);
        let state = Arc::new(Mutex::new(NetState {
            link,
            lock_sound: true,
            report: String::new(),
            sound: Sound::Music,
            sending: false,
            pacer: None,
            next_seq: 0,
            asked: None,
            paired: None,
            showing: None,
            note: String::new(),
            other_version: (0, None),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sp) = (state.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("lantern-link-net".into())
            .spawn(move || {
                while !sp.load(Ordering::Relaxed) {
                    if let Ok(mut s) = st.lock() {
                        s.tick();
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
            .map_err(|e| LinkError::Io(e.to_string()))?;
        let info = Arc::new(Mutex::new(RouterInfo::new(if router == RouterLook::Off { "off" } else { "looking" })));
        let (done_tx, done_rx) = channel();
        let (i, sp) = (info.clone(), stop.clone());
        let started = std::thread::Builder::new().name("lantern-link-router".into()).spawn(move || {
            router_thread(router, port, i, sp);
            let _ = done_tx.send(());
        });
        let router_done = started.is_ok().then_some(done_rx);
        Ok(LinkNet { state, stop, thread: Some(thread), router: info, router_done })
    }

    fn with<T>(&self, f: impl FnOnce(&mut NetState) -> T) -> T {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s)
    }

    /// Say hello to a PC by the address the user typed. A name (rather
    /// than numbers) is looked up in the background, so the window never
    /// waits on it.
    pub fn connect(&self, address: &str) -> Result<(), LinkError> {
        let text = address.trim().to_string();
        let numeric = text.parse::<std::net::SocketAddr>().is_ok() || text.parse::<std::net::IpAddr>().is_ok();
        if numeric {
            let addr = net::parse_address_any(&text).map_err(LinkError::Io)?;
            return self.with(|s| {
                s.link.introduce(&addr.to_string())?;
                s.note = format!("Looking for the test app at {text}...");
                Ok(())
            });
        }
        if text.is_empty() {
            return Err(LinkError::Io("No address typed.".into()));
        }
        self.with(|s| s.note = format!("Looking up \"{text}\"…"));
        // Held weakly, so a slow lookup never keeps the port open after
        // "Let the test app connect" is turned off.
        let state = Arc::downgrade(&self.state);
        std::thread::spawn(move || {
            let found = net::parse_address_any(&text);
            let Some(state) = state.upgrade() else { return };
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            match found.map(|a| s.link.introduce(&a.to_string())) {
                Ok(Ok(())) => s.note = format!("Looking for the test app at {text}..."),
                Ok(Err(e)) => s.note = e.plain(),
                Err(why) => s.note = why,
            }
        });
        Ok(())
    }

    /// Start pairing with the first PC found; returns the code to read out.
    pub fn start_pairing(&self) -> Result<String, LinkError> {
        self.with(|s| {
            let peer = s.link.peers().into_iter().find(|p| p.state != PeerState::Paired).ok_or(LinkError::UnknownPeer)?;
            let code = s.link.start_pairing(peer.id)?;
            s.showing = Some(code.clone());
            s.asked = None;
            s.note = "Type this code on the other PC.".into();
            Ok(code)
        })
    }

    /// Type the code the other PC shows.
    pub fn enter_code(&self, code: &str) -> Result<(), LinkError> {
        self.with(|s| {
            let id = s.asked.ok_or(LinkError::NoPairingStarted)?;
            let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() != 6 {
                return Err(LinkError::Io("Type all 6 digits of the code.".into()));
            }
            s.link.enter_code(id, &digits)
        })
    }

    /// "Not now" to the PC that asks to pair. A running test goes on.
    pub fn turn_down(&self) {
        self.with(|s| {
            if let Some(id) = s.asked.take() {
                s.link.turn_down(id);
                s.note.clear();
            }
        })
    }

    /// The codes typed here lately, for the Link that starts after this one.
    pub fn used_codes(&self) -> Vec<String> {
        self.with(|s| s.link.used_codes())
    }

    pub fn set_sound(&self, key: &str) {
        self.with(|s| {
            if let Some(snd) = Sound::from_key(key) {
                s.sound = snd;
                // The new sound starts at once; its block numbers carry on.
                s.pause_sound();
            }
        })
    }

    pub fn set_sending(&self, on: bool) {
        self.with(|s| s.sending = on)
    }

    /// The home-network switch. Off lets the sound go unlocked to a paired
    /// PC on the home network, and only if that PC's switch is off too.
    pub fn set_lock_sound(&self, on: bool) {
        self.with(|s| {
            s.lock_sound = on;
            s.link.set_lock_sound(on);
        })
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let mut snap = self.with(|s| s.snapshot());
        let r = self.router.lock().unwrap_or_else(|e| e.into_inner()).clone();
        snap["router"] = json!({ "state": r.state, "outside": r.outside, "why": r.why, "noLimit": r.no_limit });
        snap
    }
}

impl Drop for LinkNet {
    fn drop(&mut self) {
        // Tell every PC that's paired or pairing that the test is over, then stop.
        self.with(|s| {
            let ids: Vec<LinkId> = s.link.peers().into_iter().filter(|p| p.state != PeerState::Found).map(|p| p.id).collect();
            for id in ids {
                let _ = s.link.forget(id);
            }
        });
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        // Give the router a moment to close the way in. A router that
        // doesn't answer isn't waited for; the way in closes by itself
        // within the hour anyway.
        if let Some(done) = self.router_done.take() {
            let _ = done.recv_timeout(Duration::from_millis(1500));
        }
    }
}

/// `lantern-audio link-listen`: run the listener with no window, for the
/// developers' end-to-end tests with the test app. Prints the last snapshot.
pub fn listen_for_tests(port: u16, sound: &str, code_file: &str, seconds: u64) -> anyhow::Result<()> {
    if Sound::from_key(sound).is_none() {
        anyhow::bail!("unknown sound {sound:?}: use tones, music or leftright");
    }
    if code_file.is_empty() {
        anyhow::bail!("no code file given: link-listen <port> <sound> <code-file> <seconds>");
    }
    let net = LinkNet::start(port, RouterLook::Off).map_err(|e| anyhow::anyhow!("{}", e.plain()))?;
    net.set_sound(sound);
    println!("Listening on port {port}");
    let mut last_code = String::new();
    let start = std::time::Instant::now();
    let mut typed = false;
    while start.elapsed() < Duration::from_secs(seconds) {
        let s = net.snapshot();
        // Type the code the test app wrote to the file (again if it shows
        // a new one, for example after the old one ran out).
        if s["asked"] == true
            && let Ok(c) = std::fs::read_to_string(code_file)
            && !c.trim().is_empty()
            && c.trim() != last_code
        {
            last_code = c.trim().to_string();
            match net.enter_code(&last_code) {
                Ok(()) => typed = true,
                Err(e) => println!("Couldn't type the code from {code_file}: {}", e.plain()),
            }
        }
        if s["paired"] == true && s["sending"] == false && typed {
            println!("Paired with {}; sending {sound}", s["pairedName"].as_str().unwrap_or("?"));
            net.set_sending(true);
        }
        if typed && s["paired"] == false && s["note"].as_str().unwrap_or("").contains("ended") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut snap = net.snapshot();
    snap["port"] = port.into();
    println!("{}", serde_json::to_string_pretty(&snap)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lantern_link::test_sound::identify;
    use std::net::IpAddr;

    /// A copy with the real lock, as the test app and other copies have.
    fn real(name: &str, bind: &str) -> UdpLink {
        UdpLink::with_lock(name, bind, Box::new(NoiseLock::generate().unwrap())).unwrap()
    }

    /// The warning about another version goes once that copy has been
    /// quiet for a while (say it was updated), instead of staying for good.
    #[test]
    fn the_other_version_warning_goes_after_a_while() {
        let net = LinkNet::start_locked(0, RouterLook::Off, NoiseLock::generate().unwrap(), |_| {}).unwrap();
        let port: u16 = net.with(|s| s.link.address()).rsplit(':').next().unwrap().parse().unwrap();
        assert_eq!(net.snapshot()["otherVersion"], false);
        let other = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut hello = b"LLNK".to_vec();
        hello.extend_from_slice(&[99, 1]);
        hello.extend_from_slice(&[3u8; 16]);
        hello.push(6);
        hello.extend_from_slice(b"Old PC");
        let mut seen = false;
        for _ in 0..400 {
            let _ = other.send_to(&hello, ("127.0.0.1", port));
            std::thread::sleep(Duration::from_millis(5));
            if net.snapshot()["otherVersion"] == true {
                seen = true;
                break;
            }
        }
        assert!(seen, "the other version is said");
        // 31 s later with nothing new from it: the warning has gone.
        std::thread::sleep(Duration::from_millis(100));
        net.with(|s| s.other_version.1 = Instant::now().checked_sub(Duration::from_secs(31)));
        assert_eq!(net.snapshot()["otherVersion"], false);
    }

    /// A test app that was found and then closed drops off the page, so
    /// it doesn't keep saying "Found ... Waiting for it to ask to pair".
    #[test]
    fn a_test_app_that_went_away_drops_off_the_page() {
        let net = LinkNet::start_locked(0, RouterLook::Off, NoiseLock::generate().unwrap(), |_| {}).unwrap();
        let port: u16 = net.with(|s| s.link.address()).rsplit(':').next().unwrap().parse().unwrap();
        {
            let mut app = real("Link test app", "127.0.0.1:0");
            app.introduce(&format!("127.0.0.1:{port}")).unwrap();
            let s = wait(&net, &mut app, |s, _| s["peers"].as_array().unwrap().len() == 1);
            assert_eq!(s["peers"][0]["name"], "Link test app");
        }
        // The app was closed; GONE_US later it has gone from the page.
        net.with(|s| s.link.clock_skew_us = GONE_US as i64 + 1_000_000);
        assert_eq!(net.snapshot()["peers"].as_array().unwrap().len(), 0, "{}", net.snapshot());
    }

    /// The listener only sends: it tells the test app to send it nothing.
    #[test]
    fn the_listener_asks_for_no_sound() {
        let net = LinkNet::start_locked(0, RouterLook::Off, NoiseLock::generate().unwrap(), |_| {}).unwrap();
        let port: u16 = net.with(|s| s.link.address()).rsplit(':').next().unwrap().parse().unwrap();
        let mut app = real("Link test app", "127.0.0.1:0");
        app.introduce(&format!("127.0.0.1:{port}")).unwrap();
        wait(&net, &mut app, |s, _| s["peers"].as_array().unwrap().len() == 1);
        let lantern = app.peers().into_iter().find(|p| p.name == NET_NAME).unwrap().id;
        let code = app.start_pairing(lantern).unwrap();
        wait(&net, &mut app, |s, _| s["asked"] == true);
        net.enter_code(&code).unwrap();
        wait(&net, &mut app, |s, app| s["paired"] == true && app.peer(lantern).is_some_and(|p| p.state == PeerState::Paired));
        // Pings go both ways; the app hears it may send nothing.
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(600) {
            app.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.peer_wants_sound(lantern));
    }

    fn wait(net: &LinkNet, other: &mut UdpLink, mut cond: impl FnMut(&serde_json::Value, &mut UdpLink) -> bool) -> serde_json::Value {
        for _ in 0..800 {
            other.poll();
            let s = net.snapshot();
            if cond(&s, other) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out: {}", net.snapshot());
    }

    /// A second PC that asks while one is being answered waits its turn, so
    /// a code never goes to another PC than the one the page names; "Not
    /// now" lets the next one ask. A wrong code ends that pairing.
    #[test]
    fn one_ask_at_a_time_and_a_code_is_good_for_one_try() {
        let net = LinkNet::start_locked(0, RouterLook::Off, NoiseLock::generate().unwrap(), |_| {}).unwrap();
        let port: u16 = net.with(|s| s.link.address()).rsplit(':').next().unwrap().parse().unwrap();
        let mut first = real("First", "127.0.0.1:0");
        let mut second = real("Second", "127.0.0.1:0");
        for app in [&mut first, &mut second] {
            app.introduce(&format!("127.0.0.1:{port}")).unwrap();
            wait(&net, app, |_, app| !app.peers().is_empty());
        }
        let lantern = first.peers()[0].id;
        let code = first.start_pairing(lantern).unwrap();
        wait(&net, &mut first, |s, _| s["askedName"] == "First");
        second.start_pairing(lantern).unwrap();
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(1500) {
            first.poll();
            second.poll();
            assert_eq!(net.snapshot()["askedName"], "First");
            std::thread::sleep(Duration::from_millis(5));
        }
        net.enter_code(if code == "000000" { "111111" } else { "000000" }).unwrap();
        wait(&net, &mut first, |s, _| s["askedName"] != "First" && s["paired"] == false);
        // Now the second one's ask is told.
        wait(&net, &mut second, |s, _| s["askedName"] == "Second");
        assert_eq!(net.enter_code(if code == "000000" { "111111" } else { "000000" }), Err(LinkError::CodeUsed));
        net.turn_down();
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(1500) {
            second.poll();
            assert_eq!(net.snapshot()["asked"], false, "\"Not now\" holds");
            std::thread::sleep(Duration::from_millis(5));
        }
        // A new code from the first one works.
        let code = first.start_pairing(lantern).unwrap();
        wait(&net, &mut first, |s, _| s["askedName"] == "First");
        net.enter_code(&code).unwrap();
        wait(&net, &mut first, |s, _| s["paired"] == true);
    }

    /// The code shown here goes off the page once it's used up.
    #[test]
    fn a_shown_code_goes_once_it_was_typed_wrong() {
        let net = LinkNet::start_locked(0, RouterLook::Off, NoiseLock::generate().unwrap(), |_| {}).unwrap();
        let port: u16 = net.with(|s| s.link.address()).rsplit(':').next().unwrap().parse().unwrap();
        let mut app = real("Link test app", "127.0.0.1:0");
        app.introduce(&format!("127.0.0.1:{port}")).unwrap();
        wait(&net, &mut app, |s, app| s["peers"].as_array().unwrap().len() == 1 && !app.peers().is_empty());
        let code = net.start_pairing().unwrap();
        let lantern = app.peers()[0].id;
        wait(&net, &mut app, |_, app| app.peer(lantern).is_some_and(|p| p.state == PeerState::WaitingForCode));
        app.enter_code(lantern, if code == "000000" { "111111" } else { "000000" }).unwrap();
        let s = wait(&net, &mut app, |s, _| s["showing"] == "");
        assert!(s["note"].as_str().unwrap().contains("didn't match"), "{s}");
    }

    #[test]
    fn a_test_app_pairs_and_hears_the_chosen_sound() {
        let net = LinkNet::start(47861, RouterLook::Off).unwrap();
        // The test app, as it does: says hello by address, then shows a code.
        let mut app = real("Link test app", "127.0.0.1:0");
        app.introduce("127.0.0.1:47861").unwrap();
        let mut lantern = None;
        for _ in 0..400 {
            for ev in app.poll() {
                if let LinkEvent::Found(p) = ev {
                    lantern = Some(p.id);
                }
            }
            if lantern.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let lantern = lantern.expect("found Lantern Audio");
        assert_eq!(app.peer(lantern).unwrap().name, NET_NAME);
        let code = app.start_pairing(lantern).unwrap();
        wait(&net, &mut app, |s, _| s["asked"] == true);
        // The screen says where the ask came from.
        let from = net.snapshot()["askedFrom"].as_str().unwrap().to_string();
        assert!(from.starts_with("127.0.0.1") && from.contains("this PC"), "{from}");
        assert!(net.enter_code("000000").is_ok());
        wait(&net, &mut app, |s, _| s["note"].as_str().unwrap().contains("didn't match"));
        assert_eq!(net.enter_code(&code), Err(LinkError::NoPairingStarted), "that code is used up");
        let code = app.start_pairing(lantern).unwrap();
        wait(&net, &mut app, |s, _| s["asked"] == true);
        net.enter_code(&format!("{} {}", &code[..3], &code[3..])).unwrap();
        let s = wait(&net, &mut app, |s, _| s["paired"] == true);
        // The test sound starts by itself once paired (music at first).
        assert_eq!(s["sending"], true);
        assert!(s["note"].as_str().unwrap().contains("test sound is going"));
        net.set_sound("leftright");
        // The app plays what arrives: once the chosen sound comes, every
        // loud block after it is that sound.
        let mut heard = 0;
        for _ in 0..600 {
            app.poll();
            while let Some(b) = app.play(lantern, app.clock()) {
                if b.sent_us != 0 && b.peaks().0 + b.peaks().1 > 0.01 {
                    let which = identify(&b);
                    if heard == 0 && which == Some(Sound::Music) {
                        continue;
                    }
                    assert_eq!(which, Some(Sound::LeftRight));
                    heard += 1;
                }
            }
            if heard > 100 {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        assert!(heard > 100, "heard {heard}");
        // The app's report comes back and shows on the page.
        let s = wait(&net, &mut app, |s, _| s["remote"]["received"].as_u64().unwrap_or(0) > 50);
        assert_eq!(s["remote"]["lost"], 0);
        assert_eq!(s["sound"], "leftright");
        // The app ends the test.
        app.forget(lantern).unwrap();
        let s = wait(&net, &mut app, |s, _| s["paired"] == false);
        assert_eq!(s["sending"], false);
        assert!(s["note"].as_str().unwrap().contains("ended the test"));
    }

    #[test]
    fn a_failed_pairing_gives_a_bug_report_with_nothing_private() {
        let net = LinkNet::start(47872, RouterLook::Off).unwrap();
        let mut app = real("Fett's Laptop", "127.0.0.1:0");
        app.introduce("127.0.0.1:47872").unwrap();
        let lantern = loop {
            if let Some(LinkEvent::Found(p)) = app.poll().into_iter().find(|e| matches!(e, LinkEvent::Found(_))) {
                break p.id;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let code = app.start_pairing(lantern).unwrap();
        wait(&net, &mut app, |s, _| s["asked"] == true);
        // Wrong codes until the pairing stops.
        let wrong = if code == "111111" { "222222" } else { "111111" };
        let s = wait(&net, &mut app, |s, _| {
            if s["asked"] == true {
                let _ = net.enter_code(wrong);
            }
            !s["report"].as_str().unwrap_or("").is_empty()
        });
        let report = s["report"].as_str().unwrap();
        assert!(report.contains("Link step: pairing") && report.contains("Lock: Noise") && report.contains("Lantern Audio "), "{report}");
        for private in ["127.0.0.1", "Fett", "Laptop", &code, wrong, &lantern.short()] {
            assert!(!report.contains(private), "{private:?} in {report}");
        }
    }

    #[test]
    fn a_report_holds_versions_and_counts_only() {
        let t = LinkTotals { refused: 3, outside: 1, malformed: 2, ..Default::default() };
        let r = failure_report("loading the key", "key file damaged", Some(&t));
        assert!(r.starts_with(&format!("Lantern Audio {} on ", crate::version_text())), "{r}");
        assert!(r.contains("Link step: loading the key\nWhat went wrong: key file damaged\n"), "{r}");
        assert!(r.contains(lantern_lock::ABOUT) && r.contains("3 refused, 1 from outside allowed networks, 2 unreadable"), "{r}");
        // No paths (the home folder holds the user's name).
        assert!(!r.contains("/home") && !r.contains("link-key"), "{r}");
    }

    #[test]
    fn the_port_in_use_is_explained() {
        let _a = LinkNet::start(47862, RouterLook::Off).unwrap();
        let err = LinkNet::start(47862, RouterLook::Off).err().expect("second copy refused").to_string();
        assert!(err.contains("already in use"), "{err}");
    }

    #[test]
    fn this_copy_can_show_the_code_instead() {
        let net = LinkNet::start(47863, RouterLook::Off).unwrap();
        let mut other = real("Other Lantern", "127.0.0.1:0");
        net.connect(&other.address()).unwrap();
        wait(&net, &mut other, |s, _| !s["peers"].as_array().unwrap().is_empty());
        let code = net.start_pairing().unwrap();
        let id = loop {
            if let Some(LinkEvent::PairingAsked(id)) = other.poll().into_iter().find(|e| matches!(e, LinkEvent::PairingAsked(_))) {
                break id;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        other.enter_code(id, &code).unwrap();
        wait(&net, &mut other, |s, _| s["paired"] == true);
    }

    fn router_state(net: &LinkNet, want: &str) -> serde_json::Value {
        for _ in 0..800 {
            let r = net.snapshot()["router"].clone();
            if r["state"] == want {
                return r;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("router never got to {want}: {}", net.snapshot()["router"]);
    }

    #[test]
    fn the_router_opens_the_way_in_only_while_listening() {
        use lantern_link::upnp::fake;
        let r = fake::start(fake::Setup::default());
        let net = LinkNet::start(47864, RouterLook::At(r.ssdp)).unwrap();
        let info = router_state(&net, "open");
        assert_eq!(info["outside"], "203.0.113.7");
        assert_eq!(info["noLimit"], false);
        assert_eq!(r.state.lock().unwrap().mappings, vec![(47864, "127.0.0.1".to_string(), LEASE_S)]);
        drop(net);
        assert!(r.state.lock().unwrap().mappings.is_empty(), "turning it off closes the way in");
    }

    #[test]
    fn what_the_router_says_is_shown() {
        use lantern_link::upnp::fake;
        let shared = fake::start(fake::Setup { external_ip: "100.72.1.9".into(), ..Default::default() });
        let net = LinkNet::start(47865, RouterLook::At(shared.ssdp)).unwrap();
        router_state(&net, "shared");
        assert!(shared.state.lock().unwrap().mappings.is_empty(), "nothing is opened when nobody can reach it");
        drop(net);

        let refuses = fake::start(fake::Setup { refuse: Some(606), ..Default::default() });
        let net = LinkNet::start(47866, RouterLook::At(refuses.ssdp)).unwrap();
        let info = router_state(&net, "none");
        assert_eq!(info["outside"], "203.0.113.7", "the address is still shown for the steps by hand");
        drop(net);

        let quiet = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = quiet.local_addr().unwrap();
        drop(quiet);
        let started = Instant::now();
        let net = LinkNet::start(47867, RouterLook::At(addr)).unwrap();
        assert_eq!(net.snapshot()["router"]["state"], "looking");
        router_state(&net, "none");
        drop(net);
        assert!(started.elapsed() < Duration::from_secs(8));

        let taken = fake::start(fake::Setup::default());
        taken.state.lock().unwrap().mappings.push((47868, "192.168.1.50".into(), 0));
        let net = LinkNet::start(47868, RouterLook::At(taken.ssdp)).unwrap();
        router_state(&net, "taken");
        drop(net);
        assert_eq!(taken.state.lock().unwrap().mappings.len(), 1, "another PC's way in is left alone");

        let off = LinkNet::start(47869, RouterLook::Off).unwrap();
        assert_eq!(off.snapshot()["router"]["state"], "off");
    }

    #[test]
    fn turning_off_is_quick_even_when_the_router_is_slow() {
        // A router that answers "is there a router?" and then never answers.
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (ssdp, http) = (udp.local_addr().unwrap(), tcp.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut b = [0u8; 1024];
            while let Ok((_, from)) = udp.recv_from(&mut b) {
                let _ = udp.send_to(format!("HTTP/1.1 200 OK\r\nLOCATION: http://{http}/d.xml\r\n\r\n").as_bytes(), from);
            }
        });
        let _hold = std::thread::spawn(move || {
            let conns: Vec<_> = tcp.incoming().take(4).collect();
            std::thread::sleep(Duration::from_secs(20));
            drop(conns);
        });
        let net = LinkNet::start(47870, RouterLook::At(ssdp)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let t = Instant::now();
        drop(net);
        assert!(t.elapsed() < Duration::from_secs(3), "took {:?}", t.elapsed());
    }

    #[test]
    fn the_listener_takes_the_internet_but_says_where_from() {
        let net = LinkNet::start(47871, RouterLook::Off).unwrap();
        assert!(net.with(|s| s.link.accepts("81.2.69.160".parse::<IpAddr>().unwrap())));
        assert!(!net.with(|s| s.link.accepts("224.0.0.9".parse::<IpAddr>().unwrap())));
    }

    #[test]
    fn off_and_on_quickly_leaves_the_way_in_open() {
        use lantern_link::upnp::fake;
        let r = fake::start(fake::Setup::default());
        let run = |stop: Arc<AtomicBool>| {
            let info = Arc::new(Mutex::new(RouterInfo::new("looking")));
            let i = info.clone();
            let t = std::thread::spawn(move || router_thread(RouterLook::At(r.ssdp), 47873, i, stop));
            (info, t)
        };
        let wait_open = |info: &Arc<Mutex<RouterInfo>>| {
            for _ in 0..500 {
                if info.lock().unwrap().state == "open" {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("never opened");
        };
        let (stop_a, stop_b) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (info_a, a) = run(stop_a.clone());
        wait_open(&info_a);
        // The switch goes on again before the old listener has tidied up.
        let (info_b, b) = run(stop_b.clone());
        wait_open(&info_b);
        stop_a.store(true, Ordering::Relaxed);
        a.join().unwrap();
        assert_eq!(r.state.lock().unwrap().mappings.len(), 1, "the old listener leaves the new one's way in alone");
        stop_b.store(true, Ordering::Relaxed);
        b.join().unwrap();
        assert!(r.state.lock().unwrap().mappings.is_empty());
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! "Test with a PC somewhere else": Lantern Audio's side of the Link test.
//!
//! While the user has it turned on (demo mode, Link page), this copy listens
//! on UDP port 47800 for the Lantern Link test app on another PC: on the
//! home network, or somewhere else over a private network such as
//! Tailscale. The test app shows a pairing code, the user types it here,
//! and this copy sends a test sound (tones, music, or left-then-right). The
//! test app reports back what it hears, and the page shows that.
//!
//! Only test sounds go out; nothing from the PC's real sound. Packets from
//! the open internet are dropped unread (see `lantern_link::net`). The
//! pairing here is still the stand-in from the foundation, NOT locked with
//! keys, which is fine for test tones but not for real sound.

use crate::link_api::*;
use crate::link_udp::UdpLink;
use lantern_link::net::{self, LINK_PORT};
use lantern_link::test_sound::{Pacer, Sound};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The name other PCs see. Deliberately not the PC's own name, which can
/// hold a person's name.
pub const NET_NAME: &str = "Lantern Audio";

struct NetState {
    link: UdpLink,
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
}

fn stats_json(s: &LinkStats) -> serde_json::Value {
    let r = |x: f64| (x * 10.0).round() / 10.0;
    json!({ "received": s.received, "played": s.played, "lost": s.lost, "late": s.late, "underruns": s.underruns,
            "trimmed": s.trimmed, "delayAvg": r(s.delay_ms_avg), "delayMax": r(s.delay_ms_max),
            "roundTrip": r(s.round_trip_ms), "buffer": r(s.buffer_ms) })
}

/// A paired test app that hasn't been heard from for this long has gone
/// (paired PCs ping four times a second), for example its window was closed.
/// Long enough to ride out a network change or Tailscale reconnecting;
/// closing the test app's window tells this PC straight away anyway.
const GONE_US: u64 = 30_000_000;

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
                    self.asked = Some(id);
                    self.showing = None;
                    self.note = if self.paired.is_some() {
                        "Another PC wants to pair. Only type its code if you expect it; the test that's running stops if you do.".into()
                    } else {
                        "It wants to pair: type the code it shows.".into()
                    };
                }
                LinkEvent::Paired(id) => {
                    // One test at a time: a new pairing ends the old one.
                    if self.paired.is_some_and(|old| old != id) {
                        self.end_pairing();
                    }
                    self.paired = Some(id);
                    self.asked = None;
                    self.showing = None;
                    self.note = String::new();
                }
                LinkEvent::WrongCode(_) => self.note = "That code didn't match. Check the code on the other PC and type it again.".into(),
                LinkEvent::PairingFailed(id) => {
                    if self.asked == Some(id) {
                        self.asked = None;
                        self.note = "Pairing stopped (too many wrong codes, or the code ran out). The other PC shows a new code soon; type that one.".into();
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
    }

    fn snapshot(&self) -> serde_json::Value {
        let (ts, home) = net::my_addresses();
        let peers: Vec<_> = self
            .link
            .peers()
            .into_iter()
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
            "tailscale": ts.map(|a| a.to_string()).unwrap_or_default(),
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
            "note": self.note,
        })
    }
}

/// The running test listener: the copy and the thread that runs it.
pub struct LinkNet {
    state: Arc<Mutex<NetState>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LinkNet {
    /// Listen on Link's port on every network this PC is on. `port` is
    /// `LINK_PORT` except in tests.
    pub fn start(port: u16) -> Result<LinkNet, LinkError> {
        Self::start_with(port, |_| {})
    }

    /// `start`, with a change to the copy before it runs (tests use this to
    /// move its clock).
    pub fn start_with(port: u16, setup: impl FnOnce(&mut UdpLink)) -> Result<LinkNet, LinkError> {
        let link = UdpLink::new(NET_NAME, &format!("0.0.0.0:{port}")).map_err(|e| match e {
            LinkError::Io(m) if m.contains("in use") => {
                LinkError::Io(format!("Port {port} is already in use. Is another copy of Lantern Audio already open on this PC?"))
            }
            other => other,
        })?;
        let mut link = link;
        setup(&mut link);
        let state = Arc::new(Mutex::new(NetState {
            link,
            sound: Sound::Music,
            sending: false,
            pacer: None,
            next_seq: 0,
            asked: None,
            paired: None,
            showing: None,
            note: String::new(),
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
        Ok(LinkNet { state, stop, thread: Some(thread) })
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
            let addr = net::parse_address(&text).map_err(LinkError::Io)?;
            return self.with(|s| {
                s.link.introduce(&addr.to_string())?;
                s.note = format!("Looking for the test app at {text}...");
                Ok(())
            });
        }
        if text.is_empty() {
            return Err(LinkError::Io("No address typed.".into()));
        }
        self.with(|s| s.note = format!("Looking up \"{text}\"..."));
        // Held weakly, so a slow lookup never keeps the port open after
        // "Let the test app connect" is turned off.
        let state = Arc::downgrade(&self.state);
        std::thread::spawn(move || {
            let found = net::parse_address(&text);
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

    pub fn snapshot(&self) -> serde_json::Value {
        self.with(|s| s.snapshot())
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
    let net = LinkNet::start(port).map_err(|e| anyhow::anyhow!("{}", e.plain()))?;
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

    #[test]
    fn a_test_app_pairs_and_hears_the_chosen_sound() {
        let net = LinkNet::start(47861).unwrap();
        // The test app, as it does: says hello by address, then shows a code.
        let mut app = UdpLink::new("Link test app", "127.0.0.1:0").unwrap();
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
        net.enter_code(&format!("{} {}", &code[..3], &code[3..])).unwrap();
        wait(&net, &mut app, |s, _| s["paired"] == true);
        net.set_sound("leftright");
        net.set_sending(true);
        // The app plays what arrives; every loud block is the chosen sound.
        let mut heard = 0;
        for _ in 0..600 {
            app.poll();
            while let Some(b) = app.play(lantern, app.clock()) {
                if b.sent_us != 0 && b.peaks().0 + b.peaks().1 > 0.01 {
                    assert_eq!(identify(&b), Some(Sound::LeftRight));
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
    fn the_port_in_use_is_explained() {
        let _a = LinkNet::start(47862).unwrap();
        let err = LinkNet::start(47862).err().expect("second copy refused").to_string();
        assert!(err.contains("already in use"), "{err}");
    }

    #[test]
    fn this_copy_can_show_the_code_instead() {
        let net = LinkNet::start(47863).unwrap();
        let mut other = UdpLink::new("Other Lantern", "127.0.0.1:0").unwrap();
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
}

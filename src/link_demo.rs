// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The Link demo: pretend Lantern copies on this PC, sending the demo sound
//! to each other over real network packets.
//!
//! - In the window (Link page, demo mode): "This PC" and a pretend
//!   "Streaming PC" run on a background thread, plus a pretend stranger
//!   that tries to send sound in without pairing.
//! - On the command line (`lantern-audio link-pretend show|type <folder>`):
//!   two separate copies of the program, used by the automatic tests, that
//!   pass the pairing code through a file the way a person would read it off
//!   one screen and type it on the other.
//!
//! Nothing here plays sound out loud yet; that needs PipeWire, which comes
//! with the real sound work. The demo checks that every block arrives exactly
//! as sent instead.

use crate::link_api::*;
use crate::link_udp::{UdpLink, audio_packet};
use serde_json::json;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The sound sent back from the other PC: the demo sound, half a second on,
/// so the two directions differ.
const BACK_OFFSET: u32 = 100;

/// Counts kept by the demo about sound arriving on one side.
#[derive(Default, Clone, Debug)]
pub struct Heard {
    pub sent: u64,
    pub played: u64,
    /// Blocks identical to what was sent.
    pub exact: u64,
    /// Blocks that differ from what was sent. Must stay 0.
    pub changed: u64,
    /// Silence played in place of a lost block.
    pub silence: u64,
    pub peak_l: f32,
    pub peak_r: f32,
}

impl Heard {
    fn check(&mut self, blk: &Block, offset: u32) {
        self.played += 1;
        let (l, r) = blk.peaks();
        self.peak_l = l;
        self.peak_r = r;
        if blk.samples.iter().all(|&x| x == 0) && blk.sent_us == 0 {
            self.silence += 1;
        } else if blk.samples == demo_block(blk.seq.wrapping_add(offset), 0).samples {
            self.exact += 1;
        } else {
            self.changed += 1;
        }
    }

    fn json(&self) -> serde_json::Value {
        json!({ "sent": self.sent, "played": self.played, "exact": self.exact, "changed": self.changed,
                "silence": self.silence, "peakL": self.peak_l, "peakR": self.peak_r })
    }
}

fn stats_json(s: &LinkStats) -> serde_json::Value {
    json!({ "received": s.received, "played": s.played, "lost": s.lost, "late": s.late, "duplicates": s.duplicates,
            "underruns": s.underruns, "delayAvg": (s.delay_ms_avg * 10.0).round() / 10.0, "delayMax": (s.delay_ms_max * 10.0).round() / 10.0 })
}

fn state_name(s: &PeerState) -> &'static str {
    match s {
        PeerState::Found => "found",
        PeerState::ShowingCode { .. } => "showing",
        PeerState::WaitingForCode => "waiting",
        PeerState::Paired => "paired",
    }
}

/// Everything the window's demo holds, behind one lock.
struct DemoState {
    here: UdpLink,
    other: UdpLink,
    stranger: UdpLink,
    raw: UdpSocket,
    sending: bool,
    seq: u32,
    /// Sound from the other PC arriving here, and from here arriving there.
    heard_here: Heard,
    heard_there: Heard,
    stranger_tries: u64,
    /// The last thing worth telling the person, like a wrong code.
    note: String,
    events: Vec<String>,
}

/// A pretend copy on this PC with the real lock and a fresh key, so the demo
/// takes exactly the steps two real PCs do.
fn locked(name: &str) -> Result<UdpLink, LinkError> {
    let lock = lantern_lock::NoiseLock::generate().map_err(|_| LinkError::Io("Link couldn't set up its lock, so it won't connect.".into()))?;
    UdpLink::with_lock(name, "127.0.0.1:0", Box::new(lock))
}

impl DemoState {
    fn new() -> Result<DemoState, LinkError> {
        let here = locked(&this_pc_name())?;
        let other = locked("Streaming PC (pretend)")?;
        let stranger = locked("Unknown PC (pretend)")?;
        let raw = UdpSocket::bind("127.0.0.1:0").map_err(|e| LinkError::Io(e.to_string()))?;
        let mut s = DemoState {
            here,
            other,
            stranger,
            raw,
            sending: false,
            seq: 0,
            heard_here: Heard::default(),
            heard_there: Heard::default(),
            stranger_tries: 0,
            note: String::new(),
            events: Vec::new(),
        };
        let here_addr = s.here.address();
        s.other.introduce(&here_addr)?;
        s.stranger.introduce(&here_addr)?;
        Ok(s)
    }

    fn poll(&mut self) {
        let other_id = self.other.id();
        for ev in self.here.poll() {
            let line = match ev {
                LinkEvent::Found(p) => format!("Found {}", p.name),
                LinkEvent::PairingAsked(id) if id == other_id => "Streaming PC (pretend) asked to pair".into(),
                LinkEvent::PairingAsked(_) => "Another PC asked to pair".into(),
                LinkEvent::Paired(_) => {
                    self.note.clear();
                    "Paired with Streaming PC (pretend)".into()
                }
                LinkEvent::PairingFailed(_) => {
                    self.note = "That code doesn't match, or it ran out. A code is good for one try: press Pair on that PC again to get a new one.".into();
                    "Pairing stopped".into()
                }
                LinkEvent::Forgotten(_) => "Streaming PC (pretend) unpaired this PC".into(),
            };
            self.events.push(line);
        }
        self.other.poll();
        self.stranger.poll();
        if self.events.len() > 20 {
            let cut = self.events.len() - 20;
            self.events.drain(..cut);
        }
    }

    /// One block's worth of work: send both ways and play what arrived.
    fn tick(&mut self, now: u64) {
        self.poll();
        let (here_id, other_id) = (self.here.id(), self.other.id());
        let paired = self.here.peer(other_id).is_some_and(|p| p.state == PeerState::Paired)
            && self.other.peer(here_id).is_some_and(|p| p.state == PeerState::Paired);
        if self.sending && paired {
            if self.here.send(other_id, &demo_block(self.seq, now)).is_ok() {
                self.heard_there.sent += 1;
            }
            let mut back = demo_block(self.seq + BACK_OFFSET, now);
            back.seq = self.seq;
            if self.other.send(here_id, &back).is_ok() {
                self.heard_here.sent += 1;
            }
            self.seq += 1;
        }
        self.poll();
        if let Some(b) = self.other.play(here_id, now) {
            self.heard_there.check(&b, 0);
        }
        if let Some(b) = self.here.play(other_id, now) {
            self.heard_here.check(&b, BACK_OFFSET);
        }
    }

    fn snapshot(&self) -> serde_json::Value {
        let other = self.here.peer(self.other.id());
        let shown = match self.other.peer(self.here.id()).map(|p| p.state) {
            Some(PeerState::ShowingCode { code }) => code,
            _ => String::new(),
        };
        json!({
            "running": true,
            "thisPc": { "name": self.here.pc_name(), "id": self.here.id().short(), "address": self.here.address() },
            "other": {
                "name": self.other.pc_name(),
                "id": self.other.id().short(),
                "found": other.is_some(),
                "state": other.as_ref().map(|p| state_name(&p.state)).unwrap_or("none"),
                "otherSide": self.other.peer(self.here.id()).map(|p| state_name(&p.state)).unwrap_or("none"),
                "code": shown,
            },
            "sending": self.sending,
            "toOther": { "stats": stats_json(&self.other.stats(self.here.id())), "heard": self.heard_there.json() },
            "fromOther": { "stats": stats_json(&self.here.stats(self.other.id())), "heard": self.heard_here.json() },
            "stranger": { "name": self.stranger.pc_name(), "tries": self.stranger_tries, "refused": self.here.totals().refused,
                          "heard": self.here.stats(self.stranger.id()).received },
            "malformed": self.here.totals().malformed,
            "note": self.note,
            "events": self.events,
        })
    }
}

/// This PC's name, as other PCs will see it: "Lantern PC" unless the
/// person picked one on the Lantern Link page.
pub fn this_pc_name() -> String {
    // Never the PC's own name (its hostname): that can hold a person's
    // name. A neutral default, or a name the person picked.
    let name = crate::app_settings::link_pc_name();
    // The self-test's screenshots go on the project page: there the default
    // reads as a pretend PC.
    if std::env::var_os("LANTERN_SELFTEST").is_some() && name == crate::app_settings::DEFAULT_PC_NAME {
        return "Gaming PC (pretend)".into();
    }
    name
}

/// The Link demo in the window: the copies and the thread that runs them.
pub struct LinkDemo {
    state: Arc<Mutex<DemoState>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LinkDemo {
    /// Start the pretend copies. They find each other straight away.
    pub fn start() -> Result<LinkDemo, LinkError> {
        let state = Arc::new(Mutex::new(DemoState::new()?));
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sp) = (state.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("lantern-link-demo".into())
            .spawn(move || {
                let start = Instant::now();
                let mut n: u64 = 0;
                while !sp.load(Ordering::Relaxed) {
                    if let Ok(mut s) = st.lock() {
                        s.tick(now_us());
                    }
                    n += 1;
                    // Keep to real time: one block every 5 ms, without drift.
                    let due = Duration::from_micros(n * BLOCK_US);
                    if let Some(wait) = due.checked_sub(start.elapsed()) {
                        std::thread::sleep(wait);
                    } else if start.elapsed() > due + Duration::from_millis(200) {
                        // Fell far behind (the PC was asleep): catch up.
                        n = start.elapsed().as_micros() as u64 / BLOCK_US;
                    }
                }
            })
            .map_err(|e| LinkError::Io(e.to_string()))?;
        Ok(LinkDemo { state, stop, thread: Some(thread) })
    }

    fn with<T>(&self, f: impl FnOnce(&mut DemoState) -> T) -> T {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s)
    }

    /// The pretend Streaming PC asks to pair and shows a code.
    pub fn other_asks_to_pair(&self) -> Result<String, LinkError> {
        self.with(|s| {
            s.note.clear();
            let here = s.here.id();
            s.other.start_pairing(here)
        })
    }

    /// Type, on this PC, the code the other PC shows.
    pub fn enter_code(&self, code: &str) -> Result<(), LinkError> {
        self.with(|s| {
            s.note.clear();
            let other = s.other.id();
            let r = s.here.enter_code(other, code);
            if let Err(e) = &r {
                s.note = format!("{}.", capitalise(&e.to_string()));
            }
            r
        })
    }

    pub fn set_sending(&self, on: bool) {
        self.with(|s| s.sending = on);
    }

    /// The pretend stranger sends 20 blocks of sound at this PC without
    /// pairing (half with its own id, half pretending to be the paired PC).
    pub fn stranger_tries(&self) {
        self.with(|s| {
            let addr = s.here.address();
            for seq in 0..10 {
                let a = audio_packet(s.stranger.id(), &demo_block(seq, now_us()));
                let b = audio_packet(s.other.id(), &demo_block(seq, now_us()));
                let _ = s.raw.send_to(&a, &addr);
                let _ = s.raw.send_to(&b, &addr);
                s.stranger_tries += 2;
            }
        })
    }

    /// Unpair the pretend Streaming PC from this PC.
    pub fn forget(&self) -> Result<(), LinkError> {
        self.with(|s| {
            let other = s.other.id();
            s.sending = false;
            s.here.forget(other)
        })
    }

    pub fn snapshot(&self) -> serde_json::Value {
        self.with(|s| s.snapshot())
    }
}

impl Drop for LinkDemo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// `lantern-audio link-pretend show|type <folder>`: one pretend copy in its
/// own process. "show" plays the other PC (it shows the code); "type" plays
/// this PC (it reads the code and types it). Each sends one second of demo
/// sound to the other at real speed, checks what it hears and writes its
/// results to `<folder>/<role>.json`.
pub fn pretend_copy(role: &str, dir: &str) -> anyhow::Result<()> {
    use anyhow::{Context, bail};
    let dir = std::path::Path::new(dir);
    let deadline = Instant::now() + Duration::from_secs(20);
    let wait = |what: &str| -> anyhow::Result<()> {
        if Instant::now() > deadline {
            bail!("gave up waiting for {what}");
        }
        std::thread::sleep(Duration::from_millis(5));
        Ok(())
    };
    let mut me = locked(if role == "show" { "Streaming PC (pretend)" } else { "This PC (pretend)" })?;
    let other_id;
    match role {
        "show" => {
            std::fs::write(dir.join("show.addr.tmp"), me.address())?;
            std::fs::rename(dir.join("show.addr.tmp"), dir.join("show.addr"))?;
            // Wait for the other copy to say hello, then ask to pair.
            other_id = loop {
                me.poll();
                if let Some(p) = me.peers().first() {
                    break p.id;
                }
                wait("the other copy to say hello")?;
            };
            // The other copy types the first code wrong, so a second is shown.
            for turn in 1..=2 {
                let code = me.start_pairing(other_id)?;
                std::fs::write(dir.join("code.tmp"), &code)?;
                std::fs::rename(dir.join("code.tmp"), dir.join(format!("code{turn}")))?;
                while turn == 1 && !me.poll().contains(&LinkEvent::PairingFailed(other_id)) {
                    wait("the wrong code")?;
                }
            }
        }
        "type" => {
            let addr = loop {
                if let Ok(a) = std::fs::read_to_string(dir.join("show.addr")) {
                    break a;
                }
                wait("the other copy's address")?;
            };
            me.introduce(addr.trim())?;
            other_id = loop {
                me.poll();
                if let Some(p) = me.peers().into_iter().find(|p| p.state == PeerState::WaitingForCode) {
                    break p.id;
                }
                wait("the other copy to ask to pair")?;
            };
            let code = |turn: u8| loop {
                if let Ok(c) = std::fs::read_to_string(dir.join(format!("code{turn}"))) {
                    break anyhow::Ok(c.trim().to_string());
                }
                wait("the code")?;
            };
            // A person gets it wrong once first, and that code is used up.
            let first = code(1)?;
            me.enter_code(other_id, if first == "000000" { "111111" } else { "000000" })?;
            while !me.poll().contains(&LinkEvent::PairingFailed(other_id)) {
                wait("the wrong code to be refused")?;
            }
            let second = code(2)?;
            while me.peer(other_id).is_none_or(|p| p.state != PeerState::WaitingForCode) {
                me.poll();
                wait("the other copy to ask again")?;
            }
            me.enter_code(other_id, &second)?;
        }
        _ => bail!("role must be show or type"),
    }
    while me.peer(other_id).context("the other copy went away")?.state != PeerState::Paired {
        me.poll();
        wait("pairing to finish")?;
    }
    // Both copies are paired; give the other a moment to see it too.
    let settle = Instant::now() + Duration::from_millis(100);
    while Instant::now() < settle {
        me.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    let (send_offset, hear_offset) = if role == "show" { (BACK_OFFSET, 0) } else { (0, BACK_OFFSET) };
    let mut heard = Heard::default();
    let start = Instant::now();
    let blocks = 200u32; // one second
    for seq in 0..blocks + 20 {
        if seq < blocks {
            let mut b = demo_block(seq + send_offset, now_us());
            b.seq = seq;
            me.send(other_id, &b)?;
            heard.sent += 1;
        }
        me.poll();
        if let Some(b) = me.play(other_id, now_us()) {
            heard.check(&b, hear_offset);
        }
        let due = Duration::from_micros((seq as u64 + 1) * BLOCK_US);
        if let Some(w) = due.checked_sub(start.elapsed()) {
            std::thread::sleep(w);
        }
    }
    let out = json!({ "role": role, "heard": heard.json(), "stats": stats_json(&me.stats(other_id)),
                      "refused": me.totals().refused, "malformed": me.totals().malformed });
    std::fs::write(dir.join(format!("{role}.json")), serde_json::to_string_pretty(&out)?)?;
    println!("{out}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for(demo: &LinkDemo, what: &str, cond: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
        for _ in 0..400 {
            let s = demo.snapshot();
            if cond(&s) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("waited too long for {what}: {}", demo.snapshot());
    }

    #[test]
    fn the_window_demo_pairs_sends_both_ways_and_refuses_the_stranger() {
        let demo = LinkDemo::start().unwrap();
        wait_for(&demo, "the copies to find each other", |s| s["other"]["found"] == true);
        assert_eq!(demo.snapshot()["other"]["state"], "found");
        // No sound before pairing, even if asked.
        demo.set_sending(true);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(demo.snapshot()["toOther"]["heard"]["sent"], 0);
        let code = demo.other_asks_to_pair().unwrap();
        let s = wait_for(&demo, "the code to show", |s| s["other"]["state"] == "waiting");
        assert_eq!(s["other"]["code"], code.as_str());
        assert_eq!(demo.enter_code("12"), Err(LinkError::NotSixDigits));
        demo.enter_code(if code == "000000" { "111111" } else { "000000" }).unwrap();
        wait_for(&demo, "the wrong code note", |s| s["note"].as_str().unwrap().contains("doesn't match"));
        let code = demo.other_asks_to_pair().unwrap();
        wait_for(&demo, "the new code to show", |s| s["other"]["state"] == "waiting" && s["other"]["code"] == code.as_str());
        demo.enter_code(&code).unwrap();
        wait_for(&demo, "pairing", |s| s["other"]["state"] == "paired" && s["other"]["otherSide"] == "paired");
        let s = wait_for(&demo, "sound both ways", |s| {
            s["toOther"]["heard"]["exact"].as_u64().unwrap() >= 60 && s["fromOther"]["heard"]["exact"].as_u64().unwrap() >= 60
        });
        for dir in ["toOther", "fromOther"] {
            assert_eq!(s[dir]["heard"]["changed"], 0, "{dir}: {s}");
            assert_eq!(s[dir]["stats"]["lost"], 0, "{dir}: {s}");
            assert!(s[dir]["heard"]["peakL"].as_f64().unwrap() > 0.1, "{dir}: sound has a level");
            assert!(s[dir]["stats"]["delayAvg"].as_f64().unwrap() < 30.0, "{dir}: {s}");
        }
        demo.stranger_tries();
        let s = wait_for(&demo, "the stranger to be refused", |s| s["stranger"]["refused"].as_u64().unwrap() >= 20);
        assert_eq!(s["stranger"]["heard"], 0);
        assert_eq!(s["fromOther"]["heard"]["changed"], 0, "forged blocks never mix into the real sound");
        demo.forget().unwrap();
        let s = wait_for(&demo, "unpairing", |s| s["other"]["state"] == "found" && s["other"]["otherSide"] == "found");
        let sent = s["toOther"]["heard"]["sent"].as_u64().unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(demo.snapshot()["toOther"]["heard"]["sent"].as_u64().unwrap(), sent, "no sound after unpairing");
    }

    #[test]
    fn stopping_the_demo_ends_its_thread() {
        let demo = LinkDemo::start().unwrap();
        let t = Instant::now();
        drop(demo);
        assert!(t.elapsed() < Duration::from_millis(200));
    }
}

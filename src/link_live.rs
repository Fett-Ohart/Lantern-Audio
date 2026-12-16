// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Lantern Link between two copies of Lantern Audio on the home network
//! (stage 7): find the other PCs, pair with a code, remember paired PCs for
//! next time, and for each paired PC Send, Receive or Both, with the mix to
//! send.
//!
//! - Only the home network: PCs are found by a hello to the network's
//!   broadcast address, and packets from the internet are never read here.
//!   (The test panel's "PC somewhere else" listener is separate.)
//! - Everything goes through the real lock (`link_net::app_lock`), with the
//!   install's own key. Sound is locked unless both PCs turned the sound
//!   lock off and the other PC is on the home network.
//! - A mix is only read while at least one paired PC is set to receive it
//!   from this PC; sound from a PC is only played while this PC is set to
//!   receive from it. Received sound lands on its own Lantern device,
//!   "Lantern Link: from <PC>", which shows up like a mic.
//! - The saved list holds each paired PC's public key, name, last address
//!   and the choices made for it; no secrets. The file is readable by this
//!   user only.
//!
//! The sound system is behind two small traits so the tests can run without
//! PipeWire; `SoundSystem::pipewire` is the real one.

use crate::link_api::*;
use crate::link_udp::UdpLink;
use lantern_link::lock::KEY_LEN;
use lantern_lock::NoiseLock;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Link between Lantern Audio copies at home. The test listener for the
/// Lantern Link test app keeps `LINK_PORT` (47800), so both can be on.
pub const LIVE_PORT: u16 = lantern_link::net::HOME_PORT;

/// How often to say hello to the home network while Link is on.
const FIND_EVERY_US: u64 = 3_000_000;

/// A paired PC that hasn't been heard from for this long has gone (turned
/// off, or left the network). It comes back by itself when it's around.
const GONE_US: u64 = 15_000_000;

/// Most PCs kept in the saved list.
const MAX_SAVED: usize = 32;

/// A saved PC's new name is only taken once it has said the same name for
/// this long while proven in a live session...
const RENAME_STEADY: Duration = Duration::from_secs(6);

/// ...and at most this often per PC. A plain hello isn't proven, so a PC
/// faking hellos from a paired PC's address with changing names can't
/// rewrite the saved list or keep remaking its Link device (a sound
/// dropout each time).
const RENAME_EVERY: Duration = Duration::from_secs(60);

/// Watches the name a saved PC says in its hellos and says when to take it.
#[derive(Default)]
struct NameWatch {
    /// The new name heard, and since when it has stayed the same.
    heard: Option<(String, Instant)>,
    /// When the saved name was last changed.
    last_change: Option<Instant>,
}

impl NameWatch {
    /// `said` is the name the PC says now, `saved` the name on the list and
    /// `proven` whether the PC has proven its key in a live session. Gives
    /// the new name once it should be taken.
    fn update(&mut self, said: &str, saved: &str, proven: bool, now: Instant) -> Option<String> {
        if said.is_empty() || said == saved {
            self.heard = None;
            return None;
        }
        match &self.heard {
            Some((n, _)) if n == said => {}
            _ => self.heard = Some((said.to_string(), now)),
        }
        let since = self.heard.as_ref().map(|(_, t)| *t)?;
        let steady = now.saturating_duration_since(since) >= RENAME_STEADY;
        let not_too_soon = self.last_change.is_none_or(|t| now.saturating_duration_since(t) >= RENAME_EVERY);
        if proven && steady && not_too_soon {
            self.heard = None;
            self.last_change = Some(now);
            return Some(said.to_string());
        }
        None
    }
}

/// After a mix or a Link device couldn't be opened or stopped working (say
/// PipeWire restarted), wait this long before trying again; the loop runs
/// every millisecond.
const REOPEN_AFTER: Duration = Duration::from_secs(2);

/// Which way sound goes between this PC and a paired PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Way {
    /// This PC sends its chosen mix to the other PC.
    #[default]
    Send,
    /// This PC plays what the other PC sends.
    Receive,
    /// Both.
    Both,
    /// Paired but nothing goes either way for now.
    Off,
}

impl Way {
    pub const ALL: [Way; 4] = [Way::Send, Way::Receive, Way::Both, Way::Off];

    pub fn key(self) -> &'static str {
        match self {
            Way::Send => "send",
            Way::Receive => "receive",
            Way::Both => "both",
            Way::Off => "off",
        }
    }

    pub fn from_key(k: &str) -> Option<Way> {
        Way::ALL.into_iter().find(|w| w.key() == k)
    }

    pub fn sends(self) -> bool {
        matches!(self, Way::Send | Way::Both)
    }

    pub fn receives(self) -> bool {
        matches!(self, Way::Receive | Way::Both)
    }
}

/// The mixes Link can send: key, name shown, PipeWire node. The Stream mix
/// is read from its mic (what OBS records), which comes after Main Out's
/// Stream fader and mute, so a muted Stream mix sends silence; the others
/// are read from their mix's monitor.
pub const MIXES: [(&str, &str, &str); 3] = [
    ("stream", "Stream mix", "lantern_audio.mic.stream"),
    ("you", "Your mix", "lantern_audio.mix.you"),
    ("voicechat", "Voice chat mic", "lantern_audio.mix.voicechat"),
];

fn mix_node(key: &str) -> Option<&'static str> {
    MIXES.iter().find(|m| m.0 == key).map(|m| m.2)
}

fn mix_label(key: &str) -> &'static str {
    MIXES.iter().find(|m| m.0 == key).map(|m| m.1).unwrap_or("Stream mix")
}

/// Reads one of this PC's mixes in Link's 5 ms blocks.
pub trait MixIn: Send {
    fn take_block(&mut self) -> Option<Vec<i16>>;
    /// False once it stopped for good (its mix went away, or PipeWire
    /// restarted); it's then opened again.
    fn alive(&self) -> bool {
        true
    }
}

/// Plays sound from a paired PC on this PC.
pub trait SoundOut: Send {
    fn push(&mut self, samples: &[i16]);
    /// False once it stopped for good; it's then opened again.
    fn alive(&self) -> bool {
        true
    }
}

type OpenMix = Box<dyn FnMut(&str) -> Option<Box<dyn MixIn>> + Send>;
type OpenOut = Box<dyn FnMut(&str, &str) -> Option<Box<dyn SoundOut>> + Send>;

/// Opens mixes to read and devices to play into.
pub struct SoundSystem {
    pub open_mix: OpenMix,
    /// Node name and the name shown in sound settings.
    pub open_out: OpenOut,
}

impl MixIn for crate::link_audio::Capture {
    fn take_block(&mut self) -> Option<Vec<i16>> {
        crate::link_audio::Capture::take_block(self)
    }
    fn alive(&self) -> bool {
        crate::link_audio::Capture::alive(self)
    }
}

impl SoundOut for crate::link_audio::LinkSource {
    fn push(&mut self, samples: &[i16]) {
        crate::link_audio::LinkSource::push(self, samples)
    }
    fn alive(&self) -> bool {
        crate::link_audio::LinkSource::alive(self)
    }
}

impl SoundSystem {
    /// The real one: PipeWire.
    pub fn pipewire() -> SoundSystem {
        SoundSystem {
            // A mix's monitor is read as a sink; a mix's mic as a source.
            open_mix: Box::new(|node| crate::link_audio::Capture::new(node, node.starts_with("lantern_audio.mix.")).map(|c| Box::new(c) as Box<dyn MixIn>)),
            open_out: Box::new(|node, label| crate::link_audio::LinkSource::new(node, label).map(|s| Box::new(s) as Box<dyn SoundOut>)),
        }
    }
}

/// One paired PC, as saved.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPc {
    pub key: [u8; KEY_LEN],
    pub name: String,
    pub address: String,
    pub way: Way,
    pub mix: String,
}

impl SavedPc {
    pub fn id(&self) -> LinkId {
        LinkId::from_key(&self.key)
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn clean_name(n: &str) -> String {
    lantern_link::link_api::clean_name(n)
}

/// Read the saved list. A damaged or missing file is an empty list; a
/// damaged entry is skipped.
pub fn load_saved(path: &Path) -> Vec<SavedPc> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    let mut out: Vec<SavedPc> = Vec::new();
    for it in items.iter().take(MAX_SAVED) {
        let Some(key) = it["key"].as_str().and_then(unhex::<KEY_LEN>) else { continue };
        let address = it["address"].as_str().unwrap_or("").to_string();
        // Only home and private networks are ever saved or used here.
        let Ok(addr) = address.parse::<SocketAddr>() else { continue };
        if !lantern_link::net::allowed(addr.ip()) {
            continue;
        }
        let mix = it["mix"].as_str().filter(|m| mix_node(m).is_some()).unwrap_or("stream").to_string();
        let pc = SavedPc {
            key,
            name: clean_name(it["name"].as_str().unwrap_or("")),
            address: addr.to_string(),
            way: it["way"].as_str().and_then(Way::from_key).unwrap_or_default(),
            mix,
        };
        if !out.iter().any(|o| o.key == pc.key) {
            out.push(pc);
        }
    }
    out
}

/// Save the list, readable by this user only. Written to a side file first
/// so a crash never leaves half a file.
pub fn store_saved(path: &Path, pcs: &[SavedPc]) -> std::io::Result<()> {
    let items: Vec<Value> = pcs
        .iter()
        .take(MAX_SAVED)
        .map(|p| json!({ "key": hex(&p.key), "name": p.name, "address": p.address, "way": p.way.key(), "mix": p.mix }))
        .collect();
    let text = serde_json::to_string_pretty(&Value::Array(items)).unwrap_or_else(|_| "[]".into());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        use std::io::Write;
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// Where the saved list lives: next to the settings file.
pub fn saved_path() -> Option<PathBuf> {
    crate::app_settings::settings_path().map(|p| p.with_file_name("link-pcs.json"))
}

/// Sound going one way for one paired PC.
struct Outgoing {
    seq: u32,
}

struct LiveState {
    link: UdpLink,
    sound: SoundSystem,
    saved: Vec<SavedPc>,
    save_to: Option<PathBuf>,
    /// Where to say hello to find PCs (the broadcast address and port).
    find_at: Vec<SocketAddr>,
    last_find: u64,
    /// Mixes being read, by key.
    mixes: HashMap<String, Box<dyn MixIn>>,
    /// The block count for each paired PC, kept while this PC isn't
    /// sending to it (Off or Receive) so it goes on from there.
    out: HashMap<LinkId, Outgoing>,
    /// Devices playing sound from paired PCs.
    playing: HashMap<LinkId, Box<dyn SoundOut>>,
    /// Pairing: the PC that asked us (its code is typed here).
    asked: Option<LinkId>,
    note: String,
    report: String,
    lock_sound: bool,
    /// Blocks of each mix sent, for the page.
    sent: HashMap<LinkId, u64>,
    /// A mix that couldn't be opened, so the page can say so.
    mix_trouble: Option<String>,
    /// Mixes and Link devices that failed or stopped, and when to try
    /// opening them again.
    retry_mix: HashMap<String, Instant>,
    retry_out: HashMap<LinkId, Instant>,
    /// Packets from a copy of another version of Lantern Link so far, and
    /// when the last new one came (the page says so for a while).
    other_version: (u64, Option<Instant>),
    /// New names heard from saved PCs, taken only once they're steady.
    names: HashMap<LinkId, NameWatch>,
}

/// How long the page says another version was heard from (30 s).
const OTHER_VERSION_SHOWN: Duration = Duration::from_secs(30);

impl LiveState {
    fn saved_mut(&mut self, id: LinkId) -> Option<&mut SavedPc> {
        self.saved.iter_mut().find(|p| p.id() == id)
    }

    fn save(&mut self) {
        if let Some(path) = &self.save_to
            && store_saved(path, &self.saved).is_err()
        {
            self.note = "Link couldn't save the list of paired PCs, so you may need to pair again next time.".into();
        }
    }

    /// A PC this one is paired with. A saved PC that asks to pair again
    /// stays paired (and keeps its sound) until the new pairing finishes, so
    /// a faked ask can't cut the sound off. Being saved isn't enough on its
    /// own: the PC must also have proven its key in a live session, or one
    /// faked hello would move its saved address and open the mix it gets.
    fn paired_here(&self, id: LinkId) -> bool {
        self.link.peer(id).is_some_and(|p| p.state == PeerState::Paired)
            || (self.saved.iter().any(|s| s.id() == id) && self.link.pairings().iter().any(|(p, _, _)| *p == id))
    }

    fn around(&self, id: LinkId) -> bool {
        self.paired_here(id) && self.link.quiet_us(id).is_some_and(|q| q < GONE_US)
    }

    fn tick(&mut self) {
        let now = self.link.clock();
        if now.saturating_sub(self.last_find) >= FIND_EVERY_US || self.last_find == 0 {
            self.last_find = now.max(1);
            for to in self.find_at.clone() {
                let _ = self.link.find_on_network(to);
            }
        }
        for ev in self.link.poll() {
            match ev {
                LinkEvent::Found(_) => {}
                LinkEvent::PairingAsked(id) => {
                    self.asked = Some(id);
                    // Only when this PC has a box to type the code in: if
                    // both PCs pressed Pair at once, this one may be showing
                    // its own code instead.
                    if self.link.peer(id).is_some_and(|p| p.state == PeerState::WaitingForCode) {
                        self.note = "A PC wants to pair: type the code it shows. Only do this if you asked it to pair.".into();
                    }
                }
                LinkEvent::Paired(id) => {
                    self.report.clear();
                    if self.asked == Some(id) {
                        self.asked = None;
                    }
                    self.note = String::new();
                    // Remember it, keeping earlier choices if it was paired before.
                    let saved_key = self.link.pairings().into_iter().find(|(pid, _, _)| *pid == id);
                    if let Some((_, key, name)) = saved_key {
                        let address = self.link.peer_addr(id).map(|a| a.to_string()).unwrap_or_default();
                        if let Some(s) = self.saved_mut(id) {
                            // A PC paired before keeps its saved name here: a
                            // new name is taken below once it's steady.
                            s.key = key;
                            s.address = address;
                        } else {
                            if self.saved.len() >= MAX_SAVED {
                                self.saved.remove(0);
                            }
                            self.saved.push(SavedPc { key, name: clean_name(&name), address, way: Way::Send, mix: "stream".into() });
                        }
                        self.save();
                    }
                }
                LinkEvent::WrongCode(_) => self.note = "That code didn't match. Check the code on the other PC and type it again.".into(),
                LinkEvent::PairingFailed(id) => {
                    if self.asked == Some(id) {
                        self.asked = None;
                    }
                    self.note = "Pairing stopped (too many wrong codes, the code ran out, or the lock refused it). Press Pair to start again.".into();
                    self.report = crate::link_net::failure_report("pairing", "pairing stopped before the keys were swapped", Some(&self.link.totals()));
                }
                LinkEvent::Forgotten(id) => {
                    // The other PC removed this one: forget it here too.
                    if self.saved.iter().any(|p| p.id() == id) {
                        self.saved.retain(|p| p.id() != id);
                        self.save();
                        self.note = "A paired PC removed this PC, so it was removed here too.".into();
                    }
                    self.out.remove(&id);
                    self.playing.remove(&id);
                }
            }
        }
        // Keep saved PCs' addresses and names up to date when they move or
        // the other PC is renamed. Only a paired PC at its known address
        // can rename itself (see Hello in link_udp), but a hello isn't
        // proven, so a new name is only taken once it has stayed the same
        // for a while, and at most once a minute (NameWatch). Until then the
        // saved name is used everywhere: the list, the page and the Link
        // device's label.
        let mut moved = false;
        let now = Instant::now();
        self.names.retain(|id, _| self.saved.iter().any(|s| s.id() == *id));
        for i in 0..self.saved.len() {
            let id = self.saved[i].id();
            let proven = self.paired_here(id);
            let said = self.link.peer(id).map(|p| clean_name(&p.name)).unwrap_or_default();
            let new_name = self.names.entry(id).or_default().update(&said, &self.saved[i].name, proven, now);
            if !proven {
                continue;
            }
            if let Some(a) = self.link.peer_addr(id).map(|a| a.to_string())
                && self.saved[i].address != a
            {
                self.saved[i].address = a;
                moved = true;
            }
            if let Some(name) = new_name {
                self.saved[i].name = name;
                moved = true;
                // Made again with the new name, so the Link device's label
                // says the same as the page.
                self.playing.remove(&id);
            }
        }
        if moved {
            self.save();
        }
        let ov = self.link.totals().other_version;
        if ov != self.other_version.0 {
            self.other_version = (ov, Some(Instant::now()));
        }
        self.tell_wants();
        self.move_sound();
    }

    /// Tell each paired PC whether this PC plays its sound (Receive or
    /// Both), so it sends nothing otherwise. Cheap when nothing changed; a
    /// change goes out at once.
    fn tell_wants(&mut self) {
        for p in &self.saved {
            self.link.set_wants_sound(p.id(), p.way.receives());
        }
    }

    /// Read the mixes that paired PCs are set to get, send them, and play
    /// what paired PCs send.
    fn move_sound(&mut self) {
        let plans: Vec<(LinkId, Way, String, String)> = self.saved.iter().map(|p| (p.id(), p.way, p.mix.clone(), p.name.clone())).collect();
        // Which mixes are wanted right now: only while a PC that plays one
        // is there (a PC set to Off or Send only there gets nothing, see
        // `tell_wants`).
        let mut wanted: Vec<String> = Vec::new();
        for (id, way, mix, _) in &plans {
            if way.sends() && self.around(*id) && self.link.peer_wants_sound(*id) && !wanted.contains(mix) {
                wanted.push(mix.clone());
            }
        }
        self.mixes.retain(|k, _| wanted.contains(k));
        if self.mix_trouble.as_ref().is_some_and(|t| !wanted.contains(t)) {
            self.mix_trouble = None;
        }
        // A mix that stopped (it's missing, or PipeWire restarted) is
        // dropped, said on the page, and opened again in a moment.
        let dead: Vec<String> = self.mixes.iter().filter(|(_, m)| !m.alive()).map(|(k, _)| k.clone()).collect();
        let soon = Instant::now() + REOPEN_AFTER;
        for key in dead {
            self.mixes.remove(&key);
            self.retry_mix.insert(key.clone(), soon);
            self.mix_trouble = Some(key);
        }
        self.retry_mix.retain(|k, at| wanted.contains(k) && *at > Instant::now());
        for key in &wanted {
            if !self.mixes.contains_key(key) && !self.retry_mix.contains_key(key) {
                let Some(node) = mix_node(key) else { continue };
                match (self.sound.open_mix)(node) {
                    // The trouble note goes once sound actually comes in.
                    Some(m) => {
                        self.mixes.insert(key.clone(), m);
                    }
                    None => {
                        self.retry_mix.insert(key.clone(), soon);
                        self.mix_trouble = Some(key.clone());
                    }
                }
            }
        }
        // Each mix: every block that's ready goes to every PC that wants it.
        let now = self.link.clock();
        let keys: Vec<String> = self.mixes.keys().cloned().collect();
        for key in keys {
            while let Some(samples) = self.mixes.get_mut(&key).and_then(|m| m.take_block()) {
                if samples.len() != BLOCK_SAMPLES {
                    continue;
                }
                if self.mix_trouble.as_deref() == Some(key.as_str()) {
                    self.mix_trouble = None;
                }
                for (id, way, mix, _) in &plans {
                    // The block count only goes on for blocks that go, so
                    // the other PC sees no gap when it starts playing again.
                    if *mix != key || !way.sends() || !self.around(*id) || !self.link.peer_wants_sound(*id) {
                        continue;
                    }
                    let o = self.out.entry(*id).or_insert(Outgoing { seq: 0 });
                    let b = Block { seq: o.seq, sent_us: now, samples: samples.clone() };
                    o.seq = o.seq.wrapping_add(1);
                    if self.link.send(*id, &b).is_ok() {
                        *self.sent.entry(*id).or_default() += 1;
                    }
                }
            }
        }
        // Forget the block count only for PCs no longer in the list. A PC
        // switched to Off or Receive and back keeps counting from where it
        // was: starting again at 0 in the same session would make the other
        // PC drop the new blocks as late (nothing is sent meanwhile; the
        // loop above sends only to PCs set to get sound).
        self.out.retain(|id, _| plans.iter().any(|(p, _, _, _)| p == id));
        // Play what paired PCs send, if this PC is set to receive from them.
        // A Link device that stopped (PipeWire restarted) is made again in a
        // moment.
        let dead: Vec<LinkId> = self.playing.iter().filter(|(_, o)| !o.alive()).map(|(id, _)| *id).collect();
        for id in dead {
            self.playing.remove(&id);
            self.retry_out.insert(id, soon);
        }
        self.retry_out.retain(|_, at| *at > Instant::now());
        for (id, way, _, name) in &plans {
            if !way.receives() || !self.paired_here(*id) {
                self.playing.remove(id);
                while self.link.play(*id, now).is_some() {}
                continue;
            }
            while let Some(b) = self.link.play(*id, now) {
                if !self.playing.contains_key(id) {
                    if self.retry_out.contains_key(id) {
                        // Nowhere to play it yet.
                        continue;
                    }
                    let node = format!("lantern_audio.link.from.{}", hex(&id.0[..4]));
                    let label = format!("Lantern Link: from {name}");
                    match (self.sound.open_out)(&node, &label) {
                        Some(o) => {
                            self.playing.insert(*id, o);
                        }
                        None => {
                            self.retry_out.insert(*id, soon);
                            continue;
                        }
                    }
                }
                if let Some(o) = self.playing.get_mut(id) {
                    o.push(&b.samples);
                }
            }
        }
    }

    fn snapshot(&self) -> Value {
        let pcs: Vec<Value> = self
            .link
            .peers()
            .into_iter()
            // A saved PC always shows (as away until it proves its key); a
            // PC that isn't saved shows while it's heard from.
            .filter(|p| {
                self.saved.iter().any(|s| s.id() == p.id) || p.state != PeerState::Found || self.link.quiet_us(p.id).is_some_and(|q| q < GONE_US)
            })
            .map(|p| {
                let saved = self.saved.iter().find(|s| s.id() == p.id);
                let state = match &p.state {
                    // A saved PC is remembered as Found until it starts a
                    // session: it's paired, just not around (or not proven).
                    PeerState::Found if saved.is_some() => "away",
                    PeerState::Found => "found",
                    PeerState::ShowingCode { .. } => "showing",
                    PeerState::WaitingForCode => "waiting",
                    PeerState::Paired => "paired",
                };
                let code = if let PeerState::ShowingCode { code } = &p.state { code.clone() } else { String::new() };
                let s = self.link.stats(p.id);
                json!({
                    "id": hex(&p.id.0),
                    "short": p.id.short(),
                    // A saved PC goes by its saved name (see NameWatch).
                    "name": saved.map(|s| s.name.clone()).unwrap_or_else(|| p.name.clone()),
                    // Shown only when the person presses Show.
                    "address": p.address,
                    "state": state,
                    "code": code,
                    "here": self.around(p.id) || (state != "away" && p.state != PeerState::Paired && self.link.quiet_us(p.id).is_some_and(|q| q < GONE_US)),
                    "saved": saved.is_some(),
                    "way": saved.map(|s| s.way.key()).unwrap_or("send"),
                    "mix": saved.map(|s| s.mix.as_str()).unwrap_or("stream"),
                    "mixName": mix_label(saved.map(|s| s.mix.as_str()).unwrap_or("stream")),
                    "sent": self.sent.get(&p.id).copied().unwrap_or(0),
                    "received": s.received,
                    "played": s.played,
                    "lost": s.lost,
                    "delayMs": s.delay_ms_avg,
                    "locked": self.link.sound_locked(p.id).unwrap_or(true),
                    "playing": self.playing.contains_key(&p.id),
                    // That PC plays this one's sound (it's set to Receive or
                    // Both there), so sound goes to it.
                    "theyPlay": self.link.peer_wants_sound(p.id),
                })
            })
            .collect();
        // Saved PCs that aren't around still show, so they can be removed.
        let away: Vec<Value> = self
            .saved
            .iter()
            .filter(|s| self.link.peer(s.id()).is_none())
            .map(|s| json!({ "id": hex(&s.id().0), "short": s.id().short(), "name": s.name, "address": s.address, "state": "away", "code": "",
                             "here": false, "saved": true, "way": s.way.key(), "mix": s.mix, "mixName": mix_label(&s.mix),
                             "sent": 0, "received": 0, "played": 0, "lost": 0, "delayMs": 0.0, "locked": true, "playing": false, "theyPlay": false }))
            .collect();
        let mut all = pcs;
        all.extend(away);
        json!({
            "on": true,
            "me": { "short": self.link.id().short(), "name": self.link.pc_name() },
            "pcs": all,
            "asked": self.asked.map(|a| hex(&a.0)).unwrap_or_default(),
            "note": self.note,
            "report": self.report,
            "lockReal": self.link.lock_is_real(),
            "lockSound": self.lock_sound,
            "mixTrouble": self.mix_trouble.as_deref().map(mix_label).unwrap_or(""),
            // A copy of another version of Lantern Link spoke lately.
            "otherVersion": self.other_version.1.is_some_and(|t| t.elapsed() < OTHER_VERSION_SHOWN),
        })
    }
}

/// Lantern Link with other Lantern Audio copies at home, running in the
/// background while it's on.
pub struct LinkLive {
    state: Arc<Mutex<LiveState>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// The broadcast addresses to find PCs at: the whole home network.
pub fn home_broadcast(port: u16) -> Vec<SocketAddr> {
    vec![SocketAddr::from(([255, 255, 255, 255], port))]
}

impl LinkLive {
    /// Start Link with this install's lock, its name on the network, and the
    /// saved list at `save_to` (None in tests that don't save).
    pub fn start(
        name: &str,
        bind: &str,
        lock: NoiseLock,
        find_at: Vec<SocketAddr>,
        save_to: Option<PathBuf>,
        sound: SoundSystem,
    ) -> Result<LinkLive, LinkError> {
        let mut link = UdpLink::with_lock(&clean_name(name), bind, Box::new(lock)).map_err(|e| match e {
            LinkError::Io(m) if m.contains("in use") => LinkError::Io(format!(
                "Link's port ({}) is already in use. Is another copy of Lantern Audio already open on this PC?",
                bind.rsplit(':').next().unwrap_or("")
            )),
            other => other,
        })?;
        let saved = save_to.as_deref().map(load_saved).unwrap_or_default();
        // Privacy first: paired PCs send this PC nothing until it says it
        // plays their sound (before any PC pairs or comes back).
        link.only_wanted_sound();
        for p in &saved {
            let _ = link.remember(p.id(), p.key, &p.name, &p.address);
            link.set_wants_sound(p.id(), p.way.receives());
        }
        let state = Arc::new(Mutex::new(LiveState {
            link,
            sound,
            saved,
            save_to,
            find_at,
            last_find: 0,
            mixes: HashMap::new(),
            out: HashMap::new(),
            playing: HashMap::new(),
            asked: None,
            note: String::new(),
            report: String::new(),
            lock_sound: true,
            sent: HashMap::new(),
            mix_trouble: None,
            retry_mix: HashMap::new(),
            retry_out: HashMap::new(),
            other_version: (0, None),
            names: HashMap::new(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sp) = (state.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("lantern-link-live".into())
            .spawn(move || {
                while !sp.load(Ordering::Relaxed) {
                    if let Ok(mut s) = st.lock() {
                        s.tick();
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
            .map_err(|e| LinkError::Io(e.to_string()))?;
        Ok(LinkLive { state, stop, thread: Some(thread) })
    }

    fn with<T>(&self, f: impl FnOnce(&mut LiveState) -> T) -> T {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s)
    }

    fn id_of(s: &LiveState, id: &str) -> Option<LinkId> {
        let want = unhex::<16>(id)?;
        let id = LinkId(want);
        (s.link.peer(id).is_some() || s.saved.iter().any(|p| p.id() == id)).then_some(id)
    }

    /// Ask a found PC to pair: this PC shows a code to type on that PC.
    pub fn pair(&self, id: &str) -> Result<String, LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            s.link.start_pairing(id)
        })
    }

    /// Type the code the other PC shows.
    pub fn enter_code(&self, id: &str, code: &str) -> Result<(), LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            s.link.enter_code(id, code)
        })
    }

    /// Remove a paired PC: it's told, and it's taken off the saved list.
    pub fn forget(&self, id: &str) -> Result<(), LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            let _ = s.link.forget(id);
            s.saved.retain(|p| p.id() != id);
            s.out.remove(&id);
            s.playing.remove(&id);
            s.save();
            Ok(())
        })
    }

    /// Send, Receive, Both or Off for a paired PC.
    pub fn set_way(&self, id: &str, way: Way) -> Result<(), LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            let p = s.saved_mut(id).ok_or(LinkError::NotPaired)?;
            p.way = way;
            s.save();
            s.link.set_wants_sound(id, way.receives());
            Ok(())
        })
    }

    /// Which mix to send to a paired PC.
    pub fn set_mix(&self, id: &str, mix: &str) -> Result<(), LinkError> {
        self.with(|s| {
            mix_node(mix).ok_or(LinkError::Io("That mix doesn't exist.".into()))?;
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            let p = s.saved_mut(id).ok_or(LinkError::NotPaired)?;
            p.mix = mix.into();
            s.save();
            Ok(())
        })
    }

    /// Lock the sound at home too (the default), or not.
    pub fn set_lock_sound(&self, on: bool) {
        self.with(|s| {
            s.lock_sound = on;
            s.link.set_lock_sound(on);
        })
    }

    /// Look for PCs again now.
    pub fn find_now(&self) {
        self.with(|s| s.last_find = 0)
    }

    pub fn snapshot(&self) -> Value {
        self.with(|s| s.snapshot())
    }

    /// Where this copy listens (for the self-test's pretend partner).
    pub fn local_addr(&self) -> SocketAddr {
        self.with(|s| s.link.address().parse().unwrap_or_else(|_| SocketAddr::from(([127, 0, 0, 1], 0))))
    }

    /// Also say hello here when looking for PCs (self-test).
    pub fn also_find_at(&self, at: SocketAddr) {
        self.with(|s| {
            if !s.find_at.contains(&at) {
                s.find_at.push(at);
            }
            s.last_find = 0;
        })
    }

    /// This copy's id, as the page and the calls above use it.
    pub fn my_id(&self) -> String {
        self.with(|s| hex(&s.link.id().0))
    }
}

/// Pretend sound for the self-test: a steady tone in, and sound out that
/// goes nowhere.
pub fn test_sound_system() -> SoundSystem {
    struct Tone {
        n: u32,
        start: std::time::Instant,
    }
    impl MixIn for Tone {
        fn take_block(&mut self) -> Option<Vec<i16>> {
            let due = (self.start.elapsed().as_micros() as u64 / BLOCK_US) as u32;
            if self.n >= due {
                return None;
            }
            self.n += 1;
            Some(demo_block(self.n, 0).samples)
        }
    }
    struct Nowhere;
    impl SoundOut for Nowhere {
        fn push(&mut self, _: &[i16]) {}
    }
    SoundSystem {
        open_mix: Box::new(|_| Some(Box::new(Tone { n: 0, start: std::time::Instant::now() }) as Box<dyn MixIn>)),
        open_out: Box::new(|_, _| Some(Box::new(Nowhere) as Box<dyn SoundOut>)),
    }
}

impl Drop for LinkLive {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        // Close the mixes being read and the Link devices. Nothing is sent
        // to paired PCs (a goodbye would unpair them); they see this PC
        // gone after a short while.
        self.with(|s| {
            s.mixes.clear();
            s.playing.clear();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    /// A pretend mix: a steady tone, one block every 5 ms, until the
    /// pretend PipeWire goes down.
    struct ToneMix {
        n: u32,
        start: Instant,
        down: Arc<AtomicBool>,
    }
    impl MixIn for ToneMix {
        fn alive(&self) -> bool {
            !self.down.load(Ordering::Relaxed)
        }
        fn take_block(&mut self) -> Option<Vec<i16>> {
            if !self.alive() {
                return None;
            }
            let due = (self.start.elapsed().as_micros() as u64 / BLOCK_US) as u32;
            if self.n >= due {
                return None;
            }
            self.n += 1;
            Some(demo_block(self.n, 0).samples)
        }
    }

    #[derive(Default, Clone)]
    struct Heard {
        blocks: Arc<AtomicUsize>,
        opened: Arc<Mutex<Vec<(String, String)>>>,
        mixes: Arc<Mutex<Vec<String>>>,
        /// The pretend PipeWire is down: everything opened stops at once.
        down: Arc<AtomicBool>,
    }
    struct Out(Arc<AtomicUsize>, Arc<AtomicBool>);
    impl SoundOut for Out {
        fn push(&mut self, s: &[i16]) {
            assert_eq!(s.len(), BLOCK_SAMPLES);
            if self.alive() {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        fn alive(&self) -> bool {
            !self.1.load(Ordering::Relaxed)
        }
    }

    fn fake(h: &Heard) -> SoundSystem {
        let (m, o, b) = (h.mixes.clone(), h.opened.clone(), h.blocks.clone());
        let (d1, d2) = (h.down.clone(), h.down.clone());
        SoundSystem {
            open_mix: Box::new(move |node| {
                m.lock().unwrap().push(node.to_string());
                Some(Box::new(ToneMix { n: 0, start: Instant::now(), down: d1.clone() }) as Box<dyn MixIn>)
            }),
            open_out: Box::new(move |node, label| {
                o.lock().unwrap().push((node.to_string(), label.to_string()));
                Some(Box::new(Out(b.clone(), d2.clone())) as Box<dyn SoundOut>)
            }),
        }
    }

    fn free_port() -> u16 {
        std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    struct Pc {
        live: LinkLive,
        heard: Heard,
        port: u16,
    }

    /// Two copies on this PC; each "finds" the other at its port.
    fn two(dir: Option<&Path>) -> (Pc, Pc) {
        let (pa, pb) = (free_port(), free_port());
        let mk = |name: &str, me: u16, other: u16, file: &str| {
            let heard = Heard::default();
            let live = LinkLive::start(
                name,
                &format!("127.0.0.1:{me}"),
                NoiseLock::generate().unwrap(),
                vec![SocketAddr::from(([127, 0, 0, 1], other))],
                dir.map(|d| d.join(file)),
                fake(&heard),
            )
            .unwrap();
            Pc { live, heard, port: me }
        };
        (mk("Gaming PC", pa, pb, "a.json"), mk("Stream PC", pb, pa, "b.json"))
    }

    fn wait(cond: impl FnMut() -> bool) -> bool {
        wait_up_to(Duration::from_secs(10), cond)
    }

    fn wait_up_to(limit: Duration, mut cond: impl FnMut() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < limit {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    fn pc<'a>(v: &'a Value, name: &str) -> Option<&'a Value> {
        v["pcs"].as_array()?.iter().find(|p| p["name"] == name)
    }

    /// Blocks that came over the network to `at` from the PC with this id.
    fn received(at: &Pc, from: &str) -> u64 {
        let id = LinkId(unhex::<16>(from).unwrap());
        at.live.with(|s| s.link.stats(id).received)
    }

    /// Pair a with b: a asks, b types the code.
    fn pair(a: &Pc, b: &Pc) -> (String, String) {
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").is_some() && pc(&b.live.snapshot(), "Gaming PC").is_some()), "they find each other");
        let b_id = pc(&a.live.snapshot(), "Stream PC").unwrap()["id"].as_str().unwrap().to_string();
        let a_id = pc(&b.live.snapshot(), "Gaming PC").unwrap()["id"].as_str().unwrap().to_string();
        let code = a.live.pair(&b_id).unwrap();
        assert!(wait(|| b.live.snapshot()["asked"] == a_id.as_str()), "b is asked to type the code");
        b.live.enter_code(&a_id, &code).unwrap();
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").is_some_and(|p| p["state"] == "paired" && p["saved"] == true)
            && pc(&b.live.snapshot(), "Gaming PC").is_some_and(|p| p["state"] == "paired" && p["saved"] == true)));
        (a_id, b_id)
    }

    #[test]
    fn a_faked_hello_from_a_saved_pc_moves_nothing_and_opens_no_mix() {
        let dir = std::env::temp_dir().join(format!("lantern-link-spoof-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let b_id = {
            let (a, b) = two(Some(&dir));
            pair(&a, &b).1
        };
        // The saved PC is off. Someone else on the home network says hello
        // with its id (an id is public; only the key proves who it is).
        let heard = Heard::default();
        let me = free_port();
        let a = LinkLive::start("Gaming PC", &format!("127.0.0.1:{me}"), NoiseLock::generate().unwrap(), vec![], Some(dir.join("a.json")), fake(&heard)).unwrap();
        let spoof = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let spoof_addr = spoof.local_addr().unwrap().to_string();
        let mut hello = b"LLNK".to_vec();
        hello.extend_from_slice(&[2, 1]);
        hello.extend_from_slice(&unhex::<16>(&b_id).unwrap());
        hello.push(9);
        hello.extend_from_slice(b"Stream PC");
        assert!(
            wait(|| {
                let _ = spoof.send_to(&hello, ("127.0.0.1", me));
                pc(&a.snapshot(), "Stream PC").is_some_and(|p| p["address"] == spoof_addr.as_str())
            }),
            "the hello is heard"
        );
        // Give the live loop time to act on it.
        for _ in 0..30 {
            let _ = spoof.send_to(&hello, ("127.0.0.1", me));
            std::thread::sleep(Duration::from_millis(10));
        }
        let saved = std::fs::read_to_string(dir.join("a.json")).unwrap();
        assert!(!saved.contains(&spoof_addr), "an unproven hello moved the saved address: {saved}");
        assert!(heard.mixes.lock().unwrap().is_empty(), "no mix is opened for an unproven PC");
        assert_ne!(pc(&a.snapshot(), "Stream PC").unwrap()["state"], "paired", "an unproven PC isn't shown as paired");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_paired_pc_asking_to_pair_again_keeps_its_sound() {
        let (a, b) = two(None);
        let (a_id, b_id) = pair(&a, &b);
        b.live.set_way(&a_id, Way::Receive).unwrap();
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > 100));
        let _code = a.live.pair(&b_id).unwrap();
        assert!(wait(|| b.live.snapshot()["asked"] == a_id.as_str()), "b is asked again");
        let n = b.heard.blocks.load(Ordering::Relaxed);
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > n + 200), "the sound keeps playing while the new ask waits");
    }

    #[test]
    fn two_copies_find_pair_and_send_the_stream_mix_one_way() {
        let (a, b) = two(None);
        let (a_id, b_id) = pair(&a, &b);
        // New pairs start as Send both sides; b only plays what it's set to receive.
        assert_eq!(pc(&a.live.snapshot(), "Stream PC").unwrap()["way"], "send");
        b.live.set_way(&a_id, Way::Receive).unwrap();
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > 200), "b plays the stream mix from a");
        assert_eq!(a.heard.mixes.lock().unwrap().as_slice(), ["lantern_audio.mic.stream"], "a reads only the Stream mix, after Main Out's Stream fader");
        let opened = b.heard.opened.lock().unwrap().clone();
        assert_eq!(opened.len(), 1);
        assert!(opened[0].0.starts_with("lantern_audio.link.from."));
        assert_eq!(opened[0].1, "Lantern Link: from Gaming PC");
        assert_eq!(a.heard.blocks.load(Ordering::Relaxed), 0, "a isn't receiving, so it plays nothing");
        let s = pc(&b.live.snapshot(), "Gaming PC").unwrap().clone();
        assert_eq!(s["locked"], true, "the sound is locked");
        assert!(s["lost"].as_u64().unwrap() < 5, "{s}");
        let _ = b_id;
    }

    #[test]
    fn sound_starts_again_after_pipewire_restarts() {
        let (a, b) = two(None);
        let (a_id, _) = pair(&a, &b);
        b.live.set_way(&a_id, Way::Receive).unwrap();
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > 100), "b plays the stream mix from a");
        // PipeWire goes down on both PCs: the mix and the Link device stop,
        // and the page says the mix is in trouble.
        a.heard.down.store(true, Ordering::Relaxed);
        b.heard.down.store(true, Ordering::Relaxed);
        assert!(wait(|| a.live.snapshot()["mixTrouble"] == "Stream mix"), "{}", a.live.snapshot());
        // While it's down, opening is tried about every 2 s, not every tick.
        let tries = a.heard.mixes.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(3000));
        let more = a.heard.mixes.lock().unwrap().len() - tries;
        assert!(more <= 2, "{more} tries in 3 s");
        let outs = b.heard.opened.lock().unwrap().len();
        // PipeWire is back: both are opened again and the sound plays.
        a.heard.down.store(false, Ordering::Relaxed);
        b.heard.down.store(false, Ordering::Relaxed);
        let heard = b.heard.blocks.load(Ordering::Relaxed);
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > heard + 100), "the sound plays again");
        assert!(b.heard.opened.lock().unwrap().len() > outs, "b made its Link device again");
        assert!(wait(|| a.live.snapshot()["mixTrouble"] == ""), "{}", a.live.snapshot());
        assert!(a.heard.mixes.lock().unwrap().iter().all(|m| m == "lantern_audio.mic.stream"), "only the chosen mix is ever opened");
    }

    #[test]
    fn both_ways_and_off() {
        let (a, b) = two(None);
        let (a_id, b_id) = pair(&a, &b);
        b.live.set_mix(&a_id, "voicechat").unwrap();
        a.live.set_way(&b_id, Way::Both).unwrap();
        b.live.set_way(&a_id, Way::Both).unwrap();
        assert!(wait(|| a.heard.blocks.load(Ordering::Relaxed) > 100 && b.heard.blocks.load(Ordering::Relaxed) > 100), "sound goes both ways");
        assert!(wait(|| b.heard.mixes.lock().unwrap().last().map(String::as_str) == Some("lantern_audio.mix.voicechat")), "b sends the mix chosen for a");
        // Off: nothing more is sent or played.
        a.live.set_way(&b_id, Way::Off).unwrap();
        b.live.set_way(&a_id, Way::Off).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let (na, nb) = (a.heard.blocks.load(Ordering::Relaxed), b.heard.blocks.load(Ordering::Relaxed));
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(a.heard.blocks.load(Ordering::Relaxed), na);
        assert_eq!(b.heard.blocks.load(Ordering::Relaxed), nb);
        assert!(a.live.set_mix(&b_id, "nope").is_err());
        // Changing the mix while sending switches to the new one (once b
        // plays it again: a reads no mix for a PC that doesn't).
        a.live.set_way(&b_id, Way::Both).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(a.heard.mixes.lock().unwrap().len(), 1, "no mix is read while b plays nothing");
        b.live.set_way(&a_id, Way::Receive).unwrap();
        assert!(wait(|| a.heard.mixes.lock().unwrap().len() == 2));
        a.live.set_mix(&b_id, "you").unwrap();
        assert!(wait(|| a.heard.mixes.lock().unwrap().last().map(String::as_str) == Some("lantern_audio.mix.you")));
    }

    #[test]
    fn sending_but_not_receiving_plays_nothing() {
        let (a, b) = two(None);
        let (_a_id, _b_id) = pair(&a, &b);
        // Both left on Send: neither plays, so nothing is read or sent.
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(a.heard.blocks.load(Ordering::Relaxed), 0);
        assert_eq!(b.heard.blocks.load(Ordering::Relaxed), 0);
        assert!(b.heard.opened.lock().unwrap().is_empty(), "no device is made for sound that isn't wanted");
        assert!(a.heard.mixes.lock().unwrap().is_empty() && b.heard.mixes.lock().unwrap().is_empty(), "no mix is read for a PC that doesn't play it");
        assert_eq!(received(&a, &_b_id) + received(&b, &_a_id), 0, "nothing went over the network");
    }

    #[test]
    fn a_wrong_code_pairs_nothing() {
        let (a, b) = two(None);
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").is_some() && pc(&b.live.snapshot(), "Gaming PC").is_some()));
        let b_id = pc(&a.live.snapshot(), "Stream PC").unwrap()["id"].as_str().unwrap().to_string();
        let a_id = pc(&b.live.snapshot(), "Gaming PC").unwrap()["id"].as_str().unwrap().to_string();
        let code = a.live.pair(&b_id).unwrap();
        assert!(wait(|| b.live.snapshot()["asked"] == a_id.as_str()));
        let wrong = if code == "000000" { "111111" } else { "000000" };
        let _ = b.live.enter_code(&a_id, wrong);
        assert!(wait(|| b.live.snapshot()["note"].as_str().unwrap().contains("didn't match")));
        std::thread::sleep(Duration::from_millis(300));
        assert_ne!(pc(&b.live.snapshot(), "Gaming PC").unwrap()["state"], "paired");
        assert_eq!(pc(&b.live.snapshot(), "Gaming PC").unwrap()["saved"], false);
    }

    #[test]
    fn a_saved_pc_with_a_different_key_is_not_paired_and_can_be_removed() {
        let dir = std::env::temp_dir().join(format!("lantern-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (pa, pb);
        {
            let (a, b) = two(Some(&dir));
            let (a_id, _) = pair(&a, &b);
            b.live.set_way(&a_id, Way::Receive).unwrap();
            pa = a.port;
            pb = b.port;
        }
        // The saved file is this user's only, holds no secret key, and
        // keeps the choice made.
        let file = dir.join("b.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let saved = load_saved(&file);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "Gaming PC");
        assert_eq!(saved[0].way, Way::Receive);
        // Both start again with new locks: the old pairing can't be used
        // by a different key, so the saved PC shows as away (paired, not
        // around), not paired and not as a PC to pair with.
        let heard = Heard::default();
        let b2 = LinkLive::start("Stream PC", &format!("127.0.0.1:{pb}"), NoiseLock::generate().unwrap(), vec![SocketAddr::from(([127, 0, 0, 1], pa))], Some(file.clone()), fake(&heard)).unwrap();
        let snap = b2.snapshot();
        let p = pc(&snap, "Gaming PC").unwrap();
        assert_eq!(p["saved"], true);
        assert_eq!(p["state"], "away", "nothing is paired until the saved PC proves its key: {p}");
        assert_eq!(p["here"], false);
        // Removing it takes it off the list.
        b2.forget(p["id"].as_str().unwrap()).unwrap();
        assert!(pc(&b2.snapshot(), "Gaming PC").is_none());
        assert!(load_saved(&file).is_empty());
        drop(b2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_same_two_pcs_pair_again_by_themselves_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("lantern-live-again-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (pa, pb) = (free_port(), free_port());
        let start = |name: &str, me: u16, other: u16, tag: &str, heard: &Heard| {
            let lock = lantern_lock::key_file::load_or_make(&dir.join(format!("{tag}.key"))).unwrap();
            LinkLive::start(name, &format!("127.0.0.1:{me}"), lock, vec![SocketAddr::from(([127, 0, 0, 1], other))], Some(dir.join(format!("{tag}.json"))), fake(heard)).unwrap()
        };
        {
            let (ha, hb) = (Heard::default(), Heard::default());
            let a = Pc { live: start("Gaming PC", pa, pb, "a", &ha), heard: ha, port: pa };
            let b = Pc { live: start("Stream PC", pb, pa, "b", &hb), heard: hb, port: pb };
            let (a_id, _) = pair(&a, &b);
            b.live.set_way(&a_id, Way::Receive).unwrap();
        }
        let (ha, hb) = (Heard::default(), Heard::default());
        let a = start("Gaming PC", pa, pb, "a", &ha);
        let b = start("Stream PC", pb, pa, "b", &hb);
        assert!(
            wait(|| pc(&a.snapshot(), "Stream PC").is_some_and(|p| p["state"] == "paired") && pc(&b.snapshot(), "Gaming PC").is_some_and(|p| p["state"] == "paired")),
            "no code needed the second time: {} / {}",
            a.snapshot(),
            b.snapshot()
        );
        assert!(wait(|| hb.blocks.load(Ordering::Relaxed) > 100), "and the sound starts again as it was set");
        drop((a, b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A PC that stops sending (Off or Receive) and starts again goes on
    /// counting its blocks, so the other PC plays them at once instead of
    /// dropping them as late.
    #[test]
    fn switching_sending_off_and_on_again_keeps_the_sound_playing() {
        let (a, b) = two(None);
        let (a_id, b_id) = pair(&a, &b);
        b.live.set_way(&a_id, Way::Receive).unwrap();
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > 100));
        a.live.set_way(&b_id, Way::Off).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        a.live.set_way(&b_id, Way::Send).unwrap();
        let n = b.heard.blocks.load(Ordering::Relaxed);
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > n + 100), "the sound plays again");
        let id = LinkId(unhex::<16>(&a_id).unwrap());
        let late = b.live.state.lock().unwrap().link.stats(id).late;
        assert!(late < 10, "{late} blocks dropped as late");
    }

    /// When the other PC is renamed, the saved list and the Link device's
    /// label take the new name, as the page does.
    #[test]
    fn a_renamed_pc_gets_its_new_name_everywhere() {
        let dir = std::env::temp_dir().join(format!("lantern-live-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (pa, pb) = (free_port(), free_port());
        let start = |name: &str, me: u16, other: u16, tag: &str, heard: &Heard| {
            let lock = lantern_lock::key_file::load_or_make(&dir.join(format!("{tag}.key"))).unwrap();
            LinkLive::start(name, &format!("127.0.0.1:{me}"), lock, vec![SocketAddr::from(([127, 0, 0, 1], other))], Some(dir.join(format!("{tag}.json"))), fake(heard)).unwrap()
        };
        let (ha, hb) = (Heard::default(), Heard::default());
        let a = Pc { live: start("Gaming PC", pa, pb, "a", &ha), heard: ha.clone(), port: pa };
        let b = Pc { live: start("Stream PC", pb, pa, "b", &hb), heard: hb, port: pb };
        let (_, b_id) = pair(&a, &b);
        a.live.set_way(&b_id, Way::Receive).unwrap();
        let label = |h: &Heard| h.opened.lock().unwrap().last().map(|(_, l)| l.clone());
        assert!(wait(|| label(&ha).as_deref() == Some("Lantern Link: from Stream PC")));
        drop(b);
        let hb2 = Heard::default();
        let b2 = start("Studio PC", pb, pa, "b", &hb2);
        // The new name is taken once it has stayed the same for a while.
        let long = Duration::from_secs(20);
        assert!(wait_up_to(long, || load_saved(&dir.join("a.json")).first().is_some_and(|s| s.name == "Studio PC")), "saved under the new name");
        assert!(wait(|| label(&ha).as_deref() == Some("Lantern Link: from Studio PC")), "{:?}", ha.opened.lock().unwrap());
        assert!(wait(|| pc(&a.live.snapshot(), "Studio PC").is_some_and(|p| p["playing"] == true)));
        drop((a, b2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A saved PC's new name is only taken once it's steady and proven, and
    /// at most once a minute: names that keep changing (faked hellos) never
    /// touch the saved list or the Link device.
    #[test]
    fn a_new_name_is_taken_only_once_steady_and_proven() {
        let t0 = Instant::now();
        let s = |n: u64| t0 + Duration::from_millis(n);
        let mut w = NameWatch::default();
        // The same name as saved: nothing to do.
        assert_eq!(w.update("Stream PC", "Stream PC", true, s(0)), None);
        // Names that keep changing are never taken.
        for i in 0..100u64 {
            let n = if i % 2 == 0 { "Fake A" } else { "Fake B" };
            assert_eq!(w.update(n, "Stream PC", true, s(i * 500)), None);
        }
        // A steady name, but not proven: not taken.
        let mut w = NameWatch::default();
        assert_eq!(w.update("Studio PC", "Stream PC", false, s(0)), None);
        assert_eq!(w.update("Studio PC", "Stream PC", false, s(7000)), None);
        // Proven, but not steady long enough yet.
        let mut w = NameWatch::default();
        assert_eq!(w.update("Studio PC", "Stream PC", true, s(0)), None);
        assert_eq!(w.update("Studio PC", "Stream PC", true, s(5000)), None);
        assert_eq!(w.update("Studio PC", "Stream PC", true, s(6000)).as_deref(), Some("Studio PC"));
        // Another new name soon after waits for a minute since the last one.
        assert_eq!(w.update("Desk PC", "Studio PC", true, s(10_000)), None);
        assert_eq!(w.update("Desk PC", "Studio PC", true, s(30_000)), None);
        assert_eq!(w.update("Desk PC", "Studio PC", true, s(65_999)), None);
        assert_eq!(w.update("Desk PC", "Studio PC", true, s(66_000)).as_deref(), Some("Desk PC"));
    }

    /// A copy of another version of Lantern Link is said on the page.
    #[test]
    fn another_version_is_said_on_the_page() {
        let (a, _b) = two(None);
        assert_eq!(a.live.snapshot()["otherVersion"], false);
        let other = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut hello = b"LLNK".to_vec();
        hello.extend_from_slice(&[99, 1]);
        hello.extend_from_slice(&[3u8; 16]);
        hello.push(6);
        hello.extend_from_slice(b"Old PC");
        assert!(wait(|| {
            let _ = other.send_to(&hello, ("127.0.0.1", a.port));
            a.live.snapshot()["otherVersion"] == true
        }));
    }

    #[test]
    fn the_saved_list_skips_damaged_and_internet_entries() {
        let dir = std::env::temp_dir().join(format!("lantern-live-load-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("pcs.json");
        let key = hex(&[7u8; KEY_LEN]);
        std::fs::write(
            &f,
            format!(
                r#"[{{"key":"{key}","name":"Home\u0007 PC","address":"192.168.1.20:47801","way":"both","mix":"you"}},
                    {{"key":"{key}","name":"dup","address":"192.168.1.21:47801"}},
                    {{"key":"zz","name":"bad key","address":"192.168.1.22:47801"}},
                    {{"key":"{k2}","name":"internet","address":"81.2.69.160:47801"}},
                    {{"key":"{k3}","name":"odd mix","address":"10.0.0.5:47801","way":"sideways","mix":"../etc"}}]"#,
                k2 = hex(&[8u8; KEY_LEN]),
                k3 = hex(&[9u8; KEY_LEN])
            ),
        )
        .unwrap();
        let v = load_saved(&f);
        assert_eq!(v.len(), 2, "{v:?}");
        assert_eq!(v[0].name, "Home PC");
        assert_eq!((v[0].way, v[0].mix.as_str()), (Way::Both, "you"));
        assert_eq!((v[1].way, v[1].mix.as_str()), (Way::Send, "stream"), "unknown choices fall back to the defaults");
        std::fs::write(&f, "not json").unwrap();
        assert!(load_saved(&f).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finding_only_reaches_the_home_network() {
        let mut l = UdpLink::with_lock("x", "127.0.0.1:0", Box::new(NoiseLock::generate().unwrap())).unwrap();
        assert!(l.find_on_network(SocketAddr::from(([81, 2, 69, 160], LIVE_PORT))).is_err());
        assert!(l.find_on_network(SocketAddr::from(([127, 0, 0, 1], free_port()))).is_ok());
    }

    /// A PC that doesn't play this PC's sound (set to Off or Send only
    /// there) gets none over the network, locked or not; once it's set to
    /// Receive the sound goes.
    #[test]
    fn a_pc_that_doesnt_play_the_sound_gets_none() {
        let (a, b) = two(None);
        let (a_id, b_id) = pair(&a, &b);
        a.live.set_way(&b_id, Way::Both).unwrap();
        for lock in [true, false] {
            a.live.set_lock_sound(lock);
            b.live.set_lock_sound(lock);
            for way in [Way::Off, Way::Send] {
                b.live.set_way(&a_id, way).unwrap();
                assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").unwrap()["theyPlay"] == false));
                std::thread::sleep(Duration::from_millis(100));
                let n = received(&b, &a_id);
                std::thread::sleep(Duration::from_millis(400));
                assert_eq!(received(&b, &a_id), n, "lock {lock}, {way:?}: sound went to a PC that doesn't play it");
            }
        }
        b.live.set_way(&a_id, Way::Receive).unwrap();
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").unwrap()["theyPlay"] == true));
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > 100), "the sound goes once b plays it");
        assert_eq!(pc(&b.live.snapshot(), "Gaming PC").unwrap()["theyPlay"], true, "a plays b's sound too (Both)");
    }

    /// Both PCs press Pair at once: a PC that shows its own code isn't told
    /// to type the other's code (it has no box to type it in).
    #[test]
    fn both_pressing_pair_at_once_asks_only_the_typing_side_to_type() {
        let (a, b) = two(None);
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").is_some() && pc(&b.live.snapshot(), "Gaming PC").is_some()));
        let b_id = pc(&a.live.snapshot(), "Stream PC").unwrap()["id"].as_str().unwrap().to_string();
        let a_id = pc(&b.live.snapshot(), "Gaming PC").unwrap()["id"].as_str().unwrap().to_string();
        let _ = a.live.pair(&b_id);
        let _ = b.live.pair(&a_id);
        std::thread::sleep(Duration::from_millis(1500));
        for (me, other) in [(&a, "Stream PC"), (&b, "Gaming PC")] {
            let s = me.live.snapshot();
            let card = pc(&s, other).unwrap();
            if card["state"] != "waiting" {
                assert!(!s["note"].as_str().unwrap().contains("type the code"), "{} shows {} but says: {}", other, card["state"], s["note"]);
            }
        }
    }

    /// A PC removed while this one was off shows as away when this one
    /// comes back (the key it saved no longer works there); pressing Pair on
    /// that card pairs the two again.
    #[test]
    fn a_pc_that_removed_this_one_while_away_can_be_paired_again() {
        let dir = std::env::temp_dir().join(format!("lantern-live-away-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (pa, pb) = (free_port(), free_port());
        let mk = |name: &str, me: u16, other: u16, tag: &str| {
            let heard = Heard::default();
            let lock = lantern_lock::key_file::load_or_make(&dir.join(format!("{tag}.key"))).unwrap();
            let live = LinkLive::start(name, &format!("127.0.0.1:{me}"), lock, vec![SocketAddr::from(([127, 0, 0, 1], other))], Some(dir.join(format!("{tag}.json"))), fake(&heard)).unwrap();
            Pc { live, heard, port: me }
        };
        let a = mk("Gaming PC", pa, pb, "a");
        let b = mk("Stream PC", pb, pa, "b");
        let (a_id, b_id) = pair(&a, &b);
        drop(a);
        b.live.forget(&a_id).unwrap();
        let a = mk("Gaming PC", pa, pb, "a");
        assert!(wait(|| pc(&b.live.snapshot(), "Gaming PC").is_some_and(|p| p["state"] == "found")), "b sees a again");
        assert_eq!(pc(&a.live.snapshot(), "Stream PC").unwrap()["state"], "away", "a still has b saved, but b's key no longer works");
        let code = a.live.pair(&b_id).unwrap();
        assert!(wait(|| b.live.snapshot()["asked"] == a_id.as_str()), "b is asked");
        b.live.enter_code(&a_id, &code).unwrap();
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").is_some_and(|p| p["state"] == "paired" && p["here"] == true)
            && pc(&b.live.snapshot(), "Gaming PC").is_some_and(|p| p["state"] == "paired")), "paired again from the away card");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

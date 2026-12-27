// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Lantern Link between this copy of Lantern Audio and other PCs with
//! Lantern Link (Lantern Audio or the Lantern Link app): find them, pair
//! with a code, remember paired PCs for next time, and for each paired PC
//! Send, Receive or Both, with the mix to send.
//!
//! - At home, PCs are found by a hello to each home network's broadcast
//!   address.
//! - A PC in another home is reached by its internet address, only while
//!   "Link with a PC in another home" is on. Then packets from the internet
//!   are read, and the home router is asked (UPnP) to let Link's port in
//!   until the switch goes off (`link_router`). While it's off, nothing from
//!   the internet is read and PCs paired over the internet are left alone
//!   (still saved for next time). Over the internet the sound is always
//!   locked. (The test panel's "PC somewhere else" listener is separate.)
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
use crate::link_router::{RouterInfo, RouterLook, RouterRun};
use crate::link_udp::UdpLink;
use crate::video::{Quality, VideoSystem};
use lantern_link::lock::KEY_LEN;
use lantern_link::loud::Loud;
use lantern_lock::NoiseLock;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "link_video.rs"]
mod video;
pub use video::{Watched, picture};
#[path = "link_files.rs"]
mod files;
pub use files::{files_folder_from, files_where};

/// Link between Lantern Audio copies at home. The test listener for the
/// Lantern Link test app keeps `LINK_PORT` (47800), so both can be on.
pub const LIVE_PORT: u16 = lantern_link::net::HOME_PORT;

/// How often to say hello to the home network while Link is on.
const FIND_EVERY_US: u64 = 3_000_000;

/// Said when another PC asks to pair and this one has the box to type in.
const TELL_THE_CODE: &str = "Found it. Tell the person at the other PC the code shown on its card, by phone or message. They type it on their PC.";
const TYPE_THE_CODE: &str = "A PC wants to pair: type the code it shows. Only do this if you asked it to pair.";

/// A paired PC that hasn't been heard from for this long has gone (turned
/// off, or left the network). It comes back by itself when it's around.
const GONE_US: u64 = 15_000_000;

/// Most PCs kept in the saved list.
const MAX_SAVED: usize = 32;

/// How long to keep trying a PC typed by its internet address before
/// saying it couldn't be reached.
const REACH_US: u64 = 20_000_000;

/// How often to say hello to that PC meanwhile.
const HELLO_EVERY_US: u64 = 1_000_000;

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
/// How long a slider has to rest before where it is gets written down.
const SLIDER_RESTS: Duration = Duration::from_millis(700);
/// How long after its last sound a PC still counts as sending.
const STILL_ARRIVING: Duration = Duration::from_secs(2);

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

/// Sound bars fall by half in this long after the last loud moment.
const FALL_S: f32 = 0.15;

fn note_peaks(all: &mut HashMap<LinkId, (f32, f32, Instant)>, id: LinkId, samples: &[i16]) {
    let side = |k: usize| f32::from(samples.iter().skip(k).step_by(2).map(|s| s.unsigned_abs()).max().unwrap_or(0)) / 32768.0;
    let now = Instant::now();
    let e = all.entry(id).or_insert((0.0, 0.0, now));
    let fall = 0.5f32.powf(now.duration_since(e.2).as_secs_f32() / FALL_S);
    *e = (side(0).max(e.0 * fall), side(1).max(e.1 * fall), now);
}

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
/// Where this PC's person listens: the output, its loudness and mute.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HearOn {
    /// The output's own name, or "" when there's none to play on.
    pub output: String,
    /// Main Out's slider (1.0 at the top) and mute.
    pub level: f32,
    pub muted: bool,
}

/// A slider's place as loudness, like every other slider here.
fn loudness(level: f32) -> f32 {
    level.clamp(0.0, 1.0).powi(3)
}

type OpenOut = Box<dyn FnMut(&str, &str) -> Option<Box<dyn SoundOut>> + Send>;

/// Opens mixes to read and devices to play into.
pub struct SoundSystem {
    pub open_mix: OpenMix,
    /// Node name and the name shown in sound settings.
    pub open_out: OpenOut,
    /// Plays on the output the person listens on (its name, and the name
    /// shown in sound settings). Straight to it, never through a mix, so it
    /// can't be part of anything this PC sends.
    pub open_hear: OpenOut,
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

impl SoundOut for crate::player::Player {
    fn push(&mut self, samples: &[i16]) {
        let s: Vec<f32> = samples.iter().map(|x| f32::from(*x) / 32768.0).collect();
        self.feed(&s)
    }
    fn alive(&self) -> bool {
        crate::player::Player::alive(self)
    }
}

impl SoundSystem {
    /// The real one: PipeWire.
    pub fn pipewire() -> SoundSystem {
        SoundSystem {
            // A mix's monitor is read as a sink; a mix's mic as a source.
            open_mix: Box::new(|node| crate::link_audio::Capture::new(node, node.starts_with("lantern_audio.mix.")).map(|c| Box::new(c) as Box<dyn MixIn>)),
            open_out: Box::new(|node, label| crate::link_audio::LinkSource::new(node, label).map(|s| Box::new(s) as Box<dyn SoundOut>)),
            open_hear: Box::new(|output, label| crate::player::Player::new(output, label).map(|s| Box::new(s) as Box<dyn SoundOut>)),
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
    /// Its sound plays where this person listens (it's always there as an
    /// input for OBS as well).
    pub hear: bool,
    /// Its own slider, 1.0 at the top.
    pub level: f32,
    /// How video shown to it should look.
    pub video: Quality,
}

impl SavedPc {
    pub fn id(&self) -> LinkId {
        LinkId::from_key(&self.key)
    }

    /// Paired over the internet: in another home.
    pub fn away(&self) -> bool {
        in_another_home(&self.address)
    }
}

/// An address on the open internet (not at home or on a private network).
fn in_another_home(address: &str) -> bool {
    address.parse::<SocketAddr>().is_ok_and(|a| !lantern_link::net::allowed(a.ip()))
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
    let items = match std::fs::read_to_string(path).map(|t| serde_json::from_str::<Value>(&t)) {
        Ok(Ok(Value::Array(items))) => items,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        _ => {
            // Kept beside the new list, which would replace it.
            log::warn!("the list of paired PCs couldn't be read; keeping it beside a new one");
            crate::profiles::set_aside(path);
            return Vec::new();
        }
    };
    let mut out: Vec<SavedPc> = Vec::new();
    for it in items.iter().take(MAX_SAVED) {
        let Some(key) = it["key"].as_str().and_then(unhex::<KEY_LEN>) else { continue };
        let address = it["address"].as_str().unwrap_or("").to_string();
        // Home and private networks, and ordinary internet addresses (a PC
        // in another home, only used while that switch is on).
        let Ok(addr) = address.parse::<SocketAddr>() else { continue };
        if !lantern_link::net::allowed(addr.ip()) && !lantern_link::net::public_v4(addr.ip()) {
            continue;
        }
        let mix = it["mix"].as_str().filter(|m| mix_node(m).is_some()).unwrap_or("stream").to_string();
        let pc = SavedPc {
            key,
            name: clean_name(it["name"].as_str().unwrap_or("")),
            address: addr.to_string(),
            way: it["way"].as_str().and_then(Way::from_key).unwrap_or_default(),
            mix,
            hear: it["hear"].as_bool().unwrap_or(true),
            level: it["level"].as_f64().filter(|l| (0.0..=1.0).contains(l)).unwrap_or(1.0) as f32,
            video: Quality {
                rows: it["video"]["rows"].as_u64().unwrap_or(0) as usize,
                fps: it["video"]["fps"].as_u64().unwrap_or(0) as u32,
                sharp: it["video"]["sharp"].as_bool().unwrap_or(false),
            }
            .sane(),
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
        .map(|p| json!({ "key": hex(&p.key), "name": p.name, "address": p.address, "way": p.way.key(), "mix": p.mix, "hear": p.hear, "level": p.level,
                          "video": { "rows": p.video.rows, "fps": p.video.fps, "sharp": p.video.sharp } }))
        .collect();
    let text = serde_json::to_string_pretty(&Value::Array(items)).unwrap_or_else(|_| "[]".into());
    crate::profiles::write_new(path, text.as_bytes(), Some(0o600))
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
    /// The same sound, where the person listens, and on which output that is.
    /// How much sound came from each PC, and when it last grew.
    arrived: HashMap<LinkId, (u64, Instant)>,
    hearing: HashMap<LinkId, (String, Box<dyn SoundOut>)>,
    hear_on: HearOn,
    /// The loudness it plays at now (it moves there without a jump).
    hear_gain: HashMap<LinkId, f32>,
    retry_hear: HashMap<LinkId, Instant>,
    /// The loudest left and right lately, sent to or got from each PC.
    peaks: HashMap<LinkId, (f32, f32, Instant)>,
    /// Sound that ran away is stopped.
    loud: HashMap<LinkId, Loud>,
    /// Pairing: the PC that asked us (its code is typed here).
    asked: Option<LinkId>,
    /// The PC whose code was just typed here: if pairing stops now, that
    /// code was wrong.
    typed: Option<LinkId>,
    /// The PC a pairing just failed with, for the "New code" button.
    retry: Option<LinkId>,
    note: String,
    /// The PC whose sound got dangerously loud last, and what the note said.
    loud_note: Option<(LinkId, String)>,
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
    /// "Link with a PC in another home" is on.
    away_on: bool,
    /// The home router, asked to let Link in while that switch is on.
    router: Option<RouterRun>,
    /// A PC in another home being reached by the address typed.
    reach: Option<Reach>,
    /// Why the last PC typed couldn't be reached (for the page).
    reach_error: String,
    /// Link's two mutes, for every paired PC at once.
    mutes: Mutes,
    /// How loud each mix goes out, and each paired PC's sound plays, on
    /// its way back from a mute (1 when it isn't muted).
    send_gain: HashMap<String, f32>,
    play_gain: HashMap<LinkId, f32>,
    /// When to write the list down after a slider moved (see SLIDER_RESTS).
    save_soon: Option<Instant>,
    /// What this PC shows to paired PCs, and watches from them.
    video: video::Video,
    /// Files to and from paired PCs.
    files: files::FilesHere,
    /// A PC paired at home that's looked for over the internet meanwhile
    /// (see look_home_again).
    looked: Option<LinkId>,
}

/// Link's two mutes: everything this PC sends, and everything it plays
/// from other PCs. A muted way still runs, as silence, so the other PC
/// sees no gap and nothing has to start over when it's unmuted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mutes {
    pub send: bool,
    pub receive: bool,
}

/// How Link starts, beside its sound.
pub struct Start {
    pub mutes: Mutes,
    pub video: VideoSystem,
    /// A graphics card may pack video, where this PC has one that can.
    pub card_on: bool,
    /// Where files from other PCs are saved, unless the person picked a
    /// folder: that one is `files_folder` ("" for none).
    pub files_to: Option<PathBuf>,
    pub files_folder: String,
}

impl Default for Start {
    fn default() -> Start {
        Start { mutes: Mutes::default(), video: VideoSystem::none(), card_on: true, files_to: None, files_folder: String::new() }
    }
}

/// A mute is at once; unmuted, the sound comes back over this many blocks
/// (5 ms each: one second), never all at once.
pub const UNMUTE_BLOCKS: u32 = 200;

/// One block on its way through a mute: muted, it goes down to silence
/// within the block (so it doesn't click) and stays silent; unmuted, it's a
/// step louder each block (smoothly within the block) until it's back where
/// it was.
/// A mute's gain for one stream: one seen for the first time starts where
/// the mute is (silent while muted), so not a bit of it gets through.
pub fn mute_gain<K: std::hash::Hash + Eq>(gains: &mut HashMap<K, f32>, key: K, muted: bool) -> &mut f32 {
    gains.entry(key).or_insert(if muted { 0.0 } else { 1.0 })
}

pub fn through_mute(gain: &mut f32, muted: bool, samples: &mut [i16]) {
    let from = *gain;
    // (The last step is rounded up: adding up the steps comes a hair short.)
    let to = if muted { 0.0 } else { from + 1.0 / UNMUTE_BLOCKS as f32 };
    let to = if to > 0.9999 { 1.0 } else { to };
    *gain = to;
    if from >= 1.0 && to >= 1.0 {
        return;
    }
    let n = samples.len().max(1) as f32;
    for (k, s) in samples.iter_mut().enumerate() {
        let g = from + (to - from) * (k as f32 / n);
        *s = (f32::from(*s) * g).round() as i16;
    }
}

/// Reaching a PC in another home by its address: a hello every second
/// until it answers, then pairing starts with this PC showing the code.
struct Reach {
    /// The address, once known (a name is looked up in the background).
    target: Option<SocketAddr>,
    lookup: Option<std::sync::mpsc::Receiver<Result<SocketAddr, String>>>,
    last_hello: u64,
    deadline: u64,
    /// When it started, and the PCs already known then.
    started: u64,
    before: Vec<LinkId>,
}

/// With no answer from the exact address this long after starting, a PC
/// answering from the same internet address on another port will do.
const NEAR_AFTER_US: u64 = 2_000_000;

/// Over the internet a router may change the port on the way, so the same
/// internet address will do when nothing matches exactly.
fn same_place(a: SocketAddr, b: SocketAddr) -> bool {
    a == b || a.ip() == b.ip()
}

/// The text has a port at its end ("203.0.113.7:47801").
fn has_port(t: &str) -> bool {
    let t = t.trim();
    if let Some(rest) = t.strip_prefix('[') {
        return rest.contains("]:");
    }
    t.rsplit_once(':').is_some_and(|(host, _)| !host.contains(':'))
}

/// How long the page says another version was heard from (30 s).
const OTHER_VERSION_SHOWN: Duration = Duration::from_secs(30);

impl LiveState {
    fn saved_mut(&mut self, id: LinkId) -> Option<&mut SavedPc> {
        self.saved.iter_mut().find(|p| p.id() == id)
    }

    fn save(&mut self) {
        self.save_soon = None;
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

    /// Switched off here: no connection to it.
    fn off(&self, id: LinkId) -> bool {
        self.saved.iter().any(|s| s.id() == id && s.way == Way::Off)
    }

    fn around(&self, id: LinkId) -> bool {
        self.paired_here(id) && !self.off(id) && !self.link.off_there(id) && self.link.quiet_us(id).is_some_and(|q| q < GONE_US)
    }

    fn tick(&mut self) {
        // Before anything else, so no picture goes out in between.
        self.after_sleep();
        self.after_a_switch();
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
                    self.typed = None;
                    self.retry = None;
                    // Only when this PC has a box to type the code in: if
                    // both PCs pressed Pair at once, this one may be showing
                    // its own code instead.
                    if self.link.peer(id).is_some_and(|p| p.state == PeerState::WaitingForCode) {
                        self.note = TYPE_THE_CODE.into();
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
                            if s.way == Way::Off {
                                s.way = Way::Send;
                            }
                        } else {
                            if self.saved.len() >= MAX_SAVED {
                                self.saved.remove(0);
                            }
                            self.saved.push(SavedPc { key, name: clean_name(&name), address, way: Way::Send, mix: "stream".into(), hear: true, level: 1.0, video: Quality::default() });
                        }
                        self.save();
                    }
                }
                LinkEvent::PairingFailed(id) => {
                    if self.asked == Some(id) {
                        self.asked = None;
                    }
                    let wrong = self.typed.take() == Some(id);
                    self.retry = Some(id);
                    self.off_again(id);
                    self.note = if wrong {
                        "Wrong code, try again. Each code works for one try only: press New code, and type the one shown here on the other PC."
                    } else {
                        "Pairing stopped: the wrong code was typed on the other PC, or the code ran out. Press New code to try again."
                    }
                    .into();
                    let why = if wrong { "the code typed here was wrong, so nothing was paired" } else { "pairing stopped before the keys were swapped (a wrong code, or it ran out)" };
                    self.report = crate::link_net::failure_report("pairing", why, Some(&self.link.totals()));
                }
                LinkEvent::Forgotten(id) => {
                    // The other PC removed this one: forget it here too.
                    if self.saved.iter().any(|p| p.id() == id) {
                        self.saved.retain(|p| p.id() != id);
                        self.save();
                        self.note = "A paired PC removed this PC, so it was removed here too.".into();
                    }
                    self.let_go(id);
                }
            }
        }
        self.tick_reach();
        self.look_home_again();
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
                // One paired at home keeps its home address when it answers
                // over the internet: only a new code makes it a PC there.
                && (self.saved[i].away() || !in_another_home(&a))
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
        if self.save_soon.is_some_and(|at| at <= Instant::now()) {
            self.save();
        }
        self.tell_wants();
        self.move_sound();
        self.move_video();
    }

    /// Keep reaching the PC typed by its internet address: say hello every
    /// second, and once it answers, start pairing (this PC shows the code).
    fn tick_reach(&mut self) {
        let Some(r) = self.reach.as_mut() else { return };
        let now = self.link.clock();
        if let Some(rx) = &r.lookup {
            match rx.try_recv() {
                Ok(Ok(a)) => {
                    r.target = Some(a);
                    r.lookup = None;
                }
                Ok(Err(why)) => return self.stop_reach(why),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return self.stop_reach("Lantern Audio couldn't look that name up. Try the address in numbers.".into());
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        let Some(target) = r.target else {
            if now >= r.deadline {
                self.stop_reach("Lantern Audio couldn't look that name up. Try the address in numbers.".into());
            }
            return;
        };
        if !lantern_link::net::public_v4(target.ip()) {
            return self.stop_reach(if lantern_link::net::allowed(target.ip()) {
                "That's an address at home. PCs at home find each other by themselves, so you don't need to type it.".into()
            } else {
                "That address can't be reached over the internet. Check it and type it again.".into()
            });
        }
        if now.saturating_sub(r.last_hello) >= HELLO_EVERY_US {
            r.last_hello = now.max(1);
            let _ = self.link.introduce(&target.to_string());
        }
        let (deadline, started, before) = (r.deadline, r.started, r.before.clone());
        // The PC at that address answered? The exact address first. Over the
        // internet a router may change the port, so after a moment the same
        // address will do when nothing matches exactly, but only a PC that
        // showed up since: another PC in that home (or anyone there) that
        // was already talking to this one isn't taken for it.
        let fresh: Vec<(PeerInfo, SocketAddr)> = self
            .link
            .peers()
            .into_iter()
            .filter(|p| self.link.quiet_us(p.id).is_some_and(|q| q < 3_000_000))
            .filter_map(|p| self.link.peer_addr(p.id).map(|a| (p, a)))
            .collect();
        let near = || {
            (now.saturating_sub(started) >= NEAR_AFTER_US)
                .then(|| fresh.iter().position(|(p, a)| same_place(*a, target) && !before.contains(&p.id)))
                .flatten()
        };
        let hit = fresh.iter().position(|(_, a)| *a == target).or_else(near).map(|i| fresh[i].0.clone());
        // Or a PC paired at home, which its key keeps at its home address:
        // it answered from the address typed.
        let hit = hit.or_else(|| self.link.peers().into_iter().find(|p| self.saved.iter().any(|s| s.id() == p.id) && self.link.answered_from(p.id) == Some(target)));
        if let Some(p) = hit {
            match self.saved.iter().find(|s| s.id() == p.id) {
                Some(s) if !s.away() => {
                    if self.around(p.id) {
                        return self.stop_reach("That PC is linked with this one at home right now, so it doesn't need the internet. Once one of them is in another home, connect here again.".into());
                    }
                    // That pairing only holds a home address. A new code
                    // makes it one over the internet. Without one it's
                    // looked for at home again (see look_home_again).
                    self.link.set_off(p.id, false);
                    self.link.look_at(p.id, target);
                    self.looked = Some(p.id);
                }
                None if p.state != PeerState::Paired => {}
                _ => return self.stop_reach("That PC is already paired with this one. You'll find it in the list above.".into()),
            }
            self.reach = None;
            self.reach_error.clear();
            match self.link.start_pairing(p.id) {
                Ok(_) => {
                    self.note = TELL_THE_CODE.into();
                }
                Err(_) => self.reach_error = "Lantern Audio couldn't start pairing with that PC. Try again.".into(),
            }
            return;
        }
        if now >= deadline {
            self.stop_reach(
                "Lantern Audio couldn't reach that PC. Check the address, and that Lantern Link (or Lantern Audio with \"Link with a PC in another home\" on) is open on it. Their router also has to let Lantern Link in (with UPnP on, or the port opened by hand), or yours does. If it's a Windows PC, Windows Firewall has to allow Lantern Link there."
                    .into(),
            );
        }
    }

    /// A PC paired at home was looked for over the internet, and that
    /// pairing ended without a new code typed: back to its home address.
    fn look_home_again(&mut self) {
        let Some(id) = self.looked else { return };
        let trying = self.link.peer(id).is_some_and(|p| matches!(p.state, PeerState::ShowingCode { .. } | PeerState::WaitingForCode));
        // (With New code on the page, the next try goes there too.)
        if trying || self.retry == Some(id) {
            return;
        }
        self.looked = None;
        if let Some(s) = self.saved.iter().find(|s| s.id() == id && !s.away())
            && !self.around(id)
            && let Ok(home) = s.address.parse()
        {
            self.link.look_at(id, home);
        }
    }

    fn stop_reach(&mut self, why: String) {
        self.reach = None;
        self.reach_error = why;
    }

    /// Turn "Link with a PC in another home" on or off.
    /// What the notes about a code say is over once no PC is pairing that
    /// way (another one may still be).
    fn drop_code_notes(&mut self) {
        let any = |showing: bool| {
            self.link.peers().iter().any(|p| if showing { matches!(p.state, PeerState::ShowingCode { .. }) } else { p.state == PeerState::WaitingForCode })
        };
        if (self.note == TYPE_THE_CODE && !any(false)) || (self.note == TELL_THE_CODE && !any(true)) {
            self.note.clear();
        }
    }

    fn set_away(&mut self, on: bool, look: RouterLook) {
        if on == self.away_on {
            return;
        }
        self.away_on = on;
        // While PCs in other homes can still be reached.
        self.video_goodbye(false);
        if !on {
            // Told, so they don't wait for this PC (nor a file for them).
            for p in self.saved.iter().filter(|p| p.away()) {
                self.link.set_off(p.id(), true);
            }
        }
        self.link.set_allow_internet(on);
        if !on {
            // One of them may be at home another day.
            for p in self.saved.iter().filter(|p| p.away()) {
                self.link.set_off(p.id(), p.way == Way::Off);
            }
        }
        if on {
            for p in self.saved.iter().filter(|p| p.away()) {
                let _ = self.link.remember(p.id(), p.key, &p.name, &p.address);
                self.link.set_wants_sound(p.id(), p.way.receives());
                self.link.set_off(p.id(), p.way == Way::Off);
            }
            let port = self.link.address().parse::<SocketAddr>().map(|a| a.port()).unwrap_or(LIVE_PORT);
            self.router = Some(RouterRun::start(look, port));
        } else {
            // The core lets go of every PC on the internet (they stay saved
            // here); nothing more goes to them or is played from them.
            self.reach = None;
            self.reach_error.clear();
            let away: Vec<LinkId> = self.saved.iter().filter(|p| p.away()).map(|p| p.id()).collect();
            for id in away {
                self.out.remove(&id);
                self.playing.remove(&id);
            }
            if self.asked.is_some_and(|a| self.link.peer(a).is_none()) {
                self.asked = None;
            }
            self.drop_code_notes();
            // Closes the way in through the router by itself.
            self.router = None;
        }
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
                let mut samples = samples;
                through_mute(mute_gain(&mut self.send_gain, key.clone(), self.mutes.send), self.mutes.send, &mut samples);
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
                        note_peaks(&mut self.peaks, *id, &b.samples);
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
        // (Mute gains only for what's still there.)
        self.send_gain.retain(|k, _| self.mixes.contains_key(k));
        // Play what paired PCs send, if this PC is set to receive from them.
        // A Link device that stopped (PipeWire restarted) is made again in a
        // moment.
        let dead: Vec<LinkId> = self.playing.iter().filter(|(_, o)| !o.alive()).map(|(id, _)| *id).collect();
        for id in dead {
            self.playing.remove(&id);
            self.retry_out.insert(id, soon);
        }
        self.retry_out.retain(|_, at| *at > Instant::now());
        self.hearing.retain(|_, (on, o)| *on == self.hear_on.output && o.alive());
        self.retry_hear.retain(|_, at| *at > Instant::now());
        self.loud.retain(|id, _| plans.iter().any(|(p, way, _, _)| p == id && way.receives()));
        self.play_gain.retain(|id, _| plans.iter().any(|(p, way, _, _)| p == id && way.receives()));
        for (id, way, _, name) in &plans {
            if !way.receives() || !self.paired_here(*id) {
                self.playing.remove(id);
                self.hearing.remove(id);
                self.arrived.remove(id);
                while self.link.play(*id, now).is_some() {}
                continue;
            }
            let received = self.link.stats(*id).received;
            match self.arrived.get_mut(id) {
                Some(a) if a.0 != received => *a = (received, Instant::now()),
                Some(_) => {}
                None if received > 0 => {
                    self.arrived.insert(*id, (received, Instant::now()));
                }
                None => {}
            }
            while let Some(mut b) = self.link.play_due(*id, now) {
                let loud = self.loud.entry(*id).or_insert_with(Loud::new);
                let was = loud.tripped();
                if loud.through(&mut b.samples) && !was {
                    self.note = format!("The sound from {name} got dangerously loud, so Lantern stopped it to protect your ears. This can happen when a mic hears its own sound from the other PC's speakers. Turn those speakers down or mute the mic, then press Play again.");
                    self.loud_note = Some((*id, self.note.clone()));
                }
                note_peaks(&mut self.peaks, *id, &b.samples);
                self.hear(*id, name, &b.samples, soon);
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
                    let mut samples = b.samples;
                    through_mute(mute_gain(&mut self.play_gain, *id, self.mutes.receive), self.mutes.receive, &mut samples);
                    o.push(&samples);
                }
            }
        }
    }

    /// The note about a PC's sound that got dangerously loud goes once that
    /// sound is off or the PC is gone: there's no Play again to press then.
    fn loud_note_over(&mut self, id: LinkId) {
        if let Some((_, said)) = self.loud_note.take_if(|(of, _)| *of == id)
            && self.note == said
        {
            self.note.clear();
        }
    }

    /// Pairing again lifts "Off" while it's tried. It came to nothing, so
    /// a PC that was off is off again.
    fn off_again(&mut self, id: LinkId) {
        if self.saved.iter().any(|p| p.id() == id && p.way == Way::Off) {
            self.link.set_off(id, true);
        }
    }

    /// Close everything that belongs to a PC that was removed.
    fn let_go(&mut self, id: LinkId) {
        self.out.remove(&id);
        self.playing.remove(&id);
        self.hearing.remove(&id);
        self.arrived.remove(&id);
        self.hear_gain.remove(&id);
        self.loud.remove(&id);
        self.peaks.remove(&id);
    }

    /// Play a paired PC's sound where the person listens.
    fn hear(&mut self, id: LinkId, name: &str, samples: &[i16], soon: Instant) {
        let Some((wanted, level)) = self.saved.iter().find(|p| p.id() == id).map(|p| (p.hear, p.level)) else { return };
        if !wanted || self.hear_on.output.is_empty() {
            self.hearing.remove(&id);
            self.hear_gain.remove(&id);
            return;
        }
        if !self.hearing.contains_key(&id) {
            if self.retry_hear.contains_key(&id) {
                return;
            }
            match (self.sound.open_hear)(&self.hear_on.output, &format!("Lantern Link: from {name}")) {
                Some(o) => {
                    self.hearing.insert(id, (self.hear_on.output.clone(), o));
                    self.hear_gain.insert(id, 0.0);
                }
                None => {
                    self.retry_hear.insert(id, soon);
                    return;
                }
            }
        }
        let quiet = self.mutes.receive || self.hear_on.muted;
        let to = if quiet { 0.0 } else { loudness(level) * loudness(self.hear_on.level) };
        let gain = self.hear_gain.entry(id).or_insert(0.0);
        // Down at once, up over a second at most.
        let from = *gain;
        let end = if to > from { (from + 1.0 / UNMUTE_BLOCKS as f32).min(to) } else { to };
        *gain = end;
        let n = samples.len().max(1) as f32;
        let out: Vec<i16> = samples.iter().enumerate().map(|(k, s)| (f32::from(*s) * (from + (end - from) * (k as f32 / n))).round() as i16).collect();
        if let Some((_, o)) = self.hearing.get_mut(&id) {
            o.push(&out);
        }
    }

    fn snapshot(&self) -> Value {
        let pcs: Vec<Value> = self
            .link
            .peers()
            .into_iter()
            // A saved PC always shows (as away until it proves its key); a
            // PC that isn't saved shows while it's heard from. An unpaired
            // PC on the internet only shows while it pairs: anyone can say
            // hello from there.
            .filter(|p| {
                let from_internet = self.link.peer_addr(p.id).is_some_and(|a| !lantern_link::net::allowed(a.ip()));
                self.saved.iter().any(|s| s.id() == p.id)
                    || p.state != PeerState::Found
                    || (!from_internet && self.link.quiet_us(p.id).is_some_and(|q| q < GONE_US))
            })
            .map(|p| {
                let saved = self.saved.iter().find(|s| s.id() == p.id);
                // It only says hello and never links: removed there (or
                // switched off there), so it can be paired again here.
                let forgot = saved.is_some() && self.link.forgot_this_pc(p.id);
                let state = match &p.state {
                    PeerState::Paired if forgot => "away",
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
                    "video": saved.map(|s| self.video_snapshot(s)),
                    "files": saved.map(|s| self.files_snapshot(s)),
                    "here": self.around(p.id) || (state != "away" && p.state != PeerState::Paired && self.link.quiet_us(p.id).is_some_and(|q| q < GONE_US)),
                    "saved": saved.is_some(),
                    "way": saved.map(|s| s.way.key()).unwrap_or("send"),
                    "mix": saved.map(|s| s.mix.as_str()).unwrap_or("stream"),
                    "mixName": mix_label(saved.map(|s| s.mix.as_str()).unwrap_or("stream")),
                    "sent": self.sent.get(&p.id).copied().unwrap_or(0),
                    "received": s.received,
                    "played": s.played,
                    "lost": s.lost, "late": s.late, "dry": s.underruns, "delayMax": s.delay_ms_max, "waitMs": s.buffer_ms,
                    // Nothing heard for a few seconds: gone, or a network
                    // that's struggling.
                    "silent": self.around(p.id) && self.link.quiet_us(p.id).is_some_and(|q| q > 3_000_000),
                    // How long sound takes: to here if it comes, or to that
                    // PC (which tells it) if it only goes.
                    "delayMs": if saved.is_some_and(|x| x.way.receives()) && s.delay_ms_avg > 0.0 { s.delay_ms_avg }
                        else { self.link.remote_stats(p.id).map_or(s.delay_ms_avg, |r| r.delay_ms_avg.max(s.delay_ms_avg)) },
                    "locked": self.link.sound_locked(p.id).unwrap_or(true),
                    // Its sound comes in right now. The Link device stays
                    // open for a while when that PC stops sending.
                    "playing": self.playing.contains_key(&p.id) && self.arrived.get(&p.id).is_some_and(|(_, at)| at.elapsed() < STILL_ARRIVING),
                    "hear": saved.is_none_or(|s| s.hear), "level": saved.map_or(1.0, |s| s.level),
                    // It plays where the person listens right now.
                    "heard": self.hearing.contains_key(&p.id),
                    "tooLoud": self.loud.get(&p.id).is_some_and(Loud::tripped),
                    // That PC plays this one's sound (it's set to Receive or
                    // Both there), so sound goes to it.
                    "theyPlay": self.link.peer_wants_sound(p.id),
                    // Switched off on that PC.
                    "offThere": !forgot && self.link.off_there(p.id),
                    // It answers, but only as if it didn't know this PC.
                    "forgot": forgot,
                    "inAnotherHome": self.link.peer_addr(p.id).is_some_and(|a| !lantern_link::net::allowed(a.ip())),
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
                             "sent": 0, "received": 0, "played": 0, "lost": 0, "delayMs": 0.0, "locked": true, "playing": false, "theyPlay": false, "offThere": false, "hear": s.hear, "level": s.level, "heard": false, "tooLoud": false, "video": self.video_snapshot(s), "files": self.files_snapshot(s),
                             "inAnotherHome": s.away() }))
            .collect();
        let mut all = pcs;
        all.extend(away);
        let router = match (&self.router, self.away_on) {
            (Some(r), true) => r.info(),
            _ => RouterInfo { state: "off", outside: String::new() },
        };
        let port = self.link.address().parse::<SocketAddr>().map(|a| a.port()).unwrap_or(LIVE_PORT);
        let public = if router.state == "open" && !router.outside.is_empty() { format!("{}:{}", router.outside, port) } else { String::new() };
        json!({
            "on": true,
            "me": { "short": self.link.id().short(), "name": self.link.pc_name() },
            "pcs": all,
            "asked": self.asked.map(|a| hex(&a.0)).unwrap_or_default(),
            "note": self.note,
            "retry": self.retry.map(|a| hex(&a.0)).unwrap_or_default(),
            "report": self.report,
            "lockReal": self.link.lock_is_real(),
            "lockSound": self.lock_sound,
            "sendMuted": self.mutes.send,
            "receiveMuted": self.mutes.receive,
            "mixTrouble": self.mix_trouble.as_deref().map(mix_label).unwrap_or(""),
            // A copy of another version of Lantern Link spoke lately.
            "otherVersion": self.other_version.1.is_some_and(|t| t.elapsed() < OTHER_VERSION_SHOWN),
            "awayOn": self.away_on,
            // checking, open, refused, silent, taken or shared (see link_router).
            "routerState": router.state,
            // This home's internet address with Link's port, once the router
            // said it and let Link in. Shown only when the person presses Show.
            "publicAddress": public,
            "port": port,
            "videoCard": self.video.card_on,
            "videoCardThere": self.video.card.as_ref().is_some_and(|c| c.there()),
            "videoCardNote": self.video.card_note,
            "reaching": self.reach.is_some(),
            "reachError": self.reach_error,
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
    #[cfg(test)]
    pub fn start(
        name: &str,
        bind: &str,
        lock: NoiseLock,
        find_at: Vec<SocketAddr>,
        save_to: Option<PathBuf>,
        sound: SoundSystem,
    ) -> Result<LinkLive, LinkError> {
        Self::start_with(name, bind, lock, find_at, save_to, sound, Start::default())
    }

    /// [`Self::start`], with Link's mutes already as saved before its thread
    /// first runs, so a mute holds from the very start, and with video.
    pub fn start_with(
        name: &str,
        bind: &str,
        lock: NoiseLock,
        find_at: Vec<SocketAddr>,
        save_to: Option<PathBuf>,
        sound: SoundSystem,
        start: Start,
    ) -> Result<LinkLive, LinkError> {
        let mut link = UdpLink::with_lock(&clean_name(name), bind, Box::new(lock)).map_err(|e| match e {
            LinkError::Io(m) if m.contains("in use") => LinkError::Io(format!(
                "Link's port ({}) is already in use. Is the Lantern Link app or another copy of Lantern Audio open on this PC? Close it, and Link starts by itself.",
                bind.rsplit(':').next().unwrap_or("")
            )),
            other => other,
        })?;
        let saved = save_to.as_deref().map(load_saved).unwrap_or_default();
        // Privacy first: paired PCs send this PC nothing until it says it
        // plays their sound (before any PC pairs or comes back).
        link.only_wanted_sound();
        link.set_video_codecs(lantern_video::live::readable());
        link.set_takes_files(true);
        // This is the one copy with Link's port now.
        let own = Some(&start.files_folder).filter(|f| !f.is_empty());
        lantern_link::files::clear_left_over(start.files_to.iter().cloned().chain(own.map(PathBuf::from)).collect());
        let files = files::FilesHere::new(start.files_to, start.files_folder);
        // (One last seen in another home too, whatever that switch says:
        // nothing goes to its address there while it's off, but it may be at
        // home today.)
        for p in &saved {
            let _ = link.remember(p.id(), p.key, &p.name, &p.address);
            link.set_wants_sound(p.id(), p.way.receives());
            // One that was switched off stays off after a restart.
            link.set_off(p.id(), p.way == Way::Off);
        }
        let video = video::Video::new(start.video, save_to.as_deref().and_then(Path::parent), start.card_on);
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
            hearing: HashMap::new(),
            arrived: HashMap::new(),
            hear_on: HearOn::default(),
            hear_gain: HashMap::new(),
            retry_hear: HashMap::new(),
            peaks: HashMap::new(),
            loud: HashMap::new(),
            asked: None,
            typed: None,
            retry: None,
            note: String::new(),
            loud_note: None,
            report: String::new(),
            lock_sound: true,
            sent: HashMap::new(),
            mix_trouble: None,
            retry_mix: HashMap::new(),
            retry_out: HashMap::new(),
            other_version: (0, None),
            names: HashMap::new(),
            away_on: false,
            router: None,
            reach: None,
            reach_error: String::new(),
            mutes: start.mutes,
            send_gain: HashMap::new(),
            play_gain: HashMap::new(),
            save_soon: None,
            looked: None,
            video,
            files,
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

    /// A new name for this PC. Nothing under way ends for it: sound, video
    /// and files go on, and the paired PCs hear the name with the next ping.
    pub fn rename(&self, name: &str) {
        self.with(|s| s.link.set_name(&clean_name(name)));
    }

    /// Ask a found PC to pair: this PC shows a code to type on that PC.
    pub fn pair(&self, id: &str) -> Result<String, LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            s.link.set_off(id, false);
            let code = s.link.start_pairing(id)?;
            if s.retry.take().is_some() {
                s.note.clear();
                s.report.clear();
            }
            s.typed = None;
            // The other PC may have asked just before. This one shows its own
            // code now, so it no longer says to type the other's.
            if s.asked == Some(id) && s.note == TYPE_THE_CODE {
                s.asked = None;
                s.note.clear();
            }
            Ok(code)
        })
    }

    /// Type the code the other PC shows.
    pub fn enter_code(&self, id: &str, code: &str) -> Result<(), LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            s.link.set_off(id, false);
            s.link.enter_code(id, code)?;
            s.typed = Some(id);
            Ok(())
        })
    }

    /// "Not now" to a PC that asks to pair. One that was paired before stays
    /// paired.
    pub fn turn_down(&self, id: &str) -> Result<(), LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            s.link.turn_down(id);
            s.off_again(id);
            if s.asked == Some(id) {
                s.asked = None;
            }
            s.drop_code_notes();
            Ok(())
        })
    }

    /// The codes typed here lately, for the Link that starts after this one.
    pub fn used_codes(&self) -> Vec<String> {
        self.with(|s| s.link.used_codes())
    }

    /// Codes typed before this Link started: they aren't sent again.
    pub fn keep_used_codes(&self, codes: Vec<String>) {
        self.with(|s| s.link.keep_used_codes(codes))
    }

    /// Remove a paired PC: it's told, and it's taken off the saved list.
    pub fn forget(&self, id: &str) -> Result<(), LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            s.video_stop(id);
            s.video_watch(id, false);
            let _ = s.link.forget(id);
            s.loud_note_over(id);
            s.saved.retain(|p| p.id() != id);
            s.let_go(id);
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
            if !way.receives() {
                s.loud_note_over(id);
            }
            s.link.set_wants_sound(id, way.receives());
            s.link.set_off(id, way == Way::Off);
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

    /// Mute or unmute what this PC sends and what it plays, for every
    /// paired PC.
    /// The sound bars of each connected PC: left and right, 0 to 1.
    pub fn levels(&self) -> Value {
        self.with(|s| {
            let at = |v: f32| f64::from(crate::meters::position(v));
            let list = s.peaks.iter().map(|(id, (l, r, t))| {
                let fall = 0.5f32.powf(t.elapsed().as_secs_f32() / FALL_S);
                (hex(&id.0), json!([at(l * fall), at(r * fall)]))
            });
            Value::Object(list.collect())
        })
    }

    /// Where the person listens, for sound that comes from other PCs.
    pub fn set_hear_on(&self, on: HearOn) {
        self.with(|s| s.hear_on = on)
    }

    /// Whether a paired PC's sound plays where the person listens, and its
    /// own slider.
    pub fn set_hear(&self, id: &str, hear: bool, level: f32) -> Result<(), LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            let p = s.saved_mut(id).ok_or(LinkError::NotPaired)?;
            let sliding = p.hear == hear;
            p.hear = hear;
            p.level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 1.0 };
            // A slider being moved asks many times a second: it's written
            // down once it rests.
            if sliding {
                s.save_soon = Some(Instant::now() + SLIDER_RESTS);
            } else {
                s.save();
            }
            Ok(())
        })
    }

    /// What can be shown on this PC. Read in the background: `ready` says
    /// whether it's there yet.
    pub fn video_things(&self) -> Value {
        self.with(|s| s.video_things())
    }

    /// Show a screen, window or camera ("screen", "window", "camera") to a
    /// paired PC. `thing` is its id from `video_things`, or "" when the
    /// desktop asks. "" when it starts, else why not.
    pub fn video_start(&self, id: &str, what: &str, thing: &str) -> String {
        self.with(|s| match Self::id_of(s, id) {
            Some(id) => s.video_start(id, what, thing),
            None => "That PC isn't paired any more.".into(),
        })
    }

    /// Stop showing video to a paired PC (and put a note about it away).
    pub fn video_stop(&self, id: &str) -> bool {
        self.with(|s| Self::id_of(s, id).map(|id| s.video_stop(id)).is_some())
    }

    /// Watch what a paired PC shows, or stop.
    pub fn video_watch(&self, id: &str, on: bool) -> bool {
        self.with(|s| Self::id_of(s, id).is_some_and(|id| s.video_watch(id, on)))
    }

    /// How video shown to a paired PC should look. Only what the window
    /// offers.
    pub fn video_quality(&self, id: &str, q: Quality) -> bool {
        self.with(|s| {
            let Some(id) = Self::id_of(s, id).filter(|_| q.sane() == q) else { return false };
            let Some(p) = s.saved_mut(id) else { return false };
            p.video = q;
            s.save();
            true
        })
    }

    /// Whether a graphics card may pack video, as the person set it.
    pub fn set_video_card(&self, on: bool) {
        self.with(|s| s.video.set_card(on))
    }

    /// Where the pictures being watched are, for `picture`.
    pub fn watched(&self) -> Watched {
        self.with(|s| s.video.watched.clone())
    }

    /// Let the sound of a PC through again that was stopped for being
    /// dangerously loud.
    pub fn play_again(&self, id: &str) -> Result<(), LinkError> {
        self.with(|s| {
            let id = Self::id_of(s, id).ok_or(LinkError::UnknownPeer)?;
            if let Some(l) = s.loud.get_mut(&id) {
                l.again();
            }
            // Softly, from silence.
            s.hear_gain.insert(id, 0.0);
            s.play_gain.insert(id, 0.0);
            s.note.clear();
            Ok(())
        })
    }

    pub fn set_mutes(&self, m: Mutes) {
        self.with(|s| s.mutes = m)
    }

    /// Turn "Link with a PC in another home" on or off. While on, the
    /// router (`look`) is asked to let Link in.
    pub fn set_away(&self, on: bool, look: RouterLook) {
        self.with(|s| s.set_away(on, look))
    }

    /// Reach a PC in another home by its internet address (a port after a
    /// colon is optional; Link's own port otherwise). Pairing starts once it
    /// answers; the snapshot says how it went.
    pub fn connect_to(&self, text: &str) -> Result<(), String> {
        let t = text.trim().to_string();
        if t.is_empty() {
            return Err("Type the other home's internet address first.".into());
        }
        self.with(|s| {
            if !s.away_on {
                return Err("Turn on \"Link with a PC in another home\" first.".into());
            }
            let default_port = (!has_port(&t)).then_some(LIVE_PORT);
            let parse = move |t: &str| {
                let mut a = lantern_link::net::parse_address_any(t)?;
                if let Some(p) = default_port {
                    a.set_port(p);
                }
                Ok::<_, String>(a)
            };
            // An address made of numbers is checked now; a name is looked up
            // in the background, so a slow lookup never holds up the window.
            let numeric = t.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b':' || b == b'[' || b == b']') || t.parse::<std::net::IpAddr>().is_ok();
            let (target, lookup) = if numeric {
                let a = parse(&t)?;
                if lantern_link::net::allowed(a.ip()) {
                    return Err("That's an address at home. PCs at home find each other by themselves, so you don't need to type it.".into());
                }
                if !lantern_link::net::public_v4(a.ip()) {
                    return Err("That address can't be reached over the internet. Check it and type it again.".into());
                }
                (Some(a), None)
            } else {
                let (tx, rx) = std::sync::mpsc::channel();
                let name = t.clone();
                std::thread::Builder::new()
                    .name("lantern-live-lookup".into())
                    .spawn(move || {
                        let _ = tx.send(parse(&name));
                    })
                    .map_err(|_| "Lantern Audio couldn't look that name up. Try the address in numbers.".to_string())?;
                (None, Some(rx))
            };
            let now = s.link.clock();
            s.reach_error.clear();
            let before = s.link.peers().into_iter().map(|p| p.id).collect();
            s.reach = Some(Reach { target, lookup, last_hello: 0, deadline: now + REACH_US, started: now, before });
            Ok(())
        })
    }

    /// Stop reaching the PC typed.
    pub fn stop_reaching(&self) {
        self.with(|s| {
            s.reach = None;
            s.reach_error.clear();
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
        open_hear: Box::new(|_, _| Some(Box::new(Nowhere) as Box<dyn SoundOut>)),
    }
}

impl Drop for LinkLive {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        // Close the mixes being read and the Link devices, and tell the
        // paired PCs (they stay paired), so they don't show this one as
        // connected until they notice.
        self.with(|s| {
            if s.save_soon.is_some() {
                s.save();
            }
            // Whoever watches hears first that nothing more comes.
            s.video_goodbye(true);
            s.video.finish();
            // No half saved file is left behind.
            s.link.take_files().finish();
            for id in s.saved.iter().map(|p| p.id()).collect::<Vec<_>>() {
                s.link.set_off(id, true);
            }
            s.hearing.clear();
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

    mod video;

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
    pub(super) struct Heard {
        blocks: Arc<AtomicUsize>,
        opened: Arc<Mutex<Vec<(String, String)>>>,
        mixes: Arc<Mutex<Vec<String>>>,
        /// The pretend PipeWire is down: everything opened stops at once.
        down: Arc<AtomicBool>,
        /// The loudest sample of the last block played.
        peak: Arc<AtomicUsize>,
        /// The loudest sample ever played.
        loudest: Arc<AtomicUsize>,
        /// The outputs the person listens on that were opened, and the same
        /// counts for them.
        hear_on: Arc<Mutex<Vec<String>>>,
        hear_blocks: Arc<AtomicUsize>,
        hear_peak: Arc<AtomicUsize>,
    }
    struct Out(Arc<AtomicUsize>, Arc<AtomicBool>, Arc<AtomicUsize>, Arc<AtomicUsize>);
    impl SoundOut for Out {
        fn push(&mut self, s: &[i16]) {
            assert_eq!(s.len(), BLOCK_SAMPLES);
            if self.alive() {
                self.0.fetch_add(1, Ordering::Relaxed);
                let peak = s.iter().map(|v| v.unsigned_abs() as usize).max().unwrap_or(0);
                self.2.store(peak, Ordering::Relaxed);
                self.3.fetch_max(peak, Ordering::Relaxed);
            }
        }
        fn alive(&self) -> bool {
            !self.1.load(Ordering::Relaxed)
        }
    }

    pub(super) fn fake(h: &Heard) -> SoundSystem {
        let (m, o, b, pk, top) = (h.mixes.clone(), h.opened.clone(), h.blocks.clone(), h.peak.clone(), h.loudest.clone());
        let (d1, d2, d3) = (h.down.clone(), h.down.clone(), h.down.clone());
        let (ho, hb, hp, ht) = (h.hear_on.clone(), h.hear_blocks.clone(), h.hear_peak.clone(), Arc::new(AtomicUsize::new(0)));
        SoundSystem {
            open_mix: Box::new(move |node| {
                m.lock().unwrap().push(node.to_string());
                Some(Box::new(ToneMix { n: 0, start: Instant::now(), down: d1.clone() }) as Box<dyn MixIn>)
            }),
            open_out: Box::new(move |node, label| {
                o.lock().unwrap().push((node.to_string(), label.to_string()));
                Some(Box::new(Out(b.clone(), d2.clone(), pk.clone(), top.clone())) as Box<dyn SoundOut>)
            }),
            open_hear: Box::new(move |output, _| {
                ho.lock().unwrap().push(output.to_string());
                Some(Box::new(Out(hb.clone(), d3.clone(), hp.clone(), ht.clone())) as Box<dyn SoundOut>)
            }),
        }
    }

    pub(super) fn free_port() -> u16 {
        std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    pub(super) struct Pc {
        pub(super) live: LinkLive,
        pub(super) heard: Heard,
        pub(super) port: u16,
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

    pub(super) fn wait(cond: impl FnMut() -> bool) -> bool {
        wait_up_to(Duration::from_secs(10), cond)
    }

    pub(super) fn wait_up_to(limit: Duration, mut cond: impl FnMut() -> bool) -> bool {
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
    pub(super) fn pair(a: &Pc, b: &Pc) -> (String, String) {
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
        spoof.set_nonblocking(true).unwrap();
        let spoof_addr = spoof.local_addr().unwrap().to_string();
        let mut hello = b"LLNK".to_vec();
        hello.extend_from_slice(&[2, 1]);
        hello.extend_from_slice(&unhex::<16>(&b_id).unwrap());
        hello.push(9);
        hello.extend_from_slice(b"Stream PC");
        assert!(
            wait(|| {
                let _ = spoof.send_to(&hello, ("127.0.0.1", me));
                spoof.recv(&mut [0; 2048]).is_ok()
            }),
            "the hello is heard, so it's answered"
        );
        // Give the live loop time to act on it.
        for _ in 0..30 {
            let _ = spoof.send_to(&hello, ("127.0.0.1", me));
            std::thread::sleep(Duration::from_millis(10));
        }
        let saved = std::fs::read_to_string(dir.join("a.json")).unwrap();
        assert!(!saved.contains(&spoof_addr), "an unproven hello moved the saved address: {saved}");
        assert_ne!(pc(&a.snapshot(), "Stream PC").unwrap()["address"], spoof_addr.as_str(), "nor the one on the page");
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
    fn received_sound_plays_where_the_person_listens() {
        let (a, b) = two(None);
        let (a_id, b_id) = pair(&a, &b);
        let on = |output: &str, level: f32, muted: bool| HearOn { output: output.into(), level, muted };
        a.live.set_way(&b_id, Way::Send).unwrap();
        b.live.set_way(&a_id, Way::Receive).unwrap();
        // Nowhere to play yet: it still arrives for OBS.
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > 20));
        assert!(b.heard.hear_on.lock().unwrap().is_empty());
        b.live.set_hear_on(on("headphones", 1.0, false));
        let full = || b.heard.peak.load(Ordering::Relaxed);
        let peak = || b.heard.hear_peak.load(Ordering::Relaxed);
        assert!(wait(|| full() > 1000 && peak().abs_diff(full()) < 60), "as loud as it came: {} of {}", peak(), full());
        assert_eq!(*b.heard.hear_on.lock().unwrap(), ["headphones"]);
        // Both show moving bars.
        assert!(b.live.levels()[&a_id][0].as_f64().unwrap() > 0.1 && a.live.levels()[&b_id][1].as_f64().unwrap() > 0.1);
        // Its own slider, and Main Out's, each at half: an eighth each.
        b.live.set_hear(&a_id, true, 0.5).unwrap();
        assert!(wait(|| peak().abs_diff(full() / 8) < 60), "{} of {}", peak(), full());
        b.live.set_hear_on(on("headphones", 0.0, false));
        assert!(wait(|| peak() == 0));
        b.live.set_hear_on(on("headphones", 1.0, true));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(peak(), 0, "muted with Main Out");
        // Another device: it moves there.
        b.live.set_hear_on(on("speakers", 1.0, false));
        assert!(wait(|| b.heard.hear_on.lock().unwrap().last().map(String::as_str) == Some("speakers") && peak() > 100));
        // Only for OBS.
        b.live.set_hear(&a_id, false, 0.5).unwrap();
        assert!(wait(|| pc(&b.live.snapshot(), "Gaming PC").is_some_and(|p| p["heard"] == false && p["playing"] == true)));
        let n = b.heard.hear_blocks.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(200));
        assert!(b.heard.hear_blocks.load(Ordering::Relaxed) <= n + 1);
        assert!(a.heard.hear_on.lock().unwrap().is_empty(), "the PC that only sends plays nothing");
    }

    /// Run by tests/pipewire_check.sh inside a private PipeWire: a tone in
    /// the Music channel goes to a second copy over Link, which plays it on
    /// another output. Longer with LANTERN_RUN_SECONDS.
    #[test]
    #[ignore]
    fn live_link_plays_where_the_person_listens() {
        use crate::link_audio::Capture;
        let secs: u64 = std::env::var("LANTERN_RUN_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
        let (pa, pb) = (free_port(), free_port());
        let mk = |name: &str, me: u16, other: u16| {
            LinkLive::start(name, &format!("127.0.0.1:{me}"), NoiseLock::generate().unwrap(), vec![SocketAddr::from(([127, 0, 0, 1], other))], None, SoundSystem::pipewire()).unwrap()
        };
        let (a, b) = (mk("Gaming PC", pa, pb), mk("Stream PC", pb, pa));
        assert!(wait(|| pc(&a.snapshot(), "Stream PC").is_some() && pc(&b.snapshot(), "Gaming PC").is_some()));
        let b_id = pc(&a.snapshot(), "Stream PC").unwrap()["id"].as_str().unwrap().to_string();
        let a_id = pc(&b.snapshot(), "Gaming PC").unwrap()["id"].as_str().unwrap().to_string();
        let code = a.pair(&b_id).unwrap();
        assert!(wait(|| b.snapshot()["asked"] == a_id.as_str()));
        b.enter_code(&a_id, &code).unwrap();
        let paired = |l: &LinkLive, who: &str| pc(&l.snapshot(), who).is_some_and(|p| p["state"] == "paired");
        assert!(wait(|| paired(&a, "Stream PC") && paired(&b, "Gaming PC")));
        // Both ways on: what b plays must never be in what it sends back.
        a.set_way(&b_id, Way::Both).unwrap();
        b.set_way(&a_id, Way::Both).unwrap();
        b.set_hear_on(HearOn { output: "pretend_speakers".into(), level: 1.0, muted: false });
        let mut tone = crate::player::Player::new("lantern_audio.channel.music", "Lantern Audio test").unwrap();
        tone.play(&crate::player::tone(1000.0, -20.0), true);
        let mut hear = Capture::opened("pretend_speakers", true);
        // Settled: steady for a second. How loud depends on where the
        // faders stand by now; the rest is measured by it.
        let (mut good, mut full) = (0, 0u16);
        let up = Instant::now();
        while good < 200 {
            assert!(up.elapsed().as_secs() < 30, "nothing arrives: {}", b.snapshot());
            match hear.take_block() {
                Some(x) => {
                    let top = x.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                    if top > 200 && top.abs_diff(full) <= full / 50 {
                        good += 1;
                    } else {
                        (good, full) = (0, top);
                    }
                }
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        let (mut blocks, mut quiet, mut clicks, mut loudest) = (0u64, 0u64, 0u64, 0u16);
        let (from, mut said) = (Instant::now(), 0);
        let mut last: Option<i16> = None;
        while from.elapsed().as_secs() < secs {
            while let Some(x) = hear.take_block() {
                blocks += 1;
                let top = x.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                loudest = loudest.max(top);
                quiet += u64::from(top < full / 2);
                for s in x.iter().step_by(2) {
                    // The tone's steepest step is 0.13 of its height; one
                    // sample more or less makes twice that.
                    clicks += u64::from(last.is_some_and(|l| (i32::from(l) - i32::from(*s)).unsigned_abs() > u32::from(full) * 3 / 10));
                    last = Some(*s);
                }
            }
            if from.elapsed().as_secs() / 60 > said {
                said += 1;
                let now = b.snapshot();
        let p = pc(&now, "Gaming PC").unwrap();
                println!("LINK minute {said}: quiet {quiet} of {blocks}, clicks {clicks}, delay {:.0} ms, waiting {} ms, lost {}, late {}, ran dry {}, pieces {:?}",
                    p["delayMs"].as_f64().unwrap(), p["waitMs"], p["lost"], p["late"], p["dry"], crate::link_audio::sound_pieces());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let now = b.snapshot();
        let p = pc(&now, "Gaming PC").unwrap();
        let (_, least) = crate::link_audio::sound_pieces();
        println!("LINK heard {blocks} blocks, {quiet} quiet, {clicks} clicks, loudest {loudest} (full {full}), delay {:.0} ms, smallest piece {least}", p["delayMs"].as_f64().unwrap());
        assert!(least >= 1024, "Link must not make the sound system work in tiny pieces: {least}");
        assert!(quiet * 500 <= blocks && clicks * 100 <= blocks, "holes in the sound");
        assert!(loudest < full + full / 4, "louder than it was sent: something goes round");
        println!("LINK SOUND PASSED");
    }

    #[test]
    fn the_page_sees_when_the_other_pc_stops_sending() {
        let (a, b) = two(None);
        let (a_id, b_id) = pair(&a, &b);
        b.live.set_way(&a_id, Way::Both).unwrap();
        let plays = |on: bool| wait(|| pc(&b.live.snapshot(), "Gaming PC").is_some_and(|p| p["playing"] == on));
        assert!(plays(true), "its sound comes in");
        // a only receives from now on; b stays on Both.
        a.live.set_way(&b_id, Way::Receive).unwrap();
        assert!(plays(false), "nothing comes from it any more, and the page says so");
        a.live.set_way(&b_id, Way::Both).unwrap();
        assert!(plays(true), "and it's back");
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
        assert!(wait(|| b.live.snapshot()["note"].as_str().unwrap().contains("Wrong code")));
        assert!(wait(|| a.live.snapshot()["note"].as_str().unwrap().contains("wrong code")), "the PC that showed the code says so too");
        assert_eq!(b.live.snapshot()["retry"], a_id.as_str(), "a new code is one press away");
        assert_eq!(a.live.snapshot()["retry"], b_id.as_str());
        // The code is used up on both PCs: the right one is too late now.
        assert_eq!(b.live.enter_code(&a_id, &code), Err(LinkError::NoPairingStarted));
        std::thread::sleep(Duration::from_millis(1300));
        for (at, other) in [(&a, "Stream PC"), (&b, "Gaming PC")] {
            let s = at.live.snapshot();
            assert_eq!(pc(&s, other).unwrap()["state"], "found", "{s}");
            assert_eq!(pc(&s, other).unwrap()["saved"], false);
        }
        // Pressing Pair again gives a new code, and that one works.
        pair(&a, &b);
    }

    /// A code typed here once is never sent again, also not by the Link that
    /// starts after a rename or after Link was switched off and on.
    #[test]
    fn a_used_code_isnt_sent_again_even_by_the_next_link() {
        let (a, b) = two(None);
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").is_some() && pc(&b.live.snapshot(), "Gaming PC").is_some()));
        let b_id = b.live.my_id();
        let a_id = a.live.my_id();
        let ask = || {
            let code = a.live.pair(&b_id).unwrap();
            assert!(wait(|| b.live.snapshot()["asked"] == a_id.as_str()));
            code
        };
        let code = ask();
        let wrong = if code == "314159" { "271828" } else { "314159" };
        b.live.enter_code(&a_id, wrong).unwrap();
        assert!(wait(|| b.live.snapshot()["note"].as_str().unwrap().contains("Wrong code")));
        ask();
        assert_eq!(b.live.enter_code(&a_id, wrong), Err(LinkError::CodeUsed));
        assert_eq!(b.live.used_codes(), [wrong]);

        let (c, d) = two(None);
        assert!(wait(|| pc(&c.live.snapshot(), "Stream PC").is_some() && pc(&d.live.snapshot(), "Gaming PC").is_some()));
        d.live.keep_used_codes(b.live.used_codes());
        c.live.pair(&d.live.my_id()).unwrap();
        assert!(wait(|| d.live.snapshot()["asked"] == c.live.my_id().as_str()));
        assert_eq!(d.live.enter_code(&c.live.my_id(), wrong), Err(LinkError::CodeUsed));
    }

    /// "Not now" takes the question away for good, though the other PC keeps
    /// sending the same ask; a new press of Pair there asks again. A pair
    /// that was paired before stays paired.
    #[test]
    fn not_now_holds_and_keeps_an_old_pairing() {
        let (a, b) = two(None);
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").is_some() && pc(&b.live.snapshot(), "Gaming PC").is_some()));
        let (a_id, b_id) = (a.live.my_id(), b.live.my_id());
        for (before, after) in [("found", "found"), ("paired", "paired")] {
            assert!(wait(|| pc(&b.live.snapshot(), "Gaming PC").unwrap()["state"] == before));
            a.live.pair(&b_id).unwrap();
            assert!(wait(|| pc(&b.live.snapshot(), "Gaming PC").unwrap()["state"] == "waiting"));
            b.live.turn_down(&a_id).unwrap();
            std::thread::sleep(Duration::from_millis(2300));
            let s = b.live.snapshot();
            assert_eq!(pc(&s, "Gaming PC").unwrap()["state"], after, "{s}");
            assert_eq!(s["note"], "");
            if before == "found" {
                pair(&a, &b);
            }
        }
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

    #[test]
    fn a_mute_is_silent_at_once_and_comes_back_a_little_at_a_time() {
        let tone = demo_block(7, 0).samples;
        let full = tone.iter().map(|v| v.unsigned_abs()).max().unwrap();
        let mut gain = 1.0;
        let mut s = tone.clone();
        through_mute(&mut gain, false, &mut s);
        assert_eq!(s, tone, "unmuted, nothing changes");
        // Muted: down to nothing within the one block (so it doesn't click),
        // and silent from the next one.
        through_mute(&mut gain, true, &mut s);
        assert!(gain == 0.0 && s[BLOCK_SAMPLES - 2..].iter().all(|v| v.unsigned_abs() < full / 50), "{:?}", &s[BLOCK_SAMPLES - 2..]);
        let mut s = tone.clone();
        through_mute(&mut gain, true, &mut s);
        assert!(s.iter().all(|v| *v == 0), "silent");
        // Back up, a step a block: never more than a step louder at once.
        let mut last = 0u16;
        let mut blocks = 0;
        while gain < 1.0 {
            let mut s = tone.clone();
            through_mute(&mut gain, false, &mut s);
            let peak = s.iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!(peak <= last + full / UNMUTE_BLOCKS as u16 + 2, "block {blocks}: {last} to {peak}");
            last = peak;
            blocks += 1;
        }
        assert_eq!(blocks, UNMUTE_BLOCKS, "a second to come all the way back");
        // Muted again half-way back: from the bottom again after.
        gain = 0.5;
        let mut s = tone.clone();
        through_mute(&mut gain, true, &mut s);
        assert!(gain == 0.0 && s.iter().all(|v| v.unsigned_abs() <= full / 2 + 1));
    }

    /// Link's mutes, both ways, over the network between two copies.
    #[test]
    fn muting_link_sends_and_plays_silence_and_unmuting_fades_back_in() {
        let (a, b) = two(None);
        let (a_id, _) = pair(&a, &b);
        b.live.set_way(&a_id, Way::Receive).unwrap();
        let peak = || b.heard.peak.load(Ordering::Relaxed);
        let loud = demo_block(7, 0).samples.iter().map(|v| v.unsigned_abs() as usize).max().unwrap();
        assert!(wait(|| peak() > loud / 2), "the sound plays");
        assert_eq!(b.live.snapshot()["receiveMuted"], false);
        // What b plays from other PCs, muted: still played, but silent.
        b.live.set_mutes(Mutes { send: false, receive: true });
        assert!(wait(|| peak() == 0), "muted: silence");
        let n = b.heard.blocks.load(Ordering::Relaxed);
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > n + 40) && peak() == 0, "it keeps playing, as silence");
        assert_eq!(b.live.snapshot()["receiveMuted"], true);
        b.live.set_mutes(Mutes::default());
        assert!(wait(|| peak() > 0));
        assert!(peak() < loud / 2, "it comes back a little at a time: {}", peak());
        assert!(wait(|| peak() > loud * 9 / 10), "all the way back");
        // What a sends, muted: b hears silence, though a still sends.
        a.live.set_mutes(Mutes { send: true, receive: false });
        assert!(wait(|| peak() == 0), "muted at a: silence at b");
        assert_eq!(a.live.snapshot()["sendMuted"], true);
        let n = b.heard.blocks.load(Ordering::Relaxed);
        assert!(wait(|| b.heard.blocks.load(Ordering::Relaxed) > n + 40), "the blocks still go");
        a.live.set_mutes(Mutes::default());
        assert!(wait(|| peak() > 0));
        assert!(peak() < loud / 2, "it comes back a little at a time: {}", peak());
        assert!(wait(|| peak() > loud * 9 / 10));
    }

    /// Muted from the start (saved so, say): not a bit of sound goes out or
    /// is played, even in the first block of a new stream.
    #[test]
    fn link_muted_from_the_start_is_silent_from_the_first_block() {
        let (a, b) = two(None);
        a.live.set_mutes(Mutes { send: true, receive: false });
        let (a_id, _) = pair(&a, &b);
        b.live.set_way(&a_id, Way::Receive).unwrap();
        let blocks = || b.heard.blocks.load(Ordering::Relaxed);
        assert!(wait(|| blocks() > 40), "the blocks still go");
        assert_eq!(b.heard.loudest.load(Ordering::Relaxed), 0, "nothing of what a sends is heard");
        // And what b plays, muted before a new PC's sound starts.
        let (c, d) = two(None);
        d.live.set_mutes(Mutes { send: false, receive: true });
        let (c_id, _) = pair(&c, &d);
        d.live.set_way(&c_id, Way::Receive).unwrap();
        assert!(wait(|| d.heard.blocks.load(Ordering::Relaxed) > 40));
        assert_eq!(d.heard.loudest.load(Ordering::Relaxed), 0, "nothing is played");
    }

    #[test]
    fn a_mute_gain_starts_where_the_mute_is() {
        let mut gains: HashMap<u8, f32> = HashMap::new();
        let tone = demo_block(7, 0).samples;
        let mut s = tone.clone();
        through_mute(mute_gain(&mut gains, 1, true), true, &mut s);
        assert!(s.iter().all(|v| *v == 0), "muted: silent from the first sample");
        let mut s = tone.clone();
        through_mute(mute_gain(&mut gains, 2, false), false, &mut s);
        assert_eq!(s, tone, "unmuted: as it is");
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

    pub(super) fn one(name: &str, dir: Option<&Path>, file: &str) -> Pc {
        let heard = Heard::default();
        let port = free_port();
        let live = LinkLive::start(name, &format!("127.0.0.1:{port}"), NoiseLock::generate().unwrap(), vec![], dir.map(|d| d.join(file)), fake(&heard)).unwrap();
        Pc { live, heard, port }
    }

    #[test]
    fn link_starts_with_its_saved_mutes_already_on() {
        let heard = Heard::default();
        let port = free_port();
        let mutes = Mutes { send: true, receive: true };
        let live = LinkLive::start_with("Gaming PC", &format!("127.0.0.1:{port}"), NoiseLock::generate().unwrap(), vec![], None, fake(&heard), Start { mutes, ..Start::default() }).unwrap();
        // Before anything else is asked of it.
        let snap = live.snapshot();
        assert_eq!((snap["sendMuted"].as_bool(), snap["receiveMuted"].as_bool()), (Some(true), Some(true)));
    }

    #[test]
    fn a_pc_in_another_home_is_only_reached_while_that_switch_is_on() {
        let a = one("Gaming PC", None, "a.json");
        let snap = a.live.snapshot();
        assert_eq!((snap["awayOn"].as_bool(), snap["routerState"].as_str()), (Some(false), Some("off")));
        assert!(a.live.connect_to("81.2.69.160").unwrap_err().contains("Turn on"), "nothing is reached while it's off");
        a.live.set_away(true, RouterLook::Off);
        assert!(wait(|| a.live.snapshot()["routerState"] == "refused"), "no router: the port has to be opened by hand");
        assert!(a.live.connect_to("  ").unwrap_err().contains("Type"));
        assert!(a.live.connect_to("192.168.1.20").unwrap_err().contains("at home"));
        assert!(a.live.connect_to("203.0.113.7").is_err(), "an example address isn't on the internet");
        assert!(a.live.connect_to("81.2.69.1600").is_err());
        assert!(a.live.connect_to("81.2.69.160:0").is_err());
        assert!(a.live.connect_to("81.2.69.160").is_ok());
        assert_eq!(a.live.snapshot()["reaching"], true);
        // The port goes to Link's own when none is typed.
        assert_eq!(a.live.with(|s| s.reach.as_ref().and_then(|r| r.target)), Some(SocketAddr::from(([81, 2, 69, 160], LIVE_PORT))));
        a.live.stop_reaching();
        assert_eq!(a.live.snapshot()["reaching"], false);
        assert!(a.live.connect_to("81.2.69.160:47900").is_ok());
        assert_eq!(a.live.with(|s| s.reach.as_ref().and_then(|r| r.target)), Some(SocketAddr::from(([81, 2, 69, 160], 47900))));
        // Turning it off stops reaching and reads nothing from the internet.
        a.live.set_away(false, RouterLook::Off);
        let snap = a.live.snapshot();
        assert_eq!((snap["awayOn"].as_bool(), snap["reaching"].as_bool(), snap["routerState"].as_str()), (Some(false), Some(false), Some("off")));
        assert!(!a.live.with(|s| s.link.accepts("81.2.69.160".parse().unwrap())));
    }

    #[test]
    fn a_pc_that_never_answers_is_given_up_on_with_a_reason() {
        let a = one("Gaming PC", None, "a.json");
        a.live.set_away(true, RouterLook::Off);
        a.live.connect_to("81.2.69.160").unwrap();
        // As if the 20 seconds were up.
        a.live.with(|s| s.reach.as_mut().unwrap().deadline = 0);
        assert!(wait(|| a.live.snapshot()["reaching"] == false));
        let why = a.live.snapshot()["reachError"].as_str().unwrap().to_string();
        assert!(why.contains("couldn't reach that PC") && why.contains("router"), "{why}");
    }

    #[test]
    fn the_router_lets_link_in_only_while_the_switch_is_on() {
        let router = lantern_link::upnp::fake::start(Default::default());
        let a = one("Gaming PC", None, "a.json");
        a.live.set_away(true, RouterLook::At(router.ssdp));
        assert!(wait(|| a.live.snapshot()["routerState"] == "open"), "{}", a.live.snapshot());
        assert_eq!(a.live.snapshot()["publicAddress"], format!("203.0.113.7:{}", a.port), "this home's address, with Link's port");
        assert!(router.state.lock().unwrap().mappings.iter().any(|m| m.0 == a.port));
        a.live.set_away(false, RouterLook::At(router.ssdp));
        assert_eq!(a.live.snapshot()["publicAddress"], "");
        assert!(wait(|| !router.state.lock().unwrap().mappings.iter().any(|m| m.0 == a.port)), "closed again once it's off");
    }

    #[test]
    fn a_provider_that_shares_its_address_is_spotted() {
        let router = lantern_link::upnp::fake::start(lantern_link::upnp::fake::Setup { external_ip: "100.72.1.9".into(), ..Default::default() });
        let a = one("Gaming PC", None, "a.json");
        a.live.set_away(true, RouterLook::At(router.ssdp));
        assert!(wait(|| a.live.snapshot()["routerState"] == "shared"));
        assert_eq!(a.live.snapshot()["publicAddress"], "");
        assert!(router.state.lock().unwrap().mappings.is_empty(), "nothing is opened that nobody can reach");
    }

    #[test]
    fn a_pc_paired_over_the_internet_waits_for_the_switch() {
        let dir = std::env::temp_dir().join(format!("lantern-live-awaysaved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = {
            use lantern_link::lock::Lock;
            NoiseLock::generate().unwrap().public_key()
        };
        let friend = SavedPc { key, name: "Friend's PC".into(), address: "81.2.69.160:47801".into(), way: Way::Receive, mix: "stream".into(), hear: true, level: 1.0, video: Quality::default() };
        store_saved(&dir.join("a.json"), &[friend]).unwrap();
        let a = one("Gaming PC", Some(&dir), "a.json");
        let id = LinkId::from_key(&key);
        // (Known, so it's recognized when it's at home; its address on the
        // internet isn't used.)
        let used = |a: &Pc| a.live.with(|s| s.link.accepts("81.2.69.160".parse().unwrap()));
        assert!(a.live.with(|s| s.link.peer(id).is_some()) && !used(&a), "not used while the switch is off");
        let p = pc(&a.live.snapshot(), "Friend's PC").cloned().unwrap();
        assert_eq!((p["state"].as_str(), p["inAnotherHome"].as_bool(), p["saved"].as_bool()), (Some("away"), Some(true), Some(true)), "still listed, so it can be removed");
        a.live.set_away(true, RouterLook::Off);
        assert!(used(&a), "used once it's on");
        assert_eq!(pc(&a.live.snapshot(), "Friend's PC").unwrap()["inAnotherHome"], true);
        a.live.set_away(false, RouterLook::Off);
        assert!(!used(&a), "let go of again once it's off");
        assert_eq!(pc(&a.live.snapshot(), "Friend's PC").unwrap()["state"], "away");
        assert_eq!(load_saved(&dir.join("a.json")).len(), 1, "and still saved");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The two PCs on the internet need public addresses, so this one runs
    /// only from tests/internet_link_check.sh, which gives this PC two of
    /// them in a network of its own (LANTERN_TEST_PUBLIC="ip1,ip2"). One
    /// side is Lantern Audio's Link, the other the core the Lantern Link app
    /// runs, set up the way that app is with "Link with a PC in another
    /// home" on (port 47801 by default, the internet allowed).
    #[test]
    #[ignore]
    fn lantern_audio_and_the_link_app_link_over_the_internet() {
        let ips = std::env::var("LANTERN_TEST_PUBLIC").expect("run from tests/internet_link_check.sh");
        let (ip_a, ip_b) = ips.split_once(',').unwrap();
        let dir = std::env::temp_dir().join(format!("lantern-live-internet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let heard = Heard::default();
        let secret = *NoiseLock::generate().unwrap().secret();
        let start_a = || LinkLive::start("Gaming PC", &format!("{ip_a}:{LIVE_PORT}"), NoiseLock::from_secret(&secret).unwrap(), vec![], Some(dir.join("a.json")), fake(&heard)).unwrap();
        let a = start_a();
        let mut b = UdpLink::with_lock("Friend's PC", &format!("{ip_b}:{LIVE_PORT}"), Box::new(NoiseLock::generate().unwrap())).unwrap();
        b.set_allow_internet(true);
        b.only_wanted_sound();
        // Nothing from the internet is read while the switch is off.
        a.set_away(false, RouterLook::Off);
        a.connect_to(ip_b).unwrap_err();
        a.set_away(true, RouterLook::Off);
        // A stranger on the internet says hello: it's heard, but an unpaired
        // PC there isn't listed (anyone can say hello from there).
        let mut stranger = UdpLink::with_lock("Pair with me", &format!("{ip_b}:0"), Box::new(NoiseLock::generate().unwrap())).unwrap();
        stranger.set_allow_internet(true);
        let stranger_id = stranger.id();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(3) && a.with(|s| s.link.peer(stranger_id).is_none()) {
            let _ = stranger.introduce(&format!("{ip_a}:{LIVE_PORT}"));
            stranger.poll();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(a.with(|s| s.link.peer(stranger_id).is_some()), "the stranger's hello came in");
        assert!(pc(&a.snapshot(), "Pair with me").is_none(), "but it isn't listed: {}", a.snapshot());
        drop(stranger);
        a.connect_to(ip_b).unwrap();
        let mut code_on_a = String::new();
        let mut asked = false;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(15) {
            for ev in b.poll() {
                if matches!(ev, LinkEvent::PairingAsked(_)) {
                    asked = true;
                }
            }
            let snap = a.snapshot();
            if let Some(p) = pc(&snap, "Friend's PC")
                && p["state"] == "showing"
            {
                code_on_a = p["code"].as_str().unwrap().to_string();
            }
            if asked && !code_on_a.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(asked && !code_on_a.is_empty(), "the Link app's PC answered, and Lantern Audio shows the code: {}", a.snapshot());
        let a_id = a.with(|s| s.link.id());
        b.enter_code(a_id, &code_on_a).unwrap();
        let paired = |a: &LinkLive, b: &mut UdpLink| {
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(15) {
                b.poll();
                if pc(&a.snapshot(), "Friend's PC").is_some_and(|p| p["state"] == "paired" && p["here"] == true) && b.pairings().len() == 1 && b.peer(a_id).is_some_and(|p| p.state == PeerState::Paired) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        };
        assert!(paired(&a, &mut b), "paired over the internet: {}", a.snapshot());
        let p = pc(&a.snapshot(), "Friend's PC").cloned().unwrap();
        assert_eq!((p["inAnotherHome"].as_bool(), p["saved"].as_bool()), (Some(true), Some(true)));
        // Over the internet the sound is locked even with both switches off.
        a.set_lock_sound(false);
        b.set_lock_sound(false);
        let b_id = b.id();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(2) {
            b.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(a.with(|s| s.link.sound_locked(b_id)), Some(true));
        assert_eq!(b.sound_locked(a_id), Some(true));
        // Sound from the Link app's PC plays here once this PC receives.
        a.set_way(&hex(&b_id.0), Way::Receive).unwrap();
        let mut n = 0u32;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) && heard.blocks.load(Ordering::Relaxed) < 20 {
            b.poll();
            n += 1;
            let _ = b.send(a_id, &demo_block(n, 0));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(heard.blocks.load(Ordering::Relaxed) >= 20, "sound came across: {}", heard.blocks.load(Ordering::Relaxed));
        // The other way round: the Link app's PC types this home's address
        // and shows the code; it's typed here.
        let mut c = UdpLink::with_lock("Second home PC", &format!("{ip_b}:47802"), Box::new(NoiseLock::generate().unwrap())).unwrap();
        c.set_allow_internet(true);
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) && c.peer(a_id).is_none() {
            let _ = c.introduce(&format!("{ip_a}:{LIVE_PORT}"));
            c.poll();
            b.poll();
            std::thread::sleep(Duration::from_millis(20));
        }
        let code_on_c = c.start_pairing(a_id).unwrap();
        let c_id = hex(&c.id().0);
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) && a.snapshot()["asked"] != c_id.as_str() {
            c.poll();
            b.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(pc(&a.snapshot(), "Second home PC").map(|p| p["state"].clone()), Some(json!("waiting")), "{}", a.snapshot());
        a.enter_code(&c_id, &code_on_c).unwrap();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) && !pc(&a.snapshot(), "Second home PC").is_some_and(|p| p["state"] == "paired" && p["saved"] == true) {
            c.poll();
            b.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(pc(&a.snapshot(), "Second home PC").is_some_and(|p| p["state"] == "paired" && p["inAnotherHome"] == true), "{}", a.snapshot());
        drop(c);
        // Saved, and found again after Lantern Audio restarts, once the
        // switch is on.
        assert!(load_saved(&dir.join("a.json")).iter().any(|s| s.away() && s.id() == b_id));
        drop(a);
        let a = start_a();
        a.set_away(true, RouterLook::Off);
        assert!(paired(&a, &mut b), "connected again after a restart: {}", a.snapshot());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One of two homes, each behind a router of its own. Run by
    /// tests/two_homes_check.sh, which builds the routers and starts this
    /// twice. LANTERN_HOME is "a" or "b", LANTERN_THEIRS the other home's
    /// internet address when this side types it ("" when it only waits), and
    /// LANTERN_BETWEEN a folder that stands in for the phone call: each side
    /// leaves the code it shows there and types the other's.
    #[test]
    #[ignore]
    fn one_of_two_homes() {
        let var = |n: &str| std::env::var(n).expect("run from tests/two_homes_check.sh");
        let (me, theirs, between) = (var("LANTERN_HOME"), var("LANTERN_THEIRS"), PathBuf::from(var("LANTERN_BETWEEN")));
        let other = if me == "a" { "b" } else { "a" };
        let secret = *NoiseLock::generate().unwrap().secret();
        let saved = between.join(format!("{me}.json"));
        let start = || {
            let l = LinkLive::start(&format!("Home {me}"), &format!("0.0.0.0:{LIVE_PORT}"), NoiseLock::from_secret(&secret).unwrap(), vec![], Some(saved.clone()), fake(&Heard::default())).unwrap();
            l.set_away(true, RouterLook::Off);
            l
        };
        let linked = |l: &LinkLive| pc(&l.snapshot(), &format!("Home {other}")).is_some_and(|p| p["state"] == "paired" && p["here"] == true);
        // Both sides have to agree that it's linked, and stay that way.
        let both_linked = |l: &LinkLive, round: &str| {
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(12) {
                let snap = l.snapshot();
                let theirs = std::fs::read_to_string(between.join(format!("code-{other}"))).unwrap_or_default();
                if let Some(p) = pc(&snap, &format!("Home {other}")) {
                    if p["state"] == "showing" && !between.join(format!("code-{me}")).exists() {
                        std::fs::write(between.join("new"), p["code"].as_str().unwrap()).unwrap();
                        std::fs::rename(between.join("new"), between.join(format!("code-{me}"))).unwrap();
                    }
                    if p["state"] == "waiting" && theirs.len() == 6 {
                        let _ = l.enter_code(p["id"].as_str().unwrap(), &theirs);
                    }
                }
                let mark = between.join(format!("{round}-{me}"));
                if linked(l) { std::fs::write(&mark, "").unwrap(); } else { let _ = std::fs::remove_file(&mark); }
                if linked(l) && between.join(format!("{round}-{other}")).exists() {
                    std::thread::sleep(Duration::from_secs(1));
                    return linked(l);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            println!("{me}: {}", l.snapshot());
            false
        };
        let l = start();
        if !theirs.is_empty() {
            l.connect_to(&theirs).unwrap();
        }
        let first = both_linked(&l, "first");
        drop(l);
        println!("RESULT {me} linked {first}");
        if first {
            std::thread::sleep(Duration::from_secs(1));
            println!("RESULT {me} again {}", both_linked(&start(), "again"));
        }
    }

    #[test]
    fn the_saved_list_skips_damaged_entries_and_keeps_pcs_in_another_home() {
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
                    {{"key":"{k4}","name":"multicast","address":"224.0.0.5:47801"}},
                    {{"key":"{k3}","name":"odd mix","address":"10.0.0.5:47801","way":"sideways","mix":"../etc"}}]"#,
                k2 = hex(&[8u8; KEY_LEN]),
                k3 = hex(&[9u8; KEY_LEN]),
                k4 = hex(&[10u8; KEY_LEN])
            ),
        )
        .unwrap();
        let v = load_saved(&f);
        assert_eq!(v.len(), 3, "{v:?}");
        assert_eq!(v[0].name, "Home PC");
        assert!(!v[0].away());
        assert_eq!((v[0].way, v[0].mix.as_str()), (Way::Both, "you"));
        assert_eq!(v[1].name, "internet");
        assert!(v[1].away(), "a PC paired over the internet is kept, as a PC in another home");
        assert_eq!((v[2].way, v[2].mix.as_str()), (Way::Send, "stream"), "unknown choices fall back to the defaults");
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

    /// The other way round: that PC closed, lost its list of pairings and is
    /// back, while this one ran all the time.
    #[test]
    fn a_pc_that_closed_and_forgot_this_one_can_be_paired_again() {
        let dir = std::env::temp_dir().join(format!("lantern-live-forgot-{}", std::process::id()));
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
        drop(b);
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").is_some_and(|p| p["offThere"] == true)), "it said goodbye");
        std::fs::remove_file(dir.join("b.json")).unwrap();
        let b = mk("Stream PC", pb, pa, "b");
        // The card offers Pair for state away without offThere.
        assert!(wait_up_to(Duration::from_secs(20), || pc(&a.live.snapshot(), "Stream PC").is_some_and(|p| p["state"] == "away" && p["offThere"] == false && p["forgot"] == true)), "{}", a.live.snapshot());
        let code = a.live.pair(&b_id).unwrap();
        assert!(wait(|| b.live.snapshot()["asked"] == a_id.as_str()), "b is asked");
        b.live.enter_code(&a_id, &code).unwrap();
        assert!(wait(|| pc(&a.live.snapshot(), "Stream PC").is_some_and(|p| p["state"] == "paired" && p["here"] == true)
            && pc(&b.live.snapshot(), "Gaming PC").is_some_and(|p| p["state"] == "paired")), "paired again");
        let _ = std::fs::remove_dir_all(&dir);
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

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Live control of Lantern Audio's sound devices in PipeWire, while they
//! run: routing ticks, faders and mute buttons, which channel each app
//! plays into, the listening device, and making the channels the
//! computer's default output. None of this cuts the sound; only renaming a
//! channel (src/pw_config.rs) needs PipeWire restarted.
//!
//! The graph is read with `pw-dump` and changed with `pw-metadata` and
//! `wpctl`, the tools that come with PipeWire and WirePlumber. They sit
//! behind the [`Tools`] trait so the self-test and the unit tests use a
//! pretend graph ([`Pretend`]) and never touch the computer's own sound.

use crate::pw_config::{self, CHANNELS, MIXES, PREFIX};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One node (a device, an app's sound, or a piece of Lantern Audio's own).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub id: u32,
    /// PipeWire's object.serial: unlike the id, never used again for a
    /// later node (the id when an old PipeWire gives none).
    pub serial: u64,
    pub name: String,
    pub description: String,
    pub class: String,
    /// The app's own name, for an app's sound.
    pub app: String,
    /// The program playing it (Wine for a Windows game).
    pub binary: String,
    /// Names of the nodes this one sends sound into.
    pub sends_to: Vec<String>,
    /// Fader position 0..1 (what wpctl shows), and mute.
    pub level: Option<f32>,
    pub muted: Option<bool>,
    /// It's there, but no sound runs through it yet (or any more).
    pub resting: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    /// The output the user picked as the computer's default, by node name.
    pub configured_default: Option<String>,
    /// The output programs without a choice of their own play on right now.
    pub default_now: Option<String>,
    /// The same for the default mic.
    pub configured_mic: Option<String>,
    /// The running PipeWire's cookie (a random number each time PipeWire
    /// starts), when pw-dump gave it. A new cookie means PipeWire restarted,
    /// even if nothing here asked it to.
    pub cookie: Option<u64>,
    /// The mic the person picked for the mixer: one of more than one Beacn
    /// mic, or any other mic there is. Not read from PipeWire: set by src/sound_hub.rs.
    pub mic_pick: Option<String>,
    /// The channels' extras the mixer's sound should go through now (see
    /// src/fx.rs). Not read from PipeWire: set by src/sound_hub.rs.
    pub through: Vec<String>,
    /// The sample rate PipeWire was told to run at (its settings
    /// metadata's `clock.force-rate`), when one is set.
    pub forced_rate: Option<u32>,
}

/// The sample rate the person picked for the computer's sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RateChoice {
    /// 96 kHz while a Beacn Studio's second port is there (it needs it),
    /// otherwise the computer's own choice.
    #[default]
    Auto,
    Hz48,
    Hz96,
}

impl RateChoice {
    pub fn code(self) -> &'static str {
        match self {
            RateChoice::Auto => "auto",
            RateChoice::Hz48 => "48000",
            RateChoice::Hz96 => "96000",
        }
    }
    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(RateChoice::Auto),
            "48000" => Some(RateChoice::Hz48),
            "96000" => Some(RateChoice::Hz96),
            _ => None,
        }
    }
}

/// The rate PipeWire should be held at for this choice, or 0 for none.
pub fn wanted_rate(g: &Graph, choice: RateChoice) -> u32 {
    match choice {
        RateChoice::Hz48 => 48000,
        RateChoice::Hz96 => 96000,
        RateChoice::Auto if g.studio_link(true, 1).is_some() || g.studio_link(false, 1).is_some() => 96000,
        RateChoice::Auto => 0,
    }
}

/// Said when another program set its own sample rate over Lantern Audio's.
pub const RATE_LEFT: &str = "Another program changed your computer's sample rate. Lantern Audio is leaving it as that program set it until your computer's sound restarts.";
/// Said when the rate Lantern Audio set keeps going away.
pub const RATE_NOT_KEPT: &str = "Lantern Audio couldn't keep your computer's sound at the sample rate it needs, so it has stopped trying until your computer's sound restarts.";

/// After putting the rate back once, it has to stay this long before it's
/// put back again; gone sooner means something is undoing it.
pub const RATE_STEADY: std::time::Duration = std::time::Duration::from_secs(60);
/// How long a rate that never shows as set is tried for. Counted in time,
/// not in looks: PipeWire can be slow to show it (a busy start, just after
/// a wake), and looks come quickly then.
pub const RATE_TRY_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// Holds PipeWire at the rate Lantern Audio wants (see [`wanted_rate`])
/// without fighting anyone: a rate Lantern Audio set that goes away (say the
/// sound system's settings were reset) is put back once, calmly; one that
/// keeps going away, or that another program replaced with its own, is left
/// alone with one plain note, until PipeWire restarts or the person picks
/// another rate. A rate someone else set is only ever cleared if it's the
/// one Lantern Audio set.
#[derive(Debug, Default)]
pub struct RateHold {
    /// The rate Lantern Audio set, while it holds it.
    ours: Option<u32>,
    /// The wanted rate was seen in place since things started afresh.
    held: bool,
    /// Since when it's been tried without being seen in place.
    trying: Option<std::time::Instant>,
    /// When it was last put back after going away.
    put_back: Option<std::time::Instant>,
    /// Left as it is until things start afresh.
    left_alone: bool,
    /// Where the rate set is written down for a Lantern Audio opened later:
    /// it stays set in PipeWire after this one closes.
    memory: Option<PathBuf>,
}

impl RateHold {
    /// Start afresh: PipeWire restarted (its old settings are gone with it,
    /// so nothing there is Lantern Audio's any more), or the person picked
    /// another rate.
    pub fn afresh(&mut self, pipewire_restarted: bool) {
        let ours = if pipewire_restarted { None } else { self.ours };
        *self = RateHold { ours, memory: self.memory.take(), ..RateHold::default() };
    }

    /// Know the rate set by the Lantern Audio that ran before, if this is
    /// still the same PipeWire (its cookie says so), and write down the ones
    /// set from now on. The file is gone after logging out, as PipeWire is.
    pub fn recall(&mut self, memory: Option<PathBuf>, cookie: Option<u64>) {
        let text = memory.as_deref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        if let Some((c, r)) = text.trim().split_once(' ')
            && let (Ok(c), Ok(r)) = (c.parse::<u64>(), r.parse::<u32>())
            && Some(c) == cookie
            && r != 0
        {
            self.ours = self.ours.or(Some(r));
        }
        self.memory = memory;
    }

    /// What to change now, if anything, and a note for the person if it
    /// can't be kept. `now` is when this look happens.
    pub fn plan(&mut self, g: &Graph, want: u32, now: std::time::Instant) -> (Option<Change>, Option<&'static str>) {
        let rate = g.forced_rate.unwrap_or(0);
        if want == 0 {
            let ours = self.ours;
            self.afresh(false);
            if ours != Some(rate) {
                // Not ours (any more): someone else's rate is never cleared.
                self.ours = None;
            }
            return (plan_rate(g, 0, self.ours), None);
        }
        if self.left_alone {
            return (None, None);
        }
        if rate == want {
            self.held = true;
            self.trying = None;
            return (None, None);
        }
        if self.held {
            // It was there, and has changed under Lantern Audio.
            self.held = false;
            if rate != 0 && self.ours != Some(rate) {
                // Another program set its own: that one stays.
                log::info!("another program set the sample rate to {rate}; leaving it");
                self.left_alone = true;
                self.ours = None;
                return (None, Some(RATE_LEFT));
            }
            if self.put_back.is_some_and(|t| now.saturating_duration_since(t) < RATE_STEADY) {
                log::warn!("the sample rate keeps going away; leaving it");
                self.left_alone = true;
                return (None, Some(RATE_NOT_KEPT));
            }
            log::info!("the sample rate went away; putting {want} back");
            self.put_back = Some(now);
            self.trying = Some(now);
            return (Some(Change::ForceRate(want)), None);
        }
        let since = *self.trying.get_or_insert(now);
        if now.saturating_duration_since(since) >= RATE_TRY_FOR {
            log::warn!("the sample rate {want} never showed as set; leaving it");
            self.left_alone = true;
            return (None, Some(RATE_NOT_KEPT));
        }
        (Some(Change::ForceRate(want)), None)
    }

    /// It has stopped trying (until things start afresh): its note still
    /// holds. Once it's trying again, the note is over.
    pub fn given_up(&self) -> bool {
        self.left_alone
    }

    /// The change from [`RateHold::plan`] was made (or not).
    pub fn done(&mut self, c: &Change, ok: bool, cookie: Option<u64>) {
        if let (Change::ForceRate(r), true) = (c, ok) {
            self.ours = (*r != 0).then_some(*r);
            if let Some(p) = &self.memory {
                let _ = match (self.ours, cookie) {
                    (Some(r), Some(c)) => crate::profiles::write_new(p, format!("{c} {r}\n").as_bytes(), Some(0o600)),
                    _ => std::fs::remove_file(p),
                };
            }
        }
    }
}

/// The change that holds PipeWire at the wanted rate. A rate set by
/// someone else is cleared only if Lantern Audio set it (`ours`), so the
/// person's own setting is never undone.
pub fn plan_rate(g: &Graph, want: u32, ours: Option<u32>) -> Option<Change> {
    let now = g.forced_rate.unwrap_or(0);
    if want != 0 {
        (now != want).then_some(Change::ForceRate(want))
    } else {
        (now != 0 && ours == Some(now)).then_some(Change::ForceRate(0))
    }
}

/// Whether a node is a Beacn device's, by its ALSA name. The name comes from
/// the USB device's own names, so it's matched whatever the case ("BEACN").
pub fn is_beacn(n: &Node) -> bool {
    n.name.to_ascii_lowercase().contains("beacn")
}

/// A mic that does its own voice work and has settings Lantern knows: a
/// Beacn Mic or Studio. (The Beacn Headset isn't known, so it's a mic like
/// any other: picked by hand, with the voice work done here.)
pub fn is_beacn_mic(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("beacn") && !name.contains("headset") && !name.contains("headphone")
}

/// PipeWire restarted between these two reads (its cookie changed): the
/// meters' listeners and the apps' serials from before belong to the old
/// one. False when either read has no cookie.
pub fn pipewire_restarted(before: &Graph, after: &Graph) -> bool {
    matches!((before.cookie, after.cookie), (Some(a), Some(b)) if a != b)
}

/// Which of the Studio's second-port ("Link") channels a node is, from the
/// names Linux's sound setup (alsa-ucm-conf's Beacn Studio "Link" profile)
/// gives them: outputs `Line1`..`Line4` are Link 4..Link 1, inputs
/// `Line5`..`Line8` are Link 4..Link 1. Returns (is an output, 1 to 4).
///
/// PipeWire names such a node like
/// `alsa_output.usb-Beacn_Studio_SERIAL-00.Link__Line4__sink`. Taken from
/// alsa-ucm-conf's files, not seen on a real Studio yet (check on real gear).
pub fn link_slot(n: &Node) -> Option<(bool, u8)> {
    if !is_beacn(n) {
        return None;
    }
    let at = n.name.find("__Line")? + "__Line".len();
    let rest = &n.name[at..];
    let digit = rest.chars().next()?.to_digit(10)? as u8;
    let tail = &rest[1..];
    match (n.class.as_str(), digit) {
        ("Audio/Sink", 1..=4) if tail.starts_with("__sink") => Some((true, 5 - digit)),
        ("Audio/Source", 5..=8) if tail.starts_with("__source") => Some((false, 9 - digit)),
        _ => None,
    }
}

/// A node that is one of the Studio's second-port channels, never its
/// headphones or mic.
pub fn is_link_node(n: &Node) -> bool {
    link_slot(n).is_some()
}

impl Graph {
    pub fn by_name(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.name == name)
    }
    /// Whether Lantern Audio's devices are loaded.
    pub fn has_lantern(&self) -> bool {
        self.by_name(&pw_config::mix_node(0)).is_some()
    }
    /// Real outputs (never Lantern Audio's own, and never the Studio's
    /// second port, which goes to another computer), for "Your listening
    /// device".
    pub fn outputs(&self) -> Vec<&Node> {
        self.nodes
            .iter()
            .filter(|n| n.class == "Audio/Sink" && !n.name.starts_with(PREFIX) && !is_link_node(n) && pw_config::usable_node_name(&n.name))
            .collect()
    }
    /// The mic the mixer uses: the one the person picked, Beacn's or not, or
    /// the only Beacn one (a Mic, or a Studio's own mic input). While the
    /// picked one is unplugged there's none, even with another mic there: a
    /// mic never goes live without the person choosing it (the window offers
    /// it). Never one of the Studio's second-port inputs.
    pub fn my_mic(&self) -> Option<&Node> {
        match self.mic_pick.as_deref() {
            Some(p) => picked_mic(self, p),
            None => my_mics(self).next(),
        }
    }
    /// The mixer's mic when it isn't Beacn's: the computer does its voice
    /// work (src/voice.rs).
    pub fn other_mic(&self) -> Option<&Node> {
        self.my_mic().filter(|n| !is_beacn_mic(&n.name))
    }
    /// Where the mixer's mic is heard with its voice work in it, and whether
    /// that's the helper's doing. A Beacn mic does its own, so that's the mic
    /// itself.
    pub fn mic_heard(&self) -> Option<(String, bool)> {
        let mic = self.my_mic()?;
        let worked = !is_beacn_mic(&mic.name) && self.through.iter().any(|t| t == crate::fx::MIC);
        Some(if worked { (crate::fx::sink(crate::fx::MIC), true) } else { (mic.name.clone(), false) })
    }

    /// The Beacn headphone output, if one is plugged in. Never one of the
    /// Studio's second-port outputs.
    #[cfg(test)]
    pub fn beacn_output(&self) -> Option<&Node> {
        self.outputs().into_iter().find(|n| n.name.starts_with("alsa_output.") && is_beacn(n) && !is_link_node(n))
    }
    /// The headphones, or the mic, of the Beacn device with this serial. With
    /// only one Beacn device in the sound system it's that one, whatever its
    /// name says; with more and no match, none, rather than the wrong one.
    ///
    /// Any other mic goes by its [`mic_code`]; its output is the one of the
    /// same headset, if it has one.
    pub fn output_of(&self, serial: &str) -> Option<&Node> {
        if let Some(mic) = self.other_of(serial) {
            let usb = |name: &str| name.split_once('.').and_then(|(_, n)| n.rsplit_once('.')).map(|(d, _)| d.to_string());
            let mine = usb(&mic.name)?;
            return self.outputs().into_iter().find(|n| usb(&n.name).as_ref() == Some(&mine));
        }
        one_of(self.outputs().into_iter().filter(|n| n.name.starts_with("alsa_output.") && is_beacn(n)).collect(), serial)
    }
    pub fn mic_of(&self, serial: &str) -> Option<&Node> {
        self.other_of(serial).or_else(|| one_of(my_mics(self).filter(|n| is_beacn_mic(&n.name)).collect(), serial))
    }
    fn other_of(&self, code: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| could_be_my_mic(n) && !is_beacn_mic(&n.name) && other_code(&n.name) == code)
    }
    /// The Studio's second-port output (`out` true) or input for a Link
    /// channel (1 to 4).
    pub fn studio_link(&self, out: bool, channel: u8) -> Option<&Node> {
        self.nodes.iter().find(|n| link_slot(n) == Some((out, channel)) && pw_config::usable_node_name(&n.name))
    }
    /// Apps playing sound (not Lantern Audio's own streams).
    pub fn apps(&self) -> Vec<&Node> {
        self.nodes.iter().filter(|n| n.class == "Stream/Output/Audio" && !n.name.starts_with(PREFIX)).collect()
    }
}

/// The part of a node's name that stays when the device's sound setup
/// ("mono-fallback", say) is changed. Only for the setups the sound system
/// itself names: what comes last in any other name can be which of a sound
/// card's mics it is ("HiFi__Mic1__source"), or a Bluetooth address.
fn device_part(name: &str) -> &str {
    const SETUPS: [&str; 6] = ["mono-", "stereo-", "multichannel-", "analog-", "iec958-", "pro-input-"];
    match name.rsplit_once('.') {
        Some((device, setup)) if is_beacn_mic(name) || SETUPS.iter().any(|s| setup.starts_with(s)) => device,
        _ => name,
    }
}

/// The mic that was picked: that very one, or else the same device with
/// another sound setup. Never a guess: with two that could be it, none is.
fn picked_mic<'a>(g: &'a Graph, pick: &str) -> Option<&'a Node> {
    let mics = || g.nodes.iter().filter(|n| could_be_my_mic(n) && (!is_beacn_mic(pick) || n.name.starts_with("alsa_input.")));
    if let Some(n) = mics().find(|n| n.name == pick) {
        return Some(n);
    }
    let mut same = mics().filter(|n| device_part(&n.name) == device_part(pick));
    same.next().filter(|_| is_beacn_mic(pick) || same.next().is_none())
}

/// What the device made of another mic goes by: the same one whatever its
/// sound setup, as far as there's only one of it.
pub fn other_code(name: &str) -> String {
    mic_code(if name.contains(".pro-input-") { name } else { device_part(name) })
}

fn one_of<'a>(nodes: Vec<&'a Node>, serial: &str) -> Option<&'a Node> {
    // PipeWire writes anything but plain letters and digits as "_".
    let plain: String = serial.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
    let named = nodes.iter().copied().find(|n| !plain.is_empty() && n.name.contains(&format!("_{plain}-")));
    named.or_else(|| nodes.first().copied().filter(|_| nodes.len() == 1))
}

fn props_str(p: &Value, key: &str) -> String {
    p.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

/// An app's name without the number of its run: TeamSpeak 6 calls itself
/// "TeamSpeak [264249]", with another number at every start. Apps are shown
/// and remembered by this name.
fn app_name(name: String) -> String {
    match name.strip_suffix(']').and_then(|n| n.rsplit_once(" [")) {
        Some((n, run)) if !n.trim().is_empty() && !run.is_empty() && run.bytes().all(|b| b.is_ascii_digit()) => n.trim_end().to_string(),
        _ => name,
    }
}

/// The objects pw-dump lists, or None if they don't read. When something
/// changes while it looks (an app starts to play, say), it prints another
/// list with what changed after the first one, sometimes several: what comes
/// later replaces what came before, and without "info" it has gone.
fn objects(dump: &str) -> Option<Vec<Value>> {
    let mut all: Vec<Value> = Vec::new();
    let mut at: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
    for list in serde_json::Deserializer::from_str(dump).into_iter::<Vec<Value>>() {
        for o in list.ok()? {
            let Some(id) = o.get("id").and_then(|v| v.as_u64()) else { continue };
            match at.get(&id) {
                Some(&i) => newer(&mut all[i], o),
                None => {
                    at.insert(id, all.len());
                    all.push(o);
                }
            }
        }
    }
    all.retain(|o| !matches!(o.get("info"), Some(Value::Null)));
    Some(all)
}

/// What pw-dump said again about an object it had already printed. The later
/// word wins, but a part it leaves out (such as the params, when only the
/// state changed) stays as it was. Another type under the same number is
/// another object.
fn newer(old: &mut Value, new: Value) {
    let same = old.get("type") == new.get("type") || new.get("type").is_none();
    match (old.as_object_mut(), new) {
        (Some(o), Value::Object(n)) if same => {
            for (k, v) in n {
                match (o.get_mut(&k).filter(|_| k == "info").and_then(Value::as_object_mut), v) {
                    (Some(info), Value::Object(more)) => info.extend(more),
                    (_, v) => {
                        o.insert(k, v);
                    }
                }
            }
        }
        (_, new) => *old = new,
    }
}

/// Read `pw-dump`'s output. Anything odd in it is skipped, never trusted.
pub fn parse(dump: &str) -> Graph {
    let Some(objects) = objects(dump) else { return Graph::default() };
    let mut nodes: BTreeMap<u64, Node> = BTreeMap::new();
    let mut links = Vec::new();
    let mut configured_default = None;
    let mut default_now = None;
    let mut configured_mic = None;
    let mut cookie = None;
    let mut forced_rate = None;
    for o in &objects {
        let kind = o.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let info = o.get("info").unwrap_or(&Value::Null);
        let Some(id) = o.get("id").and_then(|v| v.as_u64()) else { continue };
        if kind.ends_with(":Core") {
            cookie = info.get("cookie").and_then(|v| v.as_u64());
        } else if kind.ends_with(":Node") {
            let p = info.get("props").unwrap_or(&Value::Null);
            let serial = match p.get("object.serial") {
                Some(Value::Number(v)) => v.as_u64(),
                Some(Value::String(v)) => v.parse().ok(),
                _ => None,
            };
            let mut n = Node {
                id: id as u32,
                serial: serial.unwrap_or(id),
                name: props_str(p, "node.name"),
                description: props_str(p, "node.description"),
                class: props_str(p, "media.class"),
                app: app_name(props_str(p, "application.name")),
                binary: props_str(p, "application.process.binary"),
                resting: info.get("state").and_then(|s| s.as_str()).is_some_and(|s| s != "running"),
                ..Node::default()
            };
            if let Some(Value::Array(ps)) = info.get("params").and_then(|v| v.get("Props")) {
                for pr in ps {
                    if let Some(v) = pr.get("channelVolumes").and_then(|v| v.as_array()).and_then(|a| a.first()).and_then(|v| v.as_f64()) {
                        n.level = Some((v.max(0.0) as f32).cbrt());
                    }
                    if let Some(m) = pr.get("mute").and_then(|v| v.as_bool()) {
                        n.muted = Some(m);
                    }
                }
            }
            nodes.insert(id, n);
        } else if kind.ends_with(":Link") {
            let out = info.get("output-node-id").and_then(|v| v.as_u64());
            let inp = info.get("input-node-id").and_then(|v| v.as_u64());
            if let (Some(a), Some(b)) = (out, inp) {
                links.push((a, b));
            }
        } else if kind.ends_with(":Metadata") && o.get("props").and_then(|p| p.get("metadata.name")).and_then(|v| v.as_str()) == Some("settings") {
            for m in o.get("metadata").and_then(|v| v.as_array()).into_iter().flatten() {
                if m.get("subject").and_then(|v| v.as_u64()) == Some(0) && m.get("key").and_then(|v| v.as_str()) == Some("clock.force-rate") {
                    let v = match m.get("value") {
                        Some(Value::Number(n)) => n.as_u64(),
                        Some(Value::String(t)) => t.trim().parse().ok(),
                        _ => None,
                    };
                    forced_rate = v.filter(|r| (8000..=768_000).contains(r)).map(|r| r as u32);
                }
            }
        } else if kind.ends_with(":Metadata") && o.get("props").and_then(|p| p.get("metadata.name")).and_then(|v| v.as_str()) == Some("default") {
            for m in o.get("metadata").and_then(|v| v.as_array()).into_iter().flatten() {
                if m.get("key").and_then(|v| v.as_str()) == Some("default.configured.audio.sink") {
                    configured_default = m.get("value").and_then(|v| v.get("name")).and_then(|v| v.as_str()).map(String::from);
                }
                if m.get("key").and_then(|v| v.as_str()) == Some("default.audio.sink") {
                    default_now = m.get("value").and_then(|v| v.get("name")).and_then(|v| v.as_str()).map(String::from);
                }
                if m.get("key").and_then(|v| v.as_str()) == Some("default.configured.audio.source") {
                    configured_mic = m.get("value").and_then(|v| v.get("name")).and_then(|v| v.as_str()).map(String::from);
                }
            }
        }
    }
    for (a, b) in links {
        if let Some(to) = nodes.get(&b).map(|n| n.name.clone())
            && let Some(from) = nodes.get_mut(&a)
            && !from.sends_to.contains(&to)
        {
            from.sends_to.push(to);
        }
    }
    Graph { nodes: nodes.into_values().collect(), configured_default, default_now, configured_mic, cookie, forced_rate, mic_pick: None, through: Vec::new() }
}

/// One change to the running graph.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Send a stream somewhere else (pw-metadata target.object).
    Target { id: u32, to: String },
    Level { id: u32, level: f32 },
    Mute { id: u32, on: bool },
    /// Mute or unmute a device's own node (the Beacn mic) in PipeWire's
    /// software volume (the node's Props), never the device's hardware
    /// mixer: nothing is sent to the device.
    SourceMute { id: u32, on: bool },
    /// Hold PipeWire at this sample rate (its settings metadata's
    /// `clock.force-rate`), or let it pick again (0). Live, no restart.
    ForceRate(u32),
    /// Forget where a stream was sent (its target.object), so it goes back
    /// to the desktop's default output.
    Forget { id: u32 },
    /// The computer's default output: a node name, or back to the desktop's choice.
    Default(Option<String>),
    /// The computer's default mic (None: let the desktop pick).
    DefaultMic(Option<String>),
}

impl Change {
    /// What the change is, with the node's id only: node names can hold a
    /// device's serial, so they never go in the log (people paste it into
    /// bug reports).
    pub fn kind(&self) -> String {
        match self {
            Change::Target { id, .. } => format!("move node {id}"),
            Change::ForceRate(r) => format!("sample rate {r}"),
            Change::Level { id, .. } => format!("level of node {id}"),
            Change::Mute { id, .. } => format!("mute of node {id}"),
            Change::SourceMute { id, .. } => format!("mic mute of node {id}"),
            Change::Forget { id } => format!("forget where node {id} goes"),
            Change::Default(_) => "default output".to_string(),
            Change::DefaultMic(_) => "default mic".to_string(),
        }
    }
}

pub use crate::sound_room::Health;

/// What the PipeWire tools can do. The real one runs them; the pretend one
/// keeps a graph in memory.
pub trait Tools: Send {
    fn dump(&mut self) -> Result<String, String>;
    fn apply(&mut self, c: &Change) -> Result<(), String>;
    /// Restart the user's PipeWire so a new config file is loaded.
    fn restart(&mut self) -> Result<(), String>;
    /// The same with the mic muted here: it comes back open unless the sound
    /// system had saved the mute, so it's looked for all the while and muted
    /// as soon as it's there. Gives up looking `HUSH_FOR` after the restart.
    fn restart_muted(&mut self, pick: Option<&str>) -> Result<(), String> {
        let done = self.restart();
        let from = Instant::now();
        let mut calm = 0;
        while calm < HUSH_CALM && from.elapsed() < HUSH_FOR {
            let was = Graph { mic_pick: pick.map(String::from), ..self.dump().map(|t| parse(&t)).unwrap_or_default() };
            for c in plan_mic_mute(&was, true, false) {
                let _ = self.apply(&c);
            }
            calm = still_calm(&was, calm);
            std::thread::sleep(HUSH_STEP);
        }
        done
    }
    /// Tell the channel extras' helper what to do, starting or stopping it
    /// as needed (src/fx_engine.rs).
    fn extras(&mut self, orders: &crate::fx::Orders) -> Result<(), String>;
    /// Do these fades side by side. Gives the ids of any that failed.
    fn fade(&mut self, fades: &[Fade]) -> Vec<u32> {
        fades.iter().filter(|f| !f.run(|c| self.apply(c), Duration::ZERO)).map(|f| f.id).collect()
    }
    /// False when that helper should be running and isn't.
    fn extras_ok(&mut self) -> bool {
        true
    }
    /// The extras' helper that's there now is one this app started.
    fn extras_ours(&mut self) -> bool {
        true
    }
    /// How PipeWire is doing, and whether Lantern's device file is there.
    fn health(&mut self) -> Health {
        Health::default()
    }
    /// There's room for Lantern's devices in PipeWire.
    fn room(&mut self) -> bool {
        true
    }
    /// Where to write down the sample rate Lantern set (see
    /// [`RateHold::recall`]).
    fn rate_memory(&self) -> Option<PathBuf> {
        None
    }
    /// Take Lantern's devices away.
    fn take_away(&mut self) -> Result<(), String> {
        Err("nothing to take away".into())
    }
    /// Start the sound again after it stopped for good (`again`: tried
    /// moments ago).
    fn revive(&mut self, _again: bool) -> Result<(), String> {
        Ok(())
    }
}

/// The mixer as the pages show it: names, routing ticks, faders, mutes,
/// colours, fader links and the knob and press choices.
#[derive(Debug, Clone, PartialEq)]
pub struct Mixer {
    /// Channel names, Main Out first (9).
    pub names: Vec<String>,
    /// One string per mix, one letter per channel after Main Out.
    pub routes: Vec<String>,
    pub you: Vec<f32>,
    pub stream: Vec<f32>,
    pub you_muted: Vec<bool>,
    pub stream_muted: Vec<bool>,
    /// Each channel's colour, a place in the style's list of colours.
    pub colors: Vec<u8>,
    /// Each channel's two faders move together.
    pub linked: Vec<bool>,
    /// What each channel's knob press and button press do, a place in the
    /// lists the pages show (Main Out has its own, shorter lists).
    pub knob: Vec<u8>,
    pub press: Vec<u8>,
    /// Extra mutes for each channel, one letter each ("1" is muted):
    /// everywhere, only the Stream mix, only voice chat, only the
    /// recordings. Main Out has only the first two.
    pub quiet: Vec<String>,
    /// The channels on a Mix's or Mix Create's knobs, in order.
    pub deck: Vec<u8>,
    /// Channels that keep their knob on every page.
    pub deck_lock: Vec<bool>,
    /// The channels' extras: EQ, gate, dipping while you talk, and the
    /// Stream mix's limiter.
    pub fx: crate::fx::Fx,
    /// Channels the person took away. Their settings stay for when they're
    /// added again. Never Main Out or Mic.
    pub gone: Vec<bool>,
    /// Channels that work like any other but aren't in the row on the pages,
    /// which say so while something plays in one. Never one of `BASICS`.
    pub hidden: Vec<bool>,
    /// Hidden ones the person knows something plays in ("It's fine there").
    pub fine: Vec<bool>,
    /// The channel the surround output plays into (Main Out counts as 0).
    /// Whether it's on is `fx.surround`. Both are the same in every setup.
    pub surround_to: usize,
    /// The channels as the pages show them, Main Out first. The person drags
    /// them into the order they like; numbers and settings stay the same.
    pub order: Vec<u8>,
}

/// How many colours a style has for the channels.
const COLORS: u8 = 9;
/// How many knob and button choices a channel has (Main Out has only the
/// first three).
const KNOB_CHOICES: [u8; 2] = [3, 6];
const PRESS_CHOICES: [u8; 2] = [3, 6];

const DEFAULT_NAMES: [&str; 9] = ["Main Out", "Mic", "Chat", "Music", "Browser", "Game", "System", "Extra 1", "Extra 2"];
const DEFAULT_ROUTES: [&str; 5] = ["01111111", "11111111", "10000000", "11011100", "00010000"];

impl Default for Mixer {
    fn default() -> Self {
        Self {
            names: DEFAULT_NAMES.iter().map(|s| s.to_string()).collect(),
            routes: DEFAULT_ROUTES.iter().map(|s| s.to_string()).collect(),
            you: vec![0.72, 0.82, 0.55, 0.66, 0.40, 0.55, 0.55, 0.55, 0.55],
            stream: vec![0.80, 0.82, 0.55, 0.66, 0.40, 0.55, 0.55, 0.55, 0.55],
            you_muted: vec![false, true, false, false, false, false, false, false, false],
            stream_muted: vec![false; 9],
            colors: (0..9).collect(),
            linked: vec![true; 9],
            knob: vec![0, 0, 0, 1, 0, 0, 0, 0, 0],
            press: vec![0, 0, 0, 0, 0, 1, 0, 0, 0],
            quiet: vec!["0000".into(); 9],
            deck: vec![0, 6, 1, 2, 3, 4, 5, 7, 8],
            deck_lock: vec![false; 9],
            fx: crate::fx::Fx::default(),
            gone: vec![false; 9],
            hidden: vec![false; 9],
            fine: vec![false; 9],
            surround_to: 5,
            order: vec![0, 6, 1, 2, 3, 4, 5, 7, 8],
        }
    }
}

/// What a new person has besides Main Out: System, Mic and Game. The rest
/// waits behind "Add a channel".
const BASICS: [usize; 4] = [0, 6, 1, 5];

/// A channel name as typed, with zero-width and text-direction characters
/// (and the stand-in for half an emoji) taken out; None if it has a line
/// break or other control character, or is empty or over 24 letters after
/// that.
pub fn clean_name(s: &str) -> Option<String> {
    if s.chars().any(char::is_control) {
        return None;
    }
    let s: String = s.chars().filter(|c| *c != '\u{FFFD}').collect();
    let s = crate::app_settings::drop_invisible(&s);
    let s = s.trim();
    (!s.is_empty() && s.chars().count() <= 24).then(|| s.to_string())
}

impl Mixer {
    /// The mixer of someone who has never had one: only the basic channels,
    /// in the same order on a Mix's knobs. (`default` keeps all nine: that's
    /// what anything missing in a saved one means.)
    pub fn new_person() -> Self {
        let order: Vec<u8> = vec![0, 6, 1, 5, 2, 3, 4, 7, 8];
        Self { gone: (0..9).map(|i| !BASICS.contains(&i)).collect(), deck: order.clone(), order, ..Self::default() }
    }

    /// From the JSON the pages send. Anything missing or odd keeps the
    /// default, so a bad file or message never breaks the mixer.
    pub fn from_json(v: &Value) -> Self {
        let mut m = Mixer::default();
        if let Some(a) = v.get("names").and_then(|v| v.as_array()) {
            for (i, n) in a.iter().take(9).enumerate() {
                if let Some(s) = n.as_str().and_then(clean_name) {
                    m.names[i] = s;
                }
            }
        }
        if let Some(a) = v.get("routes").and_then(|v| v.as_array()) {
            for (i, r) in a.iter().take(5).enumerate() {
                if let Some(s) = r.as_str().filter(|s| s.len() == 8 && s.chars().all(|c| c == '0' || c == '1')) {
                    m.routes[i] = s.to_string();
                }
            }
        }
        let num = |key: &str, into: &mut Vec<f32>| {
            if let Some(a) = v.get(key).and_then(|v| v.as_array()) {
                for (i, x) in a.iter().take(9).enumerate() {
                    if let Some(f) = x.as_f64().filter(|f| f.is_finite()) {
                        into[i] = f.clamp(0.0, 1.0) as f32;
                    }
                }
            }
        };
        num("you", &mut m.you);
        num("stream", &mut m.stream);
        let flag = |key: &str, into: &mut Vec<bool>| {
            if let Some(a) = v.get(key).and_then(|v| v.as_array()) {
                for (i, x) in a.iter().take(9).enumerate() {
                    if let Some(b) = x.as_bool() {
                        into[i] = b;
                    }
                }
            }
        };
        flag("youMuted", &mut m.you_muted);
        flag("streamMuted", &mut m.stream_muted);
        flag("linked", &mut m.linked);
        flag("gone", &mut m.gone);
        m.gone[..2].fill(false);
        flag("hidden", &mut m.hidden);
        flag("fine", &mut m.fine);
        BASICS.iter().for_each(|i| m.hidden[*i] = false);
        // A choice from a list: a whole number below the list's length
        // (`limit` gives it for Main Out, then for the other channels).
        let pick = |key: &str, limit: [u8; 2], into: &mut Vec<u8>| {
            if let Some(a) = v.get(key).and_then(|v| v.as_array()) {
                for (i, x) in a.iter().take(9).enumerate() {
                    if let Some(n) = x.as_u64().filter(|n| *n < u64::from(limit[usize::from(i > 0)])) {
                        into[i] = n as u8;
                    }
                }
            }
        };
        pick("colors", [COLORS, COLORS], &mut m.colors);
        pick("knob", KNOB_CHOICES, &mut m.knob);
        pick("press", PRESS_CHOICES, &mut m.press);
        if v.get("quiet").is_none() {
            // Saved before the finer mutes: Main Out's lists held other
            // choices then, so it starts from the default.
            let d = Mixer::default();
            (m.knob[0], m.press[0]) = (d.knob[0], d.press[0]);
        }
        if let Some(a) = v.get("quiet").and_then(|v| v.as_array()) {
            for (i, q) in a.iter().take(9).enumerate() {
                if let Some(s) = q.as_str().filter(|s| s.len() == 4 && s.chars().all(|c| c == '0' || c == '1')) {
                    m.quiet[i] = s.to_string();
                }
            }
        }
        if let Some(a) = v.get("deck").and_then(|v| v.as_array()) {
            // An empty list is a choice too (nothing on the knobs).
            m.deck.clear();
            for n in a.iter().filter_map(|x| x.as_u64()).filter(|n| *n < 9) {
                if !m.deck.contains(&(n as u8)) {
                    m.deck.push(n as u8);
                }
            }
        }
        if let Some(a) = v.get("deckLock").and_then(|v| v.as_array()) {
            for (i, x) in a.iter().take(9).enumerate() {
                m.deck_lock[i] = x.as_bool().unwrap_or(false);
            }
        }
        m.fx = crate::fx::Fx::from_json(v.get("fx").unwrap_or(&Value::Null));
        m.fx.surround = v.get("surround").and_then(Value::as_bool).unwrap_or(false);
        if let Some(c) = v.get("surroundTo").and_then(Value::as_u64).filter(|c| (2..9).contains(c)) {
            m.surround_to = c as usize;
        }
        if let Some(a) = v.get("order").and_then(Value::as_array) {
            // Every channel once, whatever the file says, and Main Out first.
            let mut order = vec![0u8];
            for n in a.iter().filter_map(Value::as_u64).filter(|n| *n < 9).map(|n| n as u8).chain(m.order.iter().copied()) {
                if !order.contains(&n) {
                    order.push(n);
                }
            }
            m.order = order;
        }
        m
    }

    pub fn to_json(&self) -> Value {
        json!({ "names": self.names, "routes": self.routes, "you": self.you, "stream": self.stream,
                "youMuted": self.you_muted, "streamMuted": self.stream_muted,
                "colors": self.colors, "linked": self.linked, "knob": self.knob, "press": self.press,
                "quiet": self.quiet, "deck": self.deck, "deckLock": self.deck_lock, "fx": self.fx.to_json(), "gone": self.gone, "hidden": self.hidden, "fine": self.fine,
                "surround": self.fx.surround, "surroundTo": self.surround_to, "order": self.order })
    }

    /// Whether the stream hears this channel (Main Out counts as 0).
    #[cfg(test)]
    pub fn on_stream(&self, ch: usize) -> bool {
        self.routed(1, ch) && !self.route_level(ch, 1).1
    }

    /// The mixes other people hear the mic in now (places in `MIXES`).
    pub fn mic_heard_in(&self) -> Vec<usize> {
        (1..MIXES.len()).filter(|m| self.routed(*m, 1) && !self.route_level(1, *m).1).collect()
    }
    /// Silence the mic for everyone else, for as long as a bleep covers it.
    pub fn hush_mic(&mut self) {
        let you = self.quiet[1].chars().next().unwrap_or('0');
        self.quiet[1] = format!("{you}111");
    }

    /// What the sound should follow: a channel taken away has no extras.
    pub fn in_use(&self) -> Mixer {
        let mut m = self.clone();
        for (i, _) in self.gone.iter().enumerate().filter(|(_, g)| **g) {
            m.fx.ch[i] = crate::fx::ChannelFx::default();
        }
        m
    }

    /// The channel the surround output plays into (the device file's
    /// numbering): the one picked, or another when that was taken away.
    pub fn surround_channel(&self) -> Option<usize> {
        Some(self.surround_to - 1).filter(|c| self.has_channel(*c)).or_else(|| self.stand_in())
    }

    /// Whether the person has this channel (the device file's numbering).
    pub fn has_channel(&self, c: usize) -> bool {
        (1..CHANNELS.len()).contains(&c) && !self.gone[c + 1]
    }

    /// Where sound from a channel that was taken away plays: System, else
    /// the first one that shows, else the first there is (the device file's
    /// numbering).
    pub fn stand_in(&self) -> Option<usize> {
        [5].into_iter().chain((1..CHANNELS.len()).filter(|c| !self.hidden[c + 1])).chain(1..CHANNELS.len()).find(|c| self.has_channel(*c))
    }

    pub fn routed(&self, mix: usize, ch: usize) -> bool {
        ch >= 1 && self.routes.get(mix).and_then(|r| r.as_bytes().get(ch - 1)).is_some_and(|b| *b == b'1')
    }

    /// The config file's layout (src/pw_config.rs).
    pub fn layout(&self, mic: Option<String>, listen_on: Option<String>) -> pw_config::Layout {
        let mut l = pw_config::Layout::from_routes(&self.names[1..], &self.routes, mic, listen_on);
        l.gone = self.gone[1..].to_vec();
        l.surround = self.surround_channel().filter(|_| self.fx.surround);
        l
    }

    /// A route's fader: Your mix follows the channel's "you" fader, the other
    /// mixes its "stream" fader. Muted, or with Main Out muted, means silent.
    fn route_level(&self, ch: usize, mix: usize) -> (f32, bool) {
        let (level, muted) = if mix == 0 { (self.you[ch], self.you_muted[ch]) } else { (self.stream[ch], self.stream_muted[ch]) };
        // The extra mutes: everywhere, then the one for this mix (Stream,
        // voice chat, or either recording).
        let only = match mix {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 3,
        };
        // Main Out muted everywhere silences voice chat and the recordings
        // too. That's done on the channels going into them, not on those
        // mics themselves: a mic muted in the desktop's own sound settings
        // must stay muted. (Your mix and the Stream mix are muted in `plan`.)
        // Your mix and the Stream mix too: a Studio's second port and
        // Lantern Link take their sound before that mute.
        // Unmuted again for just one of the two, Main Out keeps voice chat or
        // the recordings muted by themselves.
        let main = self.routed(mix, ch) && (self.is_quiet(0, 0) || (mix >= 2 && self.is_quiet(0, only)));
        (level, muted || main || self.gone[ch] || self.is_quiet(ch, 0) || (only > 0 && self.is_quiet(ch, only)))
    }

    /// Whether an app is louder in the channel `to` than in `from` (the
    /// device file's numbering): in the person's own ears, and in a mix
    /// others hear.
    pub fn louder_in(&self, from: usize, to: usize) -> (bool, bool) {
        let heard = |mix: usize, c: usize| match self.route_level(c + 1, mix) {
            (level, false) if self.routed(mix, c + 1) => level,
            _ => 0.0,
        };
        let up = |mix: usize| heard(mix, to) > heard(mix, from) + RISE;
        (up(0), (1..MIXES.len()).any(up))
    }

    fn is_quiet(&self, ch: usize, which: usize) -> bool {
        self.quiet[ch].as_bytes().get(which) == Some(&b'1')
    }
}

/// Saved alongside settings.json as sound.json.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SoundSaved {
    pub mixer: Mixer,
    /// The listening device the user picked (a node name), if any.
    pub listen_on: Option<String>,
    /// A second one to swap to (by holding a knob on a Mix, say).
    pub listen_second: Option<String>,
    /// How loud Your mix was on a device when it last stopped playing there.
    pub listen_levels: BTreeMap<String, f32>,
    /// The device Main Out's level now belongs to.
    pub listen_level_of: Option<String>,
    /// Which channel each app plays into, by app name.
    pub apps: BTreeMap<String, usize>,
    /// Put the Beacn mic's level back when another app changes it.
    pub mic_level_lock: bool,
    /// The level each mic is put back to, by `mic_code`: what it was when
    /// that was turned on, or when the mic was first seen after that.
    pub mic_levels: BTreeMap<String, f32>,
    /// Sort apps not moved yet into channels by what they are. On from the
    /// start for new people; an older setup keeps what it had.
    pub sort_apps: bool,
    /// Apps the person took out of the channels: never sorted again.
    pub apps_left: Vec<String>,
    /// Mixers kept under names (src/setups.rs).
    pub setups: crate::setups::Setups,
    /// The ways through the extras' helper that were used once and so stay in
    /// place (names as in src/fx.rs), whichever setup is in use.
    pub fx_kept: Vec<String>,
    /// How everything sounds where the person listens ("More bass").
    pub hear: crate::fx::Hear,
    /// A short fade when a channel is muted or unmuted.
    pub fade: bool,
    /// Faders glide from one mixer setup to the next (`crossfade`).
    pub crossfade: bool,
    /// "Make Lantern channels my default outputs".
    pub default_outputs: bool,
    /// That was on when the System channel was taken away: it's on again
    /// when the channel is back.
    pub outputs_wait: bool,
    /// The same for the default mic: the Voice chat mix.
    pub default_mic: bool,
    pub previous_mic: Option<String>,
    /// The default output before that was turned on, to put it back.
    pub previous_default: Option<String>,
    /// The output the computer played on when Lantern Audio's channels were
    /// switched on: where Your mix plays until another is picked.
    pub usual_output: Option<String>,
    /// Keep putting those two back when something else changes them
    /// (`KeepDefaults`). Off by default.
    pub keep_defaults: bool,
    /// Keep listening to the Beacn mic, so it doesn't turn its lights off.
    pub mic_lights: bool,
    /// "Mute the mic" for a real Mic or Studio. The device has no mute of
    /// its own, so the Beacn mic is muted in PipeWire.
    pub mic_muted: bool,
    /// Which Beacn mic goes into the mixer when there's more than one (a
    /// node name).
    pub mic_from: Option<String>,
    /// Mics that were muted here when the person let go of
    /// them or they were unplugged ([`mic_code`]): unmuted along with the one
    /// in use, so none stays silent for every other app.
    pub muted_left: Vec<String>,
    /// The voice work of a picked mic that isn't Beacn's, as the profiles
    /// have it (src/hub.rs). Never saved here.
    pub voice: Option<crate::voice::VoiceSet>,
    /// The Studio's second port: which mix goes out of it (a place in
    /// `MIXES`) and which channel its sound plays into (the device file's
    /// numbering, 1 = Chat to 7 = Extra 2). Experimental.
    pub port_out_mix: Option<usize>,
    pub port_in_channel: Option<usize>,
    /// Other inputs (a capture card, a second mic) played into channels: the
    /// input's node name and the channel (same numbering), `INPUTS` at most.
    pub inputs: Vec<(String, usize)>,
    /// The sample rate the person picked (Settings > Sound devices).
    pub rate: RateChoice,
}

impl SoundSaved {
    /// The picked mic isn't looked after from here on (another is picked, or
    /// it's unplugged): if it's muted here, that's remembered.
    pub fn leave_muted(&mut self) {
        if let Some(p) = self.mic_from.as_deref().filter(|_| self.mic_muted) {
            let code = other_code(p);
            if !self.muted_left.contains(&code) && self.muted_left.len() < MAX_LEFT {
                self.muted_left.push(code);
            }
        }
    }

    /// The picked mic is looked after again.
    pub fn take_back(&mut self) {
        if let Some(code) = self.mic_from.as_deref().map(other_code) {
            self.muted_left.retain(|c| *c != code);
        }
    }

    /// What keeps the mics that were left muted that way while the mute is on
    /// (one may be open again after it was unplugged), and unmutes them once
    /// it's off. One that isn't plugged in has its turn when it is.
    pub fn tend_left(&mut self, g: &Graph) -> Vec<Change> {
        let mut free = Vec::new();
        if self.mic_muted {
            free.extend(self.left_there(g).filter(|n| n.muted == Some(false)).map(|n| Change::SourceMute { id: n.id, on: true }));
        } else {
            for n in g.nodes.iter().filter(|n| could_be_my_mic(n)) {
                let before = self.muted_left.len();
                self.muted_left.retain(|c| *c != other_code(&n.name));
                if self.muted_left.len() != before && n.muted == Some(true) {
                    free.push(Change::SourceMute { id: n.id, on: false });
                }
            }
        }
        free
    }

    /// The mics that were left muted and are plugged in.
    pub fn left_there<'a>(&'a self, g: &'a Graph) -> impl Iterator<Item = &'a Node> {
        g.nodes.iter().filter(|n| could_be_my_mic(n) && self.muted_left.contains(&other_code(&n.name)))
    }

    /// The second port's routes, with the Studio's own nodes from the
    /// running graph (Link 1 each way).
    pub fn port_routes(&self, g: &Graph) -> pw_config::PortRoutes {
        pw_config::PortRoutes {
            out_mix: self.port_out_mix,
            out_to: g.studio_link(true, 1).map(|n| n.name.clone()),
            in_from: g.studio_link(false, 1).map(|n| n.name.clone()),
            in_channel: self.port_in_channel.filter(|c| self.has_channel(*c)),
            inputs: std::array::from_fn(|i| {
                self.inputs.get(i).filter(|(n, c)| self.has_channel(*c) && inputs(g).iter().any(|x| x.name == *n)).cloned()
            }),
        }
    }

    /// What the sound should follow: the mixer, with the sound picked for
    /// listening.
    pub fn in_use(&self) -> Mixer {
        let mut m = self.mixer.in_use();
        m.fx.hear = self.hear.clone();
        m.fx.voice = self.voice.clone().filter(|_| self.mic_from.as_ref().is_some_and(|m| !is_beacn_mic(m)));
        m
    }

    /// Remember the ways the extras in use need. True when that's news.
    pub fn keep_ways(&mut self) -> bool {
        let new: Vec<String> = self.in_use().fx.lanes().into_keys().filter(|id| id != crate::fx::MIC && !self.fx_kept.contains(id)).collect();
        self.fx_kept.extend_from_slice(&new);
        !new.is_empty()
    }
    /// The ways to keep in place now: none for a channel that's gone.
    pub fn ways(&self) -> Vec<String> {
        self.fx_kept.iter().filter(|id| CHANNELS.iter().position(|c| c == id).is_none_or(|c| self.has_channel(c))).cloned().collect()
    }

    pub fn stand_in(&self) -> Option<usize> {
        self.mixer.stand_in()
    }

    pub fn has_channel(&self, c: usize) -> bool {
        self.mixer.has_channel(c)
    }

    /// What "Keep putting them back" keeps, as node names: the output to
    /// put back (the System channel), another output left alone when the
    /// person picks it (the surround output, while it's on), and the mic to
    /// put back (the Voice chat mix's; never the Link mic).
    pub fn keep_wants(&self) -> (Option<String>, Option<String>, Option<String>) {
        const SYSTEM: usize = 5;
        const VOICE_CHAT: usize = 2;
        let output = (self.default_outputs && self.has_channel(SYSTEM)).then(|| pw_config::channel_node(SYSTEM));
        let surround = output.as_ref().and(self.mixer.layout(None, None).surround).map(|_| pw_config::surround_node());
        let mic = self.default_mic.then(|| pw_config::mix_mic_node(VOICE_CHAT));
        (output, surround, mic)
    }
}

/// Inputs that can be played into a channel: real ones, but never the mic
/// the Mic channel has (it would be heard twice, and past its mutes), nor
/// the Studio's second port, which has its own setting.
pub fn inputs(g: &Graph) -> Vec<&Node> {
    let mic = g.my_mic().map(|n| n.id);
    g.nodes
        .iter()
        .filter(|n| n.class == "Audio/Source" && !n.name.starts_with(PREFIX) && Some(n.id) != mic && !is_link_node(n) && pw_config::usable_node_name(&n.name))
        .collect()
}

/// The most Main Out starts at on a listening device not heard on before:
/// the speakers' level could be far too loud in new headphones.
pub const NEW_DEVICE_LEVEL: f32 = 0.5;

/// How many listening devices' levels are remembered.
const LEVELS_KEPT: usize = 32;

impl SoundSaved {
    /// Your mix now plays on this device, whether it was picked, swapped to,
    /// or is standing in for one that was unplugged. Keeps the old device's
    /// level and puts back this one's, so nobody gets the speakers' level in
    /// their headphones. Gives the new level when it changed.
    pub fn follow_listening(&mut self, now: &str) -> Option<f32> {
        if self.listen_level_of.as_deref() == Some(now) {
            return None;
        }
        let before = self.listen_level_of.replace(now.to_string());
        if let Some(b) = &before {
            self.listen_levels.insert(b.clone(), self.mixer.you[0]);
        }
        // A few dozen are remembered, always the ones in use. Past that the
        // loudest goes first: it's quiet ones that mustn't come back louder.
        let keep = [before.as_deref(), Some(now), self.listen_on.as_deref(), self.listen_second.as_deref(), self.usual()].map(|k| k.map(String::from));
        while self.listen_levels.len() > LEVELS_KEPT {
            let spare = self.listen_levels.iter().filter(|(k, _)| !keep.iter().flatten().any(|u| u == *k));
            let Some(k) = spare.max_by(|a, b| a.1.total_cmp(b.1)).map(|(k, _)| k.clone()) else { break };
            self.listen_levels.remove(&k);
        }
        // The first device ever keeps the mixer's own level.
        let new = if before.is_some() { self.mixer.you[0].min(NEW_DEVICE_LEVEL) } else { self.mixer.you[0] };
        let level = Some(self.listen_levels.get(now).copied().unwrap_or(new)).filter(|l| *l != self.mixer.you[0])?;
        self.mixer.you[0] = level;
        Some(level)
    }

    /// The output the computer played on before Lantern Audio.
    pub fn usual(&self) -> Option<&str> {
        self.usual_output.as_deref().or(self.previous_default.as_deref())
    }

    /// Where Your mix plays now (see `listening_device`).
    pub fn listening_device(&self, g: &Graph) -> Option<String> {
        listening_device_or(g, self.listen_on.as_deref(), self.usual())
    }

    /// The channels are being switched on: keep playing on what the computer
    /// plays on now and, with levels nobody has touched yet, as loud as it
    /// is now. True when the levels changed.
    pub fn start_as_it_was(&mut self, g: &Graph) -> bool {
        let outs = g.outputs();
        let now = [&g.default_now, &g.configured_default].into_iter().flatten().find(|d| outs.iter().any(|n| n.name == **d));
        if let Some(d) = now {
            self.usual_output = Some(d.clone());
        }
        let fresh = Mixer::default().you;
        if self.mixer.you != fresh {
            return false;
        }
        for (i, l) in self.mixer.you.iter_mut().enumerate() {
            // (The Mic channel's own level only matters once it's unmuted.)
            if i != 1 {
                *l = 1.0;
            }
        }
        // The same for what goes out: a stream, a friend or another PC would
        // hear next to nothing, and Simple doesn't show that side.
        if self.mixer.stream == Mixer::default().stream {
            self.mixer.stream.fill(1.0);
        }
        true
    }

    pub fn listen(&self) -> Listen {
        Listen { usual: self.usual().map(String::from), on: self.listen_on.clone(), level_of: self.listen_level_of.clone(), levels: self.listen_levels.clone() }
    }
}

/// Where Your mix should play, and the levels for each device.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listen {
    pub on: Option<String>,
    /// Where it plays with nothing picked, while that's there.
    pub usual: Option<String>,
    pub level_of: Option<String>,
    pub levels: BTreeMap<String, f32>,
}

impl Listen {
    /// The level for a device: the mixer's, unless that belongs to another
    /// device and this one has its own (a device came or went a moment ago,
    /// and `follow_listening` hasn't run yet).
    pub fn level(&self, device: Option<&str>, mixer: f32) -> f32 {
        match device {
            Some(d) if self.level_of.is_some() && self.level_of.as_deref() != Some(d) => self.levels.get(d).copied().unwrap_or(mixer.min(NEW_DEVICE_LEVEL)),
            _ => mixer,
        }
    }
}

/// Whether turning "make Lantern's my default" off should put the default
/// from before back: not when the person picked another one since. `now` may
/// be a moment old, and then it's still the one from before.
pub fn put_default_back(now: Option<&str>, before: Option<&str>) -> bool {
    now.is_none_or(|n| n.starts_with(PREFIX) || Some(n) == before)
}

/// "Keep putting them back": while it's on, the default output and mic that
/// Lantern Audio was asked to be (the System channel, the Voice chat mic)
/// are put back whenever something else changes them, a moment after it's
/// seen. Only those that are on are kept. If something keeps changing one
/// straight back, it isn't fought: after `KEEP_TRIES` in `KEEP_WINDOW` that
/// one is let be until the person turns the choice off and on again.
/// The Link mic is never picked here (it isn't either of these).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct KeepDefaults {
    /// When each was put back lately: the output, then the mic.
    put: [Vec<Instant>; 2],
    /// Let be after too many tries.
    pub stopped: [bool; 2],
}

pub const KEEP_TRIES: usize = 5;
pub const KEEP_WINDOW: Duration = Duration::from_secs(60);
/// After putting one back, PipeWire gets this long to show it before it's
/// tried again (what was read may be a moment old).
pub const KEEP_WAIT: Duration = Duration::from_secs(3);

impl KeepDefaults {
    /// What to put back now, for the output (`output`: the System channel's
    /// node name, when that choice is on) and the mic (`mic`: the Voice chat
    /// mic's). The second answer is true when one was just let be.
    #[cfg(test)]
    pub fn plan(&mut self, g: &Graph, output: Option<&str>, mic: Option<&str>, now: Instant) -> (Vec<Change>, bool) {
        self.plan_allowing(g, output, None, mic, now)
    }

    /// The same, with another output that's left alone when the person
    /// picks it (`also_output`: the surround output, while it's on). It's
    /// one of Lantern Audio's own, so picking it isn't something else
    /// changing the default.
    pub fn plan_allowing(&mut self, g: &Graph, output: Option<&str>, also_output: Option<&str>, mic: Option<&str>, now: Instant) -> (Vec<Change>, bool) {
        let mut out = Vec::new();
        let mut gave_up = false;
        let also_fine = |now_is: Option<&str>| {
            also_output.is_some_and(|a| now_is == Some(a) && g.by_name(a).is_some_and(|n| n.class == "Audio/Sink"))
        };
        let wants = [(output, g.configured_default.as_deref(), "Audio/Sink"), (mic, g.configured_mic.as_deref(), "Audio/Source")];
        for (i, (want, now_is, class)) in wants.into_iter().enumerate() {
            let Some(want) = want else { continue };
            // Not there yet (sound devices still starting): nothing to point at.
            if self.stopped[i] || now_is == Some(want) || g.by_name(want).is_none_or(|n| n.class != class) {
                continue;
            }
            if i == 0 && also_fine(now_is) {
                continue;
            }
            let put = &mut self.put[i];
            put.retain(|t| now.saturating_duration_since(*t) < KEEP_WINDOW);
            if put.last().is_some_and(|t| now.saturating_duration_since(*t) < KEEP_WAIT) {
                continue;
            }
            if put.len() >= KEEP_TRIES {
                self.stopped[i] = true;
                gave_up = true;
                continue;
            }
            put.push(now);
            out.push(if i == 0 { Change::Default(Some(want.to_string())) } else { Change::DefaultMic(Some(want.to_string())) });
        }
        (out, gave_up)
    }
}

/// Most apps remembered as taken out of the channels.
pub const MAX_LEFT: usize = 200;

pub fn sound_path() -> Option<PathBuf> {
    crate::app_settings::settings_path().and_then(|p| p.parent().map(|d| d.join("sound.json")))
}

/// The settings to start with: as saved, or a new person's when there's no
/// trace of an earlier Lantern (no settings and no sound devices of ours).
pub fn load_or_new(path: &Path, devices: Option<&Path>) -> SoundSaved {
    let mut s = load(path);
    if !path.exists() && !devices.is_some_and(Path::exists) {
        s.mixer = Mixer::new_person();
        s.sort_apps = true;
    }
    s
}

pub fn load(path: &Path) -> SoundSaved {
    // (One that can't be read is kept beside the new one: the mixer in it
    // took time to set up.)
    let v = crate::profiles::read_kept(path).unwrap_or(Value::Null);
    let name = |key: &str| v.get(key).and_then(|v| v.as_str()).filter(|s| pw_config::usable_node_name(s)).map(String::from);
    let mut apps = BTreeMap::new();
    if let Some(o) = v.get("apps").and_then(|v| v.as_object()) {
        for (k, c) in o.iter().take(5000) {
            if let Some(c) = c.as_u64().map(|c| c as usize).filter(|c| (1..CHANNELS.len()).contains(c))
                && !k.is_empty()
                && k.chars().count() <= 100
            {
                apps.insert(k.clone(), c);
            }
        }
    }
    let saved = SoundSaved {
        mixer: Mixer::from_json(v.get("mixer").unwrap_or(&Value::Null)),
        listen_on: name("listen_on"),
        listen_second: name("listen_second"),
        listen_level_of: name("listen_level_of"),
        listen_levels: v
            .get("listen_levels")
            .and_then(|v| v.as_object())
            .into_iter()
            .flatten()
            .take(LEVELS_KEPT)
            .filter(|(k, _)| pw_config::usable_node_name(k))
            .filter_map(|(k, l)| Some((k.clone(), l.as_f64().filter(|l| (0.0..=1.0).contains(l))? as f32)))
            .collect(),
        apps,
        default_outputs: v.get("default_outputs").and_then(|v| v.as_bool()).unwrap_or(false),
        outputs_wait: v.get("outputs_wait").and_then(|v| v.as_bool()).unwrap_or(false),
        previous_default: name("previous_default"),
        // (An older Lantern didn't write it down: it's where Your mix played
        // last, so an update moves nobody's sound.)
        usual_output: name("usual_output").or_else(|| name("listen_level_of").filter(|_| name("listen_on").is_none())),
        default_mic: v.get("default_mic").and_then(|v| v.as_bool()).unwrap_or(false),
        previous_mic: name("previous_mic"),
        keep_defaults: v.get("keep_defaults").and_then(|v| v.as_bool()).unwrap_or(false),
        mic_lights: v.get("mic_lights").and_then(|v| v.as_bool()).unwrap_or(false),
        mic_muted: v.get("mic_muted").and_then(|v| v.as_bool()).unwrap_or(false),
        mic_from: name("mic_from"),
        muted_left: v.get("muted_left").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|c| c.as_str()).filter(|c| c.len() == 16).map(String::from).take(MAX_LEFT).collect(),
        voice: None,
        mic_levels: v
            .get("mic_levels")
            .and_then(|v| v.as_object())
            .into_iter()
            .flatten()
            .filter_map(|(k, l)| Some((k.clone(), l.as_f64()? as f32)))
            .filter(|(k, l)| k.len() == 16 && *l > SILENT && *l < 10.0)
            .take(MAX_MIC_LEVELS)
            .collect(),
        mic_level_lock: v.get("mic_level_lock").and_then(|v| v.as_bool()).unwrap_or(false),
        sort_apps: v.get("sort_apps").and_then(|v| v.as_bool()).unwrap_or(false),
        apps_left: v.get("apps_left").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|a| a.as_str()).map(String::from).take(MAX_LEFT).collect(),
        fx_kept: v.get("fx_kept").and_then(|v| v.as_array()).map(|a| crate::fx::all_ids().filter(|id| a.iter().any(|x| x == id)).map(String::from).collect()).unwrap_or_default(),
        hear: crate::fx::Hear::from_json(v.get("hear").unwrap_or(&Value::Null)),
        setups: crate::setups::Setups::from_json(v.get("setups").unwrap_or(&Value::Null)),
        fade: v.get("fade").and_then(|v| v.as_bool()).unwrap_or(false),
        crossfade: v.get("crossfade").and_then(|v| v.as_bool()).unwrap_or(false),
        port_out_mix: v.get("port_out_mix").and_then(|v| v.as_u64()).map(|m| m as usize).filter(|m| *m < MIXES.len()),
        inputs: read_inputs(v.get("inputs").unwrap_or(&Value::Null)),
        rate: v.get("rate").and_then(|v| v.as_str()).and_then(RateChoice::from_code).unwrap_or_default(),
        port_in_channel: v.get("port_in_channel").and_then(|v| v.as_u64()).map(|c| c as usize).filter(|c| (1..CHANNELS.len()).contains(c)),
    };
    // From before the row had an order (up to 0.9): everybody began with all
    // nine then.
    let mut saved = if v.get("mixer").is_some_and(|m| m.is_object() && m.get("order").is_none()) { only_basics(saved) } else { saved };
    // Once: a Mix's knobs nobody ever sorted go in the row's order, or its
    // screen would show another one than the window.
    if v.get("knobs_follow").is_none() {
        // (Those that show first: only four fit on a Mix.)
        let m = &saved.mixer;
        let mut row = m.order.clone();
        row.sort_by_key(|c| m.gone[usize::from(*c)] || m.hidden[usize::from(*c)]);
        if !saved.mixer.deck_lock.contains(&true) && saved.mixer.deck.iter().copied().eq(0..9) {
            saved.mixer.deck.clone_from(&row);
        }
        saved.setups.knobs_follow(&row);
    }
    saved
}

/// Leaves the basic channels in the row. The others are only hidden and keep
/// working just as they did, so nothing sounds different after the update:
/// something may play in one that Lantern never heard of (an app told in the
/// desktop's settings to play there).
fn only_basics(mut s: SoundSaved) -> SoundSaved {
    for i in 0..9 {
        s.mixer.hidden[i] = !BASICS.contains(&i) && !s.mixer.gone[i];
    }
    s
}

fn read_inputs(v: &Value) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for x in v.as_array().into_iter().flatten() {
        if let (Some(n), Some(c)) = (x[0].as_str(), x[1].as_u64().map(|c| c as usize))
            && pw_config::usable_node_name(n)
            && (1..CHANNELS.len()).contains(&c)
            && out.len() < pw_config::INPUTS
            && !out.iter().any(|(o, k)| o == n || *k == c)
        {
            out.push((n.to_string(), c));
        }
    }
    out
}

pub fn store(path: &Path, s: &SoundSaved) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let v = json!({ "mixer": s.mixer.to_json(), "knobs_follow": true, "listen_on": s.listen_on, "apps": s.apps,
                    "listen_second": s.listen_second, "listen_levels": s.listen_levels, "listen_level_of": s.listen_level_of,
                    "default_outputs": s.default_outputs, "outputs_wait": s.outputs_wait, "previous_default": s.previous_default,
                    "usual_output": s.usual_output,
                    "default_mic": s.default_mic, "previous_mic": s.previous_mic, "keep_defaults": s.keep_defaults, "mic_lights": s.mic_lights,
                    "mic_muted": s.mic_muted, "port_out_mix": s.port_out_mix, "port_in_channel": s.port_in_channel, "inputs": s.inputs,
                    "rate": s.rate.code(), "mic_from": s.mic_from, "muted_left": s.muted_left,
                    "mic_level_lock": s.mic_level_lock, "mic_levels": s.mic_levels, "sort_apps": s.sort_apps, "apps_left": s.apps_left,
                    "setups": s.setups.to_json(), "fx_kept": s.fx_kept, "hear": s.hear.to_json(), "fade": s.fade, "crossfade": s.crossfade });
    // Device names in it hold serial numbers, so only this user can read it.
    crate::profiles::write_new(path, serde_json::to_string_pretty(&v)?.as_bytes(), Some(0o600))
}

/// Where Your mix plays: the device the user picked, or with nothing picked
/// (or that one unplugged) the best guess (`best_output`).
#[cfg(test)]
pub fn listening_device(g: &Graph, picked: Option<&str>) -> Option<String> {
    listening_device_or(g, picked, None)
}

/// The same, with the output that was the computer's own before Lantern
/// Audio's channels came: with nothing picked, sound stays where it was.
pub fn listening_device_or(g: &Graph, picked: Option<&str>, usual: Option<&str>) -> Option<String> {
    let outs = g.outputs();
    let there = |name: &str| outs.iter().find(|n| n.name == name).map(|n| n.name.clone());
    // While the one picked is unplugged, Your mix plays on another, as the
    // computer's sound does without Lantern Audio: whatever happens, the
    // person hears something. The Mixer says so, that device keeps a level
    // of its own (low the first time), and the picked one gets it back.
    picked.and_then(there).or_else(|| usual.and_then(there)).or_else(|| best_output(g).map(|n| n.name.clone()))
}

/// The output most likely to be heard, for when nobody picked one and the
/// usual one isn't there: a Beacn mixer's headphones, the output the
/// computer itself plays on now, another sound card or headset, a Beacn
/// Mic's own socket (often with nothing in it), and a screen last (its
/// socket is there even without speakers). Main Out is at most
/// `NEW_DEVICE_LEVEL` there the first time.
fn best_output(g: &Graph) -> Option<&Node> {
    g.outputs().into_iter().min_by_key(|n| {
        let name = n.name.to_lowercase();
        let screen = name.contains("hdmi") || name.contains("displayport") || name.contains("iec958");
        match () {
            _ if is_beacn(n) && n.name.starts_with("alsa_output.") && !name.contains("beacn_mic") => 0,
            _ if g.default_now.as_ref() == Some(&n.name) => 1,
            _ if screen => 4,
            _ if is_beacn(n) => 3,
            _ => 2,
        }
    })
}

fn close(a: Option<f32>, b: f32) -> bool {
    a.is_some_and(|a| (a - b).abs() < 0.01)
}

/// The changes that bring the running graph in line with the mixer. Only
/// what differs is changed, so calling this often costs nothing.
pub fn plan(g: &Graph, m: &Mixer, mic: Option<&str>, listen: Option<&str>) -> Vec<Change> {
    let mut out = Vec::new();
    let off = pw_config::off_node();
    for (mix, mix_name) in MIXES.iter().enumerate() {
        for (ch, ch_name) in CHANNELS.iter().enumerate() {
            let base = format!("{PREFIX}route.{ch_name}.{mix_name}");
            // A route's sound goes into its mix when ticked, else nowhere.
            if let Some(n) = g.by_name(&format!("{base}.out")) {
                let to = if !m.routed(mix, ch + 1) {
                    off.clone()
                } else if mix == 1 && g.through.iter().any(|t| t == crate::fx::STREAM) {
                    crate::fx::sink(crate::fx::STREAM)
                } else {
                    pw_config::mix_node(mix)
                };
                if n.sends_to != [to.clone()] {
                    out.push(Change::Target { id: n.id, to });
                }
                let (level, muted) = m.route_level(ch + 1, mix);
                if !close(n.level, level) {
                    out.push(Change::Level { id: n.id, level });
                }
                if n.muted != Some(muted) {
                    out.push(Change::Mute { id: n.id, on: muted });
                }
            }
            // A channel's routes listen to it after its extras, or straight.
            if ch > 0
                && let Some(n) = g.by_name(&format!("{base}.in"))
            {
                let after = crate::fx::sink(ch_name);
                let now = g.by_name(&after).is_some_and(|s| s.sends_to.contains(&n.name));
                let want = g.through.iter().any(|t| t == ch_name);
                if now != want {
                    out.push(Change::Target { id: n.id, to: if want { after } else { pw_config::channel_node(ch) } });
                }
            }
            // The mic routes listen to the mixer's mic, or to nothing.
            if ch == 0
                && let Some(n) = g.by_name(&format!("{base}.in"))
            {
                // (Any other mic is heard after its voice work, or straight.)
                let from = match mic {
                    Some(_) if g.through.iter().any(|t| t == crate::fx::MIC) => crate::fx::sink(crate::fx::MIC),
                    Some(m) => m.to_string(),
                    None => pw_config::no_mic_node(),
                };
                if !g.nodes.iter().any(|s| s.name == from && s.sends_to.contains(&n.name)) {
                    out.push(Change::Target { id: n.id, to: from });
                }
            }
        }
    }
    // The surround output into its channel, for two ears or only mixed down.
    if let Some(n) = g.by_name(&format!("{}.out", pw_config::surround_route())) {
        // (A channel that was only just added isn't there until the sound is
        // restarted: another one until then, System if it can be.)
        let there = |c: &usize| m.has_channel(*c) && g.by_name(&pw_config::channel_node(*c)).is_some();
        let to = m.surround_channel().into_iter().chain([5]).chain(1..CHANNELS.len()).find(there).map_or(off.clone(), pw_config::channel_node);
        if n.sends_to != [to.clone()] {
            out.push(Change::Target { id: n.id, to });
        }
    }
    if let Some(n) = g.by_name(&format!("{}.in", pw_config::surround_route())) {
        let after = crate::fx::sink(crate::fx::SURROUND);
        let from = if g.through.iter().any(|t| t == crate::fx::SURROUND) { after } else { pw_config::surround_node() };
        if !g.by_name(&from).is_some_and(|s| s.sends_to.contains(&n.name)) {
            out.push(Change::Target { id: n.id, to: from });
        }
    }
    // Your mix to where the person listens, after the sound picked for that,
    // or straight.
    if let Some(n) = g.by_name(&crate::fx::listen_in()) {
        let after = crate::fx::sink(crate::fx::HEAR);
        let now = g.by_name(&after).is_some_and(|s| s.sends_to.contains(&n.name));
        let want = g.through.iter().any(|t| t == crate::fx::HEAR);
        if now != want {
            out.push(Change::Target { id: n.id, to: if want { after } else { pw_config::mix_node(0) } });
        }
    }
    // Main Out: "you" is how loud Your mix plays, "stream" how loud the
    // Stream mix mic is.
    if let Some(n) = g.by_name(&format!("{PREFIX}listen.out")) {
        // Never into one of our own nodes: that would feed Your mix back
        // into itself.
        let dev = listen.filter(|d| pw_config::usable_node_name(d)).map(String::from).unwrap_or_else(pw_config::off_node);
        let to = (n.sends_to != [dev.clone()]).then_some(Change::Target { id: n.id, to: dev });
        let level = (!close(n.level, m.you[0])).then_some(Change::Level { id: n.id, level: m.you[0] });
        // Quieter comes before moving to another device, so headphones never
        // get a moment of the speakers' louder level.
        let quieter = n.level.is_none_or(|l| m.you[0] < l);
        let (first, then) = if quieter { (level, to) } else { (to, level) };
        out.extend(first);
        out.extend(then);
        let muted = m.you_muted[0] || m.is_quiet(0, 0);
        if n.muted != Some(muted) {
            out.push(Change::Mute { id: n.id, on: muted });
        }
    }
    if let Some(n) = g.by_name(&pw_config::mix_mic_node(1)) {
        if !close(n.level, m.stream[0]) {
            out.push(Change::Level { id: n.id, level: m.stream[0] });
        }
        let muted = m.stream_muted[0] || m.is_quiet(0, 0) || m.is_quiet(0, 1);
        if n.muted != Some(muted) {
            out.push(Change::Mute { id: n.id, on: muted });
        }
    }
    out
}

/// A channel's mute or unmute done over a tenth of a second, so it doesn't
/// click or cut.
#[derive(Debug, Clone, PartialEq)]
pub struct Fade {
    pub id: u32,
    /// Muted at the end, or not.
    pub mute: bool,
    /// How loud it is now, and should be once it's done (muted or not).
    pub from: f32,
    pub to: f32,
}

impl Fade {
    /// The steps, in order.
    pub fn steps(&self) -> Vec<Change> {
        let id = self.id;
        let level = |l: f32| Change::Level { id, level: l };
        if self.mute {
            let mut v: Vec<Change> = [0.6, 0.35, 0.15].iter().map(|f| level(self.from * f)).collect();
            v.push(Change::Mute { id, on: true });
            v.push(level(self.to));
            v
        } else {
            let mut v = vec![level(self.to * 0.15), Change::Mute { id, on: false }];
            v.extend([0.35, 0.6, 1.0].iter().map(|f| level(self.to * f)));
            v
        }
    }

    /// Do it. After a step that failed only a mute still counts: an unmute
    /// could be at a level nobody asked for. False when something failed.
    fn run(&self, mut apply: impl FnMut(&Change) -> Result<(), String>, pause: Duration) -> bool {
        let mut ok = true;
        for c in self.steps() {
            if ok || matches!(c, Change::Mute { on: true, .. }) {
                ok &= apply(&c).inspect_err(|e| log::warn!("sound change ({}): {e}", c.kind())).is_ok();
                std::thread::sleep(pause);
            }
        }
        ok
    }
}

/// More than this at once are muted straight away instead.
pub const MOST_FADES: usize = 12;

/// Take the mutes that can fade out of `changes`. Never the mic's, nor the
/// Stream mix's as a whole: when someone mutes their voice, it's silent at
/// once.
pub fn fades(g: &Graph, changes: &mut Vec<Change>) -> Vec<Fade> {
    let mut out = Vec::new();
    let mic = format!("{PREFIX}route.{}.", CHANNELS[0]);
    for c in changes.iter() {
        let Change::Mute { id, on } = c else { continue };
        let Some(n) = g.nodes.iter().find(|n| n.id == *id) else { continue };
        let fits = n.name.ends_with(".out") && (n.name.starts_with(&format!("{PREFIX}route.")) && !n.name.starts_with(&mic) || n.name == format!("{PREFIX}listen.out"));
        // A route that also changes where it goes is done plainly.
        let moves = changes.iter().any(|c| matches!(c, Change::Target { id: i, .. } if i == id));
        let to = changes.iter().find_map(|c| match c {
            Change::Level { id: i, level } if i == id => Some(*level),
            _ => None,
        }).or(n.level);
        if let (true, false, Some(from), Some(to)) = (fits, moves, n.level, to) {
            out.push(Fade { id: *id, mute: *on, from: from.clamp(0.0, 1.0), to: to.clamp(0.0, 1.0) });
        }
    }
    if out.len() > MOST_FADES {
        return Vec::new();
    }
    changes.retain(|c| !matches!(c, Change::Mute { id, .. } | Change::Level { id, .. } if out.iter().any(|f| f.id == *id)));
    out
}

/// While Your mix still plays on any device but the one picked (`listen`),
/// take a rise in its level out of `changes`: headphones never get the
/// speakers' louder level. True while it's still there.
pub fn hold_raise(g: &Graph, changes: &mut Vec<Change>, listen: Option<&str>) -> bool {
    let Some(n) = g.by_name(&format!("{PREFIX}listen.out")) else { return false };
    if !n.sends_to.iter().any(|t| Some(t.as_str()) != listen && !t.starts_with(PREFIX)) {
        return false;
    }
    changes.retain(|c| !matches!(c, Change::Level { id, level } if *id == n.id && n.level.is_none_or(|l| *level > l)));
    true
}

/// Whatever makes something quieter goes first, so nothing is heard at an old
/// level on its way to a new one (a route opened before its fader is down).
pub fn quieter_first(g: &Graph, changes: &mut [Change]) {
    changes.sort_by_key(|c| match c {
        Change::Mute { on, .. } | Change::SourceMute { on, .. } => !on,
        Change::Level { id, level } => g.nodes.iter().find(|n| n.id == *id).and_then(|n| n.level).is_some_and(|l| *level >= l),
        _ => true,
    });
}

/// The most a fader in the person's own ears goes up in one step when it
/// wasn't their hand that moved it (about 3 dB, further down more).
pub const RISE: f32 = 0.05;

/// Hold back whatever would get louder in the person's own ears by more than
/// a step: Main Out, and each channel's way into Your mix. The channels in
/// `silent` (or the Stream mix, by its lane's name) were just silent,
/// whatever the graph says. With `everyone`, the other mixes are held back
/// the same way, but never the mic: a voice mustn't fade in. The channels in
/// `waiting` are on their way back from a lane that broke: they stay down
/// until their sound is linked again. True while there's more to come.
///
/// In the other mixes, a way that has no link just now is only being moved,
/// unless it's in `waiting`: it keeps its level.
pub fn climb(g: &Graph, changes: &mut Vec<Change>, silent: &[String], waiting: &[String], everyone: bool) -> bool {
    let mut more = false;
    let off = pw_config::off_node();
    for n in &g.nodes {
        let route = n.name.strip_prefix(PREFIX).and_then(|r| r.strip_prefix("route.")).and_then(|r| r.strip_suffix(".out")).and_then(|r| r.split_once('.'));
        let route = route.filter(|(ch, mix)| *mix == MIXES[0] || everyone && *ch != CHANNELS[0]);
        if route.is_none() && n.name != format!("{PREFIX}listen.out") {
            continue;
        }
        let mute = changes.iter().find_map(|c| matches!(c, Change::Mute { id, .. } if *id == n.id).then_some(matches!(c, Change::Mute { on: true, .. })));
        let to = changes.iter().find_map(|c| match c {
            Change::Target { id, to } if *id == n.id => Some(*to != off),
            _ => None,
        });
        let plays = n.sends_to.iter().any(|t| *t != off);
        if mute.unwrap_or(n.muted == Some(true)) || !to.unwrap_or(plays) {
            continue;
        }
        // The lane this way takes: its channel's, the Stream mix's, or (Main
        // Out) the one for the sound picked for listening.
        let on_lane = |lanes: &[String]| lanes.iter().any(|l| route.map_or(l == crate::fx::HEAR, |(ch, mix)| l == ch || l == crate::fx::STREAM && mix == MIXES[1]));
        let back = on_lane(waiting);
        let unfed = {
            let end = route.map_or_else(crate::fx::listen_in, |(ch, mix)| format!("{PREFIX}route.{ch}.{mix}.in"));
            let moving = g.by_name(&end).is_some_and(|e| changes.iter().any(|c| matches!(c, Change::Target { id, .. } if *id == e.id)));
            back && (moving || !g.nodes.iter().any(|s| s.sends_to.contains(&end)))
        };
        let hushed = unfed || on_lane(silent);
        let between = n.sends_to.is_empty() && !back && route.is_some_and(|(_, mix)| mix != MIXES[0]);
        let now = if n.muted == Some(true) || !plays && !between || hushed { 0.0 } else { n.level.unwrap_or(0.0) };
        let at = changes.iter().position(|c| matches!(c, Change::Level { id, .. } if *id == n.id));
        let want = at.and_then(|i| if let Change::Level { level, .. } = changes[i] { Some(level) } else { None }).or(n.level);
        if want.is_some_and(|w| w > now + RISE + 0.005) {
            let step = Change::Level { id: n.id, level: now + RISE };
            match at {
                // (There already, as it's still waiting.)
                Some(i) if close(n.level, now + RISE) => {
                    changes.remove(i);
                }
                Some(i) => changes[i] = step,
                None if close(n.level, now + RISE) => {}
                None => changes.push(step),
            }
            more = true;
        }
    }
    more
}

/// "Crossfade when I switch mixer setups": the mixers to show one after
/// another, `CROSSFADE_STEP` apart, from `from` to `to` (the last one is `to`
/// itself). First whatever gets quieter or silent goes down over a few
/// steps with every mute and tick still as it was; then the new setup's
/// mutes and ticks come in, with each fader that gets louder starting where
/// it was heard (silent, if it wasn't) and coming up in steps no bigger than
/// a gentle rise, so nothing gets louder all at once in any mix. A channel's
/// Stream fader plays into the Stream mix, voice chat and both recordings,
/// so it's held at its lowest for all of them: one that's heard in a mix it
/// wasn't heard in before goes down to silence first and comes up from
/// there (one only taken out of some mixes stays heard in the rest). The mic isn't faded at all (a voice mustn't fade in, nor linger):
/// its mutes, ticks and levels change at the first step. Main Out's
/// listening level belongs to the listening device and isn't touched.
#[cfg(test)]
pub fn crossfade(from: &Mixer, to: &Mixer) -> Vec<Mixer> {
    crossfade_on(from, to, 0).0
}

/// A crossfade planned again part-way, from where the mixer is now (the
/// person changed something while it glided), after `done` steps of going
/// down already. Going down takes what's left of its steps (at least one;
/// going down at once is always safe), and a crossfade planned again goes
/// straight on to its first step up, so someone who keeps dragging a fader,
/// with every step planned again, doesn't hold everything else down for
/// ever. Also gives how many of the steps go down.
pub fn crossfade_on(from: &Mixer, to: &Mixer, done: usize) -> (Vec<Mixer>, usize) {
    const MIC: usize = 1;
    // The mixes a fader is heard in, one bit each: Your mix for a "you"
    // fader; the Stream mix, voice chat and the recordings for a channel's
    // Stream fader; and for Main Out's Stream fader, the Stream mix's mic.
    let heard = |m: &Mixer, stream: bool, i: usize| -> u8 {
        if i == 0 {
            return u8::from(stream && !(m.stream_muted[0] || m.is_quiet(0, 0) || m.is_quiet(0, 1)));
        }
        let mixes = if stream { 1..MIXES.len() } else { 0..1 };
        mixes.filter(|&mix| m.routed(mix, i) && !m.route_level(i, mix).1).fold(0, |b, mix| b | 1 << mix)
    };
    let level = |m: &Mixer, stream: bool, i: usize| if stream { m.stream[i] } else { m.you[i] };
    let set = |m: &mut Mixer, stream: bool, i: usize, v: f32| if stream { m.stream[i] = v } else { m.you[i] = v };
    let n_ch = from.you.len().min(to.you.len());
    let faders: Vec<(bool, usize)> = [false, true].into_iter().flat_map(|s| (0..n_ch).map(move |i| (s, i))).filter(|&(s, i)| (s || i != 0) && i != MIC).collect();
    // Heard in the new setup, and only in mixes it was heard in before (the
    // same ones, or fewer): never new to any mix.
    let kept_in = |s: bool, i: usize| {
        let (a, b) = (heard(from, s, i), heard(to, s, i));
        b != 0 && b & !a == 0
    };
    // Where each fader is once the old setup has gone down: as low as either
    // setup has it while it's heard in no new mix, else silent.
    let low = |s: bool, i: usize| match heard(from, s, i) {
        0 => level(from, s, i),
        _ if kept_in(s, i) => level(from, s, i).min(level(to, s, i)),
        _ => 0.0,
    };
    // The mic as the new setup has it, from the first step.
    let mic_now = |m: &mut Mixer| {
        if n_ch <= MIC || m.quiet.len() <= MIC || to.quiet.len() <= MIC {
            return;
        }
        (m.you[MIC], m.stream[MIC], m.you_muted[MIC], m.stream_muted[MIC]) = (to.you[MIC], to.stream[MIC], to.you_muted[MIC], to.stream_muted[MIC]);
        m.quiet[MIC] = to.quiet[MIC].clone();
        // Main Out's new mutes silence the mic in the mixes they cover from
        // the first step too (going quiet at once is always safe); only an
        // unmute waits for the end.
        if !m.quiet.is_empty() && !to.quiet.is_empty() {
            let q: String = m.quiet[0].chars().zip(to.quiet[0].chars().chain(std::iter::repeat('0'))).map(|(a, b)| if a == '1' || b == '1' { '1' } else { '0' }).collect();
            m.quiet[0] = q;
        }
        if !m.stream_muted.is_empty() && !to.stream_muted.is_empty() {
            m.stream_muted[0] |= to.stream_muted[0];
        }
        if !m.you_muted.is_empty() && !to.you_muted.is_empty() {
            m.you_muted[0] |= to.you_muted[0];
        }
        for (r, t) in m.routes.iter_mut().zip(&to.routes) {
            if let (Some(a), Some(b)) = (r.get(..1), t.get(..1))
                && a != b
            {
                r.replace_range(..1, b);
            }
        }
    };
    let mut out = Vec::new();
    let downs = CROSSFADE_DOWN.saturating_sub(done).max(1);
    if faders.iter().any(|&(s, i)| heard(from, s, i) != 0 && low(s, i) < level(from, s, i) - 0.005) {
        for k in 1..=downs {
            let mut m = from.clone();
            mic_now(&mut m);
            for &(s, i) in &faders {
                if heard(from, s, i) != 0 {
                    let (a, b) = (level(from, s, i), low(s, i));
                    set(&mut m, s, i, if k == downs { b } else { a + (b - a) * k as f32 / downs as f32 });
                }
            }
            out.push(m);
        }
    }
    let down = out.len();
    // Then up from there.
    let start = |s: bool, i: usize| if heard(from, s, i) == heard(to, s, i) || kept_in(s, i) { low(s, i) } else { 0.0 };
    let rises: Vec<(bool, usize, f32, f32)> = faders.iter().filter(|&&(s, i)| heard(to, s, i) != 0 && level(to, s, i) > start(s, i) + 0.005).map(|&(s, i)| (s, i, start(s, i), level(to, s, i))).collect();
    let most = rises.iter().map(|(.., a, b)| b - a).fold(0.0f32, f32::max);
    let n = if rises.is_empty() { 0 } else { CROSSFADE_UP.max((most / RISE).ceil() as usize) };
    // Planned again with nothing to go down: the first step up already
    // rises (its ticks and mutes are the ones in use now).
    let first = usize::from(done > 0 && down == 0);
    for k in first..n {
        let mut m = to.clone();
        for &(s, i, a, b) in &rises {
            set(&mut m, s, i, a + (b - a) * k as f32 / n as f32);
        }
        out.push(m);
    }
    out.push(to.clone());
    (out, down)
}

/// The time between a crossfade's steps, and the fewest steps each half
/// takes (about half a second each way).
pub const CROSSFADE_STEP: Duration = Duration::from_millis(120);
const CROSSFADE_DOWN: usize = 4;
const CROSSFADE_UP: usize = 4;

/// Both ends of the loopback a node belongs to (or just the node): what
/// failed for one holds back the other.
pub fn both_ends(g: &Graph, id: u32) -> Vec<u32> {
    let Some(n) = g.nodes.iter().find(|n| n.id == id) else { return vec![id] };
    let Some(base) = n.name.strip_prefix(PREFIX).and_then(|b| b.strip_suffix(".in").or_else(|| b.strip_suffix(".out"))) else { return vec![id] };
    [".in", ".out"].iter().filter_map(|e| g.by_name(&format!("{PREFIX}{base}{e}"))).map(|n| n.id).collect()
}

/// The changes that bring the Studio's second-port loopbacks in line with
/// the person's choice: the mix going out, and the channel its sound plays
/// into. Only what differs is changed.
pub fn plan_port(g: &Graph, port: &pw_config::PortRoutes) -> Vec<Change> {
    let mut out = Vec::new();
    for (name, _, _, (from, to)) in port.all() {
        let hears = g.by_name(&format!("{name}.in")).filter(|n| !g.nodes.iter().any(|s| s.name == from && s.sends_to.contains(&n.name)));
        let plays = g.by_name(&format!("{name}.out")).filter(|n| n.sends_to != [to.clone()]);
        // Both change: it plays nowhere while it moves, so one input is
        // never heard in another one's channel.
        if let (Some(_), Some(n)) = (hears, plays)
            && to != pw_config::off_node()
            && !n.sends_to.is_empty()
            && n.sends_to != [pw_config::off_node()]
        {
            out.push(Change::Target { id: n.id, to: pw_config::off_node() });
        }
        if let Some(n) = hears {
            out.push(Change::Target { id: n.id, to: from });
        }
        if let Some(n) = plays {
            out.push(Change::Target { id: n.id, to });
        }
    }
    out
}

/// The level and mute of the mix going out of the Studio's second port.
/// The Stream mix there follows Main Out's stream fader and mutes, as it
/// does everywhere else it's heard (OBS takes it from `mic.stream`, Lantern
/// Link too): a muted stream sends silence to the second computer, mic
/// included. Any other mix goes out as it is.
pub fn plan_port_level(g: &Graph, m: &Mixer, out_mix: Option<usize>) -> Vec<Change> {
    let mut out = Vec::new();
    if let Some(n) = g.by_name(&format!("{}.out", pw_config::port_out_name())) {
        // Your mix goes out at its own level, but silent while Main Out mutes
        // it (its button, or "mute everywhere"): a muted mix is muted
        // wherever it goes.
        let (level, muted) = match out_mix {
            Some(1) => (m.stream[0], m.stream_muted[0] || m.is_quiet(0, 0) || m.is_quiet(0, 1)),
            Some(0) => (1.0, m.you_muted[0] || m.is_quiet(0, 0)),
            _ => (1.0, false),
        };
        // A mute goes first, an unmute after the level.
        if muted && n.muted != Some(true) {
            out.push(Change::Mute { id: n.id, on: true });
        }
        // (Any other mix: only a level Lantern Audio set for the stream is
        // put back. Nothing is touched where nothing was set.) Louder comes
        // a small step at a time, never at once: the second computer hears
        // it (see `port_rising`).
        if (out_mix == Some(1) || n.level.is_some()) && !close(n.level, level) {
            let level = match n.level {
                Some(now) if level > now + RISE => now + RISE,
                _ => level,
            };
            out.push(Change::Level { id: n.id, level });
        }
        if !muted && n.muted == Some(true) {
            out.push(Change::Mute { id: n.id, on: false });
        }
    }
    out
}

/// Whether the second port's level is still on its way up (so the sound
/// thread looks again soon, for the next small step).
pub fn port_rising(g: &Graph, m: &Mixer, out_mix: Option<usize>) -> bool {
    plan_port_level(g, m, out_mix).iter().any(|c| matches!(c, Change::Level { id, level } if g.nodes.iter().any(|n| n.id == *id && n.level.is_some_and(|l| *level > l + 1e-4))))
}

/// Every mic Lantern looks after: all of Beacn's (a Mic or a Studio's own
/// mic input), and the one the person picked when that's another. Any other
/// mic there is stays out of it: never heard, muted or changed.
/// Never the Studio's second-port inputs: muting the mic must not mute the
/// second computer.
pub fn my_mics(g: &Graph) -> impl Iterator<Item = &Node> {
    let picked = g.mic_pick.as_deref().and_then(|p| picked_mic(g, p)).map(|n| n.id);
    g.nodes.iter().filter(move |n| could_be_my_mic(n) && (is_beacn_mic(&n.name) && n.name.starts_with("alsa_input.") || picked == Some(n.id)))
}

/// A mic the person can pick for the mixer: a real one, never one of
/// Lantern's own nor the Studio's second port.
pub fn could_be_my_mic(n: &Node) -> bool {
    n.class == "Audio/Source" && !n.name.starts_with(PREFIX) && !is_link_node(n) && pw_config::usable_node_name(&n.name)
}

/// The mic is muted or turned all the way down in the computer's own sound
/// settings, though not here: nobody hears it, and nothing here would show.
/// Gives what turns it on.
pub fn mic_shut(g: &Graph, muted_here: bool) -> Vec<Change> {
    let Some(n) = g.my_mic().filter(|_| !muted_here) else { return Vec::new() };
    let mut out = Vec::new();
    if n.muted == Some(true) {
        out.push(Change::SourceMute { id: n.id, on: false });
    }
    if n.level.is_some_and(|l| l <= SILENT) {
        out.push(Change::Level { id: n.id, level: 1.0 });
    }
    out
}

/// How long and how often a muted mic is looked for after a restart of the
/// sound, and the looks in a row that must find it there and muted. (The
/// sound system sets a device up in a few steps, so one isn't enough.)
const HUSH_FOR: Duration = Duration::from_secs(3);
const HUSH_STEP: Duration = Duration::from_millis(30);
const HUSH_CALM: u32 = 10;

fn still_calm(g: &Graph, before: u32) -> u32 {
    let there = my_mics(g).next().is_some();
    if there && plan_mic_mute(g, true, false).is_empty() { before + 1 } else { 0 }
}

/// "Mute the mic": every mic of [`my_mics`] is kept muted in PipeWire while it's on
/// (a mic plugged in again is muted again), so nothing of the voice reaches
/// the computer, Lantern's own mic routes included. Turning it off unmutes
/// them once (`unmute`), so a mute made elsewhere (say in the desktop's
/// sound settings) is otherwise left alone.
pub fn plan_mic_mute(g: &Graph, muted: bool, unmute: bool) -> Vec<Change> {
    my_mics(g)
        .filter(|n| if muted { n.muted != Some(true) } else { unmute && n.muted == Some(true) })
        .map(|n| Change::SourceMute { id: n.id, on: muted })
        .collect()
}

/// Whether none of [`my_mics`] is muted (any more), nor its way into a mix other
/// people hear where the mixer has it on. False for a graph that wasn't read.
pub fn mic_open(g: &Graph, m: &Mixer) -> bool {
    !g.nodes.is_empty()
        && my_mics(g).all(|n| n.muted != Some(true))
        && MIXES.iter().enumerate().skip(1).all(|(mix, name)| {
            m.route_level(1, mix).1 || g.by_name(&format!("{PREFIX}route.mic.{name}.out")).is_none_or(|n| n.muted != Some(true))
        })
}

/// At or under this a mic is turned all the way down.
pub const SILENT: f32 = 0.01;

/// The most mics whose level is remembered.
pub const MAX_MIC_LEVELS: usize = 32;

/// What a mic is remembered by: its name holds its serial number, so only a
/// scrambled form goes in the file.
pub fn mic_code(name: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(format!("lantern mic level: {name}"))[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Remember the level of every mic there is that isn't known yet. True when
/// that added any.
pub fn learn_mic_levels(g: &Graph, levels: &mut BTreeMap<String, f32>) -> bool {
    let before = levels.len();
    for (n, l) in my_mics(g).filter_map(|n| Some((n, n.level.filter(|l| *l > SILENT && l.is_finite())?))) {
        if levels.len() < MAX_MIC_LEVELS {
            levels.entry(mic_code(&n.name)).or_insert(l);
        }
    }
    levels.len() > before
}

/// "Keep my mic's level": other apps (voice chat's automatic gain, say) turn
/// the mic up and down in the computer's sound settings; this puts every
/// one of [`my_mics`] back to the level it had when the person turned this on. A mic
/// turned all the way down is left alone: that's a mute, and never undone.
/// One that was above 100% goes back to 100%, the most Lantern sets.
#[derive(Debug, Default)]
pub struct MicLevelLock {
    /// By serial: the level it was at when it was last put back, and how
    /// often that changed nothing at all.
    tried: BTreeMap<u64, (f32, u8)>,
}

impl MicLevelLock {
    pub fn plan(&mut self, g: &Graph, keep: Option<&BTreeMap<String, f32>>) -> Vec<Change> {
        let Some(levels) = keep else {
            self.tried.clear();
            return Vec::new();
        };
        let mut out = Vec::new();
        for n in my_mics(g) {
            let keep = levels.get(&mic_code(&n.name)).copied();
            let to = keep.map_or(1.0, |k| k.min(1.0));
            let Some(level) = n.level.filter(|l| !close(keep, *l) && !close(Some(*l), to) && *l > SILENT && keep.is_some()) else {
                self.tried.remove(&n.serial);
                continue;
            };
            let t = self.tried.entry(n.serial).or_insert((-1.0, 0));
            // Still just where it was: PipeWire won't move this one, so it's
            // let be after three tries. Anywhere else, an app moved it again.
            t.1 = if close(Some(t.0), level) { t.1 + 1 } else { 0 };
            t.0 = level;
            if t.1 < 3 {
                out.push(Change::Level { id: n.id, level: to });
            }
        }
        self.tried.retain(|s, _| g.nodes.iter().any(|n| n.serial == *s));
        out
    }
}

/// Apps that should move to the channel they were put on before. `moved`
/// holds the apps already handled (by serial, as PipeWire hands a gone
/// app's id to the next new node at once), so a move made elsewhere (say in
/// KDE's sound settings) is left alone afterwards. An app on the surround
/// output stays: it, or the person, picked that one for its 7.1 sound. Only
/// what the default output put there goes to its own channel, unless that's
/// the one the surround output plays into (`surround`) anyway.
pub fn plan_apps(g: &Graph, apps: &BTreeMap<String, usize>, surround: Option<usize>, moved: &mut Vec<u64>) -> Vec<Change> {
    let mut out = Vec::new();
    for a in g.apps() {
        if moved.contains(&a.serial) {
            continue;
        }
        // Not linked yet, so there's no telling if it's for the surround
        // output: the next look will.
        if a.sends_to.is_empty() && apps.contains_key(&a.app) && g.by_name(&pw_config::surround_node()).is_some() {
            continue;
        }
        moved.push(a.serial);
        if let Some(&ch) = apps.get(&a.app) {
            let to = pw_config::channel_node(ch);
            if a.sends_to != [to.clone()] && !(on_surround(a) && (surround == Some(ch) || g.configured_default != Some(pw_config::surround_node()))) {
                out.push(Change::Target { id: a.id, to });
            }
        }
    }
    moved.retain(|s| g.nodes.iter().any(|n| n.serial == *s));
    out
}

/// App moves that weren't made (PipeWire stopped answering): forget that
/// they were planned, so the next round plans them again.
pub fn retry_app_moves(g: &Graph, not_made: &[Change], moved: &mut Vec<u64>) {
    for c in not_made {
        if let Change::Target { id, .. } = c
            && let Some(n) = g.nodes.iter().find(|n| n.id == *id)
        {
            moved.retain(|s| *s != n.serial);
        }
    }
}

/// An app that plays into the surround output.
pub fn on_surround(a: &Node) -> bool {
    a.sends_to.iter().any(|t| *t == pw_config::surround_node())
}

/// Which channel an app is heard in now, also by way of the surround output.
pub fn app_heard_in(a: &Node, m: &Mixer) -> Option<usize> {
    if on_surround(a) { m.surround_channel() } else { app_channel(a) }
}

/// Which channel an app plays into now, if it's one of ours.
pub fn app_channel(a: &Node) -> Option<usize> {
    a.sends_to.iter().find_map(|t| (1..CHANNELS.len()).find(|&i| *t == pw_config::channel_node(i)))
}

// ---- The real tools ----------------------------------------------------

/// On PawOS its own sound engine does all this (src/paw_sound.rs).
#[cfg(windows)]
pub use crate::paw_sound::Real;

/// Runs PipeWire's own command-line tools. Each gets a few seconds, then is
/// stopped, so a stuck PipeWire never freezes the app.
#[cfg(not(windows))]
#[derive(Default)]
pub struct Real {
    helper: crate::fx_engine::Helper,
}

pub(crate) fn run(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new(program)
        .args(args)
        // (Meant for the extras' helper alone, which starts these too.)
        .env_remove("PIPEWIRE_CONFIG_NAME")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{program} couldn't start: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("no output")?;
    let reader = std::thread::spawn(move || {
        // Read bytes, not text: one app's name with a byte that isn't
        // UTF-8 would otherwise turn the whole list into nothing (and stop
        // every sound change, the mic's mute included).
        let mut b = Vec::new();
        let _ = stdout.read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let text = reader.join().unwrap_or_default();
                return if status.success() { Ok(text) } else { Err(format!("{program} said no ({status})")) };
            }
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} took too long"));
            }
        }
    }
}

/// What `pw-dump --version` says, for a bug report ("" without PipeWire).
pub fn tools_version() -> String {
    run("pw-dump", &["--version"], Duration::from_secs(1)).unwrap_or_default()
}

/// Make one change with PipeWire's own tools.
#[cfg(not(windows))]
fn apply(c: &Change) -> Result<(), String> {
    let t = Duration::from_secs(3);
    match c {
        // A name starting with "-" would be read as an option.
        Change::Target { to, .. } if to.starts_with('-') => Err(format!("refused an odd device name for {}", c.kind())),
        Change::Target { id, to } => run("pw-metadata", &[&id.to_string(), "target.object", to, "Spa:String"], t),
        // (+ 0.0 turns -0 into 0, which wpctl would read as an option.)
        Change::Level { id, level } => run("wpctl", &["set-volume", &id.to_string(), &format!("{:.3}", level.clamp(0.0, 1.0) + 0.0)], t),
        Change::Mute { id, on } => run("wpctl", &["set-mute", &id.to_string(), if *on { "1" } else { "0" }], t),
        // Straight on the node, not through wpctl: for a device's node
        // wpctl would set the device's own (hardware) mute.
        Change::SourceMute { id, on } => run("pw-cli", &["set-param", &id.to_string(), "Props", if *on { "{ mute: true }" } else { "{ mute: false }" }], t),
        Change::Forget { id } => run("pw-metadata", &["-d", &id.to_string(), "target.object"], t),
        Change::ForceRate(0) => run("pw-metadata", &["-n", "settings", "0", "clock.force-rate", "0"], t),
        Change::ForceRate(r) => run("pw-metadata", &["-n", "settings", "0", "clock.force-rate", &r.to_string()], t),
        Change::Default(Some(name)) => {
            let v = json!({ "name": name }).to_string();
            run("pw-metadata", &["-n", "default", "0", "default.configured.audio.sink", &v, "Spa:String:JSON"], t)
        }
        Change::Default(None) => run("pw-metadata", &["-n", "default", "-d", "0", "default.configured.audio.sink"], t),
        Change::DefaultMic(Some(name)) => {
            let v = json!({ "name": name }).to_string();
            run("pw-metadata", &["-n", "default", "0", "default.configured.audio.source", &v, "Spa:String:JSON"], t)
        }
        Change::DefaultMic(None) => run("pw-metadata", &["-n", "default", "-d", "0", "default.configured.audio.source"], t),
    }
    .map(|_| ())
}

#[cfg(not(windows))]
impl Tools for Real {
    fn rate_memory(&self) -> Option<PathBuf> {
        crate::app_instance::runtime_dir().map(|d| d.join("lantern-audio-rate"))
    }
    fn dump(&mut self) -> Result<String, String> {
        // While WirePlumber links everything up after a restart, pw-dump
        // can take several seconds; give it time rather than say PipeWire
        // isn't there.
        run("pw-dump", &[], Duration::from_secs(15))
    }
    fn apply(&mut self, c: &Change) -> Result<(), String> {
        apply(c)
    }
    fn restart(&mut self) -> Result<(), String> {
        if crate::sound_room::health().failed {
            // (try-restart leaves a service that gave up as it is.)
            return crate::sound_room::revive(false);
        }
        run("systemctl", &["--user", "try-restart", "pipewire.service", "wireplumber.service"], Duration::from_secs(20))?;
        // pipewire-pulse isn't on every computer; restart it if it's there.
        let _ = run("systemctl", &["--user", "try-restart", "pipewire-pulse.service"], Duration::from_secs(20));
        Ok(())
    }
    fn restart_muted(&mut self, pick: Option<&str>) -> Result<(), String> {
        // Beside the restart, not after it: the mic is back before the last
        // service is.
        let over = std::sync::Mutex::new(None::<Instant>);
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut calm = 0;
                loop {
                    let g = Graph { mic_pick: pick.map(String::from), ..run("pw-dump", &[], Duration::from_secs(2)).map(|t| parse(&t)).unwrap_or_default() };
                    for c in plan_mic_mute(&g, true, false) {
                        let _ = apply(&c);
                    }
                    // (Before the restart is over, it may still be the old one.)
                    let over = *over.lock().unwrap_or_else(|p| p.into_inner());
                    calm = if over.is_some() { still_calm(&g, calm) } else { 0 };
                    if calm >= HUSH_CALM || over.is_some_and(|t| t.elapsed() > HUSH_FOR) {
                        return;
                    }
                    std::thread::sleep(HUSH_STEP);
                }
            });
            let done = self.restart();
            *over.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
            done
        })
    }
    fn fade(&mut self, fades: &[Fade]) -> Vec<u32> {
        std::thread::scope(|s| {
            let each: Vec<_> = fades.iter().map(|f| (f.id, s.spawn(|| f.run(apply, Duration::from_millis(15))))).collect();
            each.into_iter().filter_map(|(id, d)| (!d.join().unwrap_or(false)).then_some(id)).collect()
        })
    }
    fn extras(&mut self, orders: &crate::fx::Orders) -> Result<(), String> {
        self.helper.tell(orders)
    }
    fn extras_ok(&mut self) -> bool {
        self.helper.ok()
    }
    fn extras_ours(&mut self) -> bool {
        self.helper.there()
    }
    fn health(&mut self) -> Health {
        crate::sound_room::health()
    }
    fn room(&mut self) -> bool {
        pw_config::config_path().is_none_or(|p| crate::sound_room::make(&p))
    }
    fn take_away(&mut self) -> Result<(), String> {
        crate::sound_room::take_away()
    }
    fn revive(&mut self, again: bool) -> Result<(), String> {
        crate::sound_room::revive(again)
    }
}

/// A graph as `pw-dump` would print it.
pub(crate) fn to_dump(g: &Graph) -> String {
    let mut objects = Vec::new();
    if let Some(c) = g.cookie {
        objects.push(json!({ "id": 0, "type": "PipeWire:Interface:Core", "info": { "cookie": c, "name": "pipewire-0" } }));
    }
    let ids: BTreeMap<String, u32> = g.nodes.iter().map(|n| (n.name.clone(), n.id)).collect();
    for n in &g.nodes {
        let mut props = json!({ "node.name": n.name, "node.description": n.description, "media.class": n.class, "object.serial": n.serial });
        if !n.app.is_empty() {
            props["application.name"] = json!(n.app);
        }
        if !n.binary.is_empty() {
            props["application.process.binary"] = json!(n.binary);
        }
        let mut info = json!({ "props": props });
        if n.resting {
            info["state"] = json!("suspended");
        }
        if n.level.is_some() || n.muted.is_some() {
            let v = n.level.unwrap_or(1.0).powi(3);
            info["params"] = json!({ "Props": [{ "channelVolumes": [v, v], "mute": n.muted.unwrap_or(false) }] });
        }
        objects.push(json!({ "id": n.id, "type": "PipeWire:Interface:Node", "info": info }));
        for t in &n.sends_to {
            if let Some(to) = ids.get(t) {
                objects.push(json!({ "id": 9000 + objects.len(), "type": "PipeWire:Interface:Link", "info": { "output-node-id": n.id, "input-node-id": to } }));
            }
        }
    }
    let mut meta = Vec::new();
    if let Some(d) = &g.configured_mic {
        meta.push(json!({ "subject": 0, "key": "default.configured.audio.source", "type": "Spa:String:JSON", "value": { "name": d } }));
    }
    if let Some(d) = &g.configured_default {
        meta.push(json!({ "subject": 0, "key": "default.configured.audio.sink", "type": "Spa:String:JSON", "value": { "name": d } }));
    }
    if let Some(d) = &g.default_now {
        meta.push(json!({ "subject": 0, "key": "default.audio.sink", "type": "Spa:String:JSON", "value": { "name": d } }));
    }
    objects.push(json!({ "id": 5, "type": "PipeWire:Interface:Metadata", "props": { "metadata.name": "default" }, "metadata": meta }));
    let settings: Vec<Value> = g.forced_rate.map(|r| json!({ "subject": 0, "key": "clock.force-rate", "type": "", "value": r })).into_iter().collect();
    objects.push(json!({ "id": 6, "type": "PipeWire:Interface:Metadata", "props": { "metadata.name": "settings" }, "metadata": settings }));
    Value::Array(objects).to_string()
}

// ---- A pretend graph, for the self-test and unit tests ------------------

/// A pretend PipeWire with Lantern Audio's devices loaded (once "restarted"),
/// a Beacn Studio, speakers and a few apps.
pub struct Pretend {
    pub graph: Graph,
    pub loaded: bool,
    next: u32,
    /// Every change made, for the tests to look at.
    pub log: Vec<Change>,
    /// The config file the pretend PipeWire "loads" on restart.
    pub config: Option<PathBuf>,
    /// The extras' helper: what it was last told, and whether it's to fail.
    pub orders: crate::fx::Orders,
    pub helper_fails: bool,
    /// The old link goes at once and the new one comes only a few looks
    /// later, as on a busy PipeWire: (looks left, node, target).
    pub slow_links: bool,
    /// This one never gets a link, as with a busy output.
    pub never_links: Option<u32>,
    coming: Vec<(u32, u32, String)>,
}

impl Pretend {
    pub fn new(config: Option<PathBuf>) -> Self {
        let mut p = Pretend { graph: Graph::default(), loaded: false, next: 30, log: Vec::new(), config, orders: Default::default(), helper_fails: false, slow_links: false, never_links: None, coming: Vec::new() };
        p.add("alsa_output.usb-Beacn_Studio_LA0001-00.analog-stereo", "Beacn Studio headphones", "Audio/Sink", "");
        p.add("alsa_output.pci-0000_00_1f.3.analog-stereo", "Speakers", "Audio/Sink", "");
        p.add("alsa_input.usb-Beacn_Studio_LA0001-00.mono-fallback", "Beacn Studio mic", "Audio/Source", "");
        // The Studio's second port, as Linux's "Link" profile names it.
        for n in 1..=4 {
            p.add(&format!("alsa_output.usb-Beacn_Studio_LA0001-00.Link__Line{n}__sink"), &format!("Link {}", 5 - n), "Audio/Sink", "");
        }
        for n in 5..=8 {
            p.add(&format!("alsa_input.usb-Beacn_Studio_LA0001-00.Link__Line{n}__source"), &format!("Link {}", 9 - n), "Audio/Source", "");
        }
        p.add("alsa_input.usb-Capture_Card-00.analog-stereo", "Capture card", "Audio/Source", "");
        for (name, app) in [("pretend.game", "Steam game"), ("pretend.music", "Music player"), ("pretend.browser", "Web browser"), ("pretend.chat", "Voice chat")] {
            p.add(name, app, "Stream/Output/Audio", app);
        }
        p.graph.configured_default = Some("alsa_output.pci-0000_00_1f.3.analog-stereo".into());
        p.graph.configured_mic = Some("alsa_input.usb-Beacn_Studio_LA0001-00.mono-fallback".into());
        p.graph.cookie = Some(1);
        p.settle();
        if p.config.as_ref().is_some_and(|c| c.exists()) {
            let _ = p.restart();
        }
        p
    }

    pub fn add(&mut self, name: &str, description: &str, class: &str, app: &str) -> u32 {
        self.next += 1;
        self.graph.nodes.push(Node { id: self.next, serial: self.next as u64, name: name.into(), description: description.into(), class: class.into(), app: app.into(), ..Node::default() });
        self.next
    }

    /// Like WirePlumber: apps with no target play into the default output.
    fn settle(&mut self) {
        let default = self.graph.configured_default.clone().filter(|d| self.graph.by_name(d).is_some());
        let fallback = self.graph.outputs().first().map(|n| n.name.clone());
        for n in &mut self.graph.nodes {
            if n.class == "Stream/Output/Audio" && !n.name.starts_with(PREFIX) && n.sends_to.is_empty() {
                n.sends_to = default.clone().or(fallback.clone()).into_iter().collect();
            }
        }
    }

    fn set_target(&mut self, id: u32, to: &str) -> Result<(), String> {
        if self.graph.by_name(to).is_none() {
            return Err(format!("no node called {to}"));
        }
        let Some(i) = self.graph.nodes.iter().position(|n| n.id == id) else { return Err("no such node".into()) };
        if self.never_links == Some(id) {
            self.graph.nodes[i].sends_to.clear();
            return Ok(());
        }
        if self.slow_links {
            // (Asked again for the same: it's already on its way.)
            if self.coming.iter().any(|c| c.1 == id && c.2 == to) {
                return Ok(());
            }
            let me = self.graph.nodes[i].name.clone();
            if me.ends_with(".in") {
                self.graph.nodes.iter_mut().for_each(|n| n.sends_to.retain(|t| *t != me));
            } else {
                self.graph.nodes[i].sends_to.clear();
            }
            self.coming.retain(|c| c.1 != id);
            self.coming.push((4, id, to.to_string()));
            return Ok(());
        }
        if self.graph.nodes[i].name.ends_with(".in") {
            // A capture stream: the source sends into it.
            let me = self.graph.nodes[i].name.clone();
            for n in &mut self.graph.nodes {
                n.sends_to.retain(|t| *t != me);
            }
            if let Some(src) = self.graph.nodes.iter_mut().find(|n| n.name == to) {
                src.sends_to.push(me);
            }
        } else {
            self.graph.nodes[i].sends_to = vec![to.to_string()];
        }
        Ok(())
    }

    fn node_mut(&mut self, id: u32) -> Result<&mut Node, String> {
        self.graph.nodes.iter_mut().find(|n| n.id == id).ok_or_else(|| "no such node".to_string())
    }
}

impl Tools for Pretend {
    fn dump(&mut self) -> Result<String, String> {
        for c in &mut self.coming {
            c.0 -= 1;
        }
        let there: Vec<_> = self.coming.extract_if(.., |c| c.0 == 0).collect();
        let slow = std::mem::take(&mut self.slow_links);
        for (_, id, to) in there {
            let _ = self.set_target(id, &to);
        }
        self.slow_links = slow;
        Ok(to_dump(&self.graph))
    }

    fn apply(&mut self, c: &Change) -> Result<(), String> {
        self.log.push(c.clone());
        match c {
            Change::Target { id, to } => self.set_target(*id, to),
            Change::Level { id, level } => {
                self.node_mut(*id)?.level = Some(level.clamp(0.0, 1.0));
                Ok(())
            }
            Change::Mute { id, on } | Change::SourceMute { id, on } => {
                self.node_mut(*id)?.muted = Some(*on);
                Ok(())
            }
            Change::Forget { id } => {
                self.node_mut(*id)?.sends_to.clear();
                self.settle();
                Ok(())
            }
            Change::Default(d) => {
                self.graph.configured_default = d.clone();
                Ok(())
            }
            Change::DefaultMic(d) => {
                self.graph.configured_mic = d.clone();
                Ok(())
            }
            Change::ForceRate(r) => {
                self.graph.forced_rate = (*r != 0).then_some(*r);
                Ok(())
            }
        }
    }

    /// The helper's streams come and go with its orders, linked at once.
    fn extras(&mut self, orders: &crate::fx::Orders) -> Result<(), String> {
        use crate::fx::{end_in, end_out, way};
        let mic_was = self.orders.lanes.get(crate::fx::MIC).and_then(|l| l.from.clone());
        self.orders = if self.helper_fails { Default::default() } else { orders.clone() };
        let ours = format!("{PREFIX}fxrun.");
        let mine = |n: &str| n.starts_with(&ours) || n == crate::fx::sink(crate::fx::MIC);
        let keep: Vec<String> = self.orders.lanes.keys().flat_map(|id| [end_in(id), end_out(id)]).chain(self.orders.mic.iter().map(|_| crate::fx::ear())).collect();
        self.graph.nodes.retain(|n| !mine(&n.name) || keep.contains(&n.name));
        // (Another mic: its lane is made anew.)
        if mic_was != self.orders.lanes.get(crate::fx::MIC).and_then(|l| l.from.clone()) {
            let mic = [end_in(crate::fx::MIC), end_out(crate::fx::MIC)];
            self.graph.nodes.retain(|n| !mic.contains(&n.name));
            for n in &mut self.graph.nodes {
                n.sends_to.retain(|t| !mic.contains(t));
            }
        }
        for n in &mut self.graph.nodes {
            n.sends_to.retain(|t| !t.starts_with(&ours) || keep.contains(t));
        }
        if let Some(m) = self.orders.mic.clone().filter(|_| self.graph.by_name(&crate::fx::ear()).is_none()) {
            self.add(&crate::fx::ear(), "", "Stream/Input/Audio", "");
            if let Some(n) = self.graph.nodes.iter_mut().find(|n| n.name == m) {
                n.sends_to.push(crate::fx::ear());
            }
        }
        for id in self.orders.lanes.keys().cloned().collect::<Vec<_>>() {
            let (from, to) = way(&id, self.orders.lanes[&id].from.as_deref());
            if self.graph.by_name(&end_out(&id)).is_some() || self.graph.by_name(&from).is_none() {
                continue;
            }
            self.add(&end_in(&id), "", "Stream/Input/Audio", "");
            self.add(&end_out(&id), "", if id == crate::fx::MIC { "Audio/Source/Internal" } else { "Stream/Output/Audio" }, "");
            if let Some(n) = self.graph.nodes.iter_mut().find(|n| n.name == from) {
                n.sends_to.push(end_in(&id));
            }
            if let Some(n) = self.graph.nodes.iter_mut().find(|n| id != crate::fx::MIC && n.name == end_out(&id)) {
                n.sends_to = vec![to];
            }
        }
        if self.helper_fails { Err("the pretend helper won't start".into()) } else { Ok(()) }
    }

    /// Loads Lantern Audio's devices from the config file, the way PipeWire
    /// would: every node it names, linked where the file says.
    fn restart(&mut self) -> Result<(), String> {
        let text = self.config.as_ref().and_then(|c| std::fs::read_to_string(c).ok());
        // A new PipeWire has a new cookie, and its settings start again.
        self.graph.cookie = Some(self.graph.cookie.unwrap_or(0).wrapping_add(1));
        self.graph.forced_rate = None;
        self.graph.nodes.retain(|n| !n.name.starts_with(PREFIX));
        for n in &mut self.graph.nodes {
            n.sends_to.retain(|t| !t.starts_with(PREFIX));
        }
        self.loaded = text.is_some();
        let Some(text) = text else {
            self.settle();
            return Ok(());
        };
        let mut pending: Vec<(String, String, bool)> = Vec::new();
        let mut name = String::new();
        let mut description = String::new();
        let mut in_capture = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with("capture.props") {
                in_capture = true;
            } else if line.starts_with("playback.props") {
                in_capture = false;
            }
            if let Some(v) = line.strip_prefix("node.name = ") {
                name = v.trim_matches('"').to_string();
                description.clear();
            } else if let Some(d) = line.strip_prefix("node.description = ") {
                description = d.trim_matches('"').replace("\\\"", "\"").replace("\\\\", "\\");
            } else if let Some(c) = line.strip_prefix("media.class = ") {
                let c = c.trim_matches('"');
                if !name.is_empty() && self.graph.by_name(&name).is_none() {
                    self.add(&name.clone(), &description.clone(), c, "");
                }
            } else if let Some(t) = line.strip_prefix("target.object = ") {
                if !name.is_empty() && self.graph.by_name(&name).is_none() {
                    let class = if in_capture { "Stream/Input/Audio" } else { "Stream/Output/Audio" };
                    self.add(&name.clone(), "", class, "");
                }
                pending.push((name.clone(), t.trim_matches('"').to_string(), in_capture));
            }
        }
        // Mix mics have no target; they're sources.
        for n in &mut self.graph.nodes {
            if n.name.starts_with(&format!("{PREFIX}mic.")) && !n.name.ends_with(".in") {
                n.class = "Audio/Source".into();
            }
        }
        for (node, target, capture) in pending {
            if self.graph.by_name(&target).is_none() {
                continue;
            }
            if capture {
                if let Some(src) = self.graph.nodes.iter_mut().find(|n| n.name == target) {
                    src.sends_to.push(node);
                }
            } else if let Some(n) = self.graph.nodes.iter_mut().find(|n| n.name == node) {
                n.sends_to = vec![target];
            }
        }
        self.settle();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// pw-dump's Core object carries a cookie that's new each time PipeWire
    /// starts: a change between two reads means PipeWire restarted.
    #[test]
    fn a_new_pipewire_cookie_means_pipewire_restarted() {
        let dump = |cookie: u64| {
            format!(
                r#"[{{"id":0,"type":"PipeWire:Interface:Core","info":{{"cookie":{cookie},"user-name":"me","name":"pipewire-0"}}}},
                    {{"id":40,"type":"PipeWire:Interface:Node","info":{{"props":{{"node.name":"alsa_input.usb-BEACN_Mic_X-00.mono-fallback","media.class":"Audio/Source","object.serial":40}}}}}}]"#
            )
        };
        let a = parse(&dump(1_234_567));
        let same = parse(&dump(1_234_567));
        let b = parse(&dump(7_654_321));
        assert_eq!(a.cookie, Some(1_234_567));
        assert!(!pipewire_restarted(&a, &same));
        assert!(pipewire_restarted(&a, &b));
        // No cookie (an old pw-dump, or the first read): not a restart.
        assert!(!pipewire_restarted(&Graph::default(), &b));
        assert!(!pipewire_restarted(&a, &Graph::default()));
        // The Beacn mic is found whatever the case of "Beacn" in its name.
        assert_eq!(a.my_mic().map(|n| n.name.as_str()), Some("alsa_input.usb-BEACN_Mic_X-00.mono-fallback"));
        assert_eq!(plan_mic_mute(&a, true, false).len(), 1, "an upper-case BEACN mic is muted too");
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-sound-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A pretend PipeWire with the usual layout loaded.
    fn loaded(name: &str) -> (Pretend, Mixer) {
        let d = tmpdir(name);
        let conf = d.join("50-lantern-audio.conf");
        let m = Mixer::default();
        let mut p = Pretend::new(Some(conf.clone()));
        let g = parse(&p.dump().unwrap());
        let mic = g.my_mic().map(|n| n.name.clone());
        let listen = listening_device(&g, None);
        pw_config::write_at(&conf, &m.layout(mic, listen)).unwrap();
        p.restart().unwrap();
        (p, m)
    }

    fn apply_all(p: &mut Pretend, changes: &[Change]) {
        for c in changes {
            p.apply(c).unwrap();
        }
    }

    fn sync(p: &mut Pretend, m: &Mixer) -> Vec<Change> {
        let g = parse(&p.dump().unwrap());
        let mic = g.my_mic().map(|n| n.name.clone());
        let listen = listening_device(&g, None);
        let c = plan(&g, m, mic.as_deref(), listen.as_deref());
        apply_all(p, &c);
        c
    }

    /// Outputs by name, in the order the sound system lists them.
    fn with_outputs(names: &[&str]) -> Graph {
        let nodes = names.iter().enumerate().map(|(i, n)| Node { id: i as u32 + 1, name: n.to_string(), class: "Audio/Sink".into(), ..Node::default() }).collect();
        Graph { nodes, ..Graph::default() }
    }

    const SCREEN: &str = "alsa_output.pci-0000_01_00.1.hdmi-stereo";
    const HEADSET: &str = "alsa_output.usb-Headset_X-00.analog-stereo";
    const MIC_SOCKET: &str = "alsa_output.usb-BEACN_BEACN_Mic_X-00.analog-surround-21";
    const SPEAKERS: &str = "alsa_output.pci-0000_00_1f.3.analog-stereo";

    /// An update from 0.9 leaves the basic channels in the row. The others
    /// stay as they were and are only hidden; one taken away stays away.
    #[test]
    fn an_update_shows_only_the_basic_channels() {
        let p = tmpdir("only_basics").join("sound.json");
        let mut old = SoundSaved::default();
        old.mixer.gone[4] = true;
        old.mixer.routes[1] = "11101111".into();
        store(&p, &old).unwrap();
        let mut v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        // (0.9 wrote `gone`, but neither of these.)
        let m = v["mixer"].as_object_mut().unwrap();
        m.remove("order");
        m.remove("hidden");
        std::fs::write(&p, v.to_string()).unwrap();
        let mut s = load(&p);
        let at = |l: &[bool]| (0..9).filter(|i| l[*i]).collect::<Vec<_>>();
        assert_eq!((at(&s.mixer.gone), at(&s.mixer.hidden)), (vec![4], vec![2, 3, 7, 8]));
        assert_eq!(s.mixer.routes, old.mixer.routes, "who hears what is as it was");
        // Kept from then on, and never done again.
        s.mixer.hidden[3] = false;
        store(&p, &s).unwrap();
        assert_eq!(load(&p).mixer, s.mixer);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn switching_the_channels_on_keeps_playing_on_what_was_the_default() {
        // The screen is listed first, and a Beacn Mic has a socket too.
        let mut g = with_outputs(&[SCREEN, MIC_SOCKET, HEADSET, SPEAKERS]);
        g.default_now = Some(HEADSET.into());
        let mut s = SoundSaved::default();
        assert!(s.start_as_it_was(&g), "the levels nobody touched start as loud as before");
        assert!(s.mixer.you.iter().enumerate().all(|(i, l)| i == 1 || *l == 1.0));
        assert!(s.mixer.stream.iter().all(|l| *l == 1.0), "and others hear it at its full level");
        assert_eq!(s.listening_device(&g).as_deref(), Some(HEADSET));
        // Lantern's System channel became the default since: no change.
        g.default_now = Some(pw_config::channel_node(5));
        assert_eq!(s.listening_device(&g).as_deref(), Some(HEADSET));
        // Switched on again meanwhile: what's kept stays, and so do levels.
        s.mixer.you[3] = 0.3;
        assert!(!s.start_as_it_was(&g));
        assert_eq!((s.usual_output.as_deref(), s.mixer.you[3]), (Some(HEADSET), 0.3));
        // It goes away: speakers, not an empty socket or a screen, and not
        // louder than a device new to Lantern starts.
        s.follow_listening(HEADSET);
        g.nodes.retain(|n| n.name != HEADSET);
        assert_eq!(s.listening_device(&g).as_deref(), Some(SPEAKERS));
        assert_eq!(s.follow_listening(SPEAKERS), Some(NEW_DEVICE_LEVEL));
        g.nodes.retain(|n| n.name != SPEAKERS);
        assert_eq!(s.listening_device(&g).as_deref(), Some(MIC_SOCKET));
        g.nodes.retain(|n| n.name != MIC_SOCKET);
        assert_eq!(s.listening_device(&g).as_deref(), Some(SCREEN));
        // It's back: so is the sound, at its own level.
        g = with_outputs(&[SCREEN, HEADSET]);
        assert_eq!(s.listening_device(&g).as_deref(), Some(HEADSET));
        assert_eq!(s.follow_listening(HEADSET), Some(1.0));
        // One the person picked counts for more. While it's unplugged the
        // sound plays on another: never silence.
        s.listen_on = Some(SPEAKERS.into());
        assert_eq!(s.listening_device(&g).as_deref(), Some(HEADSET));
        assert_eq!(s.listening_device(&with_outputs(&[SCREEN, HEADSET, SPEAKERS])).as_deref(), Some(SPEAKERS));
        assert_eq!(s.listening_device(&with_outputs(&[])), None);
        // Channels switched on by an older Lantern: its note of the default
        // from before does the same.
        let old = SoundSaved { previous_default: Some(HEADSET.into()), ..SoundSaved::default() };
        assert_eq!(old.listening_device(&g).as_deref(), Some(HEADSET));
        assert_eq!(old.listen().usual.as_deref(), Some(HEADSET));
    }

    #[test]
    fn reading_a_dump_finds_nodes_links_levels_and_the_default() {
        let (mut p, _) = loaded("parse");
        let g = parse(&p.dump().unwrap());
        assert!(g.has_lantern());
        assert_eq!(g.my_mic().unwrap().name, "alsa_input.usb-Beacn_Studio_LA0001-00.mono-fallback");
        assert_eq!(g.outputs().len(), 2, "only real outputs, never Lantern's channels");
        assert_eq!(listening_device(&g, None).as_deref(), Some("alsa_output.usb-Beacn_Studio_LA0001-00.analog-stereo"));
        assert_eq!(listening_device(&g, Some("alsa_output.pci-0000_00_1f.3.analog-stereo")).as_deref(), Some("alsa_output.pci-0000_00_1f.3.analog-stereo"));
        // The picked one unplugged: another plays, never silence.
        assert_eq!(listening_device(&g, Some("gone")), listening_device(&g, None));
        assert_eq!(g.apps().len(), 4);
        assert_eq!(g.configured_default.as_deref(), Some("alsa_output.pci-0000_00_1f.3.analog-stereo"));
        assert_eq!(parse("not json"), Graph::default());
        assert_eq!(parse("[{\"id\": \"x\"}, 5, null]"), Graph::default());
    }

    #[test]
    fn syncing_fixes_what_differs_then_changes_nothing() {
        let (mut p, m) = loaded("sync");
        let first = sync(&mut p, &m);
        assert!(!first.is_empty(), "levels and mutes start unset");
        assert!(sync(&mut p, &m).is_empty(), "a second pass has nothing to do");
        let g = parse(&p.dump().unwrap());
        let r = g.by_name("lantern_audio.route.game.stream.out").unwrap();
        assert_eq!(r.sends_to, ["lantern_audio.mix.stream"]);
        assert!((r.level.unwrap() - 0.55).abs() < 0.01);
        let unticked = g.by_name("lantern_audio.route.mic.you.out").unwrap();
        assert_eq!(unticked.sends_to, [pw_config::off_node()], "an unticked route goes nowhere");
        let mic = g.my_mic().unwrap();
        assert!(mic.sends_to.contains(&"lantern_audio.route.mic.stream.in".to_string()));
    }

    #[test]
    fn a_routing_tick_moves_only_that_route() {
        let (mut p, mut m) = loaded("tick");
        sync(&mut p, &m);
        m.routes[2] = "10001000".into(); // Game into Voice chat mic
        let c = sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        let id = g.by_name("lantern_audio.route.game.voicechat.out").unwrap().id;
        assert_eq!(c, vec![Change::Target { id, to: "lantern_audio.mix.voicechat".into() }]);
    }

    #[test]
    fn faders_and_mutes_go_to_the_right_routes() {
        let (mut p, mut m) = loaded("faders");
        sync(&mut p, &m);
        m.stream[5] = 0.2;
        m.you_muted[3] = true;
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        for mix in ["stream", "voicechat", "rec2", "rec3"] {
            assert!((g.by_name(&format!("lantern_audio.route.game.{mix}.out")).unwrap().level.unwrap() - 0.2).abs() < 0.01, "{mix}");
        }
        assert!((g.by_name("lantern_audio.route.game.you.out").unwrap().level.unwrap() - 0.55).abs() < 0.01, "Your mix keeps its own fader");
        assert_eq!(g.by_name("lantern_audio.route.music.you.out").unwrap().muted, Some(true));
        assert_eq!(g.by_name("lantern_audio.route.music.stream.out").unwrap().muted, Some(false));
        m.you[0] = 0.3;
        m.stream_muted[0] = true;
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        assert!((g.by_name("lantern_audio.listen.out").unwrap().level.unwrap() - 0.3).abs() < 0.01, "Main Out is how loud you hear Your mix");
        assert_eq!(g.by_name("lantern_audio.mic.stream").unwrap().muted, Some(true), "Main Out's stream mute silences the Stream mix mic");
    }

    #[test]
    fn extra_mutes_silence_only_their_mixes() {
        let mut m = Mixer::default();
        let muted = |m: &Mixer, ch: usize| (0..5).map(|mix| m.route_level(ch, mix).1).collect::<Vec<_>>();
        assert_eq!(muted(&m, 3), [false; 5]);
        for (quiet, want) in [
            ("1000", [true; 5]),
            ("0100", [false, true, false, false, false]),
            ("0010", [false, false, true, false, false]),
            ("0001", [false, false, false, true, true]),
        ] {
            m.quiet[3] = quiet.into();
            assert_eq!(muted(&m, 3), want, "{quiet}");
            assert_eq!(muted(&m, 4), [false; 5], "other channels aren't touched");
        }
        // "Mute stream" still silences everything other people hear.
        m.quiet[3] = "0000".into();
        m.stream_muted[3] = true;
        assert_eq!(muted(&m, 3), [false, true, true, true, true]);
    }

    #[test]
    fn main_out_muted_everywhere_leaves_nothing_audible() {
        let (mut p, mut m) = loaded("main-quiet");
        sync(&mut p, &m);
        // Someone muted the voice chat mic in the desktop's sound settings.
        let mic = parse(&p.dump().unwrap()).by_name(&pw_config::mix_mic_node(2)).unwrap().id;
        p.apply(&Change::Mute { id: mic, on: true }).unwrap();
        m.quiet[0] = "1000".into();
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        let muted = |name: &str| g.by_name(name).unwrap().muted == Some(true);
        assert!(muted(&format!("{PREFIX}listen.out")) && muted(&pw_config::mix_mic_node(1)));
        for (mix, name) in MIXES.iter().enumerate() {
            for (ch, ch_name) in CHANNELS.iter().enumerate().filter(|(ch, _)| m.routed(mix, ch + 1)) {
                assert!(muted(&format!("{PREFIX}route.{ch_name}.{name}.out")), "channel {ch} into {name}");
            }
        }
        // Your mix back by itself: voice chat stays silent.
        m.quiet[0] = "0011".into();
        m.stream_muted[0] = true;
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        let muted = |name: &str| g.by_name(name).unwrap().muted == Some(true);
        assert!(!muted(&format!("{PREFIX}listen.out")) && !muted(&format!("{PREFIX}route.music.you.out")));
        assert!(muted(&pw_config::mix_mic_node(1)) && muted(&format!("{PREFIX}route.mic.voicechat.out")) && muted(&format!("{PREFIX}route.mic.rec2.out")));
        m.stream_muted[0] = false;
        m.quiet[0] = "0000".into();
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        let muted = |name: &str| g.by_name(name).unwrap().muted == Some(true);
        assert!(!muted(&format!("{PREFIX}listen.out")) && !muted(&format!("{PREFIX}route.mic.voicechat.out")));
        assert!(muted(&pw_config::mix_mic_node(2)), "the desktop's own mute stays");
    }

    #[test]
    fn each_listening_device_keeps_its_own_level() {
        let mut s = SoundSaved { listen_on: Some("phones".into()), ..SoundSaved::default() };
        s.mixer.you[0] = 0.2;
        assert_eq!(s.follow_listening("phones"), None);
        // The headphones are unplugged and the speakers turned up.
        assert_eq!(s.follow_listening("speakers"), None, "nothing known of the speakers yet");
        s.mixer.you[0] = 0.9;
        // Until the window hears of it, the sound thread already knows.
        assert_eq!(s.listen().level(Some("phones"), 0.9), 0.2);
        assert_eq!(s.listen().level(Some("speakers"), 0.9), 0.9);
        assert_eq!(s.listen().level(Some("new"), 0.9), NEW_DEVICE_LEVEL, "never the speakers' level");
        assert_eq!(s.listen().level(Some("new"), 0.3), 0.3);
        assert_eq!(s.follow_listening("phones"), Some(0.2));
        assert_eq!(s.mixer.you[0], 0.2);
        assert_eq!(s.follow_listening("phones"), None);
        assert_eq!(s.follow_listening("speakers"), Some(0.9));
        assert_eq!(s.follow_listening("new headphones"), Some(NEW_DEVICE_LEVEL));
        assert_eq!(s.follow_listening("speakers"), Some(0.9));
        // Also one that is neither picked nor the last one: standing in for
        // it twice mustn't make it louder.
        s.follow_listening("earbuds");
        s.mixer.you[0] = 0.1;
        for i in 0..50 {
            s.follow_listening(&format!("other{i}"));
            s.mixer.you[0] = 0.4;
        }
        assert!(s.listen_levels.len() <= LEVELS_KEPT && s.listen_levels.contains_key("phones"));
        assert_eq!(s.listen().level(Some("earbuds"), 0.9), 0.1);
        let path = tmpdir("levels").join("sound.json");
        store(&path, &s).unwrap();
        assert_eq!(load(&path), s);
    }

    #[test]
    fn main_out_choices_from_before_the_finer_mutes_start_again() {
        let old = json!({ "knob": [2, 1, 0], "press": [1, 1, 0] });
        let m = Mixer::from_json(&old);
        assert_eq!((m.knob[0], m.press[0], m.knob[1], m.press[1]), (0, 0, 1, 1));
        let new = json!({ "knob": [2, 1, 0], "press": [1, 1, 0], "quiet": [] });
        let m = Mixer::from_json(&new);
        assert_eq!((m.knob[0], m.press[0]), (2, 1));
    }

    #[test]
    fn knob_order_and_locks_are_kept_and_odd_ones_cleaned() {
        let v = json!({ "deck": [3, 3, 12, "x", 0], "deckLock": [true, 5], "quiet": ["1000", "9", "0101"] });
        let m = Mixer::from_json(&v);
        assert_eq!(m.deck, [3, 0]);
        assert!(m.deck_lock[0] && !m.deck_lock[1]);
        assert_eq!(m.quiet[..3], ["1000", "0000", "0101"]);
        assert_eq!(Mixer::from_json(&m.to_json()), m);
        assert!(Mixer::from_json(&json!({ "deck": [] })).deck.is_empty(), "no knobs at all is a choice");
        assert_eq!(Mixer::from_json(&json!({})).deck.len(), 9);
    }

    #[test]
    fn louder_waits_until_the_mix_has_left_the_old_device() {
        let (mut p, mut m) = loaded("swap-louder");
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        let n = g.by_name(&format!("{PREFIX}listen.out")).unwrap().clone();
        let (old, new) = (n.sends_to[0].clone(), g.outputs().iter().map(|o| o.name.clone()).find(|o| *o != n.sends_to[0]).unwrap());
        m.you[0] = 0.2;
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        m.you[0] = 0.9;
        let raises = |c: &[Change]| c.iter().any(|c| matches!(c, Change::Level { id, .. } if *id == n.id));
        let mut c = plan(&g, &m, None, Some(&new));
        assert!(raises(&c));
        assert!(hold_raise(&g, &mut c, Some(&new)));
        assert!(!raises(&c) && c.iter().any(|c| matches!(c, Change::Target { id, .. } if *id == n.id)), "only the move");
        c.iter().for_each(|c| p.apply(c).unwrap());
        let g = parse(&p.dump().unwrap());
        let mut c = plan(&g, &m, None, Some(&new));
        assert!(!hold_raise(&g, &mut c, Some(&new)) && raises(&c), "then the level");
        // Picked away and picked again before it had moved: still held.
        let mut c = plan(&g, &m, None, Some("a_third_one"));
        assert!(hold_raise(&g, &mut c, Some("a_third_one")) && !raises(&c));
        // Quieter never waits.
        m.you[0] = 0.1;
        let mut c = plan(&g, &m, None, Some(&old));
        assert!(hold_raise(&g, &mut c, Some(&old)) && raises(&c));
    }

    #[test]
    fn quieter_comes_before_moving_to_another_listening_device() {
        let (mut p, mut m) = loaded("swap-order");
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        let other = g.outputs().iter().map(|n| n.name.clone()).find(|n| Some(n) != listening_device(&g, None).as_ref()).unwrap();
        m.you[0] = 0.2;
        let c = plan(&g, &m, g.my_mic().map(|n| n.name.as_str()), Some(&other));
        assert!(matches!(c[..], [Change::Level { .. }, Change::Target { .. }]), "{c:?}");
        m.you[0] = 0.95;
        let c = plan(&g, &m, g.my_mic().map(|n| n.name.as_str()), Some(&other));
        assert!(matches!(c[..], [Change::Target { .. }, Change::Level { .. }]), "{c:?}");
    }

    #[test]
    fn no_mic_means_the_mic_routes_hear_nothing() {
        let (mut p, m) = loaded("nomic");
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        let id = g.by_name("lantern_audio.route.mic.stream.in").unwrap().id;
        let c = plan(&g, &m, None, None);
        assert!(c.contains(&Change::Target { id, to: pw_config::no_mic_node() }), "{c:?}");
    }

    #[test]
    fn your_mix_is_never_fed_into_a_lantern_channel() {
        let (mut p, m) = loaded("loop");
        sync(&mut p, &m);
        let g = parse(&p.dump().unwrap());
        let id = g.by_name("lantern_audio.listen.out").unwrap().id;
        // As if the headphones went away and the default output took over.
        p.apply(&Change::Target { id, to: pw_config::channel_node(6) }).unwrap();
        let g = parse(&p.dump().unwrap());
        for listen in [None, Some("lantern_audio.channel.system")] {
            assert!(plan(&g, &m, None, listen).contains(&Change::Target { id, to: pw_config::off_node() }));
        }
    }

    #[test]
    fn apps_go_back_to_their_channel_once() {
        let (mut p, _) = loaded("apps");
        let mut apps = BTreeMap::new();
        apps.insert("Steam game".to_string(), 5usize);
        let mut moved = Vec::new();
        let g = parse(&p.dump().unwrap());
        let c = plan_apps(&g, &apps, None, &mut moved);
        assert_eq!(c.len(), 1);
        apply_all(&mut p, &c);
        let g = parse(&p.dump().unwrap());
        let game = g.apps().into_iter().find(|a| a.app == "Steam game").unwrap().clone();
        assert_eq!(app_channel(&game), Some(5));
        // Moved somewhere else by hand: left alone.
        p.apply(&Change::Target { id: game.id, to: "alsa_output.pci-0000_00_1f.3.analog-stereo".into() }).unwrap();
        let g = parse(&p.dump().unwrap());
        assert!(plan_apps(&g, &apps, None, &mut moved).is_empty());
    }

    #[test]
    fn an_app_move_not_made_is_planned_again() {
        let (mut p, _) = loaded("apps-retry");
        let mut apps = BTreeMap::new();
        apps.insert("Steam game".to_string(), 5usize);
        let mut moved = Vec::new();
        let g = parse(&p.dump().unwrap());
        let c = plan_apps(&g, &apps, None, &mut moved);
        assert_eq!(c.len(), 1);
        assert!(plan_apps(&g, &apps, None, &mut moved).is_empty(), "planned once");
        // PipeWire stopped answering before the move was made.
        retry_app_moves(&g, &c, &mut moved);
        assert_eq!(plan_apps(&g, &apps, None, &mut moved), c, "planned again next round");
    }

    /// The surround output: into the channel picked, whichever that is by
    /// then, and an app on it counts as in that channel.
    #[test]
    fn surround_plays_into_its_channel_and_its_apps_stay_on_it() {
        let conf = std::env::temp_dir().join(format!("lantern-surround-{}.conf", std::process::id()));
        let mut m = Mixer::default();
        assert!(!m.fx.surround && m.layout(None, None).surround.is_none());
        m.fx.surround = true;
        assert_eq!(m.layout(None, None).surround, Some(4), "Game, unless another is picked");
        pw_config::write_at(&conf, &m.layout(None, None)).unwrap();
        let mut p = Pretend::new(Some(conf.clone()));
        p.restart().unwrap();
        let go = |p: &mut Pretend, m: &Mixer| {
            let g = parse(&p.dump().unwrap());
            apply_all(p, &plan(&g, m, None, None));
            let g = parse(&p.dump().unwrap());
            assert!(plan(&g, m, None, None).is_empty(), "it settles");
            g.by_name(&format!("{}.out", pw_config::surround_route())).unwrap().sends_to.clone()
        };
        assert_eq!(go(&mut p, &m), [pw_config::channel_node(4)]);
        // Another channel: at once, with no restart.
        m.surround_to = 3;
        assert_eq!(go(&mut p, &m), [pw_config::channel_node(2)]);
        // That one is taken away: System, like its apps.
        m.gone[3] = true;
        assert_eq!((m.surround_channel(), go(&mut p, &m)), (Some(5), vec![pw_config::channel_node(5)]));
        m.gone = vec![false; 9];
        m.surround_to = 5;
        go(&mut p, &m);
        // A game that's put on it stays there, though it was on Game before.
        let game = parse(&p.dump().unwrap()).apps().iter().find(|a| a.app == "Steam game").unwrap().id;
        p.apply(&Change::Target { id: game, to: pw_config::surround_node() }).unwrap();
        let g = parse(&p.dump().unwrap());
        let a = g.nodes.iter().find(|n| n.id == game).unwrap();
        assert_eq!((app_channel(a), app_heard_in(a, &m)), (None, Some(4)));
        let apps = |c| BTreeMap::from([("Steam game".to_string(), c)]);
        assert!(plan_apps(&g, &apps(4), m.surround_channel(), &mut vec![]).is_empty());
        // One kept on another channel stays too, unless only the default
        // output put it there.
        assert!(plan_apps(&g, &apps(2), m.surround_channel(), &mut vec![]).is_empty());
        p.apply(&Change::Default(Some(pw_config::surround_node()))).unwrap();
        let g = parse(&p.dump().unwrap());
        assert!(plan_apps(&g, &apps(4), m.surround_channel(), &mut vec![]).is_empty());
        assert_eq!(plan_apps(&g, &apps(2), m.surround_channel(), &mut vec![]), [Change::Target { id: game, to: pw_config::channel_node(2) }]);
        // Not linked anywhere yet: it waits for the next look.
        let mut early = g.clone();
        early.nodes.iter_mut().find(|n| n.id == game).unwrap().sends_to.clear();
        let mut moved = vec![];
        assert!(plan_apps(&early, &apps(2), m.surround_channel(), &mut moved).is_empty() && !moved.contains(&g.nodes.iter().find(|n| n.id == game).unwrap().serial));
        // Its channel was added back and isn't loaded yet: another one.
        p.graph.nodes.retain(|n| n.name != pw_config::channel_node(4));
        assert_eq!(go(&mut p, &m), [pw_config::channel_node(5)]);
        let _ = std::fs::remove_file(&conf);
        // It comes back as saved, and an odd channel is left out.
        m.surround_to = 7;
        assert_eq!(Mixer::from_json(&m.to_json()), m);
        for odd in [0, 1, 9, 99] {
            assert_eq!(Mixer::from_json(&json!({ "surround": true, "surroundTo": odd })).surround_to, 5);
        }
    }

    #[test]
    fn a_new_app_that_gets_a_gone_apps_id_still_goes_to_its_channel() {
        let app = |id: u32, serial: u64, name: &str| {
            format!(
                r#"{{"id":{id},"type":"PipeWire:Interface:Node","info":{{"props":{{"node.name":"x","media.class":"Stream/Output/Audio","application.name":"{name}","object.serial":{serial}}}}}}}"#
            )
        };
        let mut apps = BTreeMap::new();
        apps.insert("Music player".to_string(), 2usize);
        let mut moved = Vec::new();
        // A game plays, and is handled (it has no channel of its own).
        let g = parse(&format!("[{}]", app(77, 1200, "Steam game")));
        assert_eq!(g.nodes[0].serial, 1200);
        assert!(plan_apps(&g, &apps, None, &mut moved).is_empty());
        // It stops, and the music player at once gets the same id: it's a
        // new app all the same, so it goes to its channel.
        let g = parse(&format!("[{}]", app(77, 1201, "Music player")));
        assert_eq!(plan_apps(&g, &apps, None, &mut moved), vec![Change::Target { id: 77, to: pw_config::channel_node(2) }]);
        // A PipeWire without serials falls back to the id.
        let g = parse(r#"[{"id":9,"type":"PipeWire:Interface:Node","info":{"props":{"node.name":"y"}}}]"#);
        assert_eq!(g.nodes[0].serial, 9);
    }

    #[test]
    fn an_app_is_the_same_one_at_every_start() {
        for (says, name) in [("TeamSpeak [264249]", "TeamSpeak"), ("TeamSpeak", "TeamSpeak"), ("Game [demo]", "Game [demo]"), ("Game []", "Game []"), ("[42]", "[42]"), (" [42]", " [42]"), ("Doom [2016] HD", "Doom [2016] HD"), ("", "")] {
            assert_eq!(app_name(says.into()), name);
        }
        // Two running at once: moved together, like any app with two sounds.
        let one = |id: u32, run: u32| format!(r#"{{"id":{id},"type":"PipeWire:Interface:Node","info":{{"props":{{"node.name":"x","media.class":"Stream/Output/Audio","application.name":"TeamSpeak [{run}]","object.serial":{id}}}}}}}"#);
        let g = parse(&format!("[{},{}]", one(7, 100), one(8, 200)));
        assert_eq!(g.apps().iter().map(|a| (a.id, a.app.as_str())).collect::<Vec<_>>(), [(7, "TeamSpeak"), (8, "TeamSpeak")]);
        let moved = plan_apps(&g, &[("TeamSpeak".to_string(), 2)].into(), None, &mut Default::default());
        assert_eq!(moved, [7, 8].map(|id| Change::Target { id, to: pw_config::channel_node(2) }));
    }

    #[test]
    fn sound_settings_save_and_odd_files_are_safe() {
        let d = tmpdir("store");
        let path = d.join("sound.json");
        assert_eq!(load(&path), SoundSaved::default());
        let mut s = SoundSaved::default();
        s.mixer.names[5] = "Games".into();
        s.mixer.routes[2] = "10001000".into();
        s.mixer.you[3] = 0.25;
        s.listen_on = Some("alsa_output.pci-0000_00_1f.3.analog-stereo".into());
        s.apps.insert("Steam game".into(), 5);
        s.default_outputs = true;
        s.previous_default = Some("alsa_output.pci-0000_00_1f.3.analog-stereo".into());
        s.mic_muted = true;
        s.keep_defaults = true;
        s.mic_lights = true;
        s.crossfade = true;
        store(&path, &s).unwrap();
        assert_eq!(load(&path), s);
        std::fs::write(&path, r#"{"mixer": {"names": ["", "x"], "routes": ["2", "11111111x"], "you": [9, -1, "a"]}, "listen_on": "a b", "apps": {"x": 0, "y": 99, "z": 3}, "default_outputs": "yes", "keep_defaults": 1}"#).unwrap();
        let l = load(&path);
        assert_eq!(l.mixer.names[0], "Main Out");
        assert_eq!(l.mixer.names[1], "x");
        assert_eq!(l.mixer.routes, Mixer::default().routes);
        assert_eq!((l.mixer.you[0], l.mixer.you[1]), (1.0, 0.0));
        assert_eq!(l.listen_on, None);
        assert_eq!(l.apps.len(), 1);
        assert!(!l.default_outputs && !l.keep_defaults && !l.mic_lights);
    }

    #[test]
    fn channel_colours_links_and_knob_and_press_choices_are_kept() {
        // An older file has none of them: today's defaults.
        let old = serde_json::json!({ "names": ["Main Out", "Mic", "Chat"], "routes": ["01111111"], "you": [0.5] });
        let m = Mixer::from_json(&old);
        let d = Mixer::default();
        assert_eq!((&m.colors, &m.linked, &m.knob, &m.press), (&d.colors, &d.linked, &d.knob, &d.press));
        assert_eq!(d.colors, (0..9).collect::<Vec<u8>>());
        assert!(d.linked.iter().all(|l| *l));
        assert_eq!((d.knob[3], d.press[5]), (1, 1));
        // A newer one keeps them, and they come back as they went.
        let mut n = Mixer::default();
        n.colors[4] = 6;
        n.linked[2] = false;
        n.knob[0] = 2;
        n.press[7] = 2;
        let back = Mixer::from_json(&n.to_json());
        assert_eq!(back, n);
        let j = n.to_json();
        assert_eq!((j["colors"][4].as_u64(), j["linked"][2].as_bool(), j["knob"][0].as_u64(), j["press"][7].as_u64()), (Some(6), Some(false), Some(2), Some(2)));
    }

    #[test]
    fn colour_and_choice_numbers_out_of_range_keep_the_default() {
        let v = serde_json::json!({
            "colors": [9, 8, -1, 2.5, "3", null, 255, 0, 100000, 4],
            "linked": [false, 1, "no", null, true],
            // Main Out has three choices for each, the others six.
            "quiet": [],
            "knob": [3, 2, 6, 1, -1, 5],
            "press": [3, 2, 6, 1, 1.0, 5],
        });
        let m = Mixer::from_json(&v);
        let d = Mixer::default();
        assert_eq!(m.colors, vec![d.colors[0], 8, d.colors[2], d.colors[3], d.colors[4], d.colors[5], d.colors[6], 0, d.colors[8]], "ten given, nine read");
        assert_eq!(m.linked, vec![false, true, true, true, true, true, true, true, true]);
        assert_eq!(m.knob, vec![d.knob[0], 2, d.knob[2], 1, d.knob[4], 5, 0, 0, 0]);
        assert_eq!(m.press, vec![d.press[0], 2, d.press[2], 1, d.press[4], 5, 0, 0, 0]);
    }

    #[test]
    fn channel_names_lose_invisible_characters() {
        assert_eq!(clean_name("  Game\u{200B}s  ").as_deref(), Some("Games"));
        assert_eq!(clean_name("\u{202E}tahC").as_deref(), Some("tahC"), "no reversed text");
        assert_eq!(clean_name("Music\u{FFFD}").as_deref(), Some("Music"), "half an emoji is dropped");
        assert_eq!(clean_name("\u{200B}\u{2060} \u{FEFF}"), None, "nothing left is refused");
        assert_eq!(clean_name("Two\nlines"), None);
        assert_eq!(clean_name(&"x".repeat(25)), None);
        assert_eq!(clean_name("🎮 Game").as_deref(), Some("🎮 Game"));
        let m = Mixer::from_json(&serde_json::json!({ "names": ["Main Out", "\u{200B}", "Ch\u{202E}at"] }));
        assert_eq!((m.names[1].as_str(), m.names[2].as_str()), ("Mic", "Chat"));
    }

    #[test]
    fn with_two_mics_the_picked_one_goes_into_the_mixer() {
        let mic = |id: u32, name: &str| Node { id, name: format!("alsa_input.usb-BEACN_Mic_{name}-00.mono-fallback"), class: "Audio/Source".into(), ..Node::default() };
        let mut g = Graph { nodes: vec![mic(1, "A"), mic(2, "B")], ..Graph::default() };
        let name = |g: &Graph| g.my_mic().map(|n| n.id);
        assert_eq!(name(&g), Some(1));
        g.mic_pick = Some(g.nodes[1].name.clone());
        assert_eq!(name(&g), Some(2));
        g.nodes.pop();
        assert_eq!(name(&g), None, "unplugged: the other one doesn't go live by itself");
        g.nodes.push(Node { name: "alsa_input.usb-BEACN_Mic_B-00.pro-input-0".into(), ..mic(9, "B") });
        assert_eq!(name(&g), Some(9), "back, even with another sound setup");
        g.mic_pick = Some("alsa_input.pci-0000.analog-stereo".into());
        g.nodes.push(Node { id: 3, name: "alsa_input.pci-0000.analog-stereo".into(), class: "Audio/Source".into(), ..Node::default() });
        assert_eq!(name(&g), Some(3), "any other mic can be picked too");
        g.nodes.clear();
        assert_eq!(name(&g), None);
        // And it's remembered.
        let d = tmpdir("mic-pick");
        let saved = SoundSaved { mic_level_lock: true, mic_levels: [(mic_code("x"), 0.5)].into(), sort_apps: true, apps_left: vec!["mumble".into()], mic_from: Some("alsa_input.usb-BEACN_Mic_B-00.mono-fallback".into()), ..SoundSaved::default() };
        store(&d.join("sound.json"), &saved).unwrap();
        assert_eq!(load(&d.join("sound.json")).mic_from, saved.mic_from);
        let back = load(&d.join("sound.json"));
        assert_eq!((back.mic_level_lock, back.sort_apps, back.apps_left, back.mic_levels), (true, true, saved.apps_left, saved.mic_levels));
    }

    #[test]
    fn an_input_plays_into_a_channel_until_its_unplugged_or_the_channel_goes() {
        let card = "alsa_input.usb-Capture_Card-00.analog-stereo";
        let (mut p, m) = loaded("inputs");
        sync(&mut p, &m);
        let mut s = SoundSaved { inputs: vec![(card.into(), 6)], ..SoundSaved::default() };
        let g = parse(&p.dump().unwrap());
        assert_eq!(inputs(&g).iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), [card], "not the mixer's mic, the second port or our own");
        let route = |p: &mut Pretend, s: &SoundSaved| {
            let g = parse(&p.dump().unwrap());
            let c = plan_port(&g, &s.port_routes(&g));
            apply_all(p, &c);
            let g = parse(&p.dump().unwrap());
            assert!(plan_port(&g, &s.port_routes(&g)).is_empty());
            let from = g.nodes.iter().find(|n| n.sends_to.contains(&"lantern_audio.input1.in".to_string())).map(|n| n.name.clone());
            (from.unwrap(), g.by_name("lantern_audio.input1.out").unwrap().sends_to[0].clone())
        };
        let (parked, on) = ((pw_config::no_mic_node(), pw_config::off_node()), (card.to_string(), pw_config::channel_node(6)));
        assert_eq!(route(&mut p, &s), on);
        s.mixer.gone[7] = true;
        assert_eq!(route(&mut p, &s), parked);
        s.mixer.gone[7] = false;
        assert_eq!(route(&mut p, &s), on);
        p.graph.nodes.retain(|n| n.name != card);
        assert_eq!(route(&mut p, &s), parked, "unplugged");
        s.inputs = vec![("alsa_input.usb-Beacn_Studio_LA0001-00.mono-fallback".into(), 6)];
        assert_eq!(route(&mut p, &s), parked, "the Mic channel has that one");
    }

    #[test]
    fn a_bleep_covers_the_mic_wherever_its_heard() {
        let mut m = Mixer::default();
        assert_eq!(m.mic_heard_in(), [1, 2, 3]);
        m.quiet[1] = "0100".into();
        assert_eq!(m.mic_heard_in(), [2, 3]);
        let before = m.route_level(1, 0);
        m.hush_mic();
        assert!(m.mic_heard_in().is_empty() && m.route_level(1, 0) == before, "your own mix stays as it was");
        m = Mixer::default();
        m.stream_muted[1] = true;
        assert!(m.mic_heard_in().is_empty());
    }

    #[test]
    fn a_big_change_reaches_the_persons_ears_in_small_steps() {
        let (mut p, mut m) = loaded("climb");
        m.quiet[0] = "1000".into();
        (m.you[3], m.you[4], m.you[5]) = (0.2, 0.9, 0.5);
        m.routes[0] = "01101111".into(); // Browser isn't in Your mix
        sync(&mut p, &m);
        let level = |p: &mut Pretend, n: &str| {
            let g = parse(&p.dump().unwrap());
            let n = g.by_name(n).unwrap();
            if n.muted == Some(true) || n.sends_to == [pw_config::off_node()] { 0.0 } else { n.level.unwrap() }
        };
        // Main Out comes back, Music goes up, Browser gets ticked, Game goes down.
        m.quiet[0] = "0000".into();
        (m.you[3], m.you[5]) = (0.6, 0.3);
        m.routes[0] = "01111111".into();
        let watch = ["listen.out", "route.music.you.out", "route.browser.you.out", "route.game.you.out", "route.system.you.out"].map(|n| format!("{PREFIX}{n}"));
        let mut was: Vec<f32> = watch.iter().map(|n| level(&mut p, n)).collect();
        assert_eq!((was[0], was[2]), (0.0, 0.0));
        let mut silent = vec!["system".to_string()];
        // With Main Out muted, what goes into Your mix is muted too, so where
        // System ends up is read from a mixer that was never muted.
        let system = {
            let (mut q, _) = loaded("climb-end");
            sync(&mut q, &m);
            level(&mut q, &watch[4])
        };
        for turn in 0..60 {
            let g = parse(&p.dump().unwrap());
            let mic = g.my_mic().map(|n| n.name.clone());
            let mut c = plan(&g, &m, mic.as_deref(), listening_device(&g, None).as_deref());
            let more = climb(&g, &mut c, &std::mem::take(&mut silent), &[], false);
            quieter_first(&g, &mut c);
            // Nothing is ever heard louder than a step more, not even
            // between two changes.
            for x in &c {
                p.apply(x).unwrap();
                for (i, n) in watch.iter().enumerate() {
                    assert!(level(&mut p, n) <= was[i] + RISE + 0.001, "{n} {} to {}", was[i], level(&mut p, n));
                }
            }
            was = watch.iter().map(|n| level(&mut p, n)).collect();
            if turn == 0 {
                assert!(was[4] < 0.06 && system > 0.4, "System starts again from silence");
            }
            if !more {
                break;
            }
        }
        let want = [m.you[0], 0.6, 0.9, 0.3, system];
        assert!(was.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.01), "{was:?}");
        assert!(sync(&mut p, &m).is_empty());
    }

    #[test]
    fn a_fader_waits_down_until_the_sound_is_linked_again() {
        let (mut p, m) = loaded("unfed");
        sync(&mut p, &m);
        let mut g = parse(&p.dump().unwrap());
        let (id, end) = (g.by_name("lantern_audio.route.chat.you.out").unwrap().id, "lantern_audio.route.chat.you.in");
        for n in &mut g.nodes {
            n.sends_to.retain(|t| t != end);
            if n.id == id {
                n.level = Some(0.05);
            }
        }
        let mut c = vec![Change::Level { id, level: 0.55 }];
        let back = ["chat".to_string()];
        assert!(climb(&g, &mut c, &[], &back, false) && c.is_empty(), "it stays at the first step: {c:?}");
        // One that was only cut by hand, or is moving, keeps its level.
        let mut cut = g.clone();
        cut.nodes.iter_mut().find(|n| n.id == id).unwrap().level = Some(0.55);
        assert!(!climb(&cut, &mut Vec::new(), &[], &[], false));
        let mut c = Vec::new();
        assert!(climb(&cut, &mut c, &[], &back, false) && c == [Change::Level { id, level: RISE }]);
        g.nodes.iter_mut().find(|n| n.name == pw_config::channel_node(1)).unwrap().sends_to.push(end.into());
        let mut c = vec![Change::Level { id, level: 0.55 }];
        assert!(climb(&g, &mut c, &[], &back, false) && c == [Change::Level { id, level: RISE * 2.0 }], "{c:?}");
        let route = g.by_name(end).unwrap().id;
        assert_eq!((both_ends(&g, id), both_ends(&g, route), both_ends(&g, 9999)), (vec![route, id], vec![route, id], vec![9999]));
    }

    #[test]
    fn the_stream_comes_back_in_steps_too_when_its_limiter_is_lost() {
        let (mut p, m) = loaded("streamback");
        sync(&mut p, &m);
        let name = |ch: &str, mix: &str| format!("{PREFIX}route.{ch}.{mix}.out");
        let g = parse(&p.dump().unwrap());
        let mut c = Vec::new();
        assert!(!climb(&g, &mut c, &["stream".into()], &[], false) && c.is_empty(), "only when it's for everyone");
        // Between two links it keeps its level, unless its lane broke.
        let mut hole = g.clone();
        let route = hole.nodes.iter_mut().find(|n| n.name == name("music", "stream")).unwrap();
        route.sends_to.clear();
        let id = route.id;
        let again = Change::Target { id, to: pw_config::mix_node(1) };
        let mut c = vec![again.clone()];
        assert!(!climb(&hole, &mut c, &[], &[], true) && c == [again.clone()], "{c:?}");
        assert!(climb(&hole, &mut c, &[], &["stream".into()], true) && c == [again, Change::Level { id, level: RISE }], "{c:?}");
        let mut silent = vec!["stream".to_string(), "music".to_string()];
        for turn in 0..30 {
            let g = parse(&p.dump().unwrap());
            let mut c = plan(&g, &m, g.my_mic().map(|n| n.name.clone()).as_deref(), listening_device(&g, None).as_deref());
            let more = climb(&g, &mut c, &std::mem::take(&mut silent), &[], true);
            for x in &c {
                p.apply(x).unwrap();
            }
            let g = parse(&p.dump().unwrap());
            let level = |ch: &str, mix: &str| g.by_name(&name(ch, mix)).unwrap().level.unwrap();
            if turn == 0 {
                assert!(more && close(Some(level("chat", "stream")), 0.05) && close(Some(level("music", "stream")), 0.05) && close(Some(level("music", "you")), 0.05));
                assert!(close(Some(level("chat", "you")), 0.55), "Your mix never went through the limiter");
            }
            assert!(close(Some(level("mic", "stream")), 0.82), "a voice doesn't fade in");
            if !more {
                break;
            }
        }
        assert!(sync(&mut p, &m).is_empty());
    }

    #[test]
    fn a_new_person_starts_with_the_basics_and_so_does_an_unused_old_mixer() {
        let dir = std::env::temp_dir().join(format!("lantern-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, conf) = (dir.join("sound.json"), dir.join("devices.conf"));
        let here = |m: &Mixer| m.order.iter().filter(|c| !m.gone[usize::from(**c)] && !m.hidden[usize::from(**c)]).map(|c| m.names[usize::from(*c)].clone()).collect::<Vec<_>>();
        let new = load_or_new(&file, Some(&conf));
        assert!(new.sort_apps, "a new person's apps are sorted");
        let new = new.mixer;
        assert_eq!(here(&new), ["Main Out", "System", "Mic", "Game"]);
        assert_eq!(new.deck[..4], [0, 6, 1, 5], "the four knobs of a Mix");
        // A mixer from before: knobs never sorted go along with the row, in
        // its setups too, but only once.
        let unsorted = json!([0, 1, 2, 3, 4, 5, 6, 7, 8]);
        let mut old = json!({ "mixer": { "deck": unsorted, "order": [0, 6, 1, 2, 5], "hidden": [false, false, true, true, true, false, false, true, true] }, "setups": { "list": [{ "name": "A", "mixer": { "deck": unsorted } }, { "name": "B", "mixer": { "deck": [3, 0] } }] } });
        std::fs::write(&file, old.to_string()).unwrap();
        let mut now = load(&file);
        assert_eq!(now.mixer.deck, [0, 6, 1, 5, 2, 3, 4, 7, 8], "the ones that show come first");
        assert!(!now.sort_apps, "an older setup stays as it was");
        let whole = now.mixer.clone();
        assert_eq!(now.setups.switch("B", &whole).unwrap().deck, [3, 0], "sorted by hand stays");
        assert_eq!(now.setups.switch("A", &whole).unwrap().deck, whole.deck);
        old["knobs_follow"] = json!(true);
        std::fs::write(&file, old.to_string()).unwrap();
        assert!(load(&file).mixer.deck.into_iter().eq(0..9), "put that way by hand since");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(Mixer::from_json(&new.to_json()), new);
        // Sound devices of ours but no settings: nobody knows what was used.
        std::fs::write(&conf, "").unwrap();
        assert_eq!(here(&load_or_new(&file, Some(&conf)).mixer).len(), 9);
        std::fs::remove_file(&conf).unwrap();
        std::fs::write(&file, r#"{"mixer":{"names":["Main Out"]}}"#).unwrap();
        assert_eq!(here(&load_or_new(&file, Some(&conf)).mixer), ["Main Out", "System", "Mic", "Game"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_order_always_has_every_channel_once() {
        let o = |v: Value| Mixer::from_json(&json!({ "order": v })).order;
        assert_eq!(o(json!([0, 5, 1, 6, 2, 3, 4, 7, 8])), [0, 5, 1, 6, 2, 3, 4, 7, 8]);
        assert_eq!(o(json!([5, 5, 0, 99, "x", -1, 3])), [0, 5, 3, 6, 1, 2, 4, 7, 8]);
        assert_eq!(o(json!("no")), Mixer::default().order);
    }

    #[test]
    fn a_way_used_once_is_kept_over_a_restart_but_not_for_a_gone_channel() {
        let d = std::env::temp_dir().join(format!("lantern-ways-{}", std::process::id()));
        let file = d.join("sound.json");
        let mut s = SoundSaved::default();
        assert!(!s.keep_ways() && s.ways().is_empty(), "nothing for someone who uses none");
        (s.mixer.fx.ch[3].gate, s.mixer.fx.limit) = (true, true);
        assert!(s.keep_ways() && !s.keep_ways());
        s.mixer.fx = Default::default();
        store(&file, &s).unwrap();
        let mut s = load(&file);
        assert_eq!(s.ways(), ["music", "stream"]);
        s.mixer.gone[3] = true;
        assert_eq!(s.ways(), ["stream"]);
        std::fs::write(&file, r#"{"fx_kept":["mic","x",7,"game"]}"#).unwrap();
        assert_eq!(load(&file).ways(), ["game"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_channel_taken_away_leaves_its_apps_to_another_one() {
        let mut s = SoundSaved::default();
        assert_eq!(s.stand_in(), Some(5));
        s.mixer.gone[6] = true;
        assert_eq!(s.stand_in(), Some(1));
        s.mixer.hidden[2] = true;
        assert_eq!(s.stand_in(), Some(2), "one that shows comes first");
        s.mixer.gone = [false, false, true, true, true, true, true, true, true].into();
        assert_eq!(s.stand_in(), None);
    }

    #[test]
    fn channels_taken_away_are_silent_and_saved() {
        let m = Mixer::from_json(&json!({ "gone": [true, true, false, true, "x", false, false, false, true] }));
        assert_eq!(m.gone, [false, false, false, true, false, false, false, false, true], "never Main Out or Mic");
        assert_eq!(Mixer::from_json(&m.to_json()), m);
        assert!((0..5).all(|mix| m.route_level(3, mix).1) && !m.route_level(4, 1).1);
        assert_eq!(m.layout(None, None).gone, [false, false, true, false, false, false, false, true]);
        let mut fx = m.clone();
        fx.fx.ch[3].gate = true;
        assert!(fx.fx.any() && !fx.in_use().fx.any());
        let s = SoundSaved { inputs: read_inputs(&json!([["a b", 2], ["mic.one", 2], ["mic.two", 2], ["mic.one", 3], ["mic.two", 9], ["mic.two", 7], ["mic.three", 4]])), ..SoundSaved::default() };
        assert_eq!(s.inputs, [("mic.one".to_string(), 2), ("mic.two".to_string(), 7)]);
    }

    #[test]
    fn mutes_fade_except_the_mics() {
        let (mut p, mut m) = loaded("fades");
        sync(&mut p, &m);
        let look = |p: &mut Pretend, m: &Mixer| {
            let g = parse(&p.dump().unwrap());
            let mut c = plan(&g, m, g.my_mic().map(|n| n.name.clone()).as_deref(), listening_device(&g, None).as_deref());
            let f = fades(&g, &mut c);
            (g, c, f)
        };
        (m.you_muted[3], m.stream_muted[1], m.stream[3]) = (true, true, 0.2);
        let (g, c, f) = look(&mut p, &m);
        let id = |n: &str| g.by_name(n).unwrap().id;
        assert_eq!(f, [Fade { id: id("lantern_audio.route.music.you.out"), mute: true, from: 0.66, to: 0.66 }]);
        let mic = id("lantern_audio.route.mic.stream.out");
        assert!(c.contains(&Change::Mute { id: mic, on: true }), "the mic goes at once");
        assert!(p.fade(&f).is_empty());
        apply_all(&mut p, &c);
        let (_, c, f) = look(&mut p, &m);
        assert!(c.is_empty() && f.is_empty(), "nothing left to do: {c:?} {f:?}");
        // Back, at another level: never louder than that on the way.
        (m.you_muted[3], m.you[3]) = (false, 0.4);
        let (_, c, f) = look(&mut p, &m);
        assert!(c.iter().all(|c| !matches!(c, Change::Level { id: i, .. } if *i == id("lantern_audio.route.music.you.out"))));
        let steps = f[0].steps();
        let at = steps.iter().position(|c| matches!(c, Change::Mute { on: false, .. })).unwrap();
        assert!(matches!(steps[at - 1], Change::Level { level, .. } if level < 0.07));
        assert!(steps.iter().all(|c| !matches!(c, Change::Level { level, .. } if *level > 0.4)));
        // A level that can't be set: a mute still mutes, an unmute doesn't
        // go on.
        let bad = |mute| {
            let mut done = Vec::new();
            let f = Fade { id: 1, mute, from: 1.0, to: 0.5 };
            assert!(!f.run(|c| if matches!(c, Change::Level { .. }) { Err("no".into()) } else { done.push(c.clone()); Ok(()) }, Duration::ZERO));
            done
        };
        assert_eq!((bad(true), bad(false)), (vec![Change::Mute { id: 1, on: true }], vec![]));
        // Another channel changing first doesn't hide its new level: it comes
        // back at that one, not at the old louder one.
        (m.you_muted[3], m.you[2]) = (true, 0.1);
        let c = look(&mut p, &m).1;
        apply_all(&mut p, &c);
        let f = look(&mut p, &m).2;
        p.fade(&f);
        (m.you_muted[3], m.you[3], m.you[2]) = (false, 0.0, 0.3);
        let f = look(&mut p, &m).2;
        assert_eq!(f.iter().map(|f| (f.id, f.to)).collect::<Vec<_>>(), [(id("lantern_audio.route.music.you.out"), 0.0)]);
        // Muting everything at once is instant.
        m.quiet = vec!["1000".into(); 9];
        assert!(look(&mut p, &m).2.is_empty());
    }

    #[test]
    fn an_update_keeps_your_mix_where_it_played() {
        let dir = std::env::temp_dir().join(format!("lantern-old-sound-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sound.json");
        std::fs::write(&path, r#"{"listen_level_of":"alsa_output.beacn","previous_default":"alsa_output.screen"}"#).unwrap();
        assert_eq!(load(&path).usual(), Some("alsa_output.beacn"));
        std::fs::write(&path, r#"{"listen_level_of":"alsa_output.beacn","usual_output":"alsa_output.headset"}"#).unwrap();
        assert_eq!(load(&path).usual(), Some("alsa_output.headset"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn a_part_left_out_the_second_time_stays_known() {
        let first = r#"[{"id":5,"type":"PipeWire:Interface:Node","info":{"state":"idle","props":{"node.name":"a"}}},{"id":6,"type":"PipeWire:Interface:Node","info":{"props":{"node.name":"gone"}}},{"id":7,"type":"PipeWire:Interface:Node","info":{"props":{"node.name":"old"}}}]"#;
        let then = r#"[{"id":5,"type":"PipeWire:Interface:Node","info":{"state":"running"}},{"id":6,"info":null},{"id":7,"type":"PipeWire:Interface:Link","info":{"state":"active"}}]"#;
        let all = objects(&format!("{first}\n{then}")).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0]["info"], json!({"state": "running", "props": {"node.name": "a"}}));
        assert_eq!(all[1]["info"], json!({"state": "active"}), "another object under the same number starts afresh");
    }
    #[test]
    fn a_default_picked_since_is_never_put_back() {
        let (ours, before) = (pw_config::mix_mic_node(2), Some("alsa_input.webcam"));
        assert!(put_default_back(Some(&ours), before) && put_default_back(Some(&ours), None) && put_default_back(None, before));
        assert!(put_default_back(before, before), "read a moment ago, before ours was set");
        assert!(!put_default_back(Some("alsa_input.headset"), before) && !put_default_back(Some("alsa_input.headset"), None));
    }

    #[test]
    fn a_crossfade_goes_down_first_and_never_jumps_up() {
        let from = Mixer::default();
        let mut to = Mixer::default();
        to.you[2] = 0.95; // Chat louder for you
        to.stream[3] = 0.1; // Music quieter on stream
        to.you_muted[4] = true; // Browser muted for you
        to.you_muted[1] = false; // the Mic heard by you now
        to.routes[0] = "11011111".into(); // the Mic into Your mix, Music out
        to.quiet[5] = "1000".into(); // Game muted everywhere
        to.you[0] = 0.1; // (Main Out's level isn't the setup's)
        let steps = crossfade(&from, &to);
        assert_eq!(steps.last(), Some(&to));
        assert!(steps.len() >= CROSSFADE_DOWN + CROSSFADE_UP + 1 && steps.len() < 30, "{}", steps.len());
        // Mutes and ticks stay as they were while things go down, but the
        // mic's: it's never faded, so it's heard at once.
        let down = &steps[..CROSSFADE_DOWN];
        let but_mic = |m: &Mixer| {
            let mut m = m.clone();
            m.you_muted[1] = false;
            m.routes.iter_mut().for_each(|r| r.replace_range(..1, "1"));
            (m.you_muted, m.routes)
        };
        assert!(down.iter().all(|m| but_mic(m) == but_mic(&from) && m.quiet == from.quiet));
        assert!(down.iter().all(|m| !m.you_muted[1] && m.routed(0, 1) && m.you[1] == to.you[1]), "the mic as the new setup has it");
        let bottom = &down[CROSSFADE_DOWN - 1];
        assert_eq!((bottom.you[4], bottom.you[3], bottom.stream[3], bottom.you[5], bottom.stream[5]), (0.0, 0.0, 0.1, 0.0, 0.0));
        assert!(down.windows(2).all(|w| (0..9).all(|i| w[1].you[i] <= w[0].you[i] && w[1].stream[i] <= w[0].stream[i])), "only down");
        assert_eq!(bottom.you[0], from.you[0], "Main Out's listening level is left alone");
        // Then up: Chat from where it was.
        let up = &steps[CROSSFADE_DOWN..];
        assert_eq!(up[0].you[2], from.you[2]);
        assert!(up.iter().all(|m| m.you_muted == to.you_muted && m.routes == to.routes));
        for w in steps.windows(2) {
            for i in 0..9 {
                // (A fader that isn't heard may go back to its place at once.)
                let silent = w[1].is_quiet(i, 0);
                assert!(w[1].you[i] <= w[0].you[i] + RISE + 1e-4 || silent || !w[1].routed(0, i) || w[1].you_muted[i], "you {i}");
                assert!(w[1].stream[i] <= w[0].stream[i] + RISE + 1e-4 || silent || w[1].stream_muted[i], "stream {i}");
            }
        }
        // Nothing to do: only the setup itself.
        assert_eq!(crossfade(&from, &from), [from.clone()]);
        // Only quieter: down, then there.
        let mut q = from.clone();
        q.you[3] = 0.2;
        assert_eq!(crossfade(&from, &q).len(), CROSSFADE_DOWN + 1);
    }

    #[test]
    fn a_crossfade_never_jumps_up_in_voice_chat_or_the_recordings() {
        let (mut p, from) = loaded("crossfade_every_mix");
        let mut from = from;
        // Music into voice chat only (not the Stream mix), at a low Stream
        // level; Game muted only in voice chat; Browser into the Stream mix
        // only; System into the second recording only, muted for recordings.
        from.routes = vec!["01111111".into(), "11001100".into(), "10100000".into(), "11011100".into(), "00000100".into()];
        from.stream[3] = 0.1;
        from.quiet[5] = "0010".into();
        from.quiet[6] = "0001".into();
        sync(&mut p, &from);
        let mut to = from.clone();
        to.stream[3] = 0.9; // louder where only voice chat hears it
        to.quiet[5] = "0000".into(); // back into voice chat
        to.quiet[6] = "0000".into(); // back into the recordings
        to.routes[1] = "11000100".into(); // Browser out of the Stream mix...
        to.routes[2] = "10110000".into(); // ...and into voice chat
        to.stream[4] = 0.8;
        // How loud each way into every mix is heard, and the Stream mix's mic.
        let heard = |p: &mut Pretend| -> Vec<(String, f32)> {
            let g = parse(&p.dump().unwrap());
            let mut ways: Vec<String> = MIXES.iter().flat_map(|mix| CHANNELS.iter().skip(1).map(move |ch| format!("{PREFIX}route.{ch}.{mix}.out"))).collect();
            ways.push(pw_config::mix_mic_node(1));
            ways.into_iter()
                .map(|name| {
                    let l = g.by_name(&name).filter(|n| n.muted == Some(false) && (n.sends_to.is_empty() || n.sends_to.iter().any(|t| *t != pw_config::off_node()))).and_then(|n| n.level).unwrap_or(0.0);
                    (name, l)
                })
                .collect()
        };
        let mut was = heard(&mut p);
        for m in crossfade(&from, &to) {
            sync(&mut p, &m);
            let now = heard(&mut p);
            for ((name, a), (_, b)) in was.iter().zip(&now) {
                assert!(*b <= a + RISE + 1e-3, "{name} went from {a} to {b}");
            }
            was = now;
        }
        assert!(sync(&mut p, &to).is_empty(), "it ends on the new setup");
    }

    #[test]
    fn a_crossfade_planned_again_at_every_step_still_gets_there_without_jumping() {
        // While the person keeps dragging a fader, each step is planned
        // again from where the mixer is: the rest still goes down and comes
        // up, a step at a time.
        let from = Mixer::default();
        let mut to = from.clone();
        to.you[2] = 0.95; // Chat louder for you
        to.stream[3] = 0.1; // Music quieter on stream
        to.routes[0] = "11011111".into(); // Music out of Your mix
        let mut now = from.clone();
        let (mut done, mut steps) = (0, 0);
        let mut drag = 0.2f32;
        while now != to {
            let (plan, down) = crossfade_on(&now, &to, done);
            let next = plan[0].clone();
            for i in 0..9 {
                assert!(next.you[i] <= now.you[i] + RISE + 1e-4 || !next.routed(0, i), "you {i}: {} to {}", now.you[i], next.you[i]);
                assert!(next.stream[i] <= now.stream[i] + RISE + 1e-4, "stream {i}");
            }
            done += usize::from(down > 0);
            now = next;
            // The dragged fader (Browser, for you) moves every step, and
            // the setup keeps it where it was put.
            drag = (drag + 0.01).min(0.6);
            now.you[4] = drag;
            to.you[4] = drag;
            steps += 1;
            assert!(steps < 40, "stuck: chat {} music {}", now.you[2], now.stream[3]);
        }
        assert!(done <= CROSSFADE_DOWN, "down no longer than a whole crossfade's: {done}");
        // A plan from the start is as it always was.
        assert_eq!(crossfade_on(&from, &to, 0).0, crossfade(&from, &to));
    }

    #[test]
    fn a_crossfade_taking_a_channel_out_of_one_mix_leaves_it_heard_in_the_others() {
        let (mut p, from) = loaded("crossfade_fewer_mixes");
        let mut from = from;
        // Music in the Stream mix and voice chat; the new setup takes it
        // out of voice chat and turns it down a little.
        from.routes[1].replace_range(2..3, "1");
        from.routes[2].replace_range(2..3, "1");
        from.stream[3] = 0.6;
        sync(&mut p, &from);
        let mut to = from.clone();
        to.routes[2].replace_range(2..3, "0");
        to.stream[3] = 0.5;
        let steps = crossfade(&from, &to);
        assert!(steps.iter().all(|m| m.stream[3] >= 0.5 - 1e-4), "never out of the stream for a moment: {:?}", steps.iter().map(|m| m.stream[3]).collect::<Vec<_>>());
        // And it's still never louder at once anywhere.
        let stream = format!("{PREFIX}route.{}.{}.out", CHANNELS[2], MIXES[1]);
        let level = |p: &mut Pretend| parse(&p.dump().unwrap()).by_name(&stream).and_then(|n| n.level).unwrap_or(0.0);
        let mut was = level(&mut p);
        for m in &steps {
            sync(&mut p, m);
            let now = level(&mut p);
            assert!(now <= was + RISE + 1e-3 && now >= 0.5 - 1e-3, "{was} to {now}");
            was = now;
        }
        // Into a mix it wasn't in: from silence there, as before.
        let mut into = from.clone();
        into.routes[3].replace_range(2..3, "1");
        assert!(crossfade(&from, &into).iter().any(|m| m.stream[3] == 0.0));
    }

    #[test]
    fn a_crossfade_never_fades_the_mic() {
        let from = Mixer::default();
        let mut to = from.clone();
        to.routes[1].replace_range(..1, "0"); // the mic off the Stream mix
        to.stream[1] = 0.3;
        to.you[3] = 0.1; // and something else to fade
        let steps = crossfade(&from, &to);
        assert!(steps.len() > 1);
        assert!(steps.iter().all(|m| !m.routed(1, 1) && m.stream[1] == 0.3), "off the stream at the first step");
        // Coming back is at once too: it never fades in.
        let back = crossfade(&to, &from);
        assert!(back.len() > 1 && back.iter().all(|m| m.routed(1, 1) && m.stream[1] == from.stream[1]));
        // Only the mic changes: no crossfade at all.
        let mut mic = from.clone();
        mic.you_muted[1] = false;
        mic.you[1] = 1.0;
        assert_eq!(crossfade(&from, &mic), [mic.clone()]);
        // A setup with Main Out muted everywhere (say "BRB"): the mic is out
        // of voice chat, the recordings and the stream from the first step.
        let mut brb = from.clone();
        brb.quiet[0] = "1000".into();
        brb.you[3] = 0.1;
        let steps = crossfade(&from, &brb);
        assert!(steps.len() > 1);
        for mix in 1..MIXES.len() {
            assert!(steps.iter().all(|m| m.route_level(1, mix).1 || !m.routed(mix, 1)), "the mic in mix {mix} at once");
        }
        let mut quiet_stream = from.clone();
        quiet_stream.stream_muted[0] = true;
        quiet_stream.you[3] = 0.1;
        assert!(crossfade(&from, &quiet_stream).iter().all(|m| m.stream_muted[0]));
        let mut quiet_you = from.clone();
        quiet_you.you_muted[0] = true;
        quiet_you.you[3] = 0.1;
        assert!(crossfade(&from, &quiet_you).iter().all(|m| m.you_muted[0]), "Main Out muted in Your mix at once");
    }

    #[test]
    fn a_crossfade_played_into_pipewire_never_gets_louder_at_once() {
        let (mut p, from) = loaded("crossfade");
        sync(&mut p, &from);
        let mut to = from.clone();
        to.you = vec![0.72, 0.9, 1.0, 0.1, 1.0, 0.0, 0.9, 0.55, 0.55];
        to.stream = vec![0.80, 0.2, 1.0, 1.0, 0.0, 0.55, 0.55, 0.55, 0.55];
        to.you_muted[1] = false;
        to.stream_muted[6] = true;
        to.quiet[7] = "1000".into();
        to.routes[0] = "11111110".into();
        // How loud each way into Your mix and the Stream mix is heard.
        let heard = |p: &mut Pretend| -> Vec<f32> {
            let g = parse(&p.dump().unwrap());
            [MIXES[0], MIXES[1]]
                .iter()
                .flat_map(|mix| CHANNELS.iter().map(move |ch| format!("{PREFIX}route.{ch}.{mix}.out")))
                .map(|name| g.by_name(&name).filter(|n| n.muted == Some(false) && n.sends_to.iter().any(|t| *t != pw_config::off_node())).and_then(|n| n.level).unwrap_or(0.0))
                .collect()
        };
        let mut was = heard(&mut p);
        for m in crossfade(&from, &to) {
            sync(&mut p, &m);
            let now = heard(&mut p);
            for (i, (a, b)) in was.iter().zip(&now).enumerate() {
                // (The mic never fades in: it's heard at once.)
                assert!(*b <= a + RISE + 1e-3 || i % CHANNELS.len() == 0, "way {i} went from {a} to {b}");
            }
            was = now;
        }
        assert!(sync(&mut p, &to).is_empty(), "it ends on the new setup");
        let g = parse(&p.dump().unwrap());
        assert_eq!(g.by_name(&format!("{PREFIX}route.chat.you.out")).and_then(|n| n.level), Some(1.0));
    }

    #[test]
    fn kept_defaults_come_back_calmly_and_never_fight_for_long() {
        let (mut p, _) = loaded("keepdefaults");
        let (out, mic) = (pw_config::channel_node(5), pw_config::mix_mic_node(2));
        let t = Instant::now();
        let mut k = KeepDefaults::default();
        let graph = |p: &mut Pretend| parse(&p.dump().unwrap());
        // The desktop's speakers are the default: the System channel goes back.
        let (c, gave_up) = k.plan(&graph(&mut p), Some(&out), None, t);
        assert_eq!(c, [Change::Default(Some(out.clone()))]);
        assert!(!gave_up);
        // Read a moment later, before PipeWire shows it: not sent twice.
        assert!(k.plan(&graph(&mut p), Some(&out), None, t + Duration::from_secs(1)).0.is_empty());
        apply_all(&mut p, &c);
        assert!(k.plan(&graph(&mut p), Some(&out), None, t + KEEP_WAIT).0.is_empty(), "already ours");
        // Only the ones that are on: the mic is left as it was.
        assert_eq!(graph(&mut p).configured_mic.as_deref(), Some("alsa_input.usb-Beacn_Studio_LA0001-00.mono-fallback"));
        // Someone picks the speakers again in the desktop's settings: put back.
        p.apply(&Change::Default(Some("alsa_output.pci-0000_00_1f.3.analog-stereo".into()))).unwrap();
        let (c, _) = k.plan(&graph(&mut p), Some(&out), Some(&mic), t + KEEP_WAIT * 2);
        assert_eq!(c, [Change::Default(Some(out.clone())), Change::DefaultMic(Some(mic.clone()))]);
        // The Link mic made the default by something else: the Voice chat
        // mic goes back, never the Link mic.
        p.apply(&Change::DefaultMic(Some("alsa_input.usb-Beacn_Studio_LA0001-00.Link__Line1__source".into()))).unwrap();
        let (c, _) = k.plan(&graph(&mut p), None, Some(&mic), t + KEEP_WAIT * 3);
        assert_eq!(c, [Change::DefaultMic(Some(mic.clone()))]);
        // Something keeps changing the output straight back: after a few
        // tries it's let be, and said once.
        let mut k = KeepDefaults::default();
        let mut sent = 0;
        let mut said = 0;
        for i in 0..20 {
            p.apply(&Change::Default(Some("alsa_output.pci-0000_00_1f.3.analog-stereo".into()))).unwrap();
            let (c, gave_up) = k.plan(&graph(&mut p), Some(&out), None, t + KEEP_WAIT * i);
            sent += c.len();
            said += usize::from(gave_up);
            apply_all(&mut p, &c);
        }
        assert_eq!((sent, said), (KEEP_TRIES, 1));
        assert!(k.stopped[0] && !k.stopped[1]);
        // Turned off and on again (a fresh one): it tries again.
        assert_eq!(KeepDefaults::default().plan(&graph(&mut p), Some(&out), None, t).0.len(), 1);
        // Tries long apart are not a fight.
        let mut k = KeepDefaults::default();
        for i in 0..(KEEP_TRIES as u32 * 3) {
            p.apply(&Change::Default(None)).unwrap();
            let (c, _) = k.plan(&graph(&mut p), Some(&out), None, t + KEEP_WINDOW / 2 * i);
            assert_eq!(c.len(), 1, "try {i}");
            apply_all(&mut p, &c);
        }
        // Before Lantern Audio's devices are loaded there's nothing to point at.
        let mut bare = Pretend::new(None);
        assert!(KeepDefaults::default().plan(&graph(&mut bare), Some(&out), Some(&mic), t).0.is_empty());
    }

    /// "Keep putting them back" with surround on: the person picking the
    /// surround output as the computer's output is left alone.
    #[test]
    fn kept_defaults_leave_the_surround_output_alone_while_its_on() {
        let d = tmpdir("keepsurround");
        let conf = d.join("50-lantern-audio.conf");
        let mut s = SoundSaved { default_outputs: true, default_mic: true, keep_defaults: true, ..SoundSaved::default() };
        s.mixer.fx.surround = true;
        let mut p = Pretend::new(Some(conf.clone()));
        let g = parse(&p.dump().unwrap());
        pw_config::write_at(&conf, &s.mixer.layout(g.my_mic().map(|n| n.name.clone()), listening_device(&g, None))).unwrap();
        p.restart().unwrap();
        let graph = |p: &mut Pretend| parse(&p.dump().unwrap());
        assert!(graph(&mut p).by_name(&pw_config::surround_node()).is_some(), "the surround output is there");
        let (out, also, mic) = s.keep_wants();
        assert_eq!((out.as_deref(), also.as_deref()), (Some(pw_config::channel_node(5).as_str()), Some(pw_config::surround_node().as_str())));
        let plan = |k: &mut KeepDefaults, p: &mut Pretend, t| k.plan_allowing(&graph(p), out.as_deref(), also.as_deref(), mic.as_deref(), t);
        let t = Instant::now();
        let mut k = KeepDefaults::default();
        // The person picks Surround again and again: never put back, never
        // counted as something fighting.
        p.apply(&Change::DefaultMic(Some(mic.clone().unwrap()))).unwrap();
        for i in 0..20 {
            p.apply(&Change::Default(Some(pw_config::surround_node()))).unwrap();
            assert_eq!(plan(&mut k, &mut p, t + KEEP_WAIT * i), (vec![], false), "try {i}");
        }
        assert!(!k.stopped[0]);
        // Something else picks the speakers: the System channel goes back.
        p.apply(&Change::Default(Some("alsa_output.pci-0000_00_1f.3.analog-stereo".into()))).unwrap();
        let (c, _) = plan(&mut k, &mut p, t + KEEP_WAIT * 21);
        assert_eq!(c, [Change::Default(out.clone())]);
        apply_all(&mut p, &c);
        // The Link mic is still never the default: the Voice chat mic goes back.
        p.apply(&Change::DefaultMic(Some("alsa_input.usb-Beacn_Studio_LA0001-00.Link__Line1__source".into()))).unwrap();
        assert_eq!(plan(&mut k, &mut p, t + KEEP_WAIT * 22).0, [Change::DefaultMic(mic.clone())]);
        // Allowing only ever covers an output: a mic named there isn't one.
        let link_mic = "alsa_input.usb-Beacn_Studio_LA0001-00.Link__Line1__source";
        p.apply(&Change::Default(Some(link_mic.into()))).unwrap();
        let (c, _) = KeepDefaults::default().plan_allowing(&graph(&mut p), out.as_deref(), Some(link_mic), None, t);
        assert_eq!(c, [Change::Default(out.clone())]);
        // Surround off: nothing else is allowed.
        s.mixer.fx.surround = false;
        assert_eq!(s.keep_wants().1, None);
        // Nor without the System channel kept as the output.
        s.mixer.fx.surround = true;
        s.default_outputs = false;
        assert_eq!(s.keep_wants(), (None, None, mic.clone()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_this_user_can_read_the_sound_file() {
        use crate::unix::fs::PermissionsExt;
        let p = tmpdir("private").join("sound.json");
        std::fs::write(&p, "{}").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        for _ in 0..2 {
            store(&p, &SoundSaved::default()).unwrap();
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn the_mics_level_is_put_back_when_an_app_moves_it() {
        let mut lock = MicLevelLock::default();
        let mic = |level| Node { id: 7, serial: 70, name: "alsa_input.usb-BEACN_Mic_A-00.mono-fallback".into(), class: "Audio/Source".into(), level: Some(level), ..Node::default() };
        let other = Node { id: 8, serial: 80, name: "alsa_input.pci-0000.analog-stereo".into(), class: "Audio/Source".into(), level: Some(0.2), ..Node::default() };
        let g = |level| Graph { nodes: vec![mic(level), other.clone()], ..Graph::default() };
        let mut kept = BTreeMap::new();
        assert!(learn_mic_levels(&g(0.8), &mut kept) && !learn_mic_levels(&g(0.4), &mut kept), "the level it had first");
        assert!(kept.len() == 1 && !kept.keys().any(|k| k.contains("A-00")));
        let back = vec![Change::Level { id: 7, level: 0.8 }];
        assert!(lock.plan(&g(0.4), None).is_empty(), "off unless asked");
        assert!(lock.plan(&g(0.8), Some(&kept)).is_empty());
        // An app that keeps moving it is always answered, and only for the
        // Beacn mic.
        for l in [0.4, 0.5, 0.4, 0.3, 0.6, 0.2] {
            assert_eq!(lock.plan(&g(l), Some(&kept)), back, "{l}");
        }
        assert!(lock.plan(&g(0.0), Some(&kept)).is_empty(), "turned all the way down is a mute");
        // One that can't be moved isn't tried for ever.
        let tries = (0..20).filter(|_| !lock.plan(&g(0.7), Some(&kept)).is_empty()).count();
        assert_eq!(tries, 3);
        assert!(lock.plan(&g(0.8), Some(&kept)).is_empty());
        assert_eq!(lock.plan(&g(0.7), Some(&kept)), back, "and again once it moved");
        assert!(lock.plan(&Graph { nodes: vec![Node { level: None, ..mic(0.0) }], ..Graph::default() }, Some(&kept)).is_empty(), "a level that isn't known is left alone");
        // Two mics each keep their own; one never seen is left alone.
        let studio = Node { id: 9, serial: 90, name: "alsa_input.usb-BEACN_Studio_B-00.mono-fallback".into(), ..mic(0.4) };
        let two = |a, b| Graph { nodes: vec![mic(a), Node { level: Some(b), ..studio.clone() }], ..Graph::default() };
        assert!(lock.plan(&two(0.8, 0.9), Some(&kept)).is_empty());
        assert!(learn_mic_levels(&two(0.8, 0.4), &mut kept));
        assert_eq!(lock.plan(&two(0.3, 0.9), Some(&kept)), [Change::Level { id: 7, level: 0.8 }, Change::Level { id: 9, level: 0.4 }]);
        // Above 100%: left there, and put back to 100% at most.
        let mut loud = BTreeMap::new();
        learn_mic_levels(&g(1.4), &mut loud);
        assert!(lock.plan(&g(1.4), Some(&loud)).is_empty() && lock.plan(&g(1.0), Some(&loud)).is_empty());
        assert_eq!(lock.plan(&g(0.5), Some(&loud)), [Change::Level { id: 7, level: 1.0 }]);
    }

    #[test]
    fn mute_the_mic_mutes_every_beacn_mic_and_unmutes_once() {
        let mut p = Pretend::new(None);
        let g = parse(&p.dump().unwrap());
        let mic = g.my_mic().unwrap().id;
        assert!(plan_mic_mute(&g, false, false).is_empty(), "nothing to do while it's off");
        let c = plan_mic_mute(&g, true, false);
        assert_eq!(c, vec![Change::SourceMute { id: mic, on: true }], "only the Beacn mic, never another node");
        apply_all(&mut p, &c);
        let g = parse(&p.dump().unwrap());
        assert_eq!(g.my_mic().unwrap().muted, Some(true));
        assert!(plan_mic_mute(&g, true, false).is_empty(), "already muted");
        assert!(!mic_open(&g, &Mixer::default()) && !mic_open(&Graph::default(), &Mixer::default()), "muted, and one that wasn't read");
        let mut on = g.clone();
        on.nodes.iter_mut().filter(|n| n.id == mic).for_each(|n| n.muted = Some(false));
        assert!(mic_open(&on, &Mixer::default()));
        // A second mic that's still muted, and one muted in the mixer only.
        let mut two = on.clone();
        two.nodes.push(Node { muted: Some(true), ..node("alsa_input.usb-Beacn_Mic_2-00.pro-input-0", "Audio/Source") });
        assert!(!mic_open(&two, &Mixer::default()), "every mic has to be on");
        let mut way = on.clone();
        way.nodes.push(Node { muted: Some(true), ..node(&format!("{PREFIX}route.mic.{}.out", MIXES[2]), "Stream/Output/Audio") });
        assert!(!mic_open(&way, &Mixer::default()));
        let mut quiet = Mixer::default();
        quiet.stream_muted[1] = true;
        assert!(mic_open(&way, &quiet), "muted there on purpose");
        // Muted elsewhere while ours is off: left alone, unless ours was
        // just turned off.
        assert!(plan_mic_mute(&g, false, false).is_empty());
        assert_eq!(plan_mic_mute(&g, false, true), vec![Change::SourceMute { id: mic, on: false }]);
    }

    fn node(name: &str, class: &str) -> Node {
        Node { name: name.into(), class: class.into(), ..Node::default() }
    }

    #[test]
    fn the_studios_second_port_devices_are_told_apart() {
        let s = "alsa_output.usb-Beacn_Studio_X-00.Link__";
        assert_eq!(link_slot(&node(&format!("{s}Line4__sink"), "Audio/Sink")), Some((true, 1)));
        assert_eq!(link_slot(&node(&format!("{s}Line1__sink"), "Audio/Sink")), Some((true, 4)));
        let i = "alsa_input.usb-Beacn_Studio_X-00.Link__";
        assert_eq!(link_slot(&node(&format!("{i}Line8__source"), "Audio/Source")), Some((false, 1)));
        assert_eq!(link_slot(&node(&format!("{i}Line5__source"), "Audio/Source")), Some((false, 4)));
        // Not second-port channels: the headphones and mic, a wrong
        // direction or number, someone else's device, an odd name.
        for (n, c) in [
            (format!("{s}Headphones__sink"), "Audio/Sink"),
            (format!("{i}Mic__source"), "Audio/Source"),
            (format!("{s}Line5__sink"), "Audio/Sink"),
            (format!("{i}Line2__source"), "Audio/Source"),
            (format!("{s}Line4__source"), "Audio/Sink"),
            ("alsa_output.usb-Other_Card-00.Link__Line4__sink".to_string(), "Audio/Sink"),
            (format!("{s}Line"), "Audio/Sink"),
            (format!("{s}Line9__sink"), "Audio/Sink"),
        ] {
            assert_eq!(link_slot(&node(&n, c)), None, "{n}");
        }
    }

    #[test]
    fn a_test_plays_on_the_picked_beacn_device() {
        let out = |s: &str| node(&format!("alsa_output.usb-Beacn_{s}-00.analog-stereo"), "Audio/Sink");
        let g = Graph { nodes: vec![out("Mic_AB_12"), out("Studio_CD34")], ..Graph::default() };
        assert!(g.output_of("CD34").unwrap().name.contains("Studio"));
        assert!(g.output_of("AB 12").unwrap().name.contains("Mic"));
        assert!(g.output_of("").is_none() && g.output_of("D34").is_none(), "never a guess between two");
        let one = Graph { nodes: vec![out("Mic_AB12")], ..Graph::default() };
        assert!(one.output_of("something else").is_some());
    }

    #[test]
    fn the_second_port_is_never_taken_for_the_headphones_or_the_mic() {
        let mut p = Pretend::new(None);
        let g = parse(&p.dump().unwrap());
        assert_eq!(g.my_mic().unwrap().name, "alsa_input.usb-Beacn_Studio_LA0001-00.mono-fallback");
        assert_eq!(g.beacn_output().unwrap().name, "alsa_output.usb-Beacn_Studio_LA0001-00.analog-stereo");
        assert!(g.outputs().iter().all(|n| !is_link_node(n)), "the second port is no listening device");
        assert_eq!(g.studio_link(true, 1).unwrap().name, "alsa_output.usb-Beacn_Studio_LA0001-00.Link__Line4__sink");
        assert_eq!(g.studio_link(false, 1).unwrap().name, "alsa_input.usb-Beacn_Studio_LA0001-00.Link__Line8__source");
        // Even when the second port's devices come first in PipeWire's list.
        let mut g2 = g.clone();
        g2.nodes.sort_by_key(|n| !is_link_node(n));
        assert!(!is_link_node(g2.my_mic().unwrap()) && !is_link_node(g2.beacn_output().unwrap()));
        // Muting the mic never mutes the second computer.
        let c = plan_mic_mute(&g2, true, false);
        assert_eq!(c.len(), 1);
        let _ = &mut p;
    }

    #[test]
    fn a_mix_goes_out_of_the_second_port_and_its_sound_into_a_channel() {
        let d = tmpdir("port");
        let conf = d.join("50-lantern-audio.conf");
        let mut p = Pretend::new(Some(conf.clone()));
        let g = parse(&p.dump().unwrap());
        let saved = SoundSaved { port_out_mix: Some(1), port_in_channel: Some(7), ..SoundSaved::default() };
        let mut l = Mixer::default().layout(g.my_mic().map(|n| n.name.clone()), listening_device(&g, None));
        l.port = saved.port_routes(&g);
        pw_config::write_at(&conf, &l).unwrap();
        p.restart().unwrap();
        let g = parse(&p.dump().unwrap());
        // Loaded as the file says: nothing more to move.
        assert!(plan_port(&g, &saved.port_routes(&g)).is_empty(), "{:?}", plan_port(&g, &saved.port_routes(&g)));
        let out = g.by_name("lantern_audio.portout.out").unwrap();
        assert_eq!(out.sends_to, ["alsa_output.usb-Beacn_Studio_LA0001-00.Link__Line4__sink"]);
        assert!(g.by_name(&pw_config::mix_node(1)).unwrap().sends_to.contains(&"lantern_audio.portout.in".to_string()));
        assert_eq!(g.by_name("lantern_audio.portin.out").unwrap().sends_to, [pw_config::channel_node(7)]);
        // Turned off: both park on Lantern Audio's silent nodes, live.
        let none = SoundSaved::default();
        let c = plan_port(&g, &none.port_routes(&g));
        assert_eq!(c.len(), 4, "{c:?}");
        apply_all(&mut p, &c);
        let g = parse(&p.dump().unwrap());
        assert!(plan_port(&g, &none.port_routes(&g)).is_empty());
        assert_eq!(g.by_name("lantern_audio.portout.out").unwrap().sends_to, [pw_config::off_node()]);
        assert_eq!(g.by_name("lantern_audio.portin.out").unwrap().sends_to, [pw_config::off_node()]);
        // A choice with no Studio there goes nowhere.
        let mut gone = g.clone();
        gone.nodes.retain(|n| !is_link_node(n));
        assert_eq!(saved.port_routes(&gone).out_ends(), (pw_config::no_output_node(), pw_config::off_node()));
        assert_eq!(saved.port_routes(&gone).in_ends(), (pw_config::no_mic_node(), pw_config::off_node()));
    }

    #[test]
    fn a_muted_stream_sends_silence_out_of_the_second_port_too() {
        let d = tmpdir("portmute");
        let conf = d.join("50-lantern-audio.conf");
        let mut p = Pretend::new(Some(conf.clone()));
        let g = parse(&p.dump().unwrap());
        let saved = SoundSaved { port_out_mix: Some(1), ..SoundSaved::default() };
        let mut l = Mixer::default().layout(g.my_mic().map(|n| n.name.clone()), listening_device(&g, None));
        l.port = saved.port_routes(&g);
        pw_config::write_at(&conf, &l).unwrap();
        p.restart().unwrap();
        let port = |p: &mut Pretend| {
            let g = parse(&p.dump().unwrap());
            let n = g.by_name("lantern_audio.portout.out").unwrap();
            (n.level, n.muted)
        };
        let mut m = Mixer::default();
        // Main Out's stream fader is followed there.
        m.stream[0] = 0.4;
        let c = plan_port_level(&parse(&p.dump().unwrap()), &m, Some(1));
        apply_all(&mut p, &c);
        assert_eq!(port(&mut p), (Some(0.4), Some(false)));
        // Each way the stream is muted: by its button, by "mute everywhere",
        // by "mute on the stream".
        for how in 0..3 {
            let mut m = m.clone();
            match how {
                0 => m.stream_muted[0] = true,
                1 => m.quiet[0] = "1000".into(),
                _ => m.quiet[0] = "0100".into(),
            }
            let c = plan_port_level(&parse(&p.dump().unwrap()), &m, Some(1));
            assert!(matches!(c.first(), Some(Change::Mute { on: true, .. })), "the mute goes first: {c:?}");
            apply_all(&mut p, &c);
            assert_eq!(port(&mut p).1, Some(true), "muted way {how}");
            let back = plan_port_level(&parse(&p.dump().unwrap()), &Mixer { stream: m.stream.clone(), ..Mixer::default() }, Some(1));
            apply_all(&mut p, &back);
        }
        // Another mix goes out as it is: up from the stream's level in small
        // steps, never at once.
        m.stream_muted[0] = true;
        let c = plan_port_level(&parse(&p.dump().unwrap()), &m, Some(1));
        apply_all(&mut p, &c);
        let mut steps = vec![];
        for _ in 0..40 {
            let g = parse(&p.dump().unwrap());
            if !port_rising(&g, &m, Some(2)) && plan_port_level(&g, &m, Some(2)).is_empty() {
                break;
            }
            apply_all(&mut p, &plan_port_level(&g, &m, Some(2)));
            steps.push(port(&mut p).0.unwrap());
        }
        assert!(steps.windows(2).all(|w| w[1] - w[0] <= RISE + 1e-4) && steps.first().is_some_and(|l| *l <= 0.4 + RISE + 1e-4), "{steps:?}");
        assert_eq!(port(&mut p), (Some(1.0), Some(false)));
        assert!(plan_port_level(&parse(&p.dump().unwrap()), &m, Some(2)).is_empty());
        // Your mix: silent while Main Out mutes it, by its button or
        // everywhere, and at its own level otherwise.
        for how in 0..2 {
            let mut m = Mixer::default();
            match how {
                0 => m.you_muted[0] = true,
                _ => m.quiet[0] = "1000".into(),
            }
            let c = plan_port_level(&parse(&p.dump().unwrap()), &m, Some(0));
            apply_all(&mut p, &c);
            assert_eq!(port(&mut p), (Some(1.0), Some(true)), "your mix muted way {how}");
            let c = plan_port_level(&parse(&p.dump().unwrap()), &Mixer::default(), Some(0));
            apply_all(&mut p, &c);
            assert_eq!(port(&mut p), (Some(1.0), Some(false)));
        }
    }

    /// One look by the sound thread at the rate: plan, and make the change
    /// in the pretend PipeWire.
    fn hold_look(h: &mut RateHold, p: &mut Pretend, want: u32, now: std::time::Instant) -> (Option<Change>, Option<&'static str>) {
        let g = parse(&p.dump().unwrap());
        let (c, note) = h.plan(&g, want, now);
        if let Some(c) = &c {
            h.done(c, p.apply(c).is_ok(), p.graph.cookie);
        }
        (c, note)
    }

    #[test]
    fn a_rate_that_goes_away_is_put_back_once_calmly() {
        let mut p = Pretend::new(None);
        let mut h = RateHold::default();
        let t = std::time::Instant::now();
        let s = |n: u64| t + std::time::Duration::from_secs(n);
        assert_eq!(hold_look(&mut h, &mut p, 96000, s(0)), (Some(Change::ForceRate(96000)), None));
        assert_eq!(hold_look(&mut h, &mut p, 96000, s(2)), (None, None), "held");
        // The sound system's settings are reset under it (no restart).
        p.apply(&Change::ForceRate(0)).unwrap();
        assert_eq!(hold_look(&mut h, &mut p, 96000, s(4)), (Some(Change::ForceRate(96000)), None), "put back, nothing said");
        assert_eq!(hold_look(&mut h, &mut p, 96000, s(6)), (None, None));
        // Gone again a minute and more later: once more.
        p.apply(&Change::ForceRate(0)).unwrap();
        assert_eq!(hold_look(&mut h, &mut p, 96000, s(70)).0, Some(Change::ForceRate(96000)));
        hold_look(&mut h, &mut p, 96000, s(72));
        // Gone again at once: something keeps undoing it. No fight.
        p.apply(&Change::ForceRate(0)).unwrap();
        assert_eq!(hold_look(&mut h, &mut p, 96000, s(74)), (None, Some(RATE_NOT_KEPT)));
        assert_eq!(hold_look(&mut h, &mut p, 96000, s(200)), (None, None), "said once, then left alone");
        // PipeWire restarts: a fresh start, set again quietly.
        h.afresh(true);
        assert_eq!(hold_look(&mut h, &mut p, 96000, s(202)), (Some(Change::ForceRate(96000)), None));
    }

    #[test]
    fn a_rate_set_before_lantern_was_reopened_is_still_cleared_as_its_own() {
        let dir = std::env::temp_dir().join(format!("lantern-rate-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = Some(dir.join("rate"));
        let t = std::time::Instant::now();
        let mut p = Pretend::new(None);
        p.graph.cookie = Some(7);
        let mut h = RateHold::default();
        h.recall(file.clone(), Some(7));
        hold_look(&mut h, &mut p, 96000, t);
        assert_eq!(p.graph.forced_rate, Some(96000));
        // Closed, opened again, and "Automatic" picked.
        let mut h = RateHold::default();
        h.recall(file.clone(), Some(7));
        assert_eq!(hold_look(&mut h, &mut p, 0, t).0, Some(Change::ForceRate(0)));
        assert_eq!(p.graph.forced_rate.unwrap_or(0), 0);
        // Not after PipeWire restarted: a rate it has then is someone else's.
        hold_look(&mut h, &mut p, 96000, t);
        let mut h = RateHold::default();
        h.recall(file, Some(8));
        assert_eq!(hold_look(&mut h, &mut p, 0, t), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_sound_file_is_kept_beside_the_new_one() {
        let dir = std::env::temp_dir().join(format!("lantern-damaged-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("sound.json");
        std::fs::write(&path, "{ half").unwrap();
        assert_eq!(load(&path).mixer, Mixer::default());
        store(&path, &SoundSaved::default()).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("sound.json.broken")).unwrap(), "{ half");
        std::fs::write(&path, "again").unwrap();
        load(&path);
        assert_eq!(std::fs::read_to_string(dir.join("sound.json.broken-2")).unwrap(), "again");
        std::fs::write(&path, [0xff, 0xfe, 1]).unwrap();
        load(&path);
        assert_eq!(std::fs::read(dir.join("sound.json.broken-3")).unwrap(), [0xff, 0xfe, 1]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_programs_rate_is_left_alone_and_never_cleared() {
        let mut p = Pretend::new(None);
        let mut h = RateHold::default();
        let t = std::time::Instant::now();
        hold_look(&mut h, &mut p, 96000, t);
        hold_look(&mut h, &mut p, 96000, t);
        // Another program wants 44.1 kHz.
        p.apply(&Change::ForceRate(44100)).unwrap();
        assert_eq!(hold_look(&mut h, &mut p, 96000, t), (None, Some(RATE_LEFT)));
        assert_eq!(hold_look(&mut h, &mut p, 96000, t), (None, None));
        // The Studio goes: its rate isn't Lantern Audio's to clear.
        assert_eq!(hold_look(&mut h, &mut p, 0, t), (None, None));
        assert_eq!(parse(&p.dump().unwrap()).forced_rate, Some(44100));
        // Lantern Audio's own is cleared when it's no longer needed.
        p.apply(&Change::ForceRate(0)).unwrap();
        hold_look(&mut h, &mut p, 96000, t);
        assert_eq!(parse(&p.dump().unwrap()).forced_rate, Some(96000));
        assert_eq!(hold_look(&mut h, &mut p, 0, t), (Some(Change::ForceRate(0)), None));
        assert_eq!(parse(&p.dump().unwrap()).forced_rate, None);
        assert_eq!(hold_look(&mut h, &mut p, 0, t), (None, None));
    }

    #[test]
    fn a_rate_that_never_takes_is_tried_for_a_while_then_said_once() {
        let mut h = RateHold::default();
        let g = Graph::default();
        let t = std::time::Instant::now();
        let s = |ms: u64| t + std::time::Duration::from_millis(ms);
        // A slow PipeWire: many quick looks don't use the time up.
        for i in 0..10 {
            let (c, note) = h.plan(&g, 96000, s(i * 100));
            assert_eq!((c.clone(), note), (Some(Change::ForceRate(96000)), None), "look {i}");
            h.done(&c.unwrap(), false, None);
        }
        // Still tried a little before the time is up...
        assert_eq!(h.plan(&g, 96000, s(RATE_TRY_FOR.as_millis() as u64 - 100)).1, None);
        // ...then said once.
        assert_eq!(h.plan(&g, 96000, s(RATE_TRY_FOR.as_millis() as u64)), (None, Some(RATE_NOT_KEPT)));
        assert_eq!(h.plan(&g, 96000, s(RATE_TRY_FOR.as_millis() as u64 + 5000)), (None, None));
        // Picking another rate starts afresh.
        h.afresh(false);
        assert_eq!(h.plan(&g, 48000, s(30_000)).0, Some(Change::ForceRate(48000)));
        // Seen in place in time: no note.
        let mut h = RateHold::default();
        h.plan(&g, 96000, s(0));
        let mut there = Graph::default();
        there.forced_rate = Some(96000);
        assert_eq!(h.plan(&there, 96000, s(9000)), (None, None));
        assert_eq!(h.plan(&there, 96000, s(60_000)), (None, None));
    }

    #[test]
    fn the_studios_second_port_holds_the_sound_at_96_khz() {
        let mut p = Pretend::new(None);
        let g = parse(&p.dump().unwrap());
        assert_eq!(g.forced_rate, None);
        // Automatic: 96 kHz while the second port's devices are there.
        assert_eq!(wanted_rate(&g, RateChoice::Auto), 96000);
        let c = plan_rate(&g, 96000, None).unwrap();
        assert_eq!(c, Change::ForceRate(96000));
        p.apply(&c).unwrap();
        let g = parse(&p.dump().unwrap());
        assert_eq!(g.forced_rate, Some(96000));
        assert_eq!(plan_rate(&g, 96000, Some(96000)), None, "nothing more to do");
        // The Studio goes: ours is cleared, someone else's never is.
        let mut gone = g.clone();
        gone.nodes.retain(|n| !is_link_node(n));
        assert_eq!(wanted_rate(&gone, RateChoice::Auto), 0);
        assert_eq!(plan_rate(&gone, 0, Some(96000)), Some(Change::ForceRate(0)));
        assert_eq!(plan_rate(&gone, 0, None), None);
        assert_eq!(plan_rate(&gone, 0, Some(48000)), None);
        // A fixed choice holds whatever is plugged in.
        assert_eq!(wanted_rate(&gone, RateChoice::Hz96), 96000);
        assert_eq!(wanted_rate(&g, RateChoice::Hz48), 48000);
        assert_eq!(plan_rate(&g, 48000, Some(96000)), Some(Change::ForceRate(48000)));
        // Odd values in PipeWire's metadata are ignored.
        let odd = r#"[{"id":6,"type":"PipeWire:Interface:Metadata","props":{"metadata.name":"settings"},"metadata":[{"subject":0,"key":"clock.force-rate","value":"lots"}]}]"#;
        assert_eq!(parse(odd).forced_rate, None);
        let s = r#"[{"id":6,"type":"PipeWire:Interface:Metadata","props":{"metadata.name":"settings"},"metadata":[{"subject":0,"key":"clock.force-rate","value":"96000"}]}]"#;
        assert_eq!(parse(s).forced_rate, Some(96000));
        for r in [RateChoice::Auto, RateChoice::Hz48, RateChoice::Hz96] {
            assert_eq!(RateChoice::from_code(r.code()), Some(r));
        }
        assert_eq!(RateChoice::from_code("44100"), None);
    }

    #[test]
    fn second_port_choices_are_saved_and_odd_ones_dropped() {
        let d = tmpdir("portsave");
        let path = d.join("sound.json");
        let s = SoundSaved { port_out_mix: Some(4), port_in_channel: Some(1), rate: RateChoice::Hz48, ..SoundSaved::default() };
        store(&path, &s).unwrap();
        let back = load(&path);
        assert_eq!((back.port_out_mix, back.port_in_channel, back.rate), (Some(4), Some(1), RateChoice::Hz48));
        // Out of range (a sixth mix, the mic channel, a ninth channel) or the wrong type: dropped.
        for (o, i) in [("5", "0"), ("-1", "8"), ("\"1\"", "true")] {
            std::fs::write(&path, format!("{{\"port_out_mix\": {o}, \"port_in_channel\": {i}}}")).unwrap();
            let back = load(&path);
            assert_eq!((back.port_out_mix, back.port_in_channel), (None, None), "{o} {i}");
        }
    }

    #[test]
    fn forgetting_an_app_sends_it_back_to_the_default_output() {
        let (mut p, _) = loaded("forget");
        let g = parse(&p.dump().unwrap());
        let game = g.apps().into_iter().find(|a| a.app == "Steam game").unwrap().id;
        p.apply(&Change::Target { id: game, to: pw_config::channel_node(4) }).unwrap();
        p.apply(&Change::Forget { id: game }).unwrap();
        let g = parse(&p.dump().unwrap());
        let a = g.nodes.iter().find(|n| n.id == game).unwrap();
        assert_eq!(app_channel(a), None);
        assert_eq!(a.sends_to, ["alsa_output.pci-0000_00_1f.3.analog-stereo"]);
    }

    /// What pw-dump prints when something changes while it looks.
    #[test]
    fn a_list_with_changes_after_it_reads() {
        let node = |id: u32, name: &str| format!(r#"{{"id":{id},"type":"PipeWire:Interface:Node","info":{{"props":{{"node.name":"{name}","object.serial":{id},"media.class":"Audio/Sink"}}}}}}"#);
        let first = format!("[{}, {}]\n", node(40, "speakers"), node(41, "old"));
        let names = |g: &Graph| g.nodes.iter().map(|n| n.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&parse(&first)), ["speakers", "old"]);
        let more = format!("{first}[{}]\n[{}]\n", node(42, "new"), r#"{"id":41,"info":null}"#);
        assert_eq!(names(&parse(&more)), ["speakers", "new"]);
        // Cut off in the middle: not a list to go by.
        assert!(parse(&more[..more.len() - 6]).nodes.is_empty());
        assert!(parse("").nodes.is_empty());
    }

    #[test]
    fn a_tool_that_hangs_is_stopped() {
        let start = Instant::now();
        assert!(run("sleep", &["5"], Duration::from_millis(200)).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(run("lantern-no-such-program", &[], Duration::from_secs(1)).is_err());
        assert_eq!(run("echo", &["hi"], Duration::from_secs(2)).unwrap(), "hi\n");
    }

    /// Used by tests/pipewire_check.sh, inside its private PipeWire: the
    /// real tools change the running graph the way the app will.
    #[test]
    #[ignore]
    fn live_control_on_a_real_pipewire() {
        let mut t = Real::default();
        // pw-dump now and then prints a list that doesn't read while things
        // change (the app looks again, see sound_hub): so does the test.
        let read = |t: &mut Real| {
            for _ in 0..10 {
                let g = parse(&t.dump().expect("pw-dump"));
                if !g.nodes.is_empty() {
                    return g;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("LIVE: pw-dump's list never read")
        };
        let settle = |t: &mut Real, m: &Mixer| {
            let mut last = Vec::new();
            for _ in 0..30 {
                let g = read(t);
                let c = plan(&g, m, Some("pretend_mic"), Some("pretend_headphones"));
                if c.is_empty() {
                    return true;
                }
                for x in &c {
                    t.apply(x).expect("change");
                }
                last = c.iter().map(|x| {
                    let id = match x { Change::Target { id, .. } | Change::Level { id, .. } | Change::Mute { id, .. } | Change::SourceMute { id, .. } | Change::Forget { id } => *id, Change::Default(_) | Change::DefaultMic(_) | Change::ForceRate(_) => 0 };
                    let n = g.nodes.iter().find(|n| n.id == id);
                    format!("{x:?} on {:?} now {:?}", n.map(|n| &n.name), n.map(|n| (&n.sends_to, n.level, n.muted)))
                }).collect();
                std::thread::sleep(Duration::from_millis(300));
            }
            println!("LIVE still to do: {last:?}");
            false
        };
        let g = read(&mut t);
        assert!(g.has_lantern(), "LIVE: Lantern Audio's devices aren't loaded");
        let mut m = Mixer::default();
        assert!(settle(&mut t, &m), "LIVE: the graph never matched the mixer");
        println!("LIVE ok   faders, mutes and routes match the mixer");
        let g = read(&mut t);
        let r = g.by_name("lantern_audio.route.game.stream.out").unwrap();
        assert!(close(r.level, 0.55), "LIVE: fader reads back as {:?}", r.level);
        assert_eq!(g.by_name("lantern_audio.route.mic.you.out").unwrap().muted, Some(true));
        println!("LIVE ok   a fader reads back where it was set");
        m.routes[2] = "10001000".into();
        assert!(settle(&mut t, &m));
        let g = read(&mut t);
        assert_eq!(g.by_name("lantern_audio.route.game.voicechat.out").unwrap().sends_to, ["lantern_audio.mix.voicechat"]);
        let mic = g.by_name("pretend_mic").unwrap();
        assert!(mic.sends_to.contains(&"lantern_audio.route.mic.voicechat.in".to_string()), "LIVE: the mic sends to {:?}", mic.sends_to);
        println!("LIVE ok   ticking Game into Voice chat mic links it without a restart");
        m.routes[2] = "10000000".into();
        assert!(settle(&mut t, &m));
        assert_eq!(read(&mut t).by_name("lantern_audio.route.game.voicechat.out").unwrap().sends_to, [pw_config::off_node()]);
        println!("LIVE ok   unticking sends it nowhere again");
        m.you_muted[5] = true;
        let g = read(&mut t);
        let mut c = plan(&g, &m, Some("pretend_mic"), Some("pretend_headphones"));
        let f = fades(&g, &mut c);
        assert!(c.is_empty() && f.len() == 1, "LIVE: {c:?} {f:?}");
        let start = Instant::now();
        assert!(t.fade(&f).is_empty());
        let took = start.elapsed();
        std::thread::sleep(Duration::from_millis(300));
        let r = |g: &Graph| g.by_name("lantern_audio.route.game.you.out").map(|n| (n.muted, close(n.level, 0.55)));
        assert_eq!(r(&read(&mut t)), Some((Some(true), true)), "LIVE: after fading out");
        m.you_muted[5] = false;
        assert!({ let g = read(&mut t); let mut c = plan(&g, &m, Some("pretend_mic"), Some("pretend_headphones")); let f = fades(&g, &mut c); f.len() == 1 && t.fade(&f).is_empty() });
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(r(&read(&mut t)), Some((Some(false), true)), "LIVE: after fading in");
        assert!(settle(&mut t, &m) && took < Duration::from_millis(900), "LIVE: a fade took {took:?}");
        println!("LIVE ok   a channel fades out and in, and ends where it should ({} ms)", took.as_millis());
        // A setup that brings Main Out back and a channel up: small steps, as
        // the app's own thread makes them.
        (m.quiet[0], m.you[5]) = ("1000".into(), 0.1);
        assert!(settle(&mut t, &m));
        (m.quiet[0], m.you[5]) = ("0000".into(), 0.6);
        let loud = |g: &Graph, n: &str| g.by_name(n).map_or(0.0, |n| if n.muted == Some(true) { 0.0 } else { n.level.unwrap_or(0.0) });
        let both = ["lantern_audio.listen.out", "lantern_audio.route.game.you.out"];
        let (start, mut was, mut turns) = (Instant::now(), both.map(|n| loud(&read(&mut t), n)), 0);
        loop {
            let g = read(&mut t);
            let mut c = plan(&g, &m, Some("pretend_mic"), Some("pretend_headphones"));
            let more = climb(&g, &mut c, &[], &[], false);
            quieter_first(&g, &mut c);
            for x in &c {
                t.apply(x).unwrap();
            }
            std::thread::sleep(Duration::from_millis(120));
            let now = both.map(|n| loud(&read(&mut t), n));
            assert!(now.iter().zip(was).all(|(a, b)| *a <= b + RISE + 0.01), "LIVE: from {was:?} to {now:?}");
            (was, turns) = (now, turns + 1);
            if !more {
                break;
            }
            assert!(turns < 60, "LIVE: still climbing at {now:?}");
        }
        assert!(settle(&mut t, &m) && close(Some(was[1]), 0.6), "LIVE: climbed to {was:?}");
        println!("LIVE ok   a louder setup comes up in small steps ({turns} in {} ms)", start.elapsed().as_millis());
        // A crossfade to another setup: down first, then up, never a jump.
        let mut other = m.clone();
        (other.you[5], other.you[3], other.stream[5], other.you_muted[4]) = (0.15, 0.95, 0.9, true);
        let ways: Vec<String> = [MIXES[0], MIXES[1]].iter().flat_map(|x| CHANNELS.iter().map(move |c| format!("{PREFIX}route.{c}.{x}.out"))).collect();
        let heard = |g: &Graph| ways.iter().map(|n| loud(g, n)).collect::<Vec<f32>>();
        let (start, mut was) = (Instant::now(), heard(&read(&mut t)));
        let steps = crossfade(&m, &other);
        for step in &steps {
            let g = read(&mut t);
            let mut c = plan(&g, step, Some("pretend_mic"), Some("pretend_headphones"));
            quieter_first(&g, &mut c);
            for x in &c {
                t.apply(x).unwrap();
            }
            std::thread::sleep(CROSSFADE_STEP);
            let now = heard(&read(&mut t));
            assert!(now.iter().zip(&was).all(|(a, b)| *a <= b + RISE + 0.01), "LIVE: crossfade from {was:?} to {now:?}");
            was = now;
        }
        assert!(settle(&mut t, &other), "LIVE: the crossfade didn't end on the new setup");
        println!("LIVE ok   a crossfade between setups never jumps up ({} steps in {} ms)", steps.len(), start.elapsed().as_millis());
        assert!(settle(&mut t, &m));
        // A bleep mutes the mic for everyone else straight away.
        let g = read(&mut t);
        let ids: Vec<u32> = MIXES[1..].iter().filter_map(|x| g.by_name(&format!("{PREFIX}route.mic.{x}.out"))).map(|n| n.id).collect();
        let start = Instant::now();
        for id in &ids {
            t.apply(&Change::Mute { id: *id, on: true }).unwrap();
        }
        let took = start.elapsed();
        let g = read(&mut t);
        assert!(ids.len() == 4 && ids.iter().all(|i| g.nodes.iter().any(|n| n.id == *i && n.muted == Some(true))));
        assert!(took < Duration::from_millis(600) && settle(&mut t, &m), "LIVE: the bleep took {took:?}");
        println!("LIVE ok   a bleep mutes the mic for everyone else in {} ms", took.as_millis());
        let quiet = |t: &mut Real, mic: Option<&str>| {
            for _ in 0..20 {
                let g = read(t);
                let c: Vec<Change> = plan(&g, &m, mic, Some("pretend_headphones"));
                if c.is_empty() {
                    return true;
                }
                for x in &c {
                    t.apply(x).unwrap();
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            false
        };
        assert!(quiet(&mut t, None), "LIVE: the mic routes didn't let go of the mic");
        assert!(read(&mut t).by_name("pretend_mic").unwrap().sends_to.iter().all(|s| !s.starts_with("lantern_audio.")));
        assert!(quiet(&mut t, Some("pretend_mic")), "LIVE: the mic routes didn't pick the mic up again");
        println!("LIVE ok   the mic routes let go of the mic and pick it up again");
        let app = read(&mut t).apps().into_iter().find(|a| a.app == "Pretend game").cloned().expect("LIVE: the pretend game isn't playing");
        t.apply(&Change::Target { id: app.id, to: pw_config::channel_node(5) }).unwrap();
        let mut ok = false;
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(200));
            if read(&mut t).nodes.iter().find(|n| n.id == app.id).and_then(app_channel) == Some(5) {
                ok = true;
                break;
            }
        }
        assert!(ok, "LIVE: the game didn't move to the Game channel");
        println!("LIVE ok   an app moves to a channel");
        t.apply(&Change::Default(Some(pw_config::channel_node(6)))).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(read(&mut t).configured_default, Some(pw_config::channel_node(6)));
        t.apply(&Change::Default(None)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(read(&mut t).configured_default, None);
        println!("LIVE ok   the System channel can be made the default output, and put back");
        // Kept in place: something else picks another default, it comes back.
        let system = pw_config::channel_node(5);
        let mut keep = KeepDefaults::default();
        t.apply(&Change::Default(Some("pretend_headphones".into()))).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let (c, _) = keep.plan(&read(&mut t), Some(&system), None, Instant::now());
        assert_eq!(c, [Change::Default(Some(system.clone()))], "LIVE: keeping the default");
        t.apply(&c[0]).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let g = read(&mut t);
        assert_eq!(g.configured_default.as_deref(), Some(system.as_str()), "LIVE: the kept default");
        assert!(keep.plan(&g, Some(&system), None, Instant::now() + KEEP_WAIT).0.is_empty(), "LIVE: nothing more to put back");
        t.apply(&Change::Default(None)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        println!("LIVE ok   a default output changed by something else is put back");
        t.apply(&Change::Forget { id: app.id }).unwrap();
        let mut ok = false;
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(200));
            if read(&mut t).nodes.iter().find(|n| n.id == app.id).is_some_and(|n| !n.sends_to.is_empty() && app_channel(n).is_none()) {
                ok = true;
                break;
            }
        }
        assert!(ok, "LIVE: the game didn't leave the Game channel once forgotten");
        println!("LIVE ok   an app that's no longer in a channel goes back to the default output");
        let mic = read(&mut t).by_name("pretend_mic").unwrap().id;
        let muted = |t: &mut Real, want: bool| {
            (0..20).any(|_| {
                std::thread::sleep(Duration::from_millis(150));
                read(t).by_name("pretend_mic").and_then(|n| n.muted) == Some(want)
            })
        };
        t.apply(&Change::SourceMute { id: mic, on: true }).unwrap();
        assert!(muted(&mut t, true), "LIVE: the mic didn't mute");
        t.apply(&Change::SourceMute { id: mic, on: false }).unwrap();
        assert!(muted(&mut t, false), "LIVE: the mic didn't unmute");
        println!("LIVE ok   the mic can be muted and unmuted in PipeWire");
        println!("LIVE PASSED");
    }

    #[test]
    fn a_picked_mic_is_looked_after_and_no_other() {
        let (mut p, _) = loaded("any-mic");
        p.add("alsa_input.usb-1532_Razer_Barracuda_X_2.4-00.mono-fallback", "Razer", "Audio/Source", "");
        p.add("alsa_output.usb-1532_Razer_Barracuda_X_2.4-00.analog-stereo", "Razer out", "Audio/Sink", "");
        p.add("bluez_input.AA_BB.0", "Earbuds", "Audio/Source", "");
        let razer = "alsa_input.usb-1532_Razer_Barracuda_X_2.4-00.mono-fallback";
        let mut g = parse(&p.dump().unwrap());
        assert!(is_beacn(g.my_mic().unwrap()) && g.other_mic().is_none());
        assert!(plan_mic_mute(&g, true, false).iter().all(|c| !matches!(c, Change::SourceMute { id, .. } if Some(*id) == g.by_name(razer).map(|n| n.id))), "a mic nobody picked is left alone");
        g.mic_pick = Some(razer.into());
        assert_eq!((g.my_mic().unwrap().name.as_str(), g.other_mic().unwrap().name.as_str()), (razer, razer));
        assert_eq!(plan_mic_mute(&g, true, false).iter().filter(|c| matches!(c, Change::SourceMute { on: true, .. })).count(), 2, "muted, and so is the Beacn mic");
        assert_eq!(g.output_of(&other_code(razer)).map(|n| n.name.as_str()), Some("alsa_output.usb-1532_Razer_Barracuda_X_2.4-00.analog-stereo"));
        assert_eq!(g.mic_of(&other_code(razer)).map(|n| n.name.as_str()), Some(razer));
        g.mic_pick = Some("bluez_input.AA_BB.0".into());
        assert_eq!(g.my_mic().unwrap().name, "bluez_input.AA_BB.0");
        // Unplugged: no mic at all rather than another one.
        g.mic_pick = Some("alsa_input.usb-Other-00.mono-fallback".into());
        assert!(g.my_mic().is_none());
        // Never one of Lantern's own.
        assert!(g.nodes.iter().filter(|n| n.name.starts_with(PREFIX)).all(|n| !could_be_my_mic(n)));
    }

    #[test]
    fn a_mic_muted_in_the_computers_settings_is_told_and_turned_on() {
        let (p, _) = loaded("shut-mic");
        let mut g = p.graph.clone();
        g.mic_pick = None;
        assert!(mic_shut(&g, false).is_empty());
        let id = g.my_mic().unwrap().id;
        let n = g.nodes.iter_mut().find(|n| n.id == id).unwrap();
        (n.muted, n.level) = (Some(true), Some(0.0));
        assert_eq!(mic_shut(&g, false), [Change::SourceMute { id, on: false }, Change::Level { id, level: 1.0 }]);
        assert!(mic_shut(&g, true).is_empty(), "muted here: that's told already");
    }

    #[test]
    fn two_mics_on_one_card_and_two_bluetooth_headsets_are_never_mixed_up() {
        let mic = |id: u32, name: &str| Node { id, name: name.into(), class: "Audio/Source".into(), ..Node::default() };
        let (one, two) = ("alsa_input.pci-0000_00_1f.3-platform-skl.HiFi__Mic1__source", "alsa_input.pci-0000_00_1f.3-platform-skl.HiFi__Mic2__source");
        let mut g = Graph { nodes: vec![mic(1, one), mic(2, two)], mic_pick: Some(two.into()), ..Graph::default() };
        assert_eq!(g.my_mic().map(|n| n.id), Some(2));
        assert_eq!(my_mics(&g).map(|n| n.id).collect::<Vec<_>>(), [2], "the built-in one isn't touched");
        assert_ne!(other_code(one), other_code(two));
        g.nodes.remove(1);
        assert!(g.my_mic().is_none(), "unplugged: the built-in one doesn't go live");
        let mut g = Graph { nodes: vec![mic(1, "bluez_input.AA:BB:CC:DD:EE:01")], mic_pick: Some("bluez_input.AA:BB:CC:DD:EE:02".into()), ..Graph::default() };
        assert!(g.my_mic().is_none() && my_mics(&g).next().is_none());
        // The same headset with another sound setup is still the same, but
        // with two that could be it, nobody guesses.
        g.mic_pick = Some("alsa_input.usb-Razer-00.mono-fallback".into());
        g.nodes = vec![mic(1, "alsa_input.usb-Razer-00.analog-stereo")];
        assert_eq!(g.my_mic().map(|n| n.id), Some(1));
        g.nodes = vec![mic(1, "alsa_input.usb-Razer-00.pro-input-0"), mic(2, "alsa_input.usb-Razer-00.pro-input-1")];
        assert!(g.my_mic().is_none());
        // A Beacn Headset is a mic like any other.
        let g = Graph { nodes: vec![mic(1, "alsa_input.usb-BEACN_Headset_1-00.mono-fallback")], ..Graph::default() };
        assert!(g.my_mic().is_none() && could_be_my_mic(&g.nodes[0]));
    }

    #[test]
    fn a_mic_muted_here_doesnt_stay_silent_for_every_other_app() {
        let mic = |id: u32, name: &str| Node { id, name: name.into(), class: "Audio/Source".into(), muted: Some(true), ..Node::default() };
        let (razer, cam) = ("alsa_input.usb-Razer-00.mono-fallback", "alsa_input.usb-Webcam-00.mono-fallback");
        let g = Graph { nodes: vec![mic(1, razer), mic(2, cam)], ..Graph::default() };
        // Muted, then another is picked: muted as long as the mute is on.
        let mut s = SoundSaved { mic_from: Some(razer.into()), mic_muted: true, ..SoundSaved::default() };
        s.leave_muted();
        s.mic_from = Some(cam.into());
        s.take_back();
        assert!(s.tend_left(&g).is_empty() && s.muted_left == [other_code(razer)]);
        // Kept over a start of Lantern.
        let file = std::env::temp_dir().join(format!("lantern-left-{}.json", std::process::id()));
        store(&file, &s).unwrap();
        assert_eq!(load(&file).muted_left, s.muted_left);
        let _ = std::fs::remove_file(&file);
        // Unplugged and open again when it's back: muted again.
        let mut open = g.clone();
        open.nodes[0].muted = Some(false);
        assert_eq!(s.tend_left(&open), [Change::SourceMute { id: 1, on: true }]);
        s.mic_muted = false;
        assert!(s.tend_left(&Graph::default()).is_empty() && s.muted_left.len() == 1, "unplugged: its turn comes later");
        assert_eq!(s.tend_left(&g), [Change::SourceMute { id: 1, on: false }], "only the one that was muted here");
        assert!(s.muted_left.is_empty() && s.tend_left(&g).is_empty(), "once");
        // Picked again before that: the mixer looks after it itself.
        (s.mic_from, s.mic_muted) = (Some(razer.into()), true);
        s.leave_muted();
        s.take_back();
        assert!(s.muted_left.is_empty());
    }
}

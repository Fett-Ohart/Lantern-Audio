// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Lantern Audio's channels and mixes on PawOS, which has no PipeWire but a
//! sound engine of its own (src/paw_engine.rs).
//!
//! The rest of the app stays as it is: it writes the same device file, asks
//! for the same graph (`pw-dump`'s form) and makes the same changes. Here
//! the file's sinks become the engine's made-up devices, and each loopback
//! one of its routes. A loopback that goes nowhere has no route at all.
//! The engine remembers both, so sound keeps its ways while Lantern Audio is
//! closed and after a restart of the PC.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::fx;
use crate::paw_engine::{self as eng, Engine, Guid, MICROPHONE, SPEAKERS, Set};
use crate::pw_config::{self, CHANNELS, MIX_CLASS, MIXES, PREFIX};
use crate::sound_graph::{Change, Graph, Node, to_dump};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

const NOBODY: Guid = [0; 16];
const OUTPUT: &str = "paw_output.";
const INPUT: &str = "paw_input.";

/// Which device in the engine is ours: the same one for a name, always.
pub fn guid_of(name: &str) -> Guid {
    let mut g = [0; 16];
    g.copy_from_slice(&Sha256::digest(format!("lantern audio device: {name}"))[..16]);
    g
}

/// Every device Lantern Audio can have in the engine.
fn all_ours() -> Vec<String> {
    let mut v: Vec<String> = (1..CHANNELS.len()).map(pw_config::channel_node).collect();
    v.extend((0..MIXES.len()).map(pw_config::mix_node));
    v.extend((1..MIXES.len()).map(pw_config::mix_mic_node));
    v.push(pw_config::surround_node());
    v.extend(fx::lanes().map(fx::sink));
    v
}

/// Lantern's silent places. There's nothing of them in the engine.
fn nowhere(name: &str) -> bool {
    name == pw_config::off_node() || name == pw_config::no_mic_node() || name == pw_config::no_output_node()
}

/// The names of another device, as an output and as a mic. Beacn's gear is
/// known by its name everywhere in Lantern.
fn names_of(d: &eng::Device) -> (String, String) {
    if d.name.to_ascii_lowercase().contains("beacn") {
        let n: String = d.name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        return (format!("alsa_output.usb-{n}-00.paw"), format!("alsa_input.usb-{n}-00.paw"));
    }
    let n = match d.id {
        SPEAKERS => "speakers".to_string(),
        MICROPHONE => "microphone".to_string(),
        id => id.iter().map(|b| format!("{b:02x}")).collect(),
    };
    (format!("{OUTPUT}{n}"), format!("{INPUT}{n}"))
}

/// A fader's place for how much gets through, and back, as PipeWire's tools
/// have it.
fn place_of(volume: f32) -> f32 {
    volume.max(0.0).cbrt()
}
fn volume_of(place: f32) -> f32 {
    place.clamp(0.0, 1.0).powi(3)
}

struct Made {
    name: String,
    description: String,
    class: String,
}

/// A loopback of the device file.
#[derive(Debug, Clone, PartialEq)]
struct Way {
    name: String,
    from: String,
    to: String,
    /// The same, as the file has them.
    home: (String, String),
    level: Option<f32>,
    muted: Option<bool>,
    /// Its route in the engine.
    placed: Option<(Guid, Guid)>,
}

impl Way {
    /// "All sound" on the speakers is the PC's own volume (src/pc_volume.rs):
    /// the way there is always fully open, or it would be turned down twice.
    fn volume(&self, to: Guid) -> f32 {
        if self.name == format!("{PREFIX}listen") && to == SPEAKERS { 1.0 } else { volume_of(self.level.unwrap_or(1.0)) }
    }
}

/// What the device file says: devices, mixes offered as mics (name,
/// description, mix) and ways.
#[derive(Default)]
struct Plan {
    made: Vec<Made>,
    mics: Vec<(String, String, String)>,
    ways: Vec<Way>,
}

/// Reads a file src/pw_config.rs wrote.
fn read_plan(text: &str) -> Plan {
    let mut p = Plan::default();
    let (mut name, mut description, mut from, mut class) = (String::new(), String::new(), String::new(), String::new());
    let mut capture = false;
    for line in text.lines().map(str::trim) {
        let plain = |v: &str| v.trim_matches('"').to_string();
        if line.starts_with("capture.props") {
            capture = true;
        } else if line.starts_with("playback.props") {
            (capture, class) = (false, String::new());
        } else if line.starts_with("{ factory") || line.starts_with("{ name") {
            (capture, name, from, class) = (false, String::new(), String::new(), String::new());
        } else if let Some(v) = line.strip_prefix("node.name = ") {
            name = plain(v);
        } else if let Some(v) = line.strip_prefix("node.description = ") {
            description = v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v).replace("\\\"", "\"").replace("\\\\", "\\");
        } else if let Some(v) = line.strip_prefix("media.class = ") {
            class = plain(v);
            if class == "Audio/Source" {
                p.mics.push((name.clone(), description.clone(), from.clone()));
            } else {
                p.made.push(Made { name: name.clone(), description: description.clone(), class: class.clone() });
            }
        } else if let Some(v) = line.strip_prefix("target.object = ") {
            if capture {
                from = plain(v);
            } else if let Some(n) = name.strip_suffix(".out") {
                let home = (from.clone(), plain(v));
                p.ways.push(Way { name: n.to_string(), from: home.0.clone(), to: home.1.clone(), home, level: None, muted: None, placed: None });
            }
        }
    }
    p
}

/// A program, as the person knows it.
#[derive(Clone, Default)]
pub struct Program {
    pub name: String,
    pub file: String,
    /// Lantern Audio itself (or its helper).
    pub ours: bool,
}

pub struct Sound<E> {
    pub engine: E,
    who: fn(u32) -> Program,
    config: Option<PathBuf>,
    plan: Plan,
    loaded: bool,
    ids: BTreeMap<String, u32>,
    programs: BTreeMap<u32, Program>,
    /// The last look at what isn't ours: names and devices, and the apps.
    others: Vec<(String, Guid)>,
    apps: BTreeMap<u32, eng::Player>,
    cookie: u64,
    rate: Option<u32>,
}

impl<E: Engine> Sound<E> {
    pub fn new(engine: E, config: Option<PathBuf>, who: fn(u32) -> Program) -> Self {
        let cookie = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
        Sound { engine, who, config, plan: Plan::default(), loaded: false, ids: BTreeMap::new(), programs: BTreeMap::new(), others: Vec::new(), apps: BTreeMap::new(), cookie, rate: None }
    }

    fn id(&mut self, name: &str) -> u32 {
        if let Some(i) = self.ids.get(name) {
            return *i;
        }
        let i = 30 + self.ids.len() as u32;
        self.ids.insert(name.to_string(), i);
        i
    }

    /// The device behind a node's name.
    pub fn device(&mut self, name: &str) -> Option<Guid> {
        if nowhere(name) {
            return None;
        }
        if name.starts_with(PREFIX) {
            return Some(guid_of(name));
        }
        if !self.others.iter().any(|(n, _)| n == name)
            && let Ok(d) = self.engine.devices()
        {
            self.see(&d);
        }
        self.others.iter().find(|(n, _)| n == name).map(|(_, g)| *g)
    }

    /// The app behind a node's number.
    pub fn app(&self, id: u32) -> Option<&eng::Player> {
        self.apps.get(&id)
    }

    fn see(&mut self, devices: &[eng::Device]) {
        let ours: Vec<Guid> = all_ours().iter().map(|n| guid_of(n)).collect();
        self.others.clear();
        for d in devices.iter().filter(|d| !ours.contains(&d.id)) {
            let (out, mic) = names_of(d);
            if d.kind & eng::PLAYS != 0 {
                self.others.push((out, d.id));
            }
            if d.kind & eng::RECORDS != 0 {
                self.others.push((mic, d.id));
            }
        }
    }

    /// Put a way where it should be in the engine.
    fn place(&mut self, i: usize) -> Result<(), String> {
        let w = self.plan.ways[i].clone();
        let want = if nowhere(&w.from) || nowhere(&w.to) { None } else { self.device(&w.from).zip(self.device(&w.to)) };
        if let Some(old) = w.placed.filter(|p| Some(*p) != want) {
            if !self.plan.ways.iter().enumerate().any(|(j, o)| j != i && o.placed == Some(old)) {
                // (Gone already is as good.)
                let _ = self.engine.delete_route(&old.0, &old.1);
            }
            self.plan.ways[i].placed = None;
        }
        if let Some((from, to)) = want {
            self.engine.set_route(&eng::Route { from, to, muted: w.muted.unwrap_or(false), volume: w.volume(to) })?;
            self.plan.ways[i].placed = want;
        }
        Ok(())
    }

    /// Where a way of this file may run in an engine that was left as it is:
    /// where it's on its way through the extras, or to another real device.
    fn find(&mut self, w: &Way, routes: &[eng::Route]) -> Option<(String, String, eng::Route)> {
        let (from, to) = &w.home;
        let mut froms = vec![from.clone()];
        let mut tos = vec![to.clone()];
        let others = |s: &Self, start: &str| s.others.iter().filter(|(n, _)| n.starts_with(start)).map(|(n, _)| n.clone()).collect::<Vec<_>>();
        let part = w.name.strip_prefix(PREFIX).unwrap_or("");
        if let Some(mix) = part.strip_prefix("route.").and_then(|r| r.rsplit_once('.')).and_then(|(_, m)| MIXES.iter().position(|x| *x == m)) {
            tos = vec![pw_config::mix_node(mix)];
        } else if part == "listen" || part == "portout" {
            tos.extend(others(self, OUTPUT));
            tos.extend(others(self, "alsa_output."));
        } else {
            tos.extend((1..CHANNELS.len()).map(pw_config::channel_node));
        }
        if from == &pw_config::no_mic_node() || !from.starts_with(PREFIX) {
            froms.extend(others(self, INPUT));
            froms.extend(others(self, "alsa_input."));
            if part.starts_with("route.mic.") {
                froms.push(fx::sink(fx::MIC));
            }
        }
        for id in fx::lanes().filter(|id| *id != fx::MIC) {
            let (a, b) = fx::way(id, None);
            if froms.contains(&a) {
                froms.push(b.clone());
            }
            if tos.contains(&b) {
                tos.push(a);
            }
        }
        for f in &froms {
            for t in &tos {
                if let (Some(a), Some(b)) = (self.device(f), self.device(t))
                    && let Some(r) = routes.iter().find(|r| r.from == a && r.to == b)
                {
                    return Some((f.clone(), t.clone(), r.clone()));
                }
            }
        }
        None
    }

    /// Learn from the engine where every way goes, and how loud.
    fn learn(&mut self, i: usize, routes: &[eng::Route]) {
        let w = self.plan.ways[i].clone();
        let there = w.placed.and_then(|(a, b)| routes.iter().find(|r| r.from == a && r.to == b).cloned()).map(|r| (w.from.clone(), w.to.clone(), r));
        let lost = w.placed.is_some() && there.is_none();
        let found = there.or_else(|| self.find(&w, routes));
        let w = &mut self.plan.ways[i];
        if let Some((from, to, r)) = found {
            (w.from, w.to, w.placed) = (from, to, Some((r.from, r.to)));
            w.muted = Some(r.muted);
            // (Only when it's another one: a fader's place comes back a hair
            // off from its cube.)
            if w.level.is_none() || (w.volume(r.to) - r.volume).abs() > 1e-4 {
                w.level = Some(place_of(r.volume));
                // An older version turned it down here.
                let open = eng::Route { volume: w.volume(r.to), ..r };
                if (open.volume - r.volume).abs() > 1e-4
                    && let Err(e) = self.engine.set_route(&open)
                {
                    log::warn!("the way to the speakers: {e}");
                }
            }
        } else if lost || w.level.is_none() {
            w.placed = None;
            w.to = pw_config::off_node();
        }
    }

    /// The first look: Lantern's devices are in the engine from last time.
    fn load(&mut self, devices: &[eng::Device]) -> Result<(), String> {
        let Some(text) = self.config.as_ref().and_then(|c| std::fs::read_to_string(c).ok()) else { return Ok(()) };
        if !devices.iter().any(|d| d.id == guid_of(&pw_config::mix_node(0))) {
            // The file is there, but not the devices (PawOS was set up again
            // and the person's files kept, say).
            return self.restart();
        }
        self.plan = read_plan(&text);
        let routes = self.engine.routes()?;
        for i in 0..self.plan.ways.len() {
            self.learn(i, &routes);
        }
        self.loaded = true;
        Ok(())
    }

    /// Make what the device file says (or take everything away without one).
    pub fn restart(&mut self) -> Result<(), String> {
        let text = self.config.as_ref().and_then(|c| std::fs::read_to_string(c).ok());
        let had = self.engine.devices()?;
        self.see(&had);
        let before = std::mem::take(&mut self.plan.ways);
        self.plan = text.as_deref().map(read_plan).unwrap_or_default();
        self.loaded = true;
        self.cookie += 1;
        self.rate = None;

        // Name, what programs see it as, and what it's called.
        let mut want: Vec<(String, u32, String)> = Vec::new();
        for m in self.plan.made.iter().filter(|m| !nowhere(&m.name)) {
            want.push((m.name.clone(), if m.class == MIX_CLASS { 0 } else { eng::PLAYS }, m.description.clone()));
        }
        for (name, description, _) in &self.plan.mics {
            want.push((name.clone(), eng::RECORDS, description.clone()));
        }
        if text.is_some() {
            want.push((fx::sink(fx::MIC), 0, "Your voice (Lantern Audio)".into()));
        }
        for name in all_ours() {
            let id = guid_of(&name);
            if had.iter().any(|d| d.id == id) && !want.iter().any(|w| w.0 == name) {
                self.engine.delete_device(&id)?;
            }
        }
        for (name, kind, description) in &want {
            self.engine.set_device(&guid_of(name), Set { name: Some(description), kind: Some(*kind), ..Set::default() })?;
        }
        for (name, _, mix) in &self.plan.mics {
            self.engine.set_route(&eng::Route { from: guid_of(mix), to: guid_of(name), muted: false, volume: 1.0 })?;
        }
        let routes = self.engine.routes()?;
        for i in 0..self.plan.ways.len() {
            if let Some(old) = before.iter().find(|w| w.name == self.plan.ways[i].name) {
                // It goes on as it was; the mixer moves it if it should.
                let home = self.plan.ways[i].home.clone();
                self.plan.ways[i] = Way { home, ..old.clone() };
                self.learn(i, &routes);
                continue;
            }
            let w = self.plan.ways[i].clone();
            if self.find(&w, &routes).is_some() {
                self.learn(i, &routes);
            } else {
                // A new one says nothing until the mixer has set its level.
                self.plan.ways[i].muted = Some(true);
                self.place(i)?;
            }
        }
        Ok(())
    }

    pub fn graph(&mut self) -> Result<Graph, String> {
        let mut devices = self.engine.devices()?;
        self.see(&devices);
        if !self.loaded {
            self.load(&devices)?;
            devices = self.engine.devices()?;
            self.see(&devices);
        }
        let routes = self.engine.routes()?;
        let players = self.engine.players()?;
        let mut g = Graph { cookie: Some(self.cookie), forced_rate: self.rate, ..Graph::default() };
        let mut by_guid: BTreeMap<Guid, String> = BTreeMap::new();

        for d in &devices {
            let (out, mic) = names_of(d);
            for (name, class, is) in [(out, "Audio/Sink", eng::PLAYS), (mic, "Audio/Source", eng::RECORDS)] {
                if d.kind & is == 0 || !self.others.iter().any(|(n, id)| *n == name && *id == d.id) {
                    continue;
                }
                by_guid.entry(d.id).or_insert_with(|| name.clone());
                let id = self.id(&name);
                g.nodes.push(Node { id, serial: id.into(), name, description: d.name.clone(), class: class.into(), level: Some(place_of(d.volume)), muted: Some(d.muted), ..Node::default() });
            }
        }
        for m in 0..self.plan.made.len() {
            let (name, description, class) = (self.plan.made[m].name.clone(), self.plan.made[m].description.clone(), self.plan.made[m].class.clone());
            let d = devices.iter().find(|d| d.id == guid_of(&name));
            if d.is_none() && !nowhere(&name) {
                continue;
            }
            by_guid.insert(guid_of(&name), name.clone());
            let id = self.id(&name);
            g.nodes.push(Node { id, serial: id.into(), name, description, class, level: Some(d.map_or(1.0, |d| place_of(d.volume))), muted: Some(d.is_some_and(|d| d.muted)), ..Node::default() });
        }
        for m in 0..self.plan.mics.len() {
            let (name, description, mix) = self.plan.mics[m].clone();
            let Some(d) = devices.iter().find(|d| d.id == guid_of(&name)) else { continue };
            by_guid.insert(d.id, name.clone());
            let (id, end) = (self.id(&name), format!("{name}.in"));
            let end_id = self.id(&end);
            g.nodes.push(Node { id, serial: id.into(), name, description, class: "Audio/Source".into(), level: Some(place_of(d.volume)), muted: Some(d.muted), ..Node::default() });
            g.nodes.push(Node { id: end_id, serial: end_id.into(), name: end.clone(), class: "Stream/Input/Audio".into(), ..Node::default() });
            link(&mut g, &mix, end);
        }
        let voice = fx::sink(fx::MIC);
        by_guid.insert(guid_of(&voice), voice.clone());

        self.apps.clear();
        let mut ends: Vec<(Guid, String)> = fx::lanes().flat_map(|l| [fx::end_in(l), fx::end_out(l)]).chain([fx::ear()]).map(|n| (guid_of(&n), n)).collect();
        ends.retain(|(id, _)| players.iter().any(|p| p.session == *id && p.active));
        self.programs.retain(|pid, _| players.iter().any(|p| p.pid == *pid));
        let mut comes: Vec<(String, String)> = Vec::new();
        for p in &players {
            let to = by_guid.get(&p.device).cloned();
            if let Some((_, name)) = ends.iter().find(|(id, _)| *id == p.session) {
                // An end of the extras' helper.
                let id = self.id(name);
                let class = match p.flow {
                    eng::IN => "Stream/Input/Audio",
                    _ if *name == voice => "Audio/Source/Internal",
                    _ => "Stream/Output/Audio",
                };
                let out = p.flow == eng::OUT && *name != voice;
                g.nodes.push(Node { id, serial: id.into(), name: name.clone(), class: class.into(), sends_to: to.clone().filter(|_| out).into_iter().collect(), ..Node::default() });
                if let Some(from) = to.filter(|_| p.flow == eng::IN) {
                    comes.push((from, name.clone()));
                }
                continue;
            }
            if p.flow != eng::OUT || p.pid == 0 {
                continue;
            }
            let who = self.who;
            let w = self.programs.entry(p.pid).or_insert_with(|| who(p.pid)).clone();
            if w.ours || w.name.is_empty() {
                continue;
            }
            let name = format!("app.{}.{}", p.pid, p.session.iter().map(|b| format!("{b:02x}")).collect::<String>());
            let id = self.id(&name);
            self.apps.insert(id, p.clone());
            g.nodes.push(Node { id, serial: id.into(), name, description: w.name.clone(), class: "Stream/Output/Audio".into(), app: w.name, binary: w.file, sends_to: to.into_iter().collect(), level: Some(place_of(p.volume)), muted: Some(p.muted), resting: !p.active });
        }
        for (from, end) in comes {
            link(&mut g, &from, end);
        }

        for i in 0..self.plan.ways.len() {
            self.learn(i, &routes);
            let w = self.plan.ways[i].clone();
            let (a, b) = (format!("{}.in", w.name), format!("{}.out", w.name));
            let (ia, ib) = (self.id(&a), self.id(&b));
            g.nodes.push(Node { id: ia, serial: ia.into(), name: a.clone(), class: "Stream/Input/Audio".into(), ..Node::default() });
            g.nodes.push(Node { id: ib, serial: ib.into(), name: b, class: "Stream/Output/Audio".into(), sends_to: vec![w.to], level: w.level, muted: w.muted, ..Node::default() });
            link(&mut g, &w.from, a);
        }

        for d in &devices {
            let name = by_guid.get(&d.id);
            if d.kind & eng::DEFAULT_PLAY != 0 {
                g.default_now = name.cloned();
                g.configured_default = name.filter(|_| d.id != SPEAKERS).cloned();
            }
            if d.kind & eng::DEFAULT_RECORD != 0 {
                g.configured_mic = name.filter(|_| d.id != MICROPHONE).cloned();
            }
        }
        Ok(g)
    }

    pub fn change(&mut self, c: &Change) -> Result<(), String> {
        let named = |s: &Self, id: u32| s.ids.iter().find(|(_, i)| **i == id).map(|(n, _)| n.clone()).ok_or_else(|| "no such node".to_string());
        match c {
            Change::Target { id, to } => {
                if !nowhere(to) && self.device(to).is_none() {
                    return Err("no such device".into());
                }
                if let Some(p) = self.apps.get(id).cloned() {
                    let to = self.device(to).ok_or("an app can't be sent nowhere")?;
                    return self.engine.send_player(&p, &to);
                }
                let name = named(self, *id)?;
                let (way, end) = name.rsplit_once('.').ok_or("not a way")?;
                let i = self.plan.ways.iter().position(|w| w.name == way).ok_or("no such way")?;
                match end {
                    "in" => self.plan.ways[i].from = to.clone(),
                    _ => self.plan.ways[i].to = to.clone(),
                }
                self.place(i)
            }
            Change::Level { id, level } => self.set(*id, Some(*level), None),
            Change::Mute { id, on } | Change::SourceMute { id, on } => self.set(*id, None, Some(*on)),
            Change::Forget { id } => {
                let p = self.apps.get(id).cloned().ok_or("no such app")?;
                self.engine.send_player(&p, &NOBODY)
            }
            Change::Default(name) => {
                let to = name.as_ref().map_or(Some(SPEAKERS), |n| self.device(n)).ok_or("no such output")?;
                self.engine.set_default(&to, eng::OUT)
            }
            Change::DefaultMic(name) => {
                let to = name.as_ref().map_or(Some(MICROPHONE), |n| self.device(n)).ok_or("no such mic")?;
                self.engine.set_default(&to, eng::IN)
            }
            // The engine always runs at 48 kHz, and changes every program's
            // sound to that itself.
            Change::ForceRate(r) => {
                self.rate = (*r != 0).then_some(*r);
                Ok(())
            }
        }
    }

    fn set(&mut self, id: u32, level: Option<f32>, muted: Option<bool>) -> Result<(), String> {
        if let Some(p) = self.apps.get(&id).cloned() {
            return self.engine.set_player(&p, level.map(volume_of), muted);
        }
        let name = self.ids.iter().find(|(_, i)| **i == id).map(|(n, _)| n.clone()).ok_or("no such node")?;
        if let Some(i) = name.strip_suffix(".out").and_then(|n| self.plan.ways.iter().position(|w| w.name == n)) {
            let w = &mut self.plan.ways[i];
            w.level = level.map(|l| l.clamp(0.0, 1.0)).or(w.level);
            w.muted = muted.or(w.muted);
            return self.place(i);
        }
        if nowhere(&name) {
            return Ok(());
        }
        let d = self.device(&name).ok_or("no such device")?;
        self.engine.set_device(&d, Set { volume: level.map(volume_of), muted, ..Set::default() })
    }

    pub fn dump(&mut self) -> Result<String, String> {
        Ok(to_dump(&self.graph()?))
    }
}

/// `from` sends into `end`.
fn link(g: &mut Graph, from: &str, end: String) {
    if let Some(n) = g.nodes.iter_mut().find(|n| n.name == from) {
        n.sends_to.push(end);
    }
}

#[cfg(windows)]
pub use real::{Real, Where, find_node};

#[cfg(windows)]
mod real {
    use super::*;
    use crate::fx_engine::Helper;
    use crate::paw_engine::Pipe;
    use crate::sound_graph::{Health, Tools};
    use std::sync::{LazyLock, Mutex, MutexGuard};

    /// One for the whole program: a node's number means the same to all.
    static SOUND: LazyLock<Mutex<Sound<Pipe>>> = LazyLock::new(|| Mutex::new(Sound::new(Pipe::default(), pw_config::config_path(), program)));

    fn sound() -> MutexGuard<'static, Sound<Pipe>> {
        SOUND.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What a node is to the engine.
    pub enum Where {
        Device(Guid),
        App(eng::Player),
    }
    /// By its name, or an app's by its number.
    pub fn find_node(name: &str) -> Option<Where> {
        match name.parse::<u32>() {
            Ok(id) => sound().app(id).cloned().map(Where::App),
            Err(_) => sound().device(name).map(Where::Device),
        }
    }

    #[derive(Default)]
    pub struct Real {
        helper: Helper,
    }

    impl Tools for Real {
        fn dump(&mut self) -> Result<String, String> {
            sound().dump()
        }
        fn apply(&mut self, c: &Change) -> Result<(), String> {
            sound().change(c)
        }
        fn restart(&mut self) -> Result<(), String> {
            sound().restart()
        }
        fn extras(&mut self, orders: &fx::Orders) -> Result<(), String> {
            self.helper.tell(orders)
        }
        fn extras_ok(&mut self) -> bool {
            self.helper.ok()
        }
        fn extras_ours(&mut self) -> bool {
            self.helper.there()
        }
        fn health(&mut self) -> Health {
            Health { failed: false, crashes: 0, ours: pw_config::config_path().is_some_and(|p| p.exists()) }
        }
        fn take_away(&mut self) -> Result<(), String> {
            let file = pw_config::config_path().ok_or("no settings folder")?;
            pw_config::remove_at(&file).map_err(|e| e.to_string())?;
            sound().restart()
        }
    }

    type Handle = *mut std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn QueryFullProcessImageNameW(p: Handle, flags: u32, name: *mut u16, len: *mut u32) -> i32;
        fn CloseHandle(h: Handle) -> i32;
    }
    #[link(name = "version")]
    unsafe extern "system" {
        fn GetFileVersionInfoSizeW(file: *const u16, zero: *mut u32) -> u32;
        fn GetFileVersionInfoW(file: *const u16, zero: u32, len: u32, data: *mut u8) -> i32;
        fn VerQueryValueW(data: *const u8, what: *const u16, at: *mut *const u16, len: *mut u32) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// What the program's maker calls it.
    fn described(file: &str) -> Option<String> {
        let path = wide(file);
        // SAFETY: strings end with a zero, the buffer is as long as said, and
        // what VerQueryValue points to lies inside it.
        unsafe {
            let n = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
            if n == 0 {
                return None;
            }
            // (Holds numbers of two bytes.)
            let mut data = vec![0u16; n as usize / 2 + 1];
            let base = data.as_mut_ptr().cast::<u8>();
            if GetFileVersionInfoW(path.as_ptr(), 0, n, base) == 0 {
                return None;
            }
            let (mut at, mut len) = (std::ptr::null(), 0);
            let lang = if VerQueryValueW(base, wide("\\VarFileInfo\\Translation").as_ptr(), &mut at, &mut len) != 0 && len >= 4 { (*at, *at.add(1)) } else { (0x409, 0x4b0) };
            let what = wide(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", lang.0, lang.1));
            if VerQueryValueW(base, what.as_ptr(), &mut at, &mut len) == 0 || len == 0 {
                return None;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(at, len as usize));
            Some(s.trim_matches(['\0', ' ']).to_string()).filter(|s| !s.is_empty())
        }
    }

    fn program(pid: u32) -> Program {
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: a buffer as long as it says; the handle is closed again.
        let ok = unsafe {
            let p = OpenProcess(0x1000, 0, pid);
            if p.is_null() {
                return Program::default();
            }
            let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(p);
            ok
        };
        if !ok {
            return Program::default();
        }
        let path = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let file = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Program { name: described(&path.to_string_lossy()).unwrap_or(stem), ours: std::env::current_exe().is_ok_and(|me| me == path), file }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paw_engine::Route;
    use crate::pw_config::Layout;
    use crate::sound_graph::{Mixer, listening_device, parse, plan};

    #[derive(Default)]
    struct Fake {
        devices: Vec<eng::Device>,
        routes: Vec<Route>,
        players: Vec<eng::Player>,
        writes: usize,
    }
    impl Fake {
        fn new() -> Self {
            let real = |id, kind, name: &str| eng::Device { id, kind: kind | eng::REAL, volume: 1.0, name: name.into(), ..Default::default() };
            Fake { devices: vec![real(SPEAKERS, eng::PLAYS | eng::DEFAULT_PLAY, "Razer Barracuda X"), real(MICROPHONE, eng::RECORDS | eng::DEFAULT_RECORD, "Razer Barracuda X")], ..Fake::default() }
        }
        fn player(pid: u32) -> eng::Player {
            eng::Player { session: [pid as u8; 16], pid, active: true, volume: 1.0, device: SPEAKERS, ..Default::default() }
        }
    }
    impl Engine for Fake {
        fn devices(&mut self) -> Result<Vec<eng::Device>, String> {
            Ok(self.devices.clone())
        }
        fn device(&mut self, id: &Guid) -> Result<eng::Device, String> {
            self.devices.iter().find(|d| d.id == *id).cloned().ok_or("none".into())
        }
        fn routes(&mut self) -> Result<Vec<Route>, String> {
            Ok(self.routes.clone())
        }
        fn players(&mut self) -> Result<Vec<eng::Player>, String> {
            Ok(self.players.clone())
        }
        fn set_device(&mut self, id: &Guid, set: Set) -> Result<(), String> {
            self.writes += 1;
            if !self.devices.iter().any(|d| d.id == *id) {
                self.devices.push(eng::Device { id: *id, volume: 1.0, name: set.name.ok_or("no name")?.into(), kind: set.kind.ok_or("no kind")?, ..Default::default() });
            }
            let d = self.devices.iter_mut().find(|d| d.id == *id).unwrap();
            if let Some(n) = set.name { d.name = n.into() }
            if let Some(k) = set.kind { d.kind = k }
            if let Some(v) = set.volume { d.volume = v }
            if let Some(m) = set.muted { d.muted = m }
            Ok(())
        }
        fn delete_device(&mut self, id: &Guid) -> Result<(), String> {
            self.devices.retain(|d| d.id != *id);
            self.routes.retain(|r| r.from != *id && r.to != *id);
            Ok(())
        }
        fn set_default(&mut self, id: &Guid, flow: u32) -> Result<(), String> {
            let bit = if flow == eng::OUT { eng::DEFAULT_PLAY } else { eng::DEFAULT_RECORD };
            for d in &mut self.devices {
                d.kind = d.kind & !bit | if d.id == *id { bit } else { 0 };
            }
            Ok(())
        }
        fn set_route(&mut self, r: &Route) -> Result<(), String> {
            self.writes += 1;
            if !self.devices.iter().any(|d| d.id == r.from) || !self.devices.iter().any(|d| d.id == r.to) {
                return Err("no such device".into());
            }
            self.routes.retain(|o| (o.from, o.to) != (r.from, r.to));
            self.routes.push(r.clone());
            Ok(())
        }
        fn delete_route(&mut self, from: &Guid, to: &Guid) -> Result<(), String> {
            self.routes.retain(|o| (o.from, o.to) != (*from, *to));
            Ok(())
        }
        fn send_player(&mut self, p: &eng::Player, to: &Guid) -> Result<(), String> {
            let to = if *to == NOBODY { SPEAKERS } else { *to };
            self.players.iter_mut().find(|o| o.pid == p.pid).ok_or("no app")?.device = to;
            Ok(())
        }
        fn set_player(&mut self, p: &eng::Player, volume: Option<f32>, muted: Option<bool>) -> Result<(), String> {
            let p = self.players.iter_mut().find(|o| o.pid == p.pid).ok_or("no app")?;
            p.volume = volume.unwrap_or(p.volume);
            p.muted = muted.unwrap_or(p.muted);
            Ok(())
        }
    }

    fn who(pid: u32) -> Program {
        Program { name: format!("Game {pid}"), file: "game.exe".into(), ours: pid == 1 }
    }

    struct Rig {
        s: Sound<Fake>,
        m: Mixer,
        dir: PathBuf,
    }
    impl Rig {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("lantern-paw-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let conf = dir.join("50-lantern-audio.conf");
            Rig { s: Sound::new(Fake::new(), Some(conf), who), m: Mixer::default(), dir }
        }
        fn look(&mut self) -> Graph {
            let mut g = parse(&self.s.dump().unwrap());
            // (Fett's headset, picked by hand.)
            g.mic_pick = Some("paw_input.microphone".into());
            g
        }
        fn switch_on(&mut self) {
            let g = self.look();
            let l: Layout = self.m.layout(g.my_mic().map(|n| n.name.clone()), listening_device(&g, None));
            pw_config::write_at(self.s.config.as_ref().unwrap(), &l).unwrap();
            self.s.restart().unwrap();
        }
        fn sync(&mut self) -> usize {
            let g = self.look();
            let (mic, listen) = (g.my_mic().map(|n| n.name.clone()), listening_device(&g, None));
            let c = plan(&g, &self.m, mic.as_deref(), listen.as_deref());
            for c in &c {
                self.s.change(c).unwrap();
            }
            c.len()
        }
        fn settle(&mut self) {
            for _ in 0..200 {
                if self.sync() == 0 {
                    return;
                }
            }
            panic!("it never settles");
        }
        fn route(&self, from: &str, to: &str) -> Option<&Route> {
            let g = |n: &str| match n {
                "speakers" => SPEAKERS,
                "microphone" => MICROPHONE,
                n => guid_of(&format!("{PREFIX}{n}")),
            };
            self.s.engine.routes.iter().find(|r| r.from == g(from) && r.to == g(to))
        }
    }
    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn the_device_file_becomes_devices_and_routes() {
        let mut r = Rig::new("make");
        assert!(!r.look().has_lantern(), "nothing before it's switched on");
        assert!(r.s.engine.routes.is_empty() && r.s.engine.devices.len() == 2);
        r.switch_on();
        assert!(r.s.engine.routes.iter().filter(|x| x.to == SPEAKERS || x.from == MICROPHONE).all(|x| x.muted), "nothing is loud before its level is set");
        r.settle();
        let named = |id| r.s.engine.devices.iter().find(|d| d.id == guid_of(id)).cloned();
        let game = named("lantern_audio.channel.game").unwrap();
        assert_eq!((game.kind, game.name.as_str()), (eng::PLAYS, "Game (Lantern Audio)"));
        assert_eq!(named("lantern_audio.mix.you").unwrap().kind, 0, "mixes are nobody else's business");
        assert_eq!(named("lantern_audio.mic.stream").unwrap().kind, eng::RECORDS);
        assert!(named("lantern_audio.off").is_none() && named("lantern_audio.nomic").is_none());
        // Game is heard, and goes to the stream, and from there to the mic.
        assert!(!r.route("channel.game", "mix.you").unwrap().muted);
        assert!(r.route("mix.stream", "mic.stream").is_some() && r.route("mix.you", "speakers").is_some());
        let mic = r.route("microphone", "mix.stream").unwrap();
        assert!(!mic.muted);
        assert!(r.route("microphone", "mix.you").is_none(), "an unticked way has no route");
        let writes = r.s.engine.writes;
        assert_eq!(r.sync(), 0);
        assert_eq!(r.s.engine.writes, writes, "a look changes nothing");
    }

    #[test]
    fn faders_ticks_and_mutes_reach_the_engine() {
        let mut r = Rig::new("faders");
        r.switch_on();
        r.settle();
        r.m.stream[5] = 0.5;
        r.m.you_muted[3] = true;
        r.m.routes[0].replace_range(0..1, "1");
        r.settle();
        assert!((r.route("channel.game", "mix.stream").unwrap().volume - 0.125).abs() < 1e-3);
        assert!(r.route("channel.music", "mix.you").unwrap().muted);
        assert!(r.route("microphone", "mix.you").is_some());
        r.m.routes[0].replace_range(0..1, "0");
        r.settle();
        assert!(r.route("microphone", "mix.you").is_none());
    }

    /// The PC's own volume does it (src/pc_volume.rs).
    #[test]
    fn all_sound_is_never_turned_down_twice() {
        let mut r = Rig::new("twice");
        r.switch_on();
        r.m.you[0] = 0.5;
        r.settle();
        assert_eq!(r.route("mix.you", "speakers").unwrap().volume, 1.0);
        // As an older version left it, with the fader where it is now.
        let old = r.route("mix.you", "speakers").unwrap().clone();
        r.s.engine.set_route(&Route { volume: 0.125, ..old }).unwrap();
        r.settle();
        assert_eq!(r.route("mix.you", "speakers").unwrap().volume, 1.0);
        r.m.you_muted[0] = true;
        r.settle();
        assert!(r.route("mix.you", "speakers").unwrap().muted);
    }

    #[test]
    fn everything_is_known_again_when_the_app_comes_back() {
        let mut r = Rig::new("again");
        r.switch_on();
        r.m.you[5] = 0.3;
        r.settle();
        // The app ended; the engine kept it all. (And its helper went
        // without a word: Music's sound still goes by way of its extras.)
        let engine = std::mem::take(&mut r.s.engine);
        r.s = Sound::new(engine, r.s.config.clone(), who);
        let old = r.route("channel.music", "mix.you").unwrap().clone();
        r.s.engine.delete_route(&old.from, &old.to).unwrap();
        r.s.engine.set_route(&Route { from: guid_of(&fx::sink("music")), ..old }).unwrap();
        let routes = r.s.engine.routes.len();
        let g = r.look();
        assert_eq!(fx::taken(&g), ["music"]);
        assert!((g.by_name("lantern_audio.route.game.you.out").unwrap().level.unwrap() - 0.3).abs() < 1e-3);
        r.settle();
        assert!(r.route("channel.music", "mix.you").is_some() && r.route("fx.music", "mix.you").is_none());
        assert_eq!(r.s.engine.routes.len(), routes);
        // Another name, or a restart, leaves every way as it is.
        r.m.names[2] = "Talking".into();
        let before = r.s.engine.routes.clone();
        r.switch_on();
        assert_eq!(r.s.engine.routes.len(), before.len());
        assert!(before.iter().all(|x| r.s.engine.routes.contains(x)), "nothing was heard of it");
        assert!(r.s.engine.devices.iter().any(|d| d.name == "Talking (Lantern Audio)"));
        // Switched off: only what was there before is left.
        std::fs::remove_file(r.s.config.as_ref().unwrap()).unwrap();
        r.s.restart().unwrap();
        assert!(r.s.engine.routes.is_empty() && r.s.engine.devices.len() == 2);
    }

    #[test]
    fn apps_move_to_channels_and_the_default_follows() {
        let mut r = Rig::new("apps");
        r.s.engine.players = vec![Fake::player(7), Fake::player(1)];
        r.switch_on();
        r.settle();
        let g = r.look();
        assert_eq!(g.apps().iter().map(|a| a.app.as_str()).collect::<Vec<_>>(), ["Game 7"], "Lantern's own sound isn't an app");
        let id = g.apps()[0].id;
        assert_eq!(g.apps()[0].sends_to, ["paw_output.speakers"]);
        r.s.change(&Change::Target { id, to: pw_config::channel_node(4) }).unwrap();
        r.s.change(&Change::Level { id, level: 0.5 }).unwrap();
        let g = r.look();
        assert_eq!(g.apps()[0].sends_to, [pw_config::channel_node(4)]);
        assert!((g.apps()[0].level.unwrap() - 0.5).abs() < 1e-3);
        r.s.change(&Change::Forget { id }).unwrap();
        assert_eq!(r.look().apps()[0].sends_to, ["paw_output.speakers"]);
        assert_eq!((g.default_now.as_deref(), g.configured_default), (Some("paw_output.speakers"), None));
        r.s.change(&Change::Default(Some(pw_config::channel_node(5)))).unwrap();
        let g = r.look();
        assert_eq!(g.default_now, Some(pw_config::channel_node(5)));
        assert_eq!(g.configured_default, g.default_now);
        r.s.change(&Change::Default(None)).unwrap();
        assert_eq!(r.look().default_now.as_deref(), Some("paw_output.speakers"));
        assert!(r.s.change(&Change::Target { id, to: "gone".into() }).is_err());
    }

    #[test]
    fn a_lane_of_the_helper_is_seen_and_used() {
        let mut r = Rig::new("lanes");
        r.switch_on();
        r.settle();
        let id = |n: &str| guid_of(&format!("{PREFIX}{n}"));
        let end = |name: String, flow, device| eng::Player { session: guid_of(&name), pid: 9, flow, active: true, volume: 1.0, device, ..Default::default() };
        r.s.engine.players = vec![
            end(fx::end_in("game"), eng::IN, id("channel.game")),
            end(fx::end_out("game"), eng::OUT, id("fx.game")),
            end(fx::end_in(fx::MIC), eng::IN, MICROPHONE),
            end(fx::end_out(fx::MIC), eng::OUT, id("fx.mic")),
        ];
        let mut g = r.look();
        assert!(fx::helper_there(&g) && g.apps().is_empty());
        g.through = vec!["game".into(), fx::MIC.into()];
        for c in plan(&g, &r.m, g.my_mic().map(|n| n.name.clone()).as_deref(), Some("paw_output.speakers")) {
            r.s.change(&c).unwrap();
        }
        assert!(r.route("fx.game", "mix.you").is_some() && r.route("channel.game", "mix.you").is_none());
        assert!(r.route("fx.mic", "mix.stream").is_some() && r.route("microphone", "mix.stream").is_none(), "others hear the finished voice");
        assert_eq!(fx::taken(&r.look()), ["game", "mic"]);
        // The helper went: everything straight again.
        r.s.engine.players.clear();
        // (The finished voice goes with the helper, as on Linux.)
        assert_eq!(fx::stranded(&r.look()), ["game"]);
        r.settle();
        assert!(r.route("channel.game", "mix.you").is_some() && r.route("microphone", "mix.stream").is_some());
    }
}

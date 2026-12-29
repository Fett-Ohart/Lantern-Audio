// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The channels' extras: background noise removal, an EQ, a noise gate and
//! dipping while someone talks (ducking) for each channel, and a limiter for the Stream mix. This
//! file has the person's settings and decides, from what PipeWire shows,
//! when sound goes through the helper that does the work
//! (src/fx_engine.rs) and when it goes straight.
//!
//! Without extras nothing here runs and the sound takes the same way as
//! before. With them:
//!
//! - a channel's routes listen to `lantern_audio.fx.<channel>`, where the
//!   helper plays the channel's sound after working on it;
//! - the routes into the Stream mix play into `lantern_audio.fx.stream`,
//!   and the helper plays that, limited, into the Stream mix;
//! - the surround output's way into its channel listens to
//!   `lantern_audio.fx.surround`, where the helper plays it for two ears
//!   (src/surround.rs).
//!
//! - with a sound picked for listening ("More bass"), the way from Your mix
//!   to the listening device listens to `lantern_audio.fx.hear`, where the
//!   helper plays Your mix with that EQ. Only what the person hears: a
//!   recording of Your mix, or Lantern Link sending it, stays as it was.
//!
//! - a mic that isn't Beacn's has its voice work done by the helper: the
//!   mic's routes listen to `lantern_audio.fx.mic`, a mic the helper makes
//!   for the finished voice, or to the real one while the helper isn't there.
//!
//! Sound is only ever sent that way once the helper is seen to be linked at
//! both ends, and it's sent straight again whenever it isn't. The device
//! file always has the straight way, so a restart of PipeWire or a computer
//! without Lantern Audio running just means no extras, never silence.

use crate::dsp::{BANDS, EQ_MAX, EQ_MIN};
use crate::pw_config::{self, CHANNELS, PREFIX};
use crate::sound_graph::Graph;
use crate::voice::VoiceSet;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub const STREAM: &str = "stream";
/// The lane that does the voice work for a mic that isn't Beacn's
/// (src/voice.rs).
pub const MIC: &str = CHANNELS[0];
/// The lane that turns the surround output's eight channels into two.
pub const SURROUND: &str = "surround";
/// The lane between Your mix and the listening device.
pub const HEAR: &str = "hear";

/// Limits and starting points, in dB. The pages use the same ones.
pub const GATE_RANGE: (f32, f32) = (-70.0, -20.0);
pub const DUCK_RANGE: (f32, f32) = (3.0, 30.0);
pub const LIMIT_RANGE: (f32, f32) = (-20.0, -1.0);

/// One channel's extras.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelFx {
    /// Take background noise out of a voice (src/clean.rs).
    pub clean: bool,
    pub eq: [f32; BANDS],
    pub gate: bool,
    pub gate_at: f32,
    pub duck: bool,
    pub duck_by: f32,
}

impl Default for ChannelFx {
    fn default() -> Self {
        ChannelFx { clean: false, eq: [0.0; BANDS], gate: false, gate_at: -45.0, duck: false, duck_by: 12.0 }
    }
}

/// The sounds to pick from for listening, and what each does to the six bands
/// at full strength (dB, at 80, 250, 800, 2500, 6000 and 12000 Hz). The first
/// is none. The pages have the names.
pub const SOUNDS: [(&str, [f32; BANDS]); 6] = [
    ("normal", [0.0; BANDS]),
    ("bass", [6.0, 2.0, 0.0, 0.0, 0.0, 0.0]),
    ("voices", [-6.0, -3.0, 0.0, 4.0, 2.0, 0.0]),
    ("bright", [0.0, 0.0, 0.0, 1.5, 4.0, 6.0]),
    ("soft", [0.0, 0.0, 0.0, -3.0, -6.0, -8.0]),
    ("less-boom", [-9.0, -5.0, 0.0, 0.0, 0.0, 0.0]),
];

/// How everything sounds on whatever the person listens on: one of `SOUNDS`,
/// how strong, and a switch to compare. The same in every mixer setup.
#[derive(Debug, Clone, PartialEq)]
pub struct Hear {
    pub sound: String,
    pub strength: f32,
    pub on: bool,
}

impl Default for Hear {
    fn default() -> Self {
        Hear { sound: SOUNDS[0].0.into(), strength: 0.6, on: true }
    }
}

impl Hear {
    /// From the page or the settings file; anything odd keeps its default.
    pub fn from_json(v: &Value) -> Self {
        let d = Hear::default();
        Hear {
            sound: v.get("sound").and_then(Value::as_str).filter(|s| SOUNDS.iter().any(|(n, _)| n == s)).map_or(d.sound, String::from),
            strength: number(v.get("strength"), (0.0, 1.0), d.strength),
            on: v.get("on").and_then(Value::as_bool).unwrap_or(d.on),
        }
    }
    pub fn to_json(&self) -> Value {
        json!({ "sound": self.sound, "strength": self.strength, "on": self.on })
    }
    fn lane(&self) -> Option<LaneSet> {
        let (_, full) = SOUNDS.iter().find(|(n, _)| *n == self.sound)?;
        let eq = full.map(|g| (g * self.strength).clamp(EQ_MIN, EQ_MAX));
        if !self.on || eq.iter().all(|g| *g == 0.0) {
            return None;
        }
        // Never louder than without it: what the boosts add is taken off the
        // whole. (Hearing safety, and so on and off compare fairly.)
        let trim = (-crate::dsp::louder_by(&eq)).min(0.0);
        Some(LaneSet { eq, trim, limit: Some(0.0), ..LaneSet::default() })
    }
}

/// Every channel's extras, Main Out first (it has only the limiter, and the
/// mic none: a Beacn mic does its own work, and any other has `voice`).
#[derive(Debug, Clone, PartialEq)]
pub struct Fx {
    pub ch: Vec<ChannelFx>,
    pub limit: bool,
    pub limit_at: f32,
    /// The surround output is on. (Saved with the mixer itself, as it's the
    /// same in every setup.)
    pub surround: bool,
    /// The sound picked for listening. (Saved beside the mixer, src/
    /// sound_graph.rs, as it's the same in every setup.)
    pub hear: Hear,
    /// The voice work for the mixer's mic, when it isn't Beacn's. (Saved in
    /// the profiles, src/hub.rs, like a Beacn mic's own settings.)
    pub voice: Option<VoiceSet>,
}

impl Default for Fx {
    fn default() -> Self {
        Fx { ch: vec![ChannelFx::default(); CHANNELS.len() + 1], limit: false, limit_at: -6.0, surround: false, hear: Hear::default(), voice: None }
    }
}

fn number(v: Option<&Value>, range: (f32, f32), otherwise: f32) -> f32 {
    v.and_then(Value::as_f64).map(|x| x as f32).filter(|x| x.is_finite()).map_or(otherwise, |x| x.clamp(range.0, range.1))
}

impl Fx {
    /// From the page or the settings file; anything odd keeps its default.
    pub fn from_json(v: &Value) -> Self {
        let mut fx = Fx::default();
        for (c, v) in fx.ch.iter_mut().zip(v.get("ch").and_then(Value::as_array).into_iter().flatten()) {
            for (b, x) in c.eq.iter_mut().zip(v.get("eq").and_then(Value::as_array).into_iter().flatten()) {
                *b = number(Some(x), (EQ_MIN, EQ_MAX), 0.0);
            }
            c.clean = v.get("clean").and_then(Value::as_bool).unwrap_or(false);
            c.gate = v.get("gate").and_then(Value::as_bool).unwrap_or(false);
            c.gate_at = number(v.get("gateAt"), GATE_RANGE, c.gate_at);
            c.duck = v.get("duck").and_then(Value::as_bool).unwrap_or(false);
            c.duck_by = number(v.get("duckBy"), DUCK_RANGE, c.duck_by);
        }
        fx.limit = v.get("limit").and_then(Value::as_bool).unwrap_or(false);
        fx.limit_at = number(v.get("limitAt"), LIMIT_RANGE, fx.limit_at);
        fx
    }

    pub fn to_json(&self) -> Value {
        json!({
            "ch": self.ch.iter().map(|c| json!({ "clean": c.clean, "eq": c.eq, "gate": c.gate, "gateAt": c.gate_at, "duck": c.duck, "duckBy": c.duck_by })).collect::<Vec<_>>(),
            "limit": self.limit, "limitAt": self.limit_at,
        })
    }

    /// The lanes these settings need, by name.
    pub fn lanes(&self) -> BTreeMap<String, LaneSet> {
        let mut out = BTreeMap::new();
        // (Not Main Out or the mic.)
        for (i, name) in CHANNELS.iter().enumerate().skip(1) {
            let Some(c) = self.ch.get(i + 1) else { continue };
            if c.clean || c.gate || c.duck || c.eq.iter().any(|g| *g != 0.0) {
                out.insert(name.to_string(), LaneSet { clean: c.clean, eq: c.eq, gate: c.gate.then_some(c.gate_at), duck: c.duck.then_some(c.duck_by), ..LaneSet::default() });
            }
        }
        if self.limit {
            out.insert(STREAM.into(), LaneSet { limit: Some(self.limit_at), ..LaneSet::default() });
        }
        if self.surround {
            out.insert(SURROUND.into(), LaneSet { surround: true, ..LaneSet::default() });
        }
        if let Some(v) = &self.voice {
            out.insert(MIC.into(), LaneSet { voice: Some(v.clone()), ..LaneSet::default() });
        }
        if let Some(l) = self.hear.lane() {
            out.insert(HEAR.into(), l);
        }
        out
    }

    /// Whether any extra is on.
    pub fn any(&self) -> bool {
        !self.lanes().is_empty()
    }
}

/// What the helper is told about one lane.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LaneSet {
    /// Eight channels as if from speakers around the listener, not only mixed
    /// down to two.
    pub surround: bool,
    pub clean: bool,
    pub eq: [f32; BANDS],
    pub gate: Option<f32>,
    pub duck: Option<f32>,
    pub limit: Option<f32>,
    /// All of it quieter by this much (dB, 0 or below).
    pub trim: f32,
    /// Only on the mic's lane: its voice work, and the mic it comes from.
    pub voice: Option<VoiceSet>,
    pub from: Option<String>,
}

impl LaneSet {
    /// A lane that's kept in place with nothing turned on. The limiter's own
    /// few milliseconds stay in, at full scale, so that they never have to be
    /// put in or taken out while something plays.
    fn kept(id: &str) -> LaneSet {
        LaneSet { limit: (id == STREAM || id == HEAR).then_some(0.0), ..LaneSet::default() }
    }

    /// The same lane doing nothing: what it starts and ends with, so sound
    /// moves over to it, and back, without a change in loudness.
    fn flat(&self) -> LaneSet {
        LaneSet { limit: self.limit.map(|_| 0.0), voice: self.voice.as_ref().map(|_| VoiceSet::flat()), from: self.from.clone(), ..LaneSet::default() }
    }
}

/// Everything the helper is told, whole each time.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Orders {
    pub lanes: BTreeMap<String, LaneSet>,
    /// The mic to hear talking on, when a channel dips for it.
    pub mic: Option<String>,
}

impl Orders {
    /// The same lanes doing nothing, with nobody listening to the mic.
    pub fn flat(&self) -> Orders {
        Orders { lanes: self.lanes.iter().map(|(id, l)| (id.clone(), l.flat())).collect(), mic: None }
    }
    pub fn to_line(&self) -> String {
        let lanes: Vec<Value> = self.lanes.iter().map(|(id, l)| json!({ "id": id, "surround": l.surround, "clean": l.clean, "eq": l.eq, "gate": l.gate, "duck": l.duck, "limit": l.limit, "trim": l.trim, "voice": l.voice.as_ref().map(VoiceSet::to_json), "from": l.from })).collect();
        json!({ "lanes": lanes, "mic": self.mic }).to_string()
    }
    /// None for anything that isn't a whole, sound order.
    pub fn from_line(line: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(line).ok()?;
        let mut lanes = BTreeMap::new();
        for l in v.get("lanes")?.as_array()? {
            let id = l.get("id")?.as_str().filter(|i| *i == STREAM || *i == SURROUND || *i == HEAR || *i == MIC || CHANNELS[1..].contains(i))?;
            let flag = |key: &str| l.get(key).and_then(Value::as_bool).unwrap_or(false);
            let part = |key: &str, range| l.get(key).filter(|v| v.is_number()).map(|v| number(Some(v), range, range.0));
            let mut eq = [0.0; BANDS];
            for (b, x) in eq.iter_mut().zip(l.get("eq")?.as_array()?) {
                *b = number(Some(x), (EQ_MIN, EQ_MAX), 0.0);
            }
            let node = |v: &Value| v.as_str().filter(|m| pw_config::usable_node_name(m)).map(String::from);
            let (voice, from) = if id == MIC { (Some(VoiceSet::from_json(l.get("voice")?)?), Some(node(l.get("from")?)?)) } else { (None, None) };
            lanes.insert(id.to_string(), LaneSet { voice, from, surround: flag("surround"), clean: flag("clean"), eq, gate: part("gate", GATE_RANGE), duck: part("duck", (0.0, DUCK_RANGE.1)), limit: part("limit", (LIMIT_RANGE.0, 0.0)), trim: number(l.get("trim"), (EQ_MIN, 0.0), 0.0) });
        }
        let mic = v.get("mic").and_then(Value::as_str).filter(|m| pw_config::usable_node_name(m)).map(String::from);
        Some(Orders { lanes, mic })
    }
}

/// Lantern Audio's own sink for a lane: where a channel's worked-on sound
/// comes out, and where sound for the Stream mix goes in.
pub fn sink(id: &str) -> String {
    format!("{PREFIX}fx.{id}")
}
/// The helper's two ends for a lane.
pub fn end_in(id: &str) -> String {
    format!("{PREFIX}fxrun.{id}.in")
}
pub fn end_out(id: &str) -> String {
    // (The mic's lane plays into nothing: it's a mic of its own, which the
    // mixer's mic routes listen to in place of the real one.)
    if id == MIC {
        return sink(id);
    }
    format!("{PREFIX}fxrun.{id}.out")
}

/// The helper's ear on the mic.
pub fn ear() -> String {
    format!("{PREFIX}fxrun.ear.in")
}

/// Where a lane's sound comes from and where the helper plays it. (`mic`: the
/// mic of the mic's own lane.)
pub fn way(id: &str, mic: Option<&str>) -> (String, String) {
    if id == MIC {
        return (mic.map(String::from).unwrap_or_else(pw_config::no_mic_node), sink(id));
    }
    match CHANNELS.iter().position(|c| *c == id) {
        Some(i) => (pw_config::channel_node(i), sink(id)),
        None if id == SURROUND => (pw_config::surround_node(), sink(id)),
        None if id == HEAR => (pw_config::mix_node(0), sink(id)),
        None => (sink(STREAM), pw_config::mix_node(1)),
    }
}

/// Lantern's sinks for every lane, for the device file.
pub fn all_ids() -> impl Iterator<Item = &'static str> {
    CHANNELS[1..].iter().copied().chain([STREAM, SURROUND, HEAR])
}

/// Every lane there can be: those, and the mic's, which needs no sink.
pub fn lanes() -> impl Iterator<Item = &'static str> {
    all_ids().chain([MIC])
}

/// The end of the way to the listening device that Your mix goes into.
pub fn listen_in() -> String {
    format!("{PREFIX}listen.in")
}

fn sends(g: &Graph, from: &str, to: &str) -> bool {
    g.by_name(from).is_some_and(|n| n.sends_to.iter().any(|t| t == to))
}

/// The helper is linked at both ends of this lane.
fn ready(g: &Graph, id: &str, mic: Option<&str>) -> bool {
    let (from, to) = way(id, mic);
    sends(g, &from, &end_in(id)) && if id == MIC { g.by_name(&to).is_some() } else { sends(g, &end_out(id), &to) }
}

/// Sound already runs all the way through it (and to its ear), so moving the
/// mixer's sound over doesn't have to wait for anything to wake up.
fn warm(g: &Graph, id: &str, mic: Option<&str>) -> bool {
    let runs = |n: &str| g.by_name(n).is_some_and(|n| !n.resting);
    runs(&end_in(id)) && runs(&end_out(id)) && runs(&sink(id)) && mic.is_none_or(|m| sends(g, m, &ear()) && runs(&ear()))
}

/// How long to wait for that. With nothing playing it may never run, and
/// then nobody hears the move either.
const WARM_UP: Duration = Duration::from_secs(3);

/// Any of the mixer's own sound takes this lane now.
fn used(g: &Graph, id: &str) -> bool {
    let route = |n: &str| n.starts_with(&format!("{PREFIX}route.")) || id == HEAR && n == listen_in();
    if id == STREAM {
        let s = sink(STREAM);
        g.nodes.iter().any(|n| route(&n.name) && n.sends_to.contains(&s))
    } else {
        g.by_name(&sink(id)).is_some_and(|n| n.sends_to.iter().any(|t| route(t)))
    }
}

/// The lanes the mixer's sound takes now, whoever's helper does them.
pub fn taken(g: &Graph) -> Vec<String> {
    lanes().filter(|id| used(g, id)).map(String::from).collect()
}

/// The lanes that sound still goes to with no helper there to pass it on.
pub fn stranded(g: &Graph) -> Vec<String> {
    if helper_there(g) { Vec::new() } else { taken(g) }
}

/// A helper is there (this app's, or one that's still finishing).
pub fn helper_there(g: &Graph) -> bool {
    g.nodes.iter().any(|n| n.name.starts_with(&format!("{PREFIX}fxrun.")))
}

/// How long a lane that's being turned off gets to ease back to doing
/// nothing before sound goes straight again (80 dB, a shut gate, at
/// the steps in src/dsp.rs, and a little).
pub const EASE_OFF: Duration = Duration::from_millis(2200);

/// How long a lane that isn't working yet is looked at often.
const HURRY: Duration = Duration::from_secs(15);

/// How long nothing moves to a lane after one broke: the helper has let go of
/// the sound and stopped by then, and a new one can start.
const AFTER_BREAK: Duration = Duration::from_secs(5);

struct Lane {
    set: LaneSet,
    /// The mixer's sound goes through it, so it can do its work.
    live: bool,
    /// Its sound was sent this way (and may not have got there yet).
    sent: bool,
    leaving: Option<Instant>,
    /// When it was last working, or asked for.
    since: Instant,
}

/// Follows the settings and the graph from one look to the next.
#[derive(Default)]
pub struct Runner {
    lanes: BTreeMap<String, Lane>,
    /// When a lane broke: the helper is on its way out, or gone.
    broke: Option<Instant>,
    /// Listen to this mic instead of the Beacn one (for the live test).
    #[cfg(test)]
    pub ear_on: Option<String>,
}

/// What one look came to.
#[derive(Debug, PartialEq, Default)]
pub struct Look {
    /// What the helper should be doing now (no lanes: it can go).
    pub orders: Orders,
    /// The lanes the mixer's sound should take.
    pub through: Vec<String>,
    /// Something is under way: look again soon.
    pub soon: bool,
    /// Lanes that were working and stopped by themselves: what they held
    /// down must not come back all at once.
    pub lost: Vec<String>,
}

impl Runner {
    /// `kept`: the lanes that stay in place whatever is turned on or off.
    /// Moving sound to another way leaves a hole of up to a third of a
    /// second (measured on a real PipeWire: the old link goes before the new
    /// one carries sound). So a lane that was used once stays, and turning
    /// extras on and off only eases their work in and out.
    /// With `hold`, no lane's sound moves over yet: levels are still on their
    /// way up, and the hole a move leaves would look like sound that's gone.
    pub fn look(&mut self, g: &Graph, fx: &Fx, kept: &[String], hold: bool, now: Instant) -> Look {
        let mut wanted = fx.lanes();
        for id in kept {
            wanted.entry(id.clone()).or_insert_with(|| LaneSet::kept(id));
        }
        // Without its sink (a device file from before the extras) a lane
        // has to wait for the next sound restart, and so does one whose
        // channel was added back and isn't loaded yet.
        // The mic's own lane is only for one that isn't Beacn's, and goes
        // with it.
        let other = g.other_mic().map(|n| n.name.clone());
        if let Some(l) = wanted.get_mut(MIC) {
            l.from.clone_from(&other);
        }
        wanted.retain(|id, l| (if id == MIC { l.voice.is_some() && l.from.is_some() } else { g.by_name(&sink(id)).is_some() }) && g.by_name(&way(id, l.from.as_deref()).0).is_some());
        // Another mic was picked: the ways let go of the one before first (see
        // below), then the new one takes its place from the beginning, in the
        // same look, so the helper always has something to do and stays.
        let gone = |l: &Lane| l.set.from.as_deref().is_none_or(|m| g.by_name(m).is_none());
        let mut swaps = false;
        if let Some(l) = self.lanes.get(MIC)
            && wanted.get(MIC).is_some_and(|w| w.from != l.set.from)
        {
            if !used(g, MIC) || gone(l) || l.leaving.is_some_and(|t| now.duration_since(t) >= EASE_OFF) {
                self.lanes.remove(MIC);
            } else {
                wanted.remove(MIC);
                swaps = true;
            }
        }
        for (id, set) in &wanted {
            let l = self.lanes.entry(id.clone()).or_insert_with(|| Lane { set: set.clone(), live: false, sent: false, leaving: None, since: now });
            l.set = set.clone();
            l.leaving = None;
        }
        let mut out = Look { soon: swaps, ..Look::default() };
        self.broke = self.broke.filter(|t| now.saturating_duration_since(*t) < AFTER_BREAK);
        let hold = hold || self.broke.is_some();
        let mic = g.my_mic().map(|n| n.name.clone());
        #[cfg(test)]
        let mic = self.ear_on.clone().or(mic);
        self.lanes.retain(|id, l| {
            let used = used(g, id);
            let ready = ready(g, id, l.set.from.as_deref());
            if !wanted.contains_key(id) {
                l.set = l.set.flat();
                let since = *l.leaving.get_or_insert(now);
                // Gone once nothing takes it (at once if it never did).
                let eased = now.duration_since(since) >= EASE_OFF;
                let goes = if id == MIC {
                    // The mixer moves off it first, and it goes at a later
                    // look: letting go of it while it's heard would take the
                    // helper seconds. (At once if the mic was unplugged.)
                    !used || eased || gone(l)
                } else {
                    !used && (!l.live || eased)
                };
                if goes {
                    return false;
                }
                out.soon = true;
            }
            // It moves over once the way through runs, and then stays.
            let ear = mic.as_deref().filter(|_| l.set.duck.is_some());
            // (A mic has nothing to run for before somebody listens.)
            let moves = l.sent || !hold && (id == MIC || warm(g, id, ear) || now.saturating_duration_since(l.since) >= WARM_UP);
            let through = ready && moves && l.leaving.is_none_or(|t| id != MIC && now.duration_since(t) < EASE_OFF);
            l.sent = through;
            if ear.is_some() {
                // The ear is opened now, not once the sound is there.
                out.orders.mic.clone_from(&mic);
            }
            if l.live && !ready && id != MIC {
                out.lost.push(id.clone());
            }
            l.live = through && used;
            if l.live {
                l.since = now;
            }
            // (Not for ever: with nothing ticked to go to the stream, its
            // lane never gets any work.)
            out.soon |= !l.live && now.saturating_duration_since(l.since) < HURRY;
            if through {
                out.through.push(id.clone());
            }
            out.orders.lanes.insert(id.clone(), if l.live || id == STREAM {
                // (A limiter only turns down, so it's at work from the start.)
                l.set.clone()
            } else {
                l.set.flat()
            });
            true
        });
        if !out.lost.is_empty() {
            // The helper sends the others' sound straight too, and stops. All
            // of it lets go here as well, or the two would move it to and fro.
            self.broke = Some(now);
            out.through.clear();
            for (id, l) in &mut self.lanes {
                if l.live {
                    out.lost.push(id.clone());
                }
                (l.sent, l.live) = (false, false);
            }
        }
        out.soon |= self.broke.is_some();
        out
    }
}

/// The changes that send everything straight again, whatever the settings:
/// the helper's last act when Lantern Audio itself has gone. `mic`: the one
/// the mic's lane worked on.
pub fn straighten(g: &Graph, mic: Option<&str>) -> Vec<crate::sound_graph::Change> {
    use crate::sound_graph::Change;
    let mut out = Vec::new();
    for (i, name) in CHANNELS.iter().enumerate().skip(1) {
        let Some(s) = g.by_name(&sink(name)) else { continue };
        for t in s.sends_to.iter().filter(|t| t.starts_with(&format!("{PREFIX}route."))) {
            out.extend(g.by_name(t).map(|n| Change::Target { id: n.id, to: pw_config::channel_node(i) }));
        }
    }
    if let Some(s) = g.by_name(&sink(MIC)) {
        let to = mic.filter(|m| g.by_name(m).is_some()).map(String::from).unwrap_or_else(pw_config::no_mic_node);
        for t in s.sends_to.iter().filter(|t| t.starts_with(&format!("{PREFIX}route."))) {
            out.extend(g.by_name(t).map(|n| Change::Target { id: n.id, to: to.clone() }));
        }
    }
    let end = format!("{}.in", pw_config::surround_route());
    if g.by_name(&sink(SURROUND)).is_some_and(|s| s.sends_to.contains(&end)) {
        out.extend(g.by_name(&end).map(|n| Change::Target { id: n.id, to: pw_config::surround_node() }));
    }
    if g.by_name(&sink(HEAR)).is_some_and(|s| s.sends_to.contains(&listen_in())) {
        out.extend(g.by_name(&listen_in()).map(|n| Change::Target { id: n.id, to: pw_config::mix_node(0) }));
    }
    let s = sink(STREAM);
    out.extend(g.nodes.iter().filter(|n| n.name.starts_with(&format!("{PREFIX}route.")) && n.sends_to.contains(&s)).map(|n| Change::Target { id: n.id, to: pw_config::mix_node(1) }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_graph::{Mixer, Pretend, Tools, parse, plan};

    fn loaded(name: &str) -> Pretend {
        loaded_as(name, &Mixer::default())
    }
    fn with_surround(name: &str) -> Pretend {
        let mut m = Mixer::default();
        m.fx.surround = true;
        loaded_as(name, &m)
    }
    fn loaded_as(name: &str, m: &Mixer) -> Pretend {
        let d = std::env::temp_dir().join(format!("lantern-fx-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let conf = d.join("50-lantern-audio.conf");
        pw_config::write_at(&conf, &m.layout(None, None)).unwrap();
        let mut p = Pretend::new(Some(conf));
        p.restart().unwrap();
        p
    }

    /// One look, the helper told, and the mixer's changes made.
    fn go(p: &mut Pretend, r: &mut Runner, m: &Mixer, now: Instant) -> Look {
        let mut g = parse(&p.dump().unwrap());
        let look = r.look(&g, &m.fx, &[], false, now);
        let _ = p.extras(&look.orders);
        g.through = look.through.clone();
        let mic = g.my_mic().map(|n| n.name.clone());
        for c in plan(&g, m, mic.as_deref(), None) {
            p.apply(&c).unwrap();
        }
        look
    }

    fn heard_through(p: &mut Pretend, id: &str) -> bool {
        used(&parse(&p.dump().unwrap()), id)
    }

    #[test]
    fn settings_come_back_as_saved_and_odd_ones_are_held_in() {
        let mut fx = Fx::default();
        fx.ch[2] = ChannelFx { clean: true, eq: [1.0, -2.0, 0.0, 6.0, -12.0, 0.5], gate: true, gate_at: -50.0, duck: true, duck_by: 9.0 };
        (fx.limit, fx.limit_at) = (true, -3.0);
        assert_eq!(Fx::from_json(&fx.to_json()), fx);
        assert_eq!(Fx::from_json(&Value::Null), Fx::default());
        let odd = json!({ "ch": [{}, {}, { "eq": [99, -99, "x", null], "gate": 1, "gateAt": 5, "duck": true, "duckBy": -5 }, 7], "limit": true, "limitAt": 50 });
        let fx = Fx::from_json(&odd);
        assert_eq!(fx.ch.len(), 9);
        assert_eq!(fx.ch[2], ChannelFx { clean: false, eq: [6.0, -12.0, 0.0, 0.0, 0.0, 0.0], gate: false, gate_at: -20.0, duck: true, duck_by: 3.0 });
        assert_eq!(fx.limit_at, -1.0);
    }

    #[test]
    fn orders_survive_the_trip_and_nothing_else_is_obeyed() {
        let mut o = Orders { mic: Some("alsa_input.usb-Beacn".into()), ..Orders::default() };
        o.lanes.insert("chat".into(), LaneSet { clean: true, eq: [1.0; BANDS], gate: Some(-45.0), duck: Some(12.0), trim: -2.0, ..LaneSet::default() });
        o.lanes.insert(STREAM.into(), LaneSet { limit: Some(-6.0), ..LaneSet::default() });
        o.lanes.insert(SURROUND.into(), LaneSet { surround: true, ..LaneSet::default() });
        assert_eq!(Orders::from_line(&o.to_line()).as_ref(), Some(&o));
        let flat = o.flat();
        assert!(flat.mic.is_none() && flat.lanes["chat"] == LaneSet::default() && flat.lanes[STREAM].limit == Some(0.0) && flat.flat() == flat);
        assert_eq!(Orders::from_line(&Orders::default().to_line()), Some(Orders::default()));
        for bad in ["", "{}", "[]", r#"{"lanes":[{"id":"mic","eq":[]}]}"#, r#"{"lanes":[{"id":"../x","eq":[]}]}"#, r#"{"lanes":[{"id":"chat"}]}"#] {
            assert_eq!(Orders::from_line(bad), None, "{bad}");
        }
        // Never one of Lantern's own nodes as the mic, and no louder than allowed.
        let o = Orders::from_line(r#"{"lanes":[{"id":"chat","eq":[400]}],"mic":"lantern_audio.mix.you"}"#).unwrap();
        assert_eq!((o.mic, o.lanes["chat"].eq[0]), (None, EQ_MAX));
    }

    #[test]
    fn nothing_on_means_nothing_runs() {
        let mut p = loaded("off");
        let look = go(&mut p, &mut Runner::default(), &Mixer::default(), Instant::now());
        assert_eq!(look, Look::default());
        assert!(!parse(&p.dump().unwrap()).nodes.iter().any(|n| n.name.contains("fxrun")));
    }

    #[test]
    fn a_lane_starts_doing_nothing_and_eases_off_before_it_goes() {
        let (mut p, mut r, mut m) = (loaded("ease"), Runner::default(), Mixer::default());
        m.fx.ch[2].eq[0] = -12.0;
        m.fx.ch[2].duck = true;
        let t = Instant::now();
        let look = go(&mut p, &mut r, &m, t);
        // The helper is asked first, flat, and no sound goes that way yet.
        assert!(look.through.is_empty() && look.soon && !heard_through(&mut p, "chat"));
        assert_eq!(look.orders.lanes["chat"], LaneSet::default());
        let look = go(&mut p, &mut r, &m, t);
        assert!(look.through == ["chat"] && heard_through(&mut p, "chat"));
        assert_eq!(look.orders.lanes["chat"], LaneSet::default(), "flat until the sound is there");
        let look = go(&mut p, &mut r, &m, t);
        assert!(look.orders.lanes["chat"].eq[0] == -12.0 && look.orders.lanes["chat"].duck == Some(12.0) && !look.soon);
        assert!(look.orders.mic.is_some_and(|m| m.contains("Beacn")));
        // Off: flat first, still through, then straight, then gone.
        m.fx = Fx::default();
        let look = go(&mut p, &mut r, &m, t);
        assert!(look.orders.lanes["chat"] == LaneSet::default() && look.through == ["chat"] && look.soon);
        let later = t + EASE_OFF;
        let look = go(&mut p, &mut r, &m, later);
        assert!(look.through.is_empty() && look.orders.lanes.contains_key("chat") && !heard_through(&mut p, "chat"));
        assert_eq!(go(&mut p, &mut r, &m, later), Look::default());
        assert!(!parse(&p.dump().unwrap()).nodes.iter().any(|n| n.name.contains("fxrun")));
        // Turned on and off again before any sound took it: gone at once.
        m.fx.limit = true;
        go(&mut p, &mut r, &m, later);
        m.fx.limit = false;
        assert_eq!(go(&mut p, &mut r, &m, later), Look::default());
    }

    #[test]
    fn when_the_helper_stops_the_sound_goes_straight_at_the_next_look() {
        let (mut p, mut r, mut m) = (loaded("stops"), Runner::default(), Mixer::default());
        m.fx.ch[5].gate = true;
        m.fx.limit = true;
        let t = Instant::now();
        for _ in 0..3 {
            go(&mut p, &mut r, &m, t);
        }
        assert!(heard_through(&mut p, "game") && heard_through(&mut p, STREAM));
        p.helper_fails = true;
        let _ = p.extras(&Orders::default());
        let look = go(&mut p, &mut r, &m, t);
        assert!(look.through.is_empty() && !heard_through(&mut p, "game") && !heard_through(&mut p, STREAM));
        assert_eq!(look.lost, ["game", STREAM], "said once, so they come back gently");
        assert!(go(&mut p, &mut r, &m, t).lost.is_empty());
        // And back through once it's there again and the old one has surely
        // gone, flat to begin with.
        p.helper_fails = false;
        go(&mut p, &mut r, &m, t);
        assert!(go(&mut p, &mut r, &m, t).through.is_empty());
        let t = t + AFTER_BREAK;
        let look = go(&mut p, &mut r, &m, t);
        assert!(look.through.len() == 2 && look.orders.lanes["game"] == LaneSet::default());
        assert!(heard_through(&mut p, "game"));
        go(&mut p, &mut r, &m, t);
        // One lane breaks: the helper lets go of them all, and so do we.
        for n in &mut p.graph.nodes {
            n.sends_to.retain(|t| *t != end_in("game"));
        }
        let look = go(&mut p, &mut r, &m, t);
        assert!(look.lost == ["game", STREAM] && look.through.is_empty() && look.soon, "{look:?}");
        assert!(go(&mut p, &mut r, &m, t).through.is_empty() && !heard_through(&mut p, STREAM));
    }

    #[test]
    fn sound_moves_over_only_once_the_way_through_runs() {
        let (mut p, mut m) = (loaded("warm"), Mixer::default());
        (m.fx.ch[2].duck, m.fx.limit) = (true, true);
        let look = |p: &mut Pretend, r: &mut Runner, resting: &[String], now: Instant| {
            let mut g = parse(&p.dump().unwrap());
            for n in g.nodes.iter_mut().filter(|n| resting.contains(&n.name)) {
                n.resting = true;
            }
            let look = r.look(&g, &m.fx, &[], false, now);
            p.extras(&look.orders).unwrap();
            look
        };
        let t = Instant::now();
        let mut r = Runner::default();
        let first = look(&mut p, &mut r, &[], t);
        assert!(first.orders.mic.is_some() && first.orders.lanes["chat"].duck.is_none(), "the ear opens first, and nothing dips yet");
        assert!(first.orders.lanes[STREAM].limit.is_some(), "a limiter works before any sound reaches it");
        // Either lane waits for its own way through, the dip for its ear too.
        assert_eq!(look(&mut p, &mut r, &[ear(), sink(STREAM)], t).through, Vec::<String>::new());
        assert_eq!(look(&mut p, &mut r, &[ear()], t).through, [STREAM]);
        assert_eq!(look(&mut p, &mut r, &[sink(STREAM)], t).through, ["chat", STREAM], "once moved, it stays");
        assert_eq!(look(&mut p, &mut r, &[end_in("chat"), ear()], t).through, ["chat", STREAM]);
        // With nothing playing it may never run: moved after a while.
        let mut r = Runner::default();
        let asleep = [end_in("chat"), end_out(STREAM)];
        look(&mut p, &mut r, &asleep, t);
        assert!(look(&mut p, &mut r, &asleep, t).through.is_empty());
        assert_eq!(look(&mut p, &mut r, &asleep, t + WARM_UP).through, ["chat", STREAM]);
    }

    #[test]
    fn a_lane_thats_kept_moves_no_sound_when_extras_go_on_and_off() {
        let (mut p, mut m, mut r) = (loaded("kept"), Mixer::default(), Runner::default());
        let kept = ["chat".to_string(), STREAM.to_string()];
        let t = Instant::now();
        let mut look = |p: &mut Pretend, m: &Mixer| {
            let mut g = parse(&p.dump().unwrap());
            let look = r.look(&g, &m.fx, &kept, false, t + EASE_OFF * 9);
            p.extras(&look.orders).unwrap();
            g.through = look.through.clone();
            let c = plan(&g, m, g.my_mic().map(|n| n.name.clone()).as_deref(), None);
            for c in &c {
                p.apply(c).unwrap();
            }
            (look, c.len())
        };
        for _ in 0..4 {
            look(&mut p, &m);
        }
        let (idle, moved) = look(&mut p, &m);
        assert!(idle.through == ["chat", STREAM] && !idle.soon && moved == 0);
        assert!(idle.orders.mic.is_none(), "nobody listens to the mic for nothing");
        assert_eq!(idle.orders.lanes["chat"], LaneSet::default());
        for on in [true, false, true, false] {
            (m.fx.ch[2].duck, m.fx.ch[2].eq[1], m.fx.limit) = (on, if on { -6.0 } else { 0.0 }, on);
            let (l, moved) = look(&mut p, &m);
            assert!(moved == 0 && l.through == ["chat", STREAM] && !l.soon && l.orders.mic.is_some() == on);
            assert_eq!((l.orders.lanes["chat"].duck.is_some(), l.orders.lanes[STREAM].limit), (on, Some(if on { -6.0 } else { 0.0 })));
        }
    }

    #[test]
    fn a_warm_lane_waits_while_its_held() {
        let (mut p, mut r, mut m) = (loaded("held"), Runner::default(), Mixer::default());
        m.fx.ch[2].gate = true;
        let t = Instant::now();
        let mut look = |hold: bool, now: Instant| {
            let g = parse(&p.dump().unwrap());
            let l = r.look(&g, &m.fx, &[], hold, now);
            p.extras(&l.orders).unwrap();
            l.through
        };
        for late in [Duration::ZERO, WARM_UP * 2] {
            assert!(look(true, t).is_empty() && look(true, t + late).is_empty());
        }
        assert_eq!(look(false, t), ["chat"]);
        assert_eq!(look(true, t), ["chat"], "once moved, it stays");
    }

    #[test]
    fn a_channel_added_back_waits_for_the_restart_and_opens_no_mic() {
        let (mut p, mut r, mut m) = (loaded("back"), Runner::default(), Mixer::default());
        m.fx.ch[2].duck = true;
        p.graph.nodes.retain(|n| n.name != pw_config::channel_node(1));
        let g = parse(&p.dump().unwrap());
        assert!(g.by_name(&sink("chat")).is_some());
        for _ in 0..3 {
            assert_eq!(r.look(&g, &m.fx, &["chat".into()], false, Instant::now()), Look::default());
        }
    }

    #[test]
    fn a_lane_nothing_goes_to_isnt_looked_at_often_for_ever() {
        let (mut p, mut r, mut m) = (loaded("idle"), Runner::default(), Mixer::default());
        m.routes[1] = "00000000".into();
        m.fx.limit = true;
        let t = Instant::now();
        assert!(go(&mut p, &mut r, &m, t).soon && go(&mut p, &mut r, &m, t).soon);
        assert!(!go(&mut p, &mut r, &m, t + HURRY).soon);
    }

    /// The surround output's lane: eight channels to two on the way into its
    /// channel, and a plain mixdown whenever the helper isn't there.
    #[test]
    fn surround_goes_through_the_helper_only_while_its_on_and_loaded() {
        let end = format!("{}.in", pw_config::surround_route());
        let from = |p: &mut Pretend| parse(&p.dump().unwrap()).nodes.into_iter().filter(|n| n.sends_to.contains(&end)).map(|n| n.name).collect::<Vec<_>>();
        let t = Instant::now();
        let mut m = Mixer::default();
        m.fx.surround = true;
        // Turned on, but the sound isn't restarted yet: there's nothing to do.
        let (mut p, mut r) = (loaded("surround-early"), Runner::default());
        assert_eq!(go(&mut p, &mut r, &m, t), Look::default());
        let (mut p, mut r) = (with_surround("surround"), Runner::default());
        for _ in 0..3 {
            go(&mut p, &mut r, &m, t);
        }
        assert_eq!(from(&mut p), [sink(SURROUND)]);
        assert!(p.orders.lanes[SURROUND].surround);
        // Off: it eases to a plain mixdown first, and then goes straight.
        m.fx.surround = false;
        go(&mut p, &mut r, &m, t);
        assert!(!p.orders.lanes[SURROUND].surround && from(&mut p) == [sink(SURROUND)]);
        for i in 0..3 {
            go(&mut p, &mut r, &m, t + EASE_OFF + Duration::from_millis(i));
        }
        assert_eq!(from(&mut p), [pw_config::surround_node()]);
        assert!(p.orders.lanes.is_empty());
    }

    /// The sound picked for listening: between Your mix and the listening
    /// device, so nobody else and no recording gets it.
    #[test]
    fn a_picked_sound_is_only_on_the_way_to_the_listening_device() {
        let from = |p: &mut Pretend| parse(&p.dump().unwrap()).nodes.into_iter().filter(|n| n.sends_to.contains(&listen_in())).map(|n| n.name).collect::<Vec<_>>();
        let (mut p, mut r, mut m) = (loaded("hear"), Runner::default(), Mixer::default());
        let t = Instant::now();
        go(&mut p, &mut r, &m, t);
        assert!(p.orders.lanes.is_empty() && from(&mut p) == [pw_config::mix_node(0)], "nothing picked, nothing runs");
        m.fx.hear.sound = "bass".into();
        for _ in 0..3 {
            go(&mut p, &mut r, &m, t);
        }
        assert_eq!(from(&mut p), [sink(HEAR)]);
        let l = p.orders.lanes[HEAR].clone();
        assert!(l.eq[0] > 3.0 && l.trim < 0.0 && l.limit == Some(0.0) && p.orders.lanes.len() == 1);
        assert_eq!(taken(&parse(&p.dump().unwrap())), [HEAR]);
        // Switched off to compare: it eases to nothing and then goes straight.
        m.fx.hear.on = false;
        go(&mut p, &mut r, &m, t);
        assert!(p.orders.lanes[HEAR].eq == [0.0; BANDS] && p.orders.lanes[HEAR].trim == 0.0 && from(&mut p) == [sink(HEAR)]);
        for i in 0..3 {
            go(&mut p, &mut r, &m, t + EASE_OFF + Duration::from_millis(i));
        }
        assert!(from(&mut p) == [pw_config::mix_node(0)] && p.orders.lanes.is_empty());
        // A device file from before it: nothing changes.
        let (mut p, mut r) = (loaded("hear-old"), Runner::default());
        p.graph.nodes.retain(|n| n.name != sink(HEAR));
        m.fx.hear.on = true;
        assert_eq!(go(&mut p, &mut r, &m, t), Look::default());
    }

    #[test]
    fn a_picked_sound_comes_back_as_saved_and_odd_ones_are_none() {
        let h = Hear { sound: "voices".into(), strength: 0.25, on: false };
        assert_eq!(Hear::from_json(&h.to_json()), h);
        assert_eq!(Hear::from_json(&Value::Null), Hear::default());
        let odd = Hear::from_json(&json!({ "sound": "louder", "strength": 9, "on": "yes" }));
        assert_eq!(odd, Hear { sound: "normal".into(), strength: 1.0, on: true });
        assert!(odd.lane().is_none() && Hear { sound: "bass".into(), strength: 0.0, on: true }.lane().is_none());
        // Kept in the sound settings, for every mixer setup.
        let f = std::env::temp_dir().join(format!("lantern-hear-{}.json", std::process::id()));
        let mut s = crate::sound_graph::SoundSaved { hear: h.clone(), ..Default::default() };
        crate::sound_graph::store(&f, &s).unwrap();
        assert_eq!(crate::sound_graph::load(&f).hear, h);
        let _ = std::fs::remove_file(&f);
        s.hear.on = true;
        assert!(s.keep_ways() && s.ways() == [HEAR] && !s.keep_ways() && s.in_use().fx.lanes().len() == 1);
    }

    #[test]
    fn the_helpers_last_act_puts_every_route_straight() {
        let (mut p, mut r, mut m) = (with_surround("straight"), Runner::default(), Mixer::default());
        let plain = |p: &mut Pretend| {
            let mut v: Vec<_> = parse(&p.dump().unwrap()).nodes.into_iter().filter(|n| !n.name.contains("fxrun")).map(|mut n| { n.sends_to.retain(|t| !t.contains("fxrun")); n.sends_to.sort(); (n.name, n.sends_to) }).collect();
            v.sort();
            v
        };
        let t = Instant::now();
        go(&mut p, &mut r, &m, t);
        let before = plain(&mut p);
        (m.fx.limit, m.fx.surround, m.fx.hear.sound) = (true, true, "bass".into());
        for c in &mut m.fx.ch {
            c.gate = true;
        }
        for _ in 0..3 {
            go(&mut p, &mut r, &m, t);
        }
        assert!(all_ids().all(|id| heard_through(&mut p, id)));
        assert_ne!(plain(&mut p), before);
        for c in straighten(&parse(&p.dump().unwrap()), None) {
            p.apply(&c).unwrap();
        }
        assert_eq!(plain(&mut p), before);
        assert!(straighten(&parse(&p.dump().unwrap()), None).is_empty());
    }

    #[test]
    fn a_device_file_from_before_the_extras_changes_nothing() {
        let (mut p, mut r, mut m) = (loaded("old"), Runner::default(), Mixer::default());
        p.graph.nodes.retain(|n| !n.name.contains(".fx."));
        m.fx.limit = true;
        m.fx.ch[2].gate = true;
        assert_eq!(go(&mut p, &mut r, &m, Instant::now()), Look::default());
    }

    const RAZER: &str = "alsa_input.usb-1532_Razer_Barracuda_X_2.4-00.mono-fallback";

    /// The same as `go`, with the person's pick of a mic.
    fn go_with(p: &mut Pretend, r: &mut Runner, m: &Mixer, pick: Option<&str>, now: Instant) -> (Look, Graph) {
        let read = |p: &mut Pretend| Graph { mic_pick: pick.map(String::from), ..parse(&p.dump().unwrap()) };
        let mut g = read(p);
        let look = r.look(&g, &m.fx, &[], false, now);
        let helped = p.extras(&look.orders).is_ok();
        g.through = look.through.clone();
        // (As the worker does.)
        g.through.retain(|t| helped || t != MIC);
        let mic = g.my_mic().map(|n| n.name.clone());
        for c in plan(&g, m, mic.as_deref(), None) {
            p.apply(&c).unwrap();
        }
        let g = Graph { through: look.through.clone(), ..read(p) };
        (look, g)
    }
    /// What the ways from the mic into the mixes listen to.
    fn mic_ways(g: &Graph) -> Vec<String> {
        let ends: Vec<_> = g.nodes.iter().filter(|n| n.name.starts_with("lantern_audio.route.mic.") && n.name.ends_with(".in")).map(|n| n.name.clone()).collect();
        assert!(!ends.is_empty(), "no ways from the mic: {:?}", g.nodes.iter().map(|n| &n.name).collect::<Vec<_>>());
        ends.iter().map(|e| g.nodes.iter().find(|n| n.sends_to.contains(e)).map(|n| n.name.clone()).unwrap_or_default()).collect()
    }

    #[test]
    fn another_mic_is_only_heard_once_its_picked_and_then_with_its_voice_work() {
        let (mut p, mut r, mut m) = (loaded("voice"), Runner::default(), Mixer::default());
        p.graph.nodes.retain(|n| n.class != "Audio/Source" || !crate::sound_graph::is_beacn(n));
        p.add(RAZER, "Razer Barracuda X 2.4 Mono", "Audio/Source", "");
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        // Not picked: nothing hears it and nothing touches it.
        m.fx.voice = Some(VoiceSet::default());
        let (look, g) = go_with(&mut p, &mut r, &m, None, at(0));
        assert!(look.orders.lanes.is_empty() && g.my_mic().is_none());
        assert!(mic_ways(&g).iter().all(|w| w != RAZER));
        // Picked: straight at first, through its work once that runs.
        for s in 1..12 {
            go_with(&mut p, &mut r, &m, Some(RAZER), at(s));
        }
        let (look, g) = go_with(&mut p, &mut r, &m, Some(RAZER), at(12));
        assert_eq!(look.orders.lanes[MIC].from.as_deref(), Some(RAZER));
        assert_eq!(look.orders.lanes[MIC].voice, m.fx.voice);
        assert!(mic_ways(&g).iter().all(|w| *w == sink(MIC)), "{:?}", mic_ways(&g));
        assert_eq!(g.mic_heard(), Some((sink(MIC), true)));
        // Unplugged: no work, no mic, and the others' extras aren't stopped.
        m.fx.ch[2].clean = true;
        for s in 13..20 {
            go_with(&mut p, &mut r, &m, Some(RAZER), at(s));
        }
        p.graph.nodes.retain(|n| n.name != RAZER);
        let (look, g) = go_with(&mut p, &mut r, &m, Some(RAZER), at(20));
        assert!(!look.orders.lanes.contains_key(MIC) && look.orders.lanes.contains_key("chat"), "{:?}", look.orders);
        assert!(look.through.iter().any(|x| x == "chat"));
        assert!(g.mic_heard().is_none() && mic_ways(&g).iter().all(|w| *w != RAZER && *w != sink(MIC)));
    }

    #[test]
    fn a_mic_thats_let_go_of_is_left_before_its_work_stops() {
        let (mut p, mut r, mut m) = (loaded("voice-swap"), Runner::default(), Mixer::default());
        p.graph.nodes.retain(|n| n.class != "Audio/Source" || !crate::sound_graph::is_beacn(n));
        let webcam = "alsa_input.usb-Webcam-00.mono-fallback";
        p.add(RAZER, "Razer", "Audio/Source", "");
        p.add(webcam, "Webcam", "Audio/Source", "");
        m.fx.voice = Some(VoiceSet::default());
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        for s in 0..12 {
            go_with(&mut p, &mut r, &m, Some(RAZER), at(s));
        }
        // Another one is picked: nobody hears the first from this look on,
        // and the helper isn't told to drop what is still heard.
        let (look, g) = go_with(&mut p, &mut r, &m, Some(webcam), at(12));
        assert_eq!(look.orders.lanes[MIC].from.as_deref(), Some(RAZER));
        assert!(look.soon && mic_ways(&g).iter().all(|w| w == webcam), "{:?}", mic_ways(&g));
        for s in 13..26 {
            let (look, _) = go_with(&mut p, &mut r, &m, Some(webcam), at(s));
            assert_eq!(look.orders.lanes[MIC].from.as_deref(), Some(webcam), "the helper always has something to do");
        }
        let (look, g) = go_with(&mut p, &mut r, &m, Some(webcam), at(26));
        assert_eq!(look.orders.lanes[MIC].voice, m.fx.voice);
        assert!(mic_ways(&g).iter().all(|w| *w == sink(MIC)));
        // None of these: the same way.
        let (look, g) = go_with(&mut p, &mut r, &m, None, at(27));
        assert!(look.orders.lanes.contains_key(MIC) && !look.through.iter().any(|x| x == MIC));
        assert!(mic_ways(&g).iter().all(|w| w != webcam && w != RAZER && *w != sink(MIC)), "{:?}", mic_ways(&g));
        let (look, _) = go_with(&mut p, &mut r, &m, None, at(28));
        assert!(!look.orders.lanes.contains_key(MIC));
    }

    #[test]
    fn when_the_helper_goes_a_picked_mic_is_heard_straight() {
        let (mut p, mut r, mut m) = (loaded("voice-gone"), Runner::default(), Mixer::default());
        p.add(RAZER, "Razer", "Audio/Source", "");
        m.fx.voice = Some(VoiceSet::default());
        let t = Instant::now();
        for s in 0..12 {
            go_with(&mut p, &mut r, &m, Some(RAZER), t + Duration::from_secs(s));
        }
        let g = parse(&p.dump().unwrap());
        // The helper's own last act.
        for c in straighten(&g, Some(RAZER)) {
            p.apply(&c).unwrap();
        }
        assert!(mic_ways(&parse(&p.dump().unwrap())).iter().all(|w| w == RAZER));
        for c in straighten(&g, Some("alsa_input.not-there")) {
            p.apply(&c).unwrap();
        }
        assert!(mic_ways(&parse(&p.dump().unwrap())).iter().all(|w| w != RAZER && *w != sink(MIC)));
        // Or Lantern's next look, when it couldn't do that.
        p.helper_fails = true;
        for s in 12..15 {
            go_with(&mut p, &mut r, &m, Some(RAZER), t + Duration::from_secs(s));
        }
        assert!(mic_ways(&parse(&p.dump().unwrap())).iter().all(|w| w == RAZER));
    }

    #[test]
    fn a_beacn_mic_does_its_own_work() {
        let (mut p, mut r, mut m) = (loaded("voice-beacn"), Runner::default(), Mixer::default());
        m.fx.voice = Some(VoiceSet::default());
        for s in 0..5 {
            let (look, g) = go_with(&mut p, &mut r, &m, None, Instant::now() + Duration::from_secs(s));
            assert!(look.orders.lanes.is_empty());
            assert_eq!(g.mic_heard().map(|h| h.1), Some(false));
        }
    }

    #[test]
    fn the_mics_orders_survive_the_trip() {
        let mut o = Orders::default();
        o.lanes.insert(MIC.into(), LaneSet { voice: Some(VoiceSet::default()), from: Some(RAZER.into()), ..LaneSet::default() });
        assert_eq!(Orders::from_line(&o.to_line()).as_ref(), Some(&o));
        let flat = o.flat();
        assert_eq!((flat.lanes[MIC].voice.clone(), flat.lanes[MIC].from.as_deref()), (Some(VoiceSet::flat()), Some(RAZER)));
        o.lanes.get_mut(MIC).unwrap().from = Some("lantern_audio.mix.you".into());
        assert_eq!(Orders::from_line(&o.to_line()), None);
    }
}

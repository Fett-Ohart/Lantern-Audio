// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! What the knobs, buttons, lights and screen of a Mix or Mix Create do.
//!
//! Plain logic with no Qt or USB in it. The mixer itself lives in the window
//! (qml/style/MixState.qml): this turns knobs and buttons into [`Act`]s for
//! it, and the mixer as it is now into what the screen and lights show.
//!
//! How it works, following what Beacn's public help pages say these devices
//! do:
//! - Turn a knob: that channel's level, in the mix the device is set to.
//! - Press a knob: mute, as chosen for the channel ("Knob: ...").
//! - Hold a knob for half a second: swap the two listening devices.
//! - Mix Create, the button under a knob: mute, as chosen ("Button: ...").
//! - Mix Create, the mix button: turn Your mix or the Stream mix.
//! - Mix Create, the half-moon buttons: the next or previous four channels.
//! - A Mix has no buttons for that: a shortcut key turns the page
//!   ([`Surface::turn_to`]), on a Mix Create too.

use crate::device_api::DeviceKind;
use crate::mix_link::{Look, MixInput};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// Holding a knob this long swaps the listening devices.
pub const HOLD: Duration = Duration::from_millis(500);
/// The screen says which page it is for this long after a key turned it.
pub const SAY: Duration = Duration::from_millis(1800);
/// The most one report from a knob can turn a level up, in percent.
pub const MAX_RISE: i32 = 10;
/// How many channels can stay on every page. One knob is always left for
/// paging through the others.
pub const MAX_LOCKED: usize = 3;
/// Blocks in a level meter on the screen.
pub const METER_BLOCKS: usize = 24;
const RED: [u8; 3] = [0xff, 0x10, 0x18];

/// What a press can mute. The numbers are the ones MixState.qml uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mute {
    /// Everywhere.
    All = 0,
    /// Everything other people hear: the Stream mix, voice chat and the
    /// recordings.
    Stream = 1,
    /// What you hear.
    You = 2,
    StreamOnly = 3,
    Chat = 4,
    Recordings = 5,
}

/// The choices in the order the window lists them for the knob, and for the
/// button under it. The first three came first, so they keep their places.
pub const KNOB_MUTES: [Mute; 6] = [Mute::All, Mute::Stream, Mute::You, Mute::StreamOnly, Mute::Chat, Mute::Recordings];
pub const BUTTON_MUTES: [Mute; 6] = [Mute::Stream, Mute::All, Mute::You, Mute::StreamOnly, Mute::Chat, Mute::Recordings];

/// Something for the mixer to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    /// Move a channel's fader by this many percent, in the Stream mix or
    /// Your mix.
    Level { chan: usize, stream: bool, by: i32 },
    Mute { chan: usize, what: Mute },
    /// Swap the two listening devices.
    Swap,
}

impl Act {
    pub fn to_json(self) -> Value {
        match self {
            Act::Level { chan, stream, by } => json!({ "do": "level", "chan": chan, "stream": stream, "by": by }),
            Act::Mute { chan, what } => json!({ "do": "mute", "chan": chan, "what": what as u8 }),
            Act::Swap => json!({ "do": "swap" }),
        }
    }
}

/// One channel, as the window sent it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chan {
    pub name: String,
    pub color: String,
    pub you: f64,
    pub stream: f64,
    pub you_muted: bool,
    pub stream_muted: bool,
    /// Muted everywhere, only on the Stream mix, only in voice chat, only in
    /// the recordings.
    pub quiet: [bool; 4],
    pub knob: usize,
    pub press: usize,
    pub locked: bool,
    /// Main Out: its Stream button covers only the Stream mix, so voice
    /// chat and the recordings are muted by their own parts.
    pub main: bool,
}

impl Chan {
    fn is_muted(&self, what: Mute) -> bool {
        let [all, stream, chat, rec] = self.quiet;
        all || match what {
            Mute::All if self.main => self.you_muted && self.stream_muted && chat && rec,
            Mute::All => self.you_muted && self.stream_muted,
            Mute::Stream => self.stream_muted,
            Mute::You => self.you_muted,
            Mute::StreamOnly => self.stream_muted || stream,
            Mute::Chat => self.stream_muted || chat,
            Mute::Recordings => self.stream_muted || rec,
        }
    }

    /// The note about where it's muted, and whether other people miss it
    /// (or nobody hears it at all), which is shown strongly.
    fn muted_note(&self) -> Option<(&'static str, bool)> {
        let [_, stream, chat, rec] = self.quiet;
        if self.is_muted(Mute::All) {
            return Some(("Muted for all", true));
        }
        if self.stream_muted {
            return Some(("Muted on stream", true));
        }
        match (stream, chat, rec) {
            (true, false, false) => Some(("Stream muted", true)),
            (false, true, false) => Some(("Chat muted", true)),
            (false, false, true) => Some(("Recording muted", true)),
            (false, false, false) => self.you_muted.then_some(("Not in your ears", false)),
            _ => Some(("Partly muted", true)),
        }
    }
}

/// The mixer and everything else the screen shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mixer {
    pub chans: Vec<Chan>,
    /// Which channels are on the knobs, in order.
    pub deck: Vec<usize>,
    /// Where Your mix plays.
    pub listening: String,
    /// Something to say along the bottom instead (sound devices are off).
    pub note: String,
    /// The style's colours, font and corner size, passed on to the drawing.
    pub pal: Value,
}

impl Mixer {
    /// From the window's JSON. Anything odd is left out.
    pub fn from_json(v: &Value) -> Mixer {
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().chars().take(120).collect::<String>();
        let chans: Vec<Chan> = v["chans"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .take(16)
            .enumerate()
            .map(|(i, c)| {
                let level = |k: &str| c[k].as_f64().filter(|f| f.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0);
                let on = |k: &str| c[k].as_bool().unwrap_or(false);
                let q = c["quiet"].as_str().unwrap_or("").as_bytes();
                Chan {
                    name: text(c, "name"),
                    color: text(c, "color"),
                    you: level("you"),
                    stream: level("stream"),
                    you_muted: on("youMuted"),
                    stream_muted: on("streamMuted"),
                    quiet: std::array::from_fn(|i| q.get(i) == Some(&b'1')),
                    knob: c["knob"].as_u64().unwrap_or(0) as usize,
                    press: c["press"].as_u64().unwrap_or(0) as usize,
                    locked: on("locked"),
                    main: i == 0,
                }
            })
            .collect();
        let mut deck: Vec<usize> = Vec::new();
        for i in v["deck"].as_array().map(Vec::as_slice).unwrap_or_default().iter().filter_map(Value::as_u64) {
            let i = i as usize;
            if i < chans.len() && !deck.contains(&i) {
                deck.push(i);
            }
        }
        Mixer { chans, deck, listening: text(v, "listening"), note: text(v, "note"), pal: v["pal"].clone() }
    }

    /// The channels on each page of four knobs. A locked channel keeps its
    /// knob on every page; the others fill the knobs left, page by page.
    pub fn pages(&self) -> Vec<[Option<usize>; 4]> {
        let mut fixed = [None; 4];
        let mut rest = Vec::new();
        let mut locked = 0;
        for (at, &ch) in self.deck.iter().enumerate() {
            let want = at % 4;
            let free = (0..4).map(|k| (want + k) % 4).find(|k| fixed[*k].is_none());
            match free {
                Some(slot) if self.chans[ch].locked && locked < MAX_LOCKED => {
                    fixed[slot] = Some(ch);
                    locked += 1;
                }
                _ => rest.push(ch),
            }
        }
        let mut pages = Vec::new();
        let mut rest = rest.into_iter().peekable();
        loop {
            let mut page = fixed;
            for slot in page.iter_mut().filter(|s| s.is_none()) {
                *slot = rest.next();
            }
            pages.push(page);
            if rest.peek().is_none() {
                return pages;
            }
        }
    }
}

/// The settings kept for one device (see `schema::mix_specs`).
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub screen: u8,
    pub dim_secs: u64,
    pub buttons: u8,
    /// The lights take the channels' colours; otherwise `colors`.
    pub follow: bool,
    pub colors: [u32; 4],
    pub other: u32,
    /// Percent for each step of a knob.
    pub step: i32,
    pub meters: bool,
    /// The little lantern when it's plugged in (see `mix_greeting`).
    pub greeting: bool,
}

impl Settings {
    /// From the device's settings by key; anything missing is the default.
    pub fn from_json(kind: DeviceKind, v: &Value) -> Settings {
        let get = |k: &str| v[k].as_f64().or_else(|| crate::schema::spec_for(kind, k).map(|s| s.default)).unwrap_or(0.0);
        Settings {
            screen: get("display.brightness").clamp(1.0, 100.0) as u8,
            dim_secs: [0, 60, 300, 900][(get("display.dim_after") as usize).min(3)],
            // Any light at all stays at least a little on.
            buttons: (get("buttons.brightness").clamp(0.0, 100.0) / 10.0).ceil() as u8,
            follow: get("buttons.follow") > 0.5,
            colors: std::array::from_fn(|i| get(&format!("knob{}.color", i + 1)) as u32),
            other: get("buttons.color") as u32,
            step: [1, 2, 4][(get("knobs.speed") as usize).min(2)],
            meters: get("display.meters") > 0.5,
            greeting: get("display.greeting") > 0.5,
        }
    }
}

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// "#rrggbb" or "#aarrggbb" as red, green, blue.
fn hex(c: &str) -> Option<[u8; 3]> {
    let h = c.strip_prefix('#').filter(|h| h.is_ascii() && (h.len() == 6 || h.len() == 8))?;
    u32::from_str_radix(&h[h.len() - 6..], 16).ok().map(rgb)
}

/// Where one part of the screen goes, by its number: the four columns, the
/// strip along the bottom, then the four meters.
pub const PARTS: usize = 9;
pub fn part_at(part: usize) -> (u32, u32) {
    match part {
        0..=3 => (part as u32 * 200, 0),
        4 => (0, 416),
        _ => ((part as u32 - 5) * 200 + 16, 250),
    }
}
/// How big that part is, in the screen's own dots (as cpp/mix_screen.cpp
/// draws it).
pub fn part_size(part: usize) -> (u32, u32) {
    match part {
        0..=3 => (200, 416),
        4 => (800, 64),
        _ => (168, 16),
    }
}

/// One Mix or Mix Create: the page it's on, which mix it turns, and the
/// knobs being held.
#[derive(Debug)]
pub struct Surface {
    /// A Mix Create has buttons and lights; a Mix only has its knobs.
    pub create: bool,
    pub page: usize,
    /// The knobs move the Stream mix instead of Your mix.
    pub stream: bool,
    pub settings: Settings,
    /// When each knob was pushed in, and the channel it had then.
    down: [Option<(Instant, Option<usize>)>; 4],
    /// A held knob has already done its job, so letting go does nothing.
    done: [bool; 4],
    /// What the screen says about the page just asked for, and since when.
    said: Option<(Instant, String)>,
}

/// Which page to turn to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// From 0.
    To(usize),
    /// The one after this, and after the last the first.
    Next,
}

impl Surface {
    pub fn new(kind: DeviceKind, settings: Settings) -> Surface {
        Surface { create: kind == DeviceKind::MixCreate, page: 0, stream: false, settings, down: [None; 4], done: [false; 4], said: None }
    }

    /// The device was opened again: no knob counts as held any more.
    pub fn let_go(&mut self) {
        self.down = [None; 4];
        self.done = [false; 4];
    }

    /// The channels on the knobs now. Also puts the page right when the list
    /// of channels got shorter.
    pub fn on_knobs(&mut self, m: &Mixer) -> [Option<usize>; 4] {
        let pages = m.pages();
        self.page = self.page.min(pages.len() - 1);
        pages[self.page]
    }

    pub fn page_count(&self, m: &Mixer) -> usize {
        m.pages().len()
    }

    /// Turn the page, from a shortcut key or the window, and say so on the
    /// screen for a moment. None when there's no such page: it stays, and
    /// the screen says how many there are. A knob held in still counts for
    /// the channel it was pushed on.
    pub fn turn_to(&mut self, to: Turn, now: Instant, m: &Mixer) -> Option<usize> {
        self.on_knobs(m);
        let pages = self.page_count(m);
        let want = match to {
            Turn::To(p) => p,
            Turn::Next => (self.page + 1) % pages,
        };
        let there = want < pages && (pages > 1 || to != Turn::Next);
        if there {
            self.page = want;
        }
        let text = if pages == 1 {
            "Only one page: put more than four channels on the knobs".into()
        } else if there {
            format!("Page {} of {pages}", want + 1)
        } else {
            format!("There are only {pages} pages")
        };
        self.said = Some((now, text));
        there.then_some(want)
    }

    /// The screen says something that has to go again: call `tick`.
    pub fn saying(&self) -> bool {
        self.said.is_some()
    }

    /// A knob is pushed in and might become a hold.
    pub fn holding(&self) -> bool {
        self.down.iter().zip(self.done).any(|(d, done)| d.is_some() && !done)
    }

    /// Something happened on the device.
    pub fn input(&mut self, i: MixInput, now: Instant, m: &Mixer) -> Vec<Act> {
        let chans = self.on_knobs(m);
        // A knob held long enough before this news arrived counts first.
        let mut acts = self.tick(now);
        match i {
            MixInput::Turn(k, n) if n != 0 => {
                if let Some(Some(chan)) = chans.get(k as usize) {
                    // Louder only so much at a time, whatever the device
                    // says; the next turn comes 50 ms later. Quieter at once.
                    let by = (i32::from(n) * self.settings.step).min(MAX_RISE);
                    acts.push(Act::Level { chan: *chan, stream: self.stream, by });
                }
            }
            MixInput::Button(b @ 8..=11, true) => {
                let k = b as usize - 8;
                self.down[k] = Some((now, chans[k]));
                self.done[k] = false;
            }
            MixInput::Button(b @ 8..=11, false) => {
                let k = b as usize - 8;
                // The page may have changed since: it's the channel it was
                // pressed on.
                let pressed = self.down[k].take().and_then(|(_, chan)| chan);
                if !std::mem::take(&mut self.done[k])
                    && let Some(chan) = pressed.filter(|c| *c < m.chans.len())
                {
                    acts.push(Act::Mute { chan, what: choice(&KNOB_MUTES, m.chans[chan].knob) });
                }
            }
            MixInput::Button(b @ 12..=15, true) if self.create => {
                if let Some(chan) = chans[b as usize - 12] {
                    acts.push(Act::Mute { chan, what: choice(&BUTTON_MUTES, m.chans[chan].press) });
                }
            }
            MixInput::Button(0, true) if self.create => self.stream = !self.stream,
            MixInput::Button(1, true) if self.create => self.page = self.page.saturating_sub(1),
            MixInput::Button(2, true) if self.create => self.page = (self.page + 1).min(self.page_count(m) - 1),
            _ => {}
        }
        acts
    }

    /// Time passed: a knob held for half a second swaps the listening
    /// devices, once. What the screen said for a moment goes.
    pub fn tick(&mut self, now: Instant) -> Vec<Act> {
        if self.said.as_ref().is_some_and(|(t, _)| now.saturating_duration_since(*t) >= SAY) {
            self.said = None;
        }
        for k in 0..4 {
            if !self.done[k] && self.down[k].is_some_and(|(t, _)| now.saturating_duration_since(t) >= HOLD) {
                self.done[k] = true;
                return vec![Act::Swap];
            }
        }
        vec![]
    }

    /// Every part of the screen as JSON for cpp/mix_screen.cpp. A part whose
    /// JSON is the same as last time needs no new picture. Meters are left
    /// out here (see [`Self::meter`]).
    pub fn screen(&mut self, m: &Mixer) -> [Value; 5] {
        let chans = self.on_knobs(m);
        let (page, pages) = (self.page, self.page_count(m));
        let columns: [Value; 4] = std::array::from_fn(|k| match chans[k] {
            None => json!({ "kind": "column", "empty": true, "pal": m.pal }),
            Some(ch) => self.column(m, ch),
        });
        let [a, b, c, d] = columns;
        let left = if m.listening.is_empty() { String::new() } else { format!("You hear: {}", m.listening) };
        let say = self.said.as_ref().map_or("", |(_, text)| text.as_str());
        // Which mix the knobs turn; a Mix has no button to change it.
        let right = match (self.create, self.stream) {
            (false, _) => "",
            (true, false) => "Your mix",
            (true, true) => "Stream mix",
        };
        let foot = json!({ "kind": "foot", "left": left, "right": right, "stream": self.stream, "page": page,
                           "pages": pages, "note": m.note, "say": say, "pal": m.pal });
        [a, b, c, d, foot]
    }

    fn column(&self, m: &Mixer, ch: usize) -> Value {
        let c = &m.chans[ch];
        let pct = |v: f64| (v * 100.0).round() as i32;
        let (shown, other, name) = if self.stream { (c.stream, c.you, "Yours") } else { (c.you, c.stream, "Stream") };
        let other = if pct(shown) == pct(other) { String::new() } else { format!("{name} {}%", pct(other)) };
        let (muted, strong) = c.muted_note().unwrap_or_default();
        let mut v = json!({
            "kind": "column", "name": c.name, "color": c.color, "pct": pct(shown), "other": other,
            "off": c.is_muted(if self.stream { Mute::StreamOnly } else { Mute::You }),
            "muted": muted, "strong": strong, "lock": c.locked, "meter": self.settings.meters, "pal": m.pal,
        });
        if self.create {
            let what = choice(&BUTTON_MUTES, c.press);
            v["button"] = json!(match what {
                Mute::All => "Mute all",
                Mute::Stream => "Mute stream",
                Mute::You => "Mute yours",
                Mute::StreamOnly => "Mute stream only",
                Mute::Chat => "Mute chat",
                Mute::Recordings => "Mute recordings",
            });
            v["buttonOn"] = json!(c.is_muted(what));
        }
        v
    }

    /// One knob's level meter, from the channels' levels (0 to 1). None when
    /// it shows none.
    pub fn meter(&mut self, m: &Mixer, knob: usize, levels: &[f64]) -> Option<Value> {
        if !self.settings.meters {
            return None;
        }
        let ch = self.on_knobs(m)[knob]?;
        let level = levels.get(ch).copied().filter(|l| l.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0);
        let lit = (level * METER_BLOCKS as f64).round() as usize;
        Some(json!({ "kind": "meter", "lit": lit, "of": METER_BLOCKS, "pal": m.pal }))
    }

    /// The brightness and lights as they should be.
    pub fn look(&mut self, m: &Mixer) -> Look {
        let chans = self.on_knobs(m);
        let mut look = Look { screen: Some(self.settings.screen), dim_secs: Some(self.settings.dim_secs), ..Look::default() };
        if !self.create {
            return look;
        }
        look.buttons = Some(self.settings.buttons);
        for (k, ch) in chans.iter().enumerate() {
            let light = match ch.map(|c| &m.chans[c]) {
                None => [0; 3],
                Some(c) if c.is_muted(choice(&BUTTON_MUTES, c.press)) => RED,
                Some(c) if self.settings.follow => hex(&c.color).unwrap_or([0xff; 3]),
                Some(_) => rgb(self.settings.colors[k]),
            };
            look.lights[k] = Some(light);
        }
        let own = rgb(self.settings.other);
        let accent = |k: &str| m.pal[k].as_str().and_then(hex).unwrap_or(own);
        look.lights[4] = Some(if self.stream { accent("accent2") } else { own });
        // A page button lights up when there's a page that way.
        look.lights[5] = Some(if self.page > 0 { own } else { [0; 3] });
        look.lights[6] = Some(if self.page + 1 < self.page_count(m) { own } else { [0; 3] });
        look
    }
}

fn choice(list: &[Mute], n: usize) -> Mute {
    list.get(n).copied().unwrap_or(list[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wild_report_from_a_knob_never_jumps_loud() {
        let m = mixer(4);
        let mut s = surface(DeviceKind::Mix);
        for step in [1, 2, 4] {
            s.settings.step = step;
            let mut by = |n: i8| match s.input(MixInput::Turn(0, n), Instant::now(), &m)[..] {
                [Act::Level { by, .. }] => by,
                ref a => panic!("{a:?}"),
            };
            assert_eq!(by(1), step);
            assert_eq!(by(127), MAX_RISE);
            assert_eq!(by(-128), -128 * step, "quieter is never held back");
        }
    }

    #[test]
    fn main_out_is_muted_everywhere_only_when_voice_chat_and_recordings_are_too() {
        let mut m = mixer(3);
        for c in &mut m.chans {
            c.you_muted = true;
            c.stream_muted = true;
        }
        // A channel's Stream button covers everything others hear.
        assert!(m.chans[1].is_muted(Mute::All));
        // Main Out's covers only the Stream mix.
        assert!(!m.chans[0].is_muted(Mute::All));
        assert_ne!(m.chans[0].muted_note(), Some(("Muted for all", true)));
        m.chans[0].quiet = [false, false, true, true];
        assert!(m.chans[0].is_muted(Mute::All));
        m.chans[0].quiet = [true, false, false, false];
        m.chans[0].you_muted = false;
        assert!(m.chans[0].is_muted(Mute::All));
    }

    fn mixer(n: usize) -> Mixer {
        let chans: Vec<Value> = (0..n)
            .map(|i| json!({ "name": format!("C{i}"), "color": "#3fe0ff", "you": 0.5, "stream": 0.5, "quiet": "0000", "knob": 0, "press": 0 }))
            .collect();
        Mixer::from_json(&json!({ "chans": chans, "deck": (0..n).collect::<Vec<_>>(), "pal": { "accent2": "#ff5fd2" } }))
    }
    fn surface(kind: DeviceKind) -> Surface {
        Surface::new(kind, Settings::from_json(kind, &json!({})))
    }
    fn press(s: &mut Surface, b: u8, m: &Mixer) -> Vec<Act> {
        let t = Instant::now();
        let mut a = s.input(MixInput::Button(b, true), t, m);
        a.extend(s.input(MixInput::Button(b, false), t + Duration::from_millis(80), m));
        a
    }

    #[test]
    fn turning_moves_the_right_channel_in_the_right_mix() {
        let m = mixer(9);
        let t = Instant::now();
        let mut s = surface(DeviceKind::MixCreate);
        assert_eq!(s.input(MixInput::Turn(1, 3), t, &m), [Act::Level { chan: 1, stream: false, by: 3 }]);
        assert!(press(&mut s, 0, &m).is_empty());
        assert!(press(&mut s, 2, &m).is_empty());
        assert_eq!(s.input(MixInput::Turn(1, -2), t, &m), [Act::Level { chan: 5, stream: true, by: -2 }]);
        s.settings.step = 4;
        assert_eq!(s.input(MixInput::Turn(0, 1), t, &m), [Act::Level { chan: 4, stream: true, by: 4 }]);
        // The last page has one channel; its other knobs do nothing.
        press(&mut s, 2, &m);
        press(&mut s, 2, &m);
        assert_eq!(s.page, 2);
        assert!(s.input(MixInput::Turn(1, 1), t, &m).is_empty());
        assert!(s.input(MixInput::Turn(200, 1), t, &m).is_empty(), "no such knob");
        press(&mut s, 1, &m);
        assert_eq!(s.page, 1);
    }

    #[test]
    fn main_out_on_a_knob_turns_main_out_in_the_mix_shown() {
        // Main Out is the mixer's first channel, on the first knob unless
        // moved. (beacn-lib reads only the four knobs and eleven buttons, so
        // there's no separate monitor knob or Main Out control to read.)
        let m = mixer(9);
        let t = Instant::now();
        let mut s = surface(DeviceKind::MixCreate);
        assert_eq!(s.input(MixInput::Turn(0, 2), t, &m), [Act::Level { chan: 0, stream: false, by: 2 }]);
        press(&mut s, 0, &m);
        assert_eq!(s.input(MixInput::Turn(0, -3), t, &m), [Act::Level { chan: 0, stream: true, by: -3 }]);
        assert_eq!(s.screen(&m)[4]["right"], "Stream mix", "the screen says which one");
        // Moved to the last knob, it's turned there.
        let mut moved = m.clone();
        moved.deck = vec![1, 2, 3, 0, 4, 5, 6, 7, 8];
        assert_eq!(s.input(MixInput::Turn(3, 1), t, &moved), [Act::Level { chan: 0, stream: true, by: 1 }]);
        // A Mix turns it in Your mix.
        let mut mix = surface(DeviceKind::Mix);
        assert_eq!(mix.input(MixInput::Turn(0, 1), t, &m), [Act::Level { chan: 0, stream: false, by: 1 }]);
    }

    #[test]
    fn a_mix_has_no_buttons_and_turns_its_pages_by_key() {
        let m = mixer(9);
        let mut s = surface(DeviceKind::Mix);
        for b in [0, 1, 2, 12, 15] {
            assert!(press(&mut s, b, &m).is_empty());
        }
        assert_eq!((s.page, s.stream, s.page_count(&m)), (0, false, 3));
        assert_eq!(press(&mut s, 11, &m), [Act::Mute { chan: 3, what: Mute::All }]);
        let l = s.look(&m);
        assert!(l.buttons.is_none() && l.lights.iter().all(Option::is_none), "and no lights to set");
        assert_eq!(s.screen(&m)[4]["right"], "");
        assert!(s.screen(&m)[0].get("button").is_none());

        let t = Instant::now();
        // Knob 2 is pushed on the first page and let go on the second.
        s.input(MixInput::Button(9, true), t, &m);
        assert_eq!(s.turn_to(Turn::To(1), t, &m), Some(1));
        assert!(s.saying());
        let foot = &s.screen(&m)[4];
        assert_eq!((&foot["say"], &foot["page"], &foot["pages"]), (&json!("Page 2 of 3"), &json!(1), &json!(3)));
        assert_eq!(s.input(MixInput::Button(9, false), t, &m), [Act::Mute { chan: 1, what: Mute::All }]);
        // From now on the knobs and mutes are the second page's.
        assert_eq!(s.input(MixInput::Turn(1, 2), t, &m), [Act::Level { chan: 5, stream: false, by: 2 }]);
        assert_eq!(press(&mut s, 8, &m), [Act::Mute { chan: 4, what: Mute::All }]);
        // The last page has one channel, and its other knobs do nothing.
        assert_eq!(s.turn_to(Turn::To(2), t, &m), Some(2));
        assert_eq!(s.on_knobs(&m), [Some(8), None, None, None]);
        assert!(s.input(MixInput::Turn(3, 5), t, &m).is_empty() && press(&mut s, 11, &m).is_empty());
        assert_eq!(s.turn_to(Turn::Next, t, &m), Some(0), "after the last comes the first");
        // It says so for a moment only.
        s.tick(t + SAY / 2);
        assert!(s.saying());
        s.tick(t + SAY);
        assert!(!s.saying() && s.screen(&m)[4]["say"] == "");
    }

    #[test]
    fn a_page_that_isnt_there_changes_nothing_and_says_why() {
        let m = mixer(6);
        let mut s = surface(DeviceKind::Mix);
        let t = Instant::now();
        s.turn_to(Turn::To(1), t, &m);
        assert_eq!(s.turn_to(Turn::To(2), t, &m), None);
        assert_eq!((s.page, &s.screen(&m)[4]["say"]), (1, &json!("There are only 2 pages")));
        // Channels were taken off: one page is left.
        let m = mixer(4);
        assert_eq!(s.turn_to(Turn::Next, t, &m), None);
        assert_eq!(s.page, 0);
        assert!(s.screen(&m)[4]["say"].as_str().unwrap().starts_with("Only one page"));
        assert_eq!(s.turn_to(Turn::To(0), t, &m), Some(0));
    }

    #[test]
    fn presses_mute_as_chosen_and_a_hold_swaps_once() {
        let mut m = mixer(4);
        m.chans[2].knob = 4;
        m.chans[2].press = 1;
        m.chans[3].press = 99;
        let mut s = surface(DeviceKind::MixCreate);
        assert_eq!(press(&mut s, 10, &m), [Act::Mute { chan: 2, what: Mute::Chat }]);
        assert_eq!(press(&mut s, 14, &m), [Act::Mute { chan: 2, what: Mute::All }]);
        assert_eq!(press(&mut s, 15, &m), [Act::Mute { chan: 3, what: Mute::Stream }], "an odd choice is the first one");

        let t = Instant::now();
        assert!(s.input(MixInput::Button(8, true), t, &m).is_empty());
        assert!(s.holding() && s.tick(t + HOLD / 2).is_empty());
        assert_eq!(s.tick(t + HOLD), [Act::Swap]);
        assert!(!s.holding() && s.tick(t + HOLD * 3).is_empty());
        assert!(s.input(MixInput::Button(8, false), t + HOLD * 4, &m).is_empty(), "letting go of a hold doesn't mute");
        assert_eq!(press(&mut s, 8, &m), [Act::Mute { chan: 0, what: Mute::All }], "and the next press works");
        // The hold is noticed even if nobody asked in time.
        s.input(MixInput::Button(9, true), t, &m);
        assert_eq!(s.input(MixInput::Button(9, false), t + HOLD * 2, &m), [Act::Swap]);
        // The page changes while it's held in: the channel it was pressed on.
        let m = mixer(9);
        s.input(MixInput::Button(9, true), t, &m);
        press(&mut s, 2, &m);
        assert_eq!(s.page, 1);
        assert_eq!(s.input(MixInput::Button(9, false), t + HOLD / 2, &m), [Act::Mute { chan: 1, what: Mute::All }]);
        press(&mut s, 1, &m);
        // Let go without being pushed (plugged in while held): nothing.
        assert!(s.input(MixInput::Button(9, false), t, &m).is_empty());
    }

    #[test]
    fn locked_channels_stay_on_every_page() {
        let mut m = mixer(9);
        m.chans[1].locked = true;
        assert_eq!(
            m.pages(),
            [
                [Some(0), Some(1), Some(2), Some(3)],
                [Some(4), Some(1), Some(5), Some(6)],
                [Some(7), Some(1), Some(8), None]
            ]
        );
        for c in &mut m.chans {
            c.locked = true;
        }
        let p = m.pages();
        assert_eq!(p.len(), 6, "never more than three locked, so every channel can be reached");
        assert!(p.iter().all(|p| p[..3] == [Some(0), Some(1), Some(2)]));
        m.deck = vec![];
        assert_eq!(m.pages(), [[None; 4]]);
        m.deck = vec![6, 2];
        assert_eq!(m.pages(), [[Some(6), Some(2), None, None]]);
    }

    #[test]
    fn a_shorter_list_moves_back_to_a_page_that_exists() {
        let mut m = mixer(9);
        let mut s = surface(DeviceKind::MixCreate);
        press(&mut s, 2, &m);
        press(&mut s, 2, &m);
        assert_eq!(s.page, 2);
        m.deck.truncate(3);
        assert_eq!(s.on_knobs(&m), [Some(0), Some(1), Some(2), None]);
        assert_eq!(s.page, 0);
    }

    #[test]
    fn odd_mixer_json_never_breaks_it() {
        for v in [
            json!(null),
            json!([]),
            json!({ "chans": 5, "deck": "x" }),
            json!({ "chans": [null, 7, { "you": 1e300, "quiet": "11111111" }], "deck": [2, 2, 99, -1, 0.5, 1] }),
        ] {
            let m = Mixer::from_json(&v);
            let mut s = surface(DeviceKind::MixCreate);
            s.screen(&m);
            s.look(&m);
            for b in 0..=255 {
                press(&mut s, b, &m);
            }
            for k in 0..4 {
                s.meter(&m, k, &[f64::NAN, 9.0]);
            }
        }
        let m = Mixer::from_json(&json!({ "chans": [{}, {}, {}], "deck": [2, 2, 99, -1, 0.5, 1] }));
        assert_eq!(m.deck, [2, 1]);
    }

    #[test]
    fn mutes_show_on_the_screen_and_lights() {
        let mut m = mixer(4);
        let mut s = surface(DeviceKind::MixCreate);
        assert_eq!(s.look(&m).lights[0], Some([0x3f, 0xe0, 0xff]), "the channel's own colour");
        m.chans[0].quiet[0] = true;
        let col = &s.screen(&m)[0];
        assert_eq!((&col["muted"], &col["strong"], &col["off"], &col["buttonOn"]), (&json!("Muted for all"), &json!(true), &json!(true), &json!(true)));
        assert_eq!(s.look(&m).lights[0], Some(RED));
        // Muted only for you: a quieter note, and the stream button stays lit.
        m.chans[1].you_muted = true;
        let col = &s.screen(&m)[1];
        assert_eq!((&col["muted"], &col["strong"], &col["buttonOn"]), (&json!("Not in your ears"), &json!(false), &json!(false)));
        m.chans[2].quiet[2] = true;
        assert_eq!(s.screen(&m)[2]["muted"], "Chat muted");
        s.settings.follow = false;
        assert_eq!(s.look(&m).lights[2], Some([0x8c, 0x7b, 0xff]), "your own colour for knob 3");
    }

    #[test]
    fn page_and_mix_lights_say_where_you_can_go() {
        let m = mixer(9);
        let mut s = surface(DeviceKind::MixCreate);
        let own = Some([0x3f, 0xe0, 0xff]);
        let dark = Some([0; 3]);
        assert_eq!(s.look(&m).lights[4..], [own, dark, own]);
        press(&mut s, 2, &m);
        press(&mut s, 0, &m);
        assert_eq!(s.look(&m).lights[4..], [Some([0xff, 0x5f, 0xd2]), own, own]);
        press(&mut s, 2, &m);
        assert_eq!(s.look(&m).lights[5..], [own, dark]);
    }

    #[test]
    fn settings_become_values_the_device_takes() {
        let k = DeviceKind::MixCreate;
        let s = Settings::from_json(k, &json!({}));
        assert_eq!((s.screen, s.dim_secs, s.buttons, s.follow, s.step, s.meters), (80, 300, 7, true, 1, true));
        let s = Settings::from_json(k, &json!({ "display.brightness": 0.0, "display.dim_after": 0.0, "buttons.brightness": 3.0, "knobs.speed": 2.0, "display.meters": 0.0 }));
        assert_eq!((s.screen, s.dim_secs, s.buttons, s.step, s.meters), (1, 0, 1, 4, false));
        assert_eq!(Settings::from_json(k, &json!({ "buttons.brightness": 0.0 })).buttons, 0, "off is off");
    }

    #[test]
    fn a_level_only_changes_its_meter() {
        let m = mixer(4);
        let mut s = surface(DeviceKind::MixCreate);
        let before = s.screen(&m);
        let a = s.meter(&m, 1, &[0.0, 0.5]).unwrap();
        assert_eq!(a["lit"], 12);
        assert_eq!(s.meter(&m, 1, &[0.0, 0.51]), Some(a), "a tiny change needs no new picture");
        assert_eq!(s.screen(&m), before);
        s.settings.meters = false;
        assert_eq!(s.meter(&m, 1, &[1.0; 4]), None);
    }
}

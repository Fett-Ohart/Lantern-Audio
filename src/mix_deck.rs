// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The bridge between the window's mixer and the Mix or Mix Create.
//!
//! `MixDeck` is one shared Qt object (a QML singleton), used by
//! qml/MixBridge.qml. The window hands it the mixer, the plugged-in devices
//! and the sound levels; it draws their screens and sets their lights. Knobs
//! and buttons go through [`MixDeck::input`], which answers with what the
//! mixer should do. The rules are in [`crate::mix_surface`].
//!
//! Pretend devices (demo mode) are drawn the same way, only for the window.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Goes up when a screen or a device's page changed.
        #[qproperty(i32, revision)]
        /// A knob is pushed in: call `tick` often so a hold is noticed.
        #[qproperty(bool, holding)]
        /// A screen says something for a moment: call `tick` now and then
        /// until it's gone.
        #[qproperty(bool, saying)]
        /// A device shows its little scene: call `tick` 20 times a second.
        #[qproperty(bool, greeting)]
        /// A plugged-in device shows level meters.
        #[qproperty(bool, wants_levels)]
        type MixDeck = super::MixDeckRust;

        /// The mixer, as JSON (see `mix_surface::Mixer::from_json`).
        #[qinvokable]
        fn set_mixer(self: Pin<&mut MixDeck>, json: &QString);

        /// The plugged-in Mix and Mix Creates: [{id, kind, settings}].
        #[qinvokable]
        fn set_devices(self: Pin<&mut MixDeck>, json: &QString);

        /// The channels' levels, 0 to 1, as a JSON list.
        #[qinvokable]
        fn set_levels(self: Pin<&mut MixDeck>, json: &QString);

        /// A knob turned (`turn`, knob 0 to 3, steps) or a button (its
        /// number, 1 for pushed in and 0 for let go). The answer is a JSON
        /// list of what the mixer should do.
        #[qinvokable]
        fn input(self: Pin<&mut MixDeck>, id: &QString, turn: bool, index: i32, value: i32) -> QString;

        /// Turn a device's knobs to another page of four channels (from 1),
        /// or the next one (0), and say so on its screen. Gives the page it
        /// shows now, or 0 when there's no such page or device.
        #[qinvokable]
        fn show_page(self: Pin<&mut MixDeck>, id: &QString, page: i32) -> i32;

        /// Time passed while `holding`, `saying` or `greeting`. Answers like `input`.
        #[qinvokable]
        fn tick(self: Pin<&mut MixDeck>) -> QString;

        /// A device's page, how many there are, which mix it turns, its
        /// channels and where its pictures are, as JSON; "{}" if it isn't
        /// plugged in.
        #[qinvokable]
        fn state_json(self: Pin<&mut MixDeck>, id: &QString) -> QString;
    }
}

use crate::device_api::DeviceKind;
use crate::mix_greeting::{Greeting, SHORT_BREAK};
use crate::mix_link::{self, Look, MixInput, Picture};
use crate::mix_surface::{Act, Mixer, PARTS, Settings, Surface, Turn, part_at, part_size};
use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

struct Deck {
    surface: Surface,
    /// What each part of the screen shows, as the JSON it was drawn from.
    shown: [Value; PARTS],
    look: Look,
    /// Goes up when a part is drawn again, so the window loads it again.
    drawn: [u32; PARTS],
    /// The connection the parts were sent to, and how often it started over
    /// (see `MixOut::start_over`); a new one gets them all again.
    generation: (u64, u64),
    /// Those pictures, to send to a new connection without drawing again.
    pictures: [Option<Arc<Vec<u8>>>; PARTS],
    /// The connection its knobs were last heard on.
    link: u64,
    /// Drawn since it was last sent.
    waiting: [bool; PARTS],
    /// The little scene (see `mix_greeting`), while it shows.
    greeting: Option<Greeting>,
}

#[derive(Default)]
pub struct MixDeckRust {
    revision: i32,
    holding: bool,
    saying: bool,
    greeting: bool,
    wants_levels: bool,
    mixer: Mixer,
    levels: Vec<f64>,
    decks: BTreeMap<String, Deck>,
    /// Every device seen so far. One plugged in again has a new id, but one
    /// Lantern Audio itself lost for a while and got back keeps its own.
    met: BTreeSet<String>,
    /// When a device last went away.
    left: Option<Instant>,
}

/// A device id as part of a picture's address.
fn picture_name(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn acts_json(acts: &[Act]) -> QString {
    QString::from(&Value::Array(acts.iter().map(|a| a.to_json()).collect()).to_string())
}

impl Deck {
    fn new(kind: DeviceKind, settings: Settings) -> Deck {
        Deck {
            surface: Surface::new(kind, settings),
            shown: Default::default(),
            look: Look::default(),
            drawn: [0; PARTS],
            generation: (0, 0),
            link: 0,
            pictures: Default::default(),
            waiting: [false; PARTS],
            greeting: None,
        }
    }

    /// False if there's no picture of it.
    fn draw(&mut self, name: &str, part: usize, want: Value) -> bool {
        self.pictures[part] = crate::mix_draw::draw(&format!("{name}/{part}"), &want.to_string()).map(Arc::new);
        self.drawn[part] = self.drawn[part].wrapping_add(1);
        self.shown[part] = want;
        self.waiting[part] = true;
        self.pictures[part].is_some()
    }

    /// Draw what changed and send it to the device, if there's a real one.
    /// True when something changed.
    fn refresh(&mut self, id: &str, mixer: &Mixer, levels: &[f64]) -> bool {
        let mut changed = false;
        let name = picture_name(id);
        let out = mix_link::out(id);
        let busy = out.as_ref().is_some_and(|o| o.busy());
        self.greeting = self.greeting.take().and_then(|mut g| g.go_on(Instant::now(), busy).then_some(g));
        let parts = self.surface.screen(mixer);
        let parts = match &self.greeting {
            Some(g) => g.over(parts),
            None => parts.map(Some),
        };
        for (i, want) in parts.into_iter().enumerate() {
            let Some(want) = want else {
                // The scene's wide picture covers this one.
                self.shown[i] = Value::Null;
                self.pictures[i] = None;
                self.waiting[i] = false;
                if let Some(out) = &out {
                    out.forget(i as u8);
                }
                continue;
            };
            if self.shown[i] != want {
                if !self.draw(&name, i, want) && self.greeting.take().is_some() {
                    // The mixer matters more: straight to it, every part.
                    self.refresh(id, mixer, levels);
                    return true;
                }
                if i < 4 {
                    // The new column covers its meter.
                    self.shown[i + 5] = Value::Null;
                }
                changed = true;
            }
        }
        for k in 0..4 {
            // The meters would cover the little scene.
            match self.surface.meter(mixer, k, levels).filter(|_| self.greeting.is_none()) {
                Some(want) if self.shown[k + 5] != want => {
                    self.draw(&name, k + 5, want);
                    changed = true;
                }
                Some(_) => {}
                None => {
                    self.shown[k + 5] = Value::Null;
                    self.pictures[k + 5] = None;
                    self.waiting[k + 5] = false;
                    // One still waiting to be sent would cover the column.
                    if let Some(out) = &out {
                        out.forget(k as u8 + 5);
                    }
                }
            }
        }
        let look = self.surface.look(mixer);
        changed |= look != self.look;
        self.look = look;
        if let Some(out) = out {
            if out.round() != self.generation {
                // Plugged in again, or it forgot (the computer slept): it
                // knows nothing yet.
                self.generation = out.round();
                self.waiting = [true; PARTS];
            }
            out.set_look(look);
            for (i, waiting) in self.waiting.iter_mut().enumerate() {
                if std::mem::take(waiting)
                    && let Some(jpeg) = &self.pictures[i]
                {
                    let (x, y) = part_at(i);
                    out.show(i as u8, Picture { x, y, jpeg: jpeg.clone() });
                }
            }
        }
        changed
    }
}

impl qobject::MixDeck {
    fn rs(self: Pin<&mut Self>) -> &mut MixDeckRust {
        // SAFETY: MixDeckRust is Unpin; only the Qt side needs a stable address.
        unsafe { self.rust_mut().get_unchecked_mut() }
    }

    /// Bring every device's screen and lights up to date.
    fn refresh(mut self: Pin<&mut Self>) {
        let me = self.as_mut().rs();
        let mut changed = false;
        for (id, deck) in &mut me.decks {
            changed |= deck.refresh(id, &me.mixer, &me.levels);
        }
        let holding = me.decks.values().any(|d| d.surface.holding());
        let saying = me.decks.values().any(|d| d.surface.saying());
        let greeting = me.decks.values().any(|d| d.greeting.is_some());
        self.as_mut().set_holding(holding);
        self.as_mut().set_saying(saying);
        self.as_mut().set_greeting(greeting);
        if changed {
            let r = *self.revision();
            self.as_mut().set_revision(r.wrapping_add(1));
        }
    }

    pub fn set_mixer(mut self: Pin<&mut Self>, text: &QString) {
        let Ok(v) = serde_json::from_str::<Value>(&text.to_string()) else { return };
        let m = Mixer::from_json(&v);
        if m != self.rust().mixer {
            self.as_mut().rs().mixer = m;
            self.refresh();
        }
    }

    pub fn set_devices(mut self: Pin<&mut Self>, text: &QString) {
        let list: Vec<Value> = serde_json::from_str(&text.to_string()).unwrap_or_default();
        let me = self.as_mut().rs();
        let mut keep = Vec::new();
        for d in &list {
            let kind = match d["kind"].as_str() {
                Some("mix") => DeviceKind::Mix,
                Some("mixcreate") => DeviceKind::MixCreate,
                _ => continue,
            };
            let Some(id) = d["id"].as_str() else { continue };
            keep.push(id.to_string());
            let settings = Settings::from_json(kind, &d["settings"]);
            if me.decks.get(id).is_none_or(|d| d.surface.create != (kind == DeviceKind::MixCreate)) {
                let mut deck = Deck::new(kind, settings.clone());
                let new = me.met.insert(id.to_string());
                if settings.greeting && new && me.left.is_none_or(|t| t.elapsed() >= SHORT_BREAK) {
                    deck.greeting = Some(Greeting::default());
                }
                me.decks.insert(id.to_string(), deck);
            }
            let Some(deck) = me.decks.get_mut(id) else { continue };
            if settings.greeting && !deck.surface.settings.greeting {
                // Just switched on: show what it looks like.
                deck.greeting = Some(Greeting::default());
            } else if !settings.greeting {
                deck.greeting = None;
            }
            deck.surface.settings = settings;
            let link = d["link"].as_u64().unwrap_or(0);
            if link != deck.link {
                deck.link = link;
                deck.surface.let_go();
            }
        }
        let had = me.decks.len();
        me.decks.retain(|id, _| {
            let here = keep.contains(id);
            if !here {
                crate::mix_draw::forget(&picture_name(id));
            }
            here
        });
        if me.decks.len() < had {
            me.left = Some(Instant::now());
        }
        let meters = me.decks.values().any(|d| d.surface.settings.meters);
        self.as_mut().set_wants_levels(meters);
        self.refresh();
    }

    pub fn set_levels(mut self: Pin<&mut Self>, text: &QString) {
        let levels: Vec<f64> = serde_json::from_str(&text.to_string()).unwrap_or_default();
        self.as_mut().rs().levels = levels;
        self.refresh();
    }

    pub fn input(mut self: Pin<&mut Self>, id: &QString, turn: bool, index: i32, value: i32) -> QString {
        let Ok(index) = u8::try_from(index) else { return acts_json(&[]) };
        let i = if turn {
            MixInput::Turn(index, value.clamp(-127, 127) as i8)
        } else {
            MixInput::Button(index, value != 0)
        };
        let me = self.as_mut().rs();
        let Some(deck) = me.decks.get_mut(&id.to_string()) else { return acts_json(&[]) };
        // Somebody is using it: show the mixer at once.
        deck.greeting = None;
        let acts = deck.surface.input(i, Instant::now(), &me.mixer);
        self.refresh();
        acts_json(&acts)
    }

    pub fn show_page(mut self: Pin<&mut Self>, id: &QString, page: i32) -> i32 {
        let turn = match usize::try_from(page) {
            Ok(0) => Turn::Next,
            Ok(p) => Turn::To(p - 1),
            Err(_) => return 0,
        };
        let id = id.to_string();
        let me = self.as_mut().rs();
        let Some(deck) = me.decks.get_mut(&id) else { return 0 };
        // Somebody is using it: show the mixer at once.
        deck.greeting = None;
        let now = deck.surface.turn_to(turn, Instant::now(), &me.mixer);
        if let Some(out) = mix_link::out(&id) {
            out.wake_screen();
        }
        self.refresh();
        now.map_or(0, |p| p as i32 + 1)
    }

    pub fn tick(mut self: Pin<&mut Self>) -> QString {
        let now = Instant::now();
        let acts: Vec<Act> = self.as_mut().rs().decks.values_mut().flat_map(|d| d.surface.tick(now)).collect();
        self.refresh();
        acts_json(&acts)
    }

    pub fn state_json(mut self: Pin<&mut Self>, id: &QString) -> QString {
        let id = id.to_string();
        let me = self.as_mut().rs();
        let Some(deck) = me.decks.get_mut(&id) else { return QString::from("{}") };
        let chans = deck.surface.on_knobs(&me.mixer);
        let name = picture_name(&id);
        let parts: Vec<Value> = (0..PARTS)
            .map(|i| {
                if deck.pictures[i].is_none() {
                    return Value::Null;
                }
                // (The scene's picture covers both middle columns.)
                let wide = i == 1 && deck.greeting.is_some();
                let ((x, y), (w, h)) = (part_at(i), if wide { (400, 416) } else { part_size(i) });
                json!({ "x": x, "y": y, "w": w, "h": h, "url": format!("image://mixscreen/{name}/{i}?{}", deck.drawn[i]) })
            })
            .collect();
        let lights: Vec<Value> = deck.look.lights.iter().map(|l| l.map_or(Value::Null, |[r, g, b]| json!(format!("#{r:02x}{g:02x}{b:02x}")))).collect();
        QString::from(
            &json!({ "page": deck.surface.page, "pages": deck.surface.page_count(&me.mixer), "stream": deck.surface.stream,
                     "create": deck.surface.create, "chans": chans, "parts": parts, "lights": lights })
            .to_string(),
        )
    }
}

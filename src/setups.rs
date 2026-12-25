// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Mixer setups: the mixer's faders, mutes, routing, extras and knobs, kept
//! under names ("Streaming", "Just me") and switched apart from the device
//! profiles. Like those they're live: a change goes into the setup in use.
//!
//! Which channels there are, their names and colours are the same in every
//! setup (changing them needs the sound restarted), and so are the surround
//! output and the listening
//! volume, which belongs to the listening device.

use crate::sound_graph::{Mixer, clean_name};
use serde_json::{Value, json};

pub const MAX: usize = 20;
const FIRST: &str = "Main";
/// What stays the same whichever setup is in use.
const SHARED: [&str; 5] = ["names", "colors", "gone", "surround", "surroundTo"];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Setups {
    /// Name and mixer. The one in use may be old here: the mixer itself is
    /// what counts, and is put here when another is switched to. Empty means
    /// there's only ever been the one.
    list: Vec<(String, Value)>,
    at: usize,
}

fn part(m: &Mixer) -> Value {
    let mut v = m.to_json();
    if let Some(o) = v.as_object_mut() {
        for k in SHARED {
            o.remove(k);
        }
    }
    v
}

/// A kept setup as a whole mixer, with what's shared taken from the one now.
fn whole(now: &Mixer, kept: &Value) -> Mixer {
    let mut v = now.to_json();
    if let (Some(to), Some(from)) = (v.as_object_mut(), kept.as_object()) {
        for (k, x) in from.iter().filter(|(k, _)| !SHARED.contains(&k.as_str())) {
            to.insert(k.clone(), x.clone());
        }
    }
    let mut m = Mixer::from_json(&v);
    m.you[0] = now.you[0];
    m
}

impl Setups {
    pub fn from_json(v: &Value) -> Self {
        let mut s = Setups::default();
        for x in v.get("list").and_then(Value::as_array).into_iter().flatten() {
            let name = x.get("name").and_then(Value::as_str).and_then(clean_name);
            if let (Some(n), Some(m)) = (name, x.get("mixer").filter(|m| m.is_object()))
                && s.list.len() < MAX
                && s.find(&n).is_none()
            {
                // Through the mixer's own checks, so nothing odd is kept.
                s.list.push((n, part(&Mixer::from_json(m))));
            }
        }
        s.at = v.get("at").and_then(Value::as_str).and_then(|n| s.find(n)).unwrap_or(0);
        s
    }

    pub fn to_json(&self) -> Value {
        json!({ "at": self.active(), "list": self.list.iter().map(|(n, m)| json!({ "name": n, "mixer": m })).collect::<Vec<_>>() })
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.list.iter().position(|(n, _)| n.to_lowercase() == name.to_lowercase())
    }

    pub fn names(&self) -> Vec<String> {
        if self.list.is_empty() { vec![crate::lang::t(FIRST)] } else { self.list.iter().map(|(n, _)| n.clone()).collect() }
    }

    pub fn active(&self) -> String {
        self.names()[self.at.min(self.list.len().saturating_sub(1))].clone()
    }

    /// Put the mixer as it is now in its setup.
    fn keep(&mut self, now: &Mixer) {
        if self.list.is_empty() {
            self.list.push((crate::lang::t(FIRST), part(now)));
        }
        self.at = self.at.min(self.list.len() - 1);
        self.list[self.at].1 = part(now);
    }

    /// Use another one: gives the mixer as it should be now.
    pub fn switch(&mut self, name: &str, now: &Mixer) -> Option<Mixer> {
        let to = self.find(name)?;
        self.keep(now);
        self.at = to;
        Some(whole(now, &self.list[to].1))
    }

    /// A new one, starting as a copy, and in use.
    pub fn add(&mut self, name: &str, now: &Mixer) -> Result<(), &'static str> {
        let n = self.free_name(name, None)?;
        if self.list.len() >= MAX {
            return Err("That's as many setups as Lantern Audio keeps. Delete one first.");
        }
        self.keep(now);
        self.list.push((n, part(now)));
        self.at = self.list.len() - 1;
        Ok(())
    }

    pub fn rename(&mut self, name: &str, now: &Mixer) -> Result<(), &'static str> {
        let n = self.free_name(name, Some(&self.active()))?;
        self.keep(now);
        self.list[self.at].0 = n;
        Ok(())
    }

    /// Delete the one in use, unless it's the only one: gives the mixer of
    /// the one used instead.
    pub fn delete(&mut self, now: &Mixer) -> Option<Mixer> {
        if self.list.len() < 2 {
            return None;
        }
        self.list.remove(self.at.min(self.list.len() - 1));
        self.at = 0;
        Some(whole(now, &self.list[0].1))
    }

    fn free_name(&self, name: &str, but: Option<&str>) -> Result<String, &'static str> {
        let n = clean_name(name).ok_or("Give it a name of up to 24 letters.")?;
        let taken = self.names().iter().any(|x| x.to_lowercase() == n.to_lowercase() && Some(x.as_str()) != but);
        if taken { Err("There's already a setup with that name.") } else { Ok(n) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_setup_keeps_its_own_mixer_and_shares_names_and_listening_volume() {
        let mut s = Setups::default();
        assert_eq!((s.names(), s.active()), (vec!["Main".to_string()], "Main".into()));
        let mut m = Mixer::default();
        m.you[0] = 0.3;
        m.stream[2] = 0.9;
        s.add(" Streaming ", &m).unwrap();
        assert_eq!((s.names().len(), s.active().as_str()), (2, "Streaming"));
        m.stream[2] = 0.1;
        m.fx.limit = true;
        m.routes[1] = "10000000".into();
        m.names[2] = "Friends".into();
        m.you[0] = 0.2;
        (m.fx.surround, m.surround_to, m.fx.ch[2].clean) = (true, 4, true);
        let main = s.switch("main", &m).unwrap();
        assert!(main.stream[2] == 0.9 && !main.fx.limit && main.routes[1] == "11111111");
        assert!(main.names[2] == "Friends" && main.you[0] == 0.2, "shared");
        assert!(main.fx.surround && main.surround_to == 4 && !main.fx.ch[2].clean, "the surround output is shared, the rest of the extras aren't");
        // Saved and read back, the other one is as it was left.
        let mut s = Setups::from_json(&serde_json::from_str(&s.to_json().to_string()).unwrap());
        assert_eq!(s.active(), "Main");
        let back = s.switch("Streaming", &main).unwrap();
        assert!(back.stream[2] == 0.1 && back.fx.limit && back.routes[1] == "10000000");
        assert!(s.switch("nowhere", &back).is_none() && s.active() == "Streaming");
    }

    #[test]
    fn names_are_checked_and_the_last_one_stays() {
        let (mut s, m) = (Setups::default(), Mixer::default());
        assert!(s.delete(&m).is_none());
        for bad in ["", "  ", "a\nb", "main", "MAIN", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"] {
            assert!(s.add(bad, &m).is_err(), "{bad:?}");
        }
        s.add("Two", &m).unwrap();
        assert!(s.rename("Main", &m).is_err());
        s.rename("two", &m).unwrap();
        assert_eq!(s.active(), "two", "only its capitals changed");
        assert!(s.delete(&m).is_some() && s.names() == ["Main"] && s.delete(&m).is_none());
        for i in 0..MAX - 1 {
            s.add(&format!("S{i}"), &m).unwrap();
        }
        assert!(s.add("one more", &m).is_err() && s.names().len() == MAX);
    }

    #[test]
    fn odd_saved_setups_are_left_out() {
        let s = Setups::from_json(&json!({ "at": "Gone", "list": [{ "name": "A", "mixer": { "you": [9, "x"], "names": ["Hidden"] } }, { "name": "a", "mixer": {} }, { "name": "B" }, 3] }));
        assert_eq!((s.names(), s.active()), (vec!["A".to_string()], "A".into()));
        assert_eq!(s.list[0].1["you"][0], 1.0);
        assert!(s.list[0].1.get("names").is_none());
        assert_eq!(Setups::from_json(&Value::Null), Setups::default());
    }
}

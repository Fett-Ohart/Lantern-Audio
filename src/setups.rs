// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Mixer setups: the mixer's faders, mutes, routing, extras and knobs, kept
//! under names ("Streaming", "Just me") and switched apart from the device
//! profiles. Like those they're live: a change goes into the setup in use.
//!
//! Which channels there are, their names, colours and order are the same in every
//! setup (changing them needs the sound restarted), and so are the surround
//! output and the listening
//! volume, which belongs to the listening device.

use crate::sound_graph::{Mixer, clean_name};
use serde_json::{Value, json};

pub const MAX: usize = 20;
const FIRST: &str = "Main";
/// What stays the same whichever setup is in use.
const SHARED: [&str; 8] = ["names", "colors", "gone", "hidden", "fine", "surround", "surroundTo", "order"];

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

/// Whether others hear this channel in a mix (1 the stream, 2 voice chat),
/// whatever Main Out does.
fn heard_in(m: &Mixer, mix: usize, ch: usize) -> bool {
    let off = |i: usize| m.quiet[ch].as_bytes().get(i) == Some(&b'1');
    m.routed(mix, ch) && !m.stream_muted[ch] && !off(0) && !off(mix)
}

impl Setups {
    /// Setups whose knobs nobody ever sorted get this order.
    pub fn knobs_follow(&mut self, row: &[u8]) {
        for (_, m) in &mut self.list {
            if m["deck"] == json!([0, 1, 2, 3, 4, 5, 6, 7, 8]) && m["deckLock"].as_array().is_none_or(|l| l.iter().all(|x| x == false)) {
                m["deck"] = json!(row);
            }
        }
    }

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
        let mut m = whole(now, &self.list[0].1);
        // Nobody picked that one, so a mic muted for others stays muted. One
        // that was only muted along with Main Out is muted by itself: Main
        // Out is as this setup has it.
        m.stream_muted[1] |= now.stream_muted[1];
        let on = |ch: usize, i: usize| now.quiet[ch].as_bytes().get(i) == Some(&b'1');
        m.quiet[1] = m.quiet[1]
            .char_indices()
            .map(|(i, c)| if on(1, i) || on(0, i) || (i == 1 && now.stream_muted[0]) { '1' } else { c })
            .collect();
        self.list[0].1 = part(&m);
        Some(m)
    }

    /// A channel was added (`ch` counts Main Out as 0): the kept setups get
    /// it too. A new one (`fresh`) is there as it is now, whatever its place
    /// had before. In a setup where the stream doesn't hear one of the
    /// channels its apps come `from`, it doesn't hear this one either.
    pub fn channel_added(&mut self, now: &Mixer, ch: usize, fresh: bool, from: &[usize]) {
        for (_, kept) in &mut self.list {
            let mut m = whole(now, kept);
            if fresh {
                (m.you[ch], m.stream[ch]) = (now.you[ch], now.stream[ch]);
                (m.you_muted[ch], m.stream_muted[ch]) = (now.you_muted[ch], now.stream_muted[ch]);
                (m.linked[ch], m.knob[ch], m.press[ch]) = (now.linked[ch], now.knob[ch], now.press[ch]);
                m.quiet[ch] = now.quiet[ch].clone();
                m.fx.ch[ch] = now.fx.ch[ch].clone();
                for (to, r) in m.routes.iter_mut().zip(&now.routes) {
                    to.replace_range(ch - 1..ch, &r[ch - 1..ch]);
                }
            }
            for mix in [1, 2] {
                if from.iter().any(|c| !heard_in(&m, mix, *c)) {
                    m.routes[mix].replace_range(ch - 1..ch, "0");
                }
            }
            *kept = part(&m);
        }
    }

    /// Taking the channels `going` away (Main Out counts as 0) moves their
    /// apps to System, else to the first one left; `back` ones return then.
    /// That channel, if the stream or voice chat hears it in one of the
    /// other setups but not one that goes.
    pub fn leaks(&self, now: &Mixer, going: &[usize], back: &[usize]) -> Option<usize> {
        let here = |c: &usize| (!now.gone[*c] || back.contains(c)) && !going.contains(c);
        let shows = |c: &usize| !now.hidden[*c] || back.contains(c);
        let to = [6].into_iter().chain((2..now.gone.len()).filter(shows)).chain(2..now.gone.len()).find(here)?;
        let others = self.list.iter().filter(|(n, _)| *n != self.active());
        let gone = |c: &&usize| (2..now.gone.len()).contains(*c) && !now.gone[**c];
        others
            .map(|(_, kept)| whole(now, kept))
            .any(|m| going.iter().filter(gone).any(|c| [1, 2].iter().any(|x| heard_in(&m, *x, to) && !heard_in(&m, *x, *c))))
            .then_some(to)
    }

    fn free_name(&self, name: &str, but: Option<&str>) -> Result<String, &'static str> {
        let n = clean_name(name).ok_or("Give it a name of up to 24 letters.")?;
        let taken = self.names().iter().any(|x| x.to_lowercase() == n.to_lowercase() && Some(x.as_str()) != but);
        if taken { Err("There's already a setup with that name.") } else { Ok(n) }
    }
}

#[cfg(test)]
mod tests {
    /// A channel that's private in another setup isn't taken away unasked.
    #[test]
    fn taking_away_a_channel_thats_private_elsewhere_is_noticed() {
        let mut m = Mixer::default();
        let mut s = Setups::default();
        s.add("Just me", &m).unwrap();
        assert_eq!(s.leaks(&m, &[3], &[]), None);
        s.add("Streaming", &m).unwrap();
        m.routes[1] = "11011111".into();
        assert_eq!(s.leaks(&m, &[3], &[]), None, "the one in use is looked at in the window");
        let now = s.switch("Just me", &m).unwrap();
        assert!(now.on_stream(3) && s.leaks(&now, &[3], &[]) == Some(6) && s.leaks(&now, &[4], &[]).is_none());
        let mut now = now;
        (now.gone[5], now.gone[6]) = (true, true);
        assert_eq!((s.leaks(&now, &[3], &[]), s.leaks(&now, &[3], &[0, 1, 5, 6])), (Some(2), Some(6)));
    }

    /// A channel added for a private app stays private in every setup.
    #[test]
    fn an_added_channel_is_the_same_in_every_setup() {
        let mut m = Mixer::default();
        let mut s = Setups::default();
        s.add("Streaming", &m).unwrap();
        // The place had something of its own there, and System is private.
        let mut old = m.clone();
        (old.you[7], old.you_muted[7]) = (0.9, true);
        old.routes[1] = "11111011".into();
        s.add("Loud", &old).unwrap();
        m.names[7] = "Calls".into();
        m.you[7] = 0.55;
        m.order = vec![0, 7, 6, 1, 2, 3, 4, 5, 8];
        s.channel_added(&m, 7, true, &[6]);
        let there = s.switch("Streaming", &m).unwrap();
        assert_eq!((there.you[7], there.you_muted[7], there.on_stream(7), there.on_stream(6)), (0.55, false, false, false));
        assert_eq!(there.order, m.order, "one order for all of them");
        let first = s.names()[0].clone();
        assert!(s.switch(&first, &m).unwrap().on_stream(7), "where System is heard, it is too");
        // One that comes back keeps what it has, apart from that.
        m.routes[1] = "11111011".into();
        let mut s = Setups::default();
        s.add("Two", &m).unwrap();
        let mut now = m.clone();
        now.you[4] = 0.2;
        s.channel_added(&now, 4, false, &[6]);
        let first = s.names()[0].clone();
        let there = s.switch(&first, &now).unwrap();
        assert_eq!((there.you[4], there.on_stream(4)), (0.4, false));
    }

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

    /// Deleting a setup never opens a mic that was muted in it.
    #[test]
    fn a_muted_mic_stays_muted_when_its_setup_is_deleted() {
        let mut s = Setups::default();
        let m = Mixer::default();
        for (stream, quiet, out) in [(true, "0000", "0000"), (false, "1000", "0000"), (false, "0110", "0000"), (false, "0000", "0010")] {
            s.add("Two", &m).unwrap();
            let mut now = m.clone();
            now.stream_muted[1] = stream;
            now.quiet[1] = quiet.into();
            now.quiet[0] = out.into();
            now.quiet[4] = "1000".into();
            let main = s.delete(&now).unwrap();
            let mic = if out == "0010" { "0010" } else { quiet };
            assert_eq!((main.stream_muted[1], main.quiet[1].as_str(), main.quiet[0].as_str()), (stream, mic, "0000"));
            assert_eq!(main.quiet[4], "0000", "the others are as that setup has them");
            s.add("Three", &main).unwrap();
            let again = s.switch("Main", &main).unwrap();
            assert_eq!((again.stream_muted[1], again.quiet[1].as_str()), (stream, mic), "and it's kept so");
            s = Setups::default();
        }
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

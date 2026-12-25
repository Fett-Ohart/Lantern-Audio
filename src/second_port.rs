// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The Beacn Studio's second USB port (Beacn calls it "Link"), as seen from
//! the computer on the first port.
//!
//! A second computer, console or phone can be plugged into the Studio's
//! second port. When that second computer runs a helper app, the Studio
//! passes on the names of the apps playing sound there, and which of the
//! Studio's channels each one goes to: the main one, or Link 1 to Link 4.
//!
//! This module holds what was read and turns it into JSON for the window.
//! Reading is in `crate::usb_backend`, through beacn-lib's
//! `get_linked_apps`. Stage 1 only reads; moving an app comes in stage 2.
//!
//! The names come from another computer, so they are treated as untrusted
//! text: control characters are dropped, each name is cut to a sensible
//! length, the list is cut to a sensible size, and the window shows them as
//! plain text only.
//!
//! Experimental: the reply's layout comes from how beacn-lib reads it, not
//! from a real Studio yet.

use beacn_lib::audio::{LinkChannel, LinkedApp};
use serde_json::{Value, json};

/// The most apps shown. A real computer has far fewer playing at once.
pub const MAX_APPS: usize = 64;
/// The most characters of a name shown.
pub const MAX_NAME: usize = 60;
/// The longest name (in bytes) the Studio's move message can carry.
pub const MAX_RAW: usize = 249;

/// One app playing on the second computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortApp {
    /// The name as shown (cleaned).
    pub name: String,
    /// 0 is the main channel, 1 to 4 are Link 1 to Link 4.
    pub channel: u8,
    /// The name exactly as the second computer sent it, which the Studio
    /// needs to move the app. Never shown.
    pub raw: String,
}

/// What the Studio said about its second port.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecondPort {
    /// True when a second computer's helper app is answering.
    pub connected: bool,
    pub apps: Vec<PortApp>,
    /// Set when the Studio couldn't be asked. A plain sentence.
    pub problem: Option<String>,
    /// Set when moving an app didn't work. A plain sentence.
    pub note: Option<String>,
}

/// Shown when the Studio didn't take an app's move.
pub const NOT_MOVED: &str = "The Studio didn't move that app. Press Check again, then try once more.";
/// Shown when the app went away before it could be moved.
pub const APP_GONE: &str = "That app isn't playing on the second computer any more.";

/// Shown when the Studio didn't answer about its second port.
pub const NOT_READ: &str = "Lantern Audio couldn't ask the Studio about its second port. Press Check again in a moment.";

/// The channel's number, as the Studio counts them.
pub fn channel_number(c: LinkChannel) -> u8 {
    match c {
        LinkChannel::System => 0,
        LinkChannel::Link1 => 1,
        LinkChannel::Link2 => 2,
        LinkChannel::Link3 => 3,
        LinkChannel::Link4 => 4,
    }
}

/// The Studio's channel for a number (0 main, 1 to 4 Link 1 to 4).
pub fn channel_from(n: u8) -> Option<LinkChannel> {
    match n {
        0 => Some(LinkChannel::System),
        1 => Some(LinkChannel::Link1),
        2 => Some(LinkChannel::Link2),
        3 => Some(LinkChannel::Link3),
        4 => Some(LinkChannel::Link4),
        _ => None,
    }
}

/// The channel's name in the window.
pub fn channel_label(n: u8) -> &'static str {
    match n {
        1 => "Link 1",
        2 => "Link 2",
        3 => "Link 3",
        4 => "Link 4",
        _ => "Main",
    }
}

/// A name from the other computer, made safe to show: control and
/// formatting characters (which could hide or reorder text) dropped, spaces
/// squeezed, and cut to [`MAX_NAME`] characters.
pub fn clean_name(raw: &str) -> String {
    let kept: String = raw
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !is_hidden_format(*c))
        .collect();
    let squeezed = kept.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let mut out: String = squeezed.chars().take(MAX_NAME).collect();
    if squeezed.chars().count() > MAX_NAME {
        out.push('…');
    }
    out
}

/// Characters that change how text around them shows without showing
/// themselves (direction overrides, zero-width joiners and the like).
fn is_hidden_format(c: char) -> bool {
    matches!(
        c,
        '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            // Blank-looking letters: a name of them alone shows as nothing,
            // and one at the end makes a twin of another app's name.
            | '\u{115f}'
            | '\u{1160}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{ffa0}'
            | '\u{feff}'
            | '\u{00ad}'
            | '\u{061c}'
            | '\u{180e}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

impl SecondPort {
    /// From beacn-lib's answer: `None` means no second computer is talking
    /// to the Studio.
    pub fn from_links(links: Option<Vec<LinkedApp>>) -> Self {
        let Some(links) = links else { return Self::default() };
        let mut apps: Vec<PortApp> = vec![];
        for l in links {
            let shown = clean_name(&l.name);
            if shown.is_empty() || apps.iter().any(|a| a.raw == l.name) {
                continue;
            }
            // Two apps whose names look the same get a number, so moving one
            // never moves the other.
            let mut name = shown.clone();
            let mut n = 2;
            while apps.iter().any(|a| a.name == name) {
                name = format!("{shown} ({n})");
                n += 1;
            }
            apps.push(PortApp { name, channel: channel_number(l.channel), raw: l.name });
            if apps.len() >= MAX_APPS {
                break;
            }
        }
        apps.sort_by_key(|a| a.name.to_lowercase());
        Self { connected: true, apps, problem: None, note: None }
    }

    /// The app shown with this name, for moving it. A name the Studio
    /// couldn't take (empty or too long) isn't offered.
    pub fn app_to_move(&self, shown: &str) -> Option<&PortApp> {
        self.apps.iter().find(|a| a.name == shown && !a.raw.is_empty() && a.raw.len() <= MAX_RAW)
    }

    /// The window's own copy, after moving an app (pretend devices, and
    /// until the Studio is read again).
    pub fn moved(&mut self, shown: &str, channel: u8) -> bool {
        match self.apps.iter_mut().find(|a| a.name == shown) {
            Some(a) if channel <= 4 => {
                a.channel = channel;
                true
            }
            _ => false,
        }
    }

    /// The Studio couldn't be asked.
    pub fn unread() -> Self {
        Self { connected: false, apps: vec![], problem: Some(NOT_READ.to_string()), note: None }
    }

    pub fn to_json(&self) -> Value {
        let apps: Vec<Value> = self
            .apps
            .iter()
            .map(|a| json!({ "name": a.name, "channel": a.channel, "channelName": channel_label(a.channel) }))
            .collect();
        json!({
            "known": true,
            "connected": self.connected,
            "apps": apps,
            "problem": self.problem.clone().unwrap_or_default(),
            "note": self.note.clone().unwrap_or_default(),
        })
    }
}

/// What a pretend Studio in demo mode shows: a second computer with a few
/// apps on different channels.
pub fn demo() -> SecondPort {
    let apps = [("Game", 1), ("Music player", 0), ("Voice chat", 2)]
        .iter()
        .map(|(n, c)| PortApp { name: n.to_string(), channel: *c, raw: n.to_string() })
        .collect();
    SecondPort { connected: true, apps, problem: None, note: None }
}

/// JSON for a device with nothing known about a second port (not a Studio,
/// or not read yet).
pub fn unknown_json() -> Value {
    json!({ "known": false, "connected": false, "apps": [], "problem": "", "note": "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(c: LinkChannel, n: &str) -> LinkedApp {
        LinkedApp { channel: c, name: n.to_string() }
    }

    #[test]
    fn no_second_computer_shows_as_not_connected() {
        let p = SecondPort::from_links(None);
        assert!(!p.connected && p.apps.is_empty() && p.problem.is_none());
        assert_eq!(p.to_json()["known"], true);
    }

    #[test]
    fn apps_come_sorted_with_their_channel() {
        let p = SecondPort::from_links(Some(vec![link(LinkChannel::Link3, "zoom"), link(LinkChannel::System, "Alpha")]));
        assert!(p.connected);
        assert_eq!(p.apps, vec![PortApp { name: "Alpha".into(), channel: 0, raw: "Alpha".into() }, PortApp { name: "zoom".into(), channel: 3, raw: "zoom".into() }]);
        let j = p.to_json();
        assert_eq!(j["apps"][1]["channelName"], "Link 3");
        assert_eq!(j["apps"][0]["channelName"], "Main");
    }

    #[test]
    fn two_apps_that_look_the_same_stay_two() {
        let p = SecondPort::from_links(Some(vec![link(LinkChannel::Link1, "Game"), link(LinkChannel::Link2, "Ga\u{200b}me"), link(LinkChannel::Link3, "Game")]));
        assert_eq!(p.apps.len(), 2, "the very same name is one app");
        assert_eq!(p.app_to_move("Game").unwrap().raw, "Game");
        assert_eq!(p.app_to_move("Game (2)").unwrap().raw, "Ga\u{200b}me");
    }

    #[test]
    fn names_from_the_other_computer_are_made_safe() {
        // Control characters, direction overrides and zero-width characters
        // go; tabs and new lines become single spaces.
        assert_eq!(clean_name("Bad\u{202e}gnp.exe"), "Badgnp.exe");
        assert_eq!(clean_name(" A\tB\n\nC\u{0}\u{7} "), "A B C");
        assert_eq!(clean_name("zero\u{200b}width\u{feff}"), "zerowidth");
        assert_eq!(clean_name("a\u{061c}b\u{180e}c\u{fffa}d\u{e0041}e"), "abcde");
        // Blank-looking letters: alone it's no name, and at the end it's
        // the same name (so the second one gets a number).
        assert_eq!(clean_name("\u{3164}\u{115f}\u{ffa0}\u{2800}"), "");
        let p = SecondPort::from_links(Some(vec![link(LinkChannel::Link1, "Discord"), link(LinkChannel::Link1, "Discord\u{3164}"), link(LinkChannel::Link1, "\u{3164}")]));
        assert_eq!(p.apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Discord", "Discord (2)"]);
        // Markup stays as plain text (the window never reads it as markup).
        assert_eq!(clean_name("<b>Loud</b>"), "<b>Loud</b>");
        let long = "x".repeat(300);
        let c = clean_name(&long);
        assert_eq!(c.chars().count(), MAX_NAME + 1);
        assert!(c.ends_with('…'));
        // Multi-byte names are cut by character, never mid-character.
        let wide = "音".repeat(100);
        assert_eq!(clean_name(&wide).chars().count(), MAX_NAME + 1);
    }

    #[test]
    fn empty_duplicate_and_too_many_names_are_left_out() {
        let mut links = vec![link(LinkChannel::Link1, "\u{0}\u{200b}"), link(LinkChannel::Link1, "Game"), link(LinkChannel::Link2, "Game")];
        for n in 0..200 {
            links.push(link(LinkChannel::System, &format!("App {n:03}")));
        }
        let p = SecondPort::from_links(Some(links));
        assert_eq!(p.apps.len(), MAX_APPS);
        assert_eq!(p.apps.iter().filter(|a| a.name == "Game").count(), 1);
        assert!(p.apps.iter().all(|a| !a.name.is_empty()));
    }

    #[test]
    fn an_app_is_moved_by_the_name_the_second_computer_sent() {
        let mut p = SecondPort::from_links(Some(vec![link(LinkChannel::Link1, "Bad\u{202e}name"), link(LinkChannel::Link1, &"y".repeat(300))]));
        // Shown cleaned, moved by its own name.
        assert_eq!(p.app_to_move("Badname").unwrap().raw, "Bad\u{202e}name");
        // A name too long for the Studio's move message isn't offered.
        let long = p.apps.iter().find(|a| a.name.starts_with('y')).unwrap().name.clone();
        assert!(p.app_to_move(&long).is_none());
        assert!(p.app_to_move("Nobody").is_none());
        assert!(p.moved("Badname", 4) && p.apps.iter().any(|a| a.name == "Badname" && a.channel == 4));
        assert!(!p.moved("Badname", 5) && !p.moved("Nobody", 1));
        for (n, c) in [(0, LinkChannel::System), (3, LinkChannel::Link3)] {
            assert_eq!(channel_from(n), Some(c));
        }
        assert_eq!(channel_from(5), None);
    }

    #[test]
    fn channels_have_plain_names() {
        for (c, n) in [(LinkChannel::System, 0), (LinkChannel::Link1, 1), (LinkChannel::Link4, 4)] {
            assert_eq!(channel_number(c), n);
        }
        assert_eq!(channel_label(9), "Main");
        assert_eq!(unknown_json()["known"], false);
        assert!(SecondPort::unread().problem.is_some());
        assert!(demo().connected && demo().apps.len() == 3);
    }
}

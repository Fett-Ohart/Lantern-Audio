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

/// One app playing on the second computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortApp {
    pub name: String,
    /// 0 is the main channel, 1 to 4 are Link 1 to Link 4.
    pub channel: u8,
}

/// What the Studio said about its second port.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecondPort {
    /// True when a second computer's helper app is answering.
    pub connected: bool,
    pub apps: Vec<PortApp>,
    /// Set when the Studio couldn't be asked. A plain sentence.
    pub problem: Option<String>,
}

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
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{00ad}')
}

impl SecondPort {
    /// From beacn-lib's answer: `None` means no second computer is talking
    /// to the Studio.
    pub fn from_links(links: Option<Vec<LinkedApp>>) -> Self {
        let Some(links) = links else { return Self::default() };
        let mut apps: Vec<PortApp> = vec![];
        for l in links {
            let name = clean_name(&l.name);
            if name.is_empty() || apps.iter().any(|a| a.name == name) {
                continue;
            }
            apps.push(PortApp { name, channel: channel_number(l.channel) });
            if apps.len() >= MAX_APPS {
                break;
            }
        }
        apps.sort_by_key(|a| a.name.to_lowercase());
        Self { connected: true, apps, problem: None }
    }

    /// The Studio couldn't be asked.
    pub fn unread() -> Self {
        Self { connected: false, apps: vec![], problem: Some(NOT_READ.to_string()) }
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
        })
    }
}

/// What a pretend Studio in demo mode shows: a second computer with a few
/// apps on different channels.
pub fn demo() -> SecondPort {
    let apps = [("Game", 1), ("Music player", 0), ("Voice chat", 2)]
        .iter()
        .map(|(n, c)| PortApp { name: n.to_string(), channel: *c })
        .collect();
    SecondPort { connected: true, apps, problem: None }
}

/// JSON for a device with nothing known about a second port (not a Studio,
/// or not read yet).
pub fn unknown_json() -> Value {
    json!({ "known": false, "connected": false, "apps": [], "problem": "" })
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
        assert_eq!(p.apps, vec![PortApp { name: "Alpha".into(), channel: 0 }, PortApp { name: "zoom".into(), channel: 3 }]);
        let j = p.to_json();
        assert_eq!(j["apps"][1]["channelName"], "Link 3");
        assert_eq!(j["apps"][0]["channelName"], "Main");
    }

    #[test]
    fn names_from_the_other_computer_are_made_safe() {
        // Control characters, direction overrides and zero-width characters
        // go; tabs and new lines become single spaces.
        assert_eq!(clean_name("Bad\u{202e}gnp.exe"), "Badgnp.exe");
        assert_eq!(clean_name(" A\tB\n\nC\u{0}\u{7} "), "A B C");
        assert_eq!(clean_name("zero\u{200b}width\u{feff}"), "zerowidth");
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

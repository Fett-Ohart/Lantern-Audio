// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! "Sort new apps into channels": which channel an app's sound belongs on,
//! by the kind of app it is. On from the start for new people, and only for
//! apps they haven't moved themselves.

use crate::pw_config::surround_node;
use crate::sound_graph::{Graph, Mixer, Node, app_channel, on_surround};
use std::collections::BTreeMap;

/// Channels by their place in `pw_config::CHANNELS`.
const CHAT: usize = 1;
const MUSIC: usize = 2;
const BROWSER: usize = 3;
const GAME: usize = 4;

/// Known apps, by the start of a word in their name or program.
const KNOWN: [(usize, &[&str]); 4] = [
    (CHAT, &["discord", "vesktop", "webcord", "legcord", "armcord", "teamspeak", "ts3client", "mumble", "zoom", "teams", "slack", "skype", "signal", "element", "telegram", "jitsi", "linphone", "webex", "guilded", "voice chat"]),
    (MUSIC, &["spotify", "rhythmbox", "strawberry", "clementine", "elisa", "amberol", "lollypop", "audacious", "deadbeef", "cider", "tidal", "feishin", "quodlibet", "cantata", "mpd", "music player", "juk", "tauon", "youtube music", "youtube-music"]),
    (BROWSER, &["firefox", "chrom", "google chrome", "brave", "vivaldi", "opera", "msedge", "microsoft edge", "librewolf", "zen browser", "zen-b", "falkon", "epiphany", "gnome web", "waterfox", "floorp", "tor browser", "web browser"]),
    (GAME, &["wine", "proton", "gamescope", "retroarch", "minecraft", "dolphin-emu", "pcsx2", "rpcs3", "ryujinx", "yuzu", "ppsspp", "lutris", "heroic", "steam_app"]),
];

/// The channel for an app, or None when it isn't one we know. `binary` is
/// the program that plays the sound: Windows games run through Wine or
/// Proton, whatever their own name is.
pub fn channel_for(app: &str, binary: &str) -> Option<usize> {
    let (app, binary) = (app.to_lowercase(), binary.to_lowercase());
    let starts = |text: &str, w: &str| text.match_indices(w).any(|(i, _)| !text[..i].chars().next_back().is_some_and(char::is_alphanumeric));
    // The app's own name first: a voice app run through Wine is still one.
    let by = |text: &str| KNOWN.iter().find(|(_, words)| words.iter().any(|w| starts(text, w))).map(|(c, _)| *c);
    // Many programs built on a browser's engine call their sound "Chromium".
    // Apps are remembered by that name, so moving one would move them all, the
    // browser too: left where they are.
    if app.starts_with("chromium") && !binary.is_empty() && by(&binary) != Some(BROWSER) {
        return None;
    }
    by(&app).or_else(|| by(&binary)).or_else(|| app.ends_with(".exe").then_some(GAME))
}

/// Apps to put on a channel now: playing, known, and neither moved by the
/// person before (`kept`) nor taken out by them (`left`). A channel the
/// person gave another name is theirs, so nothing is sorted into it, nor into
/// one that isn't in the row: nobody would see where the app went.
pub fn plan<'a>(g: &'a Graph, m: &Mixer, kept: &BTreeMap<String, usize>, left: &[String]) -> Vec<(&'a Node, usize)> {
    let own = Mixer::default();
    let mut out: Vec<(&Node, usize)> = Vec::new();
    for a in g.apps() {
        if a.app.is_empty() || kept.contains_key(&a.app) || left.contains(&a.app) {
            continue;
        }
        let Some(ch) = channel_for(&a.app, &a.binary).filter(|c| !m.gone[c + 1] && !m.hidden[c + 1]) else { continue };
        // The mixer starts with Main Out, so its names are one further on.
        if m.names.get(ch + 1) != own.names.get(ch + 1) {
            continue;
        }
        // Not linked yet, so there's no telling if it's for the surround
        // output: the next look will.
        if a.sends_to.is_empty() && g.by_name(&surround_node()).is_some() {
            continue;
        }
        // On the surround output: where a game wants to be. Only the default
        // output puts anything else there.
        if on_surround(a) && (m.surround_channel() == Some(ch) || ch == GAME || g.configured_default != Some(surround_node())) {
            continue;
        }
        // On a channel already (moved in the desktop's sound settings):
        // that's a choice too, unless it's System, where the default output
        // puts everything.
        if app_channel(a).is_some_and(|c| c != ch && c != 5) {
            continue;
        }
        // Sent to an output of its own there, away from the default one:
        // a choice as well. (With the default unplugged there's no telling.)
        if let Some(d) = g.configured_default.as_deref().filter(|d| g.by_name(d).is_some())
            && app_channel(a).is_none()
            && !a.sends_to.iter().any(|t| t == d)
            && a.sends_to.iter().any(|t| g.outputs().iter().any(|o| o.name == *t))
        {
            continue;
        }
        out.push((a, ch));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pw_config;

    #[test]
    fn knows_the_usual_apps() {
        for (app, bin, ch) in [
            ("WEBRTC VoiceEngine", "Discord", CHAT), ("Discord", "", CHAT), ("TeamSpeak3", "ts3client_linux_amd64", CHAT), ("TeamSpeak", "TeamSpeak", CHAT),
            ("spotify", "spotify", MUSIC), ("Firefox", "firefox", BROWSER), ("Chromium", "chromium", BROWSER), ("Google Chrome", "chrome", BROWSER),
            ("Game.exe", "wine64-preloader", GAME), ("Hollow Knight", "wine-preloader", GAME), ("thing.exe", "", GAME), ("Discord.exe", "wine64-preloader", CHAT),
        ] {
            assert_eq!(channel_for(app, bin), Some(ch), "{app} {bin}");
        }
        for (app, bin) in [("", ""), ("Notifications", "plasmashell"), ("Seamonkey", "swine"), ("Untitled", "obs"), ("Achromatic", ""), ("Chromium", "TeamSpeak"), ("Chromium", "slack"), ("Chromium", "obsidian")] {
            assert_eq!(channel_for(app, bin), None, "{app} {bin}");
        }
    }

    #[test]
    fn leaves_the_persons_own_choices_alone() {
        let app = |id, app: &str, to: Option<usize>| Node { id, app: app.into(), name: app.into(), class: "Stream/Output/Audio".into(), sends_to: to.map(pw_config::channel_node).into_iter().collect(), ..Node::default() };
        let g = Graph { nodes: vec![app(1, "Discord", None), app(2, "spotify", Some(5)), app(3, "Firefox", Some(6)), app(4, "Chromium", None), app(5, "mumble", None), app(6, "Something", None)], ..Graph::default() };
        let kept = [("Chromium".to_string(), 7usize)].into();
        let left = ["mumble".to_string()];
        let got = |m: &Mixer| plan(&g, m, &kept, &left).into_iter().map(|(a, c)| (a.id, c)).collect::<Vec<_>>();
        assert_eq!(got(&Mixer::default()), [(1, CHAT), (2, MUSIC)]);
        let mut m = Mixer::default();
        m.names[MUSIC + 1] = "Guitar".into();
        assert_eq!(got(&m), [(1, CHAT)], "a renamed channel is the person's own");
        m.hidden[CHAT + 1] = true;
        assert_eq!(got(&m), [], "nobody would see where it went");
    }

    #[test]
    fn a_new_persons_games_go_to_game() {
        let app = |id, app: &str| Node { id, app: app.into(), name: app.into(), class: "Stream/Output/Audio".into(), sends_to: vec![pw_config::channel_node(5)], ..Node::default() };
        let g = Graph { nodes: vec![app(1, "Discord"), app(2, "Firefox"), app(3, "Game.exe")], ..Graph::default() };
        let got: Vec<_> = plan(&g, &Mixer::new_person(), &BTreeMap::new(), &[]).into_iter().map(|(a, c)| (a.id, c)).collect();
        assert_eq!(got, [(3, GAME)], "Chat and Browser aren't there until they're added");
    }

    #[test]
    fn an_app_sent_to_another_output_stays_there() {
        let out = |id, n: &str| Node { id, name: n.into(), class: "Audio/Sink".into(), ..Node::default() };
        let mut app = Node { id: 9, app: "spotify".into(), class: "Stream/Output/Audio".into(), sends_to: vec!["alsa_output.hdmi".into()], ..Node::default() };
        let sorted = |app: &Node, default: &str| {
            let g = Graph { nodes: vec![out(1, "alsa_output.hdmi"), out(2, "alsa_output.speakers"), app.clone()], configured_default: Some(default.into()), ..Graph::default() };
            !plan(&g, &Mixer::default(), &BTreeMap::new(), &[]).is_empty()
        };
        assert!(!sorted(&app, "alsa_output.speakers"), "sent to the TV by hand");
        assert!(sorted(&app, "alsa_output.hdmi"), "just where everything goes");
        assert!(sorted(&app, "alsa_output.unplugged"));
        app.sends_to.clear();
        assert!(sorted(&app, "alsa_output.speakers"));
        // The surround output is a choice too, unless it's where everything
        // goes.
        app.sends_to = vec![surround_node()];
        assert!(!sorted(&app, "alsa_output.speakers"));
        let g = |app: &Node| Graph { nodes: vec![out(1, &surround_node()), app.clone()], configured_default: Some(surround_node()), ..Graph::default() };
        let mut m = Mixer::default();
        m.fx.surround = true;
        assert_eq!(plan(&g(&app), &m, &BTreeMap::new(), &[]).len(), 1, "music isn't for the surround output");
        app.app = "Game.exe".into();
        assert!(plan(&g(&Node { sends_to: vec![], ..app.clone() }), &m, &BTreeMap::new(), &[]).is_empty(), "no telling yet");
        for to in [5, 7] {
            m.surround_to = to;
            assert!(plan(&g(&app), &m, &BTreeMap::new(), &[]).is_empty(), "a game stays, wherever that's heard");
        }
    }
}

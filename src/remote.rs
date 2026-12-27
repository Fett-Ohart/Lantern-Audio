// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! `lantern-audio do ...`: other programs on this PC (a stream deck app, a
//! desktop's own shortcut keys, a script) asking the running copy to do
//! something. Off until the person turns it on in Settings.
//!
//! It goes over the same socket as "show your window" (app_instance.rs):
//! a file only this user can open, never the network. Only the short list
//! below can be asked for. Nothing here touches phantom power, firmware,
//! pairing or settings, and a volume goes no higher than its fader. Nothing
//! here can start a recording either: it only saves a replay the person
//! turned on.

use serde_json::{Value, json};

pub const HELP: &str = "\
lantern-audio do: ask the running Lantern Audio to do something.
First turn on \"Let other programs on this PC control Lantern Audio\" in Settings.

    lantern-audio do mic mute|unmute|toggle
    lantern-audio do mute|unmute|toggle <channel> [how]
    lantern-audio do volume <channel> <0-100, +5 or -5> [you|stream]
    lantern-audio do profile <name>
    lantern-audio do profile number <1-8>  The first, second... in your list
    lantern-audio do next profile      The one after this one in your list
    lantern-audio do swap              Listen on your other listening device
    lantern-audio do view yours|stream|toggle  Which mix a Mix Create's knobs turn
    lantern-audio do page <1-9>|next   The channels on a Mix's or Mix Create's knobs
    lantern-audio do link mute|unmute|toggle send|receive
                                       Lantern Link: what this PC sends or plays
    lantern-audio do sound <1-8>|stop  Press a sound button, or stop them all
    lantern-audio do bleep             Bleep your mic for a second
    lantern-audio do replay            Save the instant replay, when it's on
    lantern-audio do show              Bring up the window
    lantern-audio do status            Print the mixer as JSON

A channel is its name (\"Main Out\", Chat, \"Extra 1\") or its number, 0 for
Main Out to 8 for Extra 2. How it mutes: all (everywhere, the usual), you
(Your mix), stream (everything others hear: the Stream mix, voice chat and
the recordings), stream-only (the Stream mix only, not voice chat or the
recordings), chat, recordings, or chosen (the way its Button setting on the
Channels page says).";

/// The longest request, in bytes.
pub const MAX: usize = 1000;

/// What was asked for, checked. The window does it (qml/RemoteBridge.qml)
/// and looks channel and profile names up.
pub fn parse(words: &[String]) -> Result<Value, String> {
    let w: Vec<&str> = words.iter().map(String::as_str).collect();
    let name = |n: &str| {
        let ok = !n.trim().is_empty() && n.chars().count() <= 100 && !n.chars().any(char::is_control);
        if ok { Ok(n.trim().to_string()) } else { Err("That name is empty or too long.".to_string()) }
    };
    match w.as_slice() {
        ["mic", how @ ("mute" | "unmute" | "toggle")] => Ok(json!({ "do": "mic", "how": how })),
        [how @ ("mute" | "unmute" | "toggle"), ch] => Ok(json!({ "do": "mute", "how": how, "channel": name(ch)?, "mix": "all" })),
        [how @ ("mute" | "unmute" | "toggle"), ch, mix @ ("all" | "you" | "stream" | "stream-only" | "chat" | "recordings" | "chosen")] => {
            Ok(json!({ "do": "mute", "how": how, "channel": name(ch)?, "mix": mix }))
        }
        ["volume", ch, v] => volume(&name(ch)?, v, "you"),
        ["volume", ch, v, mix @ ("you" | "stream")] => volume(&name(ch)?, v, mix),
        ["profile", n] => Ok(json!({ "do": "profile", "name": name(n)? })),
        ["profile", "number", n] => match n.parse::<u8>() {
            Ok(n @ 1..=8) => Ok(json!({ "do": "profileat", "place": n })),
            _ => Err("A profile's number is from 1 to 8, as your list of profiles goes.".into()),
        },
        ["next", "profile"] => Ok(json!({ "do": "nextprofile" })),
        ["swap"] => Ok(json!({ "do": "swap" })),
        ["view", how @ ("yours" | "stream" | "toggle")] => Ok(json!({ "do": "view", "how": how })),
        ["page", "next"] => Ok(json!({ "do": "page", "page": 0 })),
        ["page", n] => match n.parse::<u8>() {
            Ok(n @ 1..=9) => Ok(json!({ "do": "page", "page": n })),
            _ => Err("A page is a number from 1 to 9, or next.".into()),
        },
        ["link", how @ ("mute" | "unmute" | "toggle"), way @ ("send" | "receive")] => Ok(json!({ "do": "link", "how": how, "way": way })),
        ["bleep"] => Ok(json!({ "do": "bleep" })),
        ["replay"] => Ok(json!({ "do": "replay" })),
        ["sound", "stop"] => Ok(json!({ "do": "sound", "pad": 0 })),
        ["sound", n] => match n.parse::<u8>() {
            Ok(n @ 1..=8) => Ok(json!({ "do": "sound", "pad": n })),
            _ => Err("A sound button is a number from 1 to 8.".into()),
        },
        ["show"] => Ok(json!({ "do": "show" })),
        ["status"] => Ok(json!({ "do": "status" })),
        _ => Err("Lantern Audio doesn't know that. \"lantern-audio do\" lists what it can do.".into()),
    }
}

fn volume(channel: &str, v: &str, mix: &str) -> Result<Value, String> {
    let bad = || "A volume is a number from 0 to 100, or a step like +5 or -5.".to_string();
    let step = v.starts_with(['+', '-']);
    let digits = v.strip_prefix(['+', '-']).unwrap_or(v);
    let digits = digits.strip_suffix('%').unwrap_or(digits);
    if digits.is_empty() || digits.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let n: i32 = digits.parse().map_err(|_| bad())?;
    if n > 100 {
        return Err(bad());
    }
    let n = if v.starts_with('-') { -n } else { n };
    Ok(json!({ "do": "volume", "channel": channel, "mix": mix, "by": step, "value": n }))
}

/// The request as one line for the socket.
pub fn to_line(words: &[String]) -> String {
    format!("do {}\n", json!(words))
}

/// A line from the socket, or None if it isn't a "do" request. The words
/// are checked again on this side: the sender may be any program.
/// Text for a terminal, with control characters (escape codes) left out.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

pub fn from_line(line: &str) -> Option<Result<Value, String>> {
    let rest = line.trim_end().strip_prefix("do ")?;
    let words: Result<Vec<String>, _> = serde_json::from_str(rest);
    Some(match words {
        Ok(w) if w.len() <= 8 => parse(&w),
        _ => Err("That request couldn't be read.".into()),
    })
}

/// `lantern-audio do ...` itself. Gives the exit code.
pub fn run(words: &[String]) -> i32 {
    if words.is_empty() || matches!(words[0].as_str(), "help" | "--help" | "-h") {
        println!("{HELP}");
        return 0;
    }
    if let Err(why) = parse(words) {
        eprintln!("{why}");
        return 2;
    }
    let line = to_line(words);
    if line.len() > MAX {
        eprintln!("That's too long.");
        return 2;
    }
    match crate::app_instance::ask(&crate::app_instance::socket_path(), &line) {
        None => {
            eprintln!("Lantern Audio isn't running, or didn't answer.");
            1
        }
        Some(a) => match a.trim_end().split_once(' ').unwrap_or((a.trim_end(), "")) {
            ("ok", "") => 0,
            // Shown in a terminal: nothing in it may move the cursor or
            // change what's on the screen.
            ("ok", more) => {
                println!("{}", printable(more));
                0
            }
            (_, why) => {
                eprintln!("{}", printable(why));
                1
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_shown_in_the_terminal_holds_no_escape_codes() {
        assert_eq!(printable("ok \u{1b}[2J\u{1b}]0;title\u{7}done"), "ok [2J]0;titledone");
    }

    fn p(s: &str) -> Result<Value, String> {
        parse(&s.split('|').map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn knows_the_short_list() {
        assert_eq!(p("mic|toggle").unwrap(), json!({ "do": "mic", "how": "toggle" }));
        assert_eq!(p("mute|Main Out").unwrap()["mix"], "all");
        assert_eq!(p("toggle|Chat|stream").unwrap(), json!({ "do": "mute", "how": "toggle", "channel": "Chat", "mix": "stream" }));
        for mix in ["all", "you", "stream", "stream-only", "chat", "recordings", "chosen"] {
            assert_eq!(p(&format!("mute|#3|{mix}")).unwrap(), json!({ "do": "mute", "how": "mute", "channel": "#3", "mix": mix }));
        }
        assert_eq!(p("volume|Music|50").unwrap(), json!({ "do": "volume", "channel": "Music", "mix": "you", "by": false, "value": 50 }));
        assert_eq!(p("volume|Music|-5%|stream").unwrap()["value"], -5);
        assert_eq!(p("volume|Music|+0").unwrap()["by"], true);
        assert_eq!(p("profile|Late night").unwrap()["name"], "Late night");
        assert_eq!(p("profile|number|2").unwrap(), json!({ "do": "profileat", "place": 2 }));
        assert_eq!(p("next|profile").unwrap(), json!({ "do": "nextprofile" }));
        assert_eq!(p("view|stream").unwrap(), json!({ "do": "view", "how": "stream" }));
        assert_eq!(p("view|toggle").unwrap()["how"], "toggle");
        assert_eq!(p("page|2").unwrap(), json!({ "do": "page", "page": 2 }));
        assert_eq!(p("page|next").unwrap(), json!({ "do": "page", "page": 0 }));
        assert_eq!(p("link|mute|send").unwrap(), json!({ "do": "link", "how": "mute", "way": "send" }));
        assert_eq!(p("link|toggle|receive").unwrap(), json!({ "do": "link", "how": "toggle", "way": "receive" }));
        // A profile can still be called "number" or "next".
        assert_eq!(p("profile|number").unwrap()["name"], "number");
        assert_eq!(p("profile|next").unwrap()["name"], "next");
        assert_eq!(p("sound|3").unwrap(), json!({ "do": "sound", "pad": 3 }));
        assert_eq!(p("sound|stop").unwrap()["pad"], 0);
        for s in ["swap", "show", "status", "bleep", "replay"] {
            assert_eq!(p(s).unwrap()["do"], s);
        }
    }

    #[test]
    fn turns_everything_else_down() {
        for s in ["", "quit", "mic", "mic|on", "mute", "mute|", "mute|a|b", "volume|Music", "volume|Music|101", "volume|Music|1000", "volume|Music|5.5",
                  "volume|Music|--5", "volume|Music|+", "volume|Music|NaN", "volume|Music|50|all", "mute|Chat|Chat", "mute|Chat|streamonly", "toggle|Chat|chosen|x", "volume|Chat|5|chosen", "profile", "profile| ", "profile|number|0", "profile|number|9", "profile|number|x", "profile|number|1|2", "next", "next|profiles", "profile|next|x", "page", "page|0", "page|10", "page|x", "page|1|2", "view", "view|you", "view|all", "view|stream|x", "link", "link|mute", "link|mute|both", "link|on|send", "link|mute|send|x", "link|pair|send", "phantom|on", "swap|x", "sound", "sound|0", "sound|9", "sound|x", "record", "record|start", "replay|on"] {
            assert!(p(s).is_err(), "{s:?}");
        }
        assert!(parse(&[]).is_err());
        assert!(parse(&["profile".into(), "x".repeat(101)]).is_err());
        assert!(parse(&["profile".into(), "a\nb".into()]).is_err());
    }

    #[test]
    fn the_line_comes_back_the_same_and_junk_doesnt() {
        let w = vec!["profile".to_string(), "Ünï \"quoted\" name".to_string()];
        let line = to_line(&w);
        assert_eq!(line.matches('\n').count(), 1);
        assert_eq!(from_line(&line).unwrap(), parse(&w));
        assert!(from_line("show\n").is_none());
        for bad in ["do mic toggle\n", "do {}\n", "do [1]\n", "do [\"quit\"]\n", "do [\"show\",[]]\n"] {
            assert!(from_line(bad).unwrap().is_err(), "{bad}");
        }
        assert!(from_line(&to_line(&vec!["x".to_string(); 9])).unwrap().is_err());
    }
}

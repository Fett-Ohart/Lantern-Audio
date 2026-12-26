// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The details for a bug report about anything in the app (Settings,
//! "Something not working?").
//!
//! It's text the person reads in full and copies themselves; nothing is
//! ever sent. It holds only what's listed here: versions, the kind of
//! desktop, what's plugged in (model and firmware, never a serial number)
//! and which switches are on. No user, PC, app, channel or profile names,
//! no folders, addresses, keys or codes. Whatever a message might still
//! carry goes through [`scrub`] last.

use serde_json::Value;

/// What the computer says about itself.
#[derive(Debug, Clone, Default)]
pub struct Computer {
    /// PRETTY_NAME in /etc/os-release.
    pub system: String,
    /// XDG_CURRENT_DESKTOP.
    pub desktop: String,
    /// PipeWire's version, or "" when it isn't there.
    pub pipewire: String,
    /// The Qt this copy runs on.
    pub qt: String,
    /// How this copy was installed.
    pub package: &'static str,
    /// The person's home folder, user and PC names, only to take them out.
    pub private: Vec<String>,
}

unsafe extern "C" {
    fn lantern_qt_version() -> *const std::ffi::c_char;
}

/// One line of plain text, not too long, without control characters.
fn line(s: &str, max: usize) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(max).collect::<String>().trim().to_string()
}

/// PRETTY_NAME from os-release's text.
pub fn system_name(os_release: &str) -> String {
    let v = os_release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("");
    line(v.trim().trim_matches(['"', '\'']), 80)
}

/// The version in `pw-dump --version`'s answer ("Linked with libpipewire
/// 1.0.5").
pub fn pipewire_version(text: &str) -> String {
    text.lines()
        .rev()
        .filter(|l| l.contains("libpipewire"))
        .filter_map(|l| l.split_whitespace().last())
        .find(|w| !w.is_empty() && w.len() < 16 && w.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .unwrap_or("")
        .to_string()
}

impl Computer {
    pub fn read() -> Self {
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
        let package = if std::env::var_os("APPIMAGE").is_some() {
            "AppImage"
        } else if std::env::current_exe().is_ok_and(|p| p == std::path::Path::new("/usr/bin/lantern-audio")) {
            "package"
        } else {
            "built from source"
        };
        Computer {
            system: system_name(&read("/etc/os-release")),
            desktop: line(&env("XDG_CURRENT_DESKTOP"), 40),
            pipewire: pipewire_version(&crate::sound_graph::tools_version()),
            // SAFETY: Qt answers with a fixed text that is never freed.
            qt: unsafe { std::ffi::CStr::from_ptr(lantern_qt_version()) }.to_string_lossy().into_owned(),
            package,
            private: vec![env("HOME"), env("USER"), read("/proc/sys/kernel/hostname").trim().to_string()],
        }
    }
}

/// Take out anything private that a message could still hold: the person's
/// folder, user name and PC name, network addresses, and long runs of
/// letters and digits (serial numbers, keys, ids).
pub fn scrub(text: &str, private: &[String]) -> String {
    let mut out = text.to_string();
    let mut names: Vec<&String> = private.iter().filter(|p| p.chars().count() >= 3 && p.as_str() != "/root").collect();
    names.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for p in names {
        // The home folder anywhere; a name only as a whole word, so a user
        // called "ink" doesn't turn "Link" into "L(private)".
        if p.contains('/') {
            out = out.replace(p.as_str(), "(private)");
            continue;
        }
        let mut done = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(i) = rest.find(p.as_str()) {
            let end = i + p.len();
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            let before = rest[..i].chars().next_back().or(done.chars().next_back());
            done.push_str(&rest[..i]);
            done.push_str(if edge(before) && edge(rest[end..].chars().next()) { "(private)" } else { p });
            rest = &rest[end..];
        }
        done.push_str(rest);
        out = done;
    }
    // A firmware version ("1.3.2.199") reads just like an address.
    let mut before = "";
    let words = |l| -> Vec<String> { str::split(l, ' ').map(|w| if std::mem::replace(&mut before, w) == "firmware" { w.to_string() } else { hide_ids(w) }).collect() };
    out.split('\n').map(words).map(|w| w.join(" ")).collect::<Vec<_>>().join("\n")
}

/// A word that is an address or a long id becomes "(hidden)".
fn hide_ids(word: &str) -> String {
    let core = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != ':' && c != '[');
    let bare = core.trim_matches(['[', ']']);
    // "192.168.1.20:47800" too.
    let host = bare.rsplit_once(':').map_or(bare, |(h, p)| if p.chars().all(|c| c.is_ascii_digit()) && h.contains('.') { h } else { bare });
    let v4 = host.split('.').count() == 4 && host.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let v6 = bare.matches(':').count() >= 2 && bare.parse::<std::net::Ipv6Addr>().is_ok();
    let id = bare.len() >= 16 && bare.chars().all(|c| c.is_ascii_alphanumeric()) && bare.chars().any(|c| c.is_ascii_digit());
    if v4 || v6 || id { word.replacen(bare, "(hidden)", 1) } else { word.to_string() }
}

/// The report. `app` is what the window knows (see SettingsPage.qml's
/// `reportFacts`); anything unknown in it is left out.
pub fn compose(version: &str, c: &Computer, app: &Value) -> String {
    let text = |v: &Value, k: &str, max: usize| line(v.get(k).and_then(Value::as_str).unwrap_or(""), max);
    let yes = |k: &str| if app.get(k).and_then(Value::as_bool).unwrap_or(false) { "on" } else { "off" };
    let or = |s: String, none: &str| if s.is_empty() { none.to_string() } else { s };
    let mut l = vec![
        format!("Lantern Audio {} ({})", line(version, 80), c.package),
        format!("System: {}", or(line(&c.system, 80), "not known")),
        format!("Desktop: {}, {}", or(line(&c.desktop, 40), "not known"), or(text(app, "display", 20), "not known")),
        format!("Qt: {}", or(line(&c.qt, 20), "not known")),
        format!("PipeWire: {}", or(line(&c.pipewire, 20), "not found")),
        format!("Sound devices: {} ({})", yes("sound"), or(text(app, "soundState", 20), "not known")),
        format!("Sample rate: {}", or(text(app, "rate", 10), "auto")),
        format!("Demo mode: {}", yes("demo")),
        format!("Lantern Link: {}", yes("link")),
        format!("Beacn gear access: {}", or(text(app, "access", 20), "not known")),
    ];
    let (now, least) = crate::link_audio::sound_pieces();
    if now > 0 {
        l.push(format!("Sound pieces: {now} samples, smallest {least}"));
    }
    for (i, p) in app.get("linkPcs").and_then(Value::as_array).into_iter().flatten().take(8).enumerate() {
        let n = |k: &str| p.get(k).and_then(Value::as_f64).unwrap_or(0.0).round() as i64;
        let on = |k: &str| p.get(k).and_then(Value::as_bool) == Some(true);
        l.push(format!(
            "Linked PC {}: {}, {}{}; sent {}, received {}, lost {}, late {}, ran dry {}; delay {} ms (highest {}), waiting time {} ms{}",
            i + 1,
            if on("here") { "connected" } else { "not connected" },
            or(text(p, "way", 10), "send"),
            if on("stopped") { ", stopped for being too loud" } else { "" },
            n("sent"), n("received"), n("lost"), n("late"), n("dry"), n("delay"), n("delayMax"), n("wait"), text(p, "video", 300)
        ));
    }
    let devices = app.get("devices").and_then(Value::as_array).cloned().unwrap_or_default();
    if devices.is_empty() {
        l.push("Beacn gear: none plugged in".into());
    }
    for d in devices.iter().take(16) {
        let mut s = format!("Beacn gear: {}, firmware {}", or(text(d, "model", 40), "not known"), or(text(d, "firmware", 20), "not known"));
        if d.get("demo").and_then(Value::as_bool).unwrap_or(false) {
            s += " (pretend)";
        }
        let p = text(d, "problem", 200);
        if !p.is_empty() {
            s += &format!(". Problem: {p}");
        }
        l.push(s);
    }
    for (k, what) in [("soundProblem", "Sound"), ("linkProblem", "Lantern Link"), ("deviceProblem", "Last device problem")] {
        let p = text(app, k, 300);
        if !p.is_empty() {
            l.push(format!("{what}: {p}"));
        }
    }
    scrub(&l.join("\n"), &c.private)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn computer() -> Computer {
        Computer {
            system: "SteamOS".into(),
            desktop: "KDE".into(),
            pipewire: "1.2.7".into(),
            qt: "6.8.1".into(),
            package: "AppImage",
            private: vec!["/home/sam".into(), "sam".into(), "sams-pc".into()],
        }
    }

    #[test]
    fn says_what_helps() {
        let app = json!({ "display": "wayland", "sound": true, "soundState": "on", "rate": "auto", "demo": false,
            "devices": [{ "model": "Beacn Mic", "firmware": "1.3.2.199" }], "soundProblem": "" });
        let r = compose("0.1.0", &computer(), &app);
        for want in ["Lantern Audio 0.1.0 (AppImage)", "System: SteamOS", "Desktop: KDE, wayland", "PipeWire: 1.2.7", "Qt: 6.8.1", "Sound devices: on (on)", "Beacn Mic, firmware 1.3.2.199"] {
            assert!(r.contains(want), "{want} in\n{r}");
        }
        assert!(!r.contains("Sound: "), "no empty problems");
    }

    #[test]
    fn holds_nothing_private() {
        let app = json!({ "soundProblem": "couldn't write /home/sam/.config/pipewire/x.conf on sams-pc for sam",
            "linkProblem": "no answer from 192.168.1.20:47800 or [fe80::1] or 8.8.4.4, 203.0.113.999 or 2001:db8::5",
            "deviceProblem": "device A1B2C3D4E5F6A7B8C9 is busy", "serial": "SECRET", "profile": "My profile",
            "devices": [{ "model": "Beacn Mic", "firmware": "1.3.2.199", "serial": "0123456789ABCDEF01", "title": "Sam's mic" }] });
        let r = compose("0.1.0", &computer(), &app);
        for bad in ["sam", "8.8.4.4", "203.0", "192.168", "fe80", "2001:db8", "A1B2C3", "SECRET", "My profile", "0123456789", "Sam's"] {
            assert!(!r.contains(bad), "{bad} in\n{r}");
        }
        assert!(r.contains("(private)/.config/pipewire/x.conf"));
    }

    #[test]
    fn a_short_user_name_leaves_other_words_alone() {
        let p = vec!["/home/ink".to_string(), "ink".into(), "io".into()];
        assert_eq!(scrub("Lantern Link: audio on, ink said", &p), "Lantern Link: audio on, (private) said");
    }

    #[test]
    fn long_or_odd_text_cant_break_the_report() {
        let app = json!({ "soundProblem": format!("a\nb\u{7}{}", "x ".repeat(5000)), "devices": vec![json!({}); 500], "sound": "yes", "qt": 5 });
        let r = compose("v", &computer(), &app);
        assert!(r.len() < 3000 && r.lines().count() < 40, "{}", r.len());
        assert_eq!(compose("v", &computer(), &Value::Null).lines().last(), Some("Beacn gear: none plugged in"));
    }

    #[test]
    fn versions_are_read() {
        assert_eq!(system_name("NAME=x\nPRETTY_NAME=\"Linux Mint 22\"\n"), "Linux Mint 22");
        assert_eq!(system_name(""), "");
        assert_eq!(pipewire_version("pw-dump\nCompiled with libpipewire 1.0.4\nLinked with libpipewire 1.0.5\n"), "1.0.5");
        assert_eq!(pipewire_version("nothing"), "");
    }
}

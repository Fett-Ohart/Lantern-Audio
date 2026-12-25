// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Shortcut keys that work in any window (cpp/shortcuts.cpp). Off until
//! the person turns them on; the desktop then asks which keys to use and
//! keeps them. Each press does one thing from the same short list as
//! `lantern-audio do` (src/remote.rs).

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
        /// "off", "asking" (the desktop is asking the person), "on",
        /// "missing" (this desktop can't) or "refused" (the person closed
        /// the desktop's question).
        #[qproperty(QString, state)]
        /// The shortcuts and the keys the person picked, as JSON:
        /// [{id, about, group, keys}], in the order Settings lists them.
        #[qproperty(QString, keys_json)]
        type ShortcutKeys = super::ShortcutKeysRust;

        #[qinvokable]
        fn turn_on(self: Pin<&mut ShortcutKeys>);

        #[qinvokable]
        fn turn_off(self: Pin<&mut ShortcutKeys>);

        /// Open the desktop's own page to change the keys. False when this
        /// desktop has none; its System Settings can still do it.
        #[qinvokable]
        fn change_keys(self: &ShortcutKeys) -> bool;

        /// A shortcut was pressed: do this (JSON, as src/remote.rs makes).
        #[qsignal]
        fn pressed(self: Pin<&mut ShortcutKeys>, act: &QString);
    }

    impl cxx_qt::Threading for ShortcutKeys {}
}

use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char, c_int};
use std::pin::Pin;
use std::sync::Mutex;

/// One shortcut: its id (the desktop keeps the person's key by it, so it
/// never changes), what the desktop calls it, the heading it's under in
/// Settings, and the words it does, as `lantern-audio do` takes them.
pub struct Key {
    pub id: String,
    pub about: String,
    pub group: &'static str,
    pub words: Vec<String>,
}

fn key(id: &str, about: &str, group: &'static str, words: &[&str]) -> Key {
    Key { id: id.into(), about: about.into(), group, words: words.iter().map(|w| (*w).to_string()).collect() }
}

const LISTENING: &str = "Mic and listening";
const CHANNELS: &str = "Mixer channels";
const PROFILES: &str = "Profiles";
const SOUNDS: &str = "Sound buttons";
const MIX_CREATE: &str = "Mix Create";
const LINK: &str = "Lantern Link";

/// The mixer's channels as qml/style/MixState.qml first names them. A key
/// goes by the channel's place, so renaming one never breaks its key.
const FIRST_NAMES: [&str; 9] = ["Main Out", "Mic", "Chat", "Music", "Browser", "Game", "System", "Extra 1", "Extra 2"];

/// Two keys for each channel: mute it the way its Button setting (on the
/// Channel page) says, and mute it everywhere. These names show in the
/// desktop's own list of shortcuts, so they stay short and plain.
fn channel_keys() -> Vec<Key> {
    let mut out = Vec::new();
    for (i, first) in FIRST_NAMES.iter().enumerate() {
        let who = if i == 0 { (*first).to_string() } else { format!("Channel {i} (first called {first})") };
        let at = format!("#{i}");
        out.push(Key { id: format!("mute{i}"), about: format!("{who}: mute or unmute as its Button setting says"), group: CHANNELS, words: vec!["toggle".into(), at.clone(), "chosen".into()] });
        out.push(Key { id: format!("mute{i}all"), about: format!("{who}: mute or unmute everywhere"), group: CHANNELS, words: vec!["toggle".into(), at, "all".into()] });
    }
    out
}

/// Every shortcut, in the order Settings lists them.
pub fn keys() -> &'static [Key] {
    static KEYS: std::sync::LazyLock<Vec<Key>> = std::sync::LazyLock::new(|| {
        vec![
            key("mic", "Mute or unmute your Beacn mic", LISTENING, &["mic", "toggle"]),
            key("bleep", "Bleep your mic for a second", LISTENING, &["bleep"]),
            key("louder", "Turn your listening volume up", LISTENING, &["volume", "#0", "+5"]),
            key("quieter", "Turn your listening volume down", LISTENING, &["volume", "#0", "-5"]),
            key("swap", "Listen on your other listening device", LISTENING, &["swap"]),
            key("stream", "Mute or unmute everything on the stream", CHANNELS, &["toggle", "#0", "stream"]),
        ]
        .into_iter()
        .chain(channel_keys())
        .chain([
            key("profile1", "Load your first profile", PROFILES, &["profile", "number", "1"]),
            key("profile2", "Load your second profile", PROFILES, &["profile", "number", "2"]),
            key("profile3", "Load your third profile", PROFILES, &["profile", "number", "3"]),
            key("profile4", "Load your fourth profile", PROFILES, &["profile", "number", "4"]),
            key("nextprofile", "Load the next profile in your list", PROFILES, &["next", "profile"]),
            key("sound1", "Press sound button 1", SOUNDS, &["sound", "1"]),
            key("sound2", "Press sound button 2", SOUNDS, &["sound", "2"]),
            key("sound3", "Press sound button 3", SOUNDS, &["sound", "3"]),
            key("sound4", "Press sound button 4", SOUNDS, &["sound", "4"]),
            key("replay", "Save the instant replay", SOUNDS, &["replay"]),
            key("view", "Switch the knobs between Your mix and the Stream mix", MIX_CREATE, &["view", "toggle"]),
            key("linksend", "Mute or unmute what this PC sends to your other PCs", LINK, &["link", "toggle", "send"]),
            key("linkreceive", "Mute or unmute what this PC plays from your other PCs", LINK, &["link", "toggle", "receive"]),
        ])
        .collect()
    });
    &KEYS
}

/// What a shortcut does, checked like any other request.
fn act_for(id: &str) -> Option<Value> {
    let k = keys().iter().find(|k| k.id == id)?;
    crate::remote::parse(&k.words).ok()
}

/// The desktop's answer joined with our list, in our order.
fn listed(answer: &str) -> String {
    let got: Value = serde_json::from_str(answer).unwrap_or_default();
    let keys_of = |id: &str| {
        got.as_array()
            .and_then(|a| a.iter().find(|k| k["id"] == id))
            .and_then(|k| k["keys"].as_str())
            .map(|k| k.chars().filter(|c| !c.is_control()).collect::<String>())
            .unwrap_or_default()
    };
    json!(keys().iter().map(|k| json!({ "id": k.id, "about": crate::lang::t(&k.about), "group": crate::lang::t(k.group), "keys": keys_of(&k.id) })).collect::<Vec<_>>()).to_string()
}

unsafe extern "C" {
    fn lantern_keys_start(ids: *const *const c_char, about: *const *const c_char, count: c_int, state: extern "C" fn(*const c_char, *const c_char), pressed: extern "C" fn(*const c_char));
    fn lantern_keys_stop();
    fn lantern_keys_configure() -> bool;
}

static WINDOW: Mutex<Option<CxxQtThread<qobject::ShortcutKeys>>> = Mutex::new(None);

fn tell_window(f: impl FnOnce(Pin<&mut qobject::ShortcutKeys>) + Send + 'static) {
    if let Some(w) = WINDOW.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        let _ = w.queue(move |me| {
            // Turned off since: whatever was still on its way is dropped.
            let on = WINDOW.lock().unwrap_or_else(|p| p.into_inner()).is_some();
            if on {
                f(me);
            }
        });
    }
}

fn text(p: *const c_char) -> String {
    // SAFETY: cpp/shortcuts.cpp passes a live, NUL-ended text for the call.
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

extern "C" fn on_state(state: *const c_char, keys: *const c_char) {
    let (state, keys) = (text(state), listed(&text(keys)));
    tell_window(move |mut me| {
        me.as_mut().set_keys_json(QString::from(&keys));
        me.as_mut().set_state(QString::from(&state));
    });
}

extern "C" fn on_pressed(id: *const c_char) {
    if let Some(act) = act_for(&text(id)) {
        tell_window(move |me| me.pressed(&QString::from(&act.to_string())));
    }
}

pub struct ShortcutKeysRust {
    state: QString,
    keys_json: QString,
}

impl Default for ShortcutKeysRust {
    fn default() -> Self {
        Self { state: QString::from("off"), keys_json: QString::from(&listed("[]")) }
    }
}

impl qobject::ShortcutKeys {
    pub fn turn_on(self: Pin<&mut Self>) {
        *WINDOW.lock().unwrap_or_else(|p| p.into_inner()) = Some(self.qt_thread());
        let c = |s: &str| CString::new(s).unwrap_or_default();
        let ids: Vec<CString> = keys().iter().map(|k| c(&k.id)).collect();
        let about: Vec<CString> = keys().iter().map(|k| c(&k.about)).collect();
        let ptrs = |v: &[CString]| v.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
        let (ids_p, about_p) = (ptrs(&ids), ptrs(&about));
        // SAFETY: main thread; both arrays hold `count` texts that outlive
        // the call (the C++ side copies them); the callbacks are plain
        // functions that are always there.
        unsafe { lantern_keys_start(ids_p.as_ptr(), about_p.as_ptr(), keys().len() as c_int, on_state, on_pressed) };
    }

    pub fn turn_off(mut self: Pin<&mut Self>) {
        // SAFETY: main thread; does nothing when never started.
        unsafe { lantern_keys_stop() };
        *WINDOW.lock().unwrap_or_else(|p| p.into_inner()) = None;
        self.as_mut().set_keys_json(QString::from(&listed("[]")));
        self.as_mut().set_state(QString::from("off"));
    }

    pub fn change_keys(&self) -> bool {
        // SAFETY: main thread; false when never started.
        unsafe { lantern_keys_configure() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_does_something_we_know() {
        for k in keys() {
            assert!(act_for(&k.id).is_some(), "{}", k.id);
            assert!(!k.about.is_empty() && !k.group.is_empty());
            // Plain names the desktop can show in one line.
            assert!(k.about.chars().count() <= 80 && !k.about.chars().any(char::is_control), "{}", k.about);
            assert!(k.id.bytes().all(|b| b.is_ascii_alphanumeric()), "{}", k.id);
            assert_eq!(keys().iter().filter(|o| o.id == k.id).count(), 1, "{} twice", k.id);
            assert_eq!(keys().iter().filter(|o| o.about == k.about).count(), 1, "{} twice", k.about);
        }
        // Each heading comes once, its shortcuts together.
        let mut seen: Vec<&str> = Vec::new();
        for k in keys() {
            if seen.last() != Some(&k.group) {
                assert!(!seen.contains(&k.group), "{} comes twice", k.group);
                seen.push(k.group);
            }
        }
        assert_eq!(act_for("mic").unwrap(), json!({ "do": "mic", "how": "toggle" }));
        assert!(act_for("quit").is_none());
        // Each channel by its place, whatever it's called now.
        assert_eq!(act_for("mute3").unwrap(), json!({ "do": "mute", "how": "toggle", "channel": "#3", "mix": "chosen" }));
        assert_eq!(act_for("mute0all").unwrap(), json!({ "do": "mute", "how": "toggle", "channel": "#0", "mix": "all" }));
        assert_eq!(act_for("mute8all").unwrap()["channel"], "#8");
        assert!(act_for("mute9").is_none());
        assert_eq!(act_for("profile2").unwrap(), json!({ "do": "profileat", "place": 2 }));
        assert_eq!(act_for("nextprofile").unwrap(), json!({ "do": "nextprofile" }));
        assert_eq!(act_for("view").unwrap(), json!({ "do": "view", "how": "toggle" }));
        assert_eq!(act_for("linksend").unwrap(), json!({ "do": "link", "how": "toggle", "way": "send" }));
        assert_eq!(act_for("linkreceive").unwrap()["way"], "receive");
        assert_eq!(keys().iter().find(|k| k.id == "mute3").unwrap().about, "Channel 3 (first called Music): mute or unmute as its Button setting says");
    }

    #[test]
    fn the_desktops_keys_are_joined_to_ours() {
        let l: Value = serde_json::from_str(&listed("[{\"id\":\"swap\",\"keys\":\"Meta+S\"},{\"id\":\"other\",\"keys\":\"X\"}]")).unwrap();
        let l = l.as_array().unwrap();
        assert_eq!(l.len(), keys().len());
        let swap = l.iter().find(|k| k["id"] == "swap").unwrap();
        assert_eq!(swap["keys"], "Meta+S");
        assert_eq!(swap["group"], "Mic and listening");
        assert_eq!(l[0]["keys"], "");
        assert_eq!(serde_json::from_str::<Value>(&listed("junk")).unwrap().as_array().unwrap().len(), keys().len());
    }
}

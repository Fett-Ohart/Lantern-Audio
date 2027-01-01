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
        /// (Or "own": this desktop has nothing for it, so the person picks
        /// the keys here and cpp/own_keys.cpp listens for them.)
        /// The shortcuts and the keys the person picked, as JSON:
        /// [{id, about, group, keys, busy}], in the order Settings lists
        /// them. `busy`: another program has that key.
        #[qproperty(QString, keys_json)]
        /// The keys picked here, to keep in the settings: [{id, code, held,
        /// name}].
        #[qproperty(QString, own_json)]
        type ShortcutKeys = super::ShortcutKeysRust;

        #[qinvokable]
        fn turn_on(self: Pin<&mut ShortcutKeys>);

        #[qinvokable]
        fn turn_off(self: Pin<&mut ShortcutKeys>);

        /// Open the desktop's own page to change the keys. False when this
        /// desktop has none; its System Settings can still do it.
        #[qinvokable]
        fn change_keys(self: &ShortcutKeys) -> bool;

        /// Use this key for a shortcut ("own" only): Qt's key, the
        /// keyboard's own number for it and what's held with it. Gives ""
        /// when it works, else why not.
        #[qinvokable]
        fn pick_key(self: Pin<&mut ShortcutKeys>, id: &QString, key: i32, code: i32, held: i32) -> QString;

        /// Suggest Ctrl+Alt+1, 2 and 3 for a Mix's pages to a desktop that
        /// asks by itself. Before the keys are switched on.
        #[qinvokable]
        fn suggest_pages(self: &ShortcutKeys);

        #[qinvokable]
        fn forget_key(self: Pin<&mut ShortcutKeys>, id: &QString);

        /// Let go of every key while the person picks one, so they can press
        /// one that's in use, and take them back after.
        #[qinvokable]
        fn listen(self: Pin<&mut ShortcutKeys>, on: bool);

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
const PAGES: &str = "Mix and Mix Create";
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
            key("mic", "Mute or unmute your mic", LISTENING, &["mic", "toggle"]),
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
            key("page1", "Knobs: the first four channels", PAGES, &["page", "1"]),
            key("page2", "Knobs: the second four channels", PAGES, &["page", "2"]),
            key("page3", "Knobs: the third four channels", PAGES, &["page", "3"]),
            key("nextpage", "Knobs: the next four channels", PAGES, &["page", "next"]),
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
    let busy = |id: &str| got.as_array().is_some_and(|a| a.iter().any(|k| k["id"] == id && k["busy"] == true));
    json!(keys().iter().map(|k| json!({ "id": k.id, "about": crate::lang::t(&k.about), "group": crate::lang::t(k.group), "keys": keys_of(&k.id), "busy": busy(&k.id) })).collect::<Vec<_>>()).to_string()
}

/// A key picked in Lantern Audio's own window.
#[derive(Clone, Debug, PartialEq)]
struct Own {
    id: String,
    code: i32,
    held: u32,
    name: String,
}

fn read_own(text: &str) -> Vec<Own> {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let mut out: Vec<Own> = Vec::new();
    for k in v.as_array().into_iter().flatten() {
        let (Some(id), Some(code), Some(held), Some(name)) = (k["id"].as_str(), k["code"].as_i64(), k["held"].as_u64(), k["name"].as_str()) else { continue };
        let known = keys().iter().any(|o| o.id == id) && !out.iter().any(|o| o.id == id);
        if known && (8..=255).contains(&code) && name.chars().count() <= 60 {
            out.push(Own { id: id.into(), code: code as i32, held: held as u32 & HELD, name: name.into() });
        }
    }
    out
}

fn write_own(own: &[Own]) -> String {
    json!(own.iter().map(|k| json!({ "id": k.id, "code": k.code, "held": k.held, "name": k.name })).collect::<Vec<_>>()).to_string()
}

/// The same digits on the number pad, for the keys that turn a Mix's pages:
/// "Ctrl+Alt+2" is the 2 people reach for, and to the keyboard those are two
/// keys. A pad key picked for something itself keeps doing that.
fn on_pad(own: &[Own]) -> Vec<(String, i32, u32)> {
    // The keyboard's own numbers, for 1 to 9 and 0: 10 to 19 in the top row.
    const PAD: [i32; 10] = [87, 88, 89, 83, 84, 85, 79, 80, 81, 90];
    own.iter()
        .filter(|k| k.id.contains("page"))
        .filter_map(|k| Some((k.id.clone(), *PAD.get(usize::try_from(k.code - 10).ok()?)?, k.held)))
        .filter(|(_, code, held)| !own.iter().any(|o| (o.code, o.held) == (*code, *held)))
        .collect()
}

// Qt's numbers for keys (Qt::Key) and for what's held (Qt::KeyboardModifier).
const SHIFT: u32 = 0x0200_0000;
const CTRL: u32 = 0x0400_0000;
const ALT: u32 = 0x0800_0000;
const SUPER: u32 = 0x1000_0000;
const HELD: u32 = SHIFT | CTRL | ALT | SUPER;

/// Whether a key can be taken away from every other program without getting
/// in the way: the F keys and the odd ones nobody types with can be alone.
/// Anything else needs two keys held with it, or the Super key, so typing,
/// Ctrl+C and the like keep working everywhere.
fn takeable(key: i32, held: u32) -> bool {
    let alone = matches!(key,
        0x0100_0030..=0x0100_0052      // F1 to F35
        | 0x0100_0006                  // Insert
        | 0x0100_0008 | 0x0100_0009    // Pause, Print
        | 0x0100_0026                  // Scroll Lock
        | 0x0100_0070..=0x0100_00d3    // volume, media and launch keys
    );
    let holds = [SHIFT, CTRL, ALT].iter().filter(|m| held & **m != 0).count();
    alone || held & SUPER != 0 || holds >= 2
}

unsafe extern "C" {
    fn lantern_keys_start(ids: *const *const c_char, about: *const *const c_char, count: c_int, state: extern "C" fn(*const c_char, *const c_char), pressed: extern "C" fn(*const c_char));
    fn lantern_keys_stop();
    fn lantern_keys_suggest_pages();
    fn lantern_keys_configure() -> bool;
    fn lantern_own_keys_possible() -> bool;
    fn lantern_own_keys_clear();
    fn lantern_own_keys_add(id: *const c_char, code: c_int, held: u32, pressed: extern "C" fn(*const c_char)) -> bool;
    fn lantern_own_keys_name(key: c_int, held: u32, out: *mut c_char, room: c_int) -> c_int;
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
        // SAFETY: on the main thread here, like every call to it.
        if state == "missing" && unsafe { lantern_own_keys_possible() } {
            me.as_mut().set_state(QString::from("own"));
            me.take_own();
            return;
        }
        // The desktop does it after all (its portal started late).
        // SAFETY: as above.
        unsafe { lantern_own_keys_clear() };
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
    own_json: QString,
}

impl Default for ShortcutKeysRust {
    fn default() -> Self {
        Self { state: QString::from("off"), keys_json: QString::from(&listed("[]")), own_json: QString::from("[]") }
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
        // SAFETY: as above.
        unsafe { lantern_own_keys_clear() };
        *WINDOW.lock().unwrap_or_else(|p| p.into_inner()) = None;
        self.as_mut().set_keys_json(QString::from(&listed("[]")));
        self.as_mut().set_state(QString::from("off"));
    }

    /// Listen for the keys picked here, and list them.
    fn take_own(mut self: Pin<&mut Self>) {
        // SAFETY: main thread, as is everything on this object.
        unsafe { lantern_own_keys_clear() };
        let mut list = Vec::new();
        let own = read_own(&self.own_json().to_string());
        for k in &own {
            let id = CString::new(k.id.as_str()).unwrap_or_default();
            // SAFETY: main thread; the id is copied, and on_pressed is
            // always there.
            let got = unsafe { lantern_own_keys_add(id.as_ptr(), k.code, k.held, on_pressed) };
            list.push(json!({ "id": k.id, "keys": k.name, "busy": !got }));
        }
        // An extra: one that another program has is simply left out.
        for (id, code, held) in on_pad(&own) {
            let id = CString::new(id).unwrap_or_default();
            // SAFETY: as above.
            unsafe { lantern_own_keys_add(id.as_ptr(), code, held, on_pressed) };
        }
        self.as_mut().set_keys_json(QString::from(&listed(&json!(list).to_string())));
    }

    pub fn pick_key(mut self: Pin<&mut Self>, id: &QString, key: i32, code: i32, held: i32) -> QString {
        let code = key_code(code);
        let (id, held) = (id.to_string(), held as u32 & HELD);
        if self.state().to_string() != "own" || !keys().iter().any(|k| k.id == id) || !(8..=255).contains(&code) {
            return QString::from(crate::lang::t("That key can't be used."));
        }
        if !takeable(key, held) {
            return QString::from(crate::lang::t("That one is needed for typing. Use an F key, or hold two of Ctrl, Alt and Shift with another key."));
        }
        let mut buf = [0u8; 128];
        // SAFETY: writes at most the given number of bytes.
        let n = unsafe { lantern_own_keys_name(key, held, buf.as_mut_ptr().cast(), buf.len() as c_int) };
        let name = String::from_utf8_lossy(&buf[..n.clamp(0, 128) as usize]).into_owned();
        // One key does one thing: the newest wins.
        let mut own = read_own(&self.own_json().to_string());
        own.retain(|k| k.id != id && (k.code, k.held) != (code, held));
        own.push(Own { id: id.clone(), code, held, name });
        let before = self.own_json().clone();
        self.as_mut().set_own_json(QString::from(&write_own(&own)));
        self.as_mut().take_own();
        let list: Value = serde_json::from_str(&self.keys_json().to_string()).unwrap_or_default();
        if list.as_array().is_some_and(|a| a.iter().any(|k| k["id"] == id && k["busy"] == true)) {
            self.as_mut().set_own_json(before);
            self.as_mut().take_own();
            return QString::from(crate::lang::t("Your desktop or another program uses that key already. Try another one."));
        }
        QString::from("")
    }

    pub fn suggest_pages(&self) {
        // SAFETY: main thread; it only sets a flag.
        unsafe { lantern_keys_suggest_pages() };
    }

    pub fn forget_key(mut self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        let mut own = read_own(&self.own_json().to_string());
        own.retain(|k| k.id != id);
        self.as_mut().set_own_json(QString::from(&write_own(&own)));
        if self.state().to_string() == "own" {
            self.take_own();
        }
    }

    pub fn listen(self: Pin<&mut Self>, on: bool) {
        if self.state().to_string() != "own" {
            return;
        }
        if on {
            self.take_own();
        } else {
            // SAFETY: main thread.
            unsafe { lantern_own_keys_clear() };
        }
    }

    pub fn change_keys(&self) -> bool {
        // SAFETY: main thread; false when never started.
        unsafe { lantern_keys_configure() }
    }
}

/// A key's number, as X11 has it. PawOS counts from 8 lower, and marks the
/// second set (arrows, Home...) with 256: those go from 136 up here, and
/// cpp/own_keys.cpp turns them back.
fn key_code(code: i32) -> i32 {
    if !cfg!(windows) {
        code
    } else if code & 0x100 != 0 {
        (code & 0x7f) + 136
    } else {
        code + 8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_keys_work_on_the_number_pad_too() {
        let own = |id: &str, code, held| Own { id: id.into(), code, held, name: "x".into() };
        let both = CTRL | ALT;
        let all = [own("page1", 10, both), own("page2", 11, both), own("nextpage", 19, both), own("mic", 12, both), own("page3", 67, 0)];
        assert_eq!(on_pad(&all), [("page1".to_string(), 87, both), ("page2".to_string(), 88, both), ("nextpage".to_string(), 90, both)], "digits only, pages only");
        // One that's picked for something else stays that.
        assert_eq!(on_pad(&[own("page1", 10, both), own("mic", 87, both)]), []);
        assert_eq!(on_pad(&[own("page1", 10, both), own("mic", 87, CTRL | SHIFT)]).len(), 1);
        assert_eq!(on_pad(&[own("page1", 8, 0), own("page2", 20, 0)]), []);
    }

    #[test]
    fn keys_people_type_with_are_left_alone() {
        let f = |n: i32| 0x0100_0030 + n - 1;
        assert!(takeable(f(9), 0) && takeable(f(1), CTRL) && takeable(0x0100_0008, 0));
        // S, Ctrl+S, Shift+S, Enter, an arrow and Alt+Tab aren't.
        for (k, m) in [(0x53, 0), (0x53, CTRL), (0x53, SHIFT), (0x0100_0004, 0), (0x0100_0012, SHIFT), (0x0100_0001, ALT)] {
            assert!(!takeable(k, m), "{k:x} {m:x}");
        }
        assert!(takeable(0x53, CTRL | SHIFT) && takeable(0x53, SUPER) && takeable(0x53, CTRL | ALT));
    }

    #[test]
    fn picked_keys_come_back_and_nonsense_doesnt() {
        let own = vec![Own { id: "replay".into(), code: 75, held: 0, name: "F9".into() }, Own { id: "mic".into(), code: 39, held: CTRL | ALT, name: "Ctrl+Alt+S".into() }];
        assert_eq!(read_own(&write_own(&own)), own);
        assert!(read_own("x").is_empty());
        assert!(read_own(r#"[{"id":"nope","code":75,"held":0,"name":"F9"},{"id":"mic","code":4,"held":0,"name":"F9"},{"id":"mic","code":75,"held":-1,"name":"F9"}]"#).is_empty());
        let v: Value = serde_json::from_str(&listed(r#"[{"id":"replay","keys":"F9","busy":true}]"#)).unwrap();
        let r = v.as_array().unwrap().iter().find(|k| k["id"] == "replay").unwrap();
        assert!(r["keys"] == "F9" && r["busy"] == true);
    }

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
        assert_eq!(act_for("page3").unwrap(), json!({ "do": "page", "page": 3 }));
        assert_eq!(act_for("nextpage").unwrap()["page"], 0);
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

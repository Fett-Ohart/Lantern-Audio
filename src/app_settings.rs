// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Saved app settings: the art style, demo mode and what the window's
//! minimize and close buttons do (go to the tray, by default), and whether
//! the window uses our own title bar (on, by default).
//!
//! Kept as a small JSON file in the user's config folder
//! (`$XDG_CONFIG_HOME/lantern-audio/settings.json`, usually
//! `~/.config/lantern-audio/settings.json`). A missing or broken file just
//! means the defaults: the Simple view in the Lantern style, demo mode off, minimize and close go to
//! the tray, open the window on start, our own title bar.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, theme)]
        #[qproperty(bool, demo)]
        #[qproperty(QString, close_action)]
        #[qproperty(QString, minimize_action)]
        #[qproperty(bool, start_in_tray)]
        #[qproperty(bool, own_title_bar)]
        #[qproperty(bool, link_lock_sound)]
        #[qproperty(bool, link_video_card)]
        #[qproperty(QString, link_files_folder)]
        /// Lantern Link's mutes (src/link_hub.rs): what this PC sends, and
        /// what it plays from other PCs.
        #[qproperty(bool, link_send_muted)]
        #[qproperty(bool, link_home_on)]
        #[qproperty(bool, link_receive_muted)]
        #[qproperty(QString, link_pc_name)]
        #[qproperty(bool, start_at_login)]
        #[qproperty(bool, started_at_login)]
        /// Other programs on this PC may ask for things (src/remote.rs).
        #[qproperty(bool, remote_control)]
        /// Shortcut keys that work in any window (src/shortcut_keys.rs).
        #[qproperty(bool, shortcut_keys)]
        /// The keys picked here, where the desktop can't look after them.
        #[qproperty(QString, own_keys)]
        /// The language picked (a code, or "" for the computer's own), and
        /// the ones there are: [{code, name}].
        #[qproperty(QString, language)]
        #[qproperty(QString, languages_json)]
        /// The welcome tour was seen (or skipped).
        #[qproperty(bool, welcome_done)]
        /// "Let Lantern look after your sound?" was answered.
        #[qproperty(bool, sound_asked)]
        /// Turn the light ring of every Mic and Studio off when Lantern
        /// Audio closes (src/lights_out.rs). Off by default.
        #[qproperty(bool, lights_out)]
        /// The Advanced view is picked (every page), not the Simple one.
        #[qproperty(bool, advanced)]
        /// Simple shows the lanterns as a list.
        #[qproperty(bool, easy_list)]
        #[qproperty(bool, who_boxes)]
        /// How large the words in Simple are: one of TEXT_SIZES.
        #[qproperty(QString, text_size)]
        type AppSettings = super::AppSettingsRust;

        /// Write the current settings to disk.
        #[qinvokable]
        fn save(self: &AppSettings);

        /// Turn "start Lantern Audio when I log in" on or off. Returns an
        /// empty text when it worked, or what went wrong in plain words.
        #[qinvokable]
        fn set_login_start(self: Pin<&mut AppSettings>, on: bool) -> QString;
    }
}

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use std::pin::Pin;
use std::path::{Path, PathBuf};

/// The styles the app knows. New people start with the first. A settings file
/// from before Lantern was a style, or with an unknown one, gets Midnight,
/// which was the usual one then.
pub const THEMES: [&str; 5] = ["lantern", "midnight", "ember", "daylight", "console"];
/// What the close button (X) can do: hide to the tray, or quit the app.
pub const CLOSE_ACTIONS: [&str; 2] = ["tray", "quit"];
/// What minimize can do: hide to the tray, or the usual taskbar button.
pub const MINIMIZE_ACTIONS: [&str; 2] = ["tray", "taskbar"];

/// How large the words in the Simple view can be.
pub const TEXT_SIZES: [&str; 3] = ["normal", "large", "largest"];

#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub theme: String,
    pub demo: bool,
    pub close_action: String,
    pub minimize_action: String,
    pub start_in_tray: bool,
    /// Draw our own title bar instead of the desktop's. On Wayland this is
    /// the only way our minimize button can hide the window to the tray.
    pub own_title_bar: bool,
    /// Lantern Link's home-network switch: lock the sound too. On unless
    /// the person turned it off.
    pub link_lock_sound: bool,
    /// Lantern Link may pack video on a graphics card. On unless the person
    /// turned it off, or a try on the card took Lantern down.
    pub link_video_card: bool,
    /// The folder picked for files from other PCs, "" for Downloads.
    pub link_files_folder: String,
    /// The name Lantern Link shows other PCs at home. Empty means the
    /// neutral default ("Lantern PC"): the PC's own name is never sent.
    pub link_pc_name: String,
    /// The welcome tour was seen (or skipped).
    pub welcome_done: bool,
    /// Whether Lantern may look after the computer's sound was asked.
    pub sound_asked: bool,
    /// The language picked, or "" for the computer's own.
    pub language: String,
    /// Other programs on this PC may ask for things (off by default).
    pub remote_control: bool,
    /// Shortcut keys that work in any window (off by default).
    pub shortcut_keys: bool,
    pub own_keys: String,
    /// Lantern Link's mutes (off by default).
    pub link_send_muted: bool,
    pub link_home_on: bool,
    pub link_receive_muted: bool,
    /// Light rings off when Lantern Audio closes (off by default).
    pub lights_out: bool,
    /// The Advanced view, not the Simple one (Simple by default).
    pub advanced: bool,
    /// Simple shows the lanterns as a list.
    pub easy_list: bool,
    pub who_boxes: bool,
    /// How large the words in Simple are (one of `TEXT_SIZES`).
    pub text_size: String,
}

/// The name other PCs see when this one has none of its own.
pub const DEFAULT_PC_NAME: &str = "Lantern PC";
/// Longest name kept for this PC.
pub const PC_NAME_MAX: usize = 40;

/// A name as it's kept and shown: no control characters, no invisible
/// characters that change how text around them reads (zero-width spaces,
/// right-to-left overrides and the like, which could make one PC's name
/// look like another's), no spaces at either end, at most `PC_NAME_MAX`
/// characters. Joiners inside emoji and words, and emoji flag tags, stay.
pub fn clean_pc_name(n: &str) -> String {
    let n: String = n.chars().filter(|c| !c.is_control()).collect();
    let n = drop_invisible(&n);
    let n: String = n.trim().chars().take(PC_NAME_MAX).collect();
    // The cut can leave a joiner or a selector with nothing after it.
    drop_invisible(&n).trim().to_string()
}

/// Characters that are always left out of a name: zero-width and
/// text-direction characters, and characters that show as nothing or as a
/// blank (soft hyphen, Hangul fillers, the empty Braille pattern,
/// invisible operators, interlinear annotation marks, musical formatting,
/// shorthand format controls, tag characters and the like), so a name
/// can't look blank or like another. Also used for profile and channel
/// names.
///
/// A few of these belong in some places: the joiners (U+200C, U+200D)
/// inside emoji and words of scripts that join letters, a flag's tag
/// characters, a Mongolian selector after a Mongolian letter. One
/// character at a time can't tell, so they're left out here (a hidden
/// joiner in "Str\u{200D}eam" would make a look-alike);
/// [`drop_invisible`], which sees the characters around them, keeps them
/// where they belong. Variation selectors are kept here, since emoji need
/// them.
pub(crate) fn invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
            // Line and paragraph separators would break a name over lines.
            | '\u{2028}'
            | '\u{2029}'
            | '\u{061C}'
            | '\u{00AD}'
            | '\u{034F}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{17B4}'
            | '\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

fn joiner(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}')
}

fn variation_selector(c: char) -> bool {
    matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}' | '\u{180B}'..='\u{180D}' | '\u{180F}')
}

fn tag(c: char) -> bool {
    matches!(c, '\u{E0000}'..='\u{E007F}')
}

/// Letters and digits of scripts where a joiner changes nothing that shows
/// (Latin, Greek, Cyrillic, CJK, Hangul), so one there only hides a
/// look-alike.
fn joins_nothing(c: char) -> bool {
    matches!(
        c,
        '\u{0000}'..='\u{024F}'
            | '\u{0370}'..='\u{052F}'
            | '\u{1E00}'..='\u{1FFF}'
            | '\u{2E80}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF00}'..='\u{FFEF}'
            | '\u{20000}'..='\u{3FFFF}'
    )
}

fn mongolian_letter(c: char) -> bool {
    matches!(c, '\u{1800}'..='\u{18AF}') && c.is_alphabetic()
}

/// Something that shows on its own (not a blank, joiner, selector or tag).
fn visible(c: char) -> bool {
    !c.is_whitespace() && !c.is_control() && !joiner(c) && !variation_selector(c) && !tag(c) && !invisible_format(c)
}

/// A name with every invisible character left out (see
/// [`invisible_format`]), looking at the characters around the few that
/// only belong in some places:
/// - a joiner (U+200C, U+200D) stays only between two visible characters
///   (inside an emoji such as 👩‍💻 or a word in Persian or Sinhala), and
///   not next to a Latin, Greek, Cyrillic, CJK or Hangul character, where
///   it shows nothing;
/// - a variation selector stays only right after a visible character, and
///   a Mongolian one only after a Mongolian letter;
/// - tag characters stay only as an emoji flag's tags, right after 🏴.
///
/// A name left with nothing visible comes back empty.
pub(crate) fn drop_invisible(s: &str) -> String {
    // Taking one character out can leave a joiner or selector next to it
    // with nothing to join, so look again until nothing changes: a cleaned
    // name then always cleans to itself.
    let mut out = drop_invisible_once(s);
    for _ in 0..8 {
        let again = drop_invisible_once(&out);
        if again == out {
            break;
        }
        out = again;
    }
    out
}

fn drop_invisible_once(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    // True while the kept characters end in 🏴 and its tags so far.
    let mut in_flag = false;
    for (i, &c) in chars.iter().enumerate() {
        let prev = out.last().copied();
        let keep = if joiner(c) {
            // The character before (past any selector) and after are visible.
            let before = out.iter().rev().find(|p| !variation_selector(**p)).copied();
            let after = chars.get(i + 1).copied();
            [before, after].iter().all(|n| n.is_some_and(|n| visible(n) && !joins_nothing(n)))
        } else if matches!(c, '\u{180B}'..='\u{180D}' | '\u{180F}') {
            prev.is_some_and(mongolian_letter)
        } else if variation_selector(c) {
            prev.is_some_and(visible)
        } else if tag(c) {
            in_flag && matches!(c, '\u{E0030}'..='\u{E0039}' | '\u{E0061}'..='\u{E007A}' | '\u{E007F}')
        } else {
            !invisible_format(c)
        };
        if keep {
            out.push(c);
            in_flag = c == '\u{1F3F4}' || (in_flag && tag(c) && c != '\u{E007F}');
        } else if !tag(c) {
            in_flag = false;
        }
    }
    // A flag's tags count only as a whole: at least one tag and the closing
    // U+E007F. An unfinished run would hide text behind a plain 🏴.
    let mut done: Vec<char> = Vec::with_capacity(out.len());
    let mut run_start: Option<usize> = None;
    for c in out.into_iter().chain(std::iter::once('\0')) {
        if tag(c) {
            run_start.get_or_insert(done.len());
            done.push(c);
            if c == '\u{E007F}' {
                if done.len() - run_start.unwrap_or(0) < 2 {
                    done.truncate(run_start.unwrap_or(done.len()));
                }
                run_start = None;
            }
            continue;
        }
        if let Some(start) = run_start.take() {
            done.truncate(start);
        }
        if c != '\0' {
            done.push(c);
        }
    }
    if !done.iter().any(|c| visible(*c)) {
        return String::new();
    }
    done.into_iter().collect()
}

/// The name Lantern Link shows other PCs: the person's own pick, or the
/// neutral default.
pub fn link_pc_name() -> String {
    let picked = settings_path().map(|p| load(&p).link_pc_name).unwrap_or_default();
    if picked.is_empty() { DEFAULT_PC_NAME.into() } else { picked }
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            theme: THEMES[0].into(),
            demo: false,
            close_action: "tray".into(),
            minimize_action: "tray".into(),
            start_in_tray: false,
            own_title_bar: true,
            link_lock_sound: true,
            link_video_card: false,
            link_files_folder: String::new(),
            link_pc_name: String::new(),
            welcome_done: false,
            sound_asked: false,
            language: String::new(),
            remote_control: false,
            shortcut_keys: false,
            own_keys: "[]".into(),
            link_send_muted: false,
            link_home_on: false,
            link_receive_muted: false,
            lights_out: false,
            advanced: false,
            easy_list: false,
            who_boxes: false,
            text_size: TEXT_SIZES[0].into(),
        }
    }
}

/// The language picked in Settings, or "" for the computer's own.
pub fn language() -> String {
    settings_path().map(|p| load(&p).language).unwrap_or_default()
}

pub fn settings_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()).map(|h| h.join(".config")))?;
    Some(base.join("lantern-audio").join("settings.json"))
}

/// Read saved settings. Missing, unreadable or broken files give the defaults,
/// and so do odd values. Whoever has a settings file without a style we know
/// had Midnight, and keeps it.
pub fn load(path: &Path) -> Saved {
    let saved: serde_json::Value = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(serde_json::Value::Null);
    let theme = saved.get("theme").and_then(|v| v.as_str()).filter(|t| THEMES.contains(t)).unwrap_or(if saved.is_object() { "midnight" } else { THEMES[0] });
    let demo = saved.get("demo").and_then(|v| v.as_bool()).unwrap_or(false);
    let pick = |key: &str, allowed: &[&str]| -> String {
        saved.get(key).and_then(|v| v.as_str()).filter(|v| allowed.contains(v)).unwrap_or(allowed[0]).to_string()
    };
    let on = |key: &str| saved.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
    let start_in_tray = saved.get("start_in_tray").and_then(|v| v.as_bool()).unwrap_or(false);
    let own_title_bar = saved.get("own_title_bar").and_then(|v| v.as_bool()).unwrap_or(true);
    let link_lock_sound = saved.get("link_lock_sound").and_then(|v| v.as_bool()).unwrap_or(true);
    let link_video_card = saved.get("link_use_video_card").and_then(|v| v.as_bool()).unwrap_or(false);
    let link_pc_name = clean_pc_name(saved.get("link_pc_name").and_then(|v| v.as_str()).unwrap_or(""));
    Saved {
        theme: theme.into(),
        demo,
        close_action: pick("close_action", &CLOSE_ACTIONS),
        minimize_action: pick("minimize_action", &MINIMIZE_ACTIONS),
        start_in_tray,
        own_title_bar,
        link_lock_sound,
        link_video_card,
        link_files_folder: saved.get("link_files_folder").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        link_pc_name,
        // Whoever saw the tour before there was a Simple view gets the new one.
        welcome_done: on("welcome_done") && saved.get("advanced").is_some(),
        sound_asked: on("sound_asked"),
        language: saved.get("language").and_then(|v| v.as_str()).filter(|l| l.len() <= 8 && l.chars().all(|c| c.is_ascii_alphabetic() || c == '_')).unwrap_or("").to_string(),
        remote_control: on("remote_control"),
        shortcut_keys: on("shortcut_keys"),
        own_keys: saved.get("own_keys").filter(|v| v.is_array()).map_or("[]".into(), |v| v.to_string()),
        link_send_muted: on("link_send_muted"),
        link_home_on: on("link_home_on"),
        link_receive_muted: on("link_receive_muted"),
        lights_out: on("lights_out"),
        advanced: on("advanced"),
        easy_list: on("easy_list"),
        who_boxes: on("who_boxes"),
        text_size: pick("text_size", &TEXT_SIZES),
    }
}

/// Write settings. Goes through a temporary file, so a crash or power cut
/// never leaves a half-written file.
pub fn store(path: &Path, s: &Saved) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::json!({
        "theme": s.theme,
        "demo": s.demo,
        "close_action": s.close_action,
        "minimize_action": s.minimize_action,
        "start_in_tray": s.start_in_tray,
        "own_title_bar": s.own_title_bar,
        "link_lock_sound": s.link_lock_sound,
        "link_use_video_card": s.link_video_card,
        "link_files_folder": s.link_files_folder,
        "link_pc_name": s.link_pc_name,
        "welcome_done": s.welcome_done,
        "sound_asked": s.sound_asked,
        "language": s.language,
        "remote_control": s.remote_control,
        "shortcut_keys": s.shortcut_keys,
        "own_keys": serde_json::from_str::<serde_json::Value>(&s.own_keys).unwrap_or_default(),
        "link_send_muted": s.link_send_muted,
        "link_home_on": s.link_home_on,
        "link_receive_muted": s.link_receive_muted,
        "lights_out": s.lights_out,
        "advanced": s.advanced,
        "easy_list": s.easy_list,
        "who_boxes": s.who_boxes,
        "text_size": s.text_size,
    });
    // (It has this PC's Link name in it: this user's only.)
    crate::profiles::write_new(path, serde_json::to_string_pretty(&json)?.as_bytes(), Some(0o600))
}

/// Lantern Audio's devices were taken away with the app: if it comes back, it
/// offers them again.
pub fn ask_about_sound_again() {
    if let Some(path) = settings_path().filter(|p| p.exists()) {
        let s = Saved { sound_asked: false, ..load(&path) };
        if let Err(e) = store(&path, &s) {
            log::warn!("couldn't save the settings: {e}");
        }
    }
}

/// The demo setting to write to the file. Demo mode turned on for one run
/// from the command line or LANTERN_DEMO=1 isn't kept for later starts: the
/// file keeps what it said before. Turning demo mode off is always kept.
pub fn demo_to_save(shown: bool, from_env: bool, saved: bool) -> bool {
    if from_env && shown { saved } else { shown }
}

pub struct AppSettingsRust {
    theme: QString,
    demo: bool,
    /// Demo mode was turned on for this run only (`lantern-audio demo` or
    /// LANTERN_DEMO=1), and what the settings file said before.
    demo_env: bool,
    demo_saved: bool,
    close_action: QString,
    minimize_action: QString,
    start_in_tray: bool,
    own_title_bar: bool,
    link_lock_sound: bool,
    link_video_card: bool,
    link_files_folder: QString,
    link_pc_name: QString,
    sound_asked: bool,
    welcome_done: bool,
    language: QString,
    languages_json: QString,
    remote_control: bool,
    shortcut_keys: bool,
    own_keys: QString,
    link_send_muted: bool,
    link_home_on: bool,
    link_receive_muted: bool,
    lights_out: bool,
    advanced: bool,
    easy_list: bool,
    who_boxes: bool,
    text_size: QString,
    /// Whether the login entry is there (src/autostart.rs). Not kept in
    /// the settings file: the entry itself is the setting.
    start_at_login: bool,
    /// Whether this copy was started at login (`lantern-audio login`).
    started_at_login: bool,
}

impl Default for AppSettingsRust {
    fn default() -> Self {
        // (Once, as the app opens: a damaged file is kept, not saved over.)
        if let Some(p) = settings_path() {
            let _ = crate::profiles::read_kept(&p);
        }
        let saved = settings_path().map(|p| load(&p)).unwrap_or_default();
        // `lantern-audio demo` or LANTERN_DEMO=1 turns demo mode on for this run.
        let demo_env = std::env::var("LANTERN_DEMO").is_ok_and(|v| v == "1");
        Self {
            theme: QString::from(&saved.theme),
            demo: demo_env || saved.demo,
            demo_env,
            demo_saved: saved.demo,
            close_action: QString::from(&saved.close_action),
            minimize_action: QString::from(&saved.minimize_action),
            start_in_tray: saved.start_in_tray,
            own_title_bar: saved.own_title_bar,
            link_lock_sound: saved.link_lock_sound,
            link_video_card: saved.link_video_card,
            link_files_folder: QString::from(&saved.link_files_folder),
            link_pc_name: QString::from(&saved.link_pc_name),
            welcome_done: saved.welcome_done,
            sound_asked: saved.sound_asked,
            language: QString::from(&saved.language),
            languages_json: QString::from(&serde_json::json!(crate::lang::choices().into_iter().map(|(code, name)| serde_json::json!({ "code": code, "name": name })).collect::<Vec<_>>()).to_string()),
            remote_control: saved.remote_control,
            shortcut_keys: saved.shortcut_keys,
            own_keys: QString::from(&saved.own_keys),
            link_send_muted: saved.link_send_muted,
            link_home_on: saved.link_home_on,
            link_receive_muted: saved.link_receive_muted,
            lights_out: saved.lights_out,
            advanced: saved.advanced,
            easy_list: saved.easy_list,
            who_boxes: saved.who_boxes,
            text_size: QString::from(&saved.text_size),
            start_at_login: crate::autostart::is_on(),
            started_at_login: std::env::var("LANTERN_LOGIN").is_ok_and(|v| v == "1"),
        }
    }
}

impl qobject::AppSettings {
    pub fn save(&self) {
        let Some(path) = settings_path() else { return };
        let s = Saved {
            theme: self.theme().to_string(),
            demo: demo_to_save(*self.demo(), self.rust().demo_env, self.rust().demo_saved),
            close_action: self.close_action().to_string(),
            minimize_action: self.minimize_action().to_string(),
            start_in_tray: *self.start_in_tray(),
            own_title_bar: *self.own_title_bar(),
            link_lock_sound: *self.link_lock_sound(),
            link_video_card: *self.link_video_card(),
            link_files_folder: self.link_files_folder().to_string(),
            link_pc_name: clean_pc_name(&self.link_pc_name().to_string()),
            welcome_done: *self.welcome_done(),
            sound_asked: *self.sound_asked(),
            language: self.language().to_string(),
            remote_control: *self.remote_control(),
            shortcut_keys: *self.shortcut_keys(),
            own_keys: self.own_keys().to_string(),
            link_send_muted: *self.link_send_muted(),
            link_home_on: *self.link_home_on(),
            link_receive_muted: *self.link_receive_muted(),
            lights_out: *self.lights_out(),
            advanced: *self.advanced(),
            easy_list: *self.easy_list(),
            who_boxes: *self.who_boxes(),
            text_size: self.text_size().to_string(),
        };
        if let Err(e) = store(&path, &s) {
            log::warn!("couldn't save settings to {}: {e}", path.display());
        }
    }

    pub fn set_login_start(mut self: Pin<&mut Self>, on: bool) -> QString {
        let result = crate::autostart::set(on);
        self.as_mut().set_start_at_login(crate::autostart::is_on());
        match result {
            Ok(()) => QString::default(),
            Err(e) => QString::from(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("lantern-audio").join("settings.json")
    }

    #[test]
    fn demo_mode_for_one_run_is_not_kept() {
        // Started with `lantern-audio demo`: the file keeps what it had.
        assert!(!demo_to_save(true, true, false));
        assert!(demo_to_save(true, true, true));
        // Turned off in that run: off is kept.
        assert!(!demo_to_save(false, true, true));
        // A normal start: whatever the person picked is kept.
        assert!(demo_to_save(true, false, false));
        assert!(!demo_to_save(false, false, true));
    }

    #[test]
    fn missing_file_gives_defaults() {
        assert_eq!(load(&tmp("missing")), Saved::default());
    }

    #[test]
    fn saves_and_loads_every_style() {
        let p = tmp("roundtrip");
        for t in THEMES {
            for demo in [false, true] {
                let s = Saved { theme: t.into(), demo, language: "pt_BR".into(), welcome_done: demo, sound_asked: !demo, remote_control: !demo, shortcut_keys: demo, own_keys: r#"[{"code":75,"held":0,"id":"replay","name":"F9"}]"#.into(), link_send_muted: demo, link_home_on: demo, link_receive_muted: !demo, lights_out: demo, advanced: demo, easy_list: !demo, text_size: "largest".into(), ..Saved::default() };
                store(&p, &s).unwrap();
                assert_eq!(load(&p), s);
            }
        }
        assert!(!p.with_extension("json.tmp").exists(), "no temp file left behind");
    }

    #[test]
    fn broken_or_odd_files_fall_back_safely() {
        let p = tmp("broken");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        for bad in ["", "{", "null", "[]", "{\"theme\": 5}", "{\"theme\": \"neon\", \"demo\": \"yes\", \"text_size\": \"huge\"}"] {
            std::fs::write(&p, bad).unwrap();
            // Settings that are there but name no style we know: Midnight.
            let theme = if bad.contains("theme") { "midnight" } else { "lantern" };
            assert_eq!(load(&p), Saved { theme: theme.into(), ..Saved::default() }, "{bad}");
        }
        std::fs::write(&p, "{\"theme\": \"console\"}").unwrap();
        assert_eq!(load(&p), Saved { theme: "console".into(), ..Saved::default() }, "missing demo means off");
    }

    #[test]
    fn new_people_start_in_simple_with_the_lantern_style_and_others_keep_theirs() {
        let d = Saved::default();
        assert_eq!((d.theme.as_str(), d.advanced, d.easy_list, d.text_size.as_str()), ("lantern", false, false, "normal"));
        let p = tmp("before-lantern");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        for old in ["midnight", "ember", "daylight", "console"] {
            std::fs::write(&p, format!("{{\"theme\": \"{old}\"}}")).unwrap();
            assert_eq!(load(&p).theme, old);
        }
        std::fs::write(&p, "{\"demo\": false, \"welcome_done\": true}").unwrap();
        assert_eq!(load(&p).theme, "midnight");
        assert!(!load(&p).welcome_done, "the look around shows the new view once");
    }

    #[test]
    fn tray_is_the_default_for_minimize_and_close() {
        let d = Saved::default();
        assert_eq!((d.close_action.as_str(), d.minimize_action.as_str(), d.start_in_tray), ("tray", "tray", false));
    }

    #[test]
    fn window_button_choices_save_and_load() {
        let p = tmp("window-buttons");
        for close in CLOSE_ACTIONS {
            for min in MINIMIZE_ACTIONS {
                for start in [false, true] {
                    let s = Saved { close_action: close.into(), minimize_action: min.into(), start_in_tray: start, ..Saved::default() };
                    store(&p, &s).unwrap();
                    assert_eq!(load(&p), s);
                }
            }
        }
    }

    #[test]
    fn unknown_window_button_choices_fall_back_to_the_tray() {
        let p = tmp("window-buttons-bad");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, r#"{"close_action": "explode", "minimize_action": 3, "start_in_tray": "yes"}"#).unwrap();
        assert_eq!(load(&p), Saved { theme: "midnight".into(), ..Saved::default() });
        // Settings files from before these options existed keep working.
        std::fs::write(&p, r#"{"theme": "ember", "demo": true}"#).unwrap();
        assert_eq!(load(&p), Saved { theme: "ember".into(), demo: true, ..Saved::default() });
    }

    #[test]
    fn own_title_bar_is_on_by_default_and_saves() {
        assert!(Saved::default().own_title_bar);
        let p = tmp("title-bar");
        for on in [false, true] {
            let s = Saved { own_title_bar: on, ..Saved::default() };
            store(&p, &s).unwrap();
            assert_eq!(load(&p), s);
        }
        // Older files without the option, or an odd value, mean on.
        std::fs::write(&p, r#"{"own_title_bar": "no"}"#).unwrap();
        assert!(load(&p).own_title_bar);
    }

    #[test]
    fn link_sound_lock_is_on_by_default_and_saves() {
        assert!(Saved::default().link_lock_sound);
        let p = tmp("link-lock");
        for on in [false, true] {
            let s = Saved { link_lock_sound: on, ..Saved::default() };
            store(&p, &s).unwrap();
            assert_eq!(load(&p), s);
        }
        // Older files, or an odd value, mean locked.
        std::fs::write(&p, r#"{"link_lock_sound": 0}"#).unwrap();
        assert!(load(&p).link_lock_sound);
        std::fs::write(&p, "{}").unwrap();
        assert!(load(&p).link_lock_sound);
    }

    #[test]
    fn this_pc_s_link_name_is_neutral_by_default_and_cleaned() {
        assert_eq!(Saved::default().link_pc_name, "");
        let p = tmp("pc-name");
        let s = Saved { link_pc_name: "Desk PC".into(), ..Saved::default() };
        store(&p, &s).unwrap();
        assert_eq!(load(&p), s);
        // Control characters go, spaces at the ends go, and it's kept short.
        std::fs::write(&p, "{\"link_pc_name\": \"  Stream\\nPC\\u0007  \"}").unwrap();
        assert_eq!(load(&p).link_pc_name, "StreamPC");
        std::fs::write(&p, format!("{{\"link_pc_name\": \"{}\"}}", "x".repeat(200))).unwrap();
        assert_eq!(load(&p).link_pc_name.chars().count(), PC_NAME_MAX);
        // Not a text, or missing: the default.
        std::fs::write(&p, r#"{"link_pc_name": 5}"#).unwrap();
        assert_eq!(load(&p).link_pc_name, "");
        assert_eq!(clean_pc_name("   "), "");
    }

    #[test]
    fn pc_names_lose_invisible_direction_characters() {
        assert_eq!(clean_pc_name("Desk\u{202E}CP"), "DeskCP");
        assert_eq!(clean_pc_name("\u{FEFF}A\u{200B}\u{200F}\u{2066}B\u{2069}\u{2060}\u{202A} "), "AB");
        assert_eq!(clean_pc_name("Café PC ünd 日本"), "Café PC ünd 日本", "ordinary letters stay");
        // A name made of nothing else ends up empty, so the default is used.
        assert_eq!(clean_pc_name("\u{202E}\u{200B}"), "");
        // The Arabic letter mark and the rest of U+2060-U+2069 count too.
        assert_eq!(clean_pc_name("A\u{061C}B\u{2065}C"), "ABC");
        // Blank-looking characters: a name of only these is empty too.
        let blank = "\u{00AD}\u{034F}\u{115F}\u{1160}\u{17B4}\u{17B5}\u{180B}\u{180C}\u{180D}\u{180E}\u{180F}\u{2800}\u{3164}\u{FFA0}";
        assert_eq!(clean_pc_name(blank), "");
        assert_eq!(clean_pc_name(&format!("Desk{blank}PC")), "DeskPC");
        // Emoji keep what they need.
        assert_eq!(clean_pc_name("PC \u{2764}\u{FE0F}"), "PC \u{2764}\u{FE0F}");
        assert_eq!(clean_pc_name("\u{1F3F4}\u{E0067}\u{E0062}\u{E007F}"), "\u{1F3F4}\u{E0067}\u{E0062}\u{E007F}");
    }

    #[test]
    fn names_lose_every_invisible_kind_but_keep_what_emoji_and_words_need() {
        use crate::profiles::{ProfileStore, clean_name};
        // Characters that show as nothing, alone or after a name.
        for raw in [
            "\u{E0041}\u{E0042}",
            "\u{FE0F}",
            "\u{206A}\u{206F}",
            "\u{FFF9}\u{FFFB}",
            "\u{1D173}\u{1D17A}",
            "\u{E0001}",
            "\u{FE00}",
            "\u{E0100}",
            "\u{1BCA0}\u{1BCA3}",
            "\u{200D}",
            "\u{200C}\u{200D} \u{200D}",
            " \u{FE0F} \u{E007F}",
        ] {
            assert_eq!(clean_pc_name(raw), "", "{raw:?}");
            assert_eq!(drop_invisible(raw), "", "{raw:?}");
        }
        // Profile names go through `invisible_format` one character at a time.
        for raw in ["\u{E0041}\u{E0042}", "\u{206A}\u{206F}", "\u{FFF9}\u{FFFB}", "\u{1D173}\u{1D17A}", "\u{E0001}", "\u{1BCA0}"] {
            assert!(ProfileStore::default().create(raw).is_err(), "{raw:?}");
        }
        assert_eq!(clean_pc_name("Desk\u{206A}\u{FFF9}\u{1D173}\u{1BCA0}\u{E0001}\u{E0020}PC"), "DeskPC");
        // Look-alikes of a name that's already there are the same name.
        let mut s = ProfileStore::default();
        s.create("Stream").unwrap();
        for twin in ["Stream\u{206A}", "Stream\u{E0020}", "Stream\u{FFFB}", "Stream\u{1D17A}"] {
            assert!(s.create(twin).is_err(), "{twin:?}");
        }
        assert_eq!(drop_invisible("\u{FE0F}Stream"), "Stream");
        // Joiners inside emoji and words stay; stray ones go.
        let joined = [
            "Team \u{1F469}\u{200D}\u{1F4BB}",
            "\u{1F3F3}\u{FE0F}\u{200D}\u{1F308}",
            "\u{0645}\u{06CC}\u{200C}\u{062E}\u{0648}\u{0627}\u{0645}",
            "\u{0DC1}\u{0DCA}\u{200D}\u{0DBB}\u{0DD3}",
        ];
        for kept in joined.iter().chain(&[
            "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F} Desk",
            "\u{1820}\u{180B}\u{1821}",
            "\u{2764}\u{FE0F}\u{200D}\u{1F525}",
        ]) {
            assert_eq!(clean_pc_name(kept), *kept, "{kept:?}");
            assert_eq!(drop_invisible(kept), *kept, "{kept:?}");
        }
        // Profile names use the same rule, so their emoji stay whole too.
        assert_eq!(clean_name(joined[0]), joined[0]);
        let pc = |s: &str| clean_pc_name(s);
        assert_eq!(pc("\u{200D}\u{0D9A}\u{200D}\u{200D}\u{0DBA}\u{200C}"), "\u{0D9A}\u{200D}\u{0DBA}");
        assert_eq!(pc("\u{0D9A} \u{200D}\u{0DBA}"), "\u{0D9A} \u{0DBA}");
        // Between Latin letters a joiner shows nothing: a look-alike.
        assert_eq!(pc("Str\u{200D}eam"), "Stream");
        assert_eq!(pc("x\u{200C}y\u{200D}z"), "xyz");
        assert_eq!(pc("Team\u{200D}\u{1F4BB}"), "Team\u{1F4BB}");
        // A Mongolian selector after anything else, and an unfinished flag, go.
        assert_eq!(clean_pc_name("A\u{180B}"), "A");
        assert_eq!(clean_pc_name("\u{1F3F4}\u{E0067}\u{E0062}"), "\u{1F3F4}");
        // A cut at the length limit leaves no joiner hanging.
        let long = format!("{}\u{1F469}\u{200D}\u{1F4BB}", "x".repeat(PC_NAME_MAX - 2));
        assert_eq!(clean_pc_name(&long), format!("{}\u{1F469}", "x".repeat(PC_NAME_MAX - 2)));
    }

    #[test]
    fn files_from_the_icon_and_font_trial_still_load() {
        // During the trial (Dec 15 2026) the file also held "icon_set" and
        // "font". Those are ignored now; everything else still loads.
        let p = tmp("trial");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, r#"{"theme": "ember", "demo": true, "icon_set": "solar", "font": "Manrope"}"#).unwrap();
        assert_eq!(load(&p), Saved { theme: "ember".into(), demo: true, ..Saved::default() });
        store(&p, &load(&p)).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.contains("icon_set") && !text.contains("\"font\""), "{text}");
    }

    #[test]
    fn solar_icons_and_manrope_are_in_the_app() {
        let icons = include_str!("../qml/style/IconPaths.qml");
        assert!(icons.contains("readonly property var solar:"));
        let build = include_str!("../build.rs");
        for w in ["Regular", "Medium", "SemiBold", "Bold"] {
            assert!(build.contains(&format!("assets/fonts/manrope/Manrope-{w}.ttf")), "Manrope {w} not shipped");
        }
        let settings = include_str!("../qml/SettingsPage.qml");
        assert!(settings.contains("Solar icons by 480 Design, CC BY 4.0"), "Solar's credit line must show in Settings");
    }
}

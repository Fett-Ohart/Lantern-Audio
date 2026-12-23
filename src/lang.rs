// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The app in other languages. docs/TRANSLATING.md says how one is made.
//!
//! The window's own words are marked with qsTr() in QML. Texts that start
//! here in Rust go through [`t`] on their way to the window. Without a
//! translation both show the English that's in the code. The language is
//! picked when the app starts.

use std::ffi::{CString, c_char};

/// The languages in assets/lang (codes such as "de" or "pt_BR"), from
/// build.rs.
fn built_in() -> impl Iterator<Item = &'static str> {
    option_env!("LANTERN_LANGS").unwrap_or("").split(',').filter(|c| !c.is_empty())
}

/// Each language and what it calls itself, for Settings. English first.
pub fn choices() -> Vec<(String, String)> {
    let name = |c: &str| match c {
        "de" => "Deutsch",
        "es" => "Español",
        "fr" => "Français",
        "it" => "Italiano",
        "ja" => "日本語",
        "nl" => "Nederlands",
        "pl" => "Polski",
        "pt_BR" => "Português (Brasil)",
        "sv" => "Svenska",
        "uk" => "Українська",
        "zh_CN" => "简体中文",
        other => other,
    }
    .to_string();
    let mut out = vec![("en".to_string(), "English".to_string())];
    out.extend(built_in().map(|c| (c.to_string(), name(c))));
    out
}

/// The language to use: the person's pick, or ("" picked) the first of the
/// computer's languages there is. None for English.
fn pick<'a>(have: &[&'a str], picked: &str, computer: &str) -> Option<&'a str> {
    let find = |want: &str| {
        let want = want.split(['.', '@']).next().unwrap_or("").replace('-', "_");
        let short = want.split('_').next().unwrap_or("").to_string();
        have.iter().find(|h| h.eq_ignore_ascii_case(&want)).or_else(|| have.iter().find(|h| h.split('_').next().is_some_and(|s| !short.is_empty() && s.eq_ignore_ascii_case(&short)))).copied()
    };
    if !picked.is_empty() {
        return find(picked);
    }
    for l in computer.split(':').filter(|l| !l.is_empty()) {
        // English in the list before one we have: English it is.
        if l == "C" || l == "POSIX" || l.starts_with("C.") || l.to_lowercase().starts_with("en") {
            return None;
        }
        if let Some(h) = find(l) {
            return Some(h);
        }
    }
    None
}

/// The computer's languages, as the desktop gives them to every app: LANGUAGE
/// (a list), else the first of LC_ALL, LC_MESSAGES and LANG.
fn computer() -> String {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).unwrap_or_default()
}

unsafe extern "C" {
    fn lantern_language_load(path: *const c_char) -> bool;
    fn lantern_translate(text: *const c_char, out: *mut c_char, room: usize) -> usize;
}

/// Load the language, once the app object exists and before the window is
/// made. The tests' own translation file wins, in the self-test only.
pub fn start(picked: &str) {
    let have: Vec<&str> = built_in().collect();
    let selftest = std::env::var("LANTERN_SELFTEST").is_ok();
    let path = match std::env::var("LANTERN_LANG_FILE").ok().filter(|_| selftest) {
        Some(p) => p,
        None if selftest => return,
        None => match pick(&have, picked, &computer()) {
            Some(c) => format!(":/qt/qml/LanternAudio/assets/lang/{c}.qm"),
            None => return,
        },
    };
    let Ok(path) = CString::new(path) else { return };
    // SAFETY: main thread, with the app object made; a plain C string.
    if !unsafe { lantern_language_load(path.as_ptr()) } {
        log::warn!("the translation couldn't be loaded; using English");
    }
}

/// A text for a person, in the language picked. The text itself when
/// there's no translation, or it holds something only this run knows (a
/// number, a name).
pub fn t(text: &str) -> String {
    let Ok(c) = CString::new(text) else { return text.to_string() };
    if text.is_empty() {
        return String::new();
    }
    let mut out = vec![0u8; text.len() * 4 + 64];
    // SAFETY: `out` has the room it says; the other side writes no more.
    let n = unsafe { lantern_translate(c.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    out.truncate(n);
    String::from_utf8(out).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_persons_language() {
        let have = ["de", "pt_BR", "zh_CN"];
        for (picked, computer, want) in [
            ("", "de_DE.UTF-8", Some("de")), ("", "de_AT:en_GB", Some("de")), ("", "en_GB:de", None), ("", "fr_FR:de", Some("de")),
            ("", "pt_PT.UTF-8", Some("pt_BR")), ("", "C.UTF-8", None), ("", "", None), ("", "fr", None), ("en", "de_DE", None),
            ("zh_CN", "de_DE", Some("zh_CN")), ("de", "", Some("de")), ("gone", "de_DE", None), ("", "::", None),
        ] {
            assert_eq!(pick(&have, picked, computer), want, "{picked:?} {computer:?}");
        }
    }

    #[test]
    fn without_a_translation_the_text_is_the_same() {
        for s in ["", "Input gain", "Ünïcode “quotes”", "100% %1 {}"] {
            assert_eq!(t(s), s);
        }
        assert_eq!(choices()[0].0, "en");
    }
}

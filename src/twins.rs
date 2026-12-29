// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Two of the same device at once (two Mics, say): which one is the first
//! and which the second, so each keeps its own settings in every profile.
//!
//! With one of a kind there's nothing to tell apart, and nothing is
//! written. The first time two are plugged in together, Lantern remembers
//! which is which. Serial numbers never go in a file: only a short
//! fingerprint does, mixed with a random number made on this computer, so
//! the file (`twins.json`, readable by this user only) says nothing about
//! the devices to anyone else. Profiles and their backups hold just the
//! place ("mic#2"), never the fingerprint.

use crate::device_api::DeviceKind;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The most devices of one kind that get their own place. Any more share
/// the last one.
pub const MAX_PLACES: u8 = 8;

/// A kind of device and which one of that kind: place 1 is the first (or
/// only) one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub kind: DeviceKind,
    pub nth: u8,
}

impl From<DeviceKind> for Place {
    fn from(kind: DeviceKind) -> Self {
        Place { kind, nth: 1 }
    }
}

impl Place {
    /// The name this place has in a profile: "mic", then "mic#2" and on.
    pub fn code(self) -> String {
        if self.nth <= 1 { self.kind.code().to_string() } else { format!("{}#{}", self.kind.code(), self.nth) }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        let (kind, nth) = match code.split_once('#') {
            None => (code, 1),
            // Only the way `code` writes it, so no place has two names.
            Some((k, n)) => (k, n.parse::<u8>().ok().filter(|p| (2..=MAX_PLACES).contains(p) && p.to_string() == n)?),
        };
        DeviceKind::ALL.into_iter().find(|k| k.code() == kind).map(|kind| Place { kind, nth })
    }
}

/// Remembers which device has which place.
#[derive(Debug, Default)]
pub struct Twins {
    /// `None` keeps it in memory only (demo mode and tests).
    path: Option<PathBuf>,
    salt: String,
    /// Fingerprints by kind, in place order. Empty until two were together.
    known: BTreeMap<String, Vec<String>>,
}

pub fn twins_path() -> Option<PathBuf> {
    crate::app_settings::settings_path().map(|p| p.with_file_name("twins.json"))
}

fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Twins {
    /// Read what was remembered. A missing or broken file means nothing is.
    pub fn load(path: PathBuf) -> Self {
        let mut t = Twins { path: Some(path.clone()), ..Default::default() };
        let small = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() < 64 * 1024);
        let Some(v) = small.then(|| std::fs::read_to_string(&path).ok()).flatten().and_then(|s| serde_json::from_str::<Value>(&s).ok()) else {
            return t;
        };
        let Some(salt) = v.get("salt").and_then(Value::as_str).filter(|s| is_hex(s, 32)) else { return t };
        t.salt = salt.to_string();
        for kind in DeviceKind::ALL {
            let list: Vec<String> = v
                .pointer(&format!("/known/{}", kind.code()))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().filter(|s| is_hex(s, 16)).map(String::from))
                .take(MAX_PLACES as usize)
                .collect();
            if list.len() > 1 || kind == DeviceKind::Other && !list.is_empty() {
                t.known.insert(kind.code().into(), list);
            }
        }
        t
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        if let Err(e) = write_private(path, &json!({ "salt": self.salt, "known": self.known }).to_string()) {
            log::warn!("couldn't remember which device is which: {e}");
        }
    }

    fn fingerprint(&mut self, serial: &str) -> Option<String> {
        if serial.is_empty() {
            return None;
        }
        if self.salt.is_empty() {
            let mut b = [0u8; 16];
            std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).ok()?;
            self.salt = hex(&b);
        }
        Some(hex(&Sha256::digest(format!("{}:{serial}", self.salt))[..8]))
    }

    /// The place of a mic that isn't Beacn's. Only one is used at a time, but
    /// each has settings of its own (what's right for a quiet headset would be
    /// far too loud for another mic), so every one is remembered.
    pub fn place_of_its_own(&mut self, kind: DeviceKind, serial: &str) -> u8 {
        let Some(mine) = self.fingerprint(serial) else { return MAX_PLACES };
        let list = self.known.entry(kind.code().into()).or_default();
        if let Some(i) = list.iter().position(|k| *k == mine) {
            return i as u8 + 1;
        }
        if list.len() < MAX_PLACES as usize {
            list.push(mine);
            let n = list.len() as u8;
            self.save();
            return n;
        }
        MAX_PLACES
    }

    /// The place for a device that was just plugged in. `there` holds the
    /// others of its kind that are plugged in now: serial and place.
    pub fn place(&mut self, kind: DeviceKind, serial: &str, there: &[(String, u8)]) -> u8 {
        let known = self.known.get(kind.code()).cloned().unwrap_or_default();
        let free = |n: &u8| !there.iter().any(|(_, t)| t == n);
        if known.is_empty() && there.is_empty() {
            return 1;
        }
        let Some(mine) = self.fingerprint(serial) else {
            // No serial to know it by: any free place, for now only.
            return (1..=MAX_PLACES).find(free).unwrap_or(MAX_PLACES);
        };
        if let Some(i) = known.iter().position(|k| *k == mine) {
            let n = i as u8 + 1;
            return if free(&n) { n } else { (1..=MAX_PLACES).find(free).unwrap_or(MAX_PLACES) };
        }
        let mut list = known;
        if list.is_empty() {
            // The first time two are together: the ones already here keep
            // their places.
            let mut here = there.to_vec();
            here.sort_by_key(|(_, n)| *n);
            for (s, n) in here {
                match self.fingerprint(&s) {
                    Some(f) if usize::from(n) == list.len() + 1 && f != mine => list.push(f),
                    _ => return (1..=MAX_PLACES).find(free).unwrap_or(MAX_PLACES),
                }
            }
        }
        if list.len() >= MAX_PLACES as usize {
            return (1..=MAX_PLACES).rev().find(free).unwrap_or(MAX_PLACES);
        }
        list.push(mine);
        let n = list.len() as u8;
        self.known.insert(kind.code().into(), list);
        self.save();
        // Normally free; a device with no serial may be sitting in it.
        if free(&n) { n } else { (1..=MAX_PLACES).find(free).unwrap_or(MAX_PLACES) }
    }
}

impl Twins {
    /// Two remembered devices change places. False when they aren't both
    /// remembered.
    pub fn swap(&mut self, kind: DeviceKind, a: &str, b: &str) -> bool {
        let (Some(a), Some(b)) = (self.fingerprint(a), self.fingerprint(b)) else { return false };
        let Some(list) = self.known.get_mut(kind.code()) else { return false };
        let at = |f: &String| list.iter().position(|k| k == f);
        let (Some(i), Some(j)) = (at(&a), at(&b)) else { return false };
        list.swap(i, j);
        self.save();
        true
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Write a file only this user can read, all at once.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.saving");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(text.as_bytes()).and_then(|()| f.sync_all()).and_then(|()| std::fs::rename(&tmp, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use DeviceKind::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-twins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("twins.json")
    }

    #[test]
    fn one_of_a_kind_is_always_first_and_nothing_is_written() {
        let path = tmp("one");
        let mut t = Twins::load(path.clone());
        assert_eq!(t.place(Mic, "A", &[]), 1);
        assert_eq!(t.place(Mic, "B", &[]), 1, "a replacement takes over the settings");
        assert!(!path.exists());
    }

    #[test]
    fn two_together_keep_their_places_for_good_and_serials_stay_out() {
        use std::os::unix::fs::PermissionsExt;
        let path = tmp("two");
        let mut t = Twins::load(path.clone());
        assert_eq!(t.place(Mic, "SERIAL-A", &[]), 1);
        assert_eq!(t.place(Mic, "SERIAL-B", &[("SERIAL-A".into(), 1)]), 2);
        assert_eq!(t.place(Studio, "SERIAL-A", &[]), 1, "kinds are counted apart");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("SERIAL"), "{text}");
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        // After a restart, in the other order, and alone.
        let mut t = Twins::load(path.clone());
        assert_eq!(t.place(Mic, "SERIAL-B", &[]), 2);
        assert_eq!(t.place(Mic, "SERIAL-A", &[("SERIAL-B".into(), 2)]), 1);
        assert_eq!(t.place(Mic, "SERIAL-C", &[]), 3, "a third gets its own, never someone else's");
        // Another computer can't match the fingerprints.
        let other = tmp("two-other");
        let mut o = Twins::load(other.clone());
        o.place(Mic, "SERIAL-B", &[("SERIAL-A".into(), 1)]);
        assert_ne!(o.known, t.known);
        for p in [path, other] {
            let _ = std::fs::remove_dir_all(p.parent().unwrap());
        }
    }

    #[test]
    fn devices_without_a_serial_never_share_a_place() {
        let mut t = Twins::default();
        assert_eq!(t.place(Mic, "", &[]), 1);
        assert_eq!(t.place(Mic, "", &[(String::new(), 1)]), 2);
        assert_eq!(t.place(Mic, "A", &[(String::new(), 1), (String::new(), 2)]), 3);
        assert!(t.known.is_empty());
    }

    #[test]
    fn many_devices_never_go_past_the_last_place() {
        let mut t = Twins::default();
        let mut there: Vec<(String, u8)> = vec![];
        for i in 0..12 {
            let s = format!("S{i}");
            let n = t.place(Mix, &s, &there);
            assert!((1..=MAX_PLACES).contains(&n));
            if i < MAX_PLACES as usize {
                assert!(!there.iter().any(|(_, m)| *m == n), "{i} shares {n}");
            }
            there.push((s, n));
        }
    }

    #[test]
    fn a_broken_file_is_ignored() {
        let path = tmp("bad");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        for text in ["", "{", "[]", r#"{"salt":"zz"}"#, r#"{"salt":"00112233445566778899aabbccddeeff","known":{"mic":[1,"x","0011223344556677"],"studio":7}}"#] {
            std::fs::write(&path, text).unwrap();
            assert!(Twins::load(path.clone()).known.is_empty(), "{text}");
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn places_have_one_name_each() {
        for kind in DeviceKind::ALL {
            for nth in 1..=MAX_PLACES {
                let p = Place { kind, nth };
                assert_eq!(Place::from_code(&p.code()), Some(p));
            }
        }
        for bad in ["", "#", "#2", "mic#", "mic#0", "mic#1", "mic#02", "mic#+2", "mic#9", "mic#2#2", "lamp", "lamp#2"] {
            assert_eq!(Place::from_code(bad), None, "{bad}");
        }
    }
}

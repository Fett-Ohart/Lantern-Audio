// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Names people give their devices ("Desk mic"), so two of the same model
//! can be told apart. Kept on this computer only, by the device's serial;
//! nothing is written to the device, and they're left out of profiles,
//! backups and bug reports.

use crate::ear_tuning::write_private;
use crate::profiles::{MAX_NAME, clean_name};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

const FILE_KIND: &str = "lantern-audio-device-names";
/// Far more devices than anyone has; stops the file growing without end.
const MOST: usize = 200;

pub const NAME_LONG: &str = "That name is too long. Use 40 letters or fewer.";
pub const NO_SERIAL: &str = "This device's serial number couldn't be read, so a name for it can't be kept.";
pub const NOT_SAVED: &str = "Lantern Audio couldn't save that in your settings folder. Is the disk full? Try again.";
const TOO_MANY: &str = "That's as many device names as Lantern Audio can keep.";

pub fn names_path() -> Option<PathBuf> {
    crate::app_settings::settings_path().map(|p| p.with_file_name("device-names.json"))
}

#[derive(Debug, Default)]
pub struct DeviceNames {
    path: Option<PathBuf>,
    names: BTreeMap<String, String>,
}

impl DeviceNames {
    /// Read the file. A broken one is kept beside it, as with profiles.
    pub fn load(path: PathBuf) -> Self {
        let mut s = Self { path: Some(path.clone()), names: BTreeMap::new() };
        let Ok(meta) = std::fs::metadata(&path) else { return s };
        let read = (meta.is_file() && meta.len() < 256 * 1024)
            .then(|| std::fs::read_to_string(&path).ok())
            .flatten()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .filter(|v| v["kind"] == FILE_KIND);
        match read.as_ref().and_then(|v| v["names"].as_object()) {
            Some(all) => {
                for (serial, name) in all.iter().take(MOST) {
                    let name = clean_name(name.as_str().unwrap_or(""));
                    if !serial.is_empty() && serial.len() <= 100 && !name.is_empty() && name.chars().count() <= MAX_NAME {
                        s.names.insert(serial.clone(), name);
                    }
                }
            }
            None => {
                log::warn!("the device names file couldn't be read; keeping it beside a fresh one");
                let _ = std::fs::rename(&path, path.with_extension("json.broken"));
            }
        }
        s
    }

    /// The name given to the device with this serial, "" when it has none.
    pub fn get(&self, serial: &str) -> &str {
        self.names.get(serial).map_or("", String::as_str)
    }

    /// Name a device. An empty name, or just the model's own, takes the
    /// name off again.
    pub fn set(&mut self, serial: &str, model: &str, raw: &str) -> Result<(), &'static str> {
        if serial.is_empty() {
            return Err(NO_SERIAL);
        }
        let name = clean_name(raw);
        if name.chars().count() > MAX_NAME {
            return Err(NAME_LONG);
        }
        if name == self.get(serial) {
            return Ok(());
        }
        let before = self.names.clone();
        if name.is_empty() || name == model {
            if self.names.remove(serial).is_none() {
                return Ok(());
            }
        } else if self.names.len() >= MOST && !self.names.contains_key(serial) {
            return Err(TOO_MANY);
        } else {
            self.names.insert(serial.to_string(), name);
        }
        if let Some(path) = &self.path {
            let text = serde_json::to_string_pretty(&json!({ "kind": FILE_KIND, "version": 1, "names": self.names })).unwrap_or_default();
            if let Err(e) = write_private(path, &text) {
                log::warn!("couldn't save the device names: {e}");
                // Not kept, so it can be tried again.
                self.names = before;
                return Err(NOT_SAVED);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_kept_by_serial_and_come_off_again() {
        let dir = std::env::temp_dir().join(format!("lantern-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("device-names.json");
        let mut n = DeviceNames::load(path.clone());
        assert_eq!(n.get("A1"), "");
        n.set("A1", "Beacn Mic", "  Desk\u{202E} mic\n").unwrap();
        n.set("B2", "Beacn Mic", "Sofa").unwrap();
        assert_eq!(n.set("", "Beacn Mic", "x"), Err(NO_SERIAL));
        assert_eq!(n.set("A1", "Beacn Mic", &"x".repeat(41)), Err(NAME_LONG));
        let mut n = DeviceNames::load(path.clone());
        assert_eq!((n.get("A1"), n.get("B2")), ("Desk mic", "Sofa"));
        n.set("A1", "Beacn Mic", "").unwrap();
        n.set("B2", "Beacn Mic", "Beacn Mic").unwrap();
        let n = DeviceNames::load(path.clone());
        assert_eq!((n.get("A1"), n.get("B2")), ("", ""));
        // A broken file is put aside, never fatal.
        std::fs::write(&path, "{ nonsense").unwrap();
        assert_eq!(DeviceNames::load(path.clone()).get("A1"), "");
        assert!(path.with_extension("json.broken").exists());
        // One that can't be saved isn't kept, and says so.
        std::fs::create_dir_all(path.with_extension("json.saving").join("in the way")).unwrap();
        let mut n = DeviceNames::load(path.clone());
        assert_eq!(n.set("A1", "Beacn Mic", "Desk"), Err(NOT_SAVED));
        assert_eq!(n.get("A1"), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

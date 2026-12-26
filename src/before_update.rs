// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The settings of every Mic and Studio, saved just before a firmware update
//! and put back after it.
//!
//! Beacn's app, which does the updating, puts settings of its own on a
//! device as soon as it opens (seen on a real Mic on Dec 25 2026), also when
//! there's nothing to update. So the settings are written to a small file of
//! their own first (`before-update.json`, beside the profiles). The file
//! stays until everything is back on the device: if Lantern Audio or the
//! computer stops half way, the next start finishes the job. It never goes
//! into a profile, and while it's there nothing read from the device does
//! either (see `Hub::usb_found`).
//!
//! Like a profile it holds only setting values, never a serial number.

use crate::profiles::Profile;
use crate::twins::Place;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn path() -> Option<PathBuf> {
    crate::app_settings::settings_path().map(|p| p.with_file_name("before-update.json"))
}

/// Said when the settings couldn't be saved, so no update is started.
pub const NOT_SAVED: &str = "Lantern Audio couldn't save your settings first, so it didn't start the update. Nothing was changed.";
/// Said when a listening test has the headphones.
pub const IN_TEST: &str = "Finish the listening test or the mic check first, then update the firmware.";
/// Said when a device didn't take all of its settings back.
pub const NOT_ALL_BACK: &str = "After the firmware update, your device didn't take back all of its settings. Pick your profile again to try once more.";

/// Settings waiting to go back on their devices.
#[derive(Debug, Default)]
pub struct BeforeUpdate {
    /// `None` keeps it in memory only (tests).
    path: Option<PathBuf>,
    /// One entry for each device's place. None when nothing is waiting.
    saved: Option<Profile>,
}

impl BeforeUpdate {
    /// What an update that was cut short left behind, if any. A broken file
    /// holds nothing to put back, but the devices still can't be trusted.
    pub fn load(path: PathBuf) -> Self {
        let there = path.exists();
        let saved = there.then(|| crate::profiles::read_values(&path).unwrap_or_else(|why| {
            log::warn!("the settings saved before a firmware update couldn't be read: {why}");
            Profile::default()
        }));
        Self { path: Some(path), saved }
    }

    pub fn waiting(&self) -> bool {
        self.saved.is_some()
    }

    pub fn saved(&self) -> Option<&Profile> {
        self.saved.as_ref()
    }

    /// Whether the device in this place still has to get its settings back.
    /// When the file was broken there's no telling which, so every one does.
    pub fn needs(&self, place: Place) -> bool {
        self.saved.as_ref().is_some_and(|s| s.has_kind(place) || s.places().is_empty())
    }

    /// Save these. Only when it worked may an update start.
    pub fn save(&mut self, settings: Profile) -> std::io::Result<()> {
        if let Some(path) = &self.path {
            write(path, &crate::profiles::values_json(&settings))?;
        }
        self.saved = Some(settings);
        Ok(())
    }

    /// This device has its settings back. The file goes once all have.
    pub fn done(&mut self, place: Place) {
        let Some(saved) = &mut self.saved else { return };
        saved.forget(place);
        if !saved.places().is_empty() {
            let left = crate::profiles::values_json(saved);
            if let Some(path) = &self.path
                && let Err(e) = write(path, &left)
            {
                log::warn!("couldn't save which devices still need their settings back: {e}");
            }
            return;
        }
        self.saved = None;
        if let Some(path) = &self.path
            && let Err(e) = std::fs::remove_file(path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("couldn't remove the settings saved before the update: {e}");
        }
    }
}

fn write(path: &Path, v: &Value) -> std::io::Result<()> {
    crate::profiles::write_new(path, serde_json::to_string_pretty(v).unwrap_or_default().as_bytes(), Some(0o600))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_api::DeviceKind;

    #[test]
    fn the_saved_settings_survive_a_restart_until_they_are_back() {
        let dir = std::env::temp_dir().join(format!("lantern-before-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("before-update.json");
        let mut b = BeforeUpdate::load(file.clone());
        assert!(!b.waiting());
        let mut p = Profile::default();
        p.put(DeviceKind::Mic, "mic.gain", 16.0);
        b.save(p.clone()).unwrap();
        let mut again = BeforeUpdate::load(file.clone());
        assert_eq!(again.saved(), Some(&p));
        let studio = Place { kind: DeviceKind::Studio, nth: 1 };
        let mic = Place { kind: DeviceKind::Mic, nth: 1 };
        assert!(again.needs(mic) && !again.needs(studio));
        again.done(studio);
        assert!(file.exists() && again.waiting(), "the Mic still waits");
        again.done(mic);
        assert!(!file.exists() && !BeforeUpdate::load(file.clone()).waiting());
        std::fs::write(&file, "half a fi").unwrap();
        assert!(BeforeUpdate::load(file).needs(mic), "a broken file still says an update was cut short");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn no_place_to_write_means_nothing_saved() {
        let mut b = BeforeUpdate::load(PathBuf::from("/proc/nowhere/before-update.json"));
        assert!(b.save(Profile::default()).is_err());
        assert!(!b.waiting());
    }
}

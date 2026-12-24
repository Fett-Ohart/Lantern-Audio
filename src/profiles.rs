// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Profiles: named sets of settings for each kind of device.
//!
//! A profile holds, for each kind of device (Mic, Studio, Mix, Mix Create),
//! the value of every setting the person can change. The profile picked on
//! the Mixer page is the active one: every change made in the app or on the
//! device goes into it, and it's put back on a device when the device is
//! plugged in, so settings stay the same after a reboot or replug.
//!
//! Profiles are kept in one small JSON file in the user's config folder
//! (`~/.config/lantern-audio/profiles.json`). They hold only setting values,
//! never serial numbers, device names or anything else about the person, so
//! a backup file can be shared without giving anything away. Settings are
//! kept per kind of device for now; two of the same device comes later.
//!
//! Everything read from a file (the profiles file or a backup someone
//! hands over) is checked against the settings' ranges before it's used.
//! Anything unknown or out of range is left out, never sent to a device.

use crate::device_api::DeviceKind;
use crate::schema::spec_for;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};


/// Name of the first profile, made when there are none.
pub const FIRST_PROFILE: &str = "My settings";

/// The most profiles kept; a backup with more is cut to this many.
pub const MAX_PROFILES: usize = 100;
/// The longest profile name, in characters.
pub const MAX_NAME: usize = 40;
/// The biggest file read (profiles or a backup). A full list of profiles
/// with every snapshot stays well under it (a test checks).
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// The most snapshots one profile keeps, and all profiles together.
pub const MAX_SNAPSHOTS: usize = 20;
pub const MAX_ALL_SNAPSHOTS: usize = 100;
/// The snapshot made by itself before going back to another one, so going
/// back never loses anything. There's one, replaced each time.
pub const BEFORE_GOING_BACK: &str = "Before going back";

/// What a backup file says it is, so a wrong file is turned down.
const BACKUP_KIND: &str = "lantern-audio-profiles";
const VERSION: u64 = 1;

/// Kind code ("mic", "studio", "mix", "mixcreate") to setting values.
type Kinds = BTreeMap<String, BTreeMap<String, f64>>;

/// One named profile.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    pub name: String,
    pub kinds: Kinds,
    /// Saved moments of this profile to go back to, oldest first.
    pub snapshots: Vec<Snapshot>,
}

/// A profile's settings as they were at one moment. The profile itself
/// follows every change; a snapshot stays as it was.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub name: String,
    /// When it was made, in seconds since 1970 (UTC).
    pub made: u64,
    kinds: Kinds,
}

impl Profile {
    fn new(name: &str) -> Self {
        Self { name: name.to_string(), ..Self::default() }
    }

    /// The saved values for one kind of device, in the order they should be
    /// put back: view choices first ("eq.mode" and the like), so the values
    /// after them go to the right view.
    pub fn values(&self, kind: DeviceKind) -> Vec<(String, f64)> {
        let mut v: Vec<(String, f64)> =
            self.kinds.get(kind.code()).map(|m| m.iter().map(|(k, x)| (k.clone(), *x)).collect()).unwrap_or_default();
        v.sort_by_key(|(k, _)| !k.ends_with(".mode"));
        v
    }

    /// A snapshot by name, in any mix of capitals.
    fn snapshot(&self, name: &str) -> Option<usize> {
        let name = clean_name(name).to_lowercase();
        self.snapshots.iter().position(|s| s.name.to_lowercase() == name)
    }

    pub fn has_kind(&self, kind: DeviceKind) -> bool {
        self.kinds.get(kind.code()).is_some_and(|m| !m.is_empty())
    }
}

/// Plain answers for the window when something about profiles can't be done.
pub mod msg {
    pub const NAME_EMPTY: &str = "Give the profile a name.";
    pub const NAME_TAKEN: &str = "There's already a profile with that name.";
    pub const NAME_LONG: &str = "That name is too long. Keep it to 40 characters or fewer.";
    pub const NO_SUCH: &str = "That profile isn't there any more.";
    pub const LAST_ONE: &str = "This is your only profile, so it can't be deleted.";
    pub const TOO_MANY: &str = "You have as many profiles as Lantern Audio keeps (100). Delete one first.";
    pub const FULL_FOR_RESTORE: &str =
        "You already have 100 profiles, the most Lantern Audio keeps. Delete some, then restore again.";
    pub const SNAPSHOT_NAME_EMPTY: &str = "Give the snapshot a name.";
    pub const SNAPSHOT_NAME_TAKEN: &str = "This profile already has a snapshot with that name.";
    pub const SNAPSHOT_NAME_KEPT: &str = "Lantern Audio uses that name itself. Pick another one.";
    pub const SNAPSHOT_GONE: &str = "That snapshot isn't there any more.";
    pub const SNAPSHOT_EMPTY: &str = "There's nothing to save yet. Plug in your Beacn device first.";
    pub const TOO_MANY_SNAPSHOTS: &str = "This profile has as many snapshots as it can keep (20). Delete one first.";
    pub const TOO_MANY_IN_ALL: &str = "You have as many snapshots as Lantern Audio keeps (100). Delete some first.";
    pub const NOT_A_BACKUP: &str = "That file isn't a Lantern Audio profile backup.";
    pub const UNREADABLE: &str = "Lantern Audio couldn't open that file.";
    pub const TOO_BIG: &str = "That file is too big to be a Lantern Audio profile backup.";
    pub const NOT_WRITTEN: &str = "Lantern Audio couldn't save the file there. Try another folder.";
}

/// What a restore did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restored {
    /// Profiles added from the backup.
    pub added: usize,
    /// Profiles in the backup that didn't fit, because the list was full.
    pub left_out: usize,
    /// Snapshots of the added profiles that didn't fit.
    pub snapshots_left_out: usize,
}

/// All profiles and which one is active.
#[derive(Debug, Clone)]
pub struct ProfileStore {
    /// Where they're saved; `None` keeps them in memory only (demo mode
    /// and tests).
    path: Option<PathBuf>,
    profiles: Vec<Profile>,
    active: usize,
    dirty: bool,
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self::in_memory(&[FIRST_PROFILE])
    }
}

/// `~/.config/lantern-audio/profiles.json`, beside the app's settings.
pub fn profiles_path() -> Option<PathBuf> {
    crate::app_settings::settings_path().map(|p| p.with_file_name("profiles.json"))
}

/// Make a name safe to show and keep: no control characters, no invisible
/// or blank-looking characters (zero-width, text-direction, Hangul fillers
/// and the like, which could make a blank-looking name, a look-alike of
/// another profile, or text shown backwards; see `invisible_format`), no "�"
/// left at the end by the window cutting a character in half, single spaces,
/// trimmed. Too long or empty names are refused by the caller.
pub fn clean_name(raw: &str) -> String {
    // Cleaned until nothing changes, so a cleaned name always cleans to
    // itself (a profile is found by its cleaned name; see `position`).
    let mut s = clean_once(raw);
    for _ in 0..4 {
        let again = clean_once(&s);
        if again == s {
            break;
        }
        s = again;
    }
    s
}

fn clean_once(raw: &str) -> String {
    let spaced: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    // The window's length limit counts UTF-16 units, so a cut can leave half
    // of a character, which arrives here as U+FFFD.
    let spaced = spaced.trim_end().trim_end_matches('\u{FFFD}');
    // Looks at neighbours, so emoji and words that need a joiner keep it.
    let kept = crate::app_settings::drop_invisible(spaced);
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether this is the name of the snapshot Lantern takes by itself, however
/// it's written.
fn is_automatic(name: &str) -> bool {
    name.to_lowercase() == BEFORE_GOING_BACK.to_lowercase()
}

fn kind_from_code(code: &str) -> Option<DeviceKind> {
    DeviceKind::ALL.into_iter().find(|k| k.code() == code)
}

/// Can this setting be kept in a profile for this kind of device? Every
/// known setting is, mute, headphone volume and phantom power included
/// (the project owner's choice, Dec 16 2026). src/hub.rs raises headphones gently and
/// asks before a profile turns phantom power on.
///
/// Driverless mode on the Studio's second port isn't kept: it changes how
/// the port shows up on the other computer, not how anything sounds, so a
/// profile switch must never flip it.
pub fn keepable(kind: DeviceKind, key: &str) -> bool {
    spec_for(kind, key).is_some() && !crate::beacn_model::SHOW_ONLY.contains(&key) && key != "studio.driverless"
}

/// Read one profile from JSON, keeping only known settings with valid
/// values. A profile with no usable name gives `None`.
fn profile_from_json(v: &Value) -> Option<Profile> {
    let name = clean_name(v.get("name")?.as_str()?);
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return None;
    }
    let mut p = Profile::new(&name);
    p.kinds = kinds_from_json(v);
    for snap in v.get("snapshots").and_then(Value::as_array).into_iter().flatten() {
        let Some(name) = snap.get("name").and_then(Value::as_str).map(clean_name) else { continue };
        let kinds = kinds_from_json(snap);
        if name.is_empty() || name.chars().count() > MAX_NAME || kinds.is_empty() || p.snapshot(&name).is_some() || p.snapshots.len() > MAX_SNAPSHOTS {
            continue;
        }
        p.snapshots.push(Snapshot { name, made: snap.get("made").and_then(Value::as_u64).unwrap_or(0), kinds });
    }
    Some(p)
}

/// The settings in a profile's or a snapshot's JSON: known ones, in range.
fn kinds_from_json(v: &Value) -> Kinds {
    let mut out = Kinds::new();
    for (code, values) in v.get("settings").and_then(Value::as_object).into_iter().flatten() {
        let Some(kind) = kind_from_code(code) else { continue };
        let Some(values) = values.as_object() else { continue };
        let mut kept = BTreeMap::new();
        for (key, x) in values {
            if !keepable(kind, key) {
                continue;
            }
            let Some(x) = x.as_f64() else { continue };
            if let Some(Ok(ok)) = spec_for(kind, key).map(|s| s.validate(x)) {
                kept.insert(key.clone(), ok);
            }
        }
        if !kept.is_empty() {
            out.insert(code.clone(), kept);
        }
    }
    out
}

fn kinds_to_json(kinds: &Kinds) -> Value {
    let mut out = Map::new();
    for (code, values) in kinds {
        let m: Map<String, Value> = values.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        out.insert(code.clone(), Value::Object(m));
    }
    Value::Object(out)
}

fn profile_to_json(p: &Profile) -> Value {
    let mut j = json!({ "name": p.name, "settings": kinds_to_json(&p.kinds) });
    if !p.snapshots.is_empty() {
        let list = p.snapshots.iter().map(|s| json!({ "name": s.name, "made": s.made, "settings": kinds_to_json(&s.kinds) }));
        j["snapshots"] = Value::Array(list.collect());
    }
    j
}

/// Read a JSON file no bigger than [`MAX_FILE_BYTES`].
fn read_json(path: &Path) -> Result<Value, &'static str> {
    let meta = std::fs::metadata(path).map_err(|_| msg::UNREADABLE)?;
    if !meta.is_file() {
        return Err(msg::UNREADABLE);
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(msg::TOO_BIG);
    }
    let text = std::fs::read_to_string(path).map_err(|_| msg::UNREADABLE)?;
    serde_json::from_str(&text).map_err(|_| msg::NOT_A_BACKUP)
}

/// Write a file all at once: to a temporary file beside it, then renamed
/// over the old one, so a crash never leaves half a file.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.saving"));
    // A new file every time, never one left there before: in a folder others
    // can write to, a link left at that name must not lead the write to
    // another of the person's files.
    use std::io::Write;
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    f.write_all(text.as_bytes()).and_then(|()| f.sync_all()).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    drop(f);
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

impl ProfileStore {
    /// Profiles kept in memory only, with these names, the first active.
    pub fn in_memory(names: &[&str]) -> Self {
        let mut profiles: Vec<Profile> = names.iter().map(|n| Profile::new(n)).collect();
        if profiles.is_empty() {
            profiles.push(Profile::new(FIRST_PROFILE));
        }
        Self { path: None, profiles, active: 0, dirty: false }
    }

    /// Load the profiles file. A missing or broken file gives one empty
    /// profile; a broken one is kept beside it as `profiles.json.broken`
    /// so nothing is lost.
    pub fn load(path: PathBuf) -> Self {
        let mut s = Self { path: Some(path.clone()), ..Self::in_memory(&[]) };
        if !path.exists() {
            return s;
        }
        let parsed = read_json(&path).ok().and_then(|v| {
            let list = v.get("profiles")?.as_array()?;
            let active = v.get("active").and_then(Value::as_str).map(str::to_string);
            Some((list.iter().filter_map(profile_from_json).collect::<Vec<_>>(), active))
        });
        match parsed {
            Some((list, active)) if !list.is_empty() => {
                let mut seen = vec![];
                s.profiles = list
                    .into_iter()
                    .filter(|p| {
                        let fresh = !seen.contains(&p.name.to_lowercase());
                        seen.push(p.name.to_lowercase());
                        fresh
                    })
                    .take(MAX_PROFILES)
                    .collect();
                s.active = active.and_then(|a| s.position(&a)).unwrap_or(0);
            }
            _ => {
                log::warn!("the profiles file couldn't be read; starting with a fresh one and keeping the old one beside it");
                let _ = std::fs::rename(&path, path.with_extension("json.broken"));
            }
        }
        s
    }

    pub fn names(&self) -> Vec<String> {
        self.profiles.iter().map(|p| p.name.clone()).collect()
    }

    pub fn active(&self) -> &Profile {
        &self.profiles[self.active]
    }

    pub fn active_name(&self) -> &str {
        &self.active().name
    }

    fn position(&self, name: &str) -> Option<usize> {
        // Kept names are already clean; cleaning the asked-for name too means
        // a look-alike with hidden characters counts as the same name.
        let name = clean_name(name).to_lowercase();
        self.profiles.iter().position(|p| p.name.to_lowercase() == name)
    }

    fn check_new_name(&self, raw: &str, except: Option<usize>) -> Result<String, &'static str> {
        let name = clean_name(raw);
        if name.is_empty() {
            return Err(msg::NAME_EMPTY);
        }
        if name.chars().count() > MAX_NAME {
            return Err(msg::NAME_LONG);
        }
        match self.position(&name) {
            Some(i) if Some(i) != except => Err(msg::NAME_TAKEN),
            _ => Ok(name),
        }
    }

    /// Make the named profile the active one. Returns it, so its settings
    /// can be put on the devices.
    pub fn switch(&mut self, name: &str) -> Result<&Profile, &'static str> {
        let i = self.position(name).ok_or(msg::NO_SUCH)?;
        if i != self.active {
            self.active = i;
            self.dirty = true;
        }
        Ok(&self.profiles[i])
    }

    /// A new profile, starting as a copy of the active one, and made active
    /// (so nothing changes on the devices). Returns its name.
    pub fn create(&mut self, raw: &str) -> Result<String, &'static str> {
        if self.profiles.len() >= MAX_PROFILES {
            return Err(msg::TOO_MANY);
        }
        let name = self.check_new_name(raw, None)?;
        let mut p = self.active().clone();
        p.name = name.clone();
        // Snapshots are the old profile's own story.
        p.snapshots.clear();
        self.profiles.push(p);
        self.active = self.profiles.len() - 1;
        self.dirty = true;
        Ok(name)
    }

    pub fn rename(&mut self, old: &str, raw: &str) -> Result<String, &'static str> {
        let i = self.position(old).ok_or(msg::NO_SUCH)?;
        let name = self.check_new_name(raw, Some(i))?;
        self.profiles[i].name = name.clone();
        self.dirty = true;
        Ok(name)
    }

    /// Delete a profile. If it was active, the first one left becomes
    /// active and is returned, so its settings can be put on the devices.
    pub fn delete(&mut self, name: &str) -> Result<Option<&Profile>, &'static str> {
        let i = self.position(name).ok_or(msg::NO_SUCH)?;
        if self.profiles.len() == 1 {
            return Err(msg::LAST_ONE);
        }
        self.profiles.remove(i);
        self.dirty = true;
        if i == self.active {
            self.active = 0;
            Ok(Some(&self.profiles[0]))
        } else {
            if i < self.active {
                self.active -= 1;
            }
            Ok(None)
        }
    }

    /// Remember a setting in the active profile. Unknown settings and
    /// invalid values are ignored; every known setting is kept, mute
    /// included (see [`keepable`]).
    pub fn record(&mut self, kind: DeviceKind, key: &str, value: f64) {
        if !keepable(kind, key) {
            return;
        }
        let Some(Ok(v)) = spec_for(kind, key).map(|s| s.validate(value)) else { return };
        let slot = self.profiles[self.active].kinds.entry(kind.code().to_string()).or_default();
        if slot.get(key) != Some(&v) {
            slot.insert(key.to_string(), v);
            self.dirty = true;
        }
    }

    // ---- Snapshots of the active profile ----

    /// Keep the active profile's settings as they are now, under a name.
    pub fn take_snapshot(&mut self, raw: &str, now: u64) -> Result<String, &'static str> {
        let name = clean_name(raw);
        if name.is_empty() {
            return Err(msg::SNAPSHOT_NAME_EMPTY);
        }
        if name.chars().count() > MAX_NAME {
            return Err(msg::NAME_LONG);
        }
        let all: usize = self.profiles.iter().map(|p| p.snapshots.len()).sum();
        let p = &mut self.profiles[self.active];
        if p.kinds.is_empty() {
            return Err(msg::SNAPSHOT_EMPTY);
        }
        if p.snapshot(&name).is_some() {
            return Err(msg::SNAPSHOT_NAME_TAKEN);
        }
        if is_automatic(&name) {
            return Err(msg::SNAPSHOT_NAME_KEPT);
        }
        if p.snapshots.iter().filter(|s| !is_automatic(&s.name)).count() >= MAX_SNAPSHOTS {
            return Err(msg::TOO_MANY_SNAPSHOTS);
        }
        if all >= MAX_ALL_SNAPSHOTS {
            return Err(msg::TOO_MANY_IN_ALL);
        }
        p.snapshots.push(Snapshot { name: name.clone(), made: now, kinds: p.kinds.clone() });
        self.dirty = true;
        Ok(name)
    }

    /// Put a snapshot's settings back into the active profile, and return
    /// it so they can go on the devices. What was there is kept first, as
    /// [`BEFORE_GOING_BACK`]. A kind of device the snapshot has nothing for
    /// keeps its settings.
    pub fn go_back(&mut self, name: &str, now: u64) -> Result<&Profile, &'static str> {
        let p = &mut self.profiles[self.active];
        let kinds = p.snapshots[p.snapshot(name).ok_or(msg::SNAPSHOT_GONE)?].kinds.clone();
        p.snapshots.retain(|s| !is_automatic(&s.name));
        p.snapshots.push(Snapshot { name: BEFORE_GOING_BACK.into(), made: now, kinds: p.kinds.clone() });
        p.kinds.extend(kinds);
        self.dirty = true;
        Ok(p)
    }

    pub fn delete_snapshot(&mut self, name: &str) -> Result<(), &'static str> {
        let p = &mut self.profiles[self.active];
        let i = p.snapshot(name).ok_or(msg::SNAPSHOT_GONE)?;
        p.snapshots.remove(i);
        self.dirty = true;
        Ok(())
    }

    #[cfg(test)]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn to_json(&self) -> Value {
        json!({
            "kind": BACKUP_KIND,
            "version": VERSION,
            "active": self.active_name(),
            "profiles": self.profiles.iter().map(profile_to_json).collect::<Vec<_>>(),
        })
    }

    /// Save to the profiles file if anything changed. In-memory stores just
    /// forget they changed.
    pub fn save(&mut self) -> std::io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(path) = &self.path {
            let text = serde_json::to_string_pretty(&self.to_json()).unwrap_or_default();
            write_whole(path, &text)?;
        }
        self.dirty = false;
        Ok(())
    }

    /// Write every profile to one backup file.
    pub fn backup(&self, to: &Path) -> Result<usize, &'static str> {
        let text = serde_json::to_string_pretty(&self.to_json()).unwrap_or_default();
        write_whole(to, &text).map_err(|_| msg::NOT_WRITTEN)?;
        Ok(self.profiles.len())
    }

    /// Add the profiles from a backup file. Nothing is replaced: a profile
    /// whose name is taken comes back as "Name (2)". The active profile
    /// stays the same. Returns how many were added, and how many were left
    /// out because the list was full.
    pub fn restore(&mut self, from: &Path) -> Result<Restored, &'static str> {
        let v = read_json(from)?;
        if v.get("kind").and_then(Value::as_str) != Some(BACKUP_KIND) {
            return Err(msg::NOT_A_BACKUP);
        }
        let list = v.get("profiles").and_then(Value::as_array).ok_or(msg::NOT_A_BACKUP)?;
        let (mut added, mut left_out, mut snapshots_left_out) = (0, 0, 0);
        for mut p in list.iter().filter_map(profile_from_json) {
            if self.profiles.len() >= MAX_PROFILES {
                left_out += 1;
                continue;
            }
            if self.position(&p.name).is_some() {
                // "Name (2)": cut the name so the whole fits, and clean it
                // again (the cut can leave a space or half an emoji).
                let numbered = |n: usize| {
                    let tail = format!(" ({n})");
                    let base: String = p.name.chars().take(MAX_NAME.saturating_sub(tail.chars().count())).collect();
                    clean_name(&format!("{}{tail}", clean_name(&base)))
                };
                match (2..=MAX_PROFILES + 1).map(numbered).find(|n| self.position(n).is_none()) {
                    Some(n) => p.name = n,
                    None => {
                        left_out += 1;
                        continue;
                    }
                }
            }
            // Snapshots come along while there's room for them.
            let have: usize = self.profiles.iter().map(|p| p.snapshots.len()).sum();
            let room = MAX_ALL_SNAPSHOTS.saturating_sub(have);
            snapshots_left_out += p.snapshots.len().saturating_sub(room);
            p.snapshots.truncate(room);
            self.profiles.push(p);
            added += 1;
        }
        if added == 0 && list.is_empty() {
            return Err(msg::NOT_A_BACKUP);
        }
        if added == 0 && left_out > 0 {
            return Err(msg::FULL_FOR_RESTORE);
        }
        self.dirty |= added > 0;
        Ok(Restored { added, left_out, snapshots_left_out })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-profiles-{}-{}", std::process::id(), rand_suffix()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn rand_suffix() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        N.fetch_add(1, Ordering::SeqCst)
    }

    #[test]
    fn a_fresh_store_has_one_profile() {
        let d = tmp();
        let s = ProfileStore::load(d.join("profiles.json"));
        assert_eq!(s.names(), vec![FIRST_PROFILE]);
        assert!(!s.active().has_kind(DeviceKind::Mic));
    }

    #[test]
    fn changes_go_into_the_active_profile_and_survive_a_restart() {
        let d = tmp();
        let path = d.join("profiles.json");
        let mut s = ProfileStore::load(path.clone());
        s.record(DeviceKind::Mic, "mic.gain", 14.0);
        s.record(DeviceKind::Mix, "display.brightness", 50.0);
        s.create("Game night").unwrap();
        s.record(DeviceKind::Mic, "mic.gain", 9.0);
        s.save().unwrap();
        assert!(!s.is_dirty());

        let mut again = ProfileStore::load(path);
        assert_eq!(again.names(), vec![FIRST_PROFILE, "Game night"]);
        assert_eq!(again.active_name(), "Game night");
        assert_eq!(again.active().values(DeviceKind::Mic), vec![("mic.gain".into(), 9.0)]);
        let first = again.switch(FIRST_PROFILE).unwrap();
        assert_eq!(first.values(DeviceKind::Mic), vec![("mic.gain".into(), 14.0)]);
    }

    #[test]
    fn bad_values_are_never_kept() {
        let mut s = ProfileStore::default();
        s.record(DeviceKind::Mic, "mic.gain", 500.0);
        s.record(DeviceKind::Mic, "no.such", 1.0);
        s.record(DeviceKind::Mic, "mic.gain", f64::NAN);
        assert!(!s.active().has_kind(DeviceKind::Mic));
        assert!(!s.is_dirty());
    }

    #[test]
    fn mute_headphone_volume_and_phantom_power_are_kept() {
        let mut s = ProfileStore::default();
        s.record(DeviceKind::Mic, "mic.mute", 1.0);
        s.record(DeviceKind::Mic, "headphones.level", -12.0);
        s.record(DeviceKind::Studio, "studio.phantom", 1.0);
        let keys: Vec<String> = s.active().values(DeviceKind::Mic).into_iter().map(|(k, _)| k).collect();
        assert!(keys.contains(&"mic.mute".to_string()) && keys.contains(&"headphones.level".to_string()), "{keys:?}");
        assert_eq!(s.active().values(DeviceKind::Studio), vec![("studio.phantom".into(), 1.0)]);
    }

    #[test]
    fn a_snapshot_stays_as_it_was_and_going_back_loses_nothing() {
        let d = tmp();
        let path = d.join("profiles.json");
        let mut s = ProfileStore::load(path.clone());
        assert_eq!(s.take_snapshot("Empty", 1), Err(msg::SNAPSHOT_EMPTY));
        s.record(DeviceKind::Mic, "mic.gain", 10.0);
        assert_eq!(s.take_snapshot("  Good  sound ", 100), Ok("Good sound".into()));
        assert_eq!(s.take_snapshot("good SOUND", 100), Err(msg::SNAPSHOT_NAME_TAKEN));
        assert_eq!(s.take_snapshot(" ", 100), Err(msg::SNAPSHOT_NAME_EMPTY));
        assert_eq!(s.take_snapshot(&"x".repeat(41), 100), Err(msg::NAME_LONG));
        s.record(DeviceKind::Mic, "mic.gain", 17.0);
        s.record(DeviceKind::Studio, "mic.gain", 40.0);
        s.save().unwrap();

        let mut s = ProfileStore::load(path);
        assert_eq!(s.active().snapshots.len(), 1);
        let p = s.go_back("Good sound", 200).unwrap();
        assert_eq!(p.values(DeviceKind::Mic), vec![("mic.gain".into(), 10.0)]);
        assert_eq!(p.values(DeviceKind::Studio), vec![("mic.gain".into(), 40.0)], "a kind it has nothing for stays");
        let names: Vec<_> = p.snapshots.iter().map(|s| (s.name.as_str(), s.made)).collect();
        assert_eq!(names, vec![("Good sound", 100), (BEFORE_GOING_BACK, 200)]);
        // And forward again, from the snapshot made by itself.
        let p = s.go_back(BEFORE_GOING_BACK, 300).unwrap();
        assert_eq!(p.values(DeviceKind::Mic), vec![("mic.gain".into(), 17.0)]);
        assert_eq!(p.snapshots.len(), 2, "only one is made by itself");
        assert!(s.is_dirty());
        assert_eq!(s.go_back("Nope", 1), Err(msg::SNAPSHOT_GONE));
        // A new profile starts without the old one's snapshots.
        s.create("Copy").unwrap();
        assert!(s.active().snapshots.is_empty());
        s.switch(FIRST_PROFILE).unwrap();
        s.delete_snapshot("Good sound").unwrap();
        assert_eq!(s.delete_snapshot("Good sound"), Err(msg::SNAPSHOT_GONE));
    }

    #[test]
    fn the_automatic_snapshots_name_is_kept_for_it() {
        let mut s = ProfileStore::default();
        s.record(DeviceKind::Mic, "mic.gain", 10.0);
        assert_eq!(s.take_snapshot("before GOING back", 1), Err(msg::SNAPSHOT_NAME_KEPT));
    }

    #[test]
    fn a_restore_says_which_snapshots_didnt_fit() {
        let d = tmp();
        let file = d.join("backup.json");
        let mut s = ProfileStore::default();
        s.record(DeviceKind::Mic, "mic.gain", 10.0);
        for i in 0..5 {
            s.take_snapshot(&format!("S{i}"), 1).unwrap();
        }
        s.backup(&file).unwrap();
        let mut left = 0;
        while s.profiles.iter().map(|p| p.snapshots.len()).sum::<usize>() < MAX_ALL_SNAPSHOTS {
            left = s.restore(&file).unwrap().snapshots_left_out;
        }
        assert_eq!(left, 5 * s.profiles.len() - MAX_ALL_SNAPSHOTS);
        assert_eq!(s.restore(&file).unwrap(), Restored { added: 1, left_out: 0, snapshots_left_out: 5 });
    }

    #[test]
    fn snapshots_have_limits_and_bad_ones_are_left_out() {
        let mut s = ProfileStore::default();
        s.record(DeviceKind::Mic, "mic.gain", 10.0);
        for i in 0..MAX_SNAPSHOTS {
            s.take_snapshot(&format!("S{i}"), 1).unwrap();
        }
        assert_eq!(s.take_snapshot("One more", 1), Err(msg::TOO_MANY_SNAPSHOTS));
        s.go_back("S3", 2).unwrap();
        assert_eq!(s.active().snapshots.len(), MAX_SNAPSHOTS + 1, "going back always works");
        let back = profile_from_json(&profile_to_json(s.active())).unwrap();
        assert_eq!(&back, s.active(), "nothing is lost on the way through a file");
        for n in 0..4 {
            s.create(&format!("P{n}")).unwrap();
            for i in 0..MAX_SNAPSHOTS {
                if s.take_snapshot(&format!("S{i}"), 1).is_err() {
                    break;
                }
            }
        }
        assert_eq!(s.take_snapshot("Last", 1), Err(msg::TOO_MANY_IN_ALL));

        let j = json!({ "name": "A", "settings": {}, "snapshots": [
            { "name": "ok", "made": 5, "settings": { "mic": { "mic.gain": 9.0, "mic.nope": 1.0, "gate.ratio": 9999.0 } } },
            { "name": "OK", "settings": { "mic": { "mic.gain": 9.0 } } },
            { "name": "", "settings": { "mic": { "mic.gain": 9.0 } } },
            { "name": "nothing in it", "settings": { "mic": { "mic.gain": 900.0 } } },
            { "name": 7 }, 3, null
        ] });
        let p = profile_from_json(&j).unwrap();
        assert_eq!(p.snapshots.len(), 1);
        assert_eq!(p.snapshots[0].kinds["mic"].len(), 1);
    }

    #[test]
    fn a_full_list_still_fits_the_file_limit() {
        let mut full = Kinds::new();
        for kind in DeviceKind::ALL {
            let all = crate::schema::specs_for(kind).iter().map(|s| (s.key.to_string(), -12345.6789)).collect();
            full.insert(kind.code().into(), all);
        }
        let snap = Snapshot { name: "x".repeat(MAX_NAME), made: u64::MAX, kinds: full.clone() };
        let p = Profile { name: "x".repeat(MAX_NAME), kinds: full, snapshots: vec![snap] };
        let one = serde_json::to_string_pretty(&json!([[profile_to_json(&p)]])).unwrap().len() as u64;
        // `one` holds one profile and one snapshot, and there are at most as
        // many snapshots as profiles.
        assert_eq!(MAX_ALL_SNAPSHOTS, MAX_PROFILES);
        assert!(one * MAX_PROFILES as u64 + 100_000 < MAX_FILE_BYTES, "{one} bytes each");
    }

    #[test]
    fn view_choices_are_put_back_first() {
        let mut s = ProfileStore::default();
        s.record(DeviceKind::Mic, "eq.band1.gain", 3.0);
        s.record(DeviceKind::Mic, "compressor.mode", 1.0);
        s.record(DeviceKind::Mic, "eq.mode", 1.0);
        let keys: Vec<String> = s.active().values(DeviceKind::Mic).into_iter().map(|(k, _)| k).collect();
        assert!(keys[0].ends_with(".mode") && keys[1].ends_with(".mode"), "{keys:?}");
    }

    #[test]
    fn names_are_checked() {
        let mut s = ProfileStore::default();
        assert_eq!(s.create("   "), Err(msg::NAME_EMPTY));
        assert_eq!(s.create(&"x".repeat(41)), Err(msg::NAME_LONG));
        assert_eq!(s.create("my SETTINGS"), Err(msg::NAME_TAKEN));
        assert_eq!(s.create(" Late\n\tnight  show "), Ok("Late night show".into()));
        assert_eq!(s.rename("late night show", "Late Night Show"), Ok("Late Night Show".into()));
        assert_eq!(s.rename("Late Night Show", FIRST_PROFILE), Err(msg::NAME_TAKEN));
        assert_eq!(s.rename("gone", "x"), Err(msg::NO_SUCH));
    }

    #[test]
    fn a_new_profile_starts_as_a_copy_and_deleting_moves_on() {
        let mut s = ProfileStore::default();
        s.record(DeviceKind::Studio, "mic.gain", 10.0);
        s.create("Copy").unwrap();
        assert_eq!(s.active().values(DeviceKind::Studio), vec![("mic.gain".into(), 10.0)]);
        // Deleting the active one switches to the first and says so.
        let next = s.delete("Copy").unwrap().map(|p| p.name.clone());
        assert_eq!(next.as_deref(), Some(FIRST_PROFILE));
        assert_eq!(s.delete(FIRST_PROFILE), Err(msg::LAST_ONE));
        // Deleting one before the active one keeps the same one active.
        s.create("B").unwrap();
        s.create("C").unwrap();
        s.switch("C").unwrap();
        assert_eq!(s.delete("B"), Ok(None));
        assert_eq!(s.active_name(), "C");
    }

    #[test]
    fn there_is_a_limit_on_profiles() {
        let mut s = ProfileStore::default();
        for n in 1..MAX_PROFILES {
            s.create(&format!("P{n}")).unwrap();
        }
        assert_eq!(s.create("one more"), Err(msg::TOO_MANY));
    }

    #[test]
    fn restore_says_when_the_list_is_full() {
        let d = tmp();
        let file = d.join("backup.json");
        ProfileStore::in_memory(&["Other", "Two", "Three"]).backup(&file).unwrap();
        let mut s = ProfileStore::default();
        for n in 1..MAX_PROFILES {
            s.create(&format!("P{n}")).unwrap();
        }
        assert_eq!(s.restore(&file), Err(msg::FULL_FOR_RESTORE));
        assert_eq!(s.names().len(), MAX_PROFILES);
        // Room for one: one added, two left out.
        s.delete("P5").unwrap();
        assert_eq!(s.restore(&file), Ok(Restored { added: 1, left_out: 2, snapshots_left_out: 0 }));
        assert_eq!(s.names().len(), MAX_PROFILES);
    }

    /// A cleaned name always cleans to itself, so every kept profile can
    /// be picked, renamed and deleted (found by `position`).
    #[test]
    fn a_cleaned_name_cleans_to_itself() {
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        let tricky = [
            format!("Stream {family}"),
            "Stream \u{1F468}\u{200D}\u{FFFD}".to_string(),
            "Name\u{FFFD}\u{FFFD}".to_string(),
            "a \u{200D} b".to_string(),
            "x\u{FE0F}\u{FFFD}\u{200D}".to_string(),
            "\u{1F3F4}\u{E0067}\u{E0062}\u{FFFD}".to_string(),
        ];
        for raw in &tricky {
            let once = clean_name(raw);
            assert_eq!(clean_name(&once), once, "{raw:?}");
        }
        // The cut at the window's limit can land just after a joiner.
        let mut s = ProfileStore::default();
        let cut: String = format!("{}{family}", "y".repeat(MAX_NAME - 3)).chars().take(MAX_NAME).collect();
        let made = s.create(&format!("{cut}\u{FFFD}")).unwrap();
        assert!(s.position(&made).is_some(), "the new profile can be found again");
    }

    #[test]
    fn restored_copies_with_long_names_keep_a_clean_name_within_the_limit() {
        let d = tmp();
        let file = d.join("backup.json");
        // A space where the cut falls, and an emoji where it falls.
        let spaced = format!("{} tail end", "a".repeat(MAX_NAME - 9));
        let emoji = format!("{}\u{1F468}\u{200D}\u{1F469}", "b".repeat(MAX_NAME - 6));
        ProfileStore::in_memory(&[spaced.as_str(), emoji.as_str()]).backup(&file).unwrap();
        let mut s = ProfileStore::in_memory(&[spaced.as_str(), emoji.as_str()]);
        for _ in 0..3 {
            s.restore(&file).unwrap();
        }
        for n in s.names() {
            assert!(n.chars().count() <= MAX_NAME, "{n:?}");
            assert_eq!(clean_name(&n), n, "{n:?}");
            assert!(!n.contains("  "), "{n:?}");
            assert!(s.position(&n).is_some(), "{n:?}");
        }
    }

    #[test]
    fn a_name_of_exactly_the_limit_is_fine() {
        let mut s = ProfileStore::default();
        assert!(s.create(&"x".repeat(MAX_NAME)).is_ok());
        assert!(msg::NAME_LONG.contains(&MAX_NAME.to_string()));
    }

    #[test]
    fn backup_and_restore_bring_every_profile_back_without_replacing_any() {
        let d = tmp();
        let mut a = ProfileStore::default();
        a.record(DeviceKind::Mic, "mic.gain", 13.0);
        a.create("Stream").unwrap();
        a.record(DeviceKind::Mic, "light.mode", 2.0);
        let file = d.join("backup.json");
        assert_eq!(a.backup(&file), Ok(2));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("serial"), "backups hold no serial numbers");

        let mut b = ProfileStore::in_memory(&["Stream"]);
        assert_eq!(b.restore(&file), Ok(Restored { added: 2, left_out: 0, snapshots_left_out: 0 }));
        assert_eq!(b.names(), vec!["Stream", FIRST_PROFILE, "Stream (2)"]);
        assert_eq!(b.active_name(), "Stream", "restoring doesn't switch profiles");
        b.switch("Stream (2)").unwrap();
        assert_eq!(b.active().values(DeviceKind::Mic).len(), 2);
    }

    #[test]
    fn wrong_or_hostile_backup_files_are_turned_down_or_cleaned() {
        let d = tmp();
        let mut s = ProfileStore::default();
        assert_eq!(s.restore(&d.join("missing.json")), Err(msg::UNREADABLE));
        assert_eq!(s.restore(&d), Err(msg::UNREADABLE), "a folder isn't a file");

        let junk = d.join("junk.json");
        std::fs::write(&junk, "not json").unwrap();
        assert_eq!(s.restore(&junk), Err(msg::NOT_A_BACKUP));
        std::fs::write(&junk, r#"{"profiles":[{"name":"x"}]}"#).unwrap();
        assert_eq!(s.restore(&junk), Err(msg::NOT_A_BACKUP), "it must say what it is");

        let big = d.join("big.json");
        std::fs::write(&big, vec![b' '; (MAX_FILE_BYTES + 1) as usize]).unwrap();
        assert_eq!(s.restore(&big), Err(msg::TOO_BIG));

        // Out-of-range values, unknown settings, bad kinds and bad names are
        // dropped; what's left is used.
        let hostile = d.join("hostile.json");
        std::fs::write(
            &hostile,
            serde_json::to_string(&json!({
                "kind": BACKUP_KIND,
                "profiles": [
                    {"name": "Fine\u{7}", "settings": {
                        "mic": {"mic.gain": 10, "mic.mute": 1, "light.color1": 99999999, "firmware.update": 1, "eq.band1.gain": "loud"},
                        "toaster": {"mic.gain": 1}
                    }},
                    {"name": "", "settings": {}},
                    {"name": "y".repeat(500)},
                    {"settings": {}},
                    "not an object"
                ]
            }))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(s.restore(&hostile), Ok(Restored { added: 1, left_out: 0, snapshots_left_out: 0 }));
        s.switch("Fine").unwrap();
        assert_eq!(s.active().values(DeviceKind::Mic), vec![("mic.gain".into(), 10.0), ("mic.mute".into(), 1.0)]);
        assert_eq!(s.active().kinds.len(), 1);
    }

    #[test]
    fn a_broken_profiles_file_is_kept_aside_not_lost() {
        let d = tmp();
        let path = d.join("profiles.json");
        std::fs::write(&path, "{ half a file").unwrap();
        let s = ProfileStore::load(path.clone());
        assert_eq!(s.names(), vec![FIRST_PROFILE]);
        assert_eq!(std::fs::read_to_string(path.with_extension("json.broken")).unwrap(), "{ half a file");
    }

    #[test]
    fn duplicate_names_in_the_file_keep_the_first() {
        let d = tmp();
        let path = d.join("profiles.json");
        std::fs::write(&path, r#"{"kind":"lantern-audio-profiles","active":"b","profiles":[{"name":"A"},{"name":"a"},{"name":"B"}]}"#)
            .unwrap();
        let s = ProfileStore::load(path);
        assert_eq!(s.names(), vec!["A", "B"]);
        assert_eq!(s.active_name(), "B");
    }

    #[test]
    fn invisible_and_text_direction_characters_are_dropped_from_names() {
        let mut s = ProfileStore::default();
        // Names made only of invisible characters end up empty.
        for raw in [
            "\u{200B}",
            "\u{202E}",
            "\u{FEFF}\u{2066}",
            " \u{061C} \u{200F} ",
            "\u{3164}",
            "\u{2800}\u{2800}",
            "\u{00AD} \u{115F}\u{1160} \u{FFA0}",
            "\u{034F}\u{17B4}\u{17B5}\u{180B}\u{180C}\u{180D}\u{180E}\u{180F}",
        ] {
            assert_eq!(s.create(raw), Err(msg::NAME_EMPTY), "{raw:?}");
        }
        assert_eq!(s.active_name(), FIRST_PROFILE, "a blank-looking profile never became active");
        s.create("Stream").unwrap();
        // A look-alike with a hidden character is the same name.
        assert_eq!(s.create("Str\u{200B}eam"), Err(msg::NAME_TAKEN));
        assert_eq!(s.rename(FIRST_PROFILE, "STREAM\u{2060}"), Err(msg::NAME_TAKEN));
        // No right-to-left override to show the name backwards.
        assert_eq!(s.create("a\u{202E}evil"), Ok("aevil".into()));
        assert_eq!(clean_name("x\u{200C}y\u{200D}z"), "xyz");
        assert_eq!(s.create("Stre\u{00AD}am\u{3164}"), Err(msg::NAME_TAKEN));
        assert_eq!(clean_name("Game \u{1F3AE}\u{FE0F}"), "Game \u{1F3AE}\u{FE0F}", "emoji keep their selector");
    }

    #[test]
    fn half_a_character_cut_by_the_window_is_dropped() {
        // A name cut in the middle of an emoji arrives ending in U+FFFD.
        assert_eq!(clean_name("Late show \u{FFFD}"), "Late show");
        assert_eq!(clean_name("Late show\u{FFFD}"), "Late show");
        assert_eq!(clean_name("\u{FFFD}"), "");
        let mut s = ProfileStore::default();
        assert_eq!(s.create("Mine\u{FFFD}"), Ok("Mine".into()));
    }

    #[test]
    fn a_backup_cant_add_invisible_or_look_alike_names() {
        let d = tmp();
        let mut s = ProfileStore::in_memory(&["Stream"]);
        let file = d.join("lookalikes.json");
        std::fs::write(
            &file,
            serde_json::to_string(&json!({
                "kind": BACKUP_KIND,
                "profiles": [
                    {"name": "\u{200B}"},
                    {"name": "\u{202E}\u{202C}"},
                    {"name": "Str\u{200B}eam"},
                    {"name": "Ni\u{202E}ght"}
                ]
            }))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(s.restore(&file), Ok(Restored { added: 2, left_out: 0, snapshots_left_out: 0 }));
        assert_eq!(s.names(), vec!["Stream", "Stream (2)", "Night"]);
    }

    #[test]
    fn saving_never_leaves_half_a_file() {
        let d = tmp();
        let path = d.join("profiles.json");
        let mut s = ProfileStore::load(path.clone());
        s.record(DeviceKind::Mic, "mic.gain", 11.0);
        s.save().unwrap();
        let leftovers: Vec<_> = std::fs::read_dir(&d).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
        assert_eq!(leftovers, vec![std::ffi::OsString::from("profiles.json")]);
    }

    #[test]
    fn a_backup_never_writes_through_a_link_left_in_the_folder() {
        let d = tmp();
        let victim = d.join("victim.txt");
        std::fs::write(&victim, "mine").unwrap();
        let to = d.join("backup.json");
        std::os::unix::fs::symlink(&victim, d.join(".backup.json.saving")).unwrap();
        let mut s = ProfileStore::load(d.join("profiles.json"));
        s.record(DeviceKind::Mic, "mic.gain", 11.0);
        s.backup(&to).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "mine", "the other file is left alone");
        assert!(std::fs::read_to_string(&to).unwrap().contains("mic.gain"));
    }
}

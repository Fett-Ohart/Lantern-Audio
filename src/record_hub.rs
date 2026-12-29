// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The Recording page's side of things: recording channels into files, the
//! instant replay (both in src/recorder.rs), and the sound buttons.
//!
//! Recording and the replay are off until the person turns them on, and off
//! again the next time Lantern Audio starts. Everything stays in their own
//! Music folder; nothing is sent anywhere.
//!
//! A sound button plays a file of the person's with `pw-play`, the player
//! that comes with PipeWire, into one of the mixer's channels, so its
//! faders and mutes work on it like on anything else.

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
        /// It's recording, and for how long (seconds).
        #[qproperty(bool, recording)]
        #[qproperty(i32, seconds)]
        /// The replay is on, and how many seconds it holds by now.
        #[qproperty(bool, replaying)]
        #[qproperty(i32, held)]
        /// The folder of the newest recording, to show and as an
        /// address to open ("" when there's none yet).
        #[qproperty(QString, folder)]
        #[qproperty(QString, folder_url)]
        /// The same for the newest saved replay: saving one during a
        /// recording doesn't hide where the recording goes.
        #[qproperty(QString, replay_folder)]
        #[qproperty(QString, replay_url)]
        /// What's picked to record: one letter each for Your mix, Mic to
        /// Extra 2, and the Stream mix.
        #[qproperty(QString, picks)]
        /// The sound buttons: [{name, db, missing}], an empty name for one
        /// with nothing on it.
        #[qproperty(QString, pads_json)]
        /// Which of them play now, one letter each.
        #[qproperty(QString, playing)]
        /// The mixer's channel they play in.
        #[qproperty(i32, pads_channel)]
        /// What went wrong, in plain words (empty if nothing).
        #[qproperty(QString, problem)]
        type Recording = super::RecordingRust;

        /// Record these: a JSON list of {id, name}, with the ids in `picks`'
        /// order. `mic` is the mixer's mic (a node name) and `when` the time
        /// for the folder's name; `mutes` as for `set_mutes`.
        #[qinvokable]
        fn start(self: Pin<&mut Recording>, tracks: &QString, mic: &QString, when: &QString, mutes: i32) -> bool;

        #[qinvokable]
        fn stop(self: Pin<&mut Recording>);

        /// Keep the last `seconds` of "stream" or "you", or stop ("").
        #[qinvokable]
        fn keep_replay(self: Pin<&mut Recording>, mix: &QString, seconds: i32, mutes: i32);

        #[qinvokable]
        fn save_replay(self: Pin<&mut Recording>, when: &QString) -> bool;

        /// Another mic was picked in the mixer: a recording goes on with it,
        /// in the same file.
        #[qinvokable]
        fn use_mic(self: Pin<&mut Recording>, mic: &QString);

        /// The mixer's channels that are muted on the stream, one bit each:
        /// they're silent in their files too.
        #[qinvokable]
        fn set_mutes(self: Pin<&mut Recording>, mutes: i32);

        #[qinvokable]
        fn pick(self: Pin<&mut Recording>, which: i32, on: bool);

        /// Ask for a button's sound with the desktop's own file window.
        #[qinvokable]
        fn pick_sound(self: Pin<&mut Recording>, pad: i32) -> bool;

        /// Put a file (a path, or a dropped address) on a button.
        #[qinvokable]
        fn use_sound(self: Pin<&mut Recording>, pad: i32, file: &QString) -> bool;

        #[qinvokable]
        fn clear_sound(self: Pin<&mut Recording>, pad: i32);

        #[qinvokable]
        fn name_sound(self: Pin<&mut Recording>, pad: i32, name: &QString) -> bool;

        #[qinvokable]
        fn set_sound_db(self: Pin<&mut Recording>, pad: i32, db: f64);

        #[qinvokable]
        fn play_in(self: Pin<&mut Recording>, channel: i32);

        /// Play a button's sound, or stop it if it's playing.
        #[qinvokable]
        fn press(self: Pin<&mut Recording>, pad: i32) -> bool;

        #[qinvokable]
        fn stop_sounds(self: Pin<&mut Recording>);

        /// The window calls this a few times a second while a sound plays.
        #[qinvokable]
        fn look(self: Pin<&mut Recording>);

        /// Lantern Audio is closing: finish the files.
        #[qinvokable]
        fn finish(self: Pin<&mut Recording>);
    }

    impl cxx_qt::Threading for Recording {}
}

use crate::pw_config::{self, CHANNELS};
use crate::recorder::{self, Job, News, What};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;

pub const PADS: usize = 8;
/// How loud a sound is played (dB): it starts well under full.
const DB_RANGE: (f64, f64) = (-40.0, 0.0);
const DB: f64 = -12.0;
/// What `pw-play` can usually read.
const KINDS: [&str; 7] = ["wav", "flac", "ogg", "oga", "opus", "mp3", "aiff"];

const NOT_A_SOUND: &str = "That isn't a sound file Lantern Audio can play. Try a WAV, MP3, OGG or FLAC file.";
const GONE: &str = "That button's file isn't there any more. Pick it again.";
const NO_PLAY: &str = "That sound wouldn't play. Try a WAV file.";
const NO_THREAD: &str = "The recorder couldn't start.";
const NOTHING: &str = "Pick at least one thing to record.";

#[derive(Debug, Clone, PartialEq)]
struct Pad {
    file: PathBuf,
    name: String,
    db: f64,
}

#[derive(Debug, Clone, PartialEq)]
struct Saved {
    pads: [Option<Pad>; PADS],
    /// The mixer's channel (2 = Chat to 8 = Extra 2).
    channel: usize,
    picks: String,
}

/// Every channel by itself, not the two mixes.
const PICKS: &str = "0111111110";

impl Default for Saved {
    fn default() -> Self {
        Saved { pads: Default::default(), channel: 8, picks: PICKS.into() }
    }
}

impl Saved {
    fn from_json(v: &Value) -> Self {
        let mut s = Saved::default();
        for (p, v) in s.pads.iter_mut().zip(v.get("pads").and_then(Value::as_array).into_iter().flatten()) {
            let file = v.get("file").and_then(Value::as_str).map(PathBuf::from).filter(|f| f.is_absolute() && is_sound(f));
            let name = v.get("name").and_then(Value::as_str).and_then(crate::sound_graph::clean_name);
            *p = file.map(|file| Pad { name: name.unwrap_or_else(|| name_for(&file)), db: v.get("db").and_then(Value::as_f64).unwrap_or(DB).clamp(DB_RANGE.0, DB_RANGE.1), file });
        }
        if let Some(c) = v.get("channel").and_then(Value::as_u64).filter(|c| (2..9).contains(c)) {
            s.channel = c as usize;
        }
        if let Some(p) = v.get("picks").and_then(Value::as_str).filter(|p| p.len() == 10 && p.bytes().all(|b| b == b'0' || b == b'1')) {
            s.picks = p.into();
        }
        s
    }
    fn to_json(&self) -> Value {
        json!({
            "pads": self.pads.iter().map(|p| p.as_ref().map_or(Value::Null, |p| json!({ "file": p.file.to_string_lossy(), "name": p.name, "db": p.db }))).collect::<Vec<_>>(),
            "channel": self.channel, "picks": self.picks,
        })
    }
    fn shown(&self) -> String {
        json!(self.pads.iter().map(|p| p.as_ref().map_or(json!({ "name": "", "db": DB, "missing": false }), |p| json!({ "name": p.name, "db": p.db, "missing": !p.file.is_file() }))).collect::<Vec<_>>()).to_string()
    }
}

const SILENT: &str = "There's no sound in that file, so its button stays quiet. Pick another one.";

/// Whether a .wav holds nothing but silence, like the recording of a channel
/// that had nothing playing. Only the first minutes are looked at.
fn only_silence(p: &Path) -> bool {
    use std::io::Read;
    let Ok(f) = std::fs::File::open(p) else { return false };
    let mut all = Vec::new();
    if f.take(32 << 20).read_to_end(&mut all).is_err() || !all.starts_with(b"RIFF") {
        return false;
    }
    let Some(at) = all.windows(4).position(|w| w == b"data") else { return false };
    all.get(at + 8..).is_some_and(|d| d.iter().all(|b| *b == 0))
}

fn is_sound(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| KINDS.contains(&e.to_lowercase().as_str()))
}

/// A button's name from its file's: "air_horn.wav" is "air horn".
fn name_for(p: &Path) -> String {
    let n: String = p.file_stem().map(|s| s.to_string_lossy().replace('_', " ")).unwrap_or_default().chars().filter(|c| !c.is_control()).take(24).collect();
    crate::sound_graph::clean_name(&n).unwrap_or_else(|| crate::lang::t("Sound"))
}

/// The player for one sound: into this channel, and nowhere else.
fn player(p: &Pad, channel: usize) -> Command {
    let volume = 10f64.powf(p.db.clamp(DB_RANGE.0, DB_RANGE.1) / 20.0);
    let mut c = Command::new("pw-play");
    // Where numbers have a decimal comma, older PipeWires (Mint 22's) read
    // "0.25" as 0 and the sound would play silently.
    c.env("LC_ALL", "C");
    c.arg("--target").arg(pw_config::channel_node(channel - 1)).arg("--volume").arg(format!("{volume:.4}"));
    // Its own name keeps it off the list of apps; no volume or place
    // remembered from before.
    c.arg("-P").arg("{ node.name = \"lantern_audio.sounds\" application.name = \"Lantern Audio\" media.name = \"Sound button\" node.dont-fallback = true state.restore-props = false state.restore-target = false }");
    c.arg(&p.file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

/// A time as the window writes it, for a name: digits, spaces and dashes.
fn when_ok(s: &str) -> Option<&str> {
    (!s.is_empty() && s.len() <= 30 && s.bytes().all(|b| b.is_ascii_digit() || b == b' ' || b == b'-')).then_some(s)
}

/// "file:///..." for the desktop to open.
fn address(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(b) { s.push(*b as char) } else { s.push_str(&format!("%{b:02X}")) }
    }
    s
}

/// What to record, from the page's list.
fn tracks(list: &str, mic: &str) -> Vec<What> {
    let v: Value = serde_json::from_str(list).unwrap_or_default();
    let mut out = Vec::new();
    for t in v.as_array().into_iter().flatten() {
        let (Some(id), Some(name)) = (t["id"].as_u64().map(|i| i as usize), t["name"].as_str()) else { continue };
        let (node, sink, chan) = match id {
            0 => (pw_config::mix_node(0), true, None),
            1 if pw_config::usable_node_name(mic) => (mic.to_string(), crate::fx::is_sink(mic), Some(1)),
            9 => (pw_config::mix_node(1), true, Some(recorder::STREAM)),
            i if (2..=CHANNELS.len()).contains(&i) => (pw_config::channel_node(i - 1), true, Some(i)),
            _ => continue,
        };
        out.push(What { name: name.to_string(), node, sink, chan });
    }
    out
}

pub struct RecordingRust {
    recording: bool,
    seconds: i32,
    replaying: bool,
    held: i32,
    folder: QString,
    folder_url: QString,
    replay_folder: QString,
    replay_url: QString,
    picks: QString,
    pads_json: QString,
    playing: QString,
    pads_channel: i32,
    problem: QString,
    saved: Saved,
    path: Option<PathBuf>,
    jobs: Option<mpsc::Sender<Job>>,
    /// The folder of a recording that's about to start.
    starting: Option<PathBuf>,
    thread: Option<std::thread::JoinHandle<()>>,
    players: [Option<Child>; PADS],
    /// Self-test: which would be playing.
    pretend: [bool; PADS],
}

fn selftest() -> bool {
    std::env::var("LANTERN_SELFTEST").is_ok_and(|v| v == "1")
}

impl Default for RecordingRust {
    fn default() -> Self {
        let path = crate::app_settings::settings_path().map(|p| p.with_file_name("sounds.json"));
        let saved = path.as_deref().and_then(crate::profiles::read_kept).map(|v| Saved::from_json(&v)).unwrap_or_default();
        Self {
            recording: false,
            seconds: 0,
            replaying: false,
            held: 0,
            folder: QString::default(),
            folder_url: QString::default(),
            replay_folder: QString::default(),
            replay_url: QString::default(),
            picks: QString::from(&saved.picks),
            pads_json: QString::from(&saved.shown()),
            playing: QString::from("00000000"),
            pads_channel: saved.channel as i32,
            problem: QString::default(),
            saved,
            path,
            jobs: None,
            starting: None,
            thread: None,
            players: Default::default(),
            pretend: [false; PADS],
        }
    }
}

/// Lantern Audio's folder in the person's Music folder.
fn base() -> Option<PathBuf> {
    if selftest() {
        return Some(std::env::temp_dir().join(format!("lantern-selftest-recordings-{}", std::process::id())));
    }
    Some(recorder::music_folder()?.join("Lantern Audio"))
}

impl qobject::Recording {
    fn rs(self: Pin<&mut Self>) -> &mut RecordingRust {
        // SAFETY: RecordingRust is Unpin; only the Qt side needs a stable address.
        unsafe { self.rust_mut().get_unchecked_mut() }
    }

    fn fail(self: Pin<&mut Self>, why: &str) -> bool {
        self.set_problem(QString::from(&crate::lang::t(why)));
        false
    }

    fn send(mut self: Pin<&mut Self>, job: Job) -> bool {
        if self.rust().jobs.is_none() {
            let (tx, rx) = mpsc::channel();
            let qt = self.qt_thread();
            let open = if selftest() { recorder::pretend() } else { recorder::real() };
            let t = std::thread::Builder::new().name("lantern-recorder".into()).spawn(move || {
                recorder::run(recorder::Recorder::new(open, recorder::free_space), &rx, |n| {
                    let _ = qt.queue(move |me| me.hear(n));
                });
            });
            let Ok(t) = t else { return self.fail(NO_THREAD) };
            let me = self.as_mut().rs();
            (me.jobs, me.thread) = (Some(tx), Some(t));
        }
        self.rust().jobs.as_ref().is_some_and(|j| j.send(job).is_ok())
    }

    fn hear(mut self: Pin<&mut Self>, n: News) {
        match n {
            News::Recording(s) => {
                self.as_mut().set_seconds(s.unwrap_or(0) as i32);
                if s.is_some()
                    && let Some(f) = self.as_mut().rs().starting.take()
                {
                    self.as_mut().show_folder(&f);
                }
                self.set_recording(s.is_some());
            }
            News::Holding(h) => {
                self.as_mut().set_held(h.unwrap_or(0) as i32);
                self.set_replaying(h.is_some());
            }
            News::SavedReplay(p) => {
                let p = p.parent().unwrap_or(&p);
                self.as_mut().set_replay_folder(QString::from(p.to_string_lossy().as_ref()));
                self.set_replay_url(QString::from(&address(p)));
            }
            News::Trouble(why) => {
                self.fail(why);
            }
        }
    }

    fn show_folder(mut self: Pin<&mut Self>, p: &Path) {
        self.as_mut().set_folder(QString::from(p.to_string_lossy().as_ref()));
        self.set_folder_url(QString::from(&address(p)));
    }

    pub fn start(mut self: Pin<&mut Self>, list: &QString, mic: &QString, when: &QString, mutes: i32) -> bool {
        self.as_mut().set_problem(QString::default());
        let what = tracks(&list.to_string(), &mic.to_string());
        if what.is_empty() {
            return self.fail(NOTHING);
        }
        let when = when.to_string();
        let (Some(base), Some(when)) = (base(), when_ok(&when)) else { return self.fail(recorder::NO_FOLDER) };
        let mut folder = base.join("Recordings").join(when);
        if folder.exists() {
            folder = base.join("Recordings").join(format!("{when} 2"));
        }
        self.as_mut().rs().starting = Some(folder.clone());
        self.send(Job::Start(folder, what, (mutes & 0x3ff) as u16))
    }

    pub fn stop(self: Pin<&mut Self>) {
        if self.rust().jobs.is_some() {
            self.send(Job::Stop);
        }
    }

    pub fn keep_replay(mut self: Pin<&mut Self>, mix: &QString, seconds: i32, mutes: i32) {
        self.as_mut().set_problem(QString::default());
        let node = match mix.to_string().as_str() {
            "stream" => Some(pw_config::mix_node(1)),
            "you" => Some(pw_config::mix_node(0)),
            _ => None,
        };
        if node.is_some() || self.rust().jobs.is_some() {
            // With what's muted now, from its first moment.
            self.send(Job::Replay(node.map(|n| (n, seconds.clamp(5, 300) as u32)), (mutes & 0x3ff) as u16));
        }
    }

    pub fn save_replay(mut self: Pin<&mut Self>, when: &QString) -> bool {
        self.as_mut().set_problem(QString::default());
        if !*self.replaying() {
            return self.fail(recorder::NOTHING_YET);
        }
        let when = when.to_string();
        let (Some(base), Some(when)) = (base(), when_ok(&when)) else { return self.fail(recorder::NO_FOLDER) };
        let name = format!("Replay {when}");
        self.send(Job::Save(base.join("Replays"), name))
    }

    pub fn use_mic(self: Pin<&mut Self>, mic: &QString) {
        let mic = mic.to_string();
        if self.rust().jobs.is_some() && pw_config::usable_node_name(&mic) {
            self.send(Job::Mic(mic));
        }
    }

    pub fn set_mutes(self: Pin<&mut Self>, mutes: i32) {
        if self.rust().jobs.is_some() {
            self.send(Job::Mutes((mutes & 0x3ff) as u16));
        }
    }

    pub fn pick(mut self: Pin<&mut Self>, which: i32, on: bool) {
        let mut p = self.rust().saved.picks.clone().into_bytes();
        let Some(b) = usize::try_from(which).ok().and_then(|i| p.get_mut(i)) else { return };
        *b = if on { b'1' } else { b'0' };
        let p = String::from_utf8(p).unwrap_or_else(|_| PICKS.into());
        self.as_mut().set_picks(QString::from(&p));
        self.as_mut().rs().saved.picks = p;
        self.save();
    }

    fn save(mut self: Pin<&mut Self>) {
        let shown = self.rust().saved.shown();
        self.as_mut().set_pads_json(QString::from(&shown));
        let Some(path) = self.rust().path.clone() else { return };
        let text = serde_json::to_string_pretty(&self.rust().saved.to_json()).unwrap_or_default();
        // A new file first, so a full disk never leaves half of one.
        let done = crate::profiles::write_new(&path, text.as_bytes(), Some(0o600));
        if let Err(e) = done {
            log::warn!("couldn't save the sound buttons: {e}");
        }
    }

    pub fn pick_sound(self: Pin<&mut Self>, pad: i32) -> bool {
        match crate::pick_file(false, &crate::lang::t("Pick a sound"), "sound") {
            Some(p) => self.use_sound(pad, &QString::from(p.to_string_lossy().as_ref())),
            None => false,
        }
    }

    pub fn use_sound(mut self: Pin<&mut Self>, pad: i32, file: &QString) -> bool {
        let Some(i) = usize::try_from(pad).ok().filter(|i| *i < PADS) else { return false };
        let file = crate::firmware_update::local_path(&file.to_string()).filter(|p| p.is_file() && is_sound(p) && p.to_str().is_some());
        let Some(file) = file else { return self.fail(NOT_A_SOUND) };
        self.as_mut().set_problem(QString::default());
        self.as_mut().rs().saved.pads[i] = Some(Pad { name: name_for(&file), file, db: DB });
        let quiet = self.rust().saved.pads[i].as_ref().is_some_and(|p| only_silence(&p.file));
        self.as_mut().save();
        if quiet {
            self.set_problem(QString::from(&crate::lang::t(SILENT)));
        }
        true
    }

    pub fn clear_sound(mut self: Pin<&mut Self>, pad: i32) {
        let Some(i) = usize::try_from(pad).ok().filter(|i| *i < PADS) else { return };
        self.as_mut().hush(i);
        self.as_mut().rs().saved.pads[i] = None;
        self.save();
    }

    pub fn name_sound(mut self: Pin<&mut Self>, pad: i32, name: &QString) -> bool {
        let Some(n) = crate::sound_graph::clean_name(&name.to_string()) else { return false };
        let Some(Some(p)) = usize::try_from(pad).ok().and_then(|i| self.as_mut().rs().saved.pads.get_mut(i)) else { return false };
        p.name = n;
        self.save();
        true
    }

    pub fn set_sound_db(mut self: Pin<&mut Self>, pad: i32, db: f64) {
        let Some(Some(p)) = usize::try_from(pad).ok().and_then(|i| self.as_mut().rs().saved.pads.get_mut(i)) else { return };
        if db.is_finite() {
            p.db = db.clamp(DB_RANGE.0, DB_RANGE.1);
            self.save();
        }
    }

    pub fn play_in(mut self: Pin<&mut Self>, channel: i32) {
        if (2..9).contains(&channel) {
            self.as_mut().rs().saved.channel = channel as usize;
            self.as_mut().set_pads_channel(channel);
            self.save();
        }
    }

    pub fn press(mut self: Pin<&mut Self>, pad: i32) -> bool {
        let Some(i) = usize::try_from(pad).ok().filter(|i| *i < PADS) else { return false };
        self.as_mut().look();
        if self.rust().players[i].is_some() || self.rust().pretend[i] {
            self.as_mut().hush(i);
            return true;
        }
        self.as_mut().set_problem(QString::default());
        let Some(p) = self.rust().saved.pads[i].clone() else { return false };
        if !p.file.is_file() {
            self.as_mut().save();
            return self.fail(GONE);
        }
        if selftest() {
            self.as_mut().rs().pretend[i] = true;
        } else {
            match player(&p, self.rust().saved.channel).spawn() {
                Ok(c) => self.as_mut().rs().players[i] = Some(c),
                Err(e) => {
                    log::warn!("a sound button's player couldn't start: {e}");
                    return self.fail(NO_PLAY);
                }
            }
        }
        self.show_playing();
        true
    }

    fn hush(mut self: Pin<&mut Self>, i: usize) {
        let me = self.as_mut().rs();
        me.pretend[i] = false;
        if let Some(mut c) = me.players[i].take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.show_playing();
    }

    fn show_playing(self: Pin<&mut Self>) {
        let me = self.rust();
        let s: String = (0..PADS).map(|i| if me.players[i].is_some() || me.pretend[i] { '1' } else { '0' }).collect();
        self.set_playing(QString::from(&s));
    }

    pub fn stop_sounds(mut self: Pin<&mut Self>) {
        for i in 0..PADS {
            self.as_mut().hush(i);
        }
    }

    pub fn look(mut self: Pin<&mut Self>) {
        let mut bad = false;
        for p in &mut self.as_mut().rs().players {
            match p.as_mut().map(Child::try_wait) {
                Some(Ok(None)) | None => {}
                Some(done) => {
                    bad |= !done.ok().flatten().is_some_and(|s| s.success());
                    *p = None;
                }
            }
        }
        self.as_mut().show_playing();
        if bad {
            self.fail(NO_PLAY);
        }
    }

    pub fn finish(mut self: Pin<&mut Self>) {
        self.as_mut().stop_sounds();
        let me = self.as_mut().rs();
        if let Some(j) = me.jobs.take() {
            let _ = j.send(Job::Quit);
        }
        if let Some(t) = me.thread.take() {
            let _ = t.join();
        }
        if selftest()
            && let Some(b) = base()
        {
            let _ = std::fs::remove_dir_all(b);
        }
    }
}

impl Drop for RecordingRust {
    fn drop(&mut self) {
        for mut c in self.players.iter_mut().filter_map(Option::take) {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_recording_is_noticed() {
        let p = std::env::temp_dir().join(format!("lantern-silent-{}.wav", std::process::id()));
        let head = b"RIFF\x34\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xbb\0\0\0\xee\x02\0\x04\0\x10\0data\x10\0\0\0";
        std::fs::write(&p, [&head[..], &[0; 16]].concat()).unwrap();
        assert!(only_silence(&p));
        std::fs::write(&p, [&head[..], &[0; 15], &[1]].concat()).unwrap();
        assert!(!only_silence(&p));
        std::fs::write(&p, "OggS").unwrap();
        assert!(!only_silence(&p), "other kinds aren't looked into");
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn numbers_reach_the_player_in_every_language() {
        let p = Pad { file: "/x/a.wav".into(), name: "a".into(), db: -12.0 };
        let c = player(&p, 8);
        assert!(c.get_envs().any(|(k, v)| k == "LC_ALL" && v == Some("C".as_ref())));
    }

    #[test]
    fn buttons_are_saved_and_odd_ones_left_out() {
        let v = json!({ "pads": [{ "file": "/home/a/air_horn.wav" }, { "file": "relative.wav" }, { "file": "/etc/passwd" }, null, { "file": "/x/a.MP3", "name": "Boo\n", "db": 40 }], "channel": 1, "picks": "11" });
        let s = Saved::from_json(&v);
        assert_eq!(s.pads[0], Some(Pad { file: "/home/a/air_horn.wav".into(), name: "air horn".into(), db: DB }));
        assert!(s.pads[1].is_none() && s.pads[2].is_none() && s.pads[3].is_none());
        assert_eq!(s.pads[4], Some(Pad { file: "/x/a.MP3".into(), name: "a".into(), db: 0.0 }), "never over full");
        assert_eq!((s.channel, s.picks.as_str()), (8, PICKS));
        assert_eq!(Saved::from_json(&s.to_json()), s);
        assert_eq!(Saved::from_json(&Value::Null), Saved::default());
    }

    #[test]
    fn a_sound_plays_into_its_channel_only_and_its_file_is_never_an_option() {
        let p = Pad { file: "/home/a/-v $(x).wav".into(), name: "x".into(), db: -6.0 };
        let c = player(&p, 3);
        let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!((c.get_program().to_str(), args[..4].join(" ").as_str()), (Some("pw-play"), "--target lantern_audio.channel.music --volume 0.5012"));
        assert_eq!(args.last().unwrap(), "/home/a/-v $(x).wav", "one word, starting with a slash");
        assert!(args[5].contains("node.dont-fallback = true"));
    }

    #[test]
    fn what_to_record_comes_from_the_short_list_only() {
        let t = tracks(r#"[{"id":0,"name":"Your mix"},{"id":1,"name":"Mic"},{"id":3,"name":"Tunes"},{"id":9,"name":"Stream mix"},{"id":10,"name":"x"},{"id":4},7]"#, "alsa_input.mic");
        let got: Vec<_> = t.iter().map(|w| (w.name.as_str(), w.node.as_str(), w.sink, w.chan)).collect();
        assert_eq!(got, [("Your mix", "lantern_audio.mix.you", true, None), ("Mic", "alsa_input.mic", false, Some(1)), ("Tunes", "lantern_audio.channel.music", true, Some(3)), ("Stream mix", "lantern_audio.mix.stream", true, Some(recorder::STREAM))]);
        assert!(tracks(r#"[{"id":1,"name":"Mic"}]"#, "").is_empty(), "no mic to record");
        assert_eq!(address(Path::new("/home/a b/ü")), "file:///home/a%20b/%C3%BC");
        assert!(when_ok("2026-12-23 14-05-11").is_some() && when_ok("../x").is_none() && when_ok("").is_none());
    }

    /// Run by tests/pipewire_check.sh: a sound button's own player, and a
    /// bleep, with nothing else playing.
    #[test]
    #[ignore = "needs PipeWire; run by tests/pipewire_check.sh"]
    fn live_sounds_on_a_real_pipewire() {
        use crate::link_audio::Capture;
        use crate::sound_graph::{self as sg, Tools};
        use std::time::Duration;
        let level = |c: &mut Capture| {
            while c.take_block().is_some() {}
            std::thread::sleep(Duration::from_millis(400));
            let mut peak = 1i32;
            while let Some(b) = c.take_block() {
                peak = peak.max(b.iter().map(|s| i32::from(*s).abs()).max().unwrap_or(0));
            }
            20.0 * (peak as f32 / 32768.0).log10()
        };
        let mut music = Capture::new(&pw_config::channel_node(2), true).expect("SOUNDS: Music");
        let mut chat = Capture::new(&pw_config::channel_node(1), true).expect("SOUNDS: Chat");
        let mut stream = Capture::new(&pw_config::mix_node(1), true).expect("SOUNDS: Stream mix");
        std::thread::sleep(Duration::from_millis(500));
        let before = level(&mut music);
        // The tone is at -6 dB; 12 dB down is -18.
        let pad = Pad { file: std::env::current_dir().unwrap().join("tone.wav"), name: "x".into(), db: -12.0 };
        let mut c = player(&pad, 3).spawn().expect("SOUNDS: pw-play");
        std::thread::sleep(Duration::from_millis(1500));
        let (on, other) = (level(&mut music), level(&mut chat));
        let mut t = sg::Real::default();
        let g = sg::parse(&t.dump().expect("SOUNDS: pw-dump"));
        let node = g.by_name("lantern_audio.sounds").expect("SOUNDS: the player's node");
        let (to, app) = (node.sends_to.clone(), g.apps().iter().any(|a| a.name == node.name));
        let _ = c.kill();
        let _ = c.wait();
        println!("SOUNDS a button plays into Music at {on:.1} dB ({before:.1} before, Chat {other:.1})");
        assert!(before < -60.0 && (on + 18.0).abs() < 1.0 && other < -60.0, "SOUNDS: level");
        assert!(to == [pw_config::channel_node(2)] && !app, "SOUNDS: goes to {to:?}");
        // The bleep.
        let mut p = crate::player::Player::new(&pw_config::mix_node(1), "Lantern Audio bleep").expect("SOUNDS: bleep");
        p.play(&crate::player::tone(1000.0, -20.0), true);
        std::thread::sleep(Duration::from_millis(800));
        let bleep = level(&mut stream);
        p.stop();
        std::thread::sleep(Duration::from_millis(100));
        let after = level(&mut stream);
        println!("SOUNDS the bleep is at {bleep:.1} dB on the stream, {after:.1} after");
        assert!((bleep + 20.0).abs() < 1.0 && after < -60.0, "SOUNDS: bleep");
        println!("SOUNDS PASSED");
    }
}

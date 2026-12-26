// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Recording: each picked channel into a sound file of its own, and the
//! instant replay (the last seconds of one mix, kept in memory only until
//! the person saves it). src/record_hub.rs is the window's side of it.
//!
//! Nothing is read or kept unless the person turned it on, every file stays
//! on this computer, and nothing here knows the network.
//!
//! Files that start together stay together: a channel with nothing playing
//! may give no sound at all, so its file gets silence for that time. The
//! sound system's own clock (from whichever channel does give sound) is the
//! time all of them keep, so a long recording never drifts apart.

use crate::link_audio::{Capture, RECORDING, REPLAY};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const RATE: u64 = 48_000;
/// Room kept free on the disk.
const KEEP_FREE: u64 = 1_000_000_000;
/// A sound file's sizes are 32-bit numbers: past this a new part starts
/// (nearly six hours).
const MOST_DATA: u64 = 3_900_000_000;
/// The Stream mix's bit in `Mutes`, after the mixer's channels.
pub const STREAM: usize = 9;
/// This much late (frames), a channel is taken to have nothing playing.
const LATE: u64 = RATE / 5;

/// A plain 16-bit stereo WAV file at 48 kHz. Its sizes are put right every
/// few seconds, so it plays even when the computer stops in the middle.
pub struct Wav {
    file: BufWriter<File>,
    data: u64,
}

impl Wav {
    /// Never writes over a file that's there, and only this user can read it.
    pub fn create(path: &Path) -> std::io::Result<Self> {
        let mut w = Wav { file: BufWriter::new(File::options().write(true).create_new(true).mode(0o600).open(path)?), data: 0 };
        let mut h = Vec::with_capacity(44);
        h.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&(RATE as u32).to_le_bytes());
        h.extend_from_slice(&(RATE as u32 * 4).to_le_bytes());
        h.extend_from_slice(&4u16.to_le_bytes());
        h.extend_from_slice(&16u16.to_le_bytes());
        h.extend_from_slice(b"data\0\0\0\0");
        w.file.write_all(&h)?;
        w.settle()?;
        Ok(w)
    }
    pub fn write(&mut self, samples: &[i16]) -> std::io::Result<()> {
        for s in samples {
            self.file.write_all(&s.to_le_bytes())?;
        }
        self.data += samples.len() as u64 * 2;
        Ok(())
    }
    pub fn settle(&mut self) -> std::io::Result<()> {
        self.file.seek(SeekFrom::Start(4))?;
        self.file.write_all(&(self.data as u32 + 36).to_le_bytes())?;
        self.file.seek(SeekFrom::Start(40))?;
        self.file.write_all(&(self.data as u32).to_le_bytes())?;
        self.file.seek(SeekFrom::End(0))?;
        self.file.flush()
    }
}

/// Where sound comes from: a capture, or a pretend one.
pub trait Source: Send {
    fn take(&mut self) -> Option<Vec<i16>>;
    fn alive(&self) -> bool;
}

impl Source for Capture {
    fn take(&mut self) -> Option<Vec<i16>> {
        self.take_block()
    }
    fn alive(&self) -> bool {
        Capture::alive(self)
    }
}

/// Opens a node (true: what plays into it; false: a mic), under this name.
pub type Open = Box<dyn Fn(&str, bool, Who) -> Option<Box<dyn Source>> + Send>;
type Who = (&'static str, &'static str);

pub fn real() -> Open {
    Box::new(|node, sink, who| Capture::named(node, sink, who).map(|c| Box::new(c) as Box<dyn Source>))
}

/// For the self-test: a quiet hum that isn't heard anywhere.
pub fn pretend() -> Open {
    struct Hum(Instant, u64);
    impl Source for Hum {
        fn take(&mut self) -> Option<Vec<i16>> {
            const N: u64 = 240;
            let due = self.0.elapsed().as_micros() as u64 * RATE / 1_000_000 >= self.1 + N;
            due.then(|| {
                let from = self.1;
                self.1 += N;
                (from..from + N).flat_map(|i| [((i as f32 * 0.03).sin() * 3000.0) as i16; 2]).collect()
            })
        }
        fn alive(&self) -> bool {
            true
        }
    }
    Box::new(|_, _, _| Some(Box::new(Hum(Instant::now(), 0))))
}

/// The time everything keeps: frames since it began, by the sound system's
/// clock whenever something plays, else by the computer's.
struct Clock {
    frames: u64,
    at: Instant,
}

impl Clock {
    fn new(now: Instant) -> Self {
        Clock { frames: 0, at: now }
    }
    fn now(&self, t: Instant) -> u64 {
        self.frames + t.saturating_duration_since(self.at).as_micros() as u64 * RATE / 1_000_000
    }
}

/// One node's sound, in step with a clock.
struct Feed {
    node: String,
    sink: bool,
    who: Who,
    source: Option<Box<dyn Source>>,
    retry: Option<Instant>,
    frames: u64,
    /// Nothing came for a while: the next sound says where it belongs.
    fresh: bool,
}

impl Feed {
    fn new(node: &str, sink: bool, who: Who, open: &Open) -> Self {
        Feed { node: node.into(), sink, who, source: open(node, sink, who), retry: None, frames: 0, fresh: true }
    }

    /// Hand over what came in since last time (silence while `muted`, and
    /// for time in which nothing came). Gives the frames so far when sound
    /// did come, for the clock.
    fn pull(&mut self, want: u64, now: Instant, muted: bool, open: &Open, out: &mut impl FnMut(&[i16]) -> std::io::Result<()>) -> std::io::Result<Option<u64>> {
        // Unplugged, or the sound system restarted: look for it again.
        if self.source.as_ref().is_none_or(|s| !s.alive()) {
            self.source = None;
            if self.retry.is_none_or(|r| now >= r) {
                self.source = open(&self.node, self.sink, self.who);
                self.retry = Some(now + Duration::from_secs(1));
            }
            self.fresh = true;
        }
        let mut blocks = Vec::new();
        while let Some(b) = self.source.as_mut().and_then(|s| s.take()) {
            blocks.push(b);
        }
        let new: u64 = blocks.iter().map(|b| b.len() as u64 / 2).sum();
        let mut pad = |frames: &mut u64, to: u64| -> std::io::Result<()> {
            const HUSH: [i16; 960] = [0; 960];
            while *frames < to {
                let n = (to - *frames).min(480);
                out(&HUSH[..n as usize * 2])?;
                *frames += n;
            }
            Ok(())
        };
        if new == 0 {
            if want > self.frames + LATE {
                self.fresh = true;
                pad(&mut self.frames, want - LATE / 2)?;
            }
            return Ok(None);
        }
        // (Also after a stall longer than the source holds sound for: the
        // part that was lost stays as long as it was.)
        if std::mem::take(&mut self.fresh) || want > self.frames + new + LATE {
            pad(&mut self.frames, want.saturating_sub(new))?;
        }
        for mut b in blocks {
            // More than there was time for: old sound that piled up.
            if self.frames > want + LATE {
                continue;
            }
            if muted {
                b.fill(0);
            }
            out(&b)?;
            self.frames += b.len() as u64 / 2;
        }
        Ok(Some(self.frames))
    }
}

struct Track {
    name: String,
    /// The mixer's channel, for its mute (`STREAM` for the Stream mix, none
    /// for Your mix).
    chan: Option<usize>,
    feed: Feed,
    wav: Wav,
    part: u32,
}

struct Taking {
    folder: PathBuf,
    tracks: Vec<Track>,
    clock: Clock,
    settled: Instant,
}

struct Replay {
    feed: Feed,
    clock: Clock,
    ring: VecDeque<i16>,
    most: usize,
}

impl Drop for Replay {
    fn drop(&mut self) {
        wipe(&mut self.ring);
    }
}

/// Overwrite sound before its memory is given back.
fn wipe(ring: &mut VecDeque<i16>) {
    ring.iter_mut().for_each(|s| *s = 0);
    std::hint::black_box(&ring);
    ring.clear();
}

/// One thing to record.
#[derive(Debug, Clone, PartialEq)]
pub struct What {
    pub name: String,
    pub node: String,
    pub sink: bool,
    pub chan: Option<usize>,
}

pub enum Job {
    /// Record these into this folder, with these muted (as in `Mutes`).
    Start(PathBuf, Vec<What>, u16),
    Stop,
    /// Keep the last seconds of this node, or stop and forget them, with
    /// these muted (as in `Mutes`).
    Replay(Option<(String, u32)>, u16),
    /// Save them in this folder under this name.
    Save(PathBuf, String),
    /// The mixer's channels that are muted on the stream, one bit each, and
    /// one for the stream as a whole.
    Mutes(u16),
    /// Another mic (its node) takes the place of the one being recorded.
    Mic(String),
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum News {
    /// Seconds recorded so far, or none when it isn't recording.
    Recording(Option<u64>),
    /// Seconds the replay holds, or none when it's off.
    Holding(Option<u64>),
    SavedReplay(PathBuf),
    /// It couldn't, or stopped, in plain words.
    Trouble(&'static str),
}

pub const NO_FOLDER: &str = "The recording couldn't be saved in your Music folder. Check that the disk isn't full.";
pub const STOPPED: &str = "The recording stopped because it couldn't be written. What was recorded up to then is saved.";
pub const FULL: &str = "Recording needs at least 1 GB of free space on your disk, so it's off. Anything recorded up to then is saved.";
pub const NOTHING_YET: &str = "There's nothing in the replay to save yet.";

pub struct Recorder {
    open: Open,
    taking: Option<Taking>,
    replay: Option<Replay>,
    mutes: u16,
    room: fn(&Path) -> Option<u64>,
}

impl Recorder {
    pub fn new(open: Open, room: fn(&Path) -> Option<u64>) -> Self {
        Recorder { open, taking: None, replay: None, mutes: 0, room }
    }

    pub fn start(&mut self, folder: &Path, what: &[What], now: Instant) -> Result<(), &'static str> {
        self.stop();
        private_folder(folder).map_err(|_| NO_FOLDER)?;
        if (self.room)(folder).is_some_and(|r| r < KEEP_FREE) {
            let _ = std::fs::remove_dir(folder);
            return Err(FULL);
        }
        let mut tracks: Vec<Track> = Vec::new();
        for w in what {
            let mut name = file_name(&w.name);
            while tracks.iter().any(|t| t.name.to_lowercase() == name.to_lowercase()) {
                name.push_str(" 2");
            }
            let wav = Wav::create(&folder.join(format!("{name}.wav"))).map_err(|_| NO_FOLDER)?;
            tracks.push(Track { name, chan: w.chan, feed: Feed::new(&w.node, w.sink, RECORDING, &self.open), wav, part: 1 });
        }
        self.taking = Some(Taking { folder: folder.into(), tracks, clock: Clock::new(now), settled: now });
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(mut t) = self.taking.take() {
            for x in &mut t.tracks {
                if let Err(e) = x.wav.settle() {
                    log::warn!("a recording's file couldn't be finished: {e}");
                }
            }
        }
    }

    /// The mic's file goes on with another mic, from where it is.
    pub fn mic(&mut self, node: &str) {
        for x in self.taking.iter_mut().flat_map(|t| &mut t.tracks).filter(|x| !x.feed.sink && x.feed.node != node) {
            let frames = x.feed.frames;
            x.feed = Feed { frames, ..Feed::new(node, false, RECORDING, &self.open) };
        }
    }

    pub fn replay(&mut self, want: Option<(&str, u32)>, now: Instant) {
        let before = self.replay.take();
        let Some((node, secs)) = want else { return };
        let most = secs.clamp(5, 300) as usize * RATE as usize * 2;
        // All its room now, so growing never leaves a copy behind.
        let ring = || VecDeque::with_capacity(most + 960);
        self.replay = Some(match before {
            Some(r) if r.feed.node == node && r.most == most => r,
            // Longer or shorter: what it holds stays.
            Some(mut r) if r.feed.node == node => {
                let mut new = ring();
                new.extend(r.ring.iter().skip(r.ring.len().saturating_sub(most)));
                wipe(&mut r.ring);
                (r.ring, r.most) = (new, most);
                r
            }
            _ => Replay { feed: Feed::new(node, true, REPLAY, &self.open), clock: Clock::new(now), ring: ring(), most },
        });
    }

    pub fn save_replay(&self, folder: &Path, name: &str) -> Result<PathBuf, &'static str> {
        let r = self.replay.as_ref().filter(|r| !r.ring.is_empty()).ok_or(NOTHING_YET)?;
        private_folder(folder).map_err(|_| NO_FOLDER)?;
        if (self.room)(folder).is_some_and(|x| x < KEEP_FREE) {
            return Err(FULL);
        }
        for n in 1..100 {
            let path = folder.join(if n == 1 { format!("{name}.wav") } else { format!("{name} ({n}).wav") });
            if path.exists() {
                continue;
            }
            let (a, b) = r.ring.as_slices();
            let done = Wav::create(&path).and_then(|mut w| w.write(a).and_then(|()| w.write(b)).and_then(|()| w.settle()));
            return done.map(|()| path).map_err(|_| NO_FOLDER);
        }
        Err(NO_FOLDER)
    }

    /// Take in what came since last time. An error says why it stopped.
    pub fn tick(&mut self, now: Instant) -> Result<(), &'static str> {
        let (open, mutes) = (&self.open, self.mutes);
        if let Some(r) = &mut self.replay {
            let (ring, most) = (&mut r.ring, r.most);
            // The stream muted on Main Out is silent here too.
            let muted = mutes & (1 << STREAM) != 0 && r.feed.node == crate::pw_config::mix_node(1);
            let got = r.feed.pull(r.clock.now(now), now, muted, open, &mut |b| {
                ring.extend(b);
                let over = ring.len().saturating_sub(most);
                ring.drain(..over);
                Ok(())
            });
            if let Ok(Some(f)) = got {
                r.clock = Clock { frames: f, at: now };
            }
        }
        let Some(t) = &mut self.taking else { return Ok(()) };
        let want = t.clock.now(now);
        let mut furthest = None;
        let mut wrong = false;
        for x in &mut t.tracks {
            let muted = x.chan.is_some_and(|c| mutes & (1 << c) != 0);
            let wav = &mut x.wav;
            match x.feed.pull(want, now, muted, open, &mut |b| wav.write(b)) {
                Ok(f) => furthest = furthest.max(f),
                Err(_) => wrong = true,
            }
            if x.wav.data > MOST_DATA {
                x.part += 1;
                let next = Wav::create(&t.folder.join(format!("{} (part {}).wav", x.name, x.part)));
                wrong |= x.wav.settle().is_err();
                match next {
                    Ok(w) => x.wav = w,
                    Err(_) => wrong = true,
                }
            }
        }
        if let Some(f) = furthest {
            t.clock = Clock { frames: f, at: now };
        }
        let mut full = false;
        if now.saturating_duration_since(t.settled) > Duration::from_secs(5) {
            t.settled = now;
            wrong |= t.tracks.iter_mut().any(|x| x.wav.settle().is_err());
            full = (self.room)(&t.folder).is_some_and(|r| r < KEEP_FREE);
        }
        if wrong || full {
            self.stop();
            return Err(if full { FULL } else { STOPPED });
        }
        Ok(())
    }

    fn recorded(&self, now: Instant) -> Option<u64> {
        self.taking.as_ref().map(|t| t.clock.now(now) / RATE)
    }
    fn held(&self) -> Option<u64> {
        self.replay.as_ref().map(|r| r.ring.len() as u64 / 2 / RATE)
    }
}

/// The recorder's own thread, until it's told to quit or nobody's left to
/// tell it.
pub fn run(mut rec: Recorder, jobs: &mpsc::Receiver<Job>, tell: impl Fn(News)) {
    let (mut said, mut held) = (None, None);
    loop {
        let busy = rec.taking.is_some() || rec.replay.is_some();
        // (Half a second of sound waits for us before any is lost.)
        let job = jobs.recv_timeout(if busy { Duration::from_millis(20) } else { Duration::from_secs(3600) });
        let now = Instant::now();
        let went = match job {
            Ok(Job::Start(folder, what, mutes)) => {
                rec.mutes = mutes;
                rec.start(&folder, &what, now)
            }
            Ok(Job::Stop) => {
                rec.stop();
                Ok(())
            }
            Ok(Job::Replay(want, mutes)) => {
                rec.mutes = mutes;
                rec.replay(want.as_ref().map(|(n, s)| (n.as_str(), *s)), now);
                Ok(())
            }
            Ok(Job::Save(folder, name)) => rec.save_replay(&folder, &name).map(|p| tell(News::SavedReplay(p))),
            Ok(Job::Mutes(m)) => {
                rec.mutes = m;
                Ok(())
            }
            Ok(Job::Mic(node)) => {
                rec.mic(&node);
                Ok(())
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(()),
            Ok(Job::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                rec.stop();
                return;
            }
        };
        for r in [went, rec.tick(now)] {
            if let Err(why) = r {
                tell(News::Trouble(why));
            }
        }
        let (s, h) = (rec.recorded(now), rec.held());
        if s != said {
            said = s;
            tell(News::Recording(s));
        }
        if h != held {
            held = h;
            tell(News::Holding(h));
        }
    }
}

/// Make a folder that only this user can look into: the names in it say when
/// and what was recorded. (Their Music folder itself, if it isn't there yet,
/// is made the usual way.) One that's there already stays as it is: the
/// person may have shared it on purpose, and not every disk can be told.
fn private_folder(folder: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    if let Some(music) = music_folder().filter(|m| folder.starts_with(m)) {
        std::fs::create_dir_all(music)?;
    }
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

/// A channel's name as a file's: no slashes or other signs that mean
/// something in a path.
pub fn file_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let n = n.trim_matches([' ', '.']).to_string();
    if n.is_empty() { "Channel".into() } else { n }
}

/// The free space on a folder's disk, in bytes, as `df` tells it.
pub fn free_space(folder: &Path) -> Option<u64> {
    let out = std::process::Command::new("df").args(["-B1", "--output=avail"]).arg(folder).stderr(std::process::Stdio::null()).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().nth(1)?.trim().parse().ok()
}

/// The person's Music folder, from the desktop's own list of folders.
pub fn music_folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute())?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".config"));
    let list = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    Some(music_in(&list, &home).unwrap_or_else(|| home.join("Music")))
}

fn music_in(list: &str, home: &Path) -> Option<PathBuf> {
    let v = list.lines().find_map(|l| l.trim().strip_prefix("XDG_MUSIC_DIR="))?.trim().trim_matches('"');
    let p = match v.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(v),
    };
    // (A folder turned off there is the home folder itself.)
    (p.is_absolute() && p != home).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-rec-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    fn plenty(_: &Path) -> Option<u64> {
        Some(u64::MAX)
    }
    fn read(p: &Path) -> Vec<i16> {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o600, "only the person's own");
        let b = std::fs::read(p).unwrap();
        let size = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&b[..4], &b[8..16], size(4), size(40), size(24)), (&b"RIFF"[..], &b"WAVEfmt "[..], b.len() - 8, b.len() - 44, 48000), "{p:?}");
        b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
    }
    /// Nodes the test feeds by hand: blocks waiting, or none when unplugged.
    type Desk = Arc<Mutex<BTreeMap<String, Option<VecDeque<Vec<i16>>>>>>;
    fn desk(desk: &Desk) -> Open {
        struct S(Desk, String);
        impl Source for S {
            fn take(&mut self) -> Option<Vec<i16>> {
                self.0.lock().unwrap().get_mut(&self.1)?.as_mut()?.pop_front()
            }
            fn alive(&self) -> bool {
                self.0.lock().unwrap().get(&self.1).is_some_and(Option::is_some)
            }
        }
        let d = desk.clone();
        Box::new(move |n, _, _| d.lock().unwrap().get(n).is_some_and(Option::is_some).then(|| Box::new(S(d.clone(), n.into())) as Box<dyn Source>))
    }
    fn what(name: &str, node: &str, chan: Option<usize>) -> What {
        What { name: name.into(), node: node.into(), sink: true, chan }
    }

    #[test]
    fn files_that_start_together_stay_together() {
        let (d, nodes) = (dir("together"), Desk::default());
        for n in ["mic", "music"] {
            nodes.lock().unwrap().insert(n.into(), Some(VecDeque::new()));
        }
        let mut r = Recorder::new(desk(&nodes), plenty);
        let t0 = Instant::now();
        r.start(&d, &[what("Mic", "mic", Some(1)), what("mic", "music", Some(3)), what("Gone", "gone", None)], t0).unwrap();
        // Ten seconds, 20 ms at a time. The sound system's clock runs 1%
        // fast. The mic always sounds; the music only for seconds 4 to 6,
        // and it's muted for the last of them.
        let mut frames = 0u64;
        for i in 1..=500u64 {
            let now = t0 + Duration::from_millis(i * 20);
            let n = 970usize;
            frames += n as u64;
            let mut k = nodes.lock().unwrap();
            k.get_mut("mic").unwrap().as_mut().unwrap().push_back(vec![100; n * 2]);
            if (200..300).contains(&i) {
                k.get_mut("music").unwrap().as_mut().unwrap().push_back(vec![200; n * 2]);
            }
            drop(k);
            r.mutes = if i >= 250 { 1 << 3 } else { 0 };
            r.tick(now).unwrap();
        }
        r.stop();
        let (mic, music, gone) = (read(&d.join("Mic.wav")), read(&d.join("mic 2.wav")), read(&d.join("Gone.wav")));
        assert_eq!(mic.len() as u64, frames * 2, "the mic is whole");
        assert!(mic.iter().all(|s| *s == 100));
        let near = |a: usize, b: usize| a.abs_diff(b) <= 2 * LATE as usize;
        assert!(near(music.len(), mic.len()) && near(gone.len(), mic.len()), "{} {} {}", mic.len(), music.len(), gone.len());
        let first = music.iter().position(|s| *s == 200).unwrap() / 2;
        assert!(first.abs_diff(199 * 970) <= 970, "the music starts where it did: {first}");
        assert_eq!(music.iter().filter(|s| **s == 200).count(), 50 * 970 * 2, "and is silent once it's muted");
        assert!(gone.iter().all(|s| *s == 0));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_stall_leaves_the_files_as_long_as_the_time_was() {
        let (d, nodes) = (dir("stall"), Desk::default());
        for n in ["mic", "music", "quiet"] {
            nodes.lock().unwrap().insert(n.into(), Some(VecDeque::new()));
        }
        let mut r = Recorder::new(desk(&nodes), plenty);
        let t0 = Instant::now();
        let all = [what("Mic", "mic", Some(1)), what("Music", "music", None), what("Quiet", "quiet", None)];
        r.start(&d, &all, t0).unwrap();
        for i in 1..=300u64 {
            // Nobody asks for two seconds, and only half of one is kept.
            let put = |n: &str, b: i16| nodes.lock().unwrap().get_mut(n).unwrap().as_mut().unwrap().push_back(vec![b; 1920]);
            if !(100..175).contains(&i) {
                put("mic", 100);
                put("music", i as i16);
            }
            if !(100..200).contains(&i) {
                r.tick(t0 + Duration::from_millis(i * 20)).unwrap();
            }
        }
        r.stop();
        let [mic, music, quiet] = ["Mic", "Music", "Quiet"].map(|n| read(&d.join(format!("{n}.wav"))));
        assert_eq!(mic.len(), 300 * 1920);
        assert_eq!(music.len(), mic.len());
        assert!(quiet.len().abs_diff(mic.len()) <= 2 * LATE as usize);
        assert_eq!(music.iter().position(|s| *s == 250), Some(249 * 1920), "in its own place after it");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_channel_muted_before_the_start_is_silent_from_its_first_sample() {
        let (d, nodes) = (dir("premuted"), Desk::default());
        for n in ["mic", "lantern_audio.mix.stream"] {
            nodes.lock().unwrap().insert(n.into(), Some(VecDeque::from(vec![vec![100; 960]; 4])));
        }
        let (tx, rx) = mpsc::channel();
        tx.send(Job::Start(d.clone(), vec![what("Mic", "mic", Some(1)), what("Mix", "lantern_audio.mix.stream", Some(STREAM))], 1 << 1)).unwrap();
        tx.send(Job::Quit).unwrap();
        run(Recorder::new(desk(&nodes), plenty), &rx, |_| {});
        let (mic, mix) = (read(&d.join("Mic.wav")), read(&d.join("Mix.wav")));
        assert!(!mic.is_empty() && mic.iter().all(|s| *s == 0) && mix.contains(&100));
        // The stream muted as a whole: not in the replay either.
        nodes.lock().unwrap().insert("lantern_audio.mix.stream".into(), Some(VecDeque::from(vec![vec![100; 960]; 4])));
        let mut r = Recorder::new(desk(&nodes), plenty);
        r.mutes = 1 << STREAM;
        r.replay(Some(("lantern_audio.mix.stream", 5)), Instant::now());
        r.tick(Instant::now()).unwrap();
        let ring = &r.replay.as_ref().unwrap().ring;
        assert!(!ring.is_empty() && ring.iter().all(|s| *s == 0));
        // Started from the window: the mutes come with it, so the replay is
        // silent from its first sample there too.
        nodes.lock().unwrap().insert("lantern_audio.mix.stream".into(), Some(VecDeque::from(vec![vec![100; 960]; 4])));
        let (tx, rx) = mpsc::channel();
        tx.send(Job::Mutes(0)).unwrap();
        tx.send(Job::Replay(Some(("lantern_audio.mix.stream".into(), 5)), 1 << STREAM)).unwrap();
        let worker = {
            let nodes = nodes.clone();
            std::thread::spawn(move || run(Recorder::new(desk(&nodes), plenty), &rx, |_| {}))
        };
        std::thread::sleep(Duration::from_millis(200));
        tx.send(Job::Save(d.clone(), "r".into())).unwrap();
        tx.send(Job::Quit).unwrap();
        worker.join().unwrap();
        let saved = read(&d.join("r.wav"));
        assert!(!saved.is_empty() && saved.iter().all(|s| *s == 0), "the muted stream isn't in the replay");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn another_mic_goes_on_in_the_same_file() {
        let (d, nodes) = (dir("other"), Desk::default());
        for n in ["one", "two", "mix"] {
            nodes.lock().unwrap().insert(n.into(), Some(VecDeque::new()));
        }
        let mut r = Recorder::new(desk(&nodes), plenty);
        let t0 = Instant::now();
        r.start(&d, &[What { sink: false, ..what("Mic", "one", Some(1)) }, what("Mix", "mix", None)], t0).unwrap();
        for i in 1..=200u64 {
            // The first mic stays silent once the second is picked.
            for (n, v, on) in [("one", 100, i <= 100), ("two", 200, i > 100), ("mix", 300, true)] {
                if on {
                    nodes.lock().unwrap().get_mut(n).unwrap().as_mut().unwrap().push_back(vec![v; 1920]);
                }
            }
            if i == 101 {
                r.mic("two");
            }
            r.tick(t0 + Duration::from_millis(i * 20)).unwrap();
        }
        r.stop();
        let (mic, mix) = (read(&d.join("Mic.wav")), read(&d.join("Mix.wav")));
        assert_eq!(mic.len(), mix.len());
        assert!(mic[..96_000].iter().all(|s| *s == 100) && mic[192_000..].iter().all(|s| *s == 200), "both mics, each in its time");
        assert!(mix.iter().all(|s| *s == 300), "the others stay as they are");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_mic_thats_unplugged_comes_back_in_its_place() {
        let (d, nodes) = (dir("unplugged"), Desk::default());
        nodes.lock().unwrap().insert("mic".into(), Some(VecDeque::new()));
        let mut r = Recorder::new(desk(&nodes), plenty);
        let t0 = Instant::now();
        r.start(&d, &[what("Mic", "mic", None)], t0).unwrap();
        for i in 1..=300u64 {
            {
                let mut k = nodes.lock().unwrap();
                let m = k.get_mut("mic").unwrap();
                *m = match i {
                    100..200 => None,
                    200 => Some(VecDeque::new()),
                    _ => m.take(),
                };
                if let Some(q) = m { q.push_back(vec![i as i16; 1920]) }
            }
            r.tick(t0 + Duration::from_millis(i * 20)).unwrap();
        }
        r.stop();
        let mic = read(&d.join("Mic.wav"));
        assert!((mic.len() / 2).abs_diff(300 * 960) <= 960, "{}", mic.len() / 2);
        let back = mic.iter().position(|s| *s >= 200).unwrap() / 2;
        assert!((199 * 960..=251 * 960).contains(&back), "within a second of coming back: {back}");
        assert_eq!(mic[back * 2] as usize * 960 - 960, back, "and at its own time");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_full_disk_stops_it_and_keeps_what_there_is() {
        let d = dir("full");
        fn full(_: &Path) -> Option<u64> {
            Some(5)
        }
        let mut r = Recorder::new(pretend(), full);
        let t0 = Instant::now();
        // New folders are the person's own, all the way down. One they opened
        // to others stays open.
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        private_folder(&d.join("a/b")).unwrap();
        assert_eq!((mode(&d), mode(&d.join("a")), mode(&d.join("a/b"))), (0o700, 0o700, 0o700));
        std::fs::set_permissions(d.join("a"), std::fs::Permissions::from_mode(0o755)).unwrap();
        private_folder(&d.join("a/c")).unwrap();
        assert_eq!((mode(&d.join("a")), mode(&d.join("a/c"))), (0o755, 0o700));
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(r.start(&d, &[what("A", "a", None)], t0), Err(FULL));
        assert!(!d.exists() && r.taking.is_none());
        r.room = plenty;
        r.start(&d, &[what("A", "a", None)], t0).unwrap();
        r.room = full;
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(r.tick(t0 + Duration::from_millis(50)), Ok(()));
        assert_eq!(r.tick(t0 + Duration::from_secs(6)), Err(FULL));
        assert!(r.taking.is_none() && read(&d.join("A.wav")).len() > 1000);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_replay_holds_only_the_last_seconds_and_nothing_once_its_off() {
        let (d, nodes) = (dir("replay"), Desk::default());
        nodes.lock().unwrap().insert("mix".into(), Some(VecDeque::new()));
        let mut r = Recorder::new(desk(&nodes), plenty);
        assert_eq!(r.save_replay(&d, "R"), Err(NOTHING_YET));
        assert!(!d.exists(), "nothing's made until there's something to save");
        let t0 = Instant::now();
        r.replay(Some(("mix", 5)), t0);
        for i in 1..=500u64 {
            nodes.lock().unwrap().get_mut("mix").unwrap().as_mut().unwrap().push_back(vec![i as i16; 1920]);
            r.tick(t0 + Duration::from_millis(i * 20)).unwrap();
        }
        assert_eq!(r.held(), Some(5));
        let p = r.save_replay(&d, "R").unwrap();
        let s = read(&p);
        assert_eq!((s.len(), s[0], s[s.len() - 1]), (5 * 96_000, 251, 500));
        assert_eq!(r.save_replay(&d, "R").unwrap().file_name().unwrap(), "R (2).wav", "never over another");
        // Longer or shorter keeps what's there; another mix doesn't.
        r.replay(Some(("mix", 10)), t0);
        assert_eq!(r.held(), Some(5));
        r.replay(Some(("mix", 5)), t0);
        assert_eq!((r.held(), r.replay.as_ref().unwrap().ring.back()), (Some(5), Some(&500)));
        r.replay(Some(("other", 5)), t0);
        assert_eq!(r.held(), Some(0));
        r.replay(None, t0);
        assert_eq!((r.held(), r.save_replay(&d, "R")), (None, Err(NOTHING_YET)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn names_make_safe_files_and_the_music_folder_is_found() {
        for (n, f) in [("Chat", "Chat"), ("../../etc", "-..-etc"), ("a/b:c", "a-b-c"), (" . ", "Channel"), ("Mom's café 🎸", "Mom's café 🎸")] {
            assert_eq!(file_name(n), f);
        }
        let home = Path::new("/home/deck");
        assert_eq!(music_in("# x\nXDG_MUSIC_DIR=\"$HOME/Musik\"\n", home).unwrap(), Path::new("/home/deck/Musik"));
        assert_eq!(music_in("XDG_MUSIC_DIR=\"/mnt/music\"", home).unwrap(), Path::new("/mnt/music"));
        for odd in ["", "XDG_MUSIC_DIR=\"$HOME/\"", "XDG_MUSIC_DIR=\"music\""] {
            assert_eq!(music_in(odd, home), None);
        }
        assert!(free_space(Path::new("/")).is_some());
    }

    /// Run by tests/pipewire_check.sh with a tone playing into Chat.
    #[test]
    #[ignore = "needs PipeWire; run by tests/pipewire_check.sh"]
    fn live_recording_on_a_real_pipewire() {
        let d = dir("live");
        let mut r = Recorder::new(real(), free_space);
        let t0 = Instant::now();
        r.start(&d, &[what("Chat", "lantern_audio.channel.chat", None), what("Music", "lantern_audio.channel.music", None), What { sink: false, ..what("Mic", "pretend_mic", None) }], t0).expect("RECORD: start");
        r.replay(Some((&crate::pw_config::mix_node(1), 5)), t0);
        while t0.elapsed() < Duration::from_secs(8) {
            r.tick(Instant::now()).expect("RECORD: tick");
            std::thread::sleep(Duration::from_millis(20));
        }
        let replay = read(&r.save_replay(&d, "Replay").expect("RECORD: replay"));
        r.stop();
        let peak = |s: &[i16]| s.iter().map(|x| i32::from(*x).abs()).max().unwrap_or(0);
        let (chat, music, mic) = (read(&d.join("Chat.wav")), read(&d.join("Music.wav")), read(&d.join("Mic.wav")));
        println!("RECORD chat {} frames, music {}, mic {}, replay {}", chat.len() / 2, music.len() / 2, mic.len() / 2, replay.len() / 2);
        for s in [&chat, &music, &mic] {
            assert!((s.len() / 2).abs_diff(8 * 48_000) < 20_000, "RECORD: eight seconds");
        }
        assert!((15_000..18_000).contains(&peak(&chat)) && peak(&music) < 50, "RECORD: Chat {} Music {}", peak(&chat), peak(&music));
        // The tone never stops in the middle: no 10 ms of silence.
        let body = &chat[96_000..chat.len() - 9_600];
        assert!(body.chunks_exact(960).all(|c| peak(c) > 10_000), "RECORD: a hole in the tone");
        assert!((replay.len() / 2).abs_diff(5 * 48_000) < 4_800 && peak(&replay) > 500, "RECORD: replay");
        let _ = std::fs::remove_dir_all(&d);
        println!("RECORD PASSED");
    }
}

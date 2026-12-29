// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The helper that does the channels' extras (`lantern-audio sound-extras`,
//! started and stopped by Lantern Audio itself, never by hand).
//!
//! It's a program of its own so that if it ever stops, Lantern Audio sends
//! the sound straight again, and if Lantern Audio stops, the helper does:
//! it hears that its input has closed, sends everything straight, and ends.
//! It opens no files and no network, keeps no sound, and does only what
//! Lantern Audio's own process tells it, one line at a time.

use crate::clean::Cleaner;
use crate::dsp::{Hears, Lane, Params, Talk, Talking};
use crate::fx::{self, LaneSet, Orders};
use crate::sound_graph::{self as sg, Tools};
use crate::surround::{self, Surround};
use crate::voice::{Voice, VoiceParams};
use std::collections::BTreeMap;
use std::ffi::{CString, c_char, c_void};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

type Run = unsafe extern "C" fn(*mut c_void, *mut f32, usize, u32);

unsafe extern "C" {
    fn lantern_fx_new() -> *mut c_void;
    fn lantern_fx_free(fx: *mut c_void);
    fn lantern_fx_lane(fx: *mut c_void, id: *const c_char, from: *const c_char, to: *const c_char, channels: u32, from_sink: i32, run: Run, ctx: *mut c_void) -> *mut c_void;
    fn lantern_fx_ear(fx: *mut c_void, from: *const c_char, hear: Run, ctx: *mut c_void) -> *mut c_void;
    fn lantern_fx_alive(piece: *mut c_void) -> i32;
    fn lantern_fx_drop(fx: *mut c_void, piece: *mut c_void);
}

/// What the sound thread has to itself for one lane.
struct LaneCtx {
    /// Only on the surround output's lane.
    surround: Option<Surround>,
    cleaner: Cleaner,
    lane: Lane,
    params: Arc<Params>,
    talking: Arc<Talking>,
    hears: Hears,
}
/// The same for the mic's own lane.
struct VoiceCtx {
    voice: Voice,
    params: Arc<VoiceParams>,
}
struct EarCtx {
    talk: Talk,
    talking: Arc<Talking>,
}

/// # Safety
/// `ctx` is a live `LaneCtx` only this thread uses, and `samples` holds
/// `frames` stereo frames, or frames of eight channels when it has
/// `surround`. Stereo ones are left at its start.
unsafe extern "C" fn run_lane(ctx: *mut c_void, samples: *mut f32, frames: usize, rate: u32) {
    // SAFETY: as above.
    let c = unsafe { &mut *ctx.cast::<LaneCtx>() };
    let channels = if c.surround.is_some() { surround::CHANNELS } else { 2 };
    // SAFETY: as above.
    let sound = unsafe { std::slice::from_raw_parts_mut(samples, frames * channels) };
    if c.lane.rate() != (rate as f32).clamp(8000.0, 192_000.0) {
        c.lane = c.lane.at_rate(rate as f32);
        c.cleaner.set_rate(c.lane.rate());
        if let Some(s) = &mut c.surround {
            s.set_rate(c.lane.rate());
        }
    }
    let talking = c.hears.talking(&c.talking, frames as f32 / c.lane.rate(), Instant::now());
    if let Some(s) = &mut c.surround {
        s.run(sound, c.params.surround.load(std::sync::atomic::Ordering::Relaxed));
    }
    let sound = &mut sound[..frames * 2];
    // The noise goes first, so an EQ or a gate only hears the voice.
    c.cleaner.run(sound, c.params.clean.load(std::sync::atomic::Ordering::Relaxed));
    c.lane.run(sound, &c.params, talking);
}

/// # Safety
/// As `run_lane`, with an `EarCtx` and mono samples.
unsafe extern "C" fn run_ear(ctx: *mut c_void, samples: *mut f32, frames: usize, rate: u32) {
    // SAFETY: as above.
    let (c, sound) = unsafe { (&mut *ctx.cast::<EarCtx>(), std::slice::from_raw_parts(samples, frames)) };
    c.talking.tell(&mut c.talk, sound, rate as f32);
}

/// # Safety
/// `ctx` is a live `VoiceCtx` only this thread uses, and `samples` holds
/// `frames` stereo frames.
unsafe extern "C" fn run_voice(ctx: *mut c_void, samples: *mut f32, frames: usize, rate: u32) {
    // SAFETY: as above.
    let (c, sound) = unsafe { (&mut *ctx.cast::<VoiceCtx>(), std::slice::from_raw_parts_mut(samples, frames * 2)) };
    if c.voice.rate() != (rate as f32).clamp(8000.0, 192_000.0) {
        c.voice.set_rate(rate as f32);
    }
    c.voice.run(sound, &c.params);
}

/// A lane or an ear: its streams, and what they work with.
struct Piece<T> {
    fx: *mut c_void,
    handle: *mut c_void,
    ctx: *mut T,
}

impl<T> Piece<T> {
    fn alive(&self) -> bool {
        // SAFETY: a live handle of ours.
        unsafe { lantern_fx_alive(self.handle) != 0 }
    }
}

impl<T> Drop for Piece<T> {
    fn drop(&mut self) {
        // SAFETY: once the streams are gone nothing uses the context.
        unsafe {
            lantern_fx_drop(self.fx, self.handle);
            drop(Box::from_raw(self.ctx));
        }
    }
}

struct Engine {
    fx: *mut c_void,
    lanes: BTreeMap<String, (Piece<LaneCtx>, Arc<Params>)>,
    ear: Option<(String, Piece<EarCtx>)>,
    /// The mic's own lane, and the mic it works on.
    voice: Option<(String, Piece<VoiceCtx>, Arc<VoiceParams>)>,
    talking: Arc<Talking>,
}

fn set(p: &Params, l: &LaneSet) {
    for (to, v) in p.bands.iter().zip(l.eq) {
        to.set(v);
    }
    p.trim.set(l.trim);
    p.surround.store(l.surround, std::sync::atomic::Ordering::Relaxed);
    p.clean.store(l.clean, std::sync::atomic::Ordering::Relaxed);
    // The number before the switch, so the sound thread never sees a gate
    // that's on with an old number.
    for (v, num, on) in [(l.gate, &p.gate_at, &p.gate_on), (l.duck, &p.duck_by, &p.duck_on), (l.limit, &p.limit_at, &p.limit_on)] {
        if let Some(v) = v {
            num.set(v);
        }
        on.store(v.is_some(), std::sync::atomic::Ordering::Release);
    }
}

impl Engine {
    fn new() -> Option<Self> {
        // SAFETY: gives null or a handle we own.
        let fx = unsafe { lantern_fx_new() };
        (!fx.is_null()).then(|| Engine { fx, lanes: BTreeMap::new(), ear: None, voice: None, talking: Arc::default() })
    }

    /// Do as told. False when PipeWire wouldn't have it.
    fn obey(&mut self, o: &Orders) -> bool {
        self.lanes.retain(|id, _| o.lanes.contains_key(id));
        self.obey_voice(o.lanes.get(fx::MIC));
        for (id, l) in o.lanes.iter().filter(|(id, _)| *id != fx::MIC) {
            if let Some((_, p)) = self.lanes.get(id) {
                set(p, l);
                continue;
            }
            let params = Arc::new(Params::default());
            set(&params, l);
            let (from, to) = fx::way(id, None);
            let (Ok(name), Ok(from), Ok(to)) = (CString::new(id.as_str()), CString::new(from), CString::new(to)) else { return false };
            let ctx = Box::into_raw(Box::new(LaneCtx { surround: (id == fx::SURROUND).then(Surround::default), cleaner: Cleaner::default(), lane: Lane::new(48000.0), params: params.clone(), talking: self.talking.clone(), hears: Hears::default() }));
            let channels = if id == fx::SURROUND { surround::CHANNELS as u32 } else { 2 };
            // SAFETY: valid C strings, and a context that outlives the streams.
            let handle = unsafe { lantern_fx_lane(self.fx, name.as_ptr(), from.as_ptr(), to.as_ptr(), channels, 1, run_lane, ctx.cast()) };
            if handle.is_null() {
                // SAFETY: nothing took it.
                drop(unsafe { Box::from_raw(ctx) });
                return false;
            }
            self.lanes.insert(id.clone(), (Piece { fx: self.fx, handle, ctx }, params));
        }
        // An ear that ended (its mic was unplugged) is let go of too.
        if self.ear.as_ref().is_some_and(|(m, p)| Some(m) != o.mic.as_ref() || !p.alive()) {
            self.ear = None;
            self.talking.hush();
        }
        if self.ear.is_none()
            && let Some(m) = &o.mic
            && let Ok(from) = CString::new(m.as_str())
        {
            let ctx = Box::into_raw(Box::new(EarCtx { talk: Talk::default(), talking: self.talking.clone() }));
            // SAFETY: as for a lane.
            let handle = unsafe { lantern_fx_ear(self.fx, from.as_ptr(), run_ear, ctx.cast()) };
            if handle.is_null() {
                // SAFETY: nothing took it.
                drop(unsafe { Box::from_raw(ctx) });
            } else {
                self.ear = Some((m.clone(), Piece { fx: self.fx, handle, ctx }));
            }
        }
        true
    }

    /// The mic's own lane. A mic can be unplugged at any time, so one that
    /// ended is let go of, and tried again while it's asked for: never a
    /// reason for the whole helper to stop.
    fn obey_voice(&mut self, l: Option<&LaneSet>) {
        let want = l.and_then(|l| Some((l.from.as_deref()?, l.voice.as_ref()?)));
        if self.voice.as_ref().is_some_and(|(m, p, _)| want.is_none_or(|(w, _)| w != m) || !p.alive()) {
            self.voice = None;
        }
        let Some((mic, v)) = want else { return };
        if let Some((_, _, p)) = &self.voice {
            p.set(v);
            return;
        }
        let params = Arc::new(VoiceParams::new(v));
        let (from, to) = fx::way(fx::MIC, Some(mic));
        let (Ok(name), Ok(from), Ok(to)) = (CString::new(fx::MIC), CString::new(from), CString::new(to)) else { return };
        let ctx = Box::into_raw(Box::new(VoiceCtx { voice: Voice::new(48000.0), params: params.clone() }));
        // SAFETY: valid C strings, and a context that outlives the streams.
        let handle = unsafe { lantern_fx_lane(self.fx, name.as_ptr(), from.as_ptr(), to.as_ptr(), 2, 0, run_voice, ctx.cast()) };
        if handle.is_null() {
            // SAFETY: nothing took it.
            drop(unsafe { Box::from_raw(ctx) });
        } else {
            self.voice = Some((mic.to_string(), Piece { fx: self.fx, handle, ctx }, params));
        }
    }

    fn alive(&self) -> bool {
        self.lanes.values().all(|(p, _)| p.alive())
    }
    /// Every lane that's there does nothing from now on (nothing new is
    /// opened), and nobody listens to the mic.
    fn let_go(&mut self, flat: &Orders) {
        self.ear = None;
        self.talking.hush();
        if let (Some((_, _, p)), Some(v)) = (&self.voice, flat.lanes.get(fx::MIC).and_then(|l| l.voice.as_ref())) {
            p.set(v);
        }
        for (id, (_, p)) in &self.lanes {
            if let Some(l) = flat.lanes.get(id) {
                set(p, l);
            }
        }
    }
    fn any_alive(&self) -> bool {
        self.lanes.values().any(|(p, _)| p.alive()) || self.voice.as_ref().is_some_and(|(_, p, _)| p.alive())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.lanes.clear();
        self.voice = None;
        self.ear = None;
        // SAFETY: every piece is gone.
        unsafe { lantern_fx_free(self.fx) }
    }
}

/// Send everything straight again, as far as PipeWire answers.
pub fn straighten(tools: &mut dyn Tools, mic: Option<&str>) {
    for _ in 0..5 {
        let Ok(text) = tools.dump() else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        let g = sg::parse(&text);
        let changes = fx::straighten(&g, mic);
        if changes.is_empty() && !g.nodes.is_empty() {
            return;
        }
        for c in &changes {
            if let Err(e) = tools.apply(c) {
                log::warn!("sound change ({}): {e}", c.kind());
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Let the end of the input be the only thing that ends the helper. At
/// log-out the desktop may tell every program to stop at once, and one that
/// went on the spot would leave its channels silent.
fn stay_for_the_end() {
    unsafe extern "C" {
        fn signal(which: i32, what: usize) -> usize;
    }
    const IGNORE: usize = 1; // SIG_IGN
    for s in [1, 2, 15] {
        // SAFETY: SIGHUP, SIGINT and SIGTERM, ignored: no code of ours runs.
        unsafe { signal(s, IGNORE) };
    }
}

/// Only one helper at a time: two doing the same lanes would play everything
/// twice, and so louder. One that's finishing (Lantern Audio was closed and
/// opened again) is waited for. The lock goes when the program does.
fn only_one(dir: Option<std::path::PathBuf>, wait: Duration) -> Result<Option<std::fs::File>, ()> {
    use std::os::unix::fs::OpenOptionsExt;
    let Some(dir) = dir.filter(|d| d.is_absolute()) else { return Ok(None) };
    let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(dir.join("lantern-audio-extras.lock")) else { return Ok(None) };
    let from = Instant::now();
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(Some(f)),
            Err(std::fs::TryLockError::WouldBlock) if from.elapsed() < wait => std::thread::sleep(Duration::from_millis(50)),
            Err(std::fs::TryLockError::WouldBlock) => return Err(()),
            // A disk that has no locks: the app itself is only there once.
            Err(_) => return Ok(None),
        }
    }
}

/// The helper's whole life. Gives its exit code.
pub fn run() -> i32 {
    stay_for_the_end();
    let Ok(_lock) = only_one(std::env::var_os("XDG_RUNTIME_DIR").map(Into::into), Duration::from_secs(10)) else {
        eprintln!("Another helper of the sound extras is still running.");
        return 1;
    };
    let Some(mut engine) = Engine::new() else {
        eprintln!("The sound extras need PipeWire.");
        return 1;
    };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut orders = Orders::default();
    let code = loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(line) => match Orders::from_line(&line) {
                Some(o) => orders = o,
                None => {
                    log::warn!("the sound extras got an order that didn't read");
                    continue;
                }
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break 0,
        }
        if !engine.obey(&orders) || !engine.alive() {
            break 3;
        }
    };
    // Lantern Audio closed, or one of the lanes broke: what the others turned
    // down comes back up the usual small steps first, not all at once.
    let flat = orders.flat();
    if flat != orders && engine.any_alive() {
        engine.let_go(&flat);
        let until = Instant::now() + fx::EASE_OFF;
        while Instant::now() < until && engine.any_alive() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // The lanes keep working until nothing goes through them.
    straighten(&mut sg::Real::default(), orders.lanes.get(fx::MIC).and_then(|l| l.from.as_deref()));
    code
}

/// Lantern Audio's end: starts the helper when there's something to do,
/// passes on what changed, and lets it go when there isn't.
#[derive(Default)]
pub struct Helper {
    child: Option<std::process::Child>,
    told: Option<String>,
    /// When it last stopped by itself; after three times in a minute it's
    /// left alone for a while.
    fell: Vec<Instant>,
}

impl Helper {
    pub fn tell(&mut self, o: &Orders) -> Result<(), String> {
        if o.lanes.is_empty() {
            self.stop();
            return Ok(());
        }
        if let Some(c) = &mut self.child
            && !matches!(c.try_wait(), Ok(None))
        {
            self.lost();
            return Err("the sound extras' helper stopped".into());
        }
        if self.child.is_none() {
            self.fell.retain(|t| t.elapsed() < Duration::from_secs(60));
            if self.fell.len() >= 3 {
                return Err("the sound extras' helper keeps stopping".into());
            }
            self.child = Some(start().inspect_err(|_| self.fell.push(Instant::now()))?);
            self.told = None;
        }
        let line = o.to_line();
        if self.told.as_ref() != Some(&line) {
            let pipe = self.child.as_mut().and_then(|c| c.stdin.as_mut());
            if pipe.is_none_or(|p| p.write_all(format!("{line}\n").as_bytes()).is_err()) {
                self.lost();
                return Err("the sound extras' helper stopped".into());
            }
            self.told = Some(line);
        }
        Ok(())
    }

    /// False when the helper should be running and isn't.
    pub fn ok(&mut self) -> bool {
        self.child.as_mut().is_none_or(|c| matches!(c.try_wait(), Ok(None)))
    }

    /// It's running (or was until just now), and this app started it.
    pub fn there(&self) -> bool {
        self.child.is_some()
    }

    fn lost(&mut self) {
        self.fell.push(Instant::now());
        self.stop();
    }

    fn stop(&mut self) {
        self.told = None;
        let Some(mut c) = self.child.take() else { return };
        // Closing its input is how it's told to end.
        drop(c.stdin.take());
        let from = Instant::now();
        // (Time to ease off, and to put the sound straight.)
        while from.elapsed() < Duration::from_secs(8) {
            if !matches!(c.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = c.kill();
        let _ = c.wait();
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The PipeWire settings the helper reads instead of a program's usual ones,
/// so its sound threads go before everything else, as PipeWire's own do
/// ([`crate::pw_config::helper_text`]). Without that a busy PC makes the
/// helper late, and all the sound with it. Only for the helper: the system
/// lets just a few threads a minute go first, and Lantern's meters and the
/// small programs it starts would use them up.
fn goes_first(run: Option<PathBuf>) -> PathBuf {
    let file = run.filter(|r| r.is_absolute()).map(|r| r.join("lantern-audio-helper.conf"));
    match file {
        Some(f) if crate::pw_config::write_if_changed(&f, &crate::pw_config::helper_text()).is_ok() => f,
        // PipeWire's own file for this (it reads its plain one where even
        // that isn't there).
        _ => "client-rt.conf".into(),
    }
}

fn start() -> Result<std::process::Child, String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let me = std::env::current_exe().map(crate::autostart::undeleted).map_err(|e| e.to_string())?;
    // (The tests are a program of their own, so they say where the app is.)
    #[cfg(test)]
    let me = std::env::var_os("LANTERN_FX_PROGRAM").map_or(me, Into::into);
    let mut c = Command::new(me);
    if std::env::var_os("PIPEWIRE_CONFIG_NAME").is_none() {
        c.env("PIPEWIRE_CONFIG_NAME", goes_first(std::env::var_os("XDG_RUNTIME_DIR").map(Into::into)));
    }
    c.arg("sound-extras")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        // Ctrl+C in a terminal stops Lantern Audio; the helper then hears
        // its input close and puts the sound right first.
        .process_group(0)
        .spawn()
        .map_err(|e| format!("the sound extras' helper couldn't start: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" {
        fn lantern_fx_store_new() -> *mut c_void;
        fn lantern_fx_store_put(s: *mut c_void, from: *const f32, frames: usize);
        fn lantern_fx_store_take(s: *mut c_void, to: *mut f32, frames: usize) -> usize;
        fn lantern_fx_store_free(s: *mut c_void);
    }

    #[test]
    fn the_store_between_a_lanes_ends_keeps_sound_whole_and_short() {
        // SAFETY: a store of ours, and slices as long as they say.
        unsafe {
            let s = lantern_fx_store_new();
            let mut next = 0f32;
            let mut put = |frames: usize| {
                let v: Vec<f32> = (0..frames * 2).map(|i| next + (i / 2) as f32).collect();
                next += frames as f32;
                lantern_fx_store_put(s, v.as_ptr(), frames);
            };
            let take = |frames: usize| {
                let mut v = vec![-1.0; frames * 2];
                let n = lantern_fx_store_take(s, v.as_mut_ptr(), frames);
                (n, v)
            };
            let (n, v) = take(256);
            assert!(n == 0 && v.iter().all(|x| *x == 0.0), "silence before anything came");
            let mut want = 0f32;
            for i in 0..2000 {
                let f = [256, 1024, 48, 1000][i % 4];
                put(f);
                let (n, v) = take(f);
                assert_eq!(n, f);
                assert!(v.chunks(2).enumerate().all(|(i, x)| x[0] == want + i as f32 && x[1] == x[0]), "in order, nothing lost");
                want += f as f32;
            }
            // Nobody took it for a long time: only the newest is played.
            for _ in 0..100 {
                put(1000);
            }
            let (n, v) = take(1000);
            assert!(n == 1000 && v[1998] - v[0] == 999.0);
            assert_eq!(take(1000).0, 0, "no delay stays behind");
            lantern_fx_store_free(s);
        }
    }

    /// Runs only with a real PipeWire (tests/pipewire_check.sh): the real
    /// helper, started by the real worker's own tools, with a tone playing
    /// into Chat.
    fn read(t: &mut sg::Real) -> sg::Graph {
        (0..20).find_map(|_| Some(sg::parse(&t.dump().ok()?)).filter(|g| !g.nodes.is_empty()).or_else(|| { std::thread::sleep(Duration::from_millis(100)); None })).expect("EXTRAS: pw-dump never read")
    }

    /// The worker's round, until it settles.
    fn settle(t: &mut sg::Real, r: &mut fx::Runner, m: &sg::Mixer, kept: &[String], what: &str) {
        let from = Instant::now();
        let mut last = String::new();
        while from.elapsed() < Duration::from_secs(20) {
            let mut g = read(t);
            let look = r.look(&g, &m.fx, kept, false, Instant::now());
            if let Err(e) = t.extras(&look.orders) { last = e }
            g.through = look.through.clone();
            let c = sg::plan(&g, m, Some("pretend_mic"), Some("pretend_headphones"));
            for x in &c {
                if let Err(e) = t.apply(x) { last = e }
            }
            if c.is_empty() && !look.soon {
                return;
            }
            last = format!("{last} {:?} {c:?}", look.through);
            std::thread::sleep(Duration::from_millis(200));
        }
        panic!("EXTRAS: never settled ({what}): {last}")
    }

    /// The surround output on a real PipeWire: each speaker's sound, mixed
    /// down plainly without the helper and turned for two ears with it. And
    /// noise removal: hiss goes, and comes back when it's off.
    #[test]
    #[ignore = "needs PipeWire; run by tests/pipewire_check.sh"]
    fn live_surround_and_noise_removal_on_a_real_pipewire() {
        use std::process::{Command, Stdio};
        let mut t = sg::Real::default();
        let mut r = fx::Runner::default();
        let mut m = sg::Mixer::default();
        let rate = read(&mut t).forced_rate.unwrap_or(48_000);
        let play = |to: &str, file: &str, more: &[&str]| {
            Command::new("pw-play").args(["--target", to]).args(more).arg(file).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("SURROUND: pw-play")
        };
        // Each ear's loudness (RMS, dB) over the last second of a recording.
        let ears = |node: &str, wait: u64| {
            let e = Exact::start("ears", node, rate);
            std::thread::sleep(Duration::from_millis(wait));
            let s = e.stop();
            let s = &s[s.len().saturating_sub(rate as usize * 2)..];
            assert!(s.len() > rate as usize, "SURROUND: too short a recording of {node}");
            [0, 1].map(|ear| crate::dsp::db((s.iter().skip(ear).step_by(2).map(|x| x * x).sum::<f32>() / (s.len() / 2) as f32).sqrt()))
        };
        let near = |a: [f32; 2], b: [f32; 2]| (0..2).all(|i| (a[i] - b[i]).abs() < 0.7 || (a[i] < -80.0 && b[i] < -80.0));
        let game = crate::pw_config::channel_node(4);
        let places = "FL,FR,FC,LFE,RL,RR,SL,SR";
        for (name, place) in [("front left", 0), ("centre", 2), ("bass", 3), ("rear right", 5), ("side left", 6)] {
            // What src/surround.rs makes of the same tone.
            let want = |on: bool| {
                let mut s = Surround::default();
                s.set_rate(rate as f32);
                let mut out = Vec::new();
                for block in 0..rate as usize * 3 / 256 {
                    let mut b = vec![0.0f32; 256 * 8];
                    for i in 0..256 {
                        b[i * 8 + place] = 0.5 * ((block * 256 + i) as f32 % rate as f32 / rate as f32 * 440.0 * std::f32::consts::TAU).sin();
                    }
                    s.run(&mut b, on);
                    out.extend_from_slice(&b[..512]);
                }
                let s = &out[out.len() - rate as usize * 2..];
                [0, 1].map(|ear| crate::dsp::db((s.iter().skip(ear).step_by(2).map(|x| x * x).sum::<f32>() / rate as f32).sqrt()))
            };
            m.fx.surround = false;
            settle(&mut t, &mut r, &m, &[], "surround off");
            let mut p = play(&crate::pw_config::surround_node(), &format!("speaker{place}.wav"), &["--channel-map", places]);
            std::thread::sleep(Duration::from_millis(700));
            let plain = ears(&game, 1800);
            m.fx.surround = true;
            settle(&mut t, &mut r, &m, &[], "surround on");
            // (It eases in over a second.)
            std::thread::sleep(Duration::from_millis(1300));
            let turned = ears(&game, 1800);
            let _ = p.kill();
            let _ = p.wait();
            println!("SURROUND ok   {name}: plain {plain:.1?} dB, for two ears {turned:.1?} dB (worked out: {:.1?} and {:.1?})", want(false), want(true));
            assert!(near(plain, want(false)), "SURROUND: {name} mixed down plainly");
            assert!(near(turned, want(true)), "SURROUND: {name} for two ears");
        }
        // A stereo app, only noted.
        let mut p = play(&crate::pw_config::surround_node(), "longtone.wav", &[]);
        std::thread::sleep(Duration::from_millis(700));
        let two = ears(&game, 1800);
        m.fx.surround = false;
        settle(&mut t, &mut r, &m, &[], "surround off with stereo");
        println!("SURROUND ok   a -9 dB stereo tone: {two:.1?} dB for two ears, {:.1?} dB plain", ears(&game, 1800));
        let _ = p.kill();
        let _ = p.wait();
        // Off, and nothing of it is left.
        settle(&mut t, &mut r, &m, &[], "surround off at the end");
        assert!(read(&mut t).nodes.iter().all(|n| !n.name.contains("fxrun")), "SURROUND: the helper stayed");

        // Noise removal, in Music.
        let mut p = play(&crate::pw_config::channel_node(2), "hiss.wav", &[]);
        std::thread::sleep(Duration::from_millis(700));
        m.fx.ch[3].eq[5] = 0.5;
        settle(&mut t, &mut r, &m, &[], "a lane for Music");
        let music = fx::sink("music");
        let before = ears(&music, 2000);
        m.fx.ch[3].clean = true;
        settle(&mut t, &mut r, &m, &[], "noise removal on");
        // (It takes some seconds to be sure of plain hiss, but then it's sure
        // every time.)
        let cleaned = ears(&music, 9000);
        // The sound ends for a while (silence must not be hard work), and
        // comes back.
        let _ = p.kill();
        let _ = p.wait();
        std::thread::sleep(Duration::from_millis(4000));
        assert!(t.extras_ok(), "SURROUND: the helper stopped in the silence");
        let mut p = play(&crate::pw_config::channel_node(2), "hiss.wav", &[]);
        std::thread::sleep(Duration::from_millis(700));
        m.fx.ch[3].clean = false;
        settle(&mut t, &mut r, &m, &[], "noise removal off");
        let after = ears(&music, 3000);
        let _ = p.kill();
        let _ = p.wait();
        println!("SURROUND ok   noise removal takes hiss from {before:.1?} to {cleaned:.1?} dB, and off it's {after:.1?} dB again");
        assert!(before[0] > -40.0 && cleaned[0] < before[0] - 25.0 && cleaned[1] < before[1] - 25.0 && near(before, after), "SURROUND: noise removal");
        m.fx = Default::default();
        settle(&mut t, &mut r, &m, &[], "all off");
        println!("SURROUND PASSED");
    }

    #[test]
    #[ignore = "needs PipeWire; run by tests/pipewire_check.sh"]
    fn live_extras_on_a_real_pipewire() {
        let mut t = sg::Real::default();
        let mut r = fx::Runner::default();
        // (Only a Beacn mic is ever listened to; this one isn't.)
        r.ear_on = Some("pretend_mic".into());
        let mut m = sg::Mixer::default();
        // What the app keeps in place.
        let kept = std::cell::RefCell::new(Vec::<String>::new());
        let mut settle = |t: &mut sg::Real, m: &sg::Mixer, what: &str| settle(t, &mut r, m, &kept.borrow(), what);
        let level = |node: &str| {
            let mut c = crate::link_audio::Capture::opened(node, true);
            std::thread::sleep(Duration::from_millis(1800));
            let mut peak = 0i32;
            while let Some(b) = c.take_block() {
                // (The first blocks can be from before.)
                peak = peak.max(b.iter().map(|s| i32::from(*s).abs()).max().unwrap_or(0));
            }
            20.0 * (peak.max(1) as f32 / 32768.0).log10()
        };
        let (you, stream_mix) = (crate::pw_config::mix_node(0), crate::pw_config::mix_node(1));
        let near = |a: f32, b: f32| (a - b).abs() < 1.0;
        // Chat's faders all the way up, so the tone reaches both mixes as
        // loud as it's played (-6 dB).
        (m.you[2], m.stream[2], m.you[0]) = (1.0, 1.0, 1.0);
        settle(&mut t, &m, "plain");
        let plain = level(&you);
        assert!(near(plain, -6.0) && near(level(&stream_mix), -6.0), "EXTRAS: the tone should be at -6 dB, not {plain}");
        // What turning each one on and off does to a steady tone, as the app
        // does it (each set so that it leaves the tone alone).
        for (what, ch, limit) in [("EQ", Some(0), false), ("gate", Some(1), false), ("dip", Some(2), false), ("limiter", None, true), ("sound for listening", Some(3), false)] {
            // First as someone who never used it, then as the app does from
            // then on, with its way through kept in place.
            for (turn, on) in [("first on", true), ("off", false), ("on", true), ("off again", false)] {
                m.fx = Default::default();
                if on {
                    m.fx.limit = limit;
                    m.fx.limit_at = -1.0;
                    match ch {
                        Some(0) => m.fx.ch[2].eq[5] = -12.0,
                        Some(1) => (m.fx.ch[2].gate, m.fx.ch[2].gate_at) = (true, -50.0),
                        // (It leaves the tone alone, in the headphones.)
                        Some(3) => (m.fx.hear.sound, m.fx.hear.strength) = ("soft".into(), 1.0),
                        Some(_) => (m.fx.ch[2].duck, m.fx.ch[2].duck_by) = (true, 12.0),
                        None => {}
                    }
                    *kept.borrow_mut() = vec![if limit { fx::STREAM } else if ch == Some(3) { fx::HEAR } else { "chat" }.to_string()];
                }
                let ears = Listen::start(if limit { &stream_mix } else if ch == Some(3) { "pretend_headphones" } else { &you });
                std::thread::sleep(Duration::from_millis(500));
                settle(&mut t, &m, what);
                std::thread::sleep(Duration::from_millis(700));
                let (l, missing) = ears.stop();
                assert!(missing < 60, "EXTRAS: the sound system stood still for {missing} ms ({what} {turn})");
                // (Not the first blocks, which can be from before.)
                let l = &l[20..];
                let low: Vec<usize> = (0..l.len()).filter(|i| l[*i] < -12.0).collect();
                let (silent, loudest) = (l.iter().filter(|x| **x < -80.0).count(), l.iter().copied().fold(-200.0, f32::max));
                println!(
                    "EXTRAS gap  {what} {turn}: {} ms more than 6 dB down ({} ms silent), from {} to {} ms of {}; loudest {loudest:.1} dB",
                    low.len() * 5, silent * 5, low.first().unwrap_or(&0) * 5, low.last().unwrap_or(&0) * 5, l.len() * 5
                );
                assert!(loudest < -4.0, "EXTRAS: turning the {what} {turn} jumps to {loudest} dB");
                let most = if turn == "first on" { 500 } else { 10 };
                assert!(low.len() * 5 <= most, "EXTRAS: turning the {what} {turn} leaves a hole of {} ms", low.len() * 5);
            }
            // Back to someone who never used any.
            kept.borrow_mut().clear();
            settle(&mut t, &m, "never used");
        }
        // The tone is 440 Hz: cut the bands around it.
        m.fx.ch[2].eq = [-12.0, -12.0, -12.0, 0.0, 0.0, 0.0];
        settle(&mut t, &m, "EQ on");
        assert!(used_by_chat(&read(&mut t)), "EXTRAS: Chat doesn't go through its extras");
        let cut = level(&you);
        println!("EXTRAS ok   the EQ cuts the tone ({plain:.1} to {cut:.1} dB)");
        assert!(cut < plain - 8.0 && cut > plain - 30.0, "EXTRAS: {plain} to {cut} dB");
        // And bands far from it leave it alone, on the same way through.
        m.fx.ch[2].eq = [0.0, 0.0, 0.0, 0.0, 0.0, -12.0];
        settle(&mut t, &m, "EQ far away");
        let far = level(&you);
        assert!(near(far, plain), "EXTRAS: the top band alone moved the tone: {plain} to {far} dB");

        // The sound picked for listening: in the headphones, not in Your mix.
        m.fx = Default::default();
        settle(&mut t, &m, "no sound picked");
        let ears = level("pretend_headphones");
        (m.fx.hear.sound, m.fx.hear.strength) = ("less-boom".into(), 1.0);
        settle(&mut t, &m, "a sound picked");
        std::thread::sleep(Duration::from_millis(500));
        let (picked, mix) = (level("pretend_headphones"), level(&you));
        println!("EXTRAS ok   a picked sound is heard ({ears:.1} to {picked:.1} dB) and Your mix stays at {mix:.1} dB");
        assert!(near(ears, plain) && near(mix, plain) && picked < plain - 1.5 && picked > plain - 12.0, "EXTRAS: a picked sound: {ears} to {picked}, mix {mix} dB");

        // The gate, with the channel itself turned down to about -37 dB
        // (0.3 cubed) before its extras hear it.
        let chat = read(&mut t).by_name("lantern_audio.channel.chat").expect("EXTRAS: Chat").id;
        t.apply(&sg::Change::Level { id: chat, level: 0.3 }).unwrap();
        m.fx = Default::default();
        (m.fx.ch[2].gate, m.fx.ch[2].gate_at) = (true, -50.0);
        settle(&mut t, &m, "gate under the tone");
        let open = level(&you);
        m.fx.ch[2].gate_at = -25.0;
        settle(&mut t, &m, "gate over the tone");
        std::thread::sleep(Duration::from_millis(600));
        let shut = level(&you);
        println!("EXTRAS ok   the gate leaves a sound over its level alone ({open:.1} dB) and silences one under it ({shut:.1} dB)");
        assert!(near(open, -6.0 - 31.4) && shut < -80.0, "EXTRAS: gate open {open}, shut {shut} dB");
        t.apply(&sg::Change::Level { id: chat, level: 1.0 }).unwrap();

        // Dipping while someone talks: a tone played into the pretend mic
        // is the voice.
        m.fx = Default::default();
        (m.fx.ch[2].duck, m.fx.ch[2].duck_by) = (true, 12.0);
        settle(&mut t, &m, "dip, nobody talking");
        let quiet = level(&you);
        let mut voice = Voice::start();
        std::thread::sleep(Duration::from_millis(700));
        let dipped = level(&you);
        voice.stop();
        // (The voice is held for 0.7 s, then it's back up 3 dB at a time.)
        std::thread::sleep(Duration::from_millis(2500));
        let after = level(&you);
        println!("EXTRAS ok   it dips while someone talks and comes back ({quiet:.1}, {dipped:.1}, {after:.1} dB)");
        assert!(near(quiet, -6.0) && near(dipped, -18.0) && near(after, -6.0), "EXTRAS: dip {quiet}, {dipped}, {after} dB");

        // The Stream mix's limit: the tone above it comes out at the limit,
        // and the tone below it comes out as it was. (-20 is the lowest the
        // app and the helper take: anything lower is held at -20.)
        m.fx = Default::default();
        (m.fx.limit, m.fx.limit_at) = (true, -20.0);
        settle(&mut t, &m, "limiter on");
        let g = read(&mut t);
        assert!(g.nodes.iter().any(|n| n.name == "lantern_audio.route.chat.stream.out" && n.sends_to == [fx::sink(fx::STREAM)]), "EXTRAS: Chat doesn't go through the limiter");
        // What gets past the limiter is recorded at the sound system's own
        // rate. At any other rate it would be converted, and converting a
        // tone that starts at once (or that a recording joins in the middle)
        // pushes its first bit up to half a dB over its own peak, which isn't
        // what the limiter let through (it's 96 kHz here, and Lantern's own
        // listening is 48).
        let rate = g.forced_rate.unwrap_or(48_000);
        let most = |s: &[f32]| crate::dsp::db(s.iter().fold(0.0f32, |a, x| a.max(x.abs())));
        // First the steady tone, once the limit has come all the way down.
        std::thread::sleep(Duration::from_millis(1000));
        let ear = Exact::start("steady", &stream_mix, rate);
        std::thread::sleep(Duration::from_millis(2000));
        let held = ear.stop();
        let stream = most(&held);
        println!("EXTRAS steady: {} ms of the tone at {rate} Hz, {stream:.3} dB at most out of the limiter", held.len() as u64 / 2 * 1000 / u64::from(rate));
        assert!(held.len() as u64 / 2 > u64::from(rate) / 2, "EXTRAS: the recording of the limited tone is too short");
        assert!((-20.6..=-19.99).contains(&stream), "EXTRAS: a steady tone comes out of the limiter at {stream} dB");
        // A sudden loud sound after a quiet spell, from its very first bit,
        // and then held: not one sample may get past.
        let chat = g.by_name("lantern_audio.channel.chat").expect("EXTRAS: Chat").id;
        for turn in 1..=3 {
            t.apply(&sg::Change::Mute { id: chat, on: true }).unwrap();
            std::thread::sleep(Duration::from_millis(1500));
            let ears = [Exact::start("before", &fx::sink(fx::STREAM), rate), Exact::start("after", &stream_mix, rate)];
            std::thread::sleep(Duration::from_millis(1000));
            t.apply(&sg::Change::Mute { id: chat, on: false }).unwrap();
            std::thread::sleep(Duration::from_millis(2000));
            let [before, after] = ears.map(Exact::stop);
            let over = after.iter().position(|x| crate::dsp::db(x.abs()) > -19.99);
            println!(
                "EXTRAS burst {turn} at {rate} Hz: into the limiter {:.2} dB at most, sound at {}; out of it {:.3} dB at most, sound at {}; first sample over the limit: {:?}",
                most(&before), spans(&before, rate), most(&after), spans(&after, rate), over.map(|i| i as u64 / 2 * 1000 / u64::from(rate))
            );
            assert!(most(&before) > -7.0 && most(&after) > -20.6, "EXTRAS: the burst never came");
            // Recording since before it came, or its first bit was missed.
            for s in [&before, &after] {
                let first = s.iter().position(|x| x.abs() > 0.001).unwrap_or(0) as u64 / 2 * 1000 / u64::from(rate);
                assert!(first >= 200, "EXTRAS: the recording began only {first} ms before the burst");
            }
            assert!(over.is_none(), "EXTRAS: a sudden sound got past the limiter");
        }
        m.fx.limit_at = -1.0;
        settle(&mut t, &m, "limiter over the tone");
        std::thread::sleep(Duration::from_millis(1000));
        let under = level(&stream_mix);
        println!("EXTRAS ok   the limiter holds a -6 dB tone at {stream:.1} dB with a limit of -20, and leaves it at {under:.1} dB with a limit of -1");
        assert!(near(under, -6.0), "EXTRAS: not limited, the tone comes out at {under} dB");
        assert!(near(level(&you), -6.0), "EXTRAS: the limiter is only for the Stream mix");
        m.fx.limit_at = -20.0;
        settle(&mut t, &m, "limiter back on");
        // The helper is killed: straight again, and the helper back.
        let killed = std::process::Command::new("pkill").args(["-KILL", "-f", "sound-extras"]).status().is_ok_and(|s| s.success());
        assert!(killed && { std::thread::sleep(Duration::from_millis(200)); !t.extras_ok() }, "EXTRAS: the helper wasn't there to stop");
        let mut g = read(&mut t);
        assert!(r_through_is_empty(&g), "EXTRAS: its streams stayed");
        g.through.clear();
        // Back in small steps, as the worker makes them.
        let ears = Listen::start(&stream_mix);
        let mut silent = vec![fx::STREAM.to_string()];
        for turn in 0.. {
            let mut c = sg::plan(&g, &m, Some("pretend_mic"), Some("pretend_headphones"));
            let more = sg::climb(&g, &mut c, &std::mem::take(&mut silent), &[fx::STREAM.to_string()], true);
            sg::quieter_first(&g, &mut c);
            for x in &c {
                t.apply(x).unwrap();
            }
            if !more {
                break;
            }
            assert!(turn < 60, "EXTRAS: still climbing");
            std::thread::sleep(Duration::from_millis(120));
            g = read(&mut t);
            g.through.clear();
        }
        std::thread::sleep(Duration::from_millis(500));
        let (l, _) = ears.stop();
        // (Under -30 dB a fader's step is more than 3 dB.)
        let heard: Vec<f32> = l.iter().copied().filter(|x| *x > -30.0).collect();
        let step = heard.windows(20).map(|w| w[19] - w[0]).fold(0.0f32, f32::max);
        let back = level(&crate::pw_config::mix_node(1));
        println!("EXTRAS ok   with the helper gone the sound goes straight ({back:.1} dB), at most {step:.1} dB louder in 100 ms");
        assert!(near(back, -6.0) && step < 6.0, "EXTRAS: {back} dB, in steps of {step}");
        settle(&mut t, &m, "helper back");
        // Lantern Audio goes away: the helper hears it and puts it straight,
        // and what the limiter held down comes up in small steps.
        let ears = Listen::start(&stream_mix);
        std::thread::sleep(Duration::from_millis(500));
        drop(t);
        std::thread::sleep(Duration::from_millis(700));
        let (l, _) = ears.stop();
        let heard: Vec<f32> = l[20..].iter().copied().filter(|x| *x > -40.0).collect();
        let step = heard.windows(25).map(|w| w[24] - w[0]).fold(0.0f32, f32::max);
        println!("EXTRAS closing: from {:.1} to {:.1} dB, at most {step:.1} dB in 120 ms", heard[0], heard[heard.len() - 1]);
        assert!(near(heard[0], -20.0) && near(heard[heard.len() - 1], -6.0) && step < 5.0, "EXTRAS: closing jumps by {step} dB");
        let mut t = sg::Real::default();
        std::thread::sleep(Duration::from_secs(1));
        assert!(fx::straighten(&read(&mut t), None).is_empty(), "EXTRAS: the helper left without putting the sound straight");
        println!("EXTRAS ok   when Lantern Audio stops, the sound goes straight by itself");
        println!("EXTRAS PASSED");
    }

    /// What a sink plays, sample by sample, at the sound system's own rate:
    /// recorded by PipeWire's own recorder, so nothing of ours touches it.
    struct Exact(std::process::Child, String);

    impl Exact {
        fn start(name: &str, node: &str, rate: u32) -> Self {
            let file = format!("exact-{name}.wav");
            let _ = std::fs::remove_file(&file);
            let c = std::process::Command::new("pw-record")
                .args(["--target", node, "--rate", &rate.to_string(), "--channels", "2", "--format", "f32"])
                .args(["-P", "{ stream.capture.sink = true node.dont-fallback = true }", &file])
                .stdout(std::process::Stdio::null())
                .spawn()
                .expect("EXTRAS: pw-record");
            Exact(c, file)
        }
        fn stop(mut self) -> Vec<f32> {
            let _ = std::process::Command::new("kill").arg(self.0.id().to_string()).status();
            let _ = self.0.wait();
            samples(&std::fs::read(&self.1).expect("EXTRAS: the recording"))
        }
    }

    /// The samples of a 32-bit float WAV file.
    fn samples(b: &[u8]) -> Vec<f32> {
        let mut at = 12;
        while at + 8 <= b.len() {
            let size = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
            if &b[at..at + 4] == b"data" {
                let end = if size == 0 { b.len() } else { (at + 8).saturating_add(size).min(b.len()) };
                return b[at + 8..end].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
            }
            at += 8 + size + size % 2;
        }
        panic!("EXTRAS: the recording has no sound in it")
    }

    /// Every processor core busy with something else: a tone has no holes,
    /// straight to the headphones, through the channels, and through an EQ in
    /// the helper. (Needs a system that lets sound threads go first, as
    /// desktops do; it says so and only shows the numbers where it doesn't.)
    /// Any mic, on a real PipeWire: nothing hears it before it's picked, then
    /// its voice work is in what the mixes get, it goes when it's unplugged
    /// and comes back with it, and it's heard straight without the helper.
    #[test]
    #[ignore = "needs PipeWire; run by tests/pipewire_check.sh"]
    fn live_any_mic_on_a_real_pipewire() {
        use std::process::{Child, Command, Stdio};
        const MIC: &str = "alsa_input.pretend_headset";
        /// A headset's mic with somebody saying one long note into it.
        fn plug(name: &str) -> Child {
            let props = format!("{{ media.class = Audio/Source node.name = {name} node.description = Headset }}");
            Command::new("pw-play").args(["-P", &props, "--target", "0", "monotone.wav"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("ANYMIC: pw-play")
        }
        let mut t = sg::Real::default();
        let mut r = fx::Runner::default();
        let mut m = sg::Mixer::default();
        (m.stream[1], m.stream[0]) = (1.0, 1.0);
        let stream = crate::pw_config::mix_node(1);
        // The worker's round, with the person's pick.
        let mut go = |t: &mut sg::Real, m: &sg::Mixer, pick: Option<&str>, done: &dyn Fn(&sg::Graph) -> bool, what: &str| {
            let from = Instant::now();
            loop {
                let mut g = sg::Graph { mic_pick: pick.map(String::from), ..read(t) };
                let look = r.look(&g, &m.fx, &[], false, Instant::now());
                let e = t.extras(&look.orders);
                g.through = look.through.clone();
                let c = sg::plan(&g, m, g.my_mic().map(|n| n.name.clone()).as_deref(), Some("pretend_headphones"));
                for x in &c {
                    let _ = t.apply(x);
                }
                if c.is_empty() && !look.soon && done(&g) {
                    return g;
                }
                assert!(from.elapsed() < Duration::from_secs(20), "ANYMIC: never settled ({what}): {e:?} {:?} {c:?}", look.orders);
                std::thread::sleep(Duration::from_millis(200));
            }
        };
        let level = |node: &str, sink: bool| {
            let mut c = crate::link_audio::Capture::opened(node, sink);
            std::thread::sleep(Duration::from_millis(1800));
            let mut all = Vec::new();
            while let Some(b) = c.take_block() {
                all.extend(b.iter().map(|s| f32::from(*s) / 32768.0));
            }
            let end = &all[all.len() / 2..];
            crate::dsp::db((end.iter().map(|x| x * x).sum::<f32>() / end.len().max(1) as f32).sqrt())
        };
        let mut mic = plug(MIC);
        let there = |g: &sg::Graph| g.by_name(MIC).is_some();
        m.fx.voice = Some(crate::voice::VoiceSet::flat());
        let g = go(&mut t, &m, None, &there, "not picked");
        assert!(g.my_mic().is_none() && level(&stream, true) < -70.0, "ANYMIC: a mic nobody picked is heard");
        println!("ANYMIC ok   nothing hears it before it's picked");
        let worked = |g: &sg::Graph| g.mic_heard().is_some_and(|h| h.1);
        go(&mut t, &m, Some(MIC), &worked, "picked");
        std::thread::sleep(Duration::from_millis(500));
        let plain = level(&stream, true);
        assert!(plain > -30.0, "ANYMIC: picked, but the stream gets {plain:.1} dB");
        let gain = |db: f64| crate::voice::VoiceSet::read(|k| match k {
            "mic.gain" => Some(db),
            k if k.ends_with(".on") => Some(0.0),
            _ => None,
        });
        m.fx.voice = Some(gain(6.0));
        go(&mut t, &m, Some(MIC), &worked, "turned up");
        std::thread::sleep(Duration::from_millis(800));
        let up = level(&stream, true);
        println!("ANYMIC ok   the stream gets {plain:.1} dB, and {up:.1} dB with 6 dB of gain");
        assert!((up - plain - 6.0).abs() < 1.0, "ANYMIC: the gain");
        // Another one is picked, and the first again.
        const SECOND: &str = "alsa_input.pretend_webcam";
        let mut second = plug(SECOND);
        go(&mut t, &m, Some(MIC), &|g| g.by_name(SECOND).is_some(), "a second one plugged in");
        for (name, what) in [(SECOND, "the second picked"), (MIC, "the first again")] {
            go(&mut t, &m, Some(name), &|g| worked(g) && g.my_mic().is_some_and(|n| n.name == name), what);
            std::thread::sleep(Duration::from_millis(800));
            let now = level(&stream, true);
            println!("ANYMIC ok   {what}: {now:.1} dB");
            assert!((now - up).abs() < 1.0, "ANYMIC: {what}");
        }
        let _ = second.kill();
        let _ = second.wait();
        // Unplugged, with nothing left of it, and plugged in again.
        let _ = mic.kill();
        let _ = mic.wait();
        go(&mut t, &m, Some(MIC), &|g| g.by_name(MIC).is_none() && g.mic_heard().is_none(), "unplugged");
        assert!(level(&stream, true) < -70.0);
        mic = plug(MIC);
        go(&mut t, &m, Some(MIC), &worked, "plugged in again");
        std::thread::sleep(Duration::from_millis(800));
        let back = level(&stream, true);
        println!("ANYMIC ok   unplugged and back: {back:.1} dB");
        assert!((back - up).abs() < 1.0, "ANYMIC: plugged in again");
        // Without the helper it's heard straight.
        m.fx.voice = None;
        go(&mut t, &m, Some(MIC), &|g| g.mic_heard().is_some_and(|h| !h.1), "without voice work");
        std::thread::sleep(Duration::from_millis(500));
        let raw = level(&stream, true);
        println!("ANYMIC ok   straight: {raw:.1} dB");
        assert!((raw - plain).abs() < 1.5, "ANYMIC: straight");
        let _ = mic.kill();
        let _ = mic.wait();
        println!("ANYMIC PASSED");
    }

    #[test]
    #[ignore = "needs PipeWire; run by tests/pipewire_check.sh"]
    fn live_a_busy_computer_on_a_real_pipewire() {
        use std::process::{Command, Stdio};
        /// The most urgent way a program's threads are run (0: none goes first).
        fn first(pid: u32) -> u32 {
            let tasks = std::fs::read_dir(format!("/proc/{pid}/task")).expect("BUSY: the program's threads");
            tasks
                .flatten()
                .filter_map(|t| std::fs::read_to_string(t.path().join("stat")).ok())
                .filter_map(|s| s.rsplit_once(')')?.1.split_whitespace().nth(37)?.parse::<u32>().ok())
                .max()
                .unwrap_or(0)
        }
        fn helper() -> Option<u32> {
            let out = Command::new("pgrep").args(["-n", "-f", "lantern-audio sound-extras"]).output().ok()?;
            String::from_utf8_lossy(&out.stdout).trim().parse().ok()
        }
        // Holes of a millisecond and more in ten seconds of the tone.
        let holes = |name: &str, node: &str| {
            let e = Exact::start(name, node, 48000);
            std::thread::sleep(Duration::from_secs(10));
            let s = e.stop();
            let left: Vec<f32> = s.chunks_exact(2).map(|c| c[0].abs()).collect();
            let from = left.iter().position(|x| *x > 0.01).expect("BUSY: no sound at all");
            let to = left.iter().rposition(|x| *x > 0.01).unwrap_or(0);
            let (mut n, mut total, mut run) = (0, 0, 0);
            for x in &left[from..=to] {
                if *x < 1e-4 {
                    run += 1;
                } else {
                    if run >= 48 {
                        (n, total) = (n + 1, total + run / 48);
                    }
                    run = 0;
                }
            }
            println!("BUSY {name}: {n} holes, {total} ms in all, in {} ms", (to - from) / 48);
            total
        };
        let cores = std::thread::available_parallelism().map_or(4, usize::from);
        let mut busy: Vec<_> = (0..cores * 3).map(|_| Command::new("sh").args(["-c", "while :; do :; done"]).spawn().expect("BUSY: sh")).collect();
        let play = |to: &str| Command::new("pw-play").args(["--target", to, "longtone.wav"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("BUSY: pw-play");
        let mut plain = play("pretend_headphones");
        std::thread::sleep(Duration::from_secs(1));
        let without = holes("without-lantern", "pretend_headphones");
        let player_first = first(plain.id()) > 0;
        let _ = plain.kill();
        let _ = plain.wait();

        let (mut t, mut r, mut m) = (sg::Real::default(), fx::Runner::default(), sg::Mixer::default());
        m.you[2] = 1.0;
        settle(&mut t, &mut r, &m, &[], "plain");
        let channels = holes("through-the-channels", "pretend_headphones");
        m.fx.ch[2].eq[5] = -12.0;
        settle(&mut t, &mut r, &m, &[], "EQ");
        let with = holes("through-the-helper", "pretend_headphones");
        let helper_first = helper().is_some_and(|p| first(p) > 0);
        for b in &mut busy {
            let _ = b.kill();
            let _ = b.wait();
        }
        println!("BUSY sound threads go first: PipeWire's own player {player_first}, the helper {helper_first}");
        assert_eq!(helper_first, player_first, "BUSY: the helper is run like PipeWire's own programs");
        if player_first {
            assert!(channels <= without + 10 && with <= without + 10, "BUSY: holes: {without} without, {channels} with the channels, {with} with the helper");
        }
        println!("BUSY PASSED");
    }

    /// When there's sound in it (over -60 dB), as "from-to ms (loudest)".
    fn spans(s: &[f32], rate: u32) -> String {
        let block = rate as usize / 1000 * 2 * 5;
        let l: Vec<f32> = s.chunks(block).map(|c| crate::dsp::db(c.iter().fold(0.0f32, |a, x| a.max(x.abs())))).collect();
        let mut out: Vec<(usize, usize, f32)> = Vec::new();
        for (i, x) in l.iter().enumerate().filter(|(_, x)| **x > -60.0) {
            match out.last_mut() {
                Some(o) if o.1 == i => (o.1, o.2) = (i + 1, o.2.max(*x)),
                _ => out.push((i, i + 1, *x)),
            }
        }
        out.iter().map(|(a, b, x)| format!("{}-{} ms ({x:.2})", a * 5, b * 5)).collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn a_second_helper_waits_for_the_first() {
        let d = std::env::temp_dir().join(format!("lantern-lock-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let first = only_one(Some(d.clone()), Duration::ZERO).unwrap();
        assert!(first.is_some() && only_one(Some(d.clone()), Duration::from_millis(120)).is_err());
        let end = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        assert!(only_one(Some(d.clone()), Duration::from_secs(8)).unwrap().is_some());
        end.join().unwrap();
        assert!(only_one(None, Duration::ZERO).unwrap().is_none() && only_one(Some(d.join("not/there")), Duration::ZERO).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_live_tests_own_reading_is_right() {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        wav.extend([16u32.to_le_bytes().as_slice(), &[0; 16], b"fact", &4u32.to_le_bytes(), &[0; 4], b"data", &16u32.to_le_bytes()].concat());
        for x in [0.0f32, 0.5, -1.0, 0.25] {
            wav.extend(x.to_le_bytes());
        }
        assert_eq!(samples(&wav), [0.0, 0.5, -1.0, 0.25]);
        let mut s = vec![0.0f32; 96 * 2 * 100];
        s[96 * 2 * 10..96 * 2 * 15].fill(0.1);
        s[96 * 2 * 50..96 * 2 * 100].fill(-0.5);
        assert_eq!(spans(&s, 96_000), "10-15 ms (-20.00), 50-100 ms (-6.02)");
    }

    /// The loudest of every 5 ms a sink plays, one after another.
    struct Listen {
        on: Arc<std::sync::atomic::AtomicBool>,
        work: std::thread::JoinHandle<(Vec<f32>, u64)>,
    }

    impl Listen {
        fn start(node: &str) -> Self {
            let mut c = crate::link_audio::Capture::opened(node, true);
            let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let still = on.clone();
            let work = std::thread::spawn(move || {
                let mut out = Vec::new();
                let mut since: Option<(Instant, Instant)> = None;
                while still.load(std::sync::atomic::Ordering::Relaxed) {
                    while let Some(b) = c.take_block() {
                        since = Some((since.map_or_else(Instant::now, |s| s.0), Instant::now()));
                        let peak = b.iter().map(|s| i32::from(*s).abs()).max().unwrap_or(0);
                        out.push(20.0 * (peak as f32 / 32768.0).max(1e-9).log10());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                assert_eq!(c.dropped(), 0, "EXTRAS: the test itself missed some sound");
                // Time that went by without any sound coming, not even silence.
                let took = since.map_or(0, |(a, b)| (b - a).as_millis() as u64);
                let missing = took.saturating_sub(out.len() as u64 * 5);
                (out, missing)
            });
            Listen { on, work }
        }
        /// Gives the time that's missing from it too (ms).
        fn stop(self) -> (Vec<f32>, u64) {
            self.on.store(false, std::sync::atomic::Ordering::Relaxed);
            self.work.join().expect("EXTRAS: listening")
        }
    }

    /// A tone played into the pretend mic. It's a source, so the sound
    /// system won't link a player to it by itself: pw-link does.
    struct Voice(std::process::Child);

    impl Voice {
        fn start() -> Self {
            use std::process::{Command, Stdio};
            let quiet = |c: &mut Command| c.stdout(Stdio::null()).stderr(Stdio::null()).stdin(Stdio::null()).status().is_ok_and(|s| s.success());
            let player = Command::new("pw-play")
                .args(["--target", "0", "-P", "{ node.name = \"pretend_voice\" }", "longtone.wav"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("EXTRAS: pw-play");
            for side in ["FL", "FR"] {
                let linked = (0..50).any(|_| {
                    std::thread::sleep(Duration::from_millis(100));
                    quiet(Command::new("pw-link").args([format!("pretend_voice:output_{side}"), format!("pretend_mic:input_{side}")]))
                });
                assert!(linked, "EXTRAS: the pretend voice never reached the pretend mic");
            }
            Voice(player)
        }
        fn stop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    impl Drop for Voice {
        fn drop(&mut self) {
            self.stop();
        }
    }

    /// The very functions PipeWire calls, with a mic that ends its voice in
    /// every way a mic can. The dip must always let go, in small steps.
    #[test]
    fn a_dip_always_lets_go_whatever_the_mic_does() {
        const BEAT: usize = 1024;
        let hum = |amp: f32, ears: usize| -> Vec<f32> { (0..BEAT).flat_map(|i| vec![amp * (std::f32::consts::TAU * 0.0234375 * i as f32).sin(); ears]).collect() };
        #[derive(Debug, Clone, Copy, PartialEq)]
        enum End {
            Quiet,
            Nothing,
            /// Nothing for a while, then a quiet mic again.
            NothingThenQuiet,
            /// The mic's listener is taken away, as for one that's
            /// unplugged or swapped for another.
            Gone,
            TurnedOff,
        }
        for end in [End::Quiet, End::Nothing, End::NothingThenQuiet, End::Gone, End::TurnedOff] {
            let (params, talking) = (Arc::new(Params::default()), Arc::new(Talking::default()));
            let dip = |by| set(&params, &LaneSet { duck: by, ..LaneSet::default() });
            dip(Some(12.0));
            let mut ear = EarCtx { talk: Talk::default(), talking: talking.clone() };
            let mut lane = LaneCtx { surround: None, cleaner: Cleaner::default(), lane: Lane::new(48000.0), params: params.clone(), talking: talking.clone(), hears: Hears::default() };
            let mut mic = |amp: f32| {
                let mut s = hum(amp, 1);
                // SAFETY: a live context, and as many samples as it says.
                unsafe { run_ear((&raw mut ear).cast(), s.as_mut_ptr(), BEAT, 48000) };
            };
            // One beat of music: how loud it comes out, in dB.
            let mut music = || {
                let mut s = hum(0.5, 2);
                // SAFETY: as above.
                unsafe { run_lane((&raw mut lane).cast(), s.as_mut_ptr(), BEAT, 48000) };
                20.0 * s.iter().fold(1e-6f32, |a, x| a.max(x.abs())).log10()
            };
            // Two seconds with a voice.
            let mut last = 0.0;
            for _ in 0..94 {
                mic(0.3);
                last = music();
            }
            assert!((last + 18.0).abs() < 0.3, "{end:?}: it dips to start with ({last})");
            match end {
                End::Gone => talking.hush(),
                End::TurnedOff => dip(None),
                _ => {}
            }
            // Three seconds after it.
            let mut out = vec![last];
            for i in 0..141 {
                match end {
                    End::Quiet => mic(0.0),
                    End::NothingThenQuiet if i > 90 => mic(0.0),
                    End::TurnedOff => mic(0.3),
                    _ => {}
                }
                out.push(music());
            }
            let back = out.iter().position(|l| *l > -6.3).unwrap_or(usize::MAX);
            assert!(back < 71, "{end:?}: back within a second and a half ({back} beats)");
            assert!(out[back..].iter().all(|l| *l > -6.3), "{end:?}: and it stays: {out:?}");
            // 3 dB in 120 ms, and a beat's more for how it's measured.
            assert!(out.windows(7).all(|w| w[6] - w[0] < 3.7), "{end:?}: a little at a time: {out:?}");
        }
    }

    /// From an order as Lantern Audio sends it to sound, without PipeWire:
    /// each extra does what was asked and nothing else.
    #[test]
    fn an_order_reaches_the_sound() {
        let run = |l: LaneSet, amp: f32, talking: bool| {
            let mut o = Orders::default();
            let id = if l.limit.is_some() { fx::STREAM } else { "chat" };
            o.lanes.insert(id.into(), l);
            let got = Orders::from_line(&o.to_line()).unwrap();
            let params = Params::default();
            set(&params, &got.lanes[id]);
            let mut lane = Lane::new(48000.0);
            let mut s: Vec<f32> = (0..48000 * 3).flat_map(|i| [amp * (std::f32::consts::TAU * 440.0 * i as f32 / 48000.0).sin(); 2]).collect();
            lane.run(&mut s, &params, talking);
            20.0 * s[48000 * 4..].iter().fold(1e-6f32, |a, x| a.max(x.abs())).log10()
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.3;
        let limit = |at| LaneSet { limit: Some(at), ..LaneSet::default() };
        assert!(near(run(limit(-20.0), 0.5, false), -20.0), "over the limit: held at it");
        assert!(near(run(limit(-20.0), 0.05, false), -26.0), "under it: left alone");
        assert!(near(run(limit(-30.0), 0.5, false), -20.0), "the lowest limit there is");
        assert!(near(run(LaneSet { duck: Some(12.0), ..LaneSet::default() }, 0.5, true), -18.0));
        assert!(near(run(LaneSet { duck: Some(12.0), ..LaneSet::default() }, 0.5, false), -6.0));
        assert!(run(LaneSet { gate: Some(-25.0), ..LaneSet::default() }, 0.0135, false) < -80.0);
        assert!(near(run(LaneSet { gate: Some(-50.0), ..LaneSet::default() }, 0.0135, false), -37.4));
        assert!(run(LaneSet { eq: [-12.0, -12.0, -12.0, 0.0, 0.0, 0.0], ..LaneSet::default() }, 0.5, false) < -14.0);
    }

    fn used_by_chat(g: &sg::Graph) -> bool {
        g.by_name(&fx::sink("chat")).is_some_and(|n| n.sends_to.iter().any(|t| t == "lantern_audio.route.chat.you.in"))
    }
    fn r_through_is_empty(g: &sg::Graph) -> bool {
        g.by_name(&fx::end_out(fx::STREAM)).is_none()
    }
}

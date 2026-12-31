// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Sound in and out of Lantern Audio on PawOS, through PawOS's own sound
//! engine (src/paw_engine.rs): the meters, the channels' extras, the app's
//! own sounds, recording and Lantern Link. On Linux cpp/pw_*.cpp has these,
//! under the same names, for PipeWire; the files that use them can't tell.

use crate::paw_engine::{self as eng, Engine, Guid, Pipe, Set, Shared};
use crate::paw_sound::{Where, find_node, guid_of};
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The engine's own rate, always.
const RATE: u32 = 48_000;
/// It works in pieces of 10 ms.
const PIECE: usize = 480;
/// How long a stream does without the engine's call before it asks whether
/// it's still there. (With nothing playing the engine rests.)
const QUIET: u32 = 500;

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// # Safety
/// `s` is null or a C string.
unsafe fn text(s: *const c_char) -> String {
    // SAFETY: as above.
    if s.is_null() { String::new() } else { unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned() }
}

fn boxed<T>(t: Option<T>) -> *mut c_void {
    t.map_or(std::ptr::null_mut(), |t| Box::into_raw(Box::new(t)).cast())
}

/// # Safety
/// `h` is null or came from [`boxed`] with this type, and isn't used again.
unsafe fn free<T>(h: *mut c_void) {
    if !h.is_null() {
        // SAFETY: as above.
        drop(unsafe { Box::from_raw(h.cast::<T>()) });
    }
}

/// # Safety
/// `h` is null or a live handle of this type.
unsafe fn at<'a, T>(h: *mut c_void) -> Option<&'a T> {
    // SAFETY: as above.
    unsafe { h.cast::<T>().as_ref() }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThread() -> *mut c_void;
    fn SetThreadPriority(thread: *mut c_void, how: i32) -> i32;
}

/// A thread with sound to do, before all others. It ends when dropped.
struct Worker {
    stop: Arc<AtomicBool>,
    dead: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// `turn` works once; false ends it all.
    fn new(name: &str, mut turn: impl FnMut() -> bool + Send + 'static) -> Option<Self> {
        let (stop, dead) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (s, d) = (stop.clone(), dead.clone());
        let work = move || {
            // SAFETY: only this thread's own place in the queue (time critical).
            unsafe { SetThreadPriority(GetCurrentThread(), 15) };
            while !s.load(Ordering::Relaxed) {
                if !turn() {
                    d.store(true, Ordering::Relaxed);
                    return;
                }
            }
        };
        let thread = std::thread::Builder::new().name(name.into()).spawn(work).ok()?;
        Some(Worker { stop, dead, thread: Some(thread) })
    }
    fn alive(&self) -> bool {
        !self.dead.load(Ordering::Relaxed)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn device(name: &str) -> Option<Guid> {
    match find_node(name)? {
        Where::Device(d) => Some(d),
        Where::App(_) => None,
    }
}

/// Listen to a device: to what plays into an output, or to a mic.
fn listen(from: &str, sink: bool, session: &str) -> Option<Shared> {
    let d = device(from)?;
    // What a made-up output plays is heard by listening in on it. So is the
    // finished voice, which is a device out of sight.
    let sink = sink || from == crate::fx::sink(crate::fx::MIC);
    match Pipe::default().open(&d, &guid_of(session), eng::IN, sink, 2, RATE / 2) {
        Ok(s) => Some(s),
        Err(e) => {
            log::warn!("couldn't listen to a sound device: {e}");
            None
        }
    }
}

/// Play into a device.
fn play_into(to: &Guid, session: &str) -> Option<Shared> {
    match Pipe::default().open(to, &guid_of(session), eng::OUT, false, 2, RATE / 5) {
        Ok(s) => Some(s),
        Err(e) => {
            log::warn!("couldn't play on a sound device: {e}");
            None
        }
    }
}

// ---- Meters ------------------------------------------------------------

#[derive(Default)]
struct Meters {
    pipe: Pipe,
    names: Vec<String>,
}

#[unsafe(no_mangle)]
extern "C" fn lantern_meters_new() -> *mut c_void {
    let mut m = Meters::default();
    boxed(m.pipe.device(&eng::SPEAKERS).is_ok().then_some(m))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_meters_set(h: *mut c_void, count: usize, names: *const *const c_char, _: *const u8) -> i32 {
    // SAFETY: a live handle, and as many names as said.
    let (Some(m), true) = (unsafe { h.cast::<Meters>().as_mut() }, count <= 64) else { return -1 };
    // SAFETY: as above.
    m.names = (0..count).map(|i| unsafe { text(*names.add(i)) }).collect();
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_meters_read(h: *mut c_void, out: *mut f32, count: usize) {
    // SAFETY: a live handle, and room for as many as said.
    let (m, out) = unsafe { (h.cast::<Meters>().as_mut(), std::slice::from_raw_parts_mut(out, count)) };
    out.fill(-1.0);
    let Some(m) = m else { return };
    // (One look at the apps is enough for all of them.)
    let mut apps = None;
    for (o, name) in out.iter_mut().zip(&m.names).filter(|(_, n)| !n.is_empty()) {
        let peak = match find_node(name) {
            Some(Where::Device(d)) => match m.pipe.device(&d) {
                Ok(d) => Some(d.peak),
                Err(_) => continue,
            },
            Some(Where::App(a)) => apps.get_or_insert_with(|| m.pipe.players().unwrap_or_default()).iter().find(|p| (p.session, p.pid, p.flow) == (a.session, a.pid, a.flow)).map(|p| p.peak),
            None => None,
        };
        *o = peak.filter(|p| p.is_finite()).map_or(-1.0, |p| p.clamp(0.0, 4.0));
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_meters_free(h: *mut c_void) {
    // SAFETY: a handle from lantern_meters_new.
    unsafe { free::<Meters>(h) }
}

// ---- The channels' extras ----------------------------------------------

type Run = unsafe extern "C" fn(*mut c_void, *mut f32, usize, u32);

/// What the maths works with; only the worker's thread touches it.
struct Ctx(*mut c_void);
// SAFETY: as above.
unsafe impl Send for Ctx {}
impl Ctx {
    fn get(&self) -> *mut c_void {
        self.0
    }
}

#[unsafe(no_mangle)]
extern "C" fn lantern_fx_new() -> *mut c_void {
    boxed(Pipe::default().device(&eng::SPEAKERS).ok().map(|_| ()).map(|()| 1u8))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_fx_free(h: *mut c_void) {
    // SAFETY: a handle from lantern_fx_new.
    unsafe { free::<u8>(h) }
}

/// `width`: samples in a frame the maths wants (2, 8 for surround, 1 for an ear).
fn lane(from: Shared, to: Option<Shared>, width: usize, run: Run, ctx: *mut c_void) -> *mut c_void {
    let ctx = Ctx(ctx);
    let (mut from, mut heard, mut work) = (from, Vec::new(), Vec::new());
    let mut going = false;
    boxed(Worker::new("lantern-extras", move || {
        if !from.wait(QUIET) && !from.alive() {
            return false;
        }
        from.take(&mut heard);
        for piece in heard.chunks(PIECE * 2) {
            let frames = piece.len() / 2;
            work.clear();
            match width {
                1 => work.extend(piece.chunks_exact(2).map(|s| (s[0] + s[1]) / 2.0)),
                2 => work.extend_from_slice(piece),
                // (The engine has mixed the eight channels down to two
                // already, so the two in front carry it all.)
                _ => piece.chunks_exact(2).for_each(|s| {
                    work.extend_from_slice(s);
                    work.extend(std::iter::repeat_n(0.0, width - 2));
                }),
            }
            // SAFETY: as many samples as said; the context lives until this
            // thread has ended.
            unsafe { run(ctx.get(), work.as_mut_ptr(), frames, RATE) };
            let Some(to) = &to else { continue };
            // One piece waits at all times, so a late turn isn't heard. Sound
            // that piled up is let go, so it can't stay as a delay.
            if to.held() == 0 {
                going = false;
            }
            if !going {
                to.put(&[0.0; PIECE * 2]);
                going = true;
            }
            if to.held() < 5 * PIECE as u64 {
                to.put(&work[..frames * 2]);
            }
        }
        true
    }))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_fx_lane(_: *mut c_void, id: *const c_char, from: *const c_char, to: *const c_char, channels: u32, from_sink: i32, run: Run, ctx: *mut c_void) -> *mut c_void {
    // SAFETY: C strings, from src/fx_engine.rs.
    let (id, from, to) = unsafe { (text(id), text(from), text(to)) };
    let Some(plays) = play_into(&guid_of(&to), &crate::fx::end_out(&id)) else { return std::ptr::null_mut() };
    let Some(reads) = listen(&from, from_sink != 0, &crate::fx::end_in(&id)) else { return std::ptr::null_mut() };
    lane(reads, Some(plays), channels as usize, run, ctx)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_fx_ear(_: *mut c_void, from: *const c_char, hear: Run, ctx: *mut c_void) -> *mut c_void {
    // SAFETY: a C string.
    let from = unsafe { text(from) };
    listen(&from, false, &crate::fx::ear()).map_or(std::ptr::null_mut(), |r| lane(r, None, 1, hear, ctx))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_fx_alive(h: *mut c_void) -> i32 {
    // SAFETY: a live handle.
    unsafe { at::<Worker>(h) }.is_some_and(Worker::alive).into()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_fx_drop(_: *mut c_void, h: *mut c_void) {
    // SAFETY: a handle of ours. The thread has ended when this returns.
    unsafe { free::<Worker>(h) }
}

// ---- The app's own sounds ----------------------------------------------

/// Fading out takes 10 ms.
const FADE: f32 = 1.0 / PIECE as f32;

/// What plays on an output. The same rules as in cpp/pw_player.cpp: a new
/// sound, or stopping, fades the old one out, so there's never a click.
struct Tune {
    now: Vec<f32>,
    next: Vec<f32>,
    now_loops: bool,
    next_loops: bool,
    leaving: bool,
    at: usize,
    gain: f32,
    volume: f32,
    goal: f32,
    /// Sound that keeps coming (from another PC), once `fed`.
    fed: bool,
    flowing: bool,
    feed: VecDeque<f32>,
    feed_gain: f32,
    last: [f32; 2],
    extra: usize,
}

impl Tune {
    fn new() -> Self {
        Tune { now: Vec::new(), next: Vec::new(), now_loops: false, next_loops: false, leaving: false, at: 0, gain: 1.0, volume: 1.0, goal: 1.0, fed: false, flowing: false, feed: VecDeque::new(), feed_gain: 0.0, last: [0.0; 2], extra: 0 }
    }

    /// A little waits at all times, so sound that comes in bursts over Wi-Fi
    /// plays evenly. The two PCs' clocks never run quite alike: now and then
    /// one step is left out to stay near that amount.
    fn flow(&mut self, out: &mut [f32]) {
        let aim = RATE as usize * 35 / 1000 + self.extra;
        let have = self.feed.len() / 2;
        if have > aim * 4 {
            self.feed.drain(..(have - aim) * 2);
            self.feed_gain = 0.0;
        }
        if !self.flowing && self.feed.len() / 2 >= aim {
            (self.flowing, self.feed_gain) = (true, 0.0);
        }
        let ahead = self.feed.len() / 2 > aim + RATE as usize / 50;
        for (i, o) in out.chunks_exact_mut(2).enumerate() {
            if self.flowing && self.feed.len() < 2 {
                self.flowing = false;
                self.extra = (self.extra + RATE as usize / 50).min(RATE as usize / 10);
            }
            if !self.flowing {
                // Ran dry: down to silence softly.
                self.last = self.last.map(|l| l * 0.98);
                o.copy_from_slice(&self.last);
                continue;
            }
            self.feed_gain = (self.feed_gain + FADE).min(1.0);
            for l in &mut self.last {
                *l = self.feed.pop_front().unwrap_or(0.0) * self.feed_gain;
            }
            o.copy_from_slice(&self.last);
            if ahead && i == 120 && self.feed.len() >= 2 {
                self.feed.drain(..2);
            }
        }
    }

    fn fill(&mut self, out: &mut [f32]) {
        if self.fed {
            return self.flow(out);
        }
        for o in out.chunks_exact_mut(2) {
            if self.now.is_empty() && !self.next.is_empty() {
                std::mem::swap(&mut self.now, &mut self.next);
                (self.now_loops, self.at, self.gain, self.leaving) = (self.next_loops, 0, 1.0, false);
            }
            if self.now.is_empty() {
                self.volume = self.goal;
                self.leaving = false;
                o.fill(0.0);
                continue;
            }
            self.volume += (self.goal - self.volume).clamp(-FADE, FADE);
            for (o, s) in o.iter_mut().zip(&self.now[self.at * 2..]) {
                *o = s * self.gain * self.volume;
            }
            self.at += 1;
            if self.leaving {
                self.gain -= FADE;
            }
            let over = self.at * 2 >= self.now.len();
            if over && self.now_loops {
                self.at = 0;
            }
            if over && !self.now_loops || self.leaving && self.gain <= 0.0 {
                // (It may be the person's voice: nothing of it stays.)
                self.now.fill(0.0);
                self.now.clear();
            }
        }
    }
}

struct Player {
    tune: Arc<Mutex<Tune>>,
    worker: Worker,
    device: Guid,
    looked: Mutex<Instant>,
}

/// Keep two pieces waiting in the engine, filled by `fill`.
fn keep_full(mut to: Shared, mut fill: impl FnMut(&mut [f32]) + Send + 'static) -> Option<Worker> {
    Worker::new("lantern-sound-out", move || {
        while to.held() < 2 * PIECE as u64 {
            let mut piece = [0.0; PIECE * 2];
            fill(&mut piece);
            to.put(&piece);
        }
        to.wait(QUIET) || to.alive()
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_player_new(target: *const c_char, _: *const c_char) -> *mut c_void {
    // SAFETY: a C string.
    let target = unsafe { text(target) };
    boxed((|| {
        let d = device(&target)?;
        let tune = Arc::new(Mutex::new(Tune::new()));
        let t = tune.clone();
        let worker = keep_full(play_into(&d, "lantern_audio.player")?, move |out| hold(&t).fill(out))?;
        Some(Player { tune, worker, device: d, looked: Mutex::new(Instant::now()) })
    })())
}

fn plain(s: &[f32]) -> impl Iterator<Item = f32> + '_ {
    // Never past full scale, whatever it's given.
    s.iter().map(|x| if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_player_play(h: *mut c_void, samples: *const f32, frames: usize, again: i32) {
    // SAFETY: a live handle, and as many samples as said.
    let Some(p) = (unsafe { at::<Player>(h) }).filter(|_| !samples.is_null() && frames > 0) else { return };
    // SAFETY: as above. (A minute at most; nothing the app plays is longer.)
    let s = unsafe { std::slice::from_raw_parts(samples, frames.min(RATE as usize * 60) * 2) };
    let mut t = hold(&p.tune);
    t.next = plain(s).collect();
    t.next_loops = again != 0;
    t.leaving = !t.now.is_empty();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_player_feed(h: *mut c_void, samples: *const f32, frames: usize) {
    // SAFETY: a live handle, and as many samples as said.
    let Some(p) = (unsafe { at::<Player>(h) }).filter(|_| !samples.is_null()) else { return };
    // SAFETY: as above.
    let s = unsafe { std::slice::from_raw_parts(samples, frames * 2) };
    let mut t = hold(&p.tune);
    t.fed = true;
    // Half a second at most.
    if t.feed.len() > RATE as usize {
        t.feed.clear();
    }
    t.feed.extend(plain(s));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_player_stop(h: *mut c_void) {
    // SAFETY: a live handle.
    let Some(p) = (unsafe { at::<Player>(h) }) else { return };
    let mut t = hold(&p.tune);
    t.next.fill(0.0);
    t.next.clear();
    t.leaving = !t.now.is_empty();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_player_volume(h: *mut c_void, volume: f32) {
    // SAFETY: a live handle.
    if let Some(p) = unsafe { at::<Player>(h) }.filter(|_| volume.is_finite()) {
        hold(&p.tune).goal = volume.clamp(0.0, 1.0);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_player_alive(h: *mut c_void) -> i32 {
    // SAFETY: a live handle.
    let Some(p) = (unsafe { at::<Player>(h) }) else { return 0 };
    // Its output may have gone: then the engine would play it elsewhere.
    let mut looked = hold(&p.looked);
    if looked.elapsed() > Duration::from_millis(500) {
        *looked = Instant::now();
        if Pipe::default().device(&p.device).is_err() {
            p.worker.dead.store(true, Ordering::Relaxed);
            p.worker.stop.store(true, Ordering::Relaxed);
        }
    }
    p.worker.alive().into()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_player_ready(h: *mut c_void) -> i32 {
    // SAFETY: a live handle.
    unsafe { at::<Player>(h) }.is_some_and(|p| p.worker.alive()).into()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_player_free(h: *mut c_void) {
    // SAFETY: a handle of ours.
    unsafe { free::<Player>(h) }
}

// ---- Recording, and Lantern Link's sound ---------------------------------

/// Half a second of stereo at most; the newest sound wins.
const MOST: usize = RATE as usize;

#[derive(Default)]
struct Store {
    waiting: Mutex<VecDeque<i16>>,
    dropped: AtomicU64,
}

struct Capture {
    store: Arc<Store>,
    worker: Worker,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_capture_new(target: *const c_char, sink: i32, name: *const c_char, _: *const c_char) -> *mut c_void {
    // SAFETY: C strings.
    let (target, name) = unsafe { (text(target), text(name)) };
    boxed((|| {
        let mut from = listen(&target, sink != 0, &name)?;
        let store = Arc::new(Store::default());
        let (s, mut heard) = (store.clone(), Vec::new());
        let worker = Worker::new("lantern-sound-in", move || {
            if !from.wait(QUIET) && !from.alive() {
                return false;
            }
            from.take(&mut heard);
            let mut w = hold(&s.waiting);
            w.extend(heard.iter().map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16));
            if w.len() > MOST {
                let over = w.len() - MOST;
                w.drain(..over);
                s.dropped.fetch_add(over as u64, Ordering::Relaxed);
            }
            true
        })?;
        Some(Capture { store, worker })
    })())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_capture_take(h: *mut c_void, out: *mut i16, samples: usize) -> usize {
    // SAFETY: a live handle, and room for as many samples as said.
    let Some(c) = (unsafe { at::<Capture>(h) }).filter(|_| !out.is_null() && samples > 0) else { return 0 };
    let mut w = hold(&c.store.waiting);
    if w.len() < samples {
        return 0;
    }
    // SAFETY: as above.
    let out = unsafe { std::slice::from_raw_parts_mut(out, samples) };
    out.iter_mut().zip(w.drain(..samples)).for_each(|(o, s)| *o = s);
    samples
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_capture_alive(h: *mut c_void) -> i32 {
    // SAFETY: a live handle.
    unsafe { at::<Capture>(h) }.is_some_and(|c| c.worker.alive()).into()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_capture_dropped(h: *mut c_void) -> u64 {
    // SAFETY: a live handle.
    unsafe { at::<Capture>(h) }.map_or(0, |c| c.store.dropped.load(Ordering::Relaxed))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_capture_free(h: *mut c_void) {
    // SAFETY: a handle of ours.
    unsafe { free::<Capture>(h) }
}

#[unsafe(no_mangle)]
extern "C" fn lantern_sound_piece(_: i32) -> u32 {
    PIECE as u32
}

/// A mic that plays what another PC sends. It's there only as long as this.
struct Source {
    store: Arc<Store>,
    worker: Option<Worker>,
    device: Guid,
}

impl Drop for Source {
    fn drop(&mut self) {
        self.worker = None;
        let _ = Pipe::default().delete_device(&self.device);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_source_new(name: *const c_char, description: *const c_char) -> *mut c_void {
    // SAFETY: C strings.
    let (name, description) = unsafe { (text(name), text(description)) };
    let what = if description.is_empty() { "Lantern Link" } else { &description };
    boxed((|| {
        let d = guid_of(&name);
        // (A mic like this never becomes the PC's default by itself.)
        Pipe::default().set_device(&d, Set { name: Some(what), kind: Some(eng::RECORDS), ..Set::default() }).ok()?;
        let store = Arc::new(Store::default());
        let s = store.clone();
        let mut src = Source { store, worker: None, device: d };
        src.worker = Some(keep_full(play_into(&d, &name)?, move |out| {
            let mut w = hold(&s.waiting);
            let n = w.len().min(out.len());
            out.iter_mut().zip(w.drain(..n)).for_each(|(o, x)| *o = f32::from(x) / 32768.0);
            // About 40 ms may wait, enough to ride out late network blocks.
            let over = w.len().saturating_sub(RATE as usize * 2 / 25 + out.len()) & !1;
            w.drain(..over);
        })?);
        Some(src)
    })())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_source_push(h: *mut c_void, samples: *const i16, count: usize) {
    // SAFETY: a live handle, and as many samples as said.
    let Some(s) = (unsafe { at::<Source>(h) }).filter(|_| !samples.is_null()) else { return };
    // SAFETY: as above. (Whole frames only.)
    let new = unsafe { std::slice::from_raw_parts(samples, count & !1) };
    let mut w = hold(&s.store.waiting);
    w.extend(new);
    let over = w.len().saturating_sub(MOST);
    w.drain(..over);
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_source_queued(h: *mut c_void) -> usize {
    // SAFETY: a live handle.
    unsafe { at::<Source>(h) }.map_or(0, |s| hold(&s.store.waiting).len())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_source_alive(h: *mut c_void) -> i32 {
    // SAFETY: a live handle.
    unsafe { at::<Source>(h) }.and_then(|s| s.worker.as_ref()).is_some_and(Worker::alive).into()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_source_free(h: *mut c_void) {
    // SAFETY: a handle of ours.
    unsafe { free::<Source>(h) }
}

// ---- Hearing at once that an app plays -----------------------------------

struct Who(*mut c_void);
// SAFETY: it's only handed back to `tell`, which may be called from anywhere.
unsafe impl Send for Who {}
impl Who {
    fn get(&self) -> *mut c_void {
        self.0
    }
}

#[unsafe(no_mangle)]
extern "C" fn lantern_notice_new(tell: extern "C" fn(*mut c_void), who: *mut c_void) -> *mut c_void {
    let who = Who(who);
    let mut pipe = Pipe::default();
    // What there is: devices and programs, and which of them play where.
    let mut look = move || {
        let mut all: Vec<(Guid, u32, u32)> = pipe.devices().ok()?.into_iter().map(|d| (d.id, d.kind, 0)).collect();
        all.extend(pipe.players().ok()?.into_iter().map(|p| (p.session, p.pid, p.active.into())));
        Some(all)
    };
    let Some(mut before) = look() else { return std::ptr::null_mut() };
    boxed(Worker::new("lantern-notice", move || {
        std::thread::sleep(Duration::from_millis(300));
        let Some(now) = look() else { return false };
        if now != before {
            before = now;
            tell(who.get());
        }
        true
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_notice_alive(h: *mut c_void) -> i32 {
    // SAFETY: a live handle.
    unsafe { at::<Worker>(h) }.is_some_and(Worker::alive).into()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_notice_free(h: *mut c_void) {
    // SAFETY: a handle of ours. The thread has ended when this returns.
    unsafe { free::<Worker>(h) }
}

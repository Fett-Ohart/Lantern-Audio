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

use crate::dsp::{Lane, Params, Talk, Talking};
use crate::fx::{self, LaneSet, Orders};
use crate::sound_graph::{self as sg, Tools};
use std::collections::BTreeMap;
use std::ffi::{CString, c_char, c_void};
use std::io::{BufRead, Write};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc;
use std::time::{Duration, Instant};

type Run = unsafe extern "C" fn(*mut c_void, *mut f32, usize, u32);

unsafe extern "C" {
    fn lantern_fx_new() -> *mut c_void;
    fn lantern_fx_free(fx: *mut c_void);
    fn lantern_fx_lane(fx: *mut c_void, id: *const c_char, from: *const c_char, to: *const c_char, run: Run, ctx: *mut c_void) -> *mut c_void;
    fn lantern_fx_ear(fx: *mut c_void, from: *const c_char, hear: Run, ctx: *mut c_void) -> *mut c_void;
    fn lantern_fx_alive(piece: *mut c_void) -> i32;
    fn lantern_fx_drop(fx: *mut c_void, piece: *mut c_void);
}

/// What the sound thread has to itself for one lane.
struct LaneCtx {
    lane: Lane,
    params: Arc<Params>,
    talking: Arc<Talking>,
}
struct EarCtx {
    talk: Talk,
    talking: Arc<Talking>,
}

/// # Safety
/// `ctx` is a live `LaneCtx` only this thread uses, and `samples` holds
/// `frames` stereo frames.
unsafe extern "C" fn run_lane(ctx: *mut c_void, samples: *mut f32, frames: usize, rate: u32) {
    // SAFETY: as above.
    let (c, sound) = unsafe { (&mut *ctx.cast::<LaneCtx>(), std::slice::from_raw_parts_mut(samples, frames * 2)) };
    if c.lane.rate() != (rate as f32).clamp(8000.0, 192_000.0) {
        c.lane = Lane::new(rate as f32);
    }
    let talking = c.talking.0.load(Relaxed);
    c.lane.run(sound, &c.params, talking);
}

/// # Safety
/// As `run_lane`, with an `EarCtx` and mono samples.
unsafe extern "C" fn run_ear(ctx: *mut c_void, samples: *mut f32, frames: usize, rate: u32) {
    // SAFETY: as above.
    let (c, sound) = unsafe { (&mut *ctx.cast::<EarCtx>(), std::slice::from_raw_parts(samples, frames)) };
    let talking = c.talk.hear(sound, rate as f32);
    c.talking.0.store(talking, Relaxed);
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
    talking: Arc<Talking>,
}

fn set(p: &Params, l: &LaneSet) {
    for (to, v) in p.bands.iter().zip(l.eq) {
        to.set(v);
    }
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
        (!fx.is_null()).then(|| Engine { fx, lanes: BTreeMap::new(), ear: None, talking: Arc::default() })
    }

    /// Do as told. False when PipeWire wouldn't have it.
    fn obey(&mut self, o: &Orders) -> bool {
        self.lanes.retain(|id, _| o.lanes.contains_key(id));
        for (id, l) in &o.lanes {
            if let Some((_, p)) = self.lanes.get(id) {
                set(p, l);
                continue;
            }
            let params = Arc::new(Params::default());
            set(&params, l);
            let (from, to) = fx::way(id);
            let (Ok(name), Ok(from), Ok(to)) = (CString::new(id.as_str()), CString::new(from), CString::new(to)) else { return false };
            let ctx = Box::into_raw(Box::new(LaneCtx { lane: Lane::new(48000.0), params: params.clone(), talking: self.talking.clone() }));
            // SAFETY: valid C strings, and a context that outlives the streams.
            let handle = unsafe { lantern_fx_lane(self.fx, name.as_ptr(), from.as_ptr(), to.as_ptr(), run_lane, ctx.cast()) };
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
            self.talking.0.store(false, Relaxed);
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

    fn alive(&self) -> bool {
        self.lanes.values().all(|(p, _)| p.alive())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.lanes.clear();
        self.ear = None;
        // SAFETY: every piece is gone.
        unsafe { lantern_fx_free(self.fx) }
    }
}

/// Send everything straight again, as far as PipeWire answers.
pub fn straighten(tools: &mut dyn Tools) {
    for _ in 0..3 {
        let Ok(text) = tools.dump() else { return };
        let g = sg::parse(&text);
        let changes = fx::straighten(&g);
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

/// The helper's whole life. Gives its exit code.
pub fn run() -> i32 {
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
    // The lanes keep working until nothing goes through them.
    straighten(&mut sg::Real::default());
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
        while from.elapsed() < Duration::from_secs(3) {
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

fn start() -> Result<std::process::Child, String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    // (The tests are a program of their own, so they say where the app is.)
    #[cfg(test)]
    let me = std::env::var_os("LANTERN_FX_PROGRAM").map_or(me, Into::into);
    Command::new(me)
        .arg("sound-extras")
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
    #[test]
    #[ignore = "needs PipeWire; run by tests/pipewire_check.sh"]
    fn live_extras_on_a_real_pipewire() {
        let mut t = sg::Real::default();
        let mut r = fx::Runner::default();
        let mut m = sg::Mixer::default();
        let read = |t: &mut sg::Real| {
            (0..20).find_map(|_| Some(sg::parse(&t.dump().ok()?)).filter(|g| !g.nodes.is_empty()).or_else(|| { std::thread::sleep(Duration::from_millis(100)); None })).expect("EXTRAS: pw-dump never read")
        };
        // The worker's round, until it settles.
        let mut settle = |t: &mut sg::Real, m: &sg::Mixer, what: &str| {
            let from = Instant::now();
            let mut last = String::new();
            while from.elapsed() < Duration::from_secs(20) {
                let mut g = read(t);
                let look = r.look(&g, &m.fx, Instant::now());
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
        };
        let level = |node: &str| {
            let mut c = crate::link_audio::Capture::new(node, true).expect("a capture");
            std::thread::sleep(Duration::from_millis(1800));
            let mut peak = 0i32;
            while let Some(b) = c.take_block() {
                // (The first blocks can be from before.)
                peak = peak.max(b.iter().map(|s| i32::from(*s).abs()).max().unwrap_or(0));
            }
            20.0 * (peak.max(1) as f32 / 32768.0).log10()
        };
        let you = crate::pw_config::mix_node(0);
        settle(&mut t, &m, "plain");
        let plain = level(&you);
        assert!(plain > -40.0, "EXTRAS: no tone to begin with ({plain} dB)");
        // The tone is 440 Hz: cut the bands around it.
        m.fx.ch[2].eq = [-12.0, -12.0, -12.0, 0.0, 0.0, 0.0];
        settle(&mut t, &m, "EQ on");
        assert!(used_by_chat(&read(&mut t)), "EXTRAS: Chat doesn't go through its extras");
        let cut = level(&you);
        println!("EXTRAS ok   the EQ cuts the tone ({plain:.1} to {cut:.1} dB)");
        assert!(cut < plain - 8.0 && cut > plain - 30.0, "EXTRAS: {plain} to {cut} dB");
        // A limit on the Stream mix.
        m.fx = Default::default();
        m.fx.limit = true;
        m.fx.limit_at = -20.0;
        settle(&mut t, &m, "limiter on");
        let stream = level(&crate::pw_config::mix_node(1));
        println!("EXTRAS ok   the limiter holds the Stream mix at {stream:.1} dB");
        assert!((-23.0..=-19.8).contains(&stream), "EXTRAS: {stream} dB with a limit of -20");
        // The helper is killed: straight again, and the helper back.
        let killed = std::process::Command::new("pkill").args(["-KILL", "-f", "sound-extras"]).status().is_ok_and(|s| s.success());
        assert!(killed && { std::thread::sleep(Duration::from_millis(200)); !t.extras_ok() }, "EXTRAS: the helper wasn't there to stop");
        let mut g = read(&mut t);
        assert!(r_through_is_empty(&g), "EXTRAS: its streams stayed");
        g.through.clear();
        for c in sg::plan(&g, &m, Some("pretend_mic"), Some("pretend_headphones")) {
            t.apply(&c).unwrap();
        }
        std::thread::sleep(Duration::from_millis(500));
        let back = level(&crate::pw_config::mix_node(1));
        println!("EXTRAS ok   with the helper gone the sound goes straight ({back:.1} dB)");
        assert!(back > stream, "EXTRAS: {back} dB");
        settle(&mut t, &m, "helper back");
        // Lantern Audio goes away: the helper hears it and puts it straight.
        drop(t);
        let mut t = sg::Real::default();
        std::thread::sleep(Duration::from_secs(1));
        assert!(fx::straighten(&read(&mut t)).is_empty(), "EXTRAS: the helper left without putting the sound straight");
        println!("EXTRAS ok   when Lantern Audio stops, the sound goes straight by itself");
        println!("EXTRAS PASSED");
    }

    fn used_by_chat(g: &sg::Graph) -> bool {
        g.by_name(&fx::sink("chat")).is_some_and(|n| n.sends_to.iter().any(|t| t == "lantern_audio.route.chat.you.in"))
    }
    fn r_through_is_empty(g: &sg::Graph) -> bool {
        g.by_name(&fx::end_out(fx::STREAM)).is_none()
    }
}

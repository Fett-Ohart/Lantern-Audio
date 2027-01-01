// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! What Lantern Audio says to PawOS's sound engine: a pipe that takes one
//! question at a time and gives one answer. The engine keeps made-up devices
//! and what is sent from one to another, so no driver is needed, and it all
//! keeps running while Lantern Audio is closed.
//!
//! Written for the engine's public description (audioengine.h in PawOS).
#![cfg_attr(not(windows), allow(dead_code))]

pub type Guid = [u8; 16];

/// The two devices that are always there: whatever output and microphone the
/// PC uses now.
pub const SPEAKERS: Guid = [0x41, 0x3a, 0x7b, 0x9d, 0x1e, 0x5c, 0x6a, 0x4f, 0x8f, 0x21, 0x50, 0x61, 0x77, 0x4f, 0x53, 0x01];
pub const MICROPHONE: Guid = [0x41, 0x3a, 0x7b, 0x9d, 0x1e, 0x5c, 0x6a, 0x4f, 0x8f, 0x21, 0x50, 0x61, 0x77, 0x4f, 0x53, 0x02];

pub const PLAYS: u32 = 1;
pub const RECORDS: u32 = 2;
pub const REAL: u32 = 4;
pub const DEFAULT_PLAY: u32 = 8;
pub const DEFAULT_RECORD: u32 = 16;

/// Sound that goes out of a program, or into it.
pub const OUT: u32 = 0;
pub const IN: u32 = 1;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Device {
    pub id: Guid,
    pub kind: u32,
    pub muted: bool,
    /// How much of the sound gets through, 0 to 1 (not a fader's place).
    pub volume: f32,
    pub peak: f32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Route {
    pub from: Guid,
    pub to: Guid,
    pub muted: bool,
    pub volume: f32,
}

/// A program's sound.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Player {
    pub session: Guid,
    pub pid: u32,
    pub flow: u32,
    pub active: bool,
    pub muted: bool,
    pub volume: f32,
    pub peak: f32,
    pub device: Guid,
}

/// What a device change names.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Set<'a> {
    pub name: Option<&'a str>,
    pub kind: Option<u32>,
    pub volume: Option<f32>,
    pub muted: Option<bool>,
}

pub trait Engine: Send {
    fn devices(&mut self) -> Result<Vec<Device>, String>;
    fn device(&mut self, id: &Guid) -> Result<Device, String>;
    fn routes(&mut self) -> Result<Vec<Route>, String>;
    fn players(&mut self) -> Result<Vec<Player>, String>;
    /// Changes a device, or makes it (with a name and a kind).
    fn set_device(&mut self, id: &Guid, set: Set) -> Result<(), String>;
    fn delete_device(&mut self, id: &Guid) -> Result<(), String>;
    fn set_default(&mut self, id: &Guid, flow: u32) -> Result<(), String>;
    fn set_route(&mut self, r: &Route) -> Result<(), String>;
    fn delete_route(&mut self, from: &Guid, to: &Guid) -> Result<(), String>;
    /// Sends a program's sound to a device, or lets it go (all zero).
    fn send_player(&mut self, p: &Player, to: &Guid) -> Result<(), String>;
    fn set_player(&mut self, p: &Player, volume: Option<f32>, muted: Option<bool>) -> Result<(), String>;
}

#[cfg(windows)]
pub use pipe::{Pipe, Shared};

#[cfg(windows)]
mod pipe {
    use super::*;
    use std::fs::{File, OpenOptions};
    use std::io::{Read, Write};

    const VERSION: u32 = 2;
    const HELLO: u32 = 1;
    const OPEN: u32 = 2;
    const START: u32 = 3;
    const SET_SESSION: u32 = 6;
    const USE_DEVICE: u32 = 32;
    const GET_DEVICE: u32 = 33;
    const ENUM_DEVICE: u32 = 34;
    const SET_DEVICE: u32 = 35;
    const DELETE_DEVICE: u32 = 36;
    const SET_DEFAULT: u32 = 37;
    const ENUM_ROUTE: u32 = 38;
    const SET_ROUTE: u32 = 39;
    const DELETE_ROUTE: u32 = 40;
    const ENUM_PLAYER: u32 = 41;
    const SET_PLAYER: u32 = 42;

    const F_VOLUME: u32 = 1;
    const F_MUTE: u32 = 2;
    const F_NAME: u32 = 8;
    const F_KIND: u32 = 16;

    const REQUEST: usize = 224;
    const REPLY: usize = 208;
    const BODY: usize = 180;
    type Body = [u8; BODY];
    const NOT_FOUND: u32 = 0x8007_0490;

    /// The numbers in front of a question's body.
    #[derive(Default, Clone, Copy)]
    struct Ask {
        op: u32,
        fields: u32,
        index: u32,
        loopback: bool,
        frames: u32,
        channels: u32,
        event: u64,
    }

    struct Answer {
        status: u32,
        section: u64,
        body: Body,
    }

    fn put(b: &mut Body, at: usize, v: &[u8]) {
        b[at..at + v.len()].copy_from_slice(v);
    }
    fn num(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
    }
    fn real(b: &[u8], at: usize) -> f32 {
        f32::from_bits(num(b, at))
    }
    fn id(b: &[u8], at: usize) -> Guid {
        let mut g = [0; 16];
        g.copy_from_slice(&b[at..at + 16]);
        g
    }

    fn read_device(b: &Body) -> Device {
        let name: Vec<u16> = b[36..164].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        Device { id: id(b, 0), kind: num(b, 16), muted: num(b, 20) != 0, volume: real(b, 24), peak: real(b, 28).max(real(b, 32)), name: String::from_utf16_lossy(&name) }
    }

    /// One connection to the engine.
    #[derive(Default)]
    pub struct Pipe {
        to: Option<File>,
        /// What the real speakers and microphone are called, and when that
        /// was asked: a headset may be plugged in at any time.
        real: Option<(std::time::Instant, [String; 2])>,
    }

    impl Pipe {
        fn connect() -> Result<File, String> {
            let mut last = String::new();
            for _ in 0..10 {
                match OpenOptions::new().read(true).write(true).open(r"\\.\pipe\PawAudioEngine") {
                    Ok(f) => return Ok(f),
                    // Every end of it is taken for a moment.
                    Err(e) if e.raw_os_error() == Some(231) => {
                        last = e.to_string();
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    Err(e) => return Err(format!("PawOS's sound engine isn't there: {e}")),
                }
            }
            Err(format!("PawOS's sound engine is busy: {last}"))
        }

        fn once(f: &mut File, a: Ask, body: &Body) -> std::io::Result<Answer> {
            let mut q = [0u8; REQUEST];
            for (i, v) in [VERSION, a.op, a.fields, a.index, a.loopback as u32, a.frames, a.channels, 0].iter().enumerate() {
                q[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            q[32..40].copy_from_slice(&a.event.to_le_bytes());
            q[40..40 + BODY].copy_from_slice(body);
            f.write_all(&q)?;
            let mut r = [0u8; REPLY];
            f.read_exact(&mut r)?;
            let mut body = [0; BODY];
            body.copy_from_slice(&r[24..24 + BODY]);
            Ok(Answer { status: num(&r, 0), section: u64::from(num(&r, 16)) | u64::from(num(&r, 20)) << 32, body })
        }

        fn ask(&mut self, a: Ask, body: &Body) -> Result<Answer, String> {
            // (The sound service may have been started again since last time.)
            for again in [true, false] {
                if self.to.is_none() {
                    let mut f = Self::connect()?;
                    // The first word says who's asking.
                    Self::once(&mut f, Ask { op: HELLO, index: std::process::id(), ..Ask::default() }, &[0; BODY]).map_err(|e| e.to_string())?;
                    self.to = Some(f);
                }
                let Some(f) = &mut self.to else { break };
                match Self::once(f, a, body) {
                    Ok(r) => return Ok(r),
                    Err(e) => {
                        self.to = None;
                        if !again {
                            return Err(format!("PawOS's sound engine hung up: {e}"));
                        }
                    }
                }
            }
            Err("PawOS's sound engine doesn't answer".into())
        }

        fn do_it(&mut self, a: Ask, body: &Body) -> Result<Answer, String> {
            let r = self.ask(a, body)?;
            if r.status & 0x8000_0000 != 0 { Err(format!("PawOS's sound engine said no to {} ({:08x})", a.op, r.status)) } else { Ok(r) }
        }

        fn list<T>(&mut self, op: u32, read: fn(&Body) -> T) -> Result<Vec<T>, String> {
            let mut out = Vec::new();
            for index in 0..1024 {
                let r = self.ask(Ask { op, index, ..Ask::default() }, &[0; BODY])?;
                if r.status == NOT_FOUND {
                    return Ok(out);
                }
                if r.status & 0x8000_0000 != 0 {
                    return Err(format!("this PawOS's sound engine is too old for channels ({:08x})", r.status));
                }
                out.push(read(&r.body));
            }
            Ok(out)
        }

        /// Turns this connection into a stream of sound. `loopback`: hear
        /// what another device plays.
        pub fn open(mut self, device: &Guid, session: &Guid, flow: u32, loopback: bool, channels: u32, frames: u32) -> Result<Shared, String> {
            let mut b = [0; BODY];
            put(&mut b, 0, device);
            self.do_it(Ask { op: USE_DEVICE, ..Ask::default() }, &b)?;
            let mut b = [0; BODY];
            put(&mut b, 0, session);
            put(&mut b, 20, &flow.to_le_bytes());
            let r = self.do_it(Ask { op: OPEN, loopback, frames, channels, ..Ask::default() }, &b)?;
            Shared::new(self, r.section, frames, channels)
        }
    }

    fn device_body(d: &Guid, set: &Set) -> (u32, Body) {
        let (mut fields, mut b) = (0, [0; BODY]);
        put(&mut b, 0, d);
        if let Some(k) = set.kind {
            fields |= F_KIND;
            put(&mut b, 16, &k.to_le_bytes());
        }
        if let Some(m) = set.muted {
            fields |= F_MUTE;
            put(&mut b, 20, &u32::from(m).to_le_bytes());
        }
        if let Some(v) = set.volume {
            fields |= F_VOLUME;
            put(&mut b, 24, &v.to_le_bytes());
        }
        if let Some(n) = set.name {
            fields |= F_NAME;
            for (i, c) in n.encode_utf16().take(63).enumerate() {
                put(&mut b, 36 + i * 2, &c.to_le_bytes());
            }
        }
        (fields, b)
    }

    fn route_body(from: &Guid, to: &Guid, muted: bool, volume: f32) -> Body {
        let mut b = [0; BODY];
        put(&mut b, 0, from);
        put(&mut b, 16, to);
        put(&mut b, 32, &u32::from(muted).to_le_bytes());
        put(&mut b, 36, &volume.to_le_bytes());
        b
    }

    impl Pipe {
        /// What the device that plays (flow 0) or records (1) now is called.
        fn real_name(&mut self, flow: u32) -> String {
            let mut b = [0; BODY];
            put(&mut b, 20, &flow.to_le_bytes());
            let Ok(r) = self.do_it(Ask { op: HELLO, index: std::process::id(), ..Ask::default() }, &b) else { return String::new() };
            let name: Vec<u16> = r.body[52..180].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&name)
        }
    }

    impl Engine for Pipe {
        fn devices(&mut self) -> Result<Vec<Device>, String> {
            let mut all = self.list(ENUM_DEVICE, read_device)?;
            if self.real.as_ref().is_none_or(|(t, _)| t.elapsed().as_secs() >= 2) {
                let names = [self.real_name(0), self.real_name(1)];
                self.real = Some((std::time::Instant::now(), names));
            }
            for d in all.iter_mut().filter(|d| d.kind & REAL != 0 && d.name.is_empty()) {
                let flow = usize::from(d.kind & RECORDS != 0);
                let known = self.real.as_ref().map(|(_, n)| n[flow].clone()).unwrap_or_default();
                d.name = if !known.is_empty() { known } else { ["Speakers", "Microphone"][flow].into() };
            }
            Ok(all)
        }
        fn device(&mut self, d: &Guid) -> Result<Device, String> {
            let mut b = [0; BODY];
            put(&mut b, 0, d);
            Ok(read_device(&self.do_it(Ask { op: GET_DEVICE, ..Ask::default() }, &b)?.body))
        }
        fn routes(&mut self) -> Result<Vec<Route>, String> {
            self.list(ENUM_ROUTE, |b| Route { from: id(b, 0), to: id(b, 16), muted: num(b, 32) != 0, volume: real(b, 36) })
        }
        fn players(&mut self) -> Result<Vec<Player>, String> {
            self.list(ENUM_PLAYER, |b| Player {
                session: id(b, 0),
                pid: num(b, 16),
                flow: num(b, 20),
                active: num(b, 24) != 0,
                muted: num(b, 28) != 0,
                volume: real(b, 32),
                peak: real(b, 36).max(real(b, 40)),
                device: id(b, 44),
            })
        }
        fn set_device(&mut self, d: &Guid, set: Set) -> Result<(), String> {
            let (fields, b) = device_body(d, &set);
            self.do_it(Ask { op: SET_DEVICE, fields, ..Ask::default() }, &b).map(drop)
        }
        fn delete_device(&mut self, d: &Guid) -> Result<(), String> {
            self.do_it(Ask { op: DELETE_DEVICE, ..Ask::default() }, &device_body(d, &Set::default()).1).map(drop)
        }
        fn set_default(&mut self, d: &Guid, flow: u32) -> Result<(), String> {
            self.do_it(Ask { op: SET_DEFAULT, index: flow, ..Ask::default() }, &device_body(d, &Set::default()).1).map(drop)
        }
        fn set_route(&mut self, r: &Route) -> Result<(), String> {
            self.do_it(Ask { op: SET_ROUTE, ..Ask::default() }, &route_body(&r.from, &r.to, r.muted, r.volume)).map(drop)
        }
        fn delete_route(&mut self, from: &Guid, to: &Guid) -> Result<(), String> {
            self.do_it(Ask { op: DELETE_ROUTE, ..Ask::default() }, &route_body(from, to, false, 0.0)).map(drop)
        }
        fn send_player(&mut self, p: &Player, to: &Guid) -> Result<(), String> {
            let mut b = [0; BODY];
            put(&mut b, 0, &p.session);
            put(&mut b, 16, &p.pid.to_le_bytes());
            put(&mut b, 20, &p.flow.to_le_bytes());
            put(&mut b, 60, to);
            self.do_it(Ask { op: SET_PLAYER, ..Ask::default() }, &b).map(drop)
        }
        fn set_player(&mut self, p: &Player, volume: Option<f32>, muted: Option<bool>) -> Result<(), String> {
            // (A program's sound as the volume panel names it: one session.)
            let mut b = [0; BODY];
            put(&mut b, 0, &p.session);
            put(&mut b, 16, &p.pid.to_le_bytes());
            put(&mut b, 20, &p.flow.to_le_bytes());
            put(&mut b, 28, &u32::from(muted.unwrap_or(false)).to_le_bytes());
            put(&mut b, 32, &volume.unwrap_or(1.0).to_le_bytes());
            let fields = if volume.is_some() { F_VOLUME } else { 0 } | if muted.is_some() { F_MUTE } else { 0 };
            self.do_it(Ask { op: SET_SESSION, fields, ..Ask::default() }, &b).map(drop)
        }
    }

    type Handle = *mut std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MapViewOfFile(section: Handle, access: u32, high: u32, low: u32, bytes: usize) -> *mut u8;
        fn UnmapViewOfFile(at: *const u8) -> i32;
        fn CreateEventW(security: *const u8, manual: i32, set: i32, name: *const u16) -> Handle;
        fn WaitForSingleObject(what: Handle, ms: u32) -> u32;
        fn CloseHandle(what: Handle) -> i32;
    }

    /// A stream: a ring of samples shared with the engine. (Its head:
    /// counters of frames put in, taken out and thrown away, and more that
    /// isn't used here.)
    pub struct Shared {
        pipe: Pipe,
        section: Handle,
        event: Handle,
        at: *mut u8,
        pub frames: u64,
        pub channels: usize,
    }
    /// Where the samples begin (AE_RING.Data).
    const DATA: usize = 64;
    const WRITE: usize = 0;
    const READ: usize = 8;

    // SAFETY: everything in it can be used from any one thread at a time.
    unsafe impl Send for Shared {}

    impl Shared {
        fn new(pipe: Pipe, section: u64, frames: u32, channels: u32) -> Result<Self, String> {
            let section = section as usize as Handle;
            // SAFETY: plain system calls; what they give is checked.
            let (at, event) = unsafe { (MapViewOfFile(section, 6, 0, 0, 0), CreateEventW(std::ptr::null(), 0, 0, std::ptr::null())) };
            // (From here on Drop tidies up.)
            let mut s = Shared { pipe, section, event, at, frames: u64::from(frames), channels: channels as usize };
            if at.is_null() || event.is_null() {
                return Err("no memory for the sound".into());
            }
            s.pipe.do_it(Ask { op: START, event: event as usize as u64, ..Ask::default() }, &[0; BODY])?;
            Ok(s)
        }

        fn count(&self, at: usize) -> &std::sync::atomic::AtomicU64 {
            // SAFETY: inside the shared memory, aligned to 8, there as long as we are.
            unsafe { &*self.at.add(at).cast() }
        }
        /// Frames in the ring now.
        pub fn held(&self) -> u64 {
            use std::sync::atomic::Ordering::Acquire;
            self.count(WRITE).load(Acquire).saturating_sub(self.count(READ).load(Acquire)).min(self.frames)
        }
        /// Until the engine has worked again, at most `ms`. False when it didn't.
        pub fn wait(&self, ms: u32) -> bool {
            // SAFETY: our own event.
            unsafe { WaitForSingleObject(self.event, ms) == 0 }
        }
        fn sample(&self, frame: u64) -> *mut f32 {
            // SAFETY: a frame inside the ring.
            unsafe { self.at.add(DATA).cast::<f32>().add((frame % self.frames) as usize * self.channels) }
        }
        /// Everything that was recorded since last time.
        pub fn take(&self, to: &mut Vec<f32>) {
            use std::sync::atomic::Ordering::Release;
            to.clear();
            let read = self.count(READ).load(std::sync::atomic::Ordering::Relaxed);
            let n = self.held();
            for f in read..read + n {
                // SAFETY: the engine is done with these frames.
                to.extend_from_slice(unsafe { std::slice::from_raw_parts(self.sample(f), self.channels) });
            }
            self.count(READ).store(read + n, Release);
        }
        /// More to play. What doesn't fit is left out.
        pub fn put(&self, from: &[f32]) {
            use std::sync::atomic::Ordering::Release;
            let write = self.count(WRITE).load(std::sync::atomic::Ordering::Relaxed);
            let room = (self.frames - self.held()) as usize;
            let n = (from.len() / self.channels).min(room);
            for (f, s) in (write..).zip(from.chunks_exact(self.channels)).take(n) {
                // SAFETY: free space the engine doesn't read yet.
                unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), self.sample(f), self.channels) };
            }
            self.count(WRITE).store(write + n as u64, Release);
        }
        /// False once the engine has gone. (Asks it, so not on every turn.)
        pub fn alive(&mut self) -> bool {
            match &mut self.pipe.to {
                Some(f) => Pipe::once(f, Ask { op: HELLO, index: std::process::id(), ..Ask::default() }, &[0; BODY]).is_ok(),
                None => false,
            }
        }
    }

    impl Drop for Shared {
        fn drop(&mut self) {
            // Hanging up ends the stream.
            self.pipe.to = None;
            // SAFETY: ours, and not used again.
            unsafe {
                if !self.at.is_null() {
                    UnmapViewOfFile(self.at);
                }
                if !self.event.is_null() {
                    CloseHandle(self.event);
                }
                CloseHandle(self.section);
            }
        }
    }
}

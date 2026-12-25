// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Lantern Link's sound in and out (stage 7), from cpp/pw_link_audio.cpp.
//!
//! [`Capture`] reads one of Lantern's mixes in Link's 5 ms blocks;
//! [`LinkSource`] is a mic-like device on this PC that plays the sound a
//! paired PC sends. Nothing here touches the network: Link decides what
//! goes where, and only to paired PCs.

// Wired into the Link page once the lock is in (see docs/LINK.md).
#![allow(dead_code)]

use crate::link_api::BLOCK_SAMPLES;
use std::ffi::{CString, c_char, c_void};

unsafe extern "C" {
    fn lantern_link_capture_new(target: *const c_char, capture_sink: i32, node_name: *const c_char, description: *const c_char) -> *mut c_void;
    fn lantern_link_capture_take(handle: *mut c_void, out: *mut i16, samples: usize) -> usize;
    fn lantern_link_capture_alive(handle: *mut c_void) -> i32;
    fn lantern_link_capture_dropped(handle: *mut c_void) -> u64;
    fn lantern_link_capture_free(handle: *mut c_void);
    fn lantern_sound_piece(least: i32) -> u32;
    fn lantern_link_source_new(node_name: *const c_char, description: *const c_char) -> *mut c_void;
    fn lantern_link_source_push(handle: *mut c_void, samples: *const i16, count: usize);
    fn lantern_link_source_queued(handle: *mut c_void) -> usize;
    fn lantern_link_source_alive(handle: *mut c_void) -> i32;
    fn lantern_link_source_free(handle: *mut c_void);
}

/// How big the pieces are the sound system works in: lately, and the
/// smallest since Lantern started (0 while nothing was read).
pub fn sound_pieces() -> (u32, u32) {
    // SAFETY: only reads two counters.
    unsafe { (lantern_sound_piece(0), lantern_sound_piece(1)) }
}

/// Who's listening, as a node's name and the words people see: anyone who
/// looks at their sound settings can tell a recording from Link.
pub const LINK: (&str, &str) = ("lantern_audio.link_send", "Lantern Link (sending)");
pub const RECORDING: (&str, &str) = ("lantern_audio.recording", "Recording (Lantern Audio)");
pub const REPLAY: (&str, &str) = ("lantern_audio.replay", "Instant replay (Lantern Audio)");
pub const MIC_LIGHTS: (&str, &str) = ("lantern_audio.mic_lights", "Keeping your mic's lights on (Lantern Audio)");
pub const HEAR_YOURSELF: (&str, &str) = ("lantern_audio.hear_yourself", "Hear yourself (Lantern Audio)");

/// A name PipeWire can take: no NUL or control characters, not too long.
fn clean(name: &str, max: usize) -> Option<CString> {
    if name.is_empty() || name.chars().any(char::is_control) {
        return None;
    }
    let cut: String = name.chars().take(max).collect();
    CString::new(cut).ok()
}

/// Reads one PipeWire node (a mix's monitor, or a mic) as 16-bit stereo at
/// 48 kHz, and nothing else: no sound is kept while it's linked to any other
/// node (WirePlumber 0.4 can join it to the default device), and it stops
/// being [`alive`](Capture::alive) if it isn't linked where it should be
/// within a few seconds, so whoever opened it opens it again. Use from one
/// thread.
pub struct Capture {
    handle: *mut c_void,
}

// SAFETY: the handle is only used through &mut self (one thread at a time);
// the C++ side guards its own store with a lock.
unsafe impl Send for Capture {}

impl Capture {
    /// None if PipeWire isn't there or the name can't be used.
    pub fn new(node: &str, sink: bool) -> Option<Self> {
        Self::named(node, sink, LINK)
    }

    /// The same, shown in the computer's sound settings as what it's for.
    pub fn named(node: &str, sink: bool, (name, about): (&str, &str)) -> Option<Self> {
        let (node, name, about) = (clean(node, 200)?, clean(name, 200)?, clean(about, 200)?);
        // SAFETY: valid C strings; returns null or a handle we own.
        let handle = unsafe { lantern_link_capture_new(node.as_ptr(), sink as i32, name.as_ptr(), about.as_ptr()) };
        (!handle.is_null()).then_some(Capture { handle })
    }

    /// For the live checks: a capture that has begun to hear its node,
    /// opened again if the sound system joined it elsewhere, as the app does.
    #[cfg(test)]
    pub fn opened(node: &str, sink: bool) -> Self {
        let from = std::time::Instant::now();
        let mut c = Self::new(node, sink).expect("PipeWire should be there");
        while c.take_block().is_none() {
            assert!(from.elapsed().as_secs() < 12, "{node} was never heard");
            if !c.alive() {
                c = Self::new(node, sink).expect("PipeWire should be there");
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        c
    }

    /// The next 5 ms block of samples (left and right taking turns), once
    /// that much sound has come in.
    pub fn take_block(&mut self) -> Option<Vec<i16>> {
        let mut out = vec![0i16; BLOCK_SAMPLES];
        // SAFETY: out holds BLOCK_SAMPLES samples.
        let got = unsafe { lantern_link_capture_take(self.handle, out.as_mut_ptr(), BLOCK_SAMPLES) };
        (got == BLOCK_SAMPLES).then_some(out)
    }

    /// False once the node went away (the capture never moves elsewhere).
    pub fn alive(&self) -> bool {
        // SAFETY: our own live handle.
        unsafe { lantern_link_capture_alive(self.handle) != 0 }
    }

    /// Samples dropped because nobody took them in time.
    pub fn dropped(&self) -> u64 {
        // SAFETY: our own live handle.
        unsafe { lantern_link_capture_dropped(self.handle) }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: freed once, here.
        unsafe { lantern_link_capture_free(self.handle) }
    }
}

/// A mic-like device on this PC that plays sound from a paired PC.
pub struct LinkSource {
    handle: *mut c_void,
}

// SAFETY: as for Capture.
unsafe impl Send for LinkSource {}

impl LinkSource {
    /// `node` is PipeWire's own name for it (letters, digits, dots and
    /// underscores are kept; anything else becomes an underscore);
    /// `label` is what sound settings show.
    pub fn new(node: &str, label: &str) -> Option<Self> {
        let safe: String = node.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '_' }).collect();
        let name = clean(&safe, 100)?;
        let label = clean(label, 100).unwrap_or_else(|| CString::from(c"Lantern Link"));
        // SAFETY: valid C strings; returns null or a handle we own.
        let handle = unsafe { lantern_link_source_new(name.as_ptr(), label.as_ptr()) };
        (!handle.is_null()).then_some(LinkSource { handle })
    }

    /// Queue sound to play (left and right taking turns).
    pub fn push(&mut self, samples: &[i16]) {
        // SAFETY: a valid slice and its length.
        unsafe { lantern_link_source_push(self.handle, samples.as_ptr(), samples.len()) }
    }

    /// Samples waiting to play.
    pub fn queued(&self) -> usize {
        // SAFETY: our own live handle.
        unsafe { lantern_link_source_queued(self.handle) }
    }

    /// False once PipeWire dropped it (say PipeWire restarted).
    pub fn alive(&self) -> bool {
        // SAFETY: our own live handle.
        unsafe { lantern_link_source_alive(self.handle) != 0 }
    }
}

impl Drop for LinkSource {
    fn drop(&mut self) {
        // SAFETY: freed once, here.
        unsafe { lantern_link_source_free(self.handle) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_names_are_refused_or_made_safe() {
        assert!(clean("", 10).is_none());
        assert!(clean("a\nb", 10).is_none());
        assert!(clean("nul\0inside", 20).is_none());
        assert_eq!(clean("long name here", 4).unwrap().to_str().unwrap(), "long");
        // Without PipeWire these are None; with it, odd names never reach it.
        assert!(Capture::new("bad\u{7}name", true).is_none());
        assert!(Capture::new("", true).is_none());
        assert!(LinkSource::new("", "x").is_none());
    }

    /// Run by tests/pipewire_check.sh inside a private PipeWire with a tone
    /// playing into Chat: read Chat, play it out of a Link source, and hear
    /// it from that source with a second capture. That capture is opened
    /// first, while the source isn't there yet, so the sound system joins it
    /// somewhere else (here the silent no-mic) and, on WirePlumber 0.4, never
    /// moves it back. It must hear nothing from there, end, and be opened
    /// again, as the app does, and then hear the tone.
    #[test]
    #[ignore]
    fn live_link_sound_on_a_real_pipewire() {
        use std::time::{Duration, Instant};
        let peak = |b: &[i16]| b.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0);
        let mut from_chat = Capture::new("lantern_audio.channel.chat", true).expect("PipeWire should be there");
        let open = || Capture::named("lantern_audio.link.test", false, ("lantern_audio.test_listen", "Lantern Audio test")).expect("a capture of the Link source");
        let mut hear = open();
        std::thread::sleep(Duration::from_millis(300));
        let mut source = LinkSource::new("lantern_audio.link.test", "Lantern Link: test PC").expect("a Link source");
        let (mut sent, mut sent_peak, mut heard_peak, mut heard_blocks, mut opened) = (0usize, 0i32, 0i32, 0usize, 1);
        let mut first_loud: Option<(Duration, i32, usize)> = None;
        let mut most_queued_after = 0usize;
        let from = Instant::now();
        while from.elapsed() < Duration::from_secs(10) && heard_blocks < 300 {
            while let Some(b) = from_chat.take_block() {
                sent_peak = sent_peak.max(peak(&b));
                source.push(&b);
                sent += 1;
            }
            while let Some(b) = hear.take_block() {
                let p = peak(&b);
                if first_loud.is_none() && p > 1000 {
                    first_loud = Some((from.elapsed(), p, source.queued()));
                }
                if first_loud.is_some() {
                    heard_peak = heard_peak.max(p);
                    heard_blocks += 1;
                    most_queued_after = most_queued_after.max(source.queued());
                }
            }
            if !hear.alive() {
                hear = open();
                opened += 1;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let (at, first_peak, queued_then) = first_loud.unwrap_or((from.elapsed(), 0, 0));
        println!(
            "LINKSOUND sent {sent} blocks (peak {sent_peak}), heard {heard_blocks} blocks (peak {heard_peak}) from {} ms, opened {opened} time(s); first sound {first_peak} with {queued_then} queued, at most {most_queued_after} queued after",
            at.as_millis()
        );
        // Each block heard was sent first (the loop ends at 300 heard).
        assert!(sent >= 300 && sent >= heard_blocks, "Chat's sound comes in as blocks");
        assert!(sent_peak > 8000, "the tone in Chat is there at about half volume");
        assert!(heard_blocks >= 300, "the Link source plays");
        assert!(at < Duration::from_secs(5), "heard within one reopening: {} ms", at.as_millis());
        assert!(heard_peak > sent_peak / 2, "the Link source plays the tone it was given");
        // What piled up while nobody listened never comes out late or loud.
        // (At the 96 kHz this check runs at, converting the tone back and
        // forth can put its peaks up to about 1 dB over what was sent, so
        // 2 dB is the limit here.)
        assert!(first_peak <= sent_peak * 5 / 4 && heard_peak <= sent_peak * 5 / 4, "no louder than it was sent: {first_peak}, {heard_peak} against {sent_peak}");
        assert!(most_queued_after < 9_600, "sound doesn't pile up in the Link source once it plays: {most_queued_after}");
        assert!(from_chat.alive() && hear.alive() && source.alive());
        drop(hear);
        drop(source);
        drop(from_chat);
        // A mix that isn't there gives nothing and stops, rather than
        // falling back to the default output's sound.
        let mut missing = Capture::new("lantern_audio.mix.not_there", true).expect("a capture is made");
        let mut missing_blocks = 0usize;
        // (Longer than a capture waits for its node, so either way of ending
        // is seen.)
        for _ in 0..800 {
            while missing.take_block().is_some() {
                missing_blocks += 1;
            }
            if !missing.alive() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        println!("LINKSOUND missing mix: alive {}, blocks {missing_blocks}", missing.alive());
        assert!(!missing.alive() && missing_blocks == 0, "a missing mix is never read from another device");
        println!("LINKSOUND PASSED");
    }

    /// Run by tests/pipewire_check.sh with a tone playing into Chat and
    /// nothing in Music: a capture of Music that is also fed from Chat (as
    /// when WirePlumber joins it to another device) keeps none of Chat's
    /// sound, picks up again once only Music feeds it, and ends if it stays
    /// wrongly linked.
    #[test]
    #[ignore]
    fn live_capture_keeps_only_its_own_node() {
        use std::time::{Duration, Instant};
        let peak = |b: &[i16]| b.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0);
        let name = "lantern_audio.test_only_music";
        let mut music = Capture::named("lantern_audio.channel.music", true, (name, "Lantern Audio test")).expect("a capture of Music");
        let pw_link = |args: &[&str]| std::process::Command::new("pw-link").args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
        let wrong = |on: bool| {
            for side in ["FL", "FR"] {
                let (from, to) = (format!("lantern_audio.channel.chat:monitor_{side}"), format!("{name}:input_{side}"));
                let ok = (0..50).any(|_| {
                    let done = if on { pw_link(&[&from, &to]) } else { pw_link(&["-d", &from, &to]) };
                    done || { std::thread::sleep(Duration::from_millis(100)); false }
                });
                assert!(ok, "CAPTURE: couldn't {} the extra link", if on { "make" } else { "take away" });
            }
        };
        // Blocks for a while: (how many, loudest).
        let listen = |c: &mut Capture, ms: u64| {
            let from = Instant::now();
            let (mut n, mut most) = (0usize, 0i32);
            while from.elapsed() < Duration::from_millis(ms) {
                while let Some(b) = c.take_block() {
                    n += 1;
                    most = most.max(peak(&b));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            (n, most)
        };
        let (n, most) = listen(&mut music, 1000);
        println!("CAPTURE Music alone: {n} blocks, loudest {most}");
        assert!(n > 100 && most < 50 && music.alive(), "CAPTURE: Music alone should give silence: {n} blocks, loudest {most}");
        wrong(true);
        std::thread::sleep(Duration::from_millis(200));
        // Chat really is playing meanwhile, so the extra link carries it.
        let mut chat = Capture::named("lantern_audio.channel.chat", true, ("lantern_audio.test_chat", "Lantern Audio test")).expect("a capture of Chat");
        let (n, most) = listen(&mut music, 1000);
        let (_, chat_most) = listen(&mut chat, 600);
        drop(chat);
        println!("CAPTURE Music with Chat linked in too: {n} blocks, loudest {most} (Chat itself {chat_most})");
        assert!(chat_most > 8000, "CAPTURE: the tone in Chat should be playing ({chat_most})");
        assert!(most < 50, "CAPTURE: Chat's sound got into a capture of Music (loudest {most})");
        wrong(false);
        std::thread::sleep(Duration::from_millis(300));
        while music.take_block().is_some() {}
        let (n, most) = listen(&mut music, 1000);
        println!("CAPTURE Music alone again: {n} blocks, loudest {most}, alive {}", music.alive());
        assert!(n > 100 && most < 50 && music.alive(), "CAPTURE: it should pick up again: {n} blocks, loudest {most}");
        wrong(true);
        let (n, most) = listen(&mut music, 3600);
        println!("CAPTURE wrongly linked for 3.6 s: {n} blocks, loudest {most}, alive {}", music.alive());
        assert!(most < 50 && !music.alive(), "CAPTURE: left wrongly linked it should end, so it's opened again");
        drop(music);
        println!("CAPTURE PASSED");
    }

    /// The default mic right now, as WirePlumber has it.
    fn default_mic() -> String {
        let out = std::process::Command::new("pw-metadata").args(["0", "default.audio.source"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        out.split("\"name\":\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("").to_string()
    }

    /// Whether a node is there; None when PipeWire couldn't be read, which
    /// never counts as gone.
    fn there(name: &str) -> Option<bool> {
        let dump = std::process::Command::new("pw-dump").output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())?;
        // A whole read has PipeWire itself in it.
        dump.contains("PipeWire:Interface:Core").then(|| crate::sound_graph::parse(&dump).by_name(name).is_some())
    }
    fn gone(name: &str) -> bool {
        there(name) == Some(false)
    }

    /// Waits up to `ms` for `ok`, looking every 50 ms; gives whether it came.
    fn soon(ms: u64, ok: impl Fn() -> bool) -> bool {
        let from = std::time::Instant::now();
        while from.elapsed() < std::time::Duration::from_millis(ms) {
            if ok() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        ok()
    }

    /// Only for the check below: a Link mic in a program that then crashes.
    #[test]
    #[ignore]
    fn live_link_mic_helper_that_crashes() {
        // Only when the check below starts it: otherwise it would end a
        // whole run of the live tests, and leave a Link mic on a real PC.
        if std::env::var_os("LANTERN_LINKMIC_CRASH").is_none() {
            return;
        }
        let _source = LinkSource::new("lantern_audio.link.crash", "Lantern Link: crashing PC").expect("a Link source");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        std::process::abort();
    }

    /// Runs only in a sound system with no mic at all (tests/pipewire_check.sh
    /// starts a bare one for it): a Link mic must never be the PC's default
    /// mic unless the person picks it, since every app using the default mic
    /// would then hear the other PC. Its silent stand-in is, and it goes away
    /// with the Link mic, even when Lantern Audio crashes; a real mic plugged
    /// in later, or one the person picks, comes first.
    #[test]
    #[ignore]
    fn live_link_mic_is_never_the_default_by_itself() {
        use std::process::Command;
        let (link, stand_in) = ("lantern_audio.link.test", "lantern_audio.link.test.none");
        let before = default_mic();
        println!("LINKMIC no mic at all: default {before:?}");
        if !before.is_empty() {
            // (A PC's own mic was found: the check means nothing here.)
            println!("LINKMIC SKIPPED: this check needs a sound system with no mic at all, not {before}");
            return;
        }
        let source = LinkSource::new(link, "Lantern Link: test PC").expect("a Link source");
        let mut seen = Vec::new();
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let d = default_mic();
            if !seen.contains(&d) {
                seen.push(d);
            }
        }
        println!("LINKMIC with the Link mic open: default was {seen:?}");
        assert!(!seen.iter().any(|d| d == link), "LINKMIC: the Link mic became the default mic by itself");
        assert!(soon(3000, || default_mic() == stand_in), "LINKMIC: the silent stand-in should be the default, not {seen:?}");
        // A real mic plugged in later comes first.
        let made = Command::new("pw-cli").args(["create-node", "adapter", "{ factory.name = support.null-audio-sink node.name = pretend_later_mic media.class = Audio/Source/Virtual priority.session = 1000 object.linger = true audio.position = [ FL FR ] }"]).output().is_ok_and(|o| o.status.success());
        assert!(made, "LINKMIC: couldn't make a pretend mic");
        let real = soon(3000, || default_mic() == "pretend_later_mic");
        println!("LINKMIC a mic plugged in later is the default: {real}");
        assert!(real, "LINKMIC: a real mic plugged in later should be the default, not {}", default_mic());
        let _ = Command::new("pw-cli").args(["destroy", "pretend_later_mic"]).output();
        assert!(soon(3000, || default_mic() == stand_in), "LINKMIC: back to the stand-in, not {}", default_mic());
        // The person picks the Link mic: that's their choice, and it stands.
        let pick = |v: &str| Command::new("pw-metadata").args(["-n", "default", "0", "default.configured.audio.source", v, "Spa:String:JSON"]).output().is_ok_and(|o| o.status.success());
        assert!(pick(&format!("{{\"name\":\"{link}\"}}")), "LINKMIC: couldn't pick the Link mic");
        let picked = soon(3000, || default_mic() == link);
        println!("LINKMIC picked by the person, the Link mic is the default: {picked}");
        assert!(picked, "LINKMIC: a mic the person picks should be the default, not {}", default_mic());
        let _ = Command::new("pw-metadata").args(["-n", "default", "-d", "0", "default.configured.audio.source"]).output();
        assert!(soon(3000, || default_mic() == stand_in), "LINKMIC: back to the stand-in once the pick is gone, not {}", default_mic());
        assert!(there(stand_in) == Some(true), "LINKMIC: the stand-in should be there while the Link mic is");
        // Closing Link takes the stand-in away too.
        drop(source);
        let closed = soon(3000, || gone(link) && gone(stand_in));
        println!("LINKMIC closed: Link mic and stand-in gone {closed}, default {:?}", default_mic());
        assert!(closed, "LINKMIC: the stand-in stayed after the Link mic closed");
        // So does a crash.
        let me = std::env::current_exe().expect("this test program");
        let mut child = Command::new(me).args(["--ignored", "--exact", "link_audio::tests::live_link_mic_helper_that_crashes"]).env("LANTERN_LINKMIC_CRASH", "1").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().expect("the crashing helper");
        let came = soon(5000, || there("lantern_audio.link.crash.none") == Some(true));
        let _ = child.wait();
        let crash_gone = soon(3000, || gone("lantern_audio.link.crash") && gone("lantern_audio.link.crash.none"));
        println!("LINKMIC after a crash: stand-in was there {came}, gone after {crash_gone}");
        assert!(came && crash_gone, "LINKMIC: after a crash the stand-in should go too");
        println!("LINKMIC PASSED");
    }

    /// Runs only with a real PipeWire (tests/pipewire_check.sh, which runs it
    /// with MALLOC_PERTURB_ so freed memory is spoiled at once): streams of
    /// every kind opened and closed over and over while sound flows. A call
    /// PipeWire queued for a stream just before it closed must never run on
    /// a freed stream (PipeWire before 1.5.85 doesn't clear them itself).
    #[test]
    #[ignore]
    fn live_streams_open_and_close_while_sound_flows() {
        use crate::meters::{Meters, Target};
        use std::time::{Duration, Instant};
        let from = Instant::now();
        let (mut closed, mut flowing) = (0usize, 0usize);
        let mut meters = Meters::new().expect("PipeWire should be there");
        let mut turn = 0usize;
        let tone: Vec<i16> = (0..960).map(|i| (8000.0 * (std::f64::consts::TAU * f64::from(i) / 96.0).sin()) as i16).flat_map(|v| [v; 2]).collect();
        while from.elapsed() < Duration::from_secs(45) && flowing < 15 {
            turn += 1;
            // Five at a time, all with sound running: captures of a channel and
            // a mix that play, a Link mic with sound going in and something
            // listening to it, and a player.
            let mut caps: Vec<Capture> = ["lantern_audio.channel.chat", "lantern_audio.mix.you"].iter().filter_map(|n| Capture::new(n, true)).collect();
            let mic_name = format!("lantern_audio.link.churn{}", turn % 3);
            let mut mic = LinkSource::new(&mic_name, "Lantern Link: churn").expect("a Link source");
            // Something listens to the Link mic, so its sound runs too.
            if let Some(c) = Capture::named(&mic_name, false, ("lantern_audio.test_churn", "Lantern Audio test")) {
                caps.push(c);
            }
            let mut player = crate::player::Player::new("lantern_audio.channel.system", "Lantern Audio churn");
            let beep: Vec<f32> = (0..4800).map(|i| (0.1 * (std::f64::consts::TAU * f64::from(i) / 96.0).sin()) as f32).flat_map(|v| [v, v]).collect();
            if let Some(p) = player.as_mut() {
                p.play(&beep, true);
            }
            // The meters change every round, to nodes that are playing, so
            // each closes while its sound runs.
            let first = if turn % 2 == 0 { "lantern_audio.channel.chat" } else { "lantern_audio.mix.you" };
            meters.set(&[Target { node: first.into(), sink: true, awake: false }, Target { node: mic_name.clone(), sink: false, awake: false }]);
            // Each round waits until sound runs (up to 4 s), then closes
            // everything a little later, while it still runs.
            let extra = Duration::from_millis(30 + (turn as u64 * 137) % 300);
            let t = Instant::now();
            let (mut heard, mut since) = (0usize, None::<Instant>);
            while t.elapsed() < Duration::from_secs(4) && since.is_none_or(|at| at.elapsed() < extra) {
                mic.push(&tone);
                for c in caps.iter_mut() {
                    while c.take_block().is_some() {
                        heard += 1;
                    }
                }
                let _ = meters.read();
                if since.is_none() && (heard > 0 || player.as_ref().is_some_and(|p| p.ready())) {
                    since = Some(Instant::now());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            // A round counts only if sound was really running in it.
            if since.is_some() {
                flowing += 1;
            }
            if std::env::var_os("LANTERN_CHURN_DEBUG").is_some() {
                println!("CHURN round {turn}: {} ms, {heard} blocks heard, {} captures", t.elapsed().as_millis(), caps.len());
            }
            closed += caps.len() + 1 + usize::from(player.is_some());
            // Every other round the Link mic goes first, while it's still
            // being listened to.
            if turn % 2 == 0 {
                drop(mic);
                drop(caps);
            } else {
                drop(caps);
                drop(mic);
            }
            drop(player);
        }
        drop(meters);
        println!("CHURN {turn} rounds ({flowing} closed while sound ran), {closed} streams closed");
        // (Under this much coming and going the session manager can take more
        // than a round to link things up, so a round may get no sound.)
        assert!(flowing >= 10, "CHURN: too few rounds had sound running to tell");
        println!("CHURN PASSED");
    }
}

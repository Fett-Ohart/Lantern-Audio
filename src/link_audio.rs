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
    fn lantern_link_source_new(node_name: *const c_char, description: *const c_char) -> *mut c_void;
    fn lantern_link_source_push(handle: *mut c_void, samples: *const i16, count: usize);
    fn lantern_link_source_queued(handle: *mut c_void) -> usize;
    fn lantern_link_source_alive(handle: *mut c_void) -> i32;
    fn lantern_link_source_free(handle: *mut c_void);
}

/// Who's listening, as a node's name and the words people see: anyone who
/// looks at their sound settings can tell a recording from Link.
pub const LINK: (&str, &str) = ("lantern_audio.link_send", "Lantern Link (sending)");
pub const RECORDING: (&str, &str) = ("lantern_audio.recording", "Recording (Lantern Audio)");
pub const REPLAY: (&str, &str) = ("lantern_audio.replay", "Instant replay (Lantern Audio)");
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
/// 48 kHz. Use from one thread.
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
    /// it from that source with a second capture.
    #[test]
    #[ignore]
    fn live_link_sound_on_a_real_pipewire() {
        let mut from_chat = Capture::new("lantern_audio.channel.chat", true).expect("PipeWire should be there");
        let mut source = LinkSource::new("lantern_audio.link.test", "Lantern Link: test PC").expect("a Link source");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut hear = Capture::new("lantern_audio.link.test", false).expect("a capture of the Link source");
        let mut sent = 0usize;
        let mut sent_peak = 0i32;
        let mut heard_peak = 0i32;
        let mut heard_blocks = 0usize;
        for _ in 0..600 {
            while let Some(b) = from_chat.take_block() {
                sent_peak = sent_peak.max(b.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0));
                source.push(&b);
                sent += 1;
            }
            while let Some(b) = hear.take_block() {
                heard_peak = heard_peak.max(b.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0));
                heard_blocks += 1;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        println!("LINKSOUND sent {sent} blocks (peak {sent_peak}), heard {heard_blocks} blocks (peak {heard_peak}), queued {}", source.queued());
        assert!(sent > 300, "Chat's sound comes in as blocks");
        assert!(sent_peak > 8000, "the tone in Chat is there at about half volume");
        assert!(heard_blocks > 300, "the Link source plays");
        assert!(heard_peak > sent_peak / 2, "the Link source plays the tone it was given");
        assert!(source.queued() < 48_000, "sound doesn't pile up in the Link source");
        assert!(from_chat.alive() && hear.alive() && source.alive());
        drop(hear);
        drop(source);
        drop(from_chat);
        // A mix that isn't there gives nothing and stops, rather than
        // falling back to the default output's sound.
        let mut missing = Capture::new("lantern_audio.mix.not_there", true).expect("a capture is made");
        let mut missing_blocks = 0usize;
        for _ in 0..400 {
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
}

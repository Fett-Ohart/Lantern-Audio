// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Sound levels for the meters (stage 6), from cpp/pw_meters.cpp.
//!
//! Each meter listens to one PipeWire node: a channel or mix (a sink's
//! monitor) or a mic. Nothing here changes the sound; the listeners are
//! passive and only run while a window that shows meters is open.

use std::ffi::{CString, c_char, c_void};

unsafe extern "C" {
    fn lantern_meters_new() -> *mut c_void;
    fn lantern_meters_set(handle: *mut c_void, count: usize, names: *const *const c_char, capture_sink: *const u8) -> i32;
    fn lantern_meters_read(handle: *mut c_void, out: *mut f32, count: usize);
    fn lantern_meters_free(handle: *mut c_void);
}

/// What one meter listens to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Target {
    /// A PipeWire node name; empty for no meter.
    pub node: String,
    /// The node is an output (listen to what plays into it), not a mic.
    pub sink: bool,
}

/// The meters' listeners. Use from one thread only.
pub struct Meters {
    handle: *mut c_void,
    count: usize,
}

impl Meters {
    /// None if PipeWire isn't there (or the app was built without it).
    pub fn new() -> Option<Self> {
        // SAFETY: no arguments; returns null or a handle we own.
        let handle = unsafe { lantern_meters_new() };
        (!handle.is_null()).then_some(Meters { handle, count: 0 })
    }

    pub fn set(&mut self, targets: &[Target]) {
        // A name with a NUL in it can't be a node name: no meter there.
        let names: Vec<CString> = targets.iter().map(|t| CString::new(t.node.as_str()).unwrap_or_default()).collect();
        let ptrs: Vec<*const c_char> = names.iter().map(|n| n.as_ptr()).collect();
        let sinks: Vec<u8> = targets.iter().map(|t| u8::from(t.sink)).collect();
        // SAFETY: the handle is ours; the arrays hold `targets.len()` items
        // and outlive the call (the C side copies the names).
        unsafe { lantern_meters_set(self.handle, targets.len(), ptrs.as_ptr(), sinks.as_ptr()) };
        self.count = targets.len();
    }

    /// The loudest sample each meter heard since the last call (0 to 4).
    pub fn read(&mut self) -> Vec<f32> {
        let mut out = vec![0.0; self.count];
        // SAFETY: the handle is ours; `out` has room for `count` floats.
        unsafe { lantern_meters_read(self.handle, out.as_mut_ptr(), out.len()) };
        out
    }
}

impl Drop for Meters {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and isn't used again.
        unsafe { lantern_meters_free(self.handle) };
    }
}

/// A peak (1.0 = full scale) as a meter position: -60 dB at the bottom,
/// 0 dB at the top.
pub fn position(peak: f32) -> f32 {
    if !peak.is_finite() || peak <= 0.001 {
        return 0.0;
    }
    ((20.0 * peak.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_become_meter_positions() {
        assert_eq!(position(0.0), 0.0);
        assert_eq!(position(f32::NAN), 0.0);
        assert_eq!(position(-1.0), 0.0);
        assert!((position(1.0) - 1.0).abs() < 1e-6);
        assert!((position(4.0) - 1.0).abs() < 1e-6);
        assert!((position(0.1) - 2.0 / 3.0).abs() < 1e-4, "-20 dB is two thirds up");
        assert!((position(0.001)).abs() < 1e-6, "-60 dB is the bottom");
    }

    /// Run by tests/pipewire_check.sh inside a private PipeWire, with a
    /// tone playing into the Chat channel.
    #[test]
    #[ignore]
    fn live_meters_on_a_real_pipewire() {
        let mut m = Meters::new().expect("PipeWire should be there");
        let t = |n: &str| Target { node: n.into(), sink: true };
        m.set(&[t("lantern_audio.channel.chat"), t("lantern_audio.channel.music"), t("no.such.node")]);
        let mut heard = [0.0f32; 3];
        for round in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            for (h, v) in heard.iter_mut().zip(m.read()) {
                *h = h.max(v);
            }
            if round == 20 {
                // Asking again for the same nodes keeps them going.
                m.set(&[t("lantern_audio.channel.chat"), t("lantern_audio.channel.music"), t("no.such.node")]);
            }
        }
        println!("METERS heard {heard:?}");
        assert!(heard[0] > 0.2, "the tone in Chat shows on Chat's meter");
        assert!(heard[1] < 0.01, "Music's meter stays still");
        assert_eq!(heard[2], 0.0, "a missing node gives a still meter");
        // Fewer meters, then none, then gone.
        m.set(&[t("lantern_audio.channel.chat")]);
        assert_eq!(m.read().len(), 1);
        m.set(&[]);
        drop(m);
        println!("METERS PASSED");
    }

    #[test]
    fn odd_names_and_no_pipewire_are_safe() {
        // Without a PipeWire to talk to this is None; with one, odd names
        // simply give no meter.
        if let Some(mut m) = Meters::new() {
            m.set(&[Target { node: "has\0nul".into(), sink: true }, Target::default()]);
            assert_eq!(m.read().len(), 2);
            m.set(&[]);
            assert!(m.read().is_empty());
        }
    }
}

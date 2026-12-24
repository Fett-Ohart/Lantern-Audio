// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Pictures for the screen of a Mix or Mix Create, drawn by
//! cpp/mix_screen.cpp with Qt and packed as JPEG (src/mix_jpeg.rs), the only
//! kind the device takes.

use std::ffi::{CString, c_char, c_uchar, c_void};

unsafe extern "C" {
    fn lantern_mix_draw(keep_as: *const c_char, json: *const c_char, out: *mut *mut c_uchar, w: *mut i32, h: *mut i32) -> bool;
    fn lantern_mix_free(p: *mut c_uchar);
    fn lantern_mix_forget(prefix: *const c_char);
    fn lantern_mix_add_pictures(engine: *mut c_void);
}

/// How finely the pictures are packed, 1 to 100.
const QUALITY: u8 = 90;

/// Draw one part of the screen (see [`crate::mix_surface`] for what the JSON
/// holds). The picture is also kept as `keep_as` ("device id/part") for the
/// window's own copy of the screen, unless that's empty. Main thread only.
pub fn draw(keep_as: &str, json: &str) -> Option<Vec<u8>> {
    let (keep_as, json) = (CString::new(keep_as).ok()?, CString::new(json).ok()?);
    let (mut p, mut w, mut h) = (std::ptr::null_mut(), 0, 0);
    // SAFETY: both strings outlive the call; `p`, `w` and `h` are ours.
    let ok = unsafe { lantern_mix_draw(keep_as.as_ptr(), json.as_ptr(), &mut p, &mut w, &mut h) };
    let (w, h) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    if !ok || p.is_null() {
        return None;
    }
    // SAFETY: `p` holds w * h * 3 bytes made by the C++ side, freed once here.
    let rgb = unsafe { std::slice::from_raw_parts(p, w * h * 3) }.to_vec();
    unsafe { lantern_mix_free(p) };
    crate::mix_jpeg::pack(&rgb, w, h, QUALITY)
}

/// Forget the kept pictures of a device that's gone.
pub fn forget(device: &str) {
    if let Ok(p) = CString::new(format!("{device}/")) {
        // SAFETY: the string outlives the call.
        unsafe { lantern_mix_forget(p.as_ptr()) };
    }
}

/// Let the window show kept pictures as `image://mixscreen/<device id>/<part>`.
///
/// # Safety
/// `engine` must be the app's live QML engine, on the main thread.
pub unsafe fn add_pictures(engine: *mut c_void) {
    // SAFETY: as promised by the caller.
    unsafe { lantern_mix_add_pictures(engine) }
}

/// A plain block of one colour, for `lantern-audio check mix screen` and tests.
pub fn plain_block(rgb: u32, w: usize, h: usize) -> Option<Vec<u8>> {
    let [_, r, g, b] = rgb.to_be_bytes();
    crate::mix_jpeg::pack(&[r, g, b].repeat(w * h), w, h, QUALITY)
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Pictures for the screen of a Mix or Mix Create, drawn by
//! cpp/mix_screen.cpp with Qt and packed as JPEG, the only kind the device
//! takes.

use std::ffi::{CString, c_char, c_uchar, c_void};

unsafe extern "C" {
    fn lantern_mix_draw(keep_as: *const c_char, json: *const c_char, out: *mut *mut c_uchar, len: *mut usize) -> bool;
    fn lantern_mix_block(rgb: u32, w: i32, h: i32, out: *mut *mut c_uchar, len: *mut usize) -> bool;
    fn lantern_mix_free(p: *mut c_uchar);
    fn lantern_mix_forget(prefix: *const c_char);
    fn lantern_mix_add_pictures(engine: *mut c_void);
}

fn take(ok: bool, p: *mut c_uchar, len: usize) -> Option<Vec<u8>> {
    if !ok || p.is_null() {
        return None;
    }
    // SAFETY: `p` holds `len` bytes made by the C++ side, freed once here.
    let v = unsafe { std::slice::from_raw_parts(p, len) }.to_vec();
    unsafe { lantern_mix_free(p) };
    Some(v)
}

/// Draw one part of the screen (see [`crate::mix_surface`] for what the JSON
/// holds). The picture is also kept as `keep_as` ("device id/part") for the
/// window's own copy of the screen, unless that's empty. Main thread only.
pub fn draw(keep_as: &str, json: &str) -> Option<Vec<u8>> {
    let (keep_as, json) = (CString::new(keep_as).ok()?, CString::new(json).ok()?);
    let (mut p, mut len) = (std::ptr::null_mut(), 0);
    // SAFETY: both strings outlive the call; `p` and `len` are ours.
    let ok = unsafe { lantern_mix_draw(keep_as.as_ptr(), json.as_ptr(), &mut p, &mut len) };
    let got = take(ok, p, len);
    if got.is_none() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| log::warn!("couldn't draw the Mix's screen: Qt's JPEG plugin may be missing"));
    }
    got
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

/// A plain block of one colour, for tests.
#[cfg_attr(not(test), allow(dead_code))]
pub fn plain_block(rgb: u32, w: i32, h: i32) -> Option<Vec<u8>> {
    let (mut p, mut len) = (std::ptr::null_mut(), 0);
    // SAFETY: `p` and `len` are ours.
    let ok = unsafe { lantern_mix_block(rgb, w, h, &mut p, &mut len) };
    take(ok, p, len)
}

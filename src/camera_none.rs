// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Cameras where there's no Video4Linux2 (PawOS): none yet.

use crate::video::Thing;
use lantern_video::live::{OpenEye, Trouble};

pub fn list() -> Vec<Thing> {
    Vec::new()
}

pub fn open(_: &str) -> OpenEye {
    Box::new(|_| Err(Trouble::Why("Cameras don't work here yet.".into())))
}

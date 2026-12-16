// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The `lantern-audio` program. All of it lives in the library (src/lib.rs),
//! so the tests can use the same code.

fn main() -> anyhow::Result<()> {
    lantern_audio::run()
}

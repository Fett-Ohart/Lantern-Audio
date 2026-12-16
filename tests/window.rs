// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Whole-app checks that open the real window.
//!
//! - `selftest`: runs `lantern-audio selftest`, which clicks through every
//!   page in every style with pretend devices (see qml/SelfTest.qml). Runs
//!   without a screen, so it works anywhere `cargo test` does.
//! - `tray`: checks the tray icon over the same protocol KDE Plasma uses
//!   (see tests/tray_check.py). Needs dbus-run-session, xvfb-run and the
//!   python3 dbus-next package; it says so and skips when they're missing.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_lantern-audio");

#[test]
fn selftest() {
    let out = Command::new("timeout")
        .args(["240", BIN, "selftest"])
        .env("QT_QPA_PLATFORM", "offscreen")
        .env("QT_QUICK_BACKEND", "software")
        .output()
        .expect("run the self-test");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let failed: Vec<_> = stdout.lines().filter(|l| l.starts_with("SELFTEST FAIL")).collect();
    assert!(failed.is_empty(), "self-test failures:\n{}", failed.join("\n"));
    assert!(out.status.success() && stdout.contains("SELFTEST PASSED"), "self-test didn't finish:\n{stdout}\n{stderr}");
    // Any QML warning (a broken binding, a missing property) fails the test.
    let warnings: Vec<_> = stderr.lines().filter(|l| l.contains(".qml:")).collect();
    assert!(warnings.is_empty(), "QML warnings:\n{}", warnings.join("\n"));
}

#[test]
fn tray() {
    let have = |cmd: &str, arg: &str| Command::new(cmd).arg(arg).output().is_ok_and(|o| o.status.success());
    let python_ok = Command::new("python3").args(["-c", "import dbus_next"]).output().is_ok_and(|o| o.status.success());
    if !(have("dbus-run-session", "--version") && have("which", "xvfb-run") && python_ok) {
        eprintln!("SKIPPED tray check: needs dbus-run-session, xvfb-run and python3 dbus-next");
        return;
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tray_check.py");
    let out = Command::new("timeout")
        .args(["180", "dbus-run-session", "--", "xvfb-run", "-a", "python3", script, BIN])
        .output()
        .expect("run the tray check");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && stdout.contains("TRAY PASSED"), "tray check failed:\n{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
}

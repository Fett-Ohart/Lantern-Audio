// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Whole-app checks that open the real window.
//!
//! - `selftest`: runs `lantern-audio selftest`, which clicks through every
//!   page in every style with pretend devices (see qml/SelfTest.qml). Runs
//!   without a screen, so it works anywhere `cargo test` does.
//! - `selftest_simple`: the same for the Simple view (qml/easy/EasyChecks.qml).
//! - `stop_signal`: with a simulated Mix Create's screen in use, the signal a
//!   computer sends at log-out ends the app cleanly, not on the spot.
//! - `ends_while_watching`: closing and Quit end the app with another PC's
//!   video open.
//! - `desktop_message`: what the desktop gets of a message (tests/
//!   message_check.py). Needs dbus-run-session and python3 dbus-next.
//! - `helper_signals`: the sound extras' helper ends only when the app does.
//! - `tray`: checks the tray icon over the same protocol KDE Plasma uses
//!   (see tests/tray_check.py). Needs dbus-run-session, xvfb-run and the
//!   python3 dbus-next package; it says so and skips when they're missing.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_lantern-audio");

#[test]
fn selftest() {
    window_check("");
}

#[test]
fn selftest_simple() {
    window_check("simple");
}

/// Both ways of ending Lantern Audio really end it while the window with
/// another PC's video is open: that window says no to an ordinary close.
#[test]
fn ends_while_watching() {
    let run = |how: &str| {
        let out = Command::new("timeout")
            .args(["60", BIN, "selftest"])
            .env("LANTERN_SELFTEST_VIEW", format!("ending-{how}"))
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("QT_QUICK_BACKEND", "software")
            .output()
            .expect("run the app");
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(!said.contains("SELFTEST FAIL") && said.contains("SELFTEST ENDING"), "{how}: it didn't get that far:\n{said}");
        assert_eq!(out.status.code(), Some(0), "{how}: it's still running after a minute:\n{said}");
    };
    std::thread::scope(|s| {
        s.spawn(|| run("close"));
        s.spawn(|| run("quit"));
    });
}

fn window_check(view: &str) {
    let out = Command::new("timeout")
        .args(["900", BIN, "selftest"])
        .env("LANTERN_SELFTEST_VIEW", view)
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

/// The extras' helper outlives the signals a desktop sends every program at
/// log-out, and ends when Lantern Audio does (its input closes): it has to put
/// the sound straight first.
#[test]
fn helper_signals() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    let dir = std::env::temp_dir().join(format!("lantern-helper-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a throwaway folder");
    let mut helper = Command::new(BIN).arg("sound-extras").env("XDG_RUNTIME_DIR", &dir).env("PIPEWIRE_REMOTE", "lantern-none").stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("start the helper");
    // Up once it ignores SIGTERM (the kernel's own list says so).
    let ready = |id: u32| {
        let status = std::fs::read_to_string(format!("/proc/{id}/status")).unwrap_or_default();
        let ignored = status.lines().find_map(|l| l.strip_prefix("SigIgn:")).and_then(|v| u64::from_str_radix(v.trim(), 16).ok()).unwrap_or(0);
        ignored & (1 << 14) != 0
    };
    let from = Instant::now();
    while !ready(helper.id()) && helper.try_wait().expect("look at it").is_none() && from.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(500));
    if helper.try_wait().expect("look at it").is_some() {
        let out = helper.wait_with_output().expect("what it said");
        let _ = std::fs::remove_dir_all(&dir);
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.code() == Some(1) && said.contains("need PipeWire"), "the helper ended by itself: {said}");
        eprintln!("SKIPPED helper signals: this build has no PipeWire");
        return;
    }
    for signal in ["-TERM", "-INT", "-HUP"] {
        Command::new("kill").args([signal, &helper.id().to_string()]).status().expect("send the signal");
        std::thread::sleep(Duration::from_millis(300));
        assert!(helper.try_wait().expect("look at it").is_none(), "{signal} ended the helper");
    }
    drop(helper.stdin.take());
    let asked = Instant::now();
    while asked.elapsed() < Duration::from_secs(8) {
        if helper.try_wait().expect("look at it").is_some() {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = helper.kill();
    let _ = helper.wait();
    panic!("the helper stayed after its input closed");
}

/// The desktop gets a message's title as it is and its text escaped.
#[test]
fn desktop_message() {
    let ok = |cmd: &str, args: &[&str]| Command::new(cmd).args(args).output().is_ok_and(|o| o.status.success());
    if !(ok("dbus-run-session", &["--version"]) && ok("python3", &["-c", "import dbus_next"])) {
        eprintln!("SKIPPED desktop message: needs dbus-run-session and python3 dbus-next");
        return;
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/message_check.py");
    let out = Command::new("timeout").args(["240", "dbus-run-session", "--", "python3", script, BIN]).output().expect("run the check");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("MESSAGE PASSED"), "{said}\n{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn stop_signal() {
    use std::os::unix::process::ExitStatusExt;
    use std::time::{Duration, Instant};
    let home = std::env::temp_dir().join(format!("lantern-stop-{}", std::process::id()));
    std::fs::create_dir_all(&home).expect("a throwaway home");
    let run = |signal: &str| {
        let mut app = Command::new(BIN)
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("QT_QUICK_BACKEND", "software")
            .env("LANTERN_SIM", "mixcreate")
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("XDG_RUNTIME_DIR", &home)
            .spawn()
            .expect("start the app");
        std::thread::sleep(Duration::from_secs(6));
        assert!(app.try_wait().expect("look at the app").is_none(), "the app stopped by itself");
        Command::new("kill").args([signal, &app.id().to_string()]).status().expect("send the signal");
        let asked = Instant::now();
        while asked.elapsed() < Duration::from_secs(20) {
            if let Some(status) = app.try_wait().expect("look at the app") {
                assert_eq!((status.code(), status.signal()), (Some(0), None), "{signal} should end the app the way Quit does");
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = app.kill();
        let _ = app.wait();
        panic!("{signal} didn't end the app");
    };
    run("-TERM");
    run("-INT");
    let _ = std::fs::remove_dir_all(&home);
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

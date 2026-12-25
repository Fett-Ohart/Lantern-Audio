// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Notices at once when an app starts or stops playing, or a sound device
//! comes or goes (cpp/pw_notice.cpp). The mixer reads the whole sound system
//! only every two seconds; with this a new app shows up in it right away.
//! Without it (no PipeWire at build time, say) that usual look still finds
//! everything.

use std::ffi::c_void;
use std::sync::mpsc;
use std::time::Duration;

unsafe extern "C" {
    fn lantern_notice_new(tell: extern "C" fn(*mut c_void), who: *mut c_void) -> *mut c_void;
    fn lantern_notice_alive(handle: *mut c_void) -> i32;
    fn lantern_notice_free(handle: *mut c_void);
}

/// An app's sound appears, then is linked a moment later: both are waited
/// for, so one look sees it all.
const TOGETHER: Duration = Duration::from_millis(120);
/// However much goes on, no more looks than one in this time.
const APART: Duration = Duration::from_millis(400);
/// How often a lost connection (the sound restarted) is noticed and tried
/// again.
const AGAIN: Duration = Duration::from_secs(2);

struct Notice {
    handle: *mut c_void,
    // Where the C side sends to: freed only after it has stopped.
    _tell: Box<mpsc::Sender<()>>,
}

extern "C" fn heard(who: *mut c_void) {
    // SAFETY: `who` is the boxed sender of a live Notice.
    let tell = unsafe { &*(who as *const mpsc::Sender<()>) };
    let _ = tell.send(());
}

impl Notice {
    fn new() -> Option<(Self, mpsc::Receiver<()>)> {
        let (tx, rx) = mpsc::channel();
        let tell = Box::new(tx);
        // SAFETY: the box outlives the handle (see Drop), and stays put.
        let handle = unsafe { lantern_notice_new(heard, &*tell as *const mpsc::Sender<()> as *mut c_void) };
        (!handle.is_null()).then_some((Notice { handle, _tell: tell }, rx))
    }

    fn alive(&self) -> bool {
        // SAFETY: our own live handle.
        unsafe { lantern_notice_alive(self.handle) != 0 }
    }
}

impl Drop for Notice {
    fn drop(&mut self) {
        // SAFETY: our own handle, not used again; nothing calls `heard`
        // after this returns.
        unsafe { lantern_notice_free(self.handle) }
    }
}

/// Call `look` soon after anything changes, until it says nobody listens.
pub fn start(look: impl Fn() -> bool + Send + 'static) {
    let spawned = std::thread::Builder::new().name("lantern-notice".into()).spawn(move || {
        loop {
            if let Some((notice, heard)) = Notice::new() {
                while notice.alive() {
                    if heard.recv_timeout(AGAIN).is_err() {
                        continue;
                    }
                    std::thread::sleep(TOGETHER);
                    while heard.try_recv().is_ok() {}
                    if !look() {
                        return;
                    }
                    std::thread::sleep(APART - TOGETHER);
                }
            }
            std::thread::sleep(AGAIN);
        }
    });
    if let Err(e) = spawned {
        log::warn!("couldn't start listening for sound changes: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Run by tests/pipewire_check.sh inside a private PipeWire: an app that
    /// starts to play is noticed within a second, also while the sound
    /// system has a lot to do.
    #[test]
    #[ignore]
    fn live_a_new_app_is_noticed_at_once() {
        let (tx, looks) = mpsc::channel();
        start(move || tx.send(()).is_ok());
        // What's there at the start counts as news once.
        while looks.recv_timeout(Duration::from_secs(1)).is_ok() {}
        let quiet = looks.recv_timeout(Duration::from_secs(3)).is_err();
        assert!(quiet, "NOTICE: nothing changed, so nothing to look at");
        let mut worst = Duration::ZERO;
        for round in 0..6 {
            // From the third on, others read the sound system all the time.
            let mut busy: Vec<_> = (0..if round < 2 { 0 } else { 3 })
                .map(|_| std::process::Command::new("sh").args(["-c", "while :; do pw-dump > /dev/null; done"]).spawn().unwrap())
                .collect();
            std::thread::sleep(Duration::from_millis(500));
            let from = Instant::now();
            let mut app = std::process::Command::new("pw-play").args(["-P", "{ application.name = \"Notice test\" }", "silence.wav"]).spawn().unwrap();
            let mut tools = crate::sound_graph::Real::default();
            let mut listed = false;
            while from.elapsed() < Duration::from_secs(5) && !listed {
                if looks.recv_timeout(Duration::from_millis(100)).is_ok() {
                    use crate::sound_graph::Tools;
                    let g = crate::sound_graph::parse(&tools.dump().unwrap_or_default());
                    listed = g.apps().iter().any(|a| a.app == "Notice test" && !a.sends_to.is_empty());
                }
            }
            let took = from.elapsed();
            println!("NOTICE round {round}: listed {listed} after {} ms", took.as_millis());
            worst = worst.max(took);
            let _ = app.kill();
            let _ = app.wait();
            for b in &mut busy {
                let _ = b.kill();
                let _ = b.wait();
            }
            assert!(listed);
            while looks.recv_timeout(Duration::from_secs(1)).is_ok() {}
        }
        assert!(worst < Duration::from_millis(1500), "NOTICE: too late, {worst:?}");
        println!("NOTICE PASSED");
    }
}

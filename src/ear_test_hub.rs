// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The bridge between the ear tuning window and the listening test.
//!
//! `EarTest` is one shared Qt object (a QML singleton). The window calls
//! `tick` on a short timer while a test runs; the test itself is
//! `src/ear_tuning.rs`, and the beeps go out through `src/player.rs`, to the
//! Beacn headphones only.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// "idle", "running", "paused" or "done".
        #[qproperty(QString, state)]
        /// Each ear's progress, 0 to 1.
        #[qproperty(f64, left)]
        #[qproperty(f64, right)]
        /// Presses while nothing was playing.
        #[qproperty(i32, stray)]
        /// What went wrong, in plain words (empty if nothing).
        #[qproperty(QString, problem)]
        type EarTest = super::EarTestRust;

        /// Start the test on this output (a PipeWire node name). `eq` is what
        /// `DeviceHub.ear_eq()` gives. With `pretend`, nothing is played.
        #[qinvokable]
        fn start(self: Pin<&mut EarTest>, output: &QString, eq: &QString, pretend: bool) -> bool;

        /// Play one easy beep in each ear, to show what to listen for.
        #[qinvokable]
        fn example(self: Pin<&mut EarTest>, output: &QString, eq: &QString, pretend: bool) -> bool;

        /// The window calls this about 20 times a second, while a test runs
        /// and while the example can be played.
        #[qinvokable]
        fn tick(self: Pin<&mut EarTest>);

        /// "I heard it".
        #[qinvokable]
        fn heard(self: Pin<&mut EarTest>);

        #[qinvokable]
        fn pause(self: Pin<&mut EarTest>);

        #[qinvokable]
        fn resume(self: Pin<&mut EarTest>);

        /// Stop and forget the test, and let go of the output.
        #[qinvokable]
        fn stop(self: Pin<&mut EarTest>);

        /// The device didn't take the settings the test needs: say so.
        #[qinvokable]
        fn not_set_up(self: Pin<&mut EarTest>);

        /// The finished results as JSON: `[[left...], [right...]]`, or "".
        #[qinvokable]
        fn results(self: &EarTest) -> QString;

        /// How each pitch in some results compares with the person's own
        /// middle, for the chart: `[[left...], [right...]]` in dB, higher
        /// is heard better.
        #[qinvokable]
        fn compare(self: &EarTest, results: &QString) -> QString;

        /// Self-test only: answer the whole test at once, as someone who
        /// hears the high sounds less well in the right ear.
        #[qinvokable]
        fn finish_for_test(self: Pin<&mut EarTest>);
    }
}

use crate::ear_tuning::{self as et, Beep, EarTest};
use crate::player::{Player, beep};
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use std::pin::Pin;
use std::time::Instant;

const NO_OUTPUT: &str = "Lantern Audio can't find your Beacn headphones in this computer's sound. Check that the device is plugged in, then try again.";
const ODD_EQ: &str = "Your headphone EQ is set in a way this test can't allow for. Pick the Flat EQ, then try again.";
const NOT_SET_UP: &str = "Your device didn't take or show a setting this test needs, so it can't start. Unplug it, plug it back in, and try again.";
const GONE: &str = "Your Beacn headphones went away, so the test stopped. Plug the device in and start again.";

pub struct EarTestRust {
    state: QString,
    left: f64,
    right: f64,
    stray: i32,
    problem: QString,
    test: Option<EarTest>,
    player: Option<Player>,
    pretend: bool,
    /// The test waits because its beeps don't reach the headphones.
    held: bool,
    began: Instant,
}

impl Default for EarTestRust {
    fn default() -> Self {
        Self {
            state: QString::from("idle"),
            left: 0.0,
            right: 0.0,
            stray: 0,
            problem: QString::default(),
            test: None,
            player: None,
            pretend: false,
            held: false,
            began: Instant::now(),
        }
    }
}

/// Read what `DeviceHub.ear_eq()` gives. None for anything odd: a beep is
/// never played with an EQ the test can't allow for.
fn read_eq(text: &str) -> Option<[[f64; 7]; 2]> {
    serde_json::from_str::<[[f64; 7]; 2]>(text).ok().filter(|e| e.iter().flatten().all(|x| x.is_finite() && x.abs() <= 120.0))
}

/// A number to start the random pauses from. It only has to differ from one
/// test to the next.
fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
}

/// Whether the test has to stand still now, because its beeps don't reach
/// the headphones. Once they do again, it starts the same beep afresh.
fn hold(t: &mut EarTest, held: &mut bool, reaches: bool, at: u64) -> bool {
    if reaches && *held {
        t.resume(at);
    }
    *held = !reaches;
    *held
}

impl qobject::EarTest {
    fn rs(self: Pin<&mut Self>) -> &mut EarTestRust {
        // SAFETY: EarTestRust is Unpin; only the Qt side needs a stable address.
        unsafe { self.rust_mut().get_unchecked_mut() }
    }

    fn now(&self) -> u64 {
        self.rust().began.elapsed().as_millis() as u64
    }

    fn show(mut self: Pin<&mut Self>, state: &str) {
        let (l, r, stray) = self.rust().test.as_ref().map_or((0.0, 0.0, 0), |t| (t.progress().0, t.progress().1, t.stray));
        self.as_mut().set_left(l);
        self.as_mut().set_right(r);
        self.as_mut().set_stray(i32::try_from(stray).unwrap_or(i32::MAX));
        self.set_state(QString::from(state));
    }

    fn fail(mut self: Pin<&mut Self>, why: &str) {
        self.as_mut().stop();
        self.set_problem(QString::from(&crate::lang::t(why)));
    }

    /// Have a stream to this output, or say why not.
    fn open(mut self: Pin<&mut Self>, output: &QString, pretend: bool) -> bool {
        self.as_mut().set_problem(QString::default());
        self.as_mut().rs().pretend = pretend;
        if pretend {
            return true;
        }
        if self.rust().player.as_ref().is_none_or(|p| !p.alive()) {
            let player = Player::new(&output.to_string(), "Lantern Audio: tuning to your ears");
            self.as_mut().rs().player = player;
        }
        if self.rust().player.is_none() {
            self.fail(NO_OUTPUT);
            return false;
        }
        true
    }

    fn play(self: Pin<&mut Self>, b: Beep) {
        if let Some(p) = &mut self.rs().player {
            p.play(&beep(b.left, b.pitch, b.db), false);
        }
    }

    pub fn not_set_up(self: Pin<&mut Self>) {
        self.fail(NOT_SET_UP);
    }

    pub fn start(mut self: Pin<&mut Self>, output: &QString, eq: &QString, pretend: bool) -> bool {
        let Some(eq) = read_eq(&eq.to_string()) else {
            self.fail(ODD_EQ);
            return false;
        };
        if !self.as_mut().open(output, pretend) {
            return false;
        }
        let r = self.as_mut().rs();
        r.began = Instant::now();
        r.held = false;
        r.test = Some(EarTest::new(0, eq, seed()));
        self.show("running");
        true
    }

    pub fn example(mut self: Pin<&mut Self>, output: &QString, eq: &QString, pretend: bool) -> bool {
        let Some(eq) = read_eq(&eq.to_string()) else {
            self.fail(ODD_EQ);
            return false;
        };
        if !self.as_mut().open(output, pretend) {
            return false;
        }
        if let Some(p) = &mut self.as_mut().rs().player {
            p.play(&et::example(&eq), false);
        }
        true
    }

    pub fn tick(mut self: Pin<&mut Self>) {
        if self.rust().state.to_string() != "running" {
            // The example plays with no test running.
            if self.rust().player.as_ref().is_some_and(|p| !p.alive()) {
                self.fail(NO_OUTPUT);
            }
            return;
        }
        if !self.rust().pretend && self.rust().player.as_ref().is_none_or(|p| !p.alive()) {
            self.fail(GONE);
            return;
        }
        let at = self.now();
        let r = self.as_mut().rs();
        let reaches = r.pretend || r.player.as_ref().is_some_and(Player::ready);
        let Some(t) = r.test.as_mut() else { return };
        // A beep that didn't get to the headphones must never count as one
        // that wasn't heard: the test stands still, and asks again.
        if hold(t, &mut r.held, reaches, at) {
            // What's left of a beep mustn't come out later.
            if let Some(p) = &mut r.player {
                p.stop();
            }
            return;
        }
        let b = t.tick(at);
        let done = t.done();
        if let Some(b) = b {
            self.as_mut().play(b);
        }
        self.as_mut().show(if done { "done" } else { "running" });
        if done {
            self.rs().player = None;
        }
    }

    pub fn heard(mut self: Pin<&mut Self>) {
        if self.rust().state.to_string() == "running"
            && let Some(t) = self.as_mut().rs().test.as_mut()
        {
            t.heard();
        }
    }

    pub fn pause(mut self: Pin<&mut Self>) {
        if self.rust().state.to_string() == "running" {
            if let Some(p) = &mut self.as_mut().rs().player {
                p.stop();
            }
            self.show("paused");
        }
    }

    pub fn resume(mut self: Pin<&mut Self>) {
        if self.rust().state.to_string() == "paused" {
            let at = self.now();
            if let Some(t) = self.as_mut().rs().test.as_mut() {
                t.resume(at);
            }
            self.show("running");
        }
    }

    pub fn stop(mut self: Pin<&mut Self>) {
        let r = self.as_mut().rs();
        r.test = None;
        r.player = None;
        self.as_mut().set_problem(QString::default());
        self.show("idle");
    }

    pub fn results(&self) -> QString {
        match &self.rust().test {
            Some(t) if t.done() => QString::from(&serde_json::json!(t.results()).to_string()),
            _ => QString::default(),
        }
    }

    pub fn compare(&self, results: &QString) -> QString {
        match serde_json::from_str(&results.to_string()) {
            Ok(ears) => QString::from(&serde_json::json!(et::compared(&ears)).to_string()),
            Err(_) => QString::from("[[],[]]"),
        }
    }

    pub fn finish_for_test(mut self: Pin<&mut Self>) {
        if !std::env::var("LANTERN_SELFTEST").is_ok_and(|v| v == "1") {
            return;
        }
        let mut at = 0;
        if let Some(t) = self.as_mut().rs().test.as_mut() {
            while !t.done() && at < 3_600_000 {
                at += 50;
                if let Some(b) = t.tick(at)
                    && b.db >= if !b.left && b.pitch > 3000.0 { -45.0 } else { -70.0 }
                {
                    t.heard();
                }
            }
        }
        self.show("done");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beep_that_never_reached_the_headphones_isnt_an_answer() {
        let (mut t, mut held, mut at) = (EarTest::new(0, [[0.0; 7]; 2], 5), false, 0u64);
        let mut run = |t: &mut EarTest, reaches: bool, ms: u64| {
            let mut beeps = Vec::new();
            for _ in 0..ms / 50 {
                at += 50;
                if !hold(t, &mut held, reaches, at)
                    && let Some(b) = t.tick(at)
                {
                    beeps.push(b);
                }
            }
            beeps
        };
        let first = run(&mut t, true, 3000).pop().expect("a beep");
        // The headphones go right after it starts, for far longer than any
        // answer is waited for.
        assert!(run(&mut t, false, 600_000).is_empty());
        assert_eq!(t.progress(), (0.0, 0.0));
        let again = run(&mut t, true, 1600);
        assert_eq!(again.len(), 1);
        assert_eq!((again[0].left, again[0].pitch, again[0].db), (first.left, first.pitch, first.db), "the same beep, not a louder one");
    }

    #[test]
    fn an_odd_eq_is_refused() {
        assert_eq!(read_eq("[[1,2,3,4,5,6,7],[0,0,0,0,0,0,-1.5]]").unwrap()[0][6], 7.0);
        for odd in ["", "7", "[[1],[2]]", "[[1,2,3,4,5,6,700],[0,0,0,0,0,0,0]]", "[[null,2,3,4,5,6,7],[0,0,0,0,0,0,0]]"] {
            assert_eq!(read_eq(odd), None, "{odd}");
        }
    }
}

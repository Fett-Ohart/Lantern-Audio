// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! "Hear yourself": records a few seconds of the mic, before the mixer's own
//! level, and plays it back on this computer's sound or another output, as
//! loud as the mixer's Mic slider makes it.
//!
//! `MicTest` is one shared Qt object (a QML singleton). The window calls
//! `tick` on a short timer while it's busy. The sound is read from the Beacn
//! mic's own PipeWire node (src/link_audio.rs), so it has the EQ, noise gate
//! and the rest in it, and goes out through src/player.rs.
//!
//! A recording is someone's voice in their own room. It's only made while
//! the person asked for one, stays in memory, is never written to disk or
//! sent anywhere, and is wiped when the page closes.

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
        /// "idle", "recording" or "playing".
        #[qproperty(QString, state)]
        /// How much of the longest recording is filled, 0 to 1.
        #[qproperty(f64, filled)]
        /// Recordings kept now: none, the newest, or that and the one before.
        #[qproperty(i32, takes)]
        /// Which one plays: 0 the newest, 1 the one before.
        #[qproperty(i32, playing)]
        /// How the newest one came out: "", "silent", "quiet" or "loud".
        #[qproperty(QString, level)]
        /// How much more (or less) input gain would suit the newest one, in
        /// dB; 0 when it's fine or there's nothing to go by.
        #[qproperty(i32, suggest)]
        /// What went wrong, in plain words (empty if nothing).
        #[qproperty(QString, problem)]
        type MicTest = super::MicTestRust;

        /// Record this mic (a PipeWire node name). With `pretend`, nothing is
        /// listened to and nothing is played.
        #[qinvokable]
        fn record(self: Pin<&mut MicTest>, mic: &QString, output: &QString, pretend: bool) -> bool;

        /// The window calls this about 20 times a second while it's busy.
        #[qinvokable]
        fn tick(self: Pin<&mut MicTest>);

        /// Play a recording over and over: 0 the newest, 1 the one before.
        #[qinvokable]
        fn play(self: Pin<&mut MicTest>, which: i32) -> bool;

        /// Where to play from now on (a PipeWire node name). One that's
        /// playing moves there at once.
        #[qinvokable]
        fn play_on(self: Pin<&mut MicTest>, output: &QString);

        /// Stop: a recording that has begun is kept and played, playing ends.
        #[qinvokable]
        fn stop(self: Pin<&mut MicTest>);

        /// Stop everything and wipe the recordings.
        #[qinvokable]
        fn forget(self: Pin<&mut MicTest>);

        /// Main Out's listening volume now (0 to 1, as its fader): a
        /// recording is never played louder than the person's own mix
        /// would be at that volume.
        #[qinvokable]
        fn listening_level(self: Pin<&mut MicTest>, level: f64);

        /// The mixer's Mic slider now (0 to 1). A recording that's playing
        /// follows it at once.
        #[qinvokable]
        fn mixer_level(self: Pin<&mut MicTest>, level: f64);
    }
}

use crate::link_api::BLOCK_SAMPLES;
use crate::link_audio::{Capture, HEAR_YOURSELF};
use crate::player::{Player, RATE};
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use std::pin::Pin;
use std::time::{Duration, Instant};

/// The longest recording, in seconds.
const LONGEST: usize = 10;
const MOST: usize = LONGEST * RATE * 2;
/// Shorter than this (a third of a second) there's nothing to hear.
const LEAST: usize = RATE * 2 / 3;

const NO_MIC: &str = "Lantern Audio can't find your Beacn mic in this computer's sound. Check that the device is plugged in, then try again.";
const NO_OUTPUT: &str = "There's nothing to play your recording on. Pick another under \"Play it on\", then try again.";
const OUTPUT_GONE: &str = "What it was playing on went away. Pick another under \"Play it on\", then press Play.";
const LOST: &str = "Lantern Audio lost touch with your Beacn mic, so the recording stopped. Check that it's plugged in, then try again.";
const NOT_JOINED: &str = "This computer's sound wouldn't let Lantern Audio listen to your Beacn mic, so nothing was recorded. Unplug the mic, plug it back in, and try again.";
const NOTHING: &str = "No sound came from the mic. Try again, and if it stays like this, unplug the mic and plug it back in.";

/// How often the mic is asked for before saying it can't be reached. Each
/// time ends by itself after three seconds (cpp/pw_link_audio.cpp).
const TRIES: u32 = 3;

/// What a recording that's going does next.
#[derive(Debug, PartialEq)]
enum Next {
    Go,
    /// Ask for the mic again: the computer's sound joined the recording to
    /// something else, and nothing from there was kept.
    Again,
    Fail(&'static str),
}

/// `got` samples so far, on the `tries`th asking, `since` that asking.
fn next(got: usize, alive: bool, tries: u32, since: Duration) -> Next {
    match (alive, got) {
        (false, 0) if tries < TRIES => Next::Again,
        (false, 0) => Next::Fail(NOT_JOINED),
        // Never patched together from two goes.
        (false, _) => Next::Fail(LOST),
        (true, 0) if since > Duration::from_secs(5) => Next::Fail(NOTHING),
        _ => Next::Go,
    }
}

fn listen(mic: &str) -> Option<Capture> {
    if mic.is_empty() { None } else { Capture::named(mic, crate::fx::is_sink(mic), HEAR_YOURSELF) }
}

/// The recordings, newest first: two at most, so a change can be compared
/// with how it was.
#[derive(Default)]
struct Takes(Vec<Vec<i16>>);

impl Takes {
    fn keep(&mut self, take: Vec<i16>) {
        self.0.insert(0, take);
        if self.0.len() > 2 {
            wipe(&mut self.0[2]);
            self.0.truncate(2);
        }
    }
    fn wipe(&mut self) {
        self.0.iter_mut().for_each(wipe);
        self.0.clear();
    }
}

/// Overwrite a recording before its memory is given back.
fn wipe(take: &mut Vec<i16>) {
    take.fill(0);
    std::hint::black_box(&take);
    take.clear();
}

/// The loudest part of a recording, 0 to 1. The loudest few samples in a
/// thousand count, not one stray click.
fn peak(take: &[i16]) -> f64 {
    let mut loud: Vec<u16> = take.iter().map(|s| s.unsigned_abs()).collect();
    if loud.is_empty() {
        return 0.0;
    }
    let at = loud.len() - 1 - loud.len() / 1000;
    let p = f64::from(*loud.select_nth_unstable(at).1) / 32768.0;
    // (It's the voice too, as numbers: wiped like the recording.)
    loud.fill(0);
    std::hint::black_box(&loud);
    p
}

/// How a recording came out.
fn judge(take: &[i16]) -> &'static str {
    match peak(take) {
        p if p < 0.0005 => "silent",
        p if p < 0.03 => "quiet",
        p if p > 0.97 => "loud",
        _ => "",
    }
}

/// Where a voice's loudest moments should be (dB), and how far off is fine:
/// the marked part of the guide on the Mic page.
const AIM: f64 = -12.0;
const NEAR_ENOUGH: f64 = 5.0;

/// The change in input gain that would put a voice there. At most 12 dB at
/// a time: the mic's own compressor and gate bend the sums, so it's better
/// done in two goes. Nothing for a recording with no voice in it.
fn suggest(take: &[i16]) -> i32 {
    let db = 20.0 * peak(take).max(1e-9).log10();
    let off = AIM - db;
    if db < -55.0 || off.abs() <= NEAR_ENOUGH {
        return 0;
    }
    // Cut off at the top, how far over it went can't be told.
    if db > -0.3 { -12 } else { off.round().clamp(-12.0, 12.0) as i32 }
}

/// Whether a take is played as soon as it's recorded: not a silent one, and
/// not one that's too loud.
fn plays_by_itself(level: &str) -> bool {
    level != "silent" && level != "loud"
}

/// How loud a sound at full scale is heard through Main Out at this fader
/// level: the sound system's volumes go by the cube of the fader.
fn ceiling_for(level: f64) -> f32 {
    (level.clamp(0.0, 1.0) as f32).powi(3)
}

/// Before Main Out's level is known: as if its fader were at half.
const FIRST_CEILING: f32 = 0.125;

/// The sound to play: as recorded, with soft edges so it comes in gently
/// and the loop has no click, and a short silence at the end, so it's clear where it starts again.
/// Its loudest moment is never above `ceiling` (as loud as the person's
/// own mix can be at their listening volume): a take that clipped is
/// turned down, a quiet one is never turned up.
fn for_playing(take: &[i16], ceiling: f32) -> Vec<f32> {
    const RISE: usize = RATE * 3 / 10; // 300 ms
    const FALL: usize = RATE / 20; // 50 ms
    let frames = take.len() / 2;
    let peak = take.iter().map(|s| f32::from(s.unsigned_abs()) / 32768.0).fold(0.0f32, f32::max);
    let gain = if peak > ceiling { ceiling / peak } else { 1.0 };
    let mut out: Vec<f32> = Vec::with_capacity(take.len() + RATE);
    for (i, f) in take.chunks_exact(2).enumerate() {
        let near = (i as f32 / RISE as f32).min((frames - 1 - i) as f32 / FALL as f32).min(1.0);
        out.extend(f.iter().map(|s| f32::from(*s) / 32768.0 * near * gain));
    }
    out.resize(out.len() + RATE, 0.0); // half a second
    out
}

pub struct MicTestRust {
    state: QString,
    filled: f64,
    takes: i32,
    playing: i32,
    level: QString,
    suggest: i32,
    problem: QString,
    kept: Takes,
    taking: Vec<i16>,
    capture: Option<Capture>,
    player: Option<Player>,
    mic: String,
    tries: u32,
    output: String,
    pretend: bool,
    began: Instant,
    ceiling: f32,
    /// The limit the take playing now was made with.
    played_with: f32,
    /// How much of the voice the mixer lets through, 1 for all of it.
    through: f32,
}

impl Default for MicTestRust {
    fn default() -> Self {
        Self {
            state: QString::from("idle"),
            filled: 0.0,
            takes: 0,
            playing: 0,
            level: QString::default(),
            suggest: 0,
            problem: QString::default(),
            kept: Takes::default(),
            taking: Vec::new(),
            capture: None,
            player: None,
            mic: String::new(),
            tries: 0,
            output: String::new(),
            pretend: false,
            began: Instant::now(),
            ceiling: FIRST_CEILING,
            played_with: FIRST_CEILING,
            through: 1.0,
        }
    }
}

impl qobject::MicTest {
    fn rs(self: Pin<&mut Self>) -> &mut MicTestRust {
        // SAFETY: MicTestRust is Unpin; only the Qt side needs a stable address.
        unsafe { self.rust_mut().get_unchecked_mut() }
    }

    fn is(&self, state: &str) -> bool {
        self.rust().state.to_string() == state
    }

    fn fail(mut self: Pin<&mut Self>, why: &str) {
        self.as_mut().quiet();
        self.set_problem(QString::from(&crate::lang::t(why)));
    }

    /// Let go of the mic and the headphones; kept recordings stay.
    fn quiet(mut self: Pin<&mut Self>) {
        let playing = self.is("playing");
        let r = self.as_mut().rs();
        r.capture = None;
        if let Some(mut p) = r.player.take()
            && playing
            && p.alive()
        {
            // Time for it to fade out, so stopping never clicks.
            p.stop();
            std::thread::sleep(Duration::from_millis(40));
        }
        wipe(&mut r.taking);
        self.as_mut().set_filled(0.0);
        self.set_state(QString::from("idle"));
    }

    pub fn record(mut self: Pin<&mut Self>, mic: &QString, output: &QString, pretend: bool) -> bool {
        self.as_mut().quiet();
        self.as_mut().set_problem(QString::default());
        let (mic, output) = (mic.to_string(), output.to_string());
        if !pretend {
            if output.is_empty() {
                self.fail(NO_OUTPUT);
                return false;
            }
            let Some(c) = listen(&mic) else {
                self.fail(NO_MIC);
                return false;
            };
            self.as_mut().rs().capture = Some(c);
        }
        let r = self.as_mut().rs();
        // Room for all of it now, so growing never leaves a copy behind.
        r.taking = Vec::with_capacity(MOST + BLOCK_SAMPLES);
        r.mic = mic;
        r.tries = 1;
        r.output = output;
        r.pretend = pretend;
        r.began = Instant::now();
        self.set_state(QString::from("recording"));
        true
    }

    pub fn tick(mut self: Pin<&mut Self>) {
        if self.is("playing") {
            if !self.rust().pretend && self.rust().player.as_ref().is_none_or(|p| !p.alive()) {
                self.fail(OUTPUT_GONE);
            }
            return;
        }
        if !self.is("recording") {
            return;
        }
        let r = self.as_mut().rs();
        let since = r.began.elapsed();
        if let Some(c) = r.capture.as_mut() {
            while r.taking.len() < MOST
                && let Some(mut b) = c.take_block()
            {
                r.taking.extend_from_slice(&b);
                b.fill(0);
                std::hint::black_box(&b);
            }
            match next(r.taking.len(), c.alive(), r.tries, since) {
                Next::Go => {}
                Next::Again => {
                    // The old one first, so there's only ever one listening.
                    r.capture = None;
                    r.capture = listen(&r.mic);
                    r.tries += 1;
                    r.began = Instant::now();
                    if r.capture.is_none() {
                        self.fail(NO_MIC);
                    }
                    return;
                }
                Next::Fail(why) => {
                    self.fail(why);
                    return;
                }
            }
        } else {
            // A pretend recording fills up as time goes by.
            let n = (since.as_millis() as usize * RATE / 1000 * 2).min(MOST);
            r.taking.resize(n.max(r.taking.len()), 3000);
        }
        let n = r.taking.len();
        self.as_mut().set_filled(n as f64 / MOST as f64);
        if n >= MOST {
            self.stop();
        }
    }

    pub fn stop(mut self: Pin<&mut Self>) {
        if !self.is("recording") {
            self.quiet();
            return;
        }
        let waited = self.rust().tries > 1 || self.rust().began.elapsed() > Duration::from_secs(1);
        let mut take = std::mem::take(&mut self.as_mut().rs().taking);
        self.as_mut().quiet();
        if take.len() < LEAST {
            let nothing = take.is_empty();
            wipe(&mut take);
            if nothing && waited {
                // Stopped by hand while it still waited for the mic.
                self.set_problem(QString::from(NOTHING));
            }
            return;
        }
        let level = judge(&take);
        self.as_mut().set_suggest(suggest(&take));
        let r = self.as_mut().rs();
        r.kept.keep(take);
        let n = r.kept.0.len() as i32;
        self.as_mut().set_takes(n);
        self.as_mut().set_level(QString::from(level));
        // A take that's too loud isn't played by itself: the panel says
        // so, and Play is there.
        if plays_by_itself(level) {
            self.play(0);
        }
    }

    pub fn listening_level(mut self: Pin<&mut Self>, level: f64) {
        if !level.is_finite() {
            return;
        }
        let now = ceiling_for(level);
        self.as_mut().rs().ceiling = now;
        // Turned down while it plays, slowly or at once: it's played again
        // at the new limit once that's about a decibel or more below the
        // one it was made with, so it's never left louder.
        if now < self.rust().played_with * 0.9 && self.is("playing") {
            let which = *self.playing();
            self.play(which);
        }
    }

    pub fn mixer_level(mut self: Pin<&mut Self>, level: f64) {
        if !level.is_finite() {
            return;
        }
        let r = self.as_mut().rs();
        // The same curve as the slider itself has.
        r.through = ceiling_for(level);
        let through = r.through;
        if let Some(p) = r.player.as_mut() {
            p.volume(through);
        }
    }

    pub fn play(mut self: Pin<&mut Self>, which: i32) -> bool {
        if self.is("recording") {
            return false;
        }
        let Some(sound) = usize::try_from(which).ok().and_then(|i| self.rust().kept.0.get(i)).map(|t| for_playing(t, self.rust().ceiling)) else { return false };
        let with = self.rust().ceiling;
        self.as_mut().rs().played_with = with;
        self.as_mut().set_problem(QString::default());
        if !self.rust().pretend {
            // From one recording to the other, the stream is kept.
            if self.rust().player.as_ref().is_none_or(|p| !p.alive()) {
                let p = Player::new(&self.rust().output, "Lantern Audio mic test");
                self.as_mut().rs().player = p;
            }
            let through = self.rust().through;
            let Some(p) = self.as_mut().rs().player.as_mut() else {
                self.fail(NO_OUTPUT);
                return false;
            };
            p.volume(through);
            p.play(&sound, true);
        }
        // The player keeps its own copy: this one is wiped before it goes.
        let mut sound = sound;
        sound.fill(0.0);
        std::hint::black_box(&sound);
        self.as_mut().set_playing(which);
        self.set_state(QString::from("playing"));
        true
    }

    pub fn play_on(mut self: Pin<&mut Self>, output: &QString) {
        let output = output.to_string();
        if output == self.rust().output {
            return;
        }
        let which = self.is("playing").then(|| *self.playing());
        if which.is_some() {
            self.as_mut().quiet();
        }
        let r = self.as_mut().rs();
        r.output = output;
        r.player = None;
        if let Some(w) = which {
            self.play(w);
        }
    }

    pub fn forget(mut self: Pin<&mut Self>) {
        self.as_mut().quiet();
        self.as_mut().rs().kept.wipe();
        self.as_mut().set_takes(0);
        self.as_mut().set_level(QString::default());
        self.as_mut().set_suggest(0);
        self.set_problem(QString::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gain_suggestion_aims_for_the_marked_part_in_small_goes() {
        let talk = |peak: f64| -> Vec<i16> { (0..96000).map(|i| (peak * 32767.0 * (f64::from(i) * 0.03).sin()) as i16).collect() };
        assert_eq!(suggest(&talk(0.25)), 0, "-12 dB is just right");
        assert_eq!((suggest(&talk(0.15)), suggest(&talk(0.42))), (0, 0), "near enough");
        assert_eq!(suggest(&talk(0.1)), 8);
        assert_eq!(suggest(&talk(0.01)), 12, "no more than 12 dB at a time");
        assert_eq!((suggest(&talk(0.6)), suggest(&talk(1.0))), (-8, -12));
        assert_eq!((suggest(&talk(0.001)), suggest(&[])), (0, 0), "only the room, or nothing");
        let mut click = talk(0.25);
        click[5] = i16::MAX;
        assert_eq!(suggest(&click), 0);
    }

    #[test]
    fn two_recordings_are_kept_newest_first_and_wiped() {
        let mut t = Takes::default();
        for n in 1..=3 {
            t.keep(vec![n; 4]);
        }
        assert_eq!(t.0, vec![vec![3; 4], vec![2; 4]]);
        t.wipe();
        assert!(t.0.is_empty());
        let mut one = vec![7i16; 64];
        wipe(&mut one);
        one.resize(1, 9);
        // SAFETY: the memory is still ours (capacity 64) and was written.
        assert!(unsafe { std::slice::from_raw_parts(one.as_ptr().add(1), 63) }.iter().all(|x| *x == 0), "overwritten, not only let go of");
    }

    #[test]
    fn a_recording_joined_elsewhere_asks_again_and_then_says_so() {
        let s = Duration::from_secs;
        assert_eq!(next(0, true, 1, s(1)), Next::Go, "still being joined to the mic");
        assert_eq!((next(0, false, 1, s(3)), next(0, false, 2, s(3))), (Next::Again, Next::Again));
        assert_eq!(next(0, false, TRIES, s(3)), Next::Fail(NOT_JOINED));
        assert_eq!(next(0, true, 1, s(6)), Next::Fail(NOTHING), "on the mic, but it gives nothing");
        assert_eq!(next(480, true, 2, s(6)), Next::Go);
        assert_eq!(next(480, false, 1, s(6)), Next::Fail(LOST), "what's left is never joined to another go");
        // A recording left at the first problem is wiped, not kept: `fail`
        // goes through `quiet`.
    }

    #[test]
    fn a_recording_is_judged_by_its_level_not_by_one_click() {
        assert_eq!(judge(&[]), "silent");
        assert_eq!(judge(&[3; 5000]), "silent");
        assert_eq!(judge(&[300; 5000]), "quiet");
        assert_eq!(judge(&[9000; 5000]), "");
        assert_eq!(judge(&[i16::MIN; 5000]), "loud");
        let mut click = vec![300i16; 5000];
        click[70] = i16::MAX;
        assert_eq!(judge(&click), "quiet");
    }

    #[test]
    fn playing_has_soft_edges_and_never_gets_louder() {
        let s = for_playing(&vec![16384i16; RATE * 2], 1.0);
        assert_eq!(s.len(), RATE * 3);
        assert_eq!((s[0], s[RATE], s[RATE * 2 - 1]), (0.0, 0.5, 0.0));
        assert!(s[RATE / 10] < 0.1, "it comes in gently");
        assert!(s.windows(2).all(|w| (w[0] - w[1]).abs() < 0.001), "no jump anywhere");
        assert!(s[RATE * 2..].iter().all(|x| *x == 0.0));
        assert_eq!(for_playing(&[5, 5], 1.0).len(), RATE + 2, "even one sample is fine");
    }

    /// Run by tests/pipewire_check.sh inside a private PipeWire: record the
    /// pretend mic and hear that recording in the pretend headphones.
    #[test]
    #[ignore]
    fn live_recording_on_a_real_pipewire() {
        let sleep = |ms| std::thread::sleep(Duration::from_millis(ms));
        let mut mic = Capture::opened("pretend_mic", false);
        sleep(300);
        while mic.take_block().is_some() {}
        let mut take = Vec::new();
        for _ in 0..200 {
            while let Some(b) = mic.take_block() {
                take.extend_from_slice(&b);
            }
            sleep(5);
        }
        println!("MICTEST recorded {} samples, {:?}", take.len(), judge(&take));
        assert!((RATE..RATE * 5 / 2).contains(&take.len()), "about a second of stereo");
        assert!(mic.alive());
        println!("MICTEST PASSED");
    }

    #[test]
    fn a_take_never_plays_louder_than_the_listening_volume() {
        // A voice that clipped: every sample at the top.
        let clipped: Vec<i16> = (0..RATE * 2 * 2).map(|i| if (i / 2) % 40 < 20 { 32767 } else { -32768 }).collect();
        assert_eq!(judge(&clipped), "loud");
        let peak = |s: &[f32]| s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        for level in [1.0, 0.8, 0.5, 0.2] {
            let c = ceiling_for(level);
            assert!(peak(&for_playing(&clipped, c)) <= c + 1e-6, "at {level}");
        }
        // A good take at a normal listening volume plays as recorded.
        let good = vec![8192i16; RATE * 2];
        assert!((peak(&for_playing(&good, ceiling_for(0.8))) - 0.25).abs() < 1e-3);
        // A quiet one is never turned up, even with Main Out at the top.
        let quiet = vec![300i16; RATE * 2];
        assert!(peak(&for_playing(&quiet, ceiling_for(1.0))) <= 300.0 / 32768.0 + 1e-6);
        // Before the window has said, it's as if Main Out were at half.
        assert!(peak(&for_playing(&clipped, FIRST_CEILING)) <= ceiling_for(0.5) + 1e-6);
        assert_eq!(ceiling_for(2.0), 1.0);
        assert_eq!(ceiling_for(-1.0), 0.0);
    }

    #[test]
    fn a_take_thats_too_loud_isnt_played_by_itself() {
        assert!(!plays_by_itself("loud"));
        assert!(!plays_by_itself("silent"));
        assert!(plays_by_itself("") && plays_by_itself("quiet"));
    }
}

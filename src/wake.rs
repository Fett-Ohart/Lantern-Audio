// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Noticing that the computer slept and woke up.
//!
//! While a computer sleeps, its USB gear may lose power or forget what it
//! was set to, and the sound system may come back changed. Nothing tells an
//! app that directly, so this watches two things:
//!
//! - the clocks: the kernel's "boot time" clock keeps counting while the
//!   computer sleeps, its "monotonic" clock doesn't, so the gap between them
//!   grows only across a sleep. Looked at every [`LOOK_EVERY`]. This needs
//!   nothing but the C library, so it always works.
//! - logind's `PrepareForSleep` signal on the system bus, where there is
//!   one (see cpp/sleep_watch.cpp): it says so the moment the computer
//!   wakes, so nothing waits for the next look at the clocks.
//!
//! Either way, once things have had [`SETTLE`] to come back, everyone who
//! asked ([`on_wake`]) is told once. Before then, [`latest_sleep`] already
//! says roughly when the latest sleep began and when it ended, for USB
//! gear that goes and comes back in the first moments after waking. Someone who can't act just then (a
//! firmware job has the devices) says [`Heard::NotNow`] and is asked again
//! at the next look, for up to [`KEEP_ASKING`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// How often the clocks are looked at.
pub const LOOK_EVERY: Duration = Duration::from_secs(2);
/// The gap between the clocks has to grow at least this much to count as a
/// sleep. A busy computer slows both clocks' readers alike, so even a small
/// growth means the computer was asleep; this only leaves room for rounding.
pub const SLEPT_AT_LEAST: Duration = Duration::from_secs(2);
/// How long after waking before anything is looked at again: USB gear is
/// found again and the sound system picks its devices up in this time.
pub const SETTLE: Duration = Duration::from_secs(4);
/// How long someone who said "not now" keeps being asked.
pub const KEEP_ASKING: Duration = Duration::from_secs(10 * 60);
/// Notices this close together (on the app's own clock, which stops while
/// the computer sleeps) are about the same sleep: logind saying it's going
/// to sleep, then that it woke, then the clocks.
const SAME_SLEEP: Duration = Duration::from_secs(30);
/// logind said the computer was going to sleep and then that it woke, but
/// the gap between the clocks grew no more than this: it never slept (the
/// sleep was cancelled or failed). The gap grows only while asleep, so this
/// only leaves room for reading the two clocks one after the other.
const NO_SLEEP: Duration = Duration::from_millis(100);

/// The latest sleep, on the app's own clock (which stops while the computer
/// sleeps).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sleep {
    /// The sleep began after this.
    pub began: Option<Instant>,
    /// The computer woke from it about now (None: not woken yet, or it
    /// hasn't slept since the watch started).
    pub woke: Option<Instant>,
}

/// Reads the two clocks: (boot time, monotonic), both since boot.
pub trait Clocks {
    fn read(&self) -> Option<(Duration, Duration)>;
}

/// The computer's own clocks.
pub struct SystemClocks;

#[cfg(not(windows))]
#[repr(C)]
struct Timespec {
    tv_sec: std::ffi::c_long,
    tv_nsec: std::ffi::c_long,
}

#[cfg(not(windows))]
unsafe extern "C" {
    // From the C library every Linux program is linked with.
    fn clock_gettime(clock: std::ffi::c_int, now: *mut Timespec) -> std::ffi::c_int;
}

/// Linux's clock numbers (linux/time.h).
const CLOCK_MONOTONIC: std::ffi::c_int = 1;
const CLOCK_BOOTTIME: std::ffi::c_int = 7;

#[cfg(not(windows))]
fn read_clock(clock: std::ffi::c_int) -> Option<Duration> {
    let mut t = Timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `t` is a valid, writable timespec for the call.
    if unsafe { clock_gettime(clock, &mut t) } != 0 {
        return None;
    }
    Some(Duration::new(u64::try_from(t.tv_sec).ok()?, u32::try_from(t.tv_nsec).ok()?))
}

/// PawOS has both clocks too: one that counts sleep, one that doesn't.
#[cfg(windows)]
fn read_clock(clock: std::ffi::c_int) -> Option<Duration> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount64() -> u64;
        fn QueryUnbiasedInterruptTime(time: *mut u64) -> i32;
    }
    if clock == CLOCK_BOOTTIME {
        // SAFETY: takes nothing.
        return Some(Duration::from_millis(unsafe { GetTickCount64() }));
    }
    let mut t = 0;
    // SAFETY: room for one number, in steps of 100 ns.
    (unsafe { QueryUnbiasedInterruptTime(&mut t) } != 0).then(|| Duration::from_micros(t / 10))
}

impl Clocks for SystemClocks {
    fn read(&self) -> Option<(Duration, Duration)> {
        Some((read_clock(CLOCK_BOOTTIME)?, read_clock(CLOCK_MONOTONIC)?))
    }
}

/// Works out from what it's shown when a wake has settled. Plain logic with
/// no clock of its own, so tests can give it any time.
#[derive(Debug, Default)]
pub struct Watch {
    /// Boot time minus monotonic time at the last look.
    gap: Option<Duration>,
    /// When to tell everyone, after a wake.
    due: Option<Instant>,
    /// Wakes noticed, for the log and the tests.
    pub wakes: u32,
    /// When the clocks were last looked at.
    last_look: Option<Instant>,
    /// The latest sleep began after this (on the app's own clock).
    pub slept_after: Option<Instant>,
    /// The computer last woke about now (the clocks or logind said so).
    pub woke_at: Option<Instant>,
    /// logind said the computer is going to sleep: the gap between the
    /// clocks then (if they could be read), and the latest sleep as it was
    /// before, to go back to if it never slept after all.
    going: Option<(Option<Duration>, Sleep)>,
    /// The clocks have shown a sleep since the watch started, so this
    /// computer's boot clock counts the time asleep (some unusual ones'
    /// don't). Until then, clocks that show no sleep don't prove that
    /// there wasn't one.
    clocks_count_sleep: bool,
}

impl Watch {
    /// Look at the clocks (None when they can't be read). True when
    /// everyone should be told now.
    pub fn look(&mut self, now: Instant, clocks: Option<(Duration, Duration)>) -> bool {
        self.notice(now, clocks);
        if self.due.is_some_and(|d| now >= d) {
            self.due = None;
            return true;
        }
        false
    }

    /// Look at the clocks for a sleep, without telling anyone: a sleep
    /// noticed here is told once settled, at a later [`Self::look`].
    pub fn notice(&mut self, now: Instant, clocks: Option<(Duration, Duration)>) {
        if let Some((boot, mono)) = clocks {
            let gap = boot.saturating_sub(mono);
            if let Some(old) = self.gap
                && gap > old + SLEPT_AT_LEAST
            {
                log::info!("the computer slept for about {} s", (gap - old).as_secs());
                self.clocks_count_sleep = true;
                // It went to sleep some time after the look before.
                self.slept(self.last_look.unwrap_or(now));
                self.woke(now);
            }
            self.gap = Some(gap);
        }
        self.last_look = Some(now.max(self.last_look.unwrap_or(now)));
    }

    /// The computer woke up just now (logind said so, or the clocks did).
    /// A second notice of the same wake only gives things a little longer.
    pub fn woke(&mut self, now: Instant) {
        if self.due.is_none() {
            self.wakes += 1;
        }
        self.slept(now);
        self.woke_at = Some(now);
        // It really slept: nothing to go back to.
        self.going = None;
        self.due = Some(now + SETTLE);
    }

    /// logind says the computer is going to sleep now.
    pub fn going(&mut self, now: Instant, clocks: Option<(Duration, Duration)>) {
        self.notice(now, clocks);
        let before = Sleep { began: self.slept_after, woke: self.woke_at };
        let before = self.going.map_or(before, |(_, b)| b);
        self.going = Some((clocks.map(|(boot, mono)| boot.saturating_sub(mono)), before));
        self.slept(now);
    }

    /// logind says the computer woke up just now. If the clocks show it
    /// never slept (the sleep was cancelled or failed), the sleep logind
    /// spoke of is forgotten: nothing went or forgot anything across it.
    /// That's only trusted once the clocks have shown a sleep since the
    /// watch started; until then logind's word is taken.
    pub fn logind_woke(&mut self, now: Instant, clocks: Option<(Duration, Duration)>) {
        // A sleep the clocks show is noticed here (and is a real one).
        self.notice(now, clocks);
        if let Some((Some(then), before)) = self.going.take()
            && let Some((boot, mono)) = clocks
            && boot.saturating_sub(mono) <= then + NO_SLEEP
        {
            if !self.clocks_count_sleep {
                log::debug!("the clocks show no sleep, but they haven't shown one yet; taking logind's word");
                self.woke(now);
                return;
            }
            log::info!("the computer didn't sleep after all");
            self.slept_after = before.began;
            self.woke_at = before.woke;
            return;
        }
        self.woke(now);
    }

    /// The latest sleep, as far as it's known.
    pub fn latest(&self) -> Sleep {
        Sleep { began: self.slept_after, woke: self.woke_at }
    }

    /// The computer is going to sleep, or slept, at about `at`. Notices of
    /// the same sleep keep the earliest.
    pub fn slept(&mut self, at: Instant) {
        if self.slept_after.is_some_and(|s| s <= at && at - s < SAME_SLEEP) {
            return;
        }
        self.slept_after = Some(at);
    }

    /// True while a wake is waiting to settle.
    #[cfg(test)]
    pub fn settling(&self) -> bool {
        self.due.is_some()
    }
}

/// What someone told of a wake says back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// Done (or at least started).
    Done,
    /// Can't act just now: ask again at the next look.
    NotNow,
    /// Gone for good (its window closed): never ask again.
    Gone,
}

type Listener = Box<dyn FnMut() -> Heard + Send>;

struct Listeners {
    all: Vec<(u64, Listener)>,
    next: u64,
    /// Those who said "not now", and until when to keep asking them.
    later: Vec<(u64, Instant)>,
}

static LISTENERS: Mutex<Listeners> = Mutex::new(Listeners { all: Vec::new(), next: 1, later: Vec::new() });
/// The one watch, shared by the watcher's thread and [`latest_sleep`].
static WATCH: Mutex<Watch> = Mutex::new(Watch { gap: None, due: None, wakes: 0, last_look: None, slept_after: None, woke_at: None, going: None, clocks_count_sleep: false });
/// logind said the computer woke up; the watcher takes it at its next look.
static LOGIND_WOKE: AtomicBool = AtomicBool::new(false);
/// Pokes the watcher so a logind notice isn't kept waiting for a look.
static POKE: OnceLock<std::sync::mpsc::Sender<()>> = OnceLock::new();

fn listeners() -> MutexGuard<'static, Listeners> {
    LISTENERS.lock().unwrap_or_else(|p| p.into_inner())
}

fn watch() -> MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(|p| p.into_inner())
}

/// Roughly when the latest sleep began and ended (on the app's own clock,
/// which stops while the computer sleeps); both None if it hasn't slept
/// since the watch started. The clocks are looked at now, so a sleep shows
/// here at once, before things have settled and anyone is told: a device
/// that went and came back in the first moments after waking can then be
/// seen as one that went across the sleep.
pub fn latest_sleep() -> Sleep {
    let mut w = watch();
    if POKE.get().is_some() {
        w.notice(Instant::now(), SystemClocks.read());
    }
    w.latest()
}

/// Ask to be told when the computer has woken up and things have settled.
/// `f` is called on the watcher's own thread, so it should only pass the
/// news on (to a window's thread, say).
pub fn on_wake(f: impl FnMut() -> Heard + Send + 'static) {
    let mut l = listeners();
    let id = l.next;
    l.next += 1;
    l.all.push((id, Box::new(f)));
}

/// Tell everyone (`which` None) or only those listed; gives back who said
/// "not now".
fn tell(l: &mut Listeners, which: Option<&[u64]>) -> Vec<u64> {
    let mut not_now = Vec::new();
    let mut gone = Vec::new();
    for (id, f) in l.all.iter_mut() {
        if which.is_some_and(|w| !w.contains(id)) {
            continue;
        }
        match f() {
            Heard::Done => {}
            Heard::NotNow => not_now.push(*id),
            Heard::Gone => gone.push(*id),
        }
    }
    l.all.retain(|(id, _)| !gone.contains(id));
    not_now
}

/// Tell everyone now, as if the computer had just woken and settled. For
/// the self-test, which can't put the computer to sleep.
pub fn tell_now() {
    let mut l = listeners();
    let later = tell(&mut l, None);
    let until = Instant::now() + KEEP_ASKING;
    l.later = later.into_iter().map(|id| (id, until)).collect();
}

/// Ask again those who said "not now", while there's time.
fn ask_again(now: Instant) {
    let mut l = listeners();
    l.later.retain(|(_, until)| now < *until);
    if l.later.is_empty() {
        return;
    }
    let ids: Vec<u64> = l.later.iter().map(|(id, _)| *id).collect();
    let still = tell(&mut l, Some(&ids));
    l.later.retain(|(id, _)| still.contains(id));
}

/// logind's word: the computer is going to sleep (true) or just woke (false).
pub fn logind_said(going: bool) {
    if going {
        log::debug!("the computer is going to sleep");
        watch().going(Instant::now(), SystemClocks.read());
        return;
    }
    LOGIND_WOKE.store(true, Ordering::SeqCst);
    if let Some(p) = POKE.get() {
        let _ = p.send(());
    }
}

unsafe extern "C" {
    fn lantern_sleep_watch_start(said: extern "C" fn(std::ffi::c_int)) -> bool;
}

extern "C" fn on_logind(going: std::ffi::c_int) {
    logind_said(going != 0);
}

/// Start watching, once. Call from the window's thread once the app object
/// exists (logind's signal comes through Qt's D-Bus there).
pub fn start() {
    if POKE.get().is_some() {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    if POKE.set(tx).is_err() {
        return;
    }
    // The self-test runs where there may be no system bus to listen to.
    let selftest = std::env::var("LANTERN_SELFTEST").is_ok_and(|v| v == "1");
    // SAFETY: called on the window's thread after the app object is made;
    // `on_logind` lives for the whole program.
    if !selftest && !unsafe { lantern_sleep_watch_start(on_logind) } {
        log::debug!("no logind to tell of sleep; watching the clocks only");
    }
    let spawned = std::thread::Builder::new().name("lantern-wake".into()).spawn(move || {
        let clocks = SystemClocks;
        loop {
            match rx.recv_timeout(LOOK_EVERY) {
                Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
            let now = Instant::now();
            let settled = {
                let mut w = watch();
                let read = clocks.read();
                if LOGIND_WOKE.swap(false, Ordering::SeqCst) {
                    log::info!("the computer woke up");
                    w.logind_woke(now, read);
                }
                w.look(now, read)
            };
            if settled {
                log::info!("looking at everything again after the computer woke up");
                tell_now();
            } else {
                ask_again(now);
            }
        }
    });
    if let Err(e) = spawned {
        log::warn!("couldn't watch for the computer waking up: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pretend pair of clocks: monotonic time stops while "asleep".
    struct Pretend {
        boot: Duration,
        mono: Duration,
    }
    impl Pretend {
        fn awake(&mut self, d: Duration) {
            self.boot += d;
            self.mono += d;
        }
        fn asleep(&mut self, d: Duration) {
            self.boot += d;
        }
        fn now(&self) -> Option<(Duration, Duration)> {
            Some((self.boot, self.mono))
        }
    }

    #[test]
    fn the_real_clocks_read_and_boot_time_is_never_behind() {
        let (boot, mono) = SystemClocks.read().expect("both clocks");
        assert!(boot + Duration::from_millis(50) >= mono, "{boot:?} {mono:?}");
    }

    #[test]
    fn a_sleep_is_noticed_from_the_clocks_and_told_once_settled() {
        let mut c = Pretend { boot: Duration::from_secs(100), mono: Duration::from_secs(100) };
        let mut w = Watch::default();
        let t0 = Instant::now();
        let mut t = t0;
        // Awake for a while: nothing.
        for _ in 0..30 {
            assert!(!w.look(t, c.now()));
            c.awake(LOOK_EVERY);
            t += LOOK_EVERY;
        }
        // An hour asleep. (The app's own clock doesn't count it either.)
        c.asleep(Duration::from_secs(3600));
        assert!(!w.look(t, c.now()), "not told until things have settled");
        assert!(w.settling() && w.wakes == 1);
        c.awake(Duration::from_secs(2));
        assert!(!w.look(t + Duration::from_secs(2), c.now()));
        c.awake(Duration::from_secs(2));
        assert!(w.look(t + SETTLE, c.now()), "told once settled");
        assert!(!w.look(t + SETTLE + LOOK_EVERY, c.now()), "and only once");
        assert_eq!(w.wakes, 1);
    }

    #[test]
    fn a_slow_look_is_not_a_sleep() {
        let mut c = Pretend { boot: Duration::ZERO, mono: Duration::ZERO };
        let mut w = Watch::default();
        let t = Instant::now();
        w.look(t, c.now());
        // A very busy computer: a minute between looks, but awake.
        c.awake(Duration::from_secs(60));
        assert!(!w.look(t + Duration::from_secs(60), c.now()));
        // A short sleep, below the line, also isn't.
        c.asleep(Duration::from_millis(1500));
        assert!(!w.look(t + Duration::from_secs(62), c.now()));
        assert_eq!(w.wakes, 0);
        // Clocks that can't be read change nothing.
        assert!(!w.look(t + Duration::from_secs(64), None));
        assert_eq!(w.wakes, 0);
    }

    #[test]
    fn logind_and_the_clocks_together_count_as_one_wake() {
        let mut c = Pretend { boot: Duration::from_secs(5), mono: Duration::from_secs(5) };
        let mut w = Watch::default();
        let t = Instant::now();
        w.look(t, c.now());
        c.asleep(Duration::from_secs(600));
        // logind says so first...
        w.woke(t);
        // ...then the clocks a moment later.
        assert!(!w.look(t + Duration::from_secs(1), c.now()));
        assert_eq!(w.wakes, 1, "one wake, not two");
        assert!(!w.look(t + SETTLE, c.now()), "the later notice gives things a little longer");
        assert!(w.look(t + Duration::from_secs(1) + SETTLE, c.now()));
        assert!(!w.settling());
    }

    #[test]
    fn when_the_sleep_began_shows_before_it_has_settled() {
        let mut c = Pretend { boot: Duration::from_secs(5), mono: Duration::from_secs(5) };
        let mut w = Watch::default();
        let t = Instant::now();
        w.look(t, c.now());
        assert_eq!(w.slept_after, None);
        c.awake(LOOK_EVERY);
        w.look(t + LOOK_EVERY, c.now());
        c.asleep(Duration::from_secs(600));
        // Looked at from elsewhere (a device came back): it slept after the
        // last look, and nobody is told yet.
        w.notice(t + LOOK_EVERY + Duration::from_millis(300), c.now());
        assert_eq!(w.slept_after, Some(t + LOOK_EVERY));
        assert!(w.settling() && w.wakes == 1);
        assert!(!w.look(t + LOOK_EVERY * 2, c.now()));
        assert!(w.look(t + LOOK_EVERY + SETTLE + Duration::from_millis(300), c.now()), "still told once settled");
        assert_eq!(w.wakes, 1);
        // logind: going to sleep, then woke, is one sleep from the first.
        let later = t + Duration::from_secs(300);
        w.slept(later);
        w.woke(later + Duration::from_secs(3));
        assert_eq!(w.slept_after, Some(later));
        // A sleep much later is a new one.
        w.woke(later + Duration::from_secs(900));
        assert_eq!(w.slept_after, Some(later + Duration::from_secs(900)));
    }

    #[test]
    fn when_the_computer_woke_is_kept_from_the_clocks_and_from_logind() {
        let mut c = Pretend { boot: Duration::from_secs(5), mono: Duration::from_secs(5) };
        let mut w = Watch::default();
        let t = Instant::now();
        w.look(t, c.now());
        assert_eq!(w.latest(), Sleep::default());
        // logind: going to sleep, an hour asleep, then woke.
        w.going(t + Duration::from_secs(1), c.now());
        assert_eq!(w.latest(), Sleep { began: Some(t + Duration::from_secs(1)), woke: None }, "not woken yet");
        c.asleep(Duration::from_secs(3600));
        w.logind_woke(t + Duration::from_secs(2), c.now());
        assert_eq!(w.latest(), Sleep { began: Some(t + Duration::from_secs(1)), woke: Some(t + Duration::from_secs(2)) });
        assert_eq!(w.wakes, 1);
        // The clocks alone: woke when they showed it.
        c.awake(Duration::from_secs(100));
        w.look(t + Duration::from_secs(102), c.now());
        c.asleep(Duration::from_secs(600));
        w.notice(t + Duration::from_secs(103), c.now());
        assert_eq!(w.latest(), Sleep { began: Some(t + Duration::from_secs(102)), woke: Some(t + Duration::from_secs(103)) });
        assert_eq!(w.wakes, 2);
    }

    #[test]
    fn a_sleep_that_never_happened_is_forgotten() {
        let mut c = Pretend { boot: Duration::from_secs(5), mono: Duration::from_secs(5) };
        let mut w = Watch::default();
        let t = Instant::now();
        w.look(t, c.now());
        // A real sleep first: the clocks show that this computer's boot
        // clock counts the time asleep.
        c.asleep(Duration::from_secs(600));
        w.look(t + Duration::from_secs(2), c.now());
        let real = w.latest();
        assert!(real.began.is_some() && real.woke == Some(t + Duration::from_secs(2)));
        c.awake(Duration::from_secs(8));
        assert!(w.look(t + Duration::from_secs(10), c.now()), "settled");
        // logind says it's going to sleep, but the sleep is cancelled (an
        // app held it off, or it failed): logind says it woke, and the
        // clocks show no sleep.
        w.going(t + Duration::from_secs(20), c.now());
        c.awake(Duration::from_secs(2));
        w.logind_woke(t + Duration::from_secs(22), c.now());
        assert_eq!(w.latest(), real, "no new sleep to speak of; the real one before it is still the latest");
        assert_eq!(w.wakes, 1);
        assert!(!w.settling(), "nothing to look over");
        // A short sleep that logind and the clocks agree on (below what the
        // clocks alone count) is a sleep.
        w.going(t + Duration::from_secs(40), c.now());
        c.asleep(Duration::from_millis(1500));
        w.logind_woke(t + Duration::from_secs(41), c.now());
        assert_eq!(w.latest(), Sleep { began: Some(t + Duration::from_secs(40)), woke: Some(t + Duration::from_secs(41)) });
        // Clocks that couldn't be read when it went to sleep: logind's word
        // is taken, as before.
        w.going(t + Duration::from_secs(100), None);
        w.logind_woke(t + Duration::from_secs(101), c.now());
        assert_eq!(w.latest().woke, Some(t + Duration::from_secs(101)));
    }

    #[test]
    fn until_the_clocks_have_shown_a_sleep_loginds_word_is_taken() {
        // A computer whose boot clock doesn't count the time asleep: the
        // clocks never show a sleep, so they can't say it didn't happen.
        let c = Pretend { boot: Duration::from_secs(5), mono: Duration::from_secs(5) };
        let mut w = Watch::default();
        let t = Instant::now();
        w.look(t, c.now());
        w.going(t + Duration::from_secs(1), c.now());
        w.logind_woke(t + Duration::from_secs(2), c.now());
        assert_eq!(w.latest(), Sleep { began: Some(t + Duration::from_secs(1)), woke: Some(t + Duration::from_secs(2)) });
        assert_eq!(w.wakes, 1);
        assert!(w.settling(), "looked over once settled");
    }

    #[test]
    fn without_logind_or_clocks_logind_alone_still_works() {
        let mut w = Watch::default();
        let t = Instant::now();
        w.woke(t);
        assert!(!w.look(t, None));
        assert!(w.look(t + SETTLE, None));
    }

    #[test]
    fn listeners_are_told_and_asked_again_when_they_said_not_now() {
        let mut l = Listeners { all: Vec::new(), next: 1, later: Vec::new() };
        let told = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let busy = std::sync::Arc::new(AtomicBool::new(true));
        let (t1, t2, b) = (told.clone(), told.clone(), busy.clone());
        l.all.push((1, Box::new(move || {
            t1.fetch_add(1, Ordering::SeqCst);
            Heard::Done
        })));
        l.all.push((2, Box::new(move || {
            if b.load(Ordering::SeqCst) {
                return Heard::NotNow;
            }
            t2.fetch_add(10, Ordering::SeqCst);
            Heard::Done
        })));
        l.all.push((3, Box::new(|| Heard::Gone)));
        let later = tell(&mut l, None);
        assert_eq!(later, vec![2]);
        assert_eq!(told.load(Ordering::SeqCst), 1);
        assert_eq!(l.all.len(), 2, "a closed window's listener is dropped");
        // Asked again: only the one who said "not now".
        assert_eq!(tell(&mut l, Some(&later)), vec![2]);
        busy.store(false, Ordering::SeqCst);
        assert!(tell(&mut l, Some(&later)).is_empty());
        assert_eq!(told.load(Ordering::SeqCst), 11, "the first one wasn't told twice");
    }
}

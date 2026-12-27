// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! One open connection to a Beacn Mix or Mix Create.
//!
//! A Mix is a controller: it has to stay open so its knobs and buttons are
//! heard and its screen can be drawn. The USB thread
//! ([`crate::usb_backend`]) opens it when it's plugged in and closes it when
//! the app quits.
//!
//! What the device should show is kept as "wanted" values, newest only, and
//! one thread per device sends them one after the other. So a knob turned
//! quickly never builds up a queue of old pictures.
//!
//! Closing waits for the picture being sent: letting go of a Mix partway
//! through one can lock it up until it's unplugged.

use beacn_lib::controller::messages::Message;
use beacn_lib::controller::{BeacnControlDevice, ButtonLighting, ButtonState, Interactions, open_controller};
use beacn_lib::flume::{Receiver, unbounded};
use beacn_lib::manager::DeviceLocation;
use beacn_lib::types::RGBA;
use beacn_lib::{BeacnError, MaybeFuture, UsbError};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

type Device = Arc<Box<dyn BeacnControlDevice>>;

/// A knob turned or a button pressed on the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixInput {
    /// Knob 0 to 3, and how many steps (right is positive).
    Turn(u8, i8),
    /// A button (beacn-lib's number for it), pushed in or let go.
    Button(u8, bool),
}

/// A picture for one part of the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub x: u32,
    pub y: u32,
    pub jpeg: Arc<Vec<u8>>,
}

/// How the lights and screen should be. `None` leaves a value as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Look {
    /// Screen brightness, 1 to 100 percent.
    pub screen: Option<u8>,
    /// Dim the screen after this many seconds; 0 is never.
    pub dim_secs: Option<u64>,
    /// Button light brightness, 0 to 10.
    pub buttons: Option<u8>,
    /// Red, green, blue for the lights under knobs 1 to 4, then the mix
    /// button, page left and page right.
    pub lights: [Option<[u8; 3]>; 7],
}

#[derive(Default)]
struct Wanted {
    look: Look,
    /// By part of the screen, so a part sent again replaces what was
    /// waiting; parts with a lower number are sent first.
    pictures: BTreeMap<u8, Picture>,
    /// The device forgot what it showed (the computer slept): turn its
    /// screen on and send the whole look again.
    again: bool,
    /// Bright again, if it dimmed itself.
    wake: bool,
    close: bool,
    closed: bool,
}

/// Where the rest of the app leaves what a device should show.
pub struct MixOut {
    /// Different for every connection, so a device plugged in again is
    /// known to need everything sent afresh.
    pub generation: u64,
    /// Goes up each time the device is to be sent everything again on the
    /// same connection (see [`MixOut::start_over`]).
    rounds: AtomicU64,
    /// Knob turns heard sooner than [`FIRST_TURNS`] after this are left
    /// out. Set when the connection opens and again by
    /// [`MixOut::start_over`], since a Mix may have saved up turns made
    /// while the computer slept.
    listen_from: Mutex<Instant>,
    wanted: Mutex<Wanted>,
    changed: Condvar,
    device: Weak<Box<dyn BeacnControlDevice>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl MixOut {
    fn new(device: &Device) -> MixOut {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        MixOut {
            generation: NEXT.fetch_add(1, Ordering::Relaxed),
            rounds: AtomicU64::new(0),
            listen_from: Mutex::new(Instant::now()),
            wanted: Mutex::default(),
            changed: Condvar::new(),
            device: Arc::downgrade(device),
        }
    }

    /// Change how the lights and screen are set.
    pub fn set_look(&self, look: Look) {
        let mut w = lock(&self.wanted);
        w.look.screen = look.screen.or(w.look.screen);
        w.look.dim_secs = look.dim_secs.or(w.look.dim_secs);
        w.look.buttons = look.buttons.or(w.look.buttons);
        for (have, new) in w.look.lights.iter_mut().zip(look.lights) {
            *have = new.or(*have);
        }
        self.changed.notify_all();
    }

    /// Show a picture on part of the screen.
    pub fn show(&self, part: u8, picture: Picture) {
        lock(&self.wanted).pictures.insert(part, picture);
        self.changed.notify_all();
    }

    /// The device may have forgotten its screen and lights (the computer
    /// slept and woke): send it everything again. Pictures come from whoever
    /// draws them, who sees [`MixOut::round`] change.
    /// Knob turns heard in the first moments after are left out again.
    pub fn start_over(&self) {
        *lock(&self.listen_from) = Instant::now();
        let mut w = lock(&self.wanted);
        w.again = true;
        self.rounds.fetch_add(1, Ordering::SeqCst);
        drop(w);
        self.changed.notify_all();
    }

    /// True in the first moments after opening or starting over, when a
    /// knob turn may be one the device saved up.
    fn too_soon_for_turns(&self) -> bool {
        // Also from the moment the computer wakes: the connection only
        // starts over once things have settled, and turns the Mix saved up
        // while it slept may come before that.
        lock(&self.listen_from).elapsed() < FIRST_TURNS || just_woke(&crate::wake::latest_sleep())
    }

    /// Which connection this is and how often it started over: when it
    /// changes, everything has to be sent again.
    pub fn round(&self) -> (u64, u64) {
        (self.generation, self.rounds.load(Ordering::SeqCst))
    }

    /// Something on the screen is worth a look: a screen that dimmed itself
    /// is bright again, as after a turned knob.
    pub fn wake_screen(&self) {
        lock(&self.wanted).wake = true;
        self.changed.notify_all();
    }

    /// Pictures are still waiting to be sent.
    pub fn busy(&self) -> bool {
        !lock(&self.wanted).pictures.is_empty()
    }

    /// Leave out a picture still waiting for this part.
    pub fn forget(&self, part: u8) {
        lock(&self.wanted).pictures.remove(&part);
    }

    /// Ask for the connection to close, without waiting.
    fn ask_to_close(&self) {
        if std::mem::replace(&mut lock(&self.wanted).close, true) {
            return;
        }
        self.changed.notify_all();
        // The connection's own thread may be waiting for a slow picture. The
        // device only limits that once something else is waiting, so leave it
        // the first thing closing does anyway.
        if let Some(dev) = self.device.upgrade() {
            let _ = std::thread::Builder::new().name("lantern-mix-end".into()).spawn(move || {
                let _ = dev.handle_message(Message::ButtonBrightness(0)).wait();
            });
        }
    }

    /// False if it's still open after the longest wait.
    fn wait_closed(&self) -> bool {
        let w = lock(&self.wanted);
        let (w, _) = self.changed.wait_timeout_while(w, CLOSE_LIMIT, |w| !w.closed).unwrap_or_else(|p| p.into_inner());
        w.closed
    }

    fn is_closed(&self) -> bool {
        lock(&self.wanted).closed
    }
}

/// Longest wait for a device to finish its picture and let go. beacn-lib
/// itself gives up on a slow picture 12 seconds after something else started
/// waiting, then takes up to 5 to finish one that was cut off.
const CLOSE_LIMIT: Duration = Duration::from_secs(20);
/// Tell the device this often that the app is still there.
const PING_EVERY: Duration = Duration::from_secs(10);

/// The open devices, by the app's id for them.
static OPEN: Mutex<BTreeMap<String, Arc<MixOut>>> = Mutex::new(BTreeMap::new());

/// Turns of a knob heard this soon after opening are left out.
pub const FIRST_TURNS: Duration = Duration::from_millis(900);

/// Woken so lately that the Mix connection hasn't started over yet (it
/// waits for things to settle first), or only just has.
fn just_woke(s: &crate::wake::Sleep) -> bool {
    s.woke.is_some_and(|w| w.elapsed() < crate::wake::SETTLE + FIRST_TURNS)
}

/// Held while a device is being opened, so letting go of them all can't miss
/// one that's halfway.
static OPENING: Mutex<()> = Mutex::new(());

/// The connection to a device, if it's open.
pub fn out(id: &str) -> Option<Arc<MixOut>> {
    lock(&OPEN).get(id).cloned()
}

/// Close every Mix and wait until they're free, so a firmware backup can
/// have the device to itself. Raise the firmware flag first: with it up, no
/// Mix is opened. The USB thread opens them again afterwards. False if one
/// wouldn't close in time.
pub fn let_go_of_all() -> bool {
    drop(lock(&OPENING));
    let all: Vec<Arc<MixOut>> = lock(&OPEN).values().cloned().collect();
    all.iter().for_each(|o| o.ask_to_close());
    // Every one is waited for, even after one that wouldn't close.
    all.iter().filter(|o| !o.wait_closed()).count() == 0
}

/// Every open Mix starts over (see [`MixOut::start_over`]). How many.
pub fn start_over_all() -> usize {
    let all: Vec<Arc<MixOut>> = lock(&OPEN).values().cloned().collect();
    all.iter().for_each(|o| o.start_over());
    all.len()
}

/// An open Mix. Dropping it closes the device, screen and lights off.
pub struct MixLink {
    pub serial: String,
    pub firmware: String,
    id: String,
    out: Arc<MixOut>,
    thread: Option<JoinHandle<()>>,
    opened: Instant,
}

impl MixLink {
    /// Open the device and start listening to it. `on_input` is called on a
    /// thread of this connection's own.
    pub fn open(loc: &DeviceLocation, id: &str, on_input: impl Fn(MixInput) + Send + 'static) -> Result<MixLink, BeacnError> {
        let _opening = lock(&OPENING);
        if crate::firmware_switch::device_in_firmware_mode() {
            return Err(BeacnError::Usb(UsbError::Busy));
        }
        let (input_tx, input_rx) = unbounded();
        let (health_tx, health) = unbounded();
        let dev = open_controller(loc.clone(), Some(input_tx), health_tx).wait()?;
        let (serial, firmware) = (dev.get_serial(), dev.get_version().to_string());
        let out = Arc::new(MixOut::new(&dev));
        let listening = out.clone();
        let _ = std::thread::Builder::new().name("lantern-mix-in".into()).spawn(move || {
            // Ends when the device closes.
            for i in input_rx.iter() {
                // Nobody knows if a Mix adds up turns made while nothing was
                // listening (before it opened, or while the computer slept).
                // Turned up a lot then, it would jump loud now.
                if matches!(i, Interactions::DialChanged(..)) && listening.too_soon_for_turns() {
                    log::debug!("left out a turn from before the Mix was ready");
                    continue;
                }
                on_input(match i {
                    Interactions::DialChanged(d, n) => MixInput::Turn(d as u8, n),
                    Interactions::ButtonPress(b, s) => MixInput::Button(b as u8, s == ButtonState::Press),
                });
            }
        });
        let (shared, name) = (out.clone(), id.to_string());
        let thread = std::thread::Builder::new()
            .name("lantern-mix-out".into())
            .spawn(move || {
                send_loop(dev, &shared, &health, &name);
                let mut w = lock(&shared.wanted);
                w.closed = true;
                drop(w);
                shared.changed.notify_all();
            })
            .map_err(|e| BeacnError::Other(e.into()))?;
        lock(&OPEN).insert(id.to_string(), out.clone());
        Ok(MixLink { serial, firmware, id: id.to_string(), out, thread: Some(thread), opened: Instant::now() })
    }

    /// True once the connection has ended: the device stopped answering, was
    /// unplugged, or was let go of for a firmware backup.
    pub fn ended(&self) -> bool {
        self.out.is_closed()
    }

    /// How long ago it was opened.
    pub fn age(&self) -> Duration {
        self.opened.elapsed()
    }

    /// Whether it ended because the app asked it to.
    pub fn was_let_go(&self) -> bool {
        lock(&self.out.wanted).close
    }
}

impl Drop for MixLink {
    fn drop(&mut self) {
        self.out.ask_to_close();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let mut open = lock(&OPEN);
        if open.get(&self.id).is_some_and(|o| o.generation == self.out.generation) {
            open.remove(&self.id);
        }
    }
}

/// The next thing to send, or what to do instead.
enum Next {
    /// A change, and which part of the screen it's for.
    Send(Option<u8>, Message),
    Ping,
    Look,
    Close,
}

fn light(i: usize) -> ButtonLighting {
    use ButtonLighting::*;
    [Dial1, Dial2, Dial3, Dial4, Mix, Left, Right][i]
}

/// Take the most pressing change out of what's wanted, comparing with what
/// was sent last.
fn next_message(w: &mut Wanted, sent: &mut Look) -> Option<(Option<u8>, Message)> {
    // Sending the brightness again wakes a dimmed screen.
    if std::mem::take(&mut w.wake) || w.look.screen != sent.screen {
        sent.screen = w.look.screen;
        if let Some(b) = sent.screen {
            return Some((None, Message::DisplayBrightness(b.clamp(1, 100))));
        }
    }
    if w.look.dim_secs != sent.dim_secs {
        sent.dim_secs = w.look.dim_secs;
        return sent.dim_secs.map(|s| (None, Message::DisplayDimTime(Duration::from_secs(s))));
    }
    if w.look.buttons != sent.buttons {
        sent.buttons = w.look.buttons;
        return sent.buttons.map(|b| (None, Message::ButtonBrightness(b.min(10))));
    }
    for i in 0..sent.lights.len() {
        if w.look.lights[i] != sent.lights[i] {
            sent.lights[i] = w.look.lights[i];
            return sent.lights[i].map(|[red, green, blue]| (None, Message::ButtonColour(light(i), RGBA { red, green, blue, alpha: 255 })));
        }
    }
    w.pictures.pop_first().map(|(part, p)| (Some(part), Message::Image(p.x, p.y, p.jpeg)))
}

/// Tries of each part's picture that didn't get through, and of the rest
/// of the look: counted apart, so failed pings never use them up.
#[derive(Default)]
struct Retries {
    pictures: BTreeMap<u8, u8>,
    look: u8,
}

#[derive(Debug, PartialEq)]
enum Retry {
    Picture(u8),
    Look,
    No,
}

/// A few more tries each, then it's left until it changes or the
/// connection starts over.
const TRIES: u8 = 4;

impl Retries {
    fn is_look(part: Option<u8>, m: &Message) -> bool {
        part.is_none() && !matches!(m, Message::KeepAlive | Message::Enabled(_) | Message::Image(..))
    }
    fn went(&mut self, part: Option<u8>, m: &Message) {
        if let Some(part) = part {
            self.pictures.remove(&part);
        } else if Self::is_look(part, m) {
            self.look = 0;
        }
    }
    fn failed(&mut self, part: Option<u8>, m: &Message) -> Retry {
        match part {
            Some(part) if matches!(m, Message::Image(..)) => {
                let n = self.pictures.entry(part).or_insert(0);
                *n += 1;
                if *n < TRIES { Retry::Picture(part) } else { Retry::No }
            }
            _ if Self::is_look(part, m) && self.look + 1 < TRIES => {
                self.look += 1;
                Retry::Look
            }
            _ => Retry::No,
        }
    }
}

fn send_loop(dev: Device, out: &MixOut, health: &Receiver<()>, id: &str) {
    let mut sent = Look::default();
    let mut pinged = Instant::now();
    let mut tries = Retries::default();
    loop {
        let next = {
            let mut w = lock(&out.wanted);
            if w.close {
                Next::Close
            } else if std::mem::take(&mut w.again) {
                // Its screen first, so it's on before any picture; the rest
                // of the look follows, as nothing of it counts as sent.
                sent = Look::default();
                Next::Send(None, Message::Enabled(true))
            } else if let Some((part, m)) = next_message(&mut w, &mut sent) {
                Next::Send(part, m)
            } else if pinged.elapsed() >= PING_EVERY {
                Next::Ping
            } else {
                drop(out.changed.wait_timeout(w, Duration::from_millis(250)));
                Next::Look
            }
        };
        // The device's own thread says when it has stopped.
        if health.try_recv().is_ok() {
            log::warn!("{id} stopped answering");
            return;
        }
        let (part, message) = match next {
            Next::Look => continue,
            Next::Close => break,
            Next::Ping => {
                pinged = Instant::now();
                (None, Message::KeepAlive)
            }
            Next::Send(part, m) => (part, m),
        };
        let again = message.clone();
        match dev.handle_message(message).wait() {
            Ok(_) => tries.went(part, &again),
            Err(e) => {
                // A picture or a part of the look that didn't get through is
                // tried a few more times (a picture unless a newer one for
                // that part is waiting). Anything else means the device's
                // thread has ended, and `health` will say so.
                log::debug!("{id} didn't take a change: {e}");
                match tries.failed(part, &again) {
                    Retry::Picture(part) => {
                        if let Message::Image(x, y, jpeg) = again {
                            lock(&out.wanted).pictures.entry(part).or_insert(Picture { x, y, jpeg });
                        }
                    }
                    // Nothing of the look counts as sent: it all goes again.
                    Retry::Look => sent = Look::default(),
                    Retry::No => {}
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    // Leave a dark screen, not a picture of a mixer nothing listens to.
    for m in [Message::ButtonBrightness(0), Message::Enabled(false)] {
        let _ = dev.handle_message(m).wait();
    }
    drop(dev);
    // Said once the last packet is done and the device is let go of.
    let _ = health.recv_timeout(CLOSE_LIMIT);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture or a light that didn't get through is tried again, each
    /// counted on its own: failed pings never use up a picture's tries.
    #[test]
    fn what_didnt_get_through_is_tried_again_on_its_own_count() {
        let mut r = Retries::default();
        let pic = || Message::Image(0, 0, std::sync::Arc::new(vec![1]));
        for _ in 0..10 {
            assert_eq!(r.failed(None, &Message::KeepAlive), Retry::No);
        }
        assert_eq!(r.failed(Some(2), &pic()), Retry::Picture(2), "pings didn't use its tries");
        assert_eq!(r.failed(Some(3), &pic()), Retry::Picture(3));
        assert_eq!(r.failed(None, &Message::ButtonBrightness(5)), Retry::Look, "a light goes again too");
        assert_eq!(r.failed(Some(2), &pic()), Retry::Picture(2));
        assert_eq!(r.failed(Some(2), &pic()), Retry::Picture(2));
        assert_eq!(r.failed(Some(2), &pic()), Retry::No, "then it's left");
        r.went(Some(2), &pic());
        assert_eq!(r.failed(Some(2), &pic()), Retry::Picture(2), "a new count once one got through");
    }

    /// Knob turns from the first seconds after a wake are left out until
    /// the connection has started over and settled.
    #[test]
    fn turns_right_after_a_wake_are_left_out() {
        use crate::wake::Sleep;
        let now = Instant::now();
        assert!(!just_woke(&Sleep { began: None, woke: None }));
        assert!(just_woke(&Sleep { began: None, woke: Some(now) }));
        assert!(just_woke(&Sleep { began: None, woke: now.checked_sub(Duration::from_secs(3)) }));
        if let Some(long_ago) = now.checked_sub(crate::wake::SETTLE + FIRST_TURNS + Duration::from_secs(1)) {
            assert!(!just_woke(&Sleep { began: None, woke: Some(long_ago) }));
        }
    }
    use crate::usb_backend::tests::sim_turn;
    use beacn_lib::controller::Buttons;
    use beacn_lib::manager::DeviceType;
    use beacn_lib::sim::{self, Faults, SimDevice, SimSpec};
    use std::sync::mpsc;

    /// A small one-colour JPEG, made with the app's own drawing code.
    fn block(rgb: u32, w: usize, h: usize) -> Arc<Vec<u8>> {
        Arc::new(crate::mix_draw::plain_block(rgb, w, h).expect("a picture"))
    }

    fn open(spec: SimSpec) -> (SimDevice, MixLink, mpsc::Receiver<MixInput>) {
        let bus = sim::current().unwrap();
        let dev = bus.plug(spec);
        let loc = find(&dev);
        let (tx, rx) = mpsc::channel();
        let link = MixLink::open(&loc, "usb:test", move |i| {
            let _ = tx.send(i);
        })
        .unwrap();
        (dev, link, rx)
    }

    fn find(dev: &SimDevice) -> DeviceLocation {
        let all = match dev.kind() {
            DeviceType::BeacnMix => beacn_lib::manager::get_beacn_mix_device().wait(),
            _ => beacn_lib::manager::get_beacn_mix_create_device().wait(),
        };
        all.into_iter().last().unwrap()
    }

    fn until(what: &str, ok: impl Fn() -> bool) {
        let t = Instant::now();
        while !ok() {
            assert!(t.elapsed() < Duration::from_secs(10), "never happened: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn knobs_are_heard_and_lights_and_pictures_shown() {
        let _t = sim_turn();
        sim::install();
        let (dev, link, rx) = open(SimSpec::new(DeviceType::BeacnMixCreate));
        let out = out("usb:test").expect("listed while open");
        let mut look = Look { screen: Some(55), dim_secs: Some(0), buttons: Some(7), ..Look::default() };
        look.lights[4] = Some([1, 2, 3]);
        out.set_look(look);
        out.show(0, Picture { x: 200, y: 0, jpeg: block(0xc02040, 200, 416) });
        until("the look and the picture", || {
            let m = dev.mix();
            m.shown == 1 && m.brightness == 55 && m.button_brightness == 7 && m.lights[4] == [1, 2, 3]
        });
        let near = |a: u8, b: u8| a.abs_diff(b) < 12;
        let [r, g, b] = dev.mix().pixel(300, 100);
        assert!(near(r, 0xc0) && near(g, 0x20) && near(b, 0x40), "{r} {g} {b}");
        assert_eq!(dev.mix().pixel(100, 100), [0; 3], "the rest of the screen is left alone");

        // Turns the device had saved up are left out; later ones count.
        dev.turn(1, 90);
        std::thread::sleep(FIRST_TURNS);
        dev.turn(2, -3);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(MixInput::Turn(2, -3)));
        dev.button(Buttons::Audience1, true);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(MixInput::Button(12, true)));

        assert!(!link.ended());
        drop(link);
        let m = dev.mix();
        assert!(!dev.is_claimed() && !m.locked_up);
        assert!(!m.screen_on && m.button_brightness == 0, "left dark");
        assert!(super::out("usb:test").is_none());
        sim::uninstall();
    }

    #[test]
    fn a_mix_that_forgot_its_screen_in_a_sleep_is_sent_it_all_again() {
        let _t = sim_turn();
        sim::install();
        let spec = SimSpec::new(DeviceType::BeacnMix).faults(Faults { forgets_on_sleep: true, ..Faults::default() });
        let (dev, link, _rx) = open(spec);
        let out = out("usb:test").unwrap();
        let mut look = Look { screen: Some(60), dim_secs: Some(0), buttons: Some(5), ..Look::default() };
        look.lights[1] = Some([9, 8, 7]);
        out.set_look(look);
        let jpeg = block(0x20c040, 200, 416);
        out.show(1, Picture { x: 200, y: 0, jpeg: jpeg.clone() });
        let shown = || {
            let m = dev.mix();
            m.screen_on && m.brightness == 60 && m.button_brightness == 5 && m.lights[1] == [9, 8, 7] && m.pixel(300, 100) != [0; 3]
        };
        until("the look and the picture", shown);
        let round = out.round();
        assert_eq!(sim::current().unwrap().sleep_and_wake(), 1);
        assert!(!shown(), "dark after the sleep");
        // The same look again changes nothing by itself: it counts as sent.
        out.set_look(look);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!dev.mix().screen_on);
        out.start_over();
        assert_ne!(out.round(), round, "whoever draws the pictures can tell");
        out.show(1, Picture { x: 200, y: 0, jpeg });
        until("all of it back", shown);
        assert_eq!(dev.mix().broken, 0);
        assert!(!link.ended());
        assert_eq!(start_over_all(), 1);
        drop(link);
        assert!(!dev.mix().locked_up);
        sim::uninstall();
    }

    #[test]
    fn turns_saved_up_while_the_computer_slept_are_left_out_after_the_wake() {
        let _t = sim_turn();
        sim::install();
        let (dev, link, rx) = open(SimSpec::new(DeviceType::BeacnMix));
        let out = out("usb:test").unwrap();
        // Long open, so the connection's own first moments are over.
        std::thread::sleep(FIRST_TURNS + Duration::from_millis(100));
        dev.turn(0, 1);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(MixInput::Turn(0, 1)), "heard before the sleep");
        sim::current().unwrap().sleep_and_wake();
        out.start_over();
        // What the device saved up while the computer slept comes at once.
        dev.turn(1, 90);
        std::thread::sleep(FIRST_TURNS);
        dev.turn(2, -3);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(MixInput::Turn(2, -3)), "the saved-up turn is left out");
        assert!(!link.ended());
        drop(link);
        sim::uninstall();
    }

    #[test]
    fn closing_in_the_middle_of_many_pictures_never_locks_the_device() {
        let _t = sim_turn();
        sim::install();
        for (n, slow) in [(0u32, false), (1, true), (2, false), (3, true)] {
            let (dev, link, _rx) = open(SimSpec::new(DeviceType::BeacnMix).faults(Faults { slow_screen: slow, ..Faults::default() }));
            let out = out("usb:test").unwrap();
            for i in 0..40u32 {
                out.show((i % 5) as u8, Picture { x: 0, y: 0, jpeg: block(i * 0x05_0403, 800, 480) });
                std::thread::sleep(Duration::from_millis(u64::from(n)));
            }
            drop(link);
            let m = dev.mix();
            assert!(!m.locked_up && !dev.is_claimed(), "run {n}");
            assert_eq!(m.broken, 0, "run {n}");
            dev.unplug();
        }
        sim::uninstall();
    }

    #[test]
    fn only_the_newest_picture_of_a_part_waits() {
        let mut w = Wanted::default();
        let p = |n: u32| Picture { x: n, y: 0, jpeg: Arc::default() };
        w.pictures.insert(3, p(1));
        w.pictures.insert(0, p(2));
        w.pictures.insert(3, p(3));
        w.look.buttons = Some(4);
        let mut sent = Look::default();
        w.wake = true;
        assert!(matches!(next_message(&mut w, &mut sent), Some((None, Message::ButtonBrightness(4)))), "no brightness known yet: nothing to wake with");
        sent.buttons = None;
        assert_eq!(next_message(&mut w, &mut sent), Some((None, Message::ButtonBrightness(4))));
        assert!(matches!(next_message(&mut w, &mut sent), Some((Some(0), Message::Image(2, ..)))));
        assert!(matches!(next_message(&mut w, &mut sent), Some((Some(3), Message::Image(3, ..)))));
        assert_eq!(next_message(&mut w, &mut sent), None, "nothing is sent twice");
    }

    #[test]
    fn an_unplugged_mix_ends_by_itself() {
        let _t = sim_turn();
        sim::install();
        let (dev, link, _rx) = open(SimSpec::new(DeviceType::BeacnMix));
        dev.unplug();
        until("the connection ends", || link.ended());
        assert!(!link.was_let_go());
        drop(link);
        sim::uninstall();
    }

    /// A picture that would take over half a minute can't hold up closing.
    #[test]
    fn closing_doesnt_wait_for_ever_for_a_slow_picture() {
        let _t = sim_turn();
        sim::install();
        let (dev, link, _rx) = open(SimSpec::new(DeviceType::BeacnMix).faults(Faults { piece_takes: Duration::from_millis(50), ..Faults::default() }));
        let mut jpeg = block(0x20c040, 8, 8).to_vec();
        for _ in 0..11 {
            let mut comment = vec![0xff, 0xfe, 0xff, 0x00];
            comment.resize(2 + 0xff00, b'x');
            jpeg.splice(2..2, comment);
        }
        out("usb:test").unwrap().show(0, Picture { x: 0, y: 0, jpeg: Arc::new(jpeg) });
        until("the picture is on its way", || dev.mix().pieces > 0);
        assert!(let_go_of_all(), "closed in time");
        assert!(link.ended() && !dev.is_claimed());
        drop(link);
        dev.unplug();
        sim::uninstall();
    }

    #[test]
    fn letting_go_frees_every_mix() {
        let _t = sim_turn();
        sim::install();
        let (dev, link, _rx) = open(SimSpec::new(DeviceType::BeacnMix));
        assert!(let_go_of_all());
        assert!(link.ended() && link.was_let_go() && !dev.is_claimed());
        sim::uninstall();
    }
}

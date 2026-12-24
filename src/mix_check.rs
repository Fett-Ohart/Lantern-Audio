// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! `lantern-audio check mix [screen]`: a gentle first check of a real Mix or
//! Mix Create, before the window is ever opened with it.
//!
//! The first step only wakes it and listens to its knobs. The second also
//! shows four plain colours and a small moving bar, one picture at a time,
//! and says how long each took. Neither touches the computer's sound. The
//! report holds no serial number, so it's safe to share.

use anyhow::{Result, anyhow, bail};
use beacn_lib::MaybeFuture;
use beacn_lib::controller::messages::Message;
use beacn_lib::controller::{BeacnControlDevice, ButtonState, Interactions, open_controller};
use beacn_lib::flume::{Receiver, unbounded};
use beacn_lib::manager::DeviceType;
use beacn_lib::version::VersionNumber;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

type Device = Arc<Box<dyn BeacnControlDevice>>;

/// What was heard from one knob.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Knob {
    right: i32,
    left: i32,
    /// The most steps in one report.
    most: i32,
    presses: u32,
    longest: Duration,
    down: Option<Instant>,
}

#[derive(Default, Debug)]
struct Heard {
    knobs: [Knob; 4],
    /// Other buttons pressed (a Mix has none).
    others: u32,
    /// Steps that came in before anyone could have turned a knob.
    early: i32,
}

impl Heard {
    fn quiet(&self) -> bool {
        self.knobs.iter().all(|k| *k == Knob::default())
    }

    fn take(&mut self, i: Interactions, since: Duration, now: Instant) {
        match i {
            Interactions::DialChanged(d, n) => {
                let (k, n) = (&mut self.knobs[d as usize], i32::from(n));
                if since < crate::mix_link::FIRST_TURNS {
                    self.early += n.abs();
                }
                if n > 0 { k.right += n } else { k.left -= n }
                k.most = k.most.max(n.abs());
            }
            Interactions::ButtonPress(b, s) => match (b as usize).checked_sub(8).and_then(|k| self.knobs.get_mut(k)) {
                Some(k) if s == ButtonState::Press => k.down = Some(now),
                Some(k) => {
                    if let Some(t) = k.down.take() {
                        k.presses += 1;
                        k.longest = k.longest.max(now.saturating_duration_since(t));
                    }
                }
                None if s == ButtonState::Press => self.others += 1,
                None => {}
            },
        }
    }

    fn lines(&self) -> Vec<String> {
        let mut out = vec![];
        for (i, k) in self.knobs.iter().enumerate() {
            let n = i + 1;
            if *k == Knob::default() {
                out.push(format!("note  Knob {n}: nothing heard."));
                continue;
            }
            let held = if k.presses > 0 { format!(", longest hold {:.1} s", k.longest.as_secs_f64()) } else { String::new() };
            out.push(format!(
                "OK    Knob {n}: {} steps right, {} steps left, at most {} at once, pressed {} times{held}.",
                k.right, k.left, k.most, k.presses
            ));
        }
        if self.quiet() {
            out.push("WRONG No knob was heard at all. If someone did turn and press them, that's a real fault.".into());
        }
        if self.others > 0 {
            out.push(format!("OK    Other buttons: pressed {} times.", self.others));
        }
        if self.early > 0 {
            out.push(format!("note  {} steps came in right after opening, before anyone turned a knob. Lantern leaves those out.", self.early));
        }
        out
    }
}

/// Send one message and say how long the device took, or stop with why.
fn send(dev: &Device, what: &str, m: Message) -> Result<Duration> {
    let t = Instant::now();
    dev.handle_message(m).wait().map_err(|e| anyhow!("The device didn't take {what}: {e}"))?;
    Ok(t.elapsed())
}

/// The four plain colours, then a small bar that moves for five seconds.
fn screen(dev: &Device, stop: &dyn Fn() -> bool, look: Duration) -> Result<()> {
    let picture = |rgb, w, h| crate::mix_draw::plain_block(rgb, w, h).map(Arc::new).ok_or_else(|| anyhow!("Lantern couldn't make a picture."));
    let mut slowest = Duration::ZERO;
    for (i, (name, rgb)) in [("red", 0xff0000), ("green", 0x00ff00), ("blue", 0x0000ff), ("white", 0xffffff)].into_iter().enumerate() {
        if stop() {
            return Ok(());
        }
        let took = send(dev, &format!("the {name} picture"), Message::Image(i as u32 * 200, 0, picture(rgb, 200, 480)?))?;
        println!("OK    The {name} quarter was sent in {} ms.", took.as_millis());
        slowest = slowest.max(took);
    }
    println!("      The screen should now be red, green, blue and white, left to right, with straight edges.");
    let t = Instant::now();
    while t.elapsed() < look && !stop() {
        std::thread::sleep(Duration::from_millis(100));
    }
    let (on, off) = (picture(0x3fe0ff, 24, 16)?, picture(0x101428, 24, 16)?);
    let (mut sent, started) = (0u32, Instant::now());
    let mut last = Duration::ZERO;
    for i in 0..100u32 {
        if stop() {
            break;
        }
        let at = |i: u32| (i % 30) * 24 + 40;
        last = last.max(send(dev, "a small picture", Message::Image(at(i), 232, on.clone()))?);
        sent += 1;
        if i > 0 {
            last = last.max(send(dev, "a small picture", Message::Image(at(i - 1), 232, off.clone()))?);
            sent += 1;
        }
        std::thread::sleep((Duration::from_millis(50) * (i + 1)).saturating_sub(started.elapsed()));
    }
    println!("OK    A small bar moved across it: {sent} pictures in {:.1} s, the slowest took {} ms.", started.elapsed().as_secs_f64(), last.as_millis());
    Ok(())
}

fn listen(rx: &Receiver<Interactions>, opened: Instant, time: Duration, stop: &dyn Fn() -> bool) -> Heard {
    let mut heard = Heard::default();
    while opened.elapsed() < time && !stop() {
        if let Ok(i) = rx.recv_timeout(Duration::from_millis(50)) {
            heard.take(i, opened.elapsed(), Instant::now());
        }
    }
    heard
}

/// Close it the careful way, and say whether it let go.
fn close(dev: Device, health: &Receiver<()>, dark: bool) -> bool {
    if dark {
        let _ = send(&dev, "turning its screen off", Message::Enabled(false));
    }
    drop(dev);
    health.recv_timeout(Duration::from_secs(20)).is_ok()
}

pub fn run(what: &str) -> Result<()> {
    if !matches!(what, "" | "screen") {
        bail!("use \"check mix\" or \"check mix screen\"");
    }
    if crate::app_instance::is_running(&crate::app_instance::socket_path()) {
        bail!("Lantern Audio is open. Quit it from its tray icon first, then run this again.");
    }
    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst))?;
    }
    if check(what == "screen", &|| stop.load(Ordering::SeqCst), Duration::from_secs(20), Duration::from_secs(8))? {
        println!("Everything it was asked went well.");
        return Ok(());
    }
    std::process::exit(1);
}

fn check(with_screen: bool, stop: &dyn Fn() -> bool, listening: Duration, look: Duration) -> Result<bool> {
    let found = crate::devices::find_all().into_iter().find(|(_, t)| matches!(t, DeviceType::BeacnMix | DeviceType::BeacnMixCreate));
    let Some((loc, t)) = found else { bail!("No Beacn Mix or Mix Create is plugged in.") };
    let (tx, rx) = unbounded();
    let (health_tx, health) = unbounded();
    let dev = open_controller(loc, Some(tx), health_tx).wait().map_err(|e| anyhow!("{}", crate::usb_backend::plain_problem(&e)))?;
    let opened = Instant::now();
    let v = dev.get_version();
    // The newest firmware that speaks up by itself (beacn-lib's own rule).
    let way = if v <= VersionNumber(1, 2, 0, 80) { "tells by itself when a knob moves" } else { "is asked for its knobs 20 times a second" };
    println!("OK    {}, firmware {v}. This firmware {way}.", crate::usb_backend::kind_of(t).label());

    let mut all_heard = true;
    let result = if with_screen {
        screen(&dev, stop, look)
    } else {
        println!("      Turn each knob a little right, then left, and press it once. Listening for {} seconds.", listening.as_secs());
        let heard = listen(&rx, opened, listening, stop);
        heard.lines().iter().for_each(|l| println!("{l}"));
        all_heard = !heard.quiet();
        Ok(())
    };
    let ended = health.try_recv().is_ok();
    if let Err(e) = &result {
        println!("WRONG {e}");
    }
    if ended {
        println!("WRONG It stopped answering. Unplug it, wait ten seconds and plug it back in.");
        return Ok(false);
    }
    if !close(dev, &health, with_screen) {
        println!("WRONG It didn't let go within 20 seconds. Unplug it, wait ten seconds and plug it back in.");
        return Ok(false);
    }
    println!("OK    Closed cleanly.");
    Ok(result.is_ok() && all_heard)
}

#[cfg(test)]
mod tests {
    use super::*;
    use beacn_lib::controller::{Buttons, Dials};
    use beacn_lib::sim::{self, Faults, SimSpec};

    #[test]
    fn a_healthy_mix_passes_both_steps_and_isnt_left_locked() {
        let _t = crate::usb_backend::tests::sim_turn();
        let bus = sim::install();
        for v in [VersionNumber(1, 1, 4, 7), VersionNumber(1, 2, 1, 84)] {
            let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix).firmware(v));
            let go = || false;
            assert!(!check(false, &go, Duration::from_millis(300), Duration::ZERO).unwrap(), "nobody turned a knob");
            let hand = {
                let dev = dev.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1200));
                    dev.turn(1, 2);
                })
            };
            assert!(check(false, &go, Duration::from_millis(2000), Duration::ZERO).unwrap());
            hand.join().unwrap();
            assert_eq!(dev.mix().shown, 0, "listening shows no pictures");
            assert!(check(true, &go, Duration::ZERO, Duration::from_millis(200)).unwrap());
            let m = dev.mix();
            assert_eq!((m.shown, m.broken, m.locked_up), (4 + 200 - 1, 0, false));
            let near = |x: usize, c: [u8; 3]| m.pixel(x, 40).iter().zip(c).all(|(a, b)| a.abs_diff(b) < 6);
            assert!(near(100, [255, 0, 0]) && near(300, [0, 255, 0]) && near(500, [0, 0, 255]) && near(799, [255, 255, 255]));
            assert!(!dev.is_claimed());
            dev.unplug();
        }
        assert!(check(false, &|| false, Duration::ZERO, Duration::ZERO).is_err(), "none plugged in");
        sim::uninstall();
    }

    #[test]
    fn stopping_early_or_a_silent_one_still_ends_well() {
        let _t = crate::usb_backend::tests::sim_turn();
        let bus = sim::install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let t = Instant::now();
        assert!(check(true, &|| t.elapsed() > Duration::from_millis(900), Duration::ZERO, Duration::ZERO).unwrap());
        assert!(!dev.mix().locked_up && dev.mix().broken == 0);
        dev.unplug();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix).firmware(VersionNumber(1, 2, 1, 84)).faults(Faults { input_fails: true, ..Faults::default() }));
        assert!(!check(false, &|| false, Duration::from_secs(3), Duration::ZERO).unwrap());
        assert!(!dev.is_claimed());
        sim::uninstall();
    }

    #[test]
    fn the_report_counts_what_was_heard() {
        let mut h = Heard::default();
        let t = Instant::now();
        let ms = Duration::from_millis;
        h.take(Interactions::DialChanged(Dials::Dial1, 40), ms(100), t);
        h.take(Interactions::DialChanged(Dials::Dial2, 3), ms(2000), t);
        h.take(Interactions::DialChanged(Dials::Dial2, -5), ms(2100), t);
        h.take(Interactions::ButtonPress(Buttons::Dial2, ButtonState::Press), ms(2200), t);
        h.take(Interactions::ButtonPress(Buttons::Dial2, ButtonState::Release), ms(2900), t + ms(700));
        let l = h.lines();
        assert_eq!(l[1], "OK    Knob 2: 3 steps right, 5 steps left, at most 5 at once, pressed 1 times, longest hold 0.7 s.");
        assert_eq!(l[2], "note  Knob 3: nothing heard.");
        assert!(l.last().unwrap().contains("40 steps came in right after opening"));
    }
}

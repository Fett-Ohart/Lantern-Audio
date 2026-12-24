// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! "Check this device": tries a real Mic or Studio by itself, so the person
//! only plugs it in and presses a button.
//!
//! Two parts, safest first:
//!
//! 1. Looking only: read every setting twice and compare. Nothing is sent
//!    but "get" messages.
//! 2. Trying each setting: send every setting the value it already has, then
//!    move the ones that are safe to move one small step and put them back
//!    at once. At the end everything is read again, and anything that isn't
//!    as it was is put back.
//!
//! Nothing here can make headphones louder: anything that feeds them only
//! ever moves down, and switches that change how loud or full they sound are
//! left for the person to try by ear (see [`nudge`]). Phantom power is never
//! touched. Every change goes through [`crate::beacn_model`]'s checks and
//! beacn-lib's packet guard, which refuses anything to do with firmware.
//!
//! The report is for sharing: model, firmware version, setting names and
//! values only. Never the serial, a path or the PC's name.

use crate::beacn_model::{self, Change, DeviceSettings};
use crate::device_api::DeviceKind;
use crate::schema::{SettingSpec, SpecKind, spec_for};
use beacn_lib::audio::BeacnAudioDevice;
use crate::usb_backend::is_gone;
use beacn_lib::{BeacnError, MaybeFuture};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Give up on a part after this many settings in a row went unanswered.
const GIVE_UP: usize = 5;

/// How one part went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Good,
    Bad,
    /// Worth knowing, neither good nor bad.
    Note,
}

/// What a check found.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub kind: DeviceKind,
    pub firmware: String,
    /// The second part (trying settings) was asked for.
    pub tried: bool,
    pub lines: Vec<(Mark, String)>,
    /// Something may not be back as it was.
    pub left_off: bool,
    /// The person stopped it before it was done.
    pub stopped: bool,
}

impl Report {
    /// It ended early.
    fn halted(&mut self, h: Halt) {
        self.stopped |= h == Halt::Stopped;
        self.lines.push((if h == Halt::Stopped { Mark::Note } else { Mark::Bad }, h.text().into()));
    }

    /// It ran to the end, and nothing went wrong.
    pub fn good(&self) -> bool {
        !self.stopped && self.lines.iter().all(|(m, _)| *m != Mark::Bad)
    }

    /// One plain sentence for the window.
    pub fn summary(&self) -> String {
        let name = self.kind.label();
        if self.stopped && self.lines.iter().all(|(m, _)| *m != Mark::Bad) {
            return "You stopped the check before it was done. Everything is as it was.".into();
        }
        match (self.good(), self.tried) {
            (true, false) => format!("Your {name} answered everything. Nothing on it was changed."),
            (true, true) => format!("Your {name} took every change, and everything is back as it was."),
            (false, _) => "Something didn't go as expected. The details below say what.".to_string(),
        }
    }

    /// The whole report as text, safe to share.
    pub fn text(&self) -> String {
        let mut out = format!(
            "Lantern Audio {} device check ({})\n{}, firmware {}\n",
            crate::version_text(),
            if self.tried { "trying each setting" } else { "looking only" },
            self.kind.label(),
            self.firmware
        );
        for (m, l) in &self.lines {
            out.push_str(match m {
                Mark::Good => "OK    ",
                Mark::Bad => "WRONG ",
                Mark::Note => "note  ",
            });
            out.push_str(l);
            out.push('\n');
        }
        out
    }
}

/// Why a part stopped early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Halt {
    Unplugged,
    NotAnswering,
    Stopped,
}

impl Halt {
    pub fn text(self) -> &'static str {
        match self {
            Halt::Unplugged => "The device was unplugged during the check.",
            Halt::NotAnswering => "The device stopped answering, so the check ended early.",
            Halt::Stopped => "You stopped the check.",
        }
    }
}

/// Every setting as the device gives it now, and the ones it didn't give.
pub fn read_all(d: &dyn BeacnAudioDevice, kind: DeviceKind, stop: &dyn Fn() -> bool, tick: &mut dyn FnMut()) -> (DeviceSettings, Vec<String>, Option<Halt>) {
    let v = d.get_version();
    let mut s = DeviceSettings::new(kind, v);
    let mut missing = vec![];
    let mut in_a_row = 0;
    for path in beacn_model::fetch_paths(kind, v) {
        if stop() {
            return (s, missing, Some(Halt::Stopped));
        }
        tick();
        let Some(m) = beacn_model::getter(&path) else { continue };
        match d.handle_message(m).wait() {
            Ok(reply) => {
                in_a_row = 0;
                s.record(&reply);
                if !s.values.contains_key(&path) {
                    missing.push(path);
                }
            }
            Err(e) => {
                missing.push(path);
                in_a_row += 1;
                if is_gone(&e) {
                    return (s, missing, Some(Halt::Unplugged));
                }
                if in_a_row >= GIVE_UP {
                    return (s, missing, Some(Halt::NotAnswering));
                }
            }
        }
    }
    (s, missing, None)
}

/// Two values the device gave, close enough to be the same (decimal numbers
/// go through the device's own rounding).
fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-3 * x.abs().max(1.0),
        _ => a == b,
    }
}

/// Paths of `a` whose value isn't the same in `b`, with both values. One
/// that `b` has no answer for counts as different (null), never as fine.
pub fn differ(a: &DeviceSettings, b: &DeviceSettings) -> BTreeMap<String, (Value, Value)> {
    a.values
        .iter()
        .map(|(p, x)| (p, x, b.values.get(p).unwrap_or(&Value::Null)))
        .filter(|(_, x, y)| !same(x, y))
        .map(|(p, x, y)| (p.clone(), (x.clone(), y.clone())))
        .collect()
}

/// A list for a line of the report, cut short when it's long.
fn some_of(names: &[String]) -> String {
    const MOST: usize = 12;
    let mut t = names.iter().take(MOST).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > MOST {
        t.push_str(&format!(" and {} more", names.len() - MOST));
    }
    t
}

/// Settings the check never sends, not even the value they already have.
const NOT_SENT: [&str; 4] = ["studio.phantom", "suppressor.style", "studio.driverless", "mic.driverless"];

/// A small step away from `now` that's safe to try without asking, or None
/// when the setting is left for the person to try by ear.
pub fn nudge(spec: &SettingSpec, now: f64) -> Option<f64> {
    let key = spec.key;
    let ears = key.starts_with("headphones.") || key.starts_with("studio.link_");
    // Phantom power can harm some microphones. A "Snapshot" of the room's
    // noise may be taken again just by picking that style. Driverless mode
    // makes whatever is on a Studio's second port lose its sound, and
    // no-driver mode makes a Mic show up afresh on the computer.
    if NOT_SENT.contains(&key) {
        return None;
    }
    let to = match spec.kind {
        SpecKind::Float { min, max, step, .. } => {
            let by = if step > 0.0 { step } else { (max - min) / 100.0 };
            let down = now - by;
            if down >= min {
                down
            } else if ears && !key.ends_with(".freq") && !key.ends_with(".q") {
                return None; // already as quiet as it goes: never louder
            } else {
                now + by
            }
        }
        // Switches that feed the headphones can change how loud they are.
        _ if ears => return None,
        SpecKind::Bool => 1.0 - now,
        SpecKind::Choice(o) => (now + 1.0) % o.len() as f64,
        SpecKind::Color => ((now as u32) ^ 0x0010_1010) as f64,
    };
    let to = spec.validate(to).ok()?;
    let quieter_only = ears && !key.ends_with(".freq") && !key.ends_with(".q") && key != "headphones.balance";
    ((to - now).abs() > 1e-6 && !(quieter_only && to > now)).then_some(to)
}

/// Send one change and say what the device holds afterwards.
fn send(d: &dyn BeacnAudioDevice, c: &Change) -> Result<Value, BeacnError> {
    let _scope = beacn_lib::guard::allow_settings();
    let reply = d.handle_message(c.message).wait()?;
    Ok(beacn_model::path_and_value(&reply).filter(|(p, _)| *p == c.path).map(|(_, v)| v).unwrap_or(Value::Null))
}

/// How many steps `run` will report, about.
pub fn steps(kind: DeviceKind, v: beacn_lib::version::VersionNumber, try_settings: bool) -> usize {
    let paths = beacn_model::fetch_paths(kind, v).len();
    paths * 2 + if try_settings { paths + beacn_model::entries(kind, v).len() } else { 0 }
}

/// Check one open device. `before` gets every setting as it was, just before
/// the first change; returning false means they couldn't be kept safe, and
/// then nothing is changed. `progress` gets a number from 0 to 1.
pub fn run(
    d: &dyn BeacnAudioDevice,
    kind: DeviceKind,
    try_settings: bool,
    before: &mut dyn FnMut(&DeviceSettings) -> bool,
    stop: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f64),
) -> Report {
    let v = d.get_version();
    let mut r = Report { kind, firmware: v.to_string(), tried: try_settings, lines: vec![], left_off: false, stopped: false };
    let all = steps(kind, v, try_settings).max(1);
    let mut done = 0;
    let mut tick = || {
        done += 1;
        progress((done as f64 / all as f64).min(1.0));
    };

    // Part 1: looking only.
    let started = Instant::now();
    let (first, missing, halt) = read_all(d, kind, stop, &mut tick);
    let took = started.elapsed();
    let asked = first.values.len() + missing.len();
    if missing.is_empty() && halt.is_none() {
        r.lines.push((Mark::Good, format!("Read all {asked} settings in {:.1} seconds.", took.as_secs_f64())));
    } else if !missing.is_empty() {
        r.lines.push((Mark::Bad, format!("{} of {asked} settings gave no answer: {}.", missing.len(), some_of(&missing))));
    }
    if let Some(h) = halt {
        r.halted(h);
        return r;
    }
    let mut odd = vec![];
    for en in beacn_model::entries(kind, v) {
        let Some(spec) = spec_for(kind, en.key) else { continue };
        if let Some(x) = first.read(en.key)
            && spec.validate(x).is_err()
        {
            odd.push(format!("{} = {x}", en.key));
        }
    }
    if odd.is_empty() {
        r.lines.push((Mark::Good, "Every value is inside the range Lantern expects.".into()));
    } else {
        r.lines.push((Mark::Bad, format!("Values outside the range Lantern expects: {}.", some_of(&odd))));
    }
    r.lines.push((
        Mark::Note,
        if beacn_model::has_ear_eq(v) { "Headphone EQ: nine bands for each ear." } else { "Headphone EQ: bass, mids and treble (older firmware)." }.into(),
    ));

    let (second, _, halt) = read_all(d, kind, stop, &mut tick);
    if let Some(h) = halt {
        r.halted(h);
        return r;
    }
    let changed = differ(&first, &second);
    if changed.is_empty() {
        r.lines.push((Mark::Good, "A second read gave the same answers.".into()));
    } else {
        let names: Vec<String> = changed.iter().map(|(p, (a, b))| format!("{p} {a} then {b}")).collect();
        r.lines.push((Mark::Bad, format!("A second read gave different answers: {}.", some_of(&names))));
    }
    if !try_settings {
        return r;
    }

    // Part 2: trying each setting. What was read last is what goes back.
    // How much of the mic is heard has to be known, to turn it down first.
    if second.read(QUIET.0).is_none() {
        r.lines.push((Mark::Bad, "\"Hear your mic\" couldn't be read, so nothing was changed.".into()));
        return r;
    }
    if !before(&second) {
        r.lines.push((Mark::Bad, "Your settings couldn't be saved first, so nothing was changed.".into()));
        return r;
    }
    let start = second;
    let entries = beacn_model::entries(kind, v);
    // The voice settings can make your own voice louder in the headphones,
    // so what's heard of the mic there is turned right down first. It comes
    // back at the end, gently, with everything else.
    if start.read(QUIET.0).is_some_and(|x| x > QUIET.1) {
        let down = beacn_model::checked_change(&start, QUIET.0, QUIET.1).ok().map(|c| send(d, &c));
        let quiet = matches!(&down, Some(Ok(v)) if v.as_f64().is_some_and(|x| x <= QUIET.1 + 1.0));
        if !quiet {
            r.lines.push((Mark::Bad, "\"Hear your mic\" couldn't be turned down first, so no other setting was tried.".into()));
            finish(d, &start, &mut r, &mut tick);
            return r;
        }
        r.lines.push((Mark::Note, "\"Hear your mic\" was turned down during the check.".into()));
    }
    let (mut kept, mut moved, mut by_ear) = (0, 0, vec![]);
    let (mut refused, mut wrong): (Vec<String>, Vec<String>) = (vec![], vec![]);
    let mut slowest = Duration::ZERO;
    let mut in_a_row = 0;
    let mut halt = None;
    for en in &entries {
        if stop() {
            halt = Some(Halt::Stopped);
            break;
        }
        tick();
        let (Some(spec), Some(now)) = (spec_for(kind, en.key), start.read(en.key)) else { continue };
        if en.key == QUIET.0 {
            continue;
        }
        // Even sending the same noise removal style may take a new sample
        // of the room.
        if NOT_SENT.contains(&en.key) {
            by_ear.push(en.key.to_string());
            continue;
        }
        let Some(back) = beacn_model::put_back_change(&start, en.key) else {
            refused.push(format!("{} (Lantern wouldn't send it)", en.key));
            continue;
        };
        let Some(was) = start.values.get(&back.path) else { continue };
        // The value it already has.
        let t = Instant::now();
        match send(d, &back) {
            Ok(got) if same(&got, was) => {
                kept += 1;
                in_a_row = 0;
            }
            Ok(got) => wrong.push(format!("{} sent {was}, now {got}", en.key)),
            Err(e) if is_gone(&e) => {
                halt = Some(Halt::Unplugged);
                break;
            }
            Err(_) => {
                refused.push(en.key.to_string());
                in_a_row += 1;
                if in_a_row >= GIVE_UP {
                    halt = Some(Halt::NotAnswering);
                    break;
                }
                continue;
            }
        }
        slowest = slowest.max(t.elapsed());
        // One small step and straight back.
        let Some(to) = nudge(spec, now) else {
            by_ear.push(en.key.to_string());
            continue;
        };
        let Ok(step) = beacn_model::checked_change(&start, en.key, to) else {
            refused.push(format!("{} to {to} (Lantern wouldn't send it)", en.key));
            continue;
        };
        let went = send(d, &step);
        let returned = send(d, &back);
        match (went, returned) {
            (Ok(got), Ok(again)) => {
                let ok = beacn_model::to_app(en.conv, &got).is_some_and(|x| (x - to).abs() <= 1e-2 * to.abs().max(1.0));
                if !ok {
                    wrong.push(format!("{} asked for {to}, got {got}", en.key));
                }
                if !same(&again, was) {
                    wrong.push(format!("{} put back to {was}, got {again}", en.key));
                }
                if ok && same(&again, was) {
                    moved += 1;
                }
            }
            (a, b) => {
                if [a.as_ref().err(), b.as_ref().err()].into_iter().flatten().any(is_gone) {
                    halt = Some(Halt::Unplugged);
                    break;
                }
                refused.push(en.key.to_string());
            }
        }
    }
    r.lines.push((
        if kept > 0 { Mark::Good } else { Mark::Bad },
        format!("{kept} settings took a change; {moved} of them were moved one small step and put back."),
    ));
    if !refused.is_empty() {
        r.lines.push((Mark::Bad, format!("Not taken: {}.", some_of(&refused))));
    }
    if !wrong.is_empty() {
        r.lines.push((Mark::Bad, format!("Came back different: {}.", some_of(&wrong))));
    }
    if !by_ear.is_empty() {
        r.lines.push((Mark::Note, format!("Left for you to try by ear: {}.", some_of(&by_ear))));
    }
    r.lines.push((Mark::Note, format!("Slowest answer: {} ms.", slowest.as_millis())));
    if let Some(h) = halt {
        r.halted(h);
    }
    finish(d, &start, &mut r, &mut tick);
    r
}

/// What's heard of the mic in the headphones, and off.
const QUIET: (&str, f64) = ("headphones.monitor", -100.0);

/// Everything as it was? This runs however the check ended, even after Stop
/// or when the device stopped answering for a moment.
fn finish(d: &dyn BeacnAudioDevice, start: &DeviceSettings, r: &mut Report, tick: &mut dyn FnMut()) {
    let left = put_back(d, start, tick);
    if left.is_empty() {
        r.lines.push((Mark::Good, BACK.into()));
        return;
    }
    r.left_off = true;
    r.lines.push((Mark::Bad, format!("Still different from before: {}.", some_of(&left))));
    r.lines.push((Mark::Bad, "Unplug the device, wait a few seconds and plug it back in. Lantern then puts your settings back.".into()));
}

/// The line that says all went back.
pub const BACK: &str = "Every setting is back as it was.";

/// Put every setting back to what `want` holds, reading everything first and
/// sending only what differs. Returns what still differs afterwards.
/// Headphone volume that would go up by a lot goes back in small steps.
pub fn put_back(d: &dyn BeacnAudioDevice, want: &DeviceSettings, tick: &mut dyn FnMut()) -> Vec<String> {
    let kind = want.kind;
    let never = || false;
    let (now, _, halt) = read_all(d, kind, &never, tick);
    if let Some(h) = halt {
        return vec![h.text().trim_end_matches('.').to_string()];
    }
    let off = differ(want, &now);
    if off.is_empty() {
        return vec![];
    }
    // Volumes last: by then nothing else can make them louder.
    let mut off: Vec<_> = off.into_iter().collect();
    off.sort_by_key(|(p, _)| p.ends_with("HeadphoneLevel") || p.ends_with("MicMonitor") || p.ends_with("StudioMonitorLink1Volume"));
    for (path, (was, is)) in &off {
        let Some(c) = beacn_model::put_back_path(want, path) else { continue };
        if crate::hub::RISES.contains(&c.key.as_str()) {
            // A level that wasn't read is asked for again. Without it the
            // volume stays as it is: going back could be a loud jump.
            let Some(from) = is.as_f64().or_else(|| level_now(d, path)) else { continue };
            let Some(to) = was.as_f64() else { continue };
            let mut x = from;
            let mut fine = true;
            while fine && to - x > crate::hub::RAMP_STEP_DB {
                x += crate::hub::RAMP_STEP_DB;
                fine = beacn_model::checked_change(want, &c.key, x).is_ok_and(|step| send(d, &step).is_ok());
                std::thread::sleep(Duration::from_millis(40));
            }
            if !fine {
                continue; // never the rest in one jump
            }
        }
        if let Err(e) = send(d, &c) {
            log::warn!("couldn't put {path} back: {e}");
        }
    }
    let (now, _, halt) = read_all(d, kind, &never, &mut || {});
    if let Some(h) = halt {
        return vec![h.text().trim_end_matches('.').to_string()];
    }
    differ(want, &now).into_iter().map(|(p, (a, b))| format!("{p} was {a}, is {b}")).collect()
}

/// Ask a few times for one level.
fn level_now(d: &dyn BeacnAudioDevice, path: &str) -> Option<f64> {
    (0..3).find_map(|_| {
        let reply = d.handle_message(beacn_model::getter(path)?).wait().ok()?;
        beacn_model::path_and_value(&reply).filter(|(p, _)| p == path)?.1.as_f64()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb_backend::{parse_sim_list, tests::sim_turn};
    use beacn_lib::manager::DeviceType;
    use beacn_lib::sim;

    fn open(spec: &str) -> (sim::SimDevice, Box<dyn BeacnAudioDevice>, DeviceKind) {
        let bus = sim::install();
        let spec = parse_sim_list(spec).remove(0);
        let t = spec.kind;
        let s = bus.plug(spec);
        let loc = if t == DeviceType::BeacnMic { beacn_lib::manager::get_beacn_mic_devices().wait() } else { beacn_lib::manager::get_beacn_studio_devices().wait() }.remove(0);
        (s, beacn_lib::audio::open_audio_device(loc).wait().unwrap(), crate::usb_backend::kind_of(t))
    }

    fn now(d: &dyn BeacnAudioDevice, kind: DeviceKind) -> DeviceSettings {
        read_all(d, kind, &|| false, &mut || {}).0
    }

    #[test]
    fn looking_changes_nothing_and_keeps_the_serial_out() {
        let _t = sim_turn();
        for spec in ["mic", "mic:old", "studio"] {
            let (s, d, kind) = open(spec);
            let was = now(&*d, kind);
            let mut asked = 0;
            let r = run(&*d, kind, false, &mut |_| { asked += 1; true }, &|| false, &mut |_| {});
            assert!(r.good(), "{spec}: {}", r.text());
            assert_eq!(asked, 0, "nothing to keep when nothing changes");
            assert_eq!(now(&*d, kind), was);
            assert!(!r.text().contains(&s.serial()), "{}", r.text());
            assert!(r.summary().contains("Nothing on it was changed"));
        }
        sim::uninstall();
    }

    #[test]
    fn trying_puts_every_setting_back() {
        let _t = sim_turn();
        for spec in ["mic", "mic:old", "studio"] {
            let (_s, d, kind) = open(spec);
            let was = now(&*d, kind);
            let mut last = 0.0;
            let r = run(&*d, kind, true, &mut |b| *b == was, &|| false, &mut |p| { assert!(p >= last && p <= 1.0); last = p; });
            assert!(r.good(), "{spec}: {}", r.text());
            assert!(last > 0.99, "{spec}: the bar ends full, not at {last}");
            assert_eq!(now(&*d, kind), was, "{spec}");
        }
        sim::uninstall();
    }

    #[test]
    fn a_device_that_ignores_changes_is_reported() {
        let _t = sim_turn();
        let (_s, d, kind) = open("mic:nochange");
        let was = now(&*d, kind);
        let r = run(&*d, kind, true, &mut |_| true, &|| false, &mut |_| {});
        assert!(!r.good() && r.text().contains("couldn't be turned down first"), "{}", r.text());
        assert_eq!(now(&*d, kind), was);
        sim::uninstall();
    }

    #[test]
    fn nothing_changes_when_the_settings_cant_be_kept_first() {
        let _t = sim_turn();
        let (_s, d, kind) = open("mic");
        let was = now(&*d, kind);
        let r = run(&*d, kind, true, &mut |_| false, &|| false, &mut |_| {});
        assert!(!r.good() && r.text().contains("nothing was changed"), "{}", r.text());
        assert_eq!(now(&*d, kind), was);
        sim::uninstall();
    }

    #[test]
    fn stopping_part_way_still_puts_everything_back() {
        let _t = sim_turn();
        let (_s, d, kind) = open("mic");
        let was = now(&*d, kind);
        for after in [0.1, 0.4, 0.6, 0.7] {
            let at = std::cell::Cell::new(0.0);
            let r = run(&*d, kind, true, &mut |_| true, &|| at.get() > after, &mut |p| at.set(p));
            assert!(r.text().contains("You stopped the check."), "{}", r.text());
            assert!(!r.good() && r.summary().contains("before it was done"), "{}", r.summary());
            assert_eq!(now(&*d, kind), was);
        }
        sim::uninstall();
    }

    /// While anything that shapes the voice is tried, the voice isn't heard
    /// in the headphones, and it comes back a little at a time.
    #[test]
    fn your_own_voice_is_turned_down_while_settings_are_tried() {
        let _t = sim_turn();
        let (s, d, kind) = open("mic");
        let want = now(&*d, kind);
        send(&*d, &beacn_model::checked_change(&want, "headphones.monitor", 0.0).unwrap()).unwrap();
        let was = now(&*d, kind);
        let from = s.sent().len();
        let r = run(&*d, kind, true, &mut |_| true, &|| false, &mut |_| {});
        assert!(r.good(), "{}", r.text());
        assert_eq!(now(&*d, kind), was);
        let key = beacn_model::checked_change(&was, "headphones.monitor", 0.0).unwrap().message.to_beacn_key(was.firmware);
        let sent = s.sent();
        let sets: Vec<&Vec<u8>> = sent[from..].iter().filter(|p| p.len() == 8 && p[3] == 0xa4).collect();
        let level = |p: &[u8]| f32::from_le_bytes([p[4], p[5], p[6], p[7]]);
        assert!(sets[0][..3] == key && level(sets[0]) <= -100.0, "turned down before anything else: {:02x?}", sets[0]);
        let ups: Vec<f32> = sets.iter().filter(|p| p[..3] == key).map(|p| level(p)).collect();
        assert!(ups.windows(2).all(|w| w[1] - w[0] <= 3.01), "{ups:?}");
        let first_up = sets.iter().position(|p| p[..3] == key && level(p) > -100.0).unwrap();
        assert!(sets[first_up..].iter().all(|p| p[..3] == key), "nothing else changes while it comes back");
        sim::uninstall();
    }

    #[test]
    fn unplugging_part_way_is_said_plainly() {
        let _t = sim_turn();
        let (s, d, kind) = open("mic");
        let r = run(&*d, kind, true, &mut |_| { s.unplug(); true }, &|| false, &mut |_| {});
        assert!(!r.good() && r.text().contains("unplugged during the check"), "{}", r.text());
        assert!(r.left_off);
        sim::uninstall();
    }

    #[test]
    fn a_silent_device_doesnt_take_forever() {
        let _t = sim_turn();
        let (_s, d, kind) = open("mic:noreads");
        let r = run(&*d, kind, true, &mut |_| true, &|| false, &mut |_| {});
        assert!(!r.good() && r.text().contains("stopped answering"), "{}", r.text());
        sim::uninstall();
    }

    /// The rule that matters most: a check never makes headphones louder and
    /// never touches phantom power, whatever the setting is at.
    #[test]
    fn headphones_are_never_made_louder() {
        for kind in [DeviceKind::Mic, DeviceKind::Studio] {
            for spec in crate::schema::specs_for(kind) {
                let values: Vec<f64> = match spec.kind {
                    SpecKind::Float { min, max, .. } => vec![min, spec.default, (min + max) / 2.0, max],
                    SpecKind::Bool => vec![0.0, 1.0],
                    SpecKind::Choice(o) => (0..o.len()).map(|i| i as f64).collect(),
                    SpecKind::Color => vec![0.0, 16_777_215.0],
                };
                for v in values {
                    let Some(to) = nudge(spec, v) else { continue };
                    assert!(spec.validate(to).is_ok(), "{} {v} -> {to}", spec.key);
                    assert!(!NOT_SENT.contains(&spec.key) && spec.key != "studio.link_monitor", "{}", spec.key);
                    if spec.key.starts_with("headphones.") {
                        assert!(matches!(spec.kind, SpecKind::Float { .. }), "{}", spec.key);
                        let shape = spec.key.ends_with(".freq") || spec.key.ends_with(".q") || spec.key == "headphones.balance";
                        assert!(to < v || shape, "{} {v} -> {to}", spec.key);
                    }
                }
            }
        }
    }

    #[test]
    fn a_cut_short_check_can_be_undone_and_volume_rises_gently() {
        let _t = sim_turn();
        let (_s, d, kind) = open("mic");
        let want = now(&*d, kind);
        for (key, x) in [("headphones.level", -60.0), ("mic.gain", 7.0), ("light.color1", 255.0)] {
            send(&*d, &beacn_model::checked_change(&want, key, x).unwrap()).unwrap();
        }
        assert!(!differ(&want, &now(&*d, kind)).is_empty());
        assert_eq!(put_back(&*d, &want, &mut || {}), Vec::<String>::new());
        assert_eq!(now(&*d, kind), want);
        sim::uninstall();
    }
}

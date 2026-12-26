// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Sound levels for the meters (stage 6), from cpp/pw_meters.cpp.
//!
//! Each meter listens to one PipeWire node: a channel or mix (a sink's
//! monitor) or a mic. Nothing here changes the sound; the listeners are
//! passive (all but one of a mic that's in use anyway) and only run while a
//! window that shows meters is open.

use std::ffi::{CString, c_char, c_void};

unsafe extern "C" {
    fn lantern_meters_new() -> *mut c_void;
    fn lantern_meters_set(handle: *mut c_void, count: usize, names: *const *const c_char, capture_sink: *const u8) -> i32;
    fn lantern_meters_read(handle: *mut c_void, out: *mut f32, count: usize);
    fn lantern_meters_free(handle: *mut c_void);
}

/// What one meter listens to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Target {
    /// A PipeWire node name, or a node's serial (only digits: an app's sound);
    /// empty for no meter.
    pub node: String,
    /// The node is an output (listen to what plays into it), not a mic.
    pub sink: bool,
    /// A mic that's awake anyway (Lantern Audio's channels listen to it): the
    /// meter counts as a listener too. A passive one could stay asleep there
    /// for good after the sound was restarted, on a mic that goes to sleep.
    pub awake: bool,
}

/// The meters' listeners. Use from one thread only.
pub struct Meters {
    handle: *mut c_void,
    count: usize,
}

impl Meters {
    /// None if PipeWire isn't there (or the app was built without it).
    pub fn new() -> Option<Self> {
        // SAFETY: no arguments; returns null or a handle we own.
        let handle = unsafe { lantern_meters_new() };
        (!handle.is_null()).then_some(Meters { handle, count: 0 })
    }

    pub fn set(&mut self, targets: &[Target]) {
        // A name with a NUL in it can't be a node name: no meter there.
        let names: Vec<CString> = targets.iter().map(|t| CString::new(t.node.as_str()).unwrap_or_default()).collect();
        let ptrs: Vec<*const c_char> = names.iter().map(|n| n.as_ptr()).collect();
        let sinks: Vec<u8> = targets.iter().map(|t| if t.sink { 1 } else if t.awake { 2 } else { 0 }).collect();
        // SAFETY: the handle is ours; the arrays hold `targets.len()` items
        // and outlive the call (the C side copies the names).
        unsafe { lantern_meters_set(self.handle, targets.len(), ptrs.as_ptr(), sinks.as_ptr()) };
        self.count = targets.len();
    }

    /// The loudest sample each meter heard since the last call (0 to 4), or
    /// -1 for one with no node or not listening to it (yet), and a mic that's
    /// asleep: none of those is silence.
    /// Those are opened again here when they wait too long.
    pub fn read(&mut self) -> Vec<f32> {
        let mut out = vec![0.0; self.count];
        // SAFETY: the handle is ours; `out` has room for `count` floats.
        unsafe { lantern_meters_read(self.handle, out.as_mut_ptr(), out.len()) };
        out
    }
}

impl Drop for Meters {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and isn't used again.
        unsafe { lantern_meters_free(self.handle) };
    }
}

/// A peak (1.0 = full scale) as a meter position: -60 dB at the bottom,
/// 0 dB at the top. -1 (not listening yet) stays -1.
pub fn position(peak: f32) -> f32 {
    if peak == -1.0 {
        return -1.0;
    }
    if !peak.is_finite() || peak <= 0.001 {
        return 0.0;
    }
    ((20.0 * peak.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_become_meter_positions() {
        assert_eq!(position(0.0), 0.0);
        assert_eq!(position(f32::NAN), 0.0);
        assert_eq!(position(-0.5), 0.0);
        assert_eq!(position(-1.0), -1.0, "not listening yet isn't silence");
        assert!((position(1.0) - 1.0).abs() < 1e-6);
        assert!((position(4.0) - 1.0).abs() < 1e-6);
        assert!((position(0.1) - 2.0 / 3.0).abs() < 1e-4, "-20 dB is two thirds up");
        assert!((position(0.001)).abs() < 1e-6, "-60 dB is the bottom");
    }

    /// Run by tests/pipewire_check.sh inside a private PipeWire, with a
    /// tone playing into the Chat channel.
    #[test]
    #[ignore]
    fn live_meters_on_a_real_pipewire() {
        let mut m = Meters::new().expect("PipeWire should be there");
        let t = |n: &str| Target { node: n.into(), sink: true, awake: false };
        m.set(&[t("lantern_audio.channel.chat"), t("lantern_audio.channel.music"), t("no.such.node")]);
        let mut heard = [0.0f32; 3];
        for round in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            for (h, v) in heard.iter_mut().zip(m.read()) {
                *h = h.max(v);
            }
            if round == 20 {
                // Asking again for the same nodes keeps them going.
                m.set(&[t("lantern_audio.channel.chat"), t("lantern_audio.channel.music"), t("no.such.node")]);
            }
        }
        println!("METERS heard {heard:?}");
        assert!(heard[0] > 0.2, "the tone in Chat shows on Chat's meter");
        assert!(heard[1] < 0.01, "Music's meter stays still");
        assert_eq!(heard[2], 0.0, "a missing node gives a still meter");
        assert_eq!(m.read()[2], -1.0, "and it says it isn't listening");
        // Fewer meters, then none, then gone.
        m.set(&[t("lantern_audio.channel.chat")]);
        assert_eq!(m.read().len(), 1);
        m.set(&[]);
        drop(m);
        println!("METERS PASSED");
    }

    /// Run by tests/pipewire_check.sh with a tone playing into Chat: going
    /// to another page and back closes and opens every meter, and they must
    /// all be moving again within about a second, every time.
    #[test]
    #[ignore]
    fn live_meters_come_back_after_a_page_change() {
        use std::time::{Duration, Instant};
        let sink = |n: &str| Target { node: n.into(), sink: true, awake: false };
        let mic = |n: &str, awake| Target { node: n.into(), sink: false, awake };
        let mut all = vec![sink("lantern_audio.mix.you"), mic("pretend_mic", true)];
        all.extend(["chat", "music", "browser", "game", "system", "extra1", "extra2"].map(|c| sink(&format!("lantern_audio.channel.{c}"))));
        all.push(mic("lantern_audio.mic.stream", false));
        let mut slowest = Duration::ZERO;
        for round in 0..20u64 {
            let mut m = Meters::new().expect("PipeWire should be there");
            m.set(&all);
            let from = Instant::now();
            let mut seen = vec![-1.0f32; all.len()];
            // Main Out, Chat and the Stream mix carry the tone (quieter in the
            // two mixes, as the check before this one leaves Chat turned down).
            let up = |s: &[f32]| s.iter().all(|v| *v >= 0.0) && [0, 2, 9].iter().all(|i| s[*i] > 0.02);
            while !up(&seen) && from.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(33));
                for (s, v) in seen.iter_mut().zip(m.read()) {
                    *s = s.max(v);
                }
            }
            println!("PAGES round {round}: {} ms, {seen:?}", from.elapsed().as_millis());
            slowest = slowest.max(from.elapsed());
            // (Some rounds close them before they've all begun.)
            drop(m);
            if round % 3 == 0 {
                let mut m = Meters::new().expect("PipeWire should be there");
                m.set(&all);
                std::thread::sleep(Duration::from_millis(round * 10));
            }
        }
        assert!(slowest < Duration::from_millis(3000), "PAGES: the slowest took {slowest:?}");
        println!("PAGES PASSED");
    }

    /// Run by tests/pipewire_check.sh with a tone playing into Chat and
    /// nothing in Music. A meter of Music that's also fed from Chat (as when
    /// WirePlumber joins it to another device) shows nothing and says it
    /// isn't listening, then opens itself again. One opened before its node
    /// is there finds it by itself, with nobody aiming the meters again.
    #[test]
    #[ignore]
    fn live_meters_show_only_their_own_node() {
        use std::time::{Duration, Instant};
        let sink = |n: &str| Target { node: n.into(), sink: true, awake: false };
        let pw_link = |args: &[&str]| std::process::Command::new("pw-link").args(args).stderr(std::process::Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        // Until `ok`, or for `ms`: (did it, the loudest it showed meanwhile).
        let watch = |m: &mut Meters, ms: u64, ok: &dyn Fn(f32) -> bool| {
            let (from, mut most) = (Instant::now(), -1.0f32);
            while from.elapsed() < Duration::from_millis(ms) {
                std::thread::sleep(Duration::from_millis(30));
                let v = m.read()[0];
                if ok(v) {
                    return (true, most);
                }
                most = most.max(v);
            }
            (false, most)
        };
        let mut m = Meters::new().expect("PipeWire should be there");
        m.set(&[sink("lantern_audio.channel.music")]);
        let (on, _) = watch(&mut m, 8000, &|v| v >= 0.0);
        assert!(on, "OWNMETER: Music's meter should start listening");
        // The meter's own port, by its node name (the only meter there is).
        let port = pw_link(&["-i"]).unwrap_or_default().lines().find(|l| l.starts_with("lantern_audio.meter:")).map(String::from).expect("OWNMETER: the meter's input");
        let made = (0..50).any(|_| pw_link(&["lantern_audio.channel.chat:monitor_FL", &port]).is_some() || { std::thread::sleep(Duration::from_millis(100)); false });
        assert!(made, "OWNMETER: couldn't make the extra link");
        let (noticed, _) = watch(&mut m, 2000, &|v| v < 0.0);
        // Longer than a meter waits: a new stream, without the extra link.
        let (back, most) = watch(&mut m, 8000, &|v| v >= 0.0);
        println!("OWNMETER with Chat linked in: noticed {noticed}, back by itself {back}, loudest {most}");
        assert!(noticed && back && most < 0.01, "OWNMETER: Chat's tone must not show on Music's meter");
        let (loud, _) = watch(&mut m, 1000, &|v| v > 0.01);
        assert!(!loud, "OWNMETER: and not after either");
        // A mic that turns up after its meter was opened.
        m.set(&[Target { node: "lantern_audio.link.late".into(), sink: false, awake: false }]);
        let (early, _) = watch(&mut m, 1000, &|v| v >= 0.0);
        assert!(!early, "OWNMETER: a mic that isn't there is never silence");
        let mut mic = crate::link_audio::LinkSource::new("lantern_audio.link.late", "Lantern Audio test").expect("a pretend mic");
        let (stop, playing) = (std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)), Instant::now());
        let halt = stop.clone();
        let feeder = std::thread::spawn(move || {
            // The meter alone never wakes a device, so something else has to
            // be listening too, as an app would.
            let open = || crate::link_audio::Capture::named("lantern_audio.link.late", false, ("lantern_audio.test_late", "Lantern Audio test")).expect("a capture of it");
            let mut app = open();
            while !halt.load(std::sync::atomic::Ordering::Relaxed) {
                if mic.queued() < 9600 {
                    // Ten waves of 500 Hz.
                    let wave: Vec<i16> = (0..960).map(|i| (12000.0 * (std::f64::consts::TAU * f64::from(i) / 96.0).sin()) as i16).flat_map(|v| [v; 2]).collect();
                    mic.push(&wave);
                }
                while app.take_block().is_some() {}
                if !app.alive() {
                    app = open();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let (heard, _) = watch(&mut m, 12_000, &|v| v > 0.2);
        println!("OWNMETER a mic that came later: heard {heard} after {} ms", playing.elapsed().as_millis());
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = feeder.join();
        assert!(heard, "OWNMETER: the meter should find its mic by itself");
        println!("OWNMETER PASSED");
    }

    #[test]
    fn odd_names_and_no_pipewire_are_safe() {
        // Without a PipeWire to talk to this is None; with one, odd names
        // simply give no meter.
        if let Some(mut m) = Meters::new() {
            m.set(&[Target { node: "has\0nul".into(), sink: true, awake: false }, Target::default()]);
            assert_eq!(m.read().len(), 2);
            m.set(&[]);
            assert!(m.read().is_empty());
        }
    }

    /// Run by tests/pipewire_check.sh with a tone playing into Chat. A dozen
    /// apps play into Game, and eight of them get a meter of their own, which
    /// open and close again and again: the tone must come through without a
    /// single gap, each meter must hear its own app, and an app moved to a
    /// channel kept out of the desktop's sight must play there.
    #[test]
    #[ignore]
    fn live_a_meter_for_each_of_many_apps() {
        use std::process::{Child, Command, Stdio};
        use std::time::{Duration, Instant};
        // Hz and loudness of each app: one in three is silent.
        let dir = std::env::temp_dir();
        let mut apps: Vec<(String, f32, Child)> = Vec::new();
        for i in 0..12u32 {
            let loud: f32 = if i % 3 == 2 { 0.0 } else { 0.05 + 0.03 * i as f32 };
            let wav = dir.join(format!("lantern-app{i}-{}.wav", std::process::id()));
            let data: Vec<u8> = (0..48_000 * 70).flat_map(|n| ((f64::from(loud) * 32767.0 * (std::f64::consts::TAU * f64::from(n) * f64::from(200 + 50 * i) / 48000.0).sin()) as i16).to_le_bytes()).collect();
            let mut f = b"RIFF".to_vec();
            f.extend((36 + data.len() as u32).to_le_bytes());
            f.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data");
            f.extend((data.len() as u32).to_le_bytes());
            f.extend(data);
            std::fs::write(&wav, f).unwrap();
            let name = format!("bars{i}");
            let child = Command::new("pw-play").args(["--target", "lantern_audio.channel.game", "-P", &format!("{{ application.name = \"{name}\" node.name = \"{name}\" }}")]).arg(&wav).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("pw-play");
            apps.push((name, loud, child));
        }
        // How deep the quietest 5 ms of the tone went, and how often it broke.
        let mut chat = crate::link_audio::Capture::new("lantern_audio.channel.chat", true).expect("a capture of Chat");
        let mut listen = |secs: u64, step: &mut dyn FnMut(Duration)| {
            while chat.take_block().is_some() {}
            let (from, mut blocks, mut gaps, mut usual) = (Instant::now(), 0u32, 0u32, 0.0f32);
            while from.elapsed() < Duration::from_secs(secs) {
                while let Some(b) = chat.take_block() {
                    let peak = b.iter().map(|v| f32::from(*v).abs()).fold(0.0, f32::max);
                    usual = usual.max(peak);
                    blocks += 1;
                    gaps += u32::from(peak < usual * 0.7);
                }
                step(from.elapsed());
                std::thread::sleep(Duration::from_millis(15));
            }
            (blocks, gaps, usual)
        };
        let _ = listen(3, &mut |_| ());
        let plain = listen(8, &mut |_| ());
        let dump = Command::new("pw-dump").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let all: serde_json::Value = serde_json::from_str(&dump).unwrap_or_default();
        let node = |name: &str| all.as_array().and_then(|a| a.iter().find(|o| o["info"]["props"]["node.name"] == name)).map(|o| (o["id"].as_u64().unwrap_or(0), o["info"]["props"]["object.serial"].as_u64().unwrap_or(0)));
        let aims: Vec<Target> = apps[..8].iter().map(|(n, ..)| Target { node: node(n).expect("the app is there").1.to_string(), sink: false, awake: false }).collect();
        let mut m = Meters::new().expect("PipeWire should be there");
        let mut heard = [0.0f32; 8];
        let mut open = false;
        let with = listen(24, &mut |t| {
            // Two seconds open, one closed, as when somebody changes pages.
            let want = t.as_millis() % 3000 < 2000;
            if want != open {
                open = want;
                m.set(if want { &aims } else { &[] });
            }
            for (h, v) in heard.iter_mut().zip(m.read()) {
                *h = h.max(v);
            }
        });
        println!("BARS without: {plain:?}, with: {with:?}, heard {heard:?}");
        // Moved to a channel that's out of sight (a mix is made the same way).
        let (id, _) = node("bars0").unwrap();
        let _ = Command::new("pw-metadata").args([&id.to_string(), "target.object", "lantern_audio.mix.rec3", "Spa:String"]).output();
        std::thread::sleep(Duration::from_secs(2));
        let links = Command::new("pw-link").arg("-l").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let moved = links.split("\nbars0:").skip(1).any(|l| l.lines().skip(1).take_while(|l| l.starts_with(' ')).any(|l| l.contains("lantern_audio.mix.rec3")));
        for (_, _, c) in &mut apps {
            let _ = c.kill();
            let _ = c.wait();
        }
        for i in 0..12 {
            let _ = std::fs::remove_file(dir.join(format!("lantern-app{i}-{}.wav", std::process::id())));
        }
        assert!(plain.0 > 1000 && plain.2 > 1000.0, "BARS: the tone should be there to begin with");
        for (h, (name, loud, _)) in heard.iter().zip(&apps) {
            assert!((h - loud).abs() < 0.02, "BARS: {name} plays at {loud}, its meter says {h}");
        }
        assert!(with.1 <= plain.1, "BARS: gaps in the tone");
        assert!(moved, "BARS: the app should play into a channel that's out of sight");
        println!("BARS PASSED");
    }
}

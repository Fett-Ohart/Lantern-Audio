// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Video between two copies, with made-up pictures. The Lantern-Link repo
//! has the same tests for its app; these are the ones about what this app
//! does by itself: who may see what, and what ends it.
use super::*;
use lantern_video::live::Shot;

/// One of the two PCs, with all it needs to be started again.
struct Seat {
    name: &'static str,
    secret: [u8; 32],
    at: u16,
    other: u16,
    dir: PathBuf,
}

impl Seat {
    fn open(&self, video: VideoSystem, card_on: bool) -> Pc {
        let heard = Heard::default();
        let live = LinkLive::start_with(
            self.name,
            &format!("127.0.0.1:{}", self.at),
            NoiseLock::from_secret(&self.secret).unwrap(),
            vec![SocketAddr::from(([127, 0, 0, 1], self.other))],
            Some(self.dir.join("pcs.json")),
            fake(&heard),
            Start { video, card_on, ..Start::default() },
        )
        .unwrap();
        Pc { live, heard, port: self.at }
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Two paired PCs that both take part, and what each calls the other.
struct Pair {
    a: Pc,
    b: Pc,
    to_b: String,
    to_a: String,
    seat_a: Seat,
    _seat_b: Seat,
}

fn pair_with_video(tag: &str) -> Pair {
    let (pa, pb) = (free_port(), free_port());
    let seat = |name, at, other| {
        let dir = std::env::temp_dir().join(format!("lantern-live-video-{tag}-{at}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Seat { name, secret: *NoiseLock::generate().unwrap().secret(), at, other, dir }
    };
    let (seat_a, seat_b) = (seat("Gaming PC", pa, pb), seat("Stream PC", pb, pa));
    let (a, b) = (seat_a.open(crate::video::pretend(), true), seat_b.open(crate::video::pretend(), true));
    let (to_a, to_b) = pair(&a, &b);
    both_ready(&a, &b);
    Pair { a, b, to_b, to_a, seat_a, _seat_b: seat_b }
}

fn until(what: &str, secs: u64, cond: impl FnMut() -> bool) {
    assert!(wait_up_to(Duration::from_secs(secs), cond), "waited for {what}");
}

fn both_ready(a: &Pc, b: &Pc) {
    until("both to be able to show video", 20, || video(a)["can"] == true && video(b)["can"] == true);
    until("the list of screens", 5, || a.live.video_things()["ready"] == true && b.live.video_things()["ready"] == true);
}

/// What the page knows about video with the one PC in its list.
fn video(p: &Pc) -> Value {
    p.live.snapshot()["pcs"][0]["video"].clone()
}

fn note(p: &Pc) -> String {
    video(p)["note"].as_str().unwrap().to_string()
}

fn picture(p: &Pc, id: &str) -> Option<Arc<Shot>> {
    crate::link_live::picture(&p.live.watched(), id, 0)
}

/// Wait until `p` got this many new pictures from `id`; gives their size.
fn pictures(p: &Pc, id: &str, many: usize) -> (usize, usize) {
    let (mut last, mut got, mut size) = (0, 0, (0, 0));
    until("pictures", 20, || {
        if let Some(s) = crate::link_live::picture(&p.live.watched(), id, last) {
            assert_eq!(s.pixels.len(), s.w * s.h * 4);
            (last, size) = (s.n, (s.w, s.h));
            got += 1;
        }
        got >= many
    });
    size
}

impl Pair {
    /// `a` shows its camera, and `b` watches it.
    fn show(&self) {
        assert_eq!(self.a.live.video_start(&self.to_b, "camera", "c1"), "");
        until("the offer", 10, || video(&self.b)["offered"] == "camera");
        assert!(self.b.live.video_watch(&self.to_a, true));
        pictures(&self.b, &self.to_a, 3);
    }
    fn sent(&self) -> u64 {
        let id = LinkId(unhex::<16>(&self.to_b).unwrap());
        self.a.live.with(|s| s.link.video_stats(id).0.frames)
    }
}

#[test]
fn video_is_shown_only_when_both_people_choose_it() {
    let p = pair_with_video("choose");
    let (a, b) = (&p.a, &p.b);
    assert_eq!((video(a)["out"].as_str(), video(b)["offered"].as_str()), (Some(""), Some("")));
    assert!(!b.live.video_watch(&p.to_a, true), "there's nothing to watch yet");
    assert_eq!(a.live.video_start(&p.to_b, "camera", "c1"), "");
    until("the offer", 5, || video(b)["offered"] == "camera");
    // Shown there, but nobody pressed Watch: no picture leaves this PC.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(video(a)["out"], "waiting");
    assert_eq!(p.sent(), 0, "nothing is sent before Watch");
    assert!(b.live.video_watch(&p.to_a, true));
    assert_eq!(pictures(b, &p.to_a, 20), (640, 480));
    until("the page to say so", 5, || video(a)["out"] == "on" && video(a)["w"] == 640);
    // Not watched any more: sending stops, the offer stays.
    b.live.video_watch(&p.to_a, false);
    until("waiting again", 5, || video(a)["out"] == "waiting");
    assert!(picture(b, &p.to_a).is_none());
    let n = p.sent();
    std::thread::sleep(Duration::from_millis(300));
    assert!(p.sent() <= n + 1, "nothing more is sent");
    // Watched again, then the sender stops: watching ends by itself, and
    // something new doesn't bring it back unasked.
    b.live.video_watch(&p.to_a, true);
    pictures(b, &p.to_a, 5);
    assert!(a.live.video_stop(&p.to_b));
    assert_eq!(video(a)["out"], "");
    until("watching to end", 6, || video(b)["offered"] == "" && video(b)["watching"] == false);
    assert_eq!(a.live.video_start(&p.to_b, "screen", "s1"), "");
    until("the new offer", 5, || video(b)["offered"] == "screen");
    assert_eq!(video(b)["watching"], false);
}

#[test]
fn video_goes_both_ways_beside_the_sound() {
    let p = pair_with_video("both");
    let (a, b) = (&p.a, &p.b);
    b.live.set_way(&p.to_a, Way::Receive).unwrap();
    for (pc, id) in [(a, &p.to_b), (b, &p.to_a)] {
        assert_eq!(pc.live.video_start(id, "window", "w1"), "");
    }
    for (pc, id) in [(a, &p.to_b), (b, &p.to_a)] {
        until("the offer", 5, || video(pc)["offered"] == "window");
        assert!(pc.live.video_watch(id, true));
    }
    for (pc, id) in [(a, &p.to_b), (b, &p.to_a)] {
        // On a busy PC it may have been made smaller, never another shape.
        let (w, h) = pictures(pc, id, 15);
        assert!(w <= 1000 && h <= 700 && (w * 7).abs_diff(h * 10) <= 40, "{w} x {h}");
    }
    let before = b.heard.blocks.load(Ordering::Relaxed);
    until("the sound to keep coming", 5, || b.heard.blocks.load(Ordering::Relaxed) > before + 200);
}

#[test]
fn off_ends_the_video_whoever_presses_it() {
    let p = pair_with_video("off");
    let (a, b) = (&p.a, &p.b);
    let back = |pc: &Pc, id: &str, way| {
        pc.live.set_way(id, way).unwrap();
        both_ready(a, b);
        assert_eq!((video(a)["out"].as_str(), video(b)["watching"].as_bool()), (Some(""), Some(false)), "nothing starts again by itself");
    };
    p.show();
    a.live.set_way(&p.to_b, Way::Off).unwrap();
    until("the showing to end", 3, || video(a)["out"] == "");
    until("the watching to end", 3, || video(b)["watching"] == false && picture(b, &p.to_a).is_none());
    assert_ne!(a.live.video_start(&p.to_b, "camera", "c1"), "", "nothing is shown to a PC that's off");
    back(a, &p.to_b, Way::Send);
    p.show();
    b.live.set_way(&p.to_a, Way::Off).unwrap();
    until("the showing to end", 5, || video(a)["out"] == "");
    assert_ne!(note(a), "");
    back(b, &p.to_a, Way::Both);
}

#[test]
fn closing_or_removing_ends_the_watching_at_once() {
    let mut p = pair_with_video("bye");
    p.show();
    let Pair { a, b, to_a, to_b, seat_a, .. } = &mut p;
    // Lantern is closed on the PC that shows.
    drop(std::mem::replace(a, one("Nobody", None, "none.json")));
    until("the watching to end", 3, || b.live.watched().lock().unwrap().is_empty());
    // It opens again: known, and nothing is shown.
    *a = seat_a.open(crate::video::pretend(), true);
    both_ready(a, b);
    assert_eq!(video(a)["out"], "");
    let (to_a, to_b) = (to_a.clone(), to_b.clone());
    p.show();
    p.a.live.forget(&to_b).unwrap();
    p.a.live.with(|s| assert!(!s.video.live()));
    until("the other PC to stop watching", 6, || picture(&p.b, &to_a).is_none());
    assert_ne!(p.a.live.video_start(&to_b, "camera", "c1"), "");
}

#[test]
fn video_stays_off_after_sleep_or_a_long_break() {
    let p = pair_with_video("break");
    let (a, b) = (&p.a, &p.b);
    p.show();
    a.live.with(|s| s.video.slept -= 30_000_000);
    until("showing to stop", 5, || video(a)["out"] == "");
    assert!(note(a).contains("slept"), "{}", note(a));
    until("watching to stop", 8, || video(b)["watching"] == false);
    p.show();
    b.live.with(|s| s.video.slept -= 3_600_000_000);
    until("watching to stop", 5, || video(b)["watching"] == false);
    until("nothing to go out", 5, || video(a)["out"] == "waiting");
    assert!(b.live.video_watch(&p.to_a, true));
    assert_eq!(note(b), "", "watching again takes the note away");
    pictures(b, &p.to_a, 3);
    // Another person signs in on the PC that shows.
    a.live.with(|s| s.video.ask_front = || false);
    until("it to stop", 5, || video(a)["out"] == "");
    assert!(note(a).contains("another person"), "{}", note(a));
}

#[test]
fn a_thing_that_is_gone_says_so() {
    let p = pair_with_video("gone");
    let a = &p.a;
    assert!(a.live.video_start(&p.to_b, "screen", "unplugged").contains("isn't there any more"));
    assert!(a.live.video_start(&p.to_b, "microfilm", "s1").contains("Pick a screen"));
    a.live.with(|s| s.video.fail_next("That camera is being used by another app."));
    assert_eq!(a.live.video_start(&p.to_b, "camera", "c1"), "");
    until("the reason", 5, || note(a) == "That camera is being used by another app.");
    assert_eq!((video(a)["out"].as_str(), video(&p.b)["offered"].as_str()), (Some(""), Some("")));
    a.live.video_stop(&p.to_b);
    assert_eq!(note(a), "");
}

/// A graphics card that can't do what it's asked.
struct BadCard;
impl lantern_video::card::Card for BadCard {
    fn packer(&self, _: usize, _: usize, _: u32, _: u32, _: bool) -> Result<Box<dyn lantern_video::Packer>, String> {
        Err("this card can't pack AV1".into())
    }
}

#[test]
fn a_restart_keeps_the_quality_and_a_bad_card_is_left_alone() {
    let mut p = pair_with_video("card");
    let q = Quality { rows: 1440, fps: 60, sharp: true };
    assert!(p.a.live.video_quality(&p.to_b, q));
    assert!(!p.a.live.video_quality(&p.to_b, Quality { rows: 99_999, ..q }), "only what the page offers");
    assert_eq!(p.a.live.video_start(&p.to_b, "screen", "s1"), "");
    let restart = |p: &mut Pair, card_on: bool| {
        p.a = one("Nobody", None, "none.json");
        p.a = p.seat_a.open(VideoSystem { card: Some(Box::new(BadCard)), ..crate::video::pretend() }, card_on);
    };
    restart(&mut p, true);
    let v = video(&p.a);
    assert_eq!((v["out"].as_str(), v["rows"].as_u64(), v["rate"].as_u64(), v["sharp"].as_bool()), (Some(""), Some(1440), Some(60), Some(true)));
    let saved = std::fs::read_to_string(p.seat_a.dir.join("pcs.json")).unwrap();
    assert!(!saved.contains("Pretend"), "what was shown isn't saved");
    // The card can't do it: the processor packs the pictures.
    until("the card to be seen", 5, || p.a.live.snapshot()["videoCardThere"] == true);
    both_ready(&p.a, &p.b);
    p.show();
    assert_eq!(video(&p.a)["card"], false);
    let trying = p.seat_a.dir.join("trying-graphics-card");
    assert!(!trying.exists(), "nothing is left behind");
    // Lantern went down in the middle of trying it: the card stays off, with
    // a reason, until the person turns it on again.
    p.a = one("Nobody", None, "none.json");
    std::fs::write(&trying, "").unwrap();
    for _ in 0..2 {
        restart(&mut p, true);
        let s = p.a.live.snapshot();
        assert_eq!(s["videoCard"], false);
        assert!(s["videoCardNote"].as_str().unwrap().contains("closed by itself"), "{s}");
    }
    p.a.live.set_video_card(true);
    let s = p.a.live.snapshot();
    assert_eq!((s["videoCard"].as_bool(), s["videoCardNote"].as_str()), (Some(true), Some("")));
    restart(&mut p, true);
    assert_eq!(p.a.live.snapshot()["videoCard"], true);
}

/// A new name for either PC ends nothing: not showing, not watching.
#[test]
fn a_new_name_ends_no_video() {
    let p = pair_with_video("rename");
    p.show();
    for (me, other, old, new) in [(&p.a, &p.b, "Gaming PC", "Desk PC"), (&p.b, &p.a, "Stream PC", "Attic PC")] {
        assert!(pc(&other.live.snapshot(), old).is_some());
        me.live.rename(new);
        until("the new name over there", 10, || {
            assert!(p.a.live.snapshot()["pcs"][0]["here"] == true && p.b.live.snapshot()["pcs"][0]["here"] == true, "still linked");
            pc(&other.live.snapshot(), new).is_some()
        });
        assert_eq!((video(&p.a)["out"].as_str(), video(&p.b)["watching"].as_bool()), (Some("on"), Some(true)));
        pictures(&p.b, &p.to_a, 3);
    }
}

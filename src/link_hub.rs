// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! The bridge between Lantern Link and the Qt window.
//!
//! `LinkHub` is one shared Qt object (a QML singleton) used by the Link page.
//! For the foundation it runs only the demo: pretend copies on this PC (see
//! `link_demo.rs`). `state_json` holds the latest snapshot; the page calls
//! `refresh()` on a timer while the demo runs.
//!
//! The `net_` calls run "Test with a PC somewhere else" (`link_net.rs`):
//! this copy listens for the Lantern Link test app on another PC and sends
//! it a test sound. `net_json` holds its snapshot.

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
        #[qproperty(bool, running)]
        #[qproperty(QString, state_json)]
        #[qproperty(QString, last_error)]
        #[qproperty(bool, net_running)]
        #[qproperty(QString, net_json)]
        #[qproperty(QString, net_error)]
        /// A privacy-safe bug report when Link couldn't start (empty if it did).
        #[qproperty(QString, net_report)]
        #[qproperty(bool, live_running)]
        // The folder picked for files from other PCs ("" for the usual one),
        // and the place they go to in words.
        #[qproperty(QString, files_folder)]
        #[qproperty(QString, files_where)]
        #[qproperty(QString, live_json)]
        #[qproperty(QString, live_error)]
        /// This PC's Link key file is damaged, so a new key is offered.
        #[qproperty(bool, live_key_damaged)]
        /// Link's mutes, for every paired PC: what this PC sends, and what
        /// it plays from other PCs. Kept while Link is off too.
        #[qproperty(bool, live_send_muted)]
        #[qproperty(bool, live_receive_muted)]
        type LinkHub = super::LinkHubRust;

        /// Start the pretend copies (demo mode).
        #[qinvokable]
        fn start_demo(self: Pin<&mut LinkHub>) -> bool;

        /// Stop them.
        #[qinvokable]
        fn stop_demo(self: Pin<&mut LinkHub>);

        /// The pretend Streaming PC asks to pair. Returns the code it shows.
        #[qinvokable]
        fn other_asks_to_pair(self: Pin<&mut LinkHub>) -> QString;

        /// Type the code shown on the other PC. False (and `last_error`) if
        /// it can't even be tried, for example too short.
        #[qinvokable]
        fn enter_code(self: Pin<&mut LinkHub>, code: &QString) -> bool;

        /// Start or stop sending the demo sound both ways.
        #[qinvokable]
        fn set_sending(self: Pin<&mut LinkHub>, on: bool);

        /// The pretend stranger tries to send sound in without pairing.
        #[qinvokable]
        fn stranger_tries(self: Pin<&mut LinkHub>);

        /// Unpair the pretend Streaming PC.
        #[qinvokable]
        fn forget(self: Pin<&mut LinkHub>);

        /// Read the latest counts into `state_json`.
        #[qinvokable]
        fn refresh(self: Pin<&mut LinkHub>);

        /// This PC's name, as other PCs will see it.
        #[qinvokable]
        fn pc_name(self: &LinkHub) -> QString;

        /// Start listening for the test app on another PC.
        #[qinvokable]
        fn net_start(self: Pin<&mut LinkHub>) -> bool;

        /// Stop (tells a paired test app the test is over).
        #[qinvokable]
        fn net_stop(self: Pin<&mut LinkHub>);

        /// Say hello to a PC by the address typed.
        #[qinvokable]
        fn net_connect(self: Pin<&mut LinkHub>, address: &QString) -> bool;

        /// Show a code here for the other PC to type.
        #[qinvokable]
        fn net_start_pairing(self: Pin<&mut LinkHub>) -> QString;

        /// Type the code the other PC shows.
        #[qinvokable]
        fn net_enter_code(self: Pin<&mut LinkHub>, code: &QString) -> bool;

        /// "Not now" to the PC that asks to pair.
        #[qinvokable]
        fn net_turn_down(self: Pin<&mut LinkHub>);

        /// Pick the test sound: "tones", "music" or "leftright".
        #[qinvokable]
        fn net_set_sound(self: Pin<&mut LinkHub>, key: &QString);

        /// Start or stop sending the test sound.
        #[qinvokable]
        fn net_set_sending(self: Pin<&mut LinkHub>, on: bool);

        /// The home-network switch: lock the sound too (on by default).
        /// Kept for the next start as well.
        #[qinvokable]
        fn net_set_lock_sound(self: Pin<&mut LinkHub>, on: bool);

        /// Read the latest counts into `net_json`.
        #[qinvokable]
        fn net_refresh(self: Pin<&mut LinkHub>);

        /// Self-test only: use a pretend home router ("open", "shared",
        /// "refuse" or "permanent") the next time listening starts.
        #[qinvokable]
        fn net_test_router(self: Pin<&mut LinkHub>, kind: &QString) -> bool;

        /// Link with other Lantern Audio PCs at home: start or stop.
        #[qinvokable]
        fn live_start(self: Pin<&mut LinkHub>) -> bool;

        #[qinvokable]
        fn live_stop(self: Pin<&mut LinkHub>);

        /// Put a new key in place of a damaged one and forget the paired
        /// PCs, which know only the old key. Only after a yes.
        #[qinvokable]
        fn live_new_key(self: Pin<&mut LinkHub>) -> bool;

        /// Self-test only: damage this (throwaway) install's key file.
        #[qinvokable]
        fn live_test_damage_key(self: &LinkHub) -> bool;

        /// Start again if running, so a new name for this PC is used.
        #[qinvokable]
        fn live_restart(self: Pin<&mut LinkHub>);

        #[qinvokable]
        fn live_refresh(self: Pin<&mut LinkHub>);

        /// Look for PCs again now.
        #[qinvokable]
        fn live_find_now(self: Pin<&mut LinkHub>);

        /// Ask a found PC to pair; returns the code this PC shows.
        #[qinvokable]
        fn live_pair(self: Pin<&mut LinkHub>, id: &QString) -> QString;

        #[qinvokable]
        fn live_enter_code(self: Pin<&mut LinkHub>, id: &QString, code: &QString) -> bool;

        /// "Not now" to a PC that asks to pair.
        #[qinvokable]
        fn live_turn_down(self: Pin<&mut LinkHub>, id: &QString) -> bool;

        #[qinvokable]
        fn live_forget(self: Pin<&mut LinkHub>, id: &QString) -> bool;

        /// Mute ("mute", "unmute" or "toggle") what this PC sends ("send")
        /// or plays ("receive"). Gives 1 for muted, 0 for not, -1 for words
        /// it doesn't know. An unmute fades back in.
        #[qinvokable]
        fn live_mute(self: Pin<&mut LinkHub>, which: &QString, how: &QString) -> i32;

        /// Where the person listens (an output's own name, or "" for
        /// nowhere), Main Out's slider and mute: sound from other PCs plays
        /// there.
        #[qinvokable]
        fn live_hear_on(self: Pin<&mut LinkHub>, output: &QString, level: f64, muted: bool);

        /// Whether a paired PC's sound plays where the person listens, and
        /// its own slider (0 to 1).
        #[qinvokable]
        fn live_set_hear(self: Pin<&mut LinkHub>, id: &QString, hear: bool, level: f64) -> bool;

        /// The sound bars of the connected PCs, as JSON: each PC's id with
        /// its left and right, 0 to 1.
        #[qinvokable]
        fn live_levels(self: &LinkHub) -> QString;

        /// Let a PC's sound through again that was stopped for being
        /// dangerously loud.
        #[qinvokable]
        fn live_play_again(self: Pin<&mut LinkHub>, id: &QString) -> bool;

        /// "send", "receive", "both" or "off".
        #[qinvokable]
        fn live_set_way(self: Pin<&mut LinkHub>, id: &QString, way: &QString) -> bool;

        /// "stream", "you" or "voicechat".
        #[qinvokable]
        fn live_set_mix(self: Pin<&mut LinkHub>, id: &QString, mix: &QString) -> bool;

        /// What can be shown to other PCs, as JSON: "ready", then "screens",
        /// "windows" and "cameras" (each with "id" and "label"), or
        /// "asksScreen" and "asksWindow" when the desktop asks itself. Read in
        /// the background, so ask again every second while it's on show.
        #[qinvokable]
        fn live_video_things(self: &LinkHub) -> QString;

        /// Show a "screen", "window" or "camera" to a paired PC. Gives ""
        /// when it starts, else why not.
        #[qinvokable]
        fn live_video_start(self: Pin<&mut LinkHub>, id: &QString, what: &QString, thing: &QString) -> QString;

        #[qinvokable]
        fn live_video_stop(self: Pin<&mut LinkHub>, id: &QString) -> bool;

        /// Watch what a paired PC shows, or stop.
        #[qinvokable]
        fn live_video_watch(self: Pin<&mut LinkHub>, id: &QString, on: bool) -> bool;

        /// How video shown to a paired PC should look: rows (720, 1080, 1440
        /// or 2160), pictures a second (30 or 60), and sharp for text.
        #[qinvokable]
        fn live_video_quality(self: Pin<&mut LinkHub>, id: &QString, rows: i32, rate: i32, sharp: bool) -> bool;

        /// The person's switch: whether a graphics card may pack video.
        #[qinvokable]
        fn live_set_video_card(self: Pin<&mut LinkHub>, on: bool);

        /// The same switch as saved, before Link starts.
        #[qinvokable]
        fn live_keep_video_card(self: Pin<&mut LinkHub>, on: bool);

        /// Open the desktop's window for picking files for a paired PC. What's
        /// picked is offered there right away; live_files_told says when that
        /// can't be.
        #[qinvokable]
        fn live_files_pick(self: Pin<&mut LinkHub>, id: &QString);

        /// Offer files to a paired PC: a JSON list of the desktop's addresses
        /// for them (or whole paths). Gives "" or why not.
        #[qinvokable]
        fn live_files_send(self: Pin<&mut LinkHub>, id: &QString, list_json: &QString) -> QString;

        /// Save the files `batch` asks about, or say no. `folder` is "" for
        /// the usual place. False when that question isn't there any more.
        #[qinvokable]
        fn live_files_answer(self: Pin<&mut LinkHub>, id: &QString, batch: &QString, yes: bool, folder: &QString) -> bool;

        /// Pick a folder for just these files; they're saved there then.
        #[qinvokable]
        fn live_files_pick_folder(self: Pin<&mut LinkHub>, id: &QString, batch: &QString);

        /// Use the folder just picked for all files from now on, or not.
        #[qinvokable]
        fn live_files_always(self: Pin<&mut LinkHub>, id: &QString, on: bool) -> bool;

        /// Say the names of these files, though this PC shows something.
        #[qinvokable]
        fn live_files_reveal(self: Pin<&mut LinkHub>, id: &QString, batch: &QString) -> bool;

        /// Stop files from ("in") or to ("out") a PC, or put away how they
        /// ended.
        #[qinvokable]
        fn live_files_stop(self: Pin<&mut LinkHub>, id: &QString, way: &QString) -> bool;

        /// Open the folder the files from a PC were saved in.
        #[qinvokable]
        fn live_files_show(self: &LinkHub, id: &QString) -> bool;

        /// The folder for all files from other PCs, "" for the usual one.
        /// Works while Link is off too.
        #[qinvokable]
        fn live_files_folder(self: Pin<&mut LinkHub>, folder: &QString) -> bool;

        /// Pick that folder in the desktop's window.
        #[qinvokable]
        fn live_files_pick_always(self: Pin<&mut LinkHub>);

        /// How a pick in the desktop's window went: `way` is "out" (files to
        /// send), "in" (a folder to save in) or "always" (the folder for all,
        /// with no `id`), `problem` is "" when all is
        /// well.
        #[qsignal]
        fn live_files_told(self: Pin<&mut LinkHub>, id: QString, way: QString, problem: QString);

        /// Self-test only: the pretend second PC sends this one a small file
        /// of that name.
        #[qinvokable]
        fn live_test_partner_sends(self: Pin<&mut LinkHub>, name: &QString) -> QString;

        /// Self-test only: a small file to send, and where it is.
        #[qinvokable]
        fn live_test_file(self: &LinkHub) -> QString;

        /// Self-test only: the pretend second PC answers this one's files.
        #[qinvokable]
        fn live_test_partner_takes(self: Pin<&mut LinkHub>, yes: bool) -> bool;

        /// "Link with a PC in another home" on or off (the home router is
        /// asked to let Link in while it's on).
        #[qinvokable]
        fn live_set_away(self: Pin<&mut LinkHub>, on: bool);

        /// Reach a PC in another home by the internet address typed; false
        /// (with the reason in live_error) when the address won't do.
        #[qinvokable]
        fn live_connect_to(self: Pin<&mut LinkHub>, address: &QString) -> bool;

        /// Stop reaching that PC.
        #[qinvokable]
        fn live_stop_reaching(self: Pin<&mut LinkHub>);

        /// Self-test only: a pretend second PC on this PC, with pretend
        /// sound, for the home Link panel to find and pair with.
        #[qinvokable]
        fn live_test_partner(self: Pin<&mut LinkHub>, on: bool) -> bool;

        /// Self-test only: the pretend second PC asks to pair (it shows a
        /// code, returned here, for this PC to type).
        #[qinvokable]
        fn live_test_partner_asks(self: Pin<&mut LinkHub>) -> QString;

        /// Self-test only: the pretend second PC shows this one a "screen",
        /// "window" or "camera", or stops ("").
        #[qinvokable]
        fn live_test_partner_video(self: Pin<&mut LinkHub>, what: &QString) -> QString;

        /// Self-test only: the pretend second PC watches this one, or stops.
        #[qinvokable]
        fn live_test_partner_watch(self: Pin<&mut LinkHub>, on: bool) -> bool;

        /// Self-test only: set the pretend second PC's way for this PC.
        #[qinvokable]
        fn live_test_partner_way(self: Pin<&mut LinkHub>, way: &QString) -> bool;
    }

    impl cxx_qt::Threading for LinkHub {}
}

use crate::link_demo::LinkDemo;
use crate::link_live::{FilesKept, HearOn, LinkLive, Mutes, SoundSystem, Start, Watched, Way, files_folder_from, files_where, picture};
use crate::link_net::{LinkNet, RouterLook};
use lantern_link::upnp::fake;
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

/// Shown when this PC's key file is damaged.
const KEY_DAMAGED: &str = "This PC's secret key for locking the sound is damaged, so Lantern Link isn't connecting. Nothing was sent. A new key fixes it, but you'll need to pair your PCs again.";
const KEY_NOT_SAVED: &str = "Lantern Audio couldn't save a new key in its settings folder, so Lantern Link isn't connecting. Nothing was sent. Check that your disk isn't full, then try again.";

#[derive(Default)]
pub struct LinkHubRust {
    running: bool,
    state_json: QString,
    last_error: QString,
    demo: Option<LinkDemo>,
    net_running: bool,
    net_json: QString,
    net_error: QString,
    net_report: QString,
    net: Option<LinkNet>,
    /// The home-network switch as last set by the page (None: never set,
    /// which means on).
    lock_sound: Option<bool>,
    /// The last note shown, so an old typing mistake is cleared once
    /// something new happens.
    net_last_note: String,
    /// Self-test only: a pretend home router.
    test_router: Option<fake::FakeRouter>,
    live_running: bool,
    files_folder: QString,
    /// Files that go on in the Link that starts next.
    files_kept: Option<FilesKept>,
    files_where: QString,
    live_json: QString,
    live_error: QString,
    live_key_damaged: bool,
    live_send_muted: bool,
    live_receive_muted: bool,
    live: Option<LinkLive>,
    hear_on: HearOn,
    /// The graphics card's switch (None: never set, which means on).
    video_card: Option<bool>,
    live_last_note: String,
    /// Self-test only: a pretend second PC.
    test_partner: Option<LinkLive>,
    /// Codes typed before Link was switched off or started again: the next
    /// one doesn't send them again.
    used_codes: Vec<String>,
}

impl LinkHubRust {
    /// Remember the codes typed in a Link that stops now (the newest few).
    fn keep_codes(&mut self, codes: Vec<String>) {
        for c in codes {
            self.used_codes.retain(|k| *k != c);
            self.used_codes.push(c);
        }
        let extra = self.used_codes.len().saturating_sub(64);
        self.used_codes.drain(..extra);
    }

    /// Which router to ask. LANTERN_NO_ROUTER=1 asks none (for developers'
    /// tests on a shared network).
    fn router_look(&self) -> RouterLook {
        if let Some(r) = &self.test_router {
            return RouterLook::At(r.ssdp);
        }
        if std::env::var("LANTERN_NO_ROUTER").is_ok_and(|v| v == "1") { RouterLook::Off } else { RouterLook::Home }
    }
}

impl qobject::LinkHub {
    fn set_error(self: Pin<&mut Self>, e: impl ToString) {
        self.set_last_error(QString::from(&crate::lang::t(&e.to_string())));
    }

    fn start_demo(mut self: Pin<&mut Self>) -> bool {
        if self.rust().demo.is_some() {
            return true;
        }
        match LinkDemo::start() {
            Ok(d) => {
                self.as_mut().rust_mut().demo = Some(d);
                self.as_mut().set_last_error(QString::default());
                self.as_mut().set_running(true);
                self.refresh();
                true
            }
            Err(e) => {
                self.set_error(e);
                false
            }
        }
    }

    fn stop_demo(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().demo = None;
        self.as_mut().set_running(false);
        self.as_mut().set_last_error(QString::default());
        self.set_state_json(QString::from("{\"running\":false}"));
    }

    fn other_asks_to_pair(mut self: Pin<&mut Self>) -> QString {
        let r = self.rust().demo.as_ref().map(|d| d.other_asks_to_pair());
        match r {
            Some(Ok(code)) => {
                self.as_mut().refresh();
                QString::from(&code)
            }
            Some(Err(e)) => {
                self.set_error(e);
                QString::default()
            }
            None => QString::default(),
        }
    }

    fn enter_code(mut self: Pin<&mut Self>, code: &QString) -> bool {
        let r = self.rust().demo.as_ref().map(|d| d.enter_code(&code.to_string()));
        let ok = matches!(r, Some(Ok(())));
        self.as_mut().refresh();
        ok
    }

    fn set_sending(mut self: Pin<&mut Self>, on: bool) {
        if let Some(d) = &self.rust().demo {
            d.set_sending(on);
        }
        self.as_mut().refresh();
    }

    fn stranger_tries(mut self: Pin<&mut Self>) {
        if let Some(d) = &self.rust().demo {
            d.stranger_tries();
        }
        self.as_mut().refresh();
    }

    fn forget(mut self: Pin<&mut Self>) {
        let r = self.rust().demo.as_ref().map(|d| d.forget());
        if let Some(Err(e)) = r {
            self.as_mut().set_error(e);
        }
        self.as_mut().refresh();
    }

    fn refresh(self: Pin<&mut Self>) {
        let snap = self.rust().demo.as_ref().map(|d| d.snapshot().to_string());
        if let Some(s) = snap {
            self.set_state_json(QString::from(&s));
        }
    }

    fn pc_name(&self) -> QString {
        QString::from(&crate::link_demo::this_pc_name())
    }

    fn net_start(mut self: Pin<&mut Self>) -> bool {
        if self.rust().net.is_some() {
            return true;
        }
        // The lock first: without it, Link doesn't start at all.
        let lock = match crate::link_net::app_lock() {
            Ok(l) => l,
            Err(f) => {
                self.as_mut().set_net_report(QString::from(&f.report));
                self.set_net_error(QString::from(&f.plain));
                return false;
            }
        };
        self.as_mut().set_net_report(QString::default());
        let codes = self.rust().used_codes.clone();
        match LinkNet::start_locked(lantern_link::net::LINK_PORT, self.rust().router_look(), lock, |l| l.keep_used_codes(codes)) {
            Ok(n) => {
                n.set_lock_sound(self.rust().lock_sound.unwrap_or(true));
                self.as_mut().rust_mut().net = Some(n);
                self.as_mut().set_net_error(QString::default());
                self.as_mut().set_net_running(true);
                self.net_refresh();
                true
            }
            Err(e) => {
                self.set_net_error(QString::from(&e.to_string()));
                false
            }
        }
    }

    fn net_test_router(mut self: Pin<&mut Self>, kind: &QString) -> bool {
        if std::env::var("LANTERN_SELFTEST").is_err() {
            return false;
        }
        let base = fake::Setup::default();
        let setup = match kind.to_string().as_str() {
            "open" => base,
            "shared" => fake::Setup { external_ip: "100.72.1.9".into(), ..base },
            "refuse" => fake::Setup { refuse: Some(606), ..base },
            "permanent" => fake::Setup { permanent_only: true, ..base },
            _ => return false,
        };
        self.as_mut().rust_mut().test_router = Some(fake::start(setup));
        true
    }

    fn net_stop(mut self: Pin<&mut Self>) {
        let codes = self.rust().net.as_ref().map(|n| n.used_codes()).unwrap_or_default();
        self.as_mut().rust_mut().keep_codes(codes);
        self.as_mut().rust_mut().net = None;
        self.as_mut().set_net_running(false);
        self.as_mut().set_net_error(QString::default());
        self.set_net_json(QString::from("{\"on\":false}"));
    }

    fn net_result(mut self: Pin<&mut Self>, r: Option<Result<(), crate::link_api::LinkError>>) -> bool {
        // Refresh first, so the error set below isn't cleared as "old".
        self.as_mut().net_refresh();
        match r {
            Some(Ok(())) => {
                self.as_mut().set_net_error(QString::default());
                true
            }
            Some(Err(e)) => {
                // Show the plain reason, without the "network problem:" lead-in.
                self.as_mut().set_net_error(QString::from(&e.plain()));
                false
            }
            None => false,
        }
    }

    fn net_connect(self: Pin<&mut Self>, address: &QString) -> bool {
        let r = self.rust().net.as_ref().map(|n| n.connect(&address.to_string()));
        self.net_result(r)
    }

    fn net_start_pairing(mut self: Pin<&mut Self>) -> QString {
        let r = self.rust().net.as_ref().map(|n| n.start_pairing());
        // Refresh first, so the error set below isn't cleared as "old".
        self.as_mut().net_refresh();
        match r {
            Some(Ok(code)) => QString::from(&code),
            Some(Err(e)) => {
                // Show the plain reason, without the "network problem:" lead-in.
                self.as_mut().set_net_error(QString::from(&e.plain()));
                QString::default()
            }
            None => QString::default(),
        }
    }

    fn net_enter_code(self: Pin<&mut Self>, code: &QString) -> bool {
        let r = self.rust().net.as_ref().map(|n| n.enter_code(&code.to_string()));
        self.net_result(r)
    }

    fn net_turn_down(mut self: Pin<&mut Self>) {
        if let Some(n) = &self.rust().net {
            n.turn_down();
        }
        self.as_mut().net_refresh();
    }

    fn net_set_sound(mut self: Pin<&mut Self>, key: &QString) {
        if let Some(n) = &self.rust().net {
            n.set_sound(&key.to_string());
        }
        self.as_mut().net_refresh();
    }

    fn net_set_sending(mut self: Pin<&mut Self>, on: bool) {
        if let Some(n) = &self.rust().net {
            n.set_sending(on);
        }
        self.as_mut().net_refresh();
    }

    fn net_set_lock_sound(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rust_mut().lock_sound = Some(on);
        if let Some(n) = &self.rust().net {
            n.set_lock_sound(on);
        }
        if let Some(l) = &self.rust().live {
            l.set_lock_sound(on);
        }
        self.as_mut().net_refresh();
        self.as_mut().live_refresh();
    }

    fn net_refresh(mut self: Pin<&mut Self>) {
        let snap = self.rust().net.as_ref().map(|n| n.snapshot());
        if let Some(s) = snap {
            let note = s["note"].as_str().unwrap_or("").to_string();
            if note != self.rust().net_last_note {
                self.as_mut().rust_mut().net_last_note = note;
                self.as_mut().set_net_error(QString::default());
            }
            self.set_net_json(QString::from(&s.to_string()));
        }
    }

    fn live_start(mut self: Pin<&mut Self>) -> bool {
        if self.rust().live.is_some() {
            return true;
        }
        // A report left from an earlier try (or the test listener) isn't
        // about this start.
        self.as_mut().set_net_report(QString::default());
        let lock = crate::link_net::app_lock();
        let damaged = lock.is_err() && crate::link_net::key_path().is_some_and(|p| lantern_lock::key_file::is_damaged(&p));
        self.as_mut().set_live_key_damaged(damaged);
        let lock = match lock {
            Ok(l) => l,
            Err(f) => {
                self.as_mut().set_net_report(QString::from(&f.report));
                self.set_live_error(QString::from(&crate::lang::t(if damaged { KEY_DAMAGED } else { &f.plain })));
                return false;
            }
        };
        let selftest = std::env::var("LANTERN_SELFTEST").is_ok();
        // The self-test stays on this PC, finds only its pretend partner,
        // saves nothing and plays nothing.
        let (bind, find_at, save_to, sound, video) = if selftest {
            ("127.0.0.1:0".to_string(), Vec::new(), None, crate::link_live::test_sound_system(), crate::video::pretend())
        } else {
            (
                format!("0.0.0.0:{}", crate::link_live::LIVE_PORT),
                crate::link_live::home_broadcast(crate::link_live::LIVE_PORT),
                crate::link_live::saved_path(),
                SoundSystem::pipewire(),
                crate::video_linux::system(),
            )
        };
        // Muted as saved from the first moment, before its thread runs.
        let files_to = if selftest { Some(test_files("here")) } else { lantern_link::files::save_folder() };
        let start = Start { mutes: self.mutes(), video, card_on: self.rust().video_card.unwrap_or(false), files_to, files_folder: self.files_folder().to_string(), files_kept: self.as_mut().rust_mut().files_kept.take() };
        match LinkLive::start_with(&crate::link_demo::this_pc_name(), &bind, lock, find_at, save_to, sound, start) {
            Ok(l) => {
                *WATCHED.lock().unwrap_or_else(|e| e.into_inner()) = Some(l.watched());
                l.set_lock_sound(self.rust().lock_sound.unwrap_or(true));
                l.keep_used_codes(self.rust().used_codes.clone());
                l.set_hear_on(self.rust().hear_on.clone());
                self.as_mut().rust_mut().live = Some(l);
                self.as_mut().set_live_error(QString::default());
                self.as_mut().set_live_running(true);
                self.live_refresh();
                true
            }
            Err(e) => {
                // Only fixed words go in the report: no addresses or names.
                let kind = if e.plain().contains("in use") { "Link's network port was already in use" } else { "Link couldn't open its network port" };
                self.as_mut().set_net_report(QString::from(&crate::link_net::failure_report("starting Link at home", kind, None)));
                self.set_live_error(QString::from(&crate::lang::t(&e.plain())));
                false
            }
        }
    }

    fn mutes(&self) -> Mutes {
        Mutes { send: *self.live_send_muted(), receive: *self.live_receive_muted() }
    }

    fn live_mute(mut self: Pin<&mut Self>, which: &QString, how: &QString) -> i32 {
        let now = self.mutes();
        let was = match which.to_string().as_str() {
            "send" => now.send,
            "receive" => now.receive,
            _ => return -1,
        };
        let on = match how.to_string().as_str() {
            "mute" => true,
            "unmute" => false,
            "toggle" => !was,
            _ => return -1,
        };
        if which.to_string() == "send" {
            self.as_mut().set_live_send_muted(on);
        } else {
            self.as_mut().set_live_receive_muted(on);
        }
        if let Some(l) = &self.rust().live {
            l.set_mutes(self.mutes());
            self.as_mut().live_refresh();
        }
        i32::from(on)
    }

    fn live_stop(mut self: Pin<&mut Self>) {
        let codes = self.rust().live.as_ref().map(|l| l.used_codes()).unwrap_or_default();
        self.as_mut().rust_mut().keep_codes(codes);
        self.as_mut().rust_mut().live = None;
        self.as_mut().rust_mut().test_partner = None;
        self.as_mut().set_live_running(false);
        self.as_mut().set_live_error(QString::default());
        self.set_live_json(QString::from("{\"on\":false}"));
    }

    fn live_new_key(mut self: Pin<&mut Self>) -> bool {
        let Some(path) = crate::link_net::key_path().filter(|_| *self.live_key_damaged() && self.rust().live.is_none()) else { return false };
        match lantern_lock::key_file::replace_damaged(&path) {
            Ok(()) => {
                if let Some(p) = crate::link_live::saved_path()
                    && p.exists()
                    && let Err(e) = crate::link_live::store_saved(&p, &[])
                {
                    log::warn!("couldn't clear the list of paired PCs: {e}");
                }
            }
            // Put right meanwhile: the key works, so nothing is forgotten.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                log::warn!("couldn't save a new Link key: {e}");
                self.set_live_error(QString::from(&crate::lang::t(KEY_NOT_SAVED)));
                return false;
            }
        }
        self.as_mut().set_live_key_damaged(false);
        self.as_mut().set_live_error(QString::default());
        self.set_net_report(QString::default());
        true
    }

    fn live_test_damage_key(&self) -> bool {
        std::env::var("LANTERN_SELFTEST").is_ok() && crate::link_net::key_path().is_some_and(|p| std::fs::write(p, b"half a key").is_ok())
    }

    fn live_restart(mut self: Pin<&mut Self>) {
        if let Some(l) = &self.rust().live {
            // "Link with a PC in another home" stays as it was.
            let away = l.snapshot()["awayOn"] == true;
            let files = self.as_mut().rust_mut().live.as_mut().map(|l| l.files_for_the_next());
            self.as_mut().live_stop();
            self.as_mut().rust_mut().files_kept = files;
            if self.as_mut().live_start() && away {
                self.as_mut().live_set_away(true);
            }
            // (Link couldn't start: they end here.)
            self.as_mut().rust_mut().files_kept = None;
        }
    }

    fn live_refresh(mut self: Pin<&mut Self>) {
        let snap = self.rust().live.as_ref().map(|l| l.snapshot());
        if let Some(s) = snap {
            let note = s["note"].as_str().unwrap_or("").to_string();
            if note != self.rust().live_last_note {
                self.as_mut().rust_mut().live_last_note = note;
                self.as_mut().set_live_error(QString::default());
            }
            self.set_live_json(QString::from(&s.to_string()));
        }
    }

    fn live_find_now(self: Pin<&mut Self>) {
        if let Some(l) = &self.rust().live {
            l.find_now();
        }
    }

    fn live_result(mut self: Pin<&mut Self>, r: Option<Result<(), crate::link_api::LinkError>>) -> bool {
        self.as_mut().live_refresh();
        match r {
            Some(Ok(())) => {
                self.as_mut().set_live_error(QString::default());
                true
            }
            Some(Err(e)) => {
                self.as_mut().set_live_error(QString::from(&crate::lang::t(&e.plain())));
                false
            }
            None => false,
        }
    }

    fn live_pair(mut self: Pin<&mut Self>, id: &QString) -> QString {
        let r = self.rust().live.as_ref().map(|l| l.pair(&id.to_string()));
        self.as_mut().live_refresh();
        match r {
            Some(Ok(code)) => QString::from(&code),
            Some(Err(e)) => {
                self.as_mut().set_live_error(QString::from(&crate::lang::t(&e.plain())));
                QString::default()
            }
            None => QString::default(),
        }
    }

    fn live_enter_code(self: Pin<&mut Self>, id: &QString, code: &QString) -> bool {
        let r = self.rust().live.as_ref().map(|l| l.enter_code(&id.to_string(), &code.to_string()));
        self.live_result(r)
    }

    fn live_turn_down(self: Pin<&mut Self>, id: &QString) -> bool {
        let r = self.rust().live.as_ref().map(|l| l.turn_down(&id.to_string()));
        self.live_result(r)
    }

    fn live_forget(self: Pin<&mut Self>, id: &QString) -> bool {
        let r = self.rust().live.as_ref().map(|l| l.forget(&id.to_string()));
        self.live_result(r)
    }

    fn live_hear_on(mut self: Pin<&mut Self>, output: &QString, level: f64, muted: bool) {
        let on = HearOn { output: output.to_string(), level: if level.is_finite() { level as f32 } else { 0.0 }, muted };
        if self.rust().hear_on == on {
            return;
        }
        if let Some(l) = &self.rust().live {
            l.set_hear_on(on.clone());
        }
        self.as_mut().rust_mut().hear_on = on;
    }

    fn live_set_hear(self: Pin<&mut Self>, id: &QString, hear: bool, level: f64) -> bool {
        let r = self.rust().live.as_ref().map(|l| l.set_hear(&id.to_string(), hear, level as f32));
        self.live_result(r)
    }

    fn live_levels(&self) -> QString {
        self.rust().live.as_ref().map(|l| QString::from(&l.levels().to_string())).unwrap_or_default()
    }

    fn live_play_again(self: Pin<&mut Self>, id: &QString) -> bool {
        let r = self.rust().live.as_ref().map(|l| l.play_again(&id.to_string()));
        self.live_result(r)
    }

    fn live_set_way(self: Pin<&mut Self>, id: &QString, way: &QString) -> bool {
        let Some(w) = Way::from_key(&way.to_string()) else { return false };
        let r = self.rust().live.as_ref().map(|l| l.set_way(&id.to_string(), w));
        self.live_result(r)
    }

    fn live_set_mix(self: Pin<&mut Self>, id: &QString, mix: &QString) -> bool {
        let r = self.rust().live.as_ref().map(|l| l.set_mix(&id.to_string(), &mix.to_string()));
        self.live_result(r)
    }

    fn live_video_things(&self) -> QString {
        self.rust().live.as_ref().map(|l| QString::from(&l.video_things().to_string())).unwrap_or_default()
    }

    fn live_video_start(self: Pin<&mut Self>, id: &QString, what: &QString, thing: &QString) -> QString {
        let why = match &self.rust().live {
            Some(l) => l.video_start(&id.to_string(), &what.to_string(), &thing.to_string()),
            None => "Turn Lantern Link on first.".into(),
        };
        self.live_refresh();
        QString::from(&crate::lang::t(&why))
    }

    fn live_video_stop(self: Pin<&mut Self>, id: &QString) -> bool {
        let ok = self.rust().live.as_ref().is_some_and(|l| l.video_stop(&id.to_string()));
        self.live_refresh();
        ok
    }

    fn live_video_watch(self: Pin<&mut Self>, id: &QString, on: bool) -> bool {
        let ok = self.rust().live.as_ref().is_some_and(|l| l.video_watch(&id.to_string(), on));
        self.live_refresh();
        ok
    }

    fn live_video_quality(self: Pin<&mut Self>, id: &QString, rows: i32, rate: i32, sharp: bool) -> bool {
        let q = crate::video::Quality { rows: rows.max(0) as usize, fps: rate.max(0) as u32, sharp };
        let ok = self.rust().live.as_ref().is_some_and(|l| l.video_quality(&id.to_string(), q));
        self.live_refresh();
        ok
    }

    fn live_set_video_card(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rust_mut().video_card = Some(on);
        if let Some(l) = &self.rust().live {
            l.set_video_card(on);
        }
        self.live_refresh();
    }

    fn live_keep_video_card(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rust_mut().video_card = Some(on);
    }

    fn live_files_pick(self: Pin<&mut Self>, id: &QString) {
        let pcs = self.rust().live.as_ref().map(|l| l.snapshot()["pcs"].take()).unwrap_or_default();
        let id = id.to_string();
        let name = pcs.as_array().and_then(|a| a.iter().find(|p| p["id"] == id.as_str())).and_then(|p| p["name"].as_str());
        let title = match name {
            Some(n) => format!("Send files to {n}"),
            None => crate::lang::t("Pick files to send"),
        };
        self.pick(&format!("send:{id}"), &title, false);
    }

    fn live_files_send(self: Pin<&mut Self>, id: &QString, list_json: &QString) -> QString {
        let list: Vec<String> = serde_json::from_str(&list_json.to_string()).unwrap_or_default();
        let why = match &self.rust().live {
            Some(l) => l.files_send(&id.to_string(), &list),
            None => "Turn Lantern Link on first.".into(),
        };
        self.live_refresh();
        QString::from(&crate::lang::t(&why))
    }

    fn live_files_answer(self: Pin<&mut Self>, id: &QString, batch: &QString, yes: bool, folder: &QString) -> bool {
        let ok = self.rust().live.as_ref().is_some_and(|l| l.files_answer(&id.to_string(), &batch.to_string(), yes, &folder.to_string()));
        self.live_refresh();
        ok
    }

    fn live_files_pick_folder(self: Pin<&mut Self>, id: &QString, batch: &QString) {
        self.pick(&format!("folder:{id}:{batch}"), &crate::lang::t("Pick a folder for these files"), true);
    }

    fn live_files_always(mut self: Pin<&mut Self>, id: &QString, on: bool) -> bool {
        let folder = self.rust().live.as_ref().filter(|l| l.files_always(&id.to_string(), on)).map(|l| l.files_folder());
        if let Some(f) = &folder {
            self.as_mut().say_files_folder(f);
        }
        self.live_refresh();
        folder.is_some()
    }

    fn live_files_reveal(self: Pin<&mut Self>, id: &QString, batch: &QString) -> bool {
        let ok = self.rust().live.as_ref().is_some_and(|l| l.files_reveal(&id.to_string(), &batch.to_string()));
        self.live_refresh();
        ok
    }

    fn live_files_stop(self: Pin<&mut Self>, id: &QString, way: &QString) -> bool {
        let ok = self.rust().live.as_ref().is_some_and(|l| l.files_stop(&id.to_string(), &way.to_string()));
        self.live_refresh();
        ok
    }

    fn live_files_show(&self, id: &QString) -> bool {
        self.rust().live.as_ref().is_some_and(|l| l.files_show(&id.to_string()))
    }

    fn live_files_folder(mut self: Pin<&mut Self>, folder: &QString) -> bool {
        let Some(f) = files_folder_from(&folder.to_string()) else { return false };
        if let Some(l) = &self.rust().live {
            l.set_files_folder(&f);
        }
        self.as_mut().say_files_folder(&f);
        self.live_refresh();
        true
    }

    fn live_files_pick_always(self: Pin<&mut Self>) {
        self.pick("always", &crate::lang::t("Pick a folder for files from your PCs"), true);
    }

    /// The window shows this folder, and Main.qml saves it.
    fn say_files_folder(mut self: Pin<&mut Self>, folder: &str) {
        self.as_mut().set_files_where(QString::from(&crate::lang::t(&files_where(folder))));
        self.set_files_folder(QString::from(folder));
    }

    /// The desktop's window for files or a folder. `what` comes back with
    /// the answer (see `picked`).
    fn pick(self: Pin<&mut Self>, what: &str, title: &str, folder: bool) {
        *PICKING.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.qt_thread());
        let text = |t: &str| std::ffi::CString::new(t.replace('\0', ""));
        if let (Ok(what), Ok(title)) = (text(what), text(title)) {
            // SAFETY: two C strings, on the window's thread.
            unsafe { lantern_link_pick_files(what.as_ptr(), title.as_ptr(), folder) };
        }
    }

    /// What was picked, as the desktop's addresses.
    fn picked(mut self: Pin<&mut Self>, what: &str, list: Vec<String>) {
        let mut parts = what.splitn(3, ':');
        let (kind, id) = (parts.next().unwrap_or(""), QString::from(parts.next().unwrap_or("")));
        let not_here = "That folder can't be used. Pick one on this PC.";
        match (kind, parts.next(), list.first()) {
            (_, _, None) => {}
            ("send", ..) => {
                let list = QString::from(&serde_json::json!(list).to_string());
                let why = self.as_mut().live_files_send(&id, &list);
                self.live_files_told(id, QString::from("out"), why);
            }
            ("folder", Some(batch), Some(folder)) => {
                let why = if files_folder_from(folder).is_none() {
                    not_here
                } else if self.as_mut().live_files_answer(&id, &QString::from(batch), true, &QString::from(folder)) {
                    ""
                } else {
                    "That question isn't there any more."
                };
                self.live_files_told(id, QString::from("in"), QString::from(&crate::lang::t(why)));
            }
            ("always", _, Some(folder)) => {
                let ok = self.as_mut().live_files_folder(&QString::from(folder));
                self.live_files_told(QString::default(), QString::from("always"), QString::from(&crate::lang::t(if ok { "" } else { not_here })));
            }
            _ => {}
        }
    }

    fn live_test_partner_sends(self: Pin<&mut Self>, name: &QString) -> QString {
        let (Some(p), Some(l)) = (self.rust().test_partner.as_ref(), self.rust().live.as_ref()) else { return QString::from("no partner") };
        let Some(from) = make_test_file(&name.to_string()) else { return QString::from("no file") };
        QString::from(&p.files_send(&l.my_id(), &[from]))
    }

    fn live_test_file(&self) -> QString {
        if std::env::var("LANTERN_SELFTEST").is_err() {
            return QString::default();
        }
        QString::from(&make_test_file("My song.txt").unwrap_or_default())
    }

    fn live_test_partner_takes(self: Pin<&mut Self>, yes: bool) -> bool {
        let (Some(p), Some(l)) = (self.rust().test_partner.as_ref(), self.rust().live.as_ref()) else { return false };
        let me = l.my_id();
        let batch = p.snapshot()["pcs"].as_array().and_then(|a| a.iter().find(|x| x["id"] == me.as_str()).map(|x| x["files"]["into"]["batch"].clone()));
        batch.and_then(|b| b.as_str().map(|b| p.files_answer(&me, b, yes, ""))).unwrap_or(false)
    }

    fn live_set_away(mut self: Pin<&mut Self>, on: bool) {
        // The self-test never asks a real router: a pretend one that lets
        // Link in, unless the test picked another.
        if on && std::env::var("LANTERN_SELFTEST").is_ok() && self.rust().test_router.is_none() {
            self.as_mut().rust_mut().test_router = Some(fake::start(fake::Setup::default()));
        }
        let look = self.rust().router_look();
        if let Some(l) = &self.rust().live {
            l.set_away(on, look);
        }
        self.live_refresh();
    }

    fn live_connect_to(mut self: Pin<&mut Self>, address: &QString) -> bool {
        let r = self.rust().live.as_ref().map(|l| l.connect_to(&address.to_string()));
        self.as_mut().live_refresh();
        match r {
            Some(Ok(())) => {
                self.as_mut().set_live_error(QString::default());
                true
            }
            Some(Err(why)) => {
                self.as_mut().set_live_error(QString::from(&crate::lang::t(&why)));
                false
            }
            None => false,
        }
    }

    fn live_stop_reaching(mut self: Pin<&mut Self>) {
        if let Some(l) = &self.rust().live {
            l.stop_reaching();
        }
        self.as_mut().live_refresh();
    }

    fn live_test_partner(mut self: Pin<&mut Self>, on: bool) -> bool {
        if std::env::var("LANTERN_SELFTEST").is_err() {
            return false;
        }
        if !on {
            self.as_mut().rust_mut().test_partner = None;
            return true;
        }
        let Some(me) = self.rust().live.as_ref().map(|l| l.local_addr()) else { return false };
        let Ok(lock) = lantern_lock::NoiseLock::generate() else { return false };
        let start = Start { video: crate::video::pretend(), files_to: Some(test_files("there")), ..Start::default() };
        match LinkLive::start_with("Streaming PC (pretend)", "127.0.0.1:0", lock, vec![me], None, crate::link_live::test_sound_system(), start) {
            Ok(p) => {
                let at = p.local_addr();
                if let Some(l) = &self.rust().live {
                    l.also_find_at(at);
                }
                self.as_mut().rust_mut().test_partner = Some(p);
                true
            }
            Err(_) => false,
        }
    }

    fn live_test_partner_asks(self: Pin<&mut Self>) -> QString {
        let (Some(p), Some(l)) = (self.rust().test_partner.as_ref(), self.rust().live.as_ref()) else { return QString::default() };
        let me = l.my_id();
        QString::from(&p.pair(&me).unwrap_or_default())
    }

    fn live_test_partner_video(self: Pin<&mut Self>, what: &QString) -> QString {
        let (Some(p), Some(l)) = (self.rust().test_partner.as_ref(), self.rust().live.as_ref()) else { return QString::from("no partner") };
        let (me, what) = (l.my_id(), what.to_string());
        if what.is_empty() {
            p.video_stop(&me);
            return QString::default();
        }
        // Its list is read in the background.
        let of = match what.as_str() {
            "screen" => "screens",
            "window" => "windows",
            _ => "cameras",
        };
        for _ in 0..200 {
            if let Some(id) = p.video_things()[of][0]["id"].as_str() {
                return QString::from(&p.video_start(&me, &what, id));
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        QString::from("nothing to show")
    }

    fn live_test_partner_watch(self: Pin<&mut Self>, on: bool) -> bool {
        let (Some(p), Some(l)) = (self.rust().test_partner.as_ref(), self.rust().live.as_ref()) else { return false };
        p.video_watch(&l.my_id(), on)
    }

    fn live_test_partner_way(self: Pin<&mut Self>, way: &QString) -> bool {
        let (Some(p), Some(l)) = (self.rust().test_partner.as_ref(), self.rust().live.as_ref()) else { return false };
        let Some(w) = Way::from_key(&way.to_string()) else { return false };
        p.set_way(&l.my_id(), w).is_ok()
    }
}

/// The self-test's own folders for files, never the person's: in its
/// throwaway settings folder (lib.rs), which goes at the end.
fn test_files(what: &str) -> std::path::PathBuf {
    let own = std::env::var_os("XDG_CONFIG_HOME").map_or_else(std::env::temp_dir, std::path::PathBuf::from);
    own.join("selftest-files").join(what)
}

fn make_test_file(name: &str) -> Option<String> {
    let at = test_files("from").join(lantern_link::files::safe_name(name));
    std::fs::create_dir_all(test_files("from")).ok()?;
    std::fs::write(&at, vec![7u8; 100_000]).ok()?;
    at.to_str().map(String::from)
}

/// Where what's picked in the desktop's window goes.
static PICKING: std::sync::Mutex<Option<cxx_qt::CxxQtThread<qobject::LinkHub>>> = std::sync::Mutex::new(None);

unsafe extern "C" {
    /// cpp/widgets_app.cpp
    fn lantern_link_pick_files(what_utf8: *const std::ffi::c_char, title_utf8: *const std::ffi::c_char, folder: bool);
}

/// For cpp/widgets_app.cpp: what was picked, one address on each line. The
/// hub hears of it a moment later, when nothing else is using it.
///
/// # Safety
/// Both are C strings.
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_files_picked(what: *const std::ffi::c_char, list: *const std::ffi::c_char) {
    // SAFETY: as promised above.
    let text = |p| unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned();
    let (what, list) = (text(what), text(list));
    if let Some(qt) = PICKING.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = qt.queue(move |hub| hub.picked(&what, list.lines().map(String::from).collect()));
    }
}

/// The pictures being watched, for the part of the window that shows them.
static WATCHED: std::sync::Mutex<Option<Watched>> = std::sync::Mutex::new(None);

/// For cpp/video_view.cpp: the picture due now from the PC `pc`, if it's a
/// newer one than `n`. Kept until `lantern_link_picture_done`.
///
/// # Safety
/// `pc` is a C string and the other pointers can be written to.
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_picture(
    pc: *const std::ffi::c_char,
    n: *mut u64,
    pixels: *mut *const u8,
    w: *mut u32,
    h: *mut u32,
) -> *const lantern_video::live::Shot {
    // SAFETY: the caller's promise.
    let (id, have) = unsafe { (std::ffi::CStr::from_ptr(pc).to_string_lossy(), *n) };
    let watched = WATCHED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(shot) = watched.and_then(|w| picture(&w, &id, have)) else {
        return std::ptr::null();
    };
    // SAFETY: the caller's promise; the pixels live as long as the shot.
    unsafe {
        (*n, *pixels, *w, *h) = (shot.n, shot.pixels.as_ptr(), shot.w as u32, shot.h as u32);
    }
    std::sync::Arc::into_raw(shot)
}

/// Gives a picture back.
///
/// # Safety
/// `shot` came from `lantern_link_picture` and is given back once.
#[unsafe(no_mangle)]
unsafe extern "C" fn lantern_link_picture_done(shot: *const lantern_video::live::Shot) {
    // SAFETY: the caller's promise.
    drop(unsafe { std::sync::Arc::from_raw(shot) });
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Test helpers the window can use. Turned on with environment variables, so
//! normal users never see them.
//!
//! - LANTERN_FPS_METER=1 prints the frame rate and the slowest frame once a
//!   second, so a slow test machine is never mistaken for a slow app.
//! - LANTERN_SELFTEST=1 (set by `lantern-audio selftest`) runs the built-in
//!   check of every screen; LANTERN_SHOT_DIR says where to save screenshots.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(bool, fps_meter)]
        #[qproperty(bool, selftest)]
        /// The self-test only looks at a translation (tools/lang/check.sh).
        #[qproperty(bool, lang_check)]
        /// The self-test only looks at the Simple view (qml/easy/EasyChecks.qml).
        #[qproperty(bool, simple_check)]
        #[qproperty(QString, ending)]
        #[qproperty(QString, shot_dir)]
        type Diagnostics = super::DiagnosticsRust;

        /// Print one line of the self-test report to standard output.
        #[qinvokable]
        fn report(self: &Diagnostics, line: &QString);

        /// The saved settings file as it is on disk, so the self-test can
        /// check that choices really are saved.
        #[qinvokable]
        fn saved_settings(self: &Diagnostics) -> QString;

        /// Whether the app can build a Qt Widgets menu, as KDE Plasma's tray
        /// support does when the tray icon is made.
        #[qinvokable]
        fn can_make_widget_menu(self: &Diagnostics) -> bool;

        /// The saved profiles file as it is on disk (empty if there is none).
        #[qinvokable]
        fn saved_profiles(self: &Diagnostics) -> QString;

        /// The login entry as it is on disk (empty if there is none).
        #[qinvokable]
        fn saved_login_entry(self: &Diagnostics) -> QString;

        /// A file path next to the settings file, for the self-test's
        /// profile backups. Only plain names are allowed.
        #[qinvokable]
        fn scratch_path(self: &Diagnostics, name: &QString) -> QString;

        /// Drag with the mouse in the window (window coordinates), as a
        /// real mouse would. Only for the self-test.
        #[qinvokable]
        fn drag(self: &Diagnostics, x1: f64, y1: f64, x2: f64, y2: f64, steps: i32) -> bool;

        /// Save a picture of the whole window, popups included, into the
        /// screenshot folder. Only for the self-test.
        #[qinvokable]
        fn grab_window(self: &Diagnostics, file: &QString) -> bool;

        /// One mouse-wheel step (120 = one notch up). Only for the self-test.
        #[qinvokable]
        fn wheel(self: &Diagnostics, x: f64, y: f64, dy: i32) -> bool;

        /// Press and release one key (a Qt.Key value). Only for the self-test.
        #[qinvokable]
        fn key(self: &Diagnostics, key: i32) -> bool;

        /// The details for a bug report about anything in the app, from
        /// what the window knows (JSON; see src/app_report.rs).
        #[qinvokable]
        fn app_report(self: &Diagnostics, facts: &QString) -> QString;

        /// This version, "1.0.0", with a test build's label.
        #[qinvokable]
        fn version(self: &Diagnostics) -> QString;

        /// "Check for updates" (src/app_update.rs): "check", "install",
        /// "open" (PawOS Update), or "" to only ask. Answers {step, version,
        /// apt, pawos} as JSON.
        #[qinvokable]
        fn app_update(self: &Diagnostics, what: &QString) -> QString;

        /// The PC's own volume on PawOS (src/pc_volume.rs): {turn, level,
        /// muted} as JSON, or {} where "All sound" is Lantern's own.
        #[qinvokable]
        fn pc_volume(self: &Diagnostics) -> QString;
        #[qinvokable]
        fn set_pc_volume(self: &Diagnostics, level: f64, muted: bool);

        /// The label of a test build ("Mic test 1"), or "" for a release.
        #[qinvokable]
        fn build_label(self: &Diagnostics) -> QString;

        /// Whether the desktop is drawing the window right now. Not only
        /// for the self-test: the meters stop while it isn't (a minimized
        /// window on Wayland still reads as visible).
        #[qinvokable]
        fn window_exposed(self: &Diagnostics) -> bool;

        /// A small message from the desktop (not in the self-test).
        #[qinvokable]
        fn tell(self: &Diagnostics, title: &QString, text: &QString);

        /// The same for a question: it stays until it's pressed or put
        /// away. An empty title takes it away (cpp/waiting_notice.cpp).
        #[qinvokable]
        fn ask(self: &Diagnostics, title: &QString, text: &QString);

        /// Which tray icon the app uses: "own" (cpp/tray.cpp) or "qt".
        #[qinvokable]
        fn tray_kind(self: &Diagnostics) -> QString;

        /// Whether the desktop's tray service is there right now (own tray).
        #[qinvokable]
        fn tray_host(self: &Diagnostics) -> bool;

        /// Whether the person is logging out or shutting down, as far as the
        /// desktop has said so.
        #[qinvokable]
        fn session_ending(self: &Diagnostics) -> bool;
    }
}

use cxx_qt_lib::QString;
use std::io::Write;

static PROGRAM: crate::app_update::Program =
    crate::app_update::Program { package: "lantern-audio", repo: "Fett-Ohart/Lantern-Audio", tag: "v", version: env!("CARGO_PKG_VERSION") };

pub struct DiagnosticsRust {
    fps_meter: bool,
    selftest: bool,
    lang_check: bool,
    simple_check: bool,
    ending: QString,
    shot_dir: QString,
}

impl Default for DiagnosticsRust {
    fn default() -> Self {
        let on = |name: &str| std::env::var(name).is_ok_and(|v| v == "1");
        Self {
            fps_meter: on("LANTERN_FPS_METER"),
            selftest: on("LANTERN_SELFTEST"),
            lang_check: on("LANTERN_SELFTEST") && std::env::var_os("LANTERN_LANG_FILE").is_some(),
            simple_check: on("LANTERN_SELFTEST") && std::env::var("LANTERN_SELFTEST_VIEW").is_ok_and(|v| v == "simple"),
            ending: QString::from(match std::env::var("LANTERN_SELFTEST_VIEW").as_deref() {
                Ok("ending-close") => "close",
                Ok("ending-quit") => "quit",
                _ => "",
            }),
            shot_dir: QString::from(&std::env::var("LANTERN_SHOT_DIR").unwrap_or_default()),
        }
    }
}

impl qobject::Diagnostics {
    pub fn app_report(&self, facts: &QString) -> QString {
        let facts = serde_json::from_str(&facts.to_string()).unwrap_or_default();
        QString::from(&crate::app_report::compose(&crate::version_text(), &crate::app_report::Computer::read(), &facts))
    }

    pub fn version(&self) -> QString {
        QString::from(&crate::version_text())
    }

    pub fn app_update(&self, what: &QString) -> QString {
        use crate::app_update;
        let what = what.to_string();
        match what.as_str() {
            // The self-test never goes online: "pretend 1.0.1".
            _ if self.selftest => {
                if let Some(v) = what.strip_prefix("pretend") {
                    app_update::pretend(&PROGRAM, v.trim());
                }
            }
            "check" => app_update::check(&PROGRAM),
            "install" => app_update::install(&PROGRAM),
            "open" => app_update::open_pawos_update(),
            _ => {}
        }
        QString::from(&app_update::state(&PROGRAM))
    }

    pub fn pc_volume(&self) -> QString {
        QString::from(&crate::pc_volume::state())
    }

    pub fn set_pc_volume(&self, level: f64, muted: bool) {
        crate::pc_volume::set(level as f32, muted);
    }

    pub fn build_label(&self) -> QString {
        QString::from(crate::build_label())
    }

    pub fn report(&self, line: &QString) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }

    pub fn saved_settings(&self) -> QString {
        let text = crate::app_settings::settings_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        QString::from(&text)
    }

    pub fn saved_profiles(&self) -> QString {
        let text = crate::profiles::profiles_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        QString::from(&text)
    }

    pub fn saved_login_entry(&self) -> QString {
        let text = crate::autostart::autostart_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        QString::from(&text)
    }

    pub fn scratch_path(&self, name: &QString) -> QString {
        let name = name.to_string();
        let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') && !name.starts_with('.');
        let path = crate::app_settings::settings_path().and_then(|p| p.parent().map(|d| d.join(&name)));
        match (plain, path) {
            (true, Some(p)) => QString::from(&p.to_string_lossy().into_owned()),
            _ => QString::default(),
        }
    }

    pub fn can_make_widget_menu(&self) -> bool {
        crate::app_can_make_widget_menu()
    }

    pub fn drag(&self, x1: f64, y1: f64, x2: f64, y2: f64, steps: i32) -> bool {
        self.selftest && crate::test_drag(x1, y1, x2, y2, steps)
    }

    pub fn grab_window(&self, file: &QString) -> bool {
        let dir = self.shot_dir.to_string();
        let file = file.to_string();
        if !self.selftest || dir.is_empty() || file.contains('/') || file.starts_with('.') {
            return false;
        }
        crate::test_grab(&format!("{dir}/{file}.png"))
    }

    pub fn wheel(&self, x: f64, y: f64, dy: i32) -> bool {
        self.selftest && crate::test_wheel(x, y, dy)
    }

    pub fn key(&self, key: i32) -> bool {
        self.selftest && crate::test_key(key)
    }

    pub fn window_exposed(&self) -> bool {
        crate::window_exposed()
    }

    pub fn tell(&self, title: &QString, text: &QString) {
        // Only the part that ends the app sends one, to a pretend desktop
        // (tests/message_check.py).
        if std::env::var("LANTERN_SELFTEST").is_err() || std::env::var("LANTERN_MESSAGE_CHECK").is_ok() {
            crate::tell(&title.to_string(), &text.to_string());
        }
    }

    pub fn ask(&self, title: &QString, text: &QString) {
        if std::env::var("LANTERN_SELFTEST").is_err() || std::env::var("LANTERN_MESSAGE_CHECK").is_ok() {
            crate::ask(&title.to_string(), &text.to_string());
        }
    }

    pub fn tray_kind(&self) -> QString {
        QString::from(crate::tray_kind())
    }

    pub fn session_ending(&self) -> bool {
        crate::session_ending()
    }

    pub fn tray_host(&self) -> bool {
        crate::tray_host()
    }
}

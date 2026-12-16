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

        /// Drag with the mouse in the window (window coordinates), as a
        /// real mouse would. Only for the self-test.
        #[qinvokable]
        fn drag(self: &Diagnostics, x1: f64, y1: f64, x2: f64, y2: f64, steps: i32) -> bool;

        /// One mouse-wheel step (120 = one notch up). Only for the self-test.
        #[qinvokable]
        fn wheel(self: &Diagnostics, x: f64, y: f64, dy: i32) -> bool;

        /// Which tray icon the app uses: "own" (cpp/tray.cpp) or "qt".
        #[qinvokable]
        fn tray_kind(self: &Diagnostics) -> QString;

        /// Whether the desktop's tray service is there right now (own tray).
        #[qinvokable]
        fn tray_host(self: &Diagnostics) -> bool;
    }
}

use cxx_qt_lib::QString;
use std::io::Write;

pub struct DiagnosticsRust {
    fps_meter: bool,
    selftest: bool,
    shot_dir: QString,
}

impl Default for DiagnosticsRust {
    fn default() -> Self {
        let on = |name: &str| std::env::var(name).is_ok_and(|v| v == "1");
        Self {
            fps_meter: on("LANTERN_FPS_METER"),
            selftest: on("LANTERN_SELFTEST"),
            shot_dir: QString::from(&std::env::var("LANTERN_SHOT_DIR").unwrap_or_default()),
        }
    }
}

impl qobject::Diagnostics {
    pub fn report(&self, line: &QString) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }

    pub fn saved_settings(&self) -> QString {
        let text = crate::app_settings::settings_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        QString::from(&text)
    }

    pub fn can_make_widget_menu(&self) -> bool {
        crate::app_can_make_widget_menu()
    }

    pub fn drag(&self, x1: f64, y1: f64, x2: f64, y2: f64, steps: i32) -> bool {
        self.selftest && crate::test_drag(x1, y1, x2, y2, steps)
    }

    pub fn wheel(&self, x: f64, y: f64, dy: i32) -> bool {
        self.selftest && crate::test_wheel(x, y, dy)
    }

    pub fn tray_kind(&self) -> QString {
        QString::from(crate::tray_kind())
    }

    pub fn tray_host(&self) -> bool {
        crate::tray_host()
    }
}

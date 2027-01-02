// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Lantern Audio.
//!
//! Run with no arguments to open the window. The command-line tools below are
//! kept for testing. The window changes a Mic's or Studio's settings, each
//! one checked first (see `crate::beacn_model::checked_change`), and
//! beacn-lib's guard lets only setting changes through, never firmware
//! commands (see `crate::usb_backend`). A Mix's or Mix Create's screen gets
//! pictures only through `crate::mix_link`.

mod app_instance;
mod app_report;
mod app_settings;
mod app_sort;
mod app_update;
#[cfg_attr(windows, allow(dead_code))] // (PawOS's way is short.)
mod autostart;
mod beacn_model;
mod before_update;
#[cfg_attr(windows, path = "camera_none.rs")]
mod camera;
mod demo_backend;
mod device_api;
mod device_hub;
mod device_kept;
mod lights_out;
mod device_names;
mod devices;
mod diagnostics;
mod dsp;
mod clean;
mod surround;
mod ear_test_hub;
mod ear_tuning;
mod eq_presets;
mod firmware_backup;
mod firmware_hub;
mod firmware_news;
mod firmware_restore;
mod firmware_switch;
mod hearing;
mod firmware_update;
mod fw_awake;
mod fw_darling;
mod fw_mirror;
mod fw_seamless;
mod fw_unpack;
mod fw_windows;
mod fw_windows_known;
mod fx;
mod fx_engine;
mod fw_update;
mod gear_check;
mod hub;
pub(crate) use lantern_link::link_api;
mod link_demo;
mod link_hub;
mod link_net;
mod link_live;
mod link_router;
mod meters;
mod mix_deck;
mod mix_check;
mod mix_draw;
mod mix_greeting;
mod mix_jpeg;
mod mix_link;
mod mix_surface;
mod lang;
mod link_audio;
pub(crate) use lantern_link::link_udp;
mod mic_test_hub;
#[cfg(any(windows, test))]
mod paw_engine;
mod pc_volume;
#[cfg(any(windows, test))]
mod paw_sound;
#[cfg(windows)]
mod paw_streams;
mod player;
mod profiles;
mod put_back;
mod pw_config;
mod record_hub;
mod recorder;
mod remote;
mod schema;
mod second_port;
mod setups;
mod shortcut_keys;
mod sound_graph;
mod start_points;
mod sound_hub;
mod sound_notice;
#[cfg_attr(windows, allow(dead_code))] // (PipeWire's troubles)
mod sound_room;
mod twins;
mod unix;
mod updater_by_hand;
mod updater_look;
mod usb_access;
mod usb_backend;
mod video;
mod video_linux;
mod voice;
mod voice_graph;
mod wake;
mod x11;

use anyhow::Result;

const HELP: &str = "\
lantern-audio - unofficial native Linux app for Beacn audio hardware (GPL-3.0-or-later)

USAGE:
    lantern-audio             Open the Lantern Audio window
    lantern-audio demo        Open the window with pretend devices (no hardware needed)
    lantern-audio login       Start hidden in the tray (what Settings, When I log in, uses)
    lantern-audio do          Mute, change volumes, switch profiles and more in the running copy
                              ('lantern-audio do' alone lists it all)
    lantern-audio put-back    Put this computer's sound back as it was before Lantern Audio.
                              (Removing the package does this by itself.)
    lantern-audio list        Find connected Beacn devices and show model, serial and firmware
    lantern-audio settings    Read and print every current setting on a Mic or Studio
    lantern-audio check       Check a connected Mic or Studio by itself, looking only.
                              'lantern-audio check settings' also tries each setting and puts it back;
                              'lantern-audio check undo' puts settings back if that was interrupted
    lantern-audio check mix   Listen to a connected Mix's knobs for 20 seconds, and nothing more.
                              'lantern-audio check mix screen' also shows four plain colours on it
    lantern-audio watch       Show plug/unplug events and Mix / Mix Create dial and button input
    lantern-audio selftest    Click through every screen in every style with pretend devices and
                              report problems (add a folder name to also save screenshots there)
    lantern-audio help        Show this text
    lantern-audio version     Show which version this is

Set RUST_LOG=debug for more detail.";

/// The version, with the label of a test build after it (set at build time
/// with LANTERN_BUILD_LABEL, for example "Mic test 1").
pub fn version_text() -> String {
    match build_label() {
        "" => env!("CARGO_PKG_VERSION").to_string(),
        l => format!("{} ({l})", env!("CARGO_PKG_VERSION")),
    }
}

/// The label of a test build, or "".
pub fn build_label() -> &'static str {
    option_env!("LANTERN_BUILD_LABEL").unwrap_or("")
}

/// A log line with the home folder written as "~" and the user name left
/// out of any other path ("/media/(you)/..."), so it can be shared.
fn hide_private(text: &str, home: &str, user: &str) -> String {
    let home = home.trim_end_matches('/');
    let out = if home.len() > 1 { swap_whole(text, home, "~", true) } else { text.to_string() };
    if user.len() > 1 && user != "root" { swap_whole(&out, &format!("/{user}"), "/(you)", false) } else { out }
}

/// `text` with every `part` that ends where a path's name ends put as `with`
/// (and, with `starts`, only where it doesn't follow another name).
fn swap_whole(text: &str, part: &str, with: &str, starts: bool) -> String {
    let name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(part) {
        let before = rest[..i].chars().last().or_else(|| out.chars().last());
        let after = &rest[i + part.len()..];
        let ends = after.chars().next().is_none_or(|c| !name(c));
        let begins = !starts || before.is_none_or(|c| !name(c) && c != '/');
        out.push_str(&rest[..i]);
        out.push_str(if ends && begins { with } else { part });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Everything `lantern-audio` does, by command. `src/main.rs` just calls this.
pub fn run() -> Result<()> {
    unix::prepare();
    // The log can be pasted into a bug report: paths say "~" for the home
    // folder and never the user name.
    let home = std::env::var("HOME").unwrap_or_default();
    let user = std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| std::path::Path::new(&home).file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let mut log_to = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));
    if let Some(f) = unix::log_file() {
        log_to.target(env_logger::Target::Pipe(Box::new(f)));
    }
    log_to
        .format(move |buf, record| {
            use std::io::Write;
            let text = hide_private(&record.args().to_string(), &home, &user);
            writeln!(buf, "[{} {:<5} {}] {text}", buf.timestamp(), record.level(), record.target())
        })
        .init();
    // Simulated devices instead of real USB, for tests and screenshots.
    usb_backend::install_sim_from_env();

    // Another copy of this program, asked whether the graphics card can pack
    // video (see video_linux.rs).
    if std::env::args().nth(1).as_deref() == Some(video_linux::LOOK_FOR_CARD) {
        std::process::exit(video_linux::look_for_card());
    }

    let Some(cmd) = std::env::args().nth(1) else {
        std::process::exit(open_window());
    };
    match cmd.as_str() {
        "demo" => {
            // SAFETY: called before Qt or any other thread starts.
            unsafe { std::env::set_var("LANTERN_DEMO", "1") };
            std::process::exit(open_window());
        }
        // Started by the login entry (Settings: "When I log in").
        "login" => {
            // SAFETY: called before Qt or any other thread starts.
            unsafe { std::env::set_var("LANTERN_LOGIN", "1") };
            std::process::exit(open_window());
        }
        "selftest" => {
            // A clean, throwaway settings folder, pretend devices only and no
            // USB scan, so the test never touches the user's own setup.
            let cfg = std::env::temp_dir().join(format!("lantern-selftest-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&cfg);
            // Made here, private, and only if nothing was put back in its
            // place meanwhile (a link to somewhere else, say).
            {
                use crate::unix::fs::DirBuilderExt;
                std::fs::DirBuilder::new()
                    .mode(0o700)
                    .create(&cfg)
                    .map_err(|e| anyhow::anyhow!("couldn't make the self-test folder {}: {e}", cfg.display()))?;
            }
            // SAFETY: called before Qt or any other thread starts.
            unsafe {
                std::env::set_var("XDG_CONFIG_HOME", &cfg);
                std::env::set_var("LANTERN_SELFTEST", "1");
                std::env::set_var("LANTERN_DEMO", "1");
                // An empty simulated USB bus: the self-test plugs its own
                // simulated devices in and never touches real ones.
                std::env::set_var("LANTERN_SIM", "");
                std::env::set_var("LANTERN_INSTANCE_SOCKET", cfg.join("instance.sock"));
                if let Some(dir) = std::env::args().nth(2) {
                    let dir = std::path::absolute(&dir)?;
                    std::fs::create_dir_all(&dir)?;
                    std::env::set_var("LANTERN_SHOT_DIR", dir);
                }
            }
            usb_backend::install_sim_from_env();
            let code = open_window();
            let _ = std::fs::remove_dir_all(&cfg);
            std::process::exit(code);
        }
        // Used by the automatic tests: one pretend Lantern Link copy.
        "link-pretend" => {
            let role = std::env::args().nth(2).unwrap_or_default();
            let dir = std::env::args().nth(3).unwrap_or_default();
            link_demo::pretend_copy(&role, &dir)
        }
        // Used by the developers' tests: Lantern Audio's "Test with a PC
        // somewhere else" without the window. Reads the pairing code from a
        // file instead of a person typing it.
        // link-listen <port> <tones|music|leftright> <code-file> <seconds>
        "link-listen" => {
            let a: Vec<String> = std::env::args().skip(2).collect();
            let port = a.first().and_then(|p| p.parse().ok()).unwrap_or(lantern_link::net::LINK_PORT);
            let sound = a.get(1).cloned().unwrap_or_else(|| "music".into());
            let code_file = a.get(2).cloned().unwrap_or_default();
            let secs: u64 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(30);
            link_net::listen_for_tests(port, &sound, &code_file, secs)
        }
        // The computer's sound as it was, for when Lantern Audio is removed.
        "put-back" => std::process::exit(put_back::run(std::env::args().nth(2).as_deref())),
        "do" => std::process::exit(remote::run(&std::env::args().skip(2).collect::<Vec<_>>())),
        // The channel extras' helper, started by Lantern Audio itself.
        "sound-extras" => std::process::exit(fx_engine::run()),
        "list" => devices::list(),
        "settings" => devices::settings(),
        "check" if std::env::args().nth(2).as_deref() == Some("mix") => mix_check::run(std::env::args().nth(3).as_deref().unwrap_or("")),
        "check" => devices::check(std::env::args().nth(2).as_deref().unwrap_or("")),
        // The updater's real-device check (see updater_look.rs).
        "updater-look" => updater_look::run(),
        // The first real update, pressed by a person (see updater_by_hand.rs).
        "updater-by-hand" => updater_by_hand::run(),
        "updater-windows" => {
            fw_seamless::name_windows();
            Ok(())
        }
        "watch" => devices::watch(),
        "version" | "-V" | "--version" => {
            println!("Lantern Audio {}", version_text());
            Ok(())
        }
        "help" | "-h" | "--help" => {
            println!("{HELP}");
            Ok(())
        }
        other => {
            eprintln!("Unknown command: {other}\n\n{HELP}");
            std::process::exit(2);
        }
    }
}

/// Open the Qt window and return its exit code. Qt picks Wayland on a
/// Wayland desktop and X11 otherwise.
fn open_window() -> i32 {
    use cxx_qt_lib::{QQmlApplicationEngine, QString, QUrl};

    // The frame meter prints through Qt's QML log, which some distros silence.
    if std::env::var("LANTERN_FPS_METER").is_ok_and(|v| v == "1")
        && std::env::var_os("QT_LOGGING_RULES").is_none()
    {
        // SAFETY: called before Qt or any other thread starts.
        unsafe { std::env::set_var("QT_LOGGING_RULES", "qml.info=true") };
    }

    let selftest = std::env::var("LANTERN_SELFTEST").is_ok();
    #[cfg(windows)]
    if !selftest && !app_instance::only_copy(&app_instance::socket_path(), std::env::var("LANTERN_LOGIN").is_err()) {
        return 0;
    }
    // Started at login while a copy is already running: nothing to do, and
    // its window stays where it is.
    if !selftest && std::env::var("LANTERN_LOGIN").is_ok() && app_instance::is_running(&app_instance::socket_path()) {
        return 0;
    }
    // Only one copy at a time: if one is already running (perhaps hidden in
    // the tray), ask it to show its window and stop here.
    if !selftest && app_instance::ask_running_copy_to_show(&app_instance::socket_path()) {
        println!("Lantern Audio is already running, so its window was brought up.");
        return 0;
    }

    // Take the single-copy socket now, before Qt starts, so two copies
    // opened at nearly the same moment can't both open the devices and both
    // write the profiles. The window starts answering on it once it's up.
    if !selftest {
        let path = app_instance::socket_path();
        match app_instance::claim_early(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                // Another copy got there first and is still starting.
                if std::env::var("LANTERN_LOGIN").is_err() {
                    app_instance::ask_running_copy_to_show(&path);
                    println!("Lantern Audio is already running, so its window was brought up.");
                }
                return 0;
            }
            Err(e) => log::warn!("couldn't set up {}: {e}", path.display()),
        }
    }

    // Keep the login entry up to date. It only moves to this copy when the
    // program it starts is gone (an AppImage moved to a new folder, say);
    // turning the switch on in Settings points it at this copy.
    if !selftest {
        autostart::refresh();
    }

    // Before anything opens a connection to an X11 desktop.
    x11::prepare();
    if !selftest {
        fw_update::look_for_left_running();
    }
    // A Qt Widgets app object, because KDE's tray support needs Widgets (see
    // cpp/widgets_app.cpp). The name is shown by the tray and the desktop.
    let name = std::ffi::CString::new("Lantern Audio").expect("no zero bytes");
    // SAFETY: made once, on the main thread, before any other Qt object.
    let app = unsafe { lantern_app_new(name.as_ptr()) };
    // SAFETY: tells QML about one more kind of item, before any is made.
    unsafe { lantern_link_register_video() };
    lang::start(&app_settings::language());
    // Our own tray icon where the desktop has a tray service (cpp/tray.cpp).
    // SAFETY: the app object exists; main thread.
    unsafe { lantern_tray_prepare() };
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        // Qt 6.5 and later look here by default; Qt 6.4 needs telling, or the
        // window's own parts (Theme, faders, meters) can't be found.
        engine.as_mut().add_import_path(&QString::from("qrc:/qt/qml"));
        // The window's copy of a Mix's screen.
        // SAFETY: the live engine, on the main thread; the pointer isn't kept.
        unsafe { mix_draw::add_pictures(std::ptr::from_mut(engine.as_mut().get_unchecked_mut()).cast()) };
        engine.load(&QUrl::from("qrc:/qt/qml/LanternAudio/qml/Main.qml"));
    }
    // SAFETY: main thread, after the window was loaded (or failed to).
    if !app.is_null() && !unsafe { lantern_app_has_window() } {
        eprintln!(
            "Lantern Audio couldn't open its window: a part of Qt it needs may be missing. \
             Install the QML modules listed in README.md (or the distro package), then start it again."
        );
        drop(engine);
        return 1;
    }
    // SAFETY: main thread, window made above (does nothing if it wasn't).
    unsafe { lantern_tray_attach() };
    // SAFETY: `app` is the live app object made above, on this thread.
    let code = if app.is_null() { 1 } else { unsafe { lantern_app_exec(app) } };
    // Close the window and its parts properly (settings are already saved),
    // but leave Qt's own last clean-up to the system. Qt 6.4 can crash in
    // that clean-up when fonts were loaded from inside the app, and there is
    // nothing left to save by then.
    // The app object itself is never deleted, for the same reason.
    drop(engine);
    if !selftest {
        // Opened again from here on, it starts anew.
        app_instance::let_go(&app_instance::socket_path());
    }
    // The way in through the home router goes with the app.
    link_router::close_all();
    code
}

unsafe extern "C" {
    fn lantern_app_new(name_utf8: *const std::ffi::c_char) -> *mut std::ffi::c_void;
    fn lantern_app_exec(app: *mut std::ffi::c_void) -> i32;
    fn lantern_app_has_window() -> bool;
    /// cpp/video_view.cpp
    fn lantern_link_register_video();
    fn lantern_app_can_make_widget_menu() -> bool;
    fn lantern_test_drag(x1: f64, y1: f64, x2: f64, y2: f64, steps: i32) -> bool;
    fn lantern_test_wheel(x: f64, y: f64, dy: i32) -> bool;
    fn lantern_test_key(key: i32) -> bool;
    fn lantern_window_exposed() -> bool;
    fn lantern_test_grab(path_utf8: *const std::ffi::c_char) -> bool;
    fn lantern_tray_prepare() -> bool;
    fn lantern_tray_attach();
    fn lantern_tell(title_utf8: *const std::ffi::c_char, text_utf8: *const std::ffi::c_char);
    /// cpp/waiting_notice.cpp
    fn lantern_ask(title_utf8: *const std::ffi::c_char, text_utf8: *const std::ffi::c_char);
    fn lantern_tray_kind() -> *const std::ffi::c_char;
    fn lantern_tray_host() -> bool;
    fn lantern_session_ending() -> bool;
    fn lantern_pick_file(save: bool, title_utf8: *const std::ffi::c_char, suggested_utf8: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    fn lantern_pick_folder(title_utf8: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    fn lantern_free_text(text: *mut std::ffi::c_char);
}

/// Ask the person for a file with the desktop's own file window: where to
/// save (`save`) or which file to open. `None` when they cancel. Main
/// thread only.
pub(crate) fn pick_file(save: bool, title: &str, suggested: &str) -> Option<std::path::PathBuf> {
    let title = std::ffi::CString::new(title.replace('\0', "")).ok()?;
    let suggested = std::ffi::CString::new(suggested.replace('\0', "")).ok()?;
    // SAFETY: both strings live past the call; the result is ours to free.
    let raw = unsafe { lantern_pick_file(save, title.as_ptr(), suggested.as_ptr()) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: a NUL-ended string from lantern_pick_file.
    let path = unsafe { std::ffi::CStr::from_ptr(raw) }.to_string_lossy().into_owned();
    // SAFETY: freed once, with the matching function.
    unsafe { lantern_free_text(raw) };
    Some(std::path::PathBuf::from(path))
}

/// Ask the person for a folder with the desktop's own file window. `None`
/// when they cancel. Main thread only.
pub(crate) fn pick_folder(title: &str) -> Option<std::path::PathBuf> {
    let title = std::ffi::CString::new(title.replace('\0', "")).ok()?;
    // SAFETY: the string lives past the call; the result is ours to free.
    let raw = unsafe { lantern_pick_folder(title.as_ptr()) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: a NUL-ended string from lantern_pick_folder.
    let path = unsafe { std::ffi::CStr::from_ptr(raw) }.to_string_lossy().into_owned();
    // SAFETY: freed once, with the matching function.
    unsafe { lantern_free_text(raw) };
    Some(std::path::PathBuf::from(path))
}

/// A small message from the desktop (cpp/tray.cpp). Main thread only.
pub(crate) fn tell(title: &str, text: &str) {
    let c = |s: &str| std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default();
    let (title, text) = (c(title), c(text));
    // SAFETY: both strings live past the call.
    unsafe { lantern_tell(title.as_ptr(), text.as_ptr()) }
}

/// The same for a question, which stays until it's answered or put away.
pub(crate) fn ask(title: &str, text: &str) {
    let c = |s: &str| std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default();
    let (title, text) = (c(title), c(text));
    // SAFETY: both strings live past the call.
    unsafe { lantern_ask(title.as_ptr(), text.as_ptr()) }
}

/// "own" when the app draws its tray icon itself (cpp/tray.cpp), else "qt".
pub(crate) fn tray_kind() -> &'static str {
    // SAFETY: returns a pointer to a static C string.
    let s = unsafe { std::ffi::CStr::from_ptr(lantern_tray_kind()) };
    if s.to_bytes() == b"own" { "own" } else { "qt" }
}

/// Whether the person is logging out or shutting down (cpp/widgets_app.cpp).
pub(crate) fn session_ending() -> bool {
    // SAFETY: reads one value. Main thread only.
    unsafe { lantern_session_ending() }
}

/// Whether the desktop's tray service is there right now (own tray only).
pub(crate) fn tray_host() -> bool {
    // SAFETY: reads a plain flag, main thread.
    unsafe { lantern_tray_host() }
}

/// Self-test: drag with the mouse in the app's window, like a real mouse.
pub(crate) fn test_drag(x1: f64, y1: f64, x2: f64, y2: f64, steps: i32) -> bool {
    // SAFETY: only sends ordinary mouse events to the app's own window.
    unsafe { lantern_test_drag(x1, y1, x2, y2, steps) }
}

/// Self-test: save a picture of the app's window.
pub(crate) fn test_grab(path: &str) -> bool {
    let Ok(path) = std::ffi::CString::new(path) else { return false };
    // SAFETY: the string lives past the call; only reads the app's own window.
    unsafe { lantern_test_grab(path.as_ptr()) }
}

/// Self-test: one mouse-wheel step in the app's window.
pub(crate) fn test_wheel(x: f64, y: f64, dy: i32) -> bool {
    // SAFETY: only sends an ordinary wheel event to the app's own window.
    unsafe { lantern_test_wheel(x, y, dy) }
}

/// Whether the desktop is drawing the app's window (false while it's
/// minimized on Wayland, where it still reads as visible).
pub(crate) fn window_exposed() -> bool {
    // SAFETY: only reads the window's state on the GUI thread.
    unsafe { lantern_window_exposed() }
}

/// Self-test: press and release one key in the app's window.
pub(crate) fn test_key(key: i32) -> bool {
    // SAFETY: only sends an ordinary key event to the app's own window.
    unsafe { lantern_test_key(key) }
}

/// True when the running app can build Qt Widgets menus, which KDE Plasma's
/// tray support needs. Only call this while the app is running.
pub(crate) fn app_can_make_widget_menu() -> bool {
    // SAFETY: only checks the running app object and makes a throwaway menu.
    unsafe { lantern_app_can_make_widget_menu() }
}

#[cfg(test)]
mod license_tests {
    /// Every library in the notices table has its license texts in the file
    /// the packages ship (run packaging/licenses/gather.py after changing
    /// dependencies).
    #[test]
    fn every_library_in_the_notices_has_its_license_texts() {
        let notices = include_str!("../THIRD_PARTY_NOTICES.md");
        let texts = include_str!("../packaging/licenses/rust-crates.txt");
        let mut rows = 0;
        for line in notices.lines() {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            if cells.len() < 4 || !cells[2].starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            rows += 1;
            let heading = format!("== {} {} ==", cells[1], cells[2]);
            assert!(texts.lines().any(|l| l == heading), "{heading} is missing from rust-crates.txt");
        }
        assert!(rows > 100, "the table was read ({rows} rows)");
    }

    /// Every heading in the notices has a blank line before it, so each
    /// shows as a heading wherever the file is read.
    #[test]
    fn every_heading_in_the_notices_stands_apart() {
        let lines: Vec<&str> = include_str!("../THIRD_PARTY_NOTICES.md").lines().collect();
        for (i, l) in lines.iter().enumerate().skip(1) {
            if l.starts_with('#') {
                assert!(lines[i - 1].trim().is_empty(), "no blank line before {l:?}");
            }
        }
    }

    /// Every file the packages' license step copies is in the repo.
    #[test]
    fn the_license_files_the_packages_copy_are_there() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let script = include_str!("../packaging/licenses/install.sh");
        let mut n = 0;
        for line in script.lines().filter_map(|l| l.strip_prefix("put ")) {
            let src = line.split_whitespace().next().unwrap();
            assert!(root.join(src).is_file(), "{src}");
            n += 1;
        }
        assert!(n >= 10, "{n}");
        assert!(root.join("crates/cxx-qt/LICENSES").read_dir().unwrap().count() >= 2);
        assert!(root.join("packaging/licenses/LGPL-3.0.txt").is_file());
    }
}

#[cfg(test)]
mod log_tests {
    #[test]
    fn the_log_leaves_out_the_home_folder_and_user_name() {
        let h = |t: &str| super::hide_private(t, "/home/deck", "deck");
        assert_eq!(h("writing /home/deck/.config/pipewire/x.conf"), "writing ~/.config/pipewire/x.conf");
        assert_eq!(h("saved to /media/deck/usb/b.json and /run/media/deck"), "saved to /media/(you)/usb/b.json and /run/media/(you)");
        assert_eq!(h("Steam Deck, /home/decker/x"), "Steam Deck, /home/decker/x");
        assert_eq!(h("/home/deck"), "~");
        assert_eq!(h("\"/home/deck/a\" and /var/home/deck/x"), "\"~/a\" and /var/home/(you)/x");
        assert_eq!(super::hide_private("/root/x", "", "root"), "/root/x");
    }
}

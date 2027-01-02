// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
use cxx_qt_build::{CxxQtBuilder, QmlModule};

/// PipeWire's header folders, if its development files are installed. The
/// meters (cpp/pw_meters.cpp) need only the headers; the library itself is
/// opened while the app runs, so the app still starts without PipeWire.
fn pipewire_includes() -> Option<Vec<String>> {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return None; // (PawOS has a sound system of its own: src/paw_streams.rs.)
    }
    println!("cargo::rerun-if-env-changed=PKG_CONFIG_PATH");
    println!("cargo::rerun-if-changed=cpp/pw_api.h");
    println!("cargo::rerun-if-changed=cpp/pw_watch.h");
    println!("cargo::rerun-if-changed=cpp/pw_video_watch.h");
    let out = std::process::Command::new("pkg-config").args(["--cflags-only-I", "libpipewire-0.3"]).output().ok()?;
    if !out.status.success() {
        println!("cargo::warning=PipeWire's development files weren't found, so the meters stay still. Install libpipewire-0.3-dev (Debian, Ubuntu), pipewire-devel (Fedora) or pipewire (Arch) to build them.");
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    Some(text.split_whitespace().filter_map(|f| f.strip_prefix("-I")).map(String::from).collect())
}

/// The program's icon and name, which PawOS (and its volume mixer) shows.
fn icon_and_name() {
    println!("cargo::rerun-if-changed=packaging/pawos/lantern.rc");
    println!("cargo::rerun-if-changed=packaging/pawos/lantern.ico");
    let var = |n: &str| std::env::var(n).unwrap_or_default();
    let made = std::path::Path::new(&var("OUT_DIR")).join("lantern.res.o");
    let version = format!("LANTERN_VERSION={},{},{}", var("CARGO_PKG_VERSION_MAJOR"), var("CARGO_PKG_VERSION_MINOR"), var("CARGO_PKG_VERSION_PATCH"));
    let done = std::process::Command::new("x86_64-w64-mingw32-windres")
        .args(["-I", "packaging/pawos", "-D", &version, "packaging/pawos/lantern.rc", "-O", "coff", "-o"])
        .arg(&made)
        .status();
    if done.is_ok_and(|s| s.success()) {
        println!("cargo::rustc-link-arg-bins={}", made.display());
    } else {
        println!("cargo::warning=The program gets no icon: x86_64-w64-mingw32-windres didn't work.");
    }
}

fn main() {
    println!("cargo::rerun-if-env-changed=LANTERN_BUILD_LABEL");
    let pipewire = pipewire_includes();
    // The translations there are (docs/TRANSLATING.md).
    println!("cargo::rerun-if-changed=assets/lang");
    let mut langs: Vec<String> = std::fs::read_dir("assets/lang")
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".qm").map(String::from))
        .collect();
    langs.sort();
    println!("cargo::rustc-env=LANTERN_LANGS={}", langs.join(","));
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("LanternAudio")
            .qml_file("qml/Main.qml")
            .qml_file(cxx_qt_build::QmlFile::from("qml/style/Theme.qml").singleton(true))
            .qml_file(cxx_qt_build::QmlFile::from("qml/style/MixState.qml").singleton(true))
            .qml_file(cxx_qt_build::QmlFile::from("qml/style/IconPaths.qml").singleton(true))
            .qml_file(cxx_qt_build::QmlFile::from("qml/easy/Look.qml").singleton(true))
            .qml_files([
                "qml/MixerPage.qml",
                "qml/DevicesPage.qml",
                "qml/SettingsPage.qml",
                "qml/WavingDash.qml",
                "qml/SetupPanel.qml",
                "qml/Icon.qml",
                "qml/Cells.qml",
                "qml/Panel.qml",
                "qml/StartPanel.qml",
                "qml/Tip.qml",
                "qml/SoundOffer.qml",
                "qml/VoiceCurve.qml",
                "qml/AppLevel.qml",
                "qml/AppNews.qml",
                "qml/ExperimentalPage.qml",
                "qml/Txt.qml",
                "qml/Drop.qml",
                "qml/Meter.qml",
                "qml/Fader.qml",
                "qml/FxSlider.qml",
                "qml/ChannelStrip.qml",
                "qml/PillButton.qml",
                "qml/ReportBox.qml",
                "qml/LinkHomePanel.qml",
                "qml/LinkVideo.qml",
                "qml/LinkFiles.qml",
                "qml/LinkFilesPart.qml",
                "qml/LinkFilesFolder.qml",
                "qml/LinkVideoPart.qml",
                "qml/LinkVideoWindow.qml",
                "qml/LinkShowingBar.qml", "qml/LinkWaitingBar.qml",
                "qml/MicStillMuted.qml",
                "qml/ChannelExtras.qml",
                "qml/ChannelPage.qml",
                "qml/MicGone.qml",
                "qml/DeviceKept.qml",
                "qml/MicPage.qml",
                "qml/MicTestPanel.qml",
                "qml/HeadphonesPage.qml",
                "qml/RecordPage.qml",
                "qml/KeyPick.qml",
                "qml/PageKeys.qml",
                "qml/ShortcutList.qml",
                "qml/easy/EasyLight.qml",
                "qml/easy/EasyMicCheck.qml",
                "qml/easy/EasyMicClose.qml",
                "qml/SoundPad.qml",
                "qml/PortRoutes.qml",
                "qml/RouteCell.qml",
                "qml/Knob.qml",
                "qml/Toggle.qml",
                "qml/Info.qml",
                "qml/AccessPanel.qml",
                "qml/Bar.qml",
                "qml/WhoHearsPage.qml",
                "qml/ListenPick.qml",
                "qml/AdvancedRail.qml",
                "qml/FirmwarePanel.qml",
                "qml/FirmwareNews.qml",
                "qml/Section.qml",
                "qml/Card.qml",
                "qml/KeyDrop.qml",
                "qml/Swatches.qml",
                "qml/BandSlider.qml",
                "qml/EqEditor.qml",
                "qml/ViewPick.qml",
                "qml/EqGraph.qml",
                "qml/EarTuning.qml",
                "qml/HearPanel.qml",
                "qml/PretendVoice.qml",
                "qml/LevelLine.qml",
                "qml/EarTestBox.qml",
                "qml/EqPresets.qml",
                "qml/DevicePicker.qml",
                "qml/MixerMicDrop.qml",
                "qml/EmptyState.qml",
                "qml/LightRing.qml",
                "qml/SelfTest.qml",
                "qml/TitleBar.qml",
                "qml/LinkPage.qml",
                "qml/ProfileMenu.qml",
                "qml/FirmwareUpdatePanel.qml",
                "qml/GearCheckPanel.qml",
                "qml/Welcome.qml",
                "qml/VoiceGuide.qml",
                "qml/RemoteBridge.qml",
                "qml/MixBridge.qml",
                "qml/PcVolume.qml",
                "qml/MixPanel.qml",
                // The Simple view (not joined to the window yet).
                "qml/easy/EasyAppPanel.qml",
                "qml/easy/EasyButton.qml",
                "qml/easy/EasyCard.qml",
                "qml/easy/EasyChecks.qml",
                "qml/easy/EasyDrop.qml",
                "qml/easy/EasyField.qml",
                "qml/easy/EasyFit.qml",
                "qml/easy/EasyHear.qml",
                "qml/easy/EasyAdd.qml",
                "qml/easy/EasyChannelPanel.qml",
                "qml/easy/EasyIcon.qml",
                "qml/easy/EasyLantern.qml",
                "qml/easy/EasyMic.qml",
                "qml/easy/EasyMicRow.qml",
                "qml/easy/EasyMicState.qml",
                "qml/easy/EasyMixer.qml",
                "qml/easy/EasyMute.qml",
                "qml/easy/EasyMyMixer.qml",
                "qml/easy/EasyPcs.qml",
                "qml/easy/EasyPcVideo.qml",
                "qml/easy/EasyPcFiles.qml",
                "qml/easy/EasyPick.qml",
                "qml/easy/EasyRail.qml",
                "qml/easy/EasyRing.qml",
                "qml/easy/EasyRow.qml",
                "qml/easy/EasySettings.qml",
                "qml/easy/EasySlider.qml",
                "qml/easy/EasySound.qml",
                "qml/easy/EasySwitch.qml",
                "qml/easy/EasyText.qml",
                "qml/easy/EasyVoice.qml",
                "qml/easy/EasyWho.qml",
            ]))
        .files(["src/app_instance.rs", "src/app_settings.rs", "src/device_hub.rs", "src/diagnostics.rs", "src/ear_test_hub.rs", "src/firmware_hub.rs", "src/firmware_update.rs", "src/link_hub.rs", "src/shortcut_keys.rs", "src/mic_test_hub.rs", "src/mix_deck.rs", "src/record_hub.rs", "src/sound_hub.rs", "src/usb_access.rs"])
        // The tray icon (PNG, so it shows even where Qt's SVG support isn't
        // installed) and the app's font.
        .qrc_resources([
            "assets/lantern-32.png", "assets/lantern-64.png", "assets/lantern-muted-32.png", "assets/lantern-muted-64.png", "assets/lantern-showing-32.png", "assets/lantern-showing-64.png", "assets/lantern-waiting-32.png", "assets/lantern-waiting-64.png", "assets/lantern-muted-waiting-32.png", "assets/lantern-muted-waiting-64.png", "assets/lantern-256.png",
            "assets/fonts/manrope/Manrope-Bold.ttf",
            "assets/fonts/manrope/Manrope-Medium.ttf",
            "assets/fonts/manrope/Manrope-Regular.ttf",
            "assets/fonts/manrope/Manrope-SemiBold.ttf",
        ])
        .qrc_resources(langs.iter().map(|l| format!("assets/lang/{l}.qm")))
        .qt_module("Widgets")
        // For the self-test's whole-window pictures (QQuickWindow).
        .qt_module("Quick")
        .cpp_file("cpp/widgets_app.cpp")
        // The screen of a Mix or Mix Create (see src/mix_draw.rs).
        .cpp_file("cpp/mix_screen.cpp")
        // Our own tray icon over D-Bus (see cpp/tray.cpp).
        .qt_module("DBus")
        .cpp_file("cpp/tray.cpp")
        // Shortcut keys through the desktop (see cpp/shortcuts.h).
        .cpp_file("cpp/shortcuts.h")
        .cpp_file("cpp/shortcuts.cpp")
        .cpp_file("cpp/own_keys.cpp")
        .cpp_file("cpp/language.cpp")
        // Hearing the computer go to sleep and wake (see src/wake.rs).
        .cpp_file("cpp/sleep_watch.h")
        .cpp_file("cpp/sleep_watch.cpp")
        // Sound levels for the meters, and Link sound in and out, through
        // PipeWire (see cpp/pw_meters.cpp and cpp/pw_link_audio.cpp).
        .cpp_file("cpp/pw_meters.cpp")
        .cpp_file("cpp/pw_link_audio.cpp")
        // Hearing at once that an app plays (see src/sound_notice.rs).
        .cpp_file("cpp/pw_notice.cpp")
        // The channels' extras (see src/fx_engine.rs).
        .cpp_file("cpp/pw_fx.cpp")
        // The soft beeps of the ear tuning test.
        .cpp_file("cpp/pw_player.cpp")
        // PawOS's own volume (see src/pc_volume.rs).
        .cpp_file("cpp/pc_volume.cpp")
        // Lantern Link's video: the desktop's own dialog for picking a
        // screen or window, pictures through PipeWire, and showing them.
        .cpp_file("cpp/pw_video.cpp")
        // A desktop message that stays, about files that wait.
        .cpp_file("cpp/waiting_notice.h")
        .cpp_file("cpp/waiting_notice.cpp")
        .cpp_file("cpp/portal.h")
        .cpp_file("cpp/portal.cpp")
        .cpp_file("cpp/video_view.h")
        .cpp_file("cpp/video_view.cpp");
    // SAFETY: only adds include folders and one define for our own file.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            if let Some(dirs) = &pipewire {
                for d in dirs {
                    cc.include(d);
                }
                cc.define("LANTERN_HAVE_PIPEWIRE", None);
            }
        })
    };
    builder.build();
    check_compiled_qml();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        icon_and_name();
    }
    if pipewire.is_some() {
        // dlopen lives in libdl on older C libraries.
        println!("cargo::rustc-link-lib=dl");
    }
}

/// Qt 6.4's QML compiler (the Qt on Linux Mint 22) can read a property of
/// an item as if the item were a plain value, for code like
/// `var it = x.activeFocusItem; if (it && !it.visible) ...`, and the app
/// then crashes at start. Stop the build if the compiled QML holds such a
/// read, so it's rewritten (see Main.qml's dropHiddenFocus) before anyone
/// runs it. The same check as the Lantern Link app's.
fn check_compiled_qml() {
    let Some(out) = std::env::var_os("OUT_DIR") else {
        return;
    };
    let mut bad = Vec::new();
    let mut stack = vec![std::path::Path::new(&out).join("qmlcachegen")];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "cpp")
                && let Ok(text) = std::fs::read_to_string(&p)
                && text.lines().any(|l| l.contains("initGetValueLookup(") && l.contains("*\")"))
            {
                bad.push(p.display().to_string());
            }
        }
    }
    assert!(
        bad.is_empty(),
        "This Qt's QML compiler reads an item's property as a plain value in {bad:?}, which can crash \
         the app at start. Rewrite that check (for example `if (it === null) return` first)."
    );
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("LanternAudio")
            .qml_file("qml/Main.qml")
            .qml_file(cxx_qt_build::QmlFile::from("qml/style/Theme.qml").singleton(true))
            .qml_file(cxx_qt_build::QmlFile::from("qml/style/MixState.qml").singleton(true))
            .qml_file(cxx_qt_build::QmlFile::from("qml/style/IconPaths.qml").singleton(true))
            .qml_files([
                "qml/MixerPage.qml",
                "qml/DevicesPage.qml",
                "qml/SettingsPage.qml",
                "qml/Icon.qml",
                "qml/Panel.qml",
                "qml/Txt.qml",
                "qml/Drop.qml",
                "qml/Meter.qml",
                "qml/Fader.qml",
                "qml/ChannelStrip.qml",
                "qml/PillButton.qml",
                "qml/ChannelPage.qml",
                "qml/MicPage.qml",
                "qml/HeadphonesPage.qml",
                "qml/RoutingPage.qml",
                "qml/RouteCell.qml",
                "qml/Knob.qml",
                "qml/Toggle.qml",
                "qml/Section.qml",
                "qml/KeyDrop.qml",
                "qml/Swatches.qml",
                "qml/BandSlider.qml",
                "qml/EqEditor.qml",
                "qml/ViewPick.qml",
                "qml/EqGraph.qml",
                "qml/DevicePicker.qml",
                "qml/EmptyState.qml",
                "qml/LightRing.qml",
                "qml/SelfTest.qml",
                "qml/TitleBar.qml",
                "qml/LinkPage.qml",
                "qml/ProfileMenu.qml",
            ]))
        .files(["src/app_instance.rs", "src/app_settings.rs", "src/device_hub.rs", "src/diagnostics.rs", "src/link_hub.rs", "src/sound_hub.rs"])
        // The tray icon (PNG, so it shows even where Qt's SVG support isn't
        // installed) and the app's font.
        .qrc_resources([
            "assets/lantern-32.png", "assets/lantern-64.png", "assets/lantern-256.png",
            "assets/fonts/manrope/Manrope-Bold.ttf",
            "assets/fonts/manrope/Manrope-Medium.ttf",
            "assets/fonts/manrope/Manrope-Regular.ttf",
            "assets/fonts/manrope/Manrope-SemiBold.ttf",
        ])
        .qt_module("Widgets")
        // For the self-test's whole-window pictures (QQuickWindow).
        .qt_module("Quick")
        .cpp_file("cpp/widgets_app.cpp")
        // Our own tray icon over D-Bus (see cpp/tray.cpp).
        .qt_module("DBus")
        .cpp_file("cpp/tray.cpp")
        .build();
}

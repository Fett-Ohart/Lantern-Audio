// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The five Lantern Audio art styles, all our own. Lantern is the default.
// Every screen reads its colours and shapes from Theme.c, so switching the
// style in Settings restyles the whole window at once.
pragma Singleton
import QtQuick

QtObject {
    id: theme
    property string name: "lantern"
    readonly property var order: ["lantern", "midnight", "ember", "daylight", "console"]
    readonly property var styles: ({
        lantern: { label: qsTr("Lantern"), about: qsTr("Night blue with a warm amber light"), light: false,
            bg: "#141b26", rail: "#0f151e", panel: "#1d2735", panel2: "#243042", well: "#18202d",
            border: "#3a4a61", text: "#f1f4f8", dim: "#afbbcb", faint: "#a0abba", accent: "#ffcb57", accent2: "#8fb8ff",
            onAccent: "#1f1703", danger: "#ff9a8b", mute: "#ff6f5e", track: "#0c1119", meterLo: "#ffcb57", meterHi: "#ff9a8b", cap: "#ffffff",
            popup: "#2a384c", navOn: "#2a384c", edge: "#2effffff",
            chan: ["#ffcb57","#8fb8ff","#ff9f7a","#6fd6b4","#c9a2ff","#ffe08f","#7fd3f0","#f58fb8","#a9d977"] },
        midnight: { label: qsTr("Midnight"), about: qsTr("Deep blue with bright blue and pink"), light: false,
            bg: "#0f1430", rail: "#0a0d22", panel: "#1a2146", panel2: "#222a54", well: "#141a3a",
            border: "#3d4880", text: "#eef0ff", dim: "#b0b6de", faint: "#989ec4", accent: "#4fe0ff", accent2: "#ff8fdc",
            onAccent: "#04212a", danger: "#ff9a8b", mute: "#ff4f7b", track: "#080b1c", meterLo: "#4fe0ff", meterHi: "#ff9a8b", cap: "#ffffff",
            popup: "#283160", navOn: "#283160", edge: "#2effffff",
            chan: ["#4fe0ff","#ff8fdc","#a596ff","#4dffb5","#ffb547","#ff8080","#7fb8ff","#d68cff","#7af0ff"] },
        ember: { label: qsTr("Ember"), about: qsTr("Warm dark brown with orange"), light: false,
            bg: "#1a1211", rail: "#130d0c", panel: "#281b18", panel2: "#32221e", well: "#201614",
            border: "#543b32", text: "#f8ede6", dim: "#cdb3a6", faint: "#a99388", accent: "#ff9d61", accent2: "#83cdc4",
            onAccent: "#241003", danger: "#ff8f8f", mute: "#ff5d4a", track: "#0f0908", meterLo: "#ff9d61", meterHi: "#ff8f8f", cap: "#fff3ea",
            popup: "#3a2822", navOn: "#3a2822", edge: "#2effffff",
            chan: ["#ff9d61","#83cdc4","#e0699b","#8fb84a","#e0c27e","#7fa7ff","#c78df5","#f08a5d","#d4a463"] },
        daylight: { label: qsTr("Daylight"), about: qsTr("Light and calm, for a bright room"), light: true,
            bg: "#e4eaf2", rail: "#d8e0eb", panel: "#fbfcfe", panel2: "#f1f4fa", well: "#eef2f7",
            border: "#bcc8d8", text: "#172233", dim: "#4b596d", faint: "#536074", accent: "#1f56c4", accent2: "#0a6f6a",
            onAccent: "#ffffff", danger: "#b3261e", mute: "#d93a3f", track: "#cfd8e5", meterLo: "#1f56c4", meterHi: "#b3261e", cap: "#ffffff",
            popup: "#e9eef6", navOn: "#e9eef6", edge: "#33000000",
            chan: ["#1f56c4","#0a6f6a","#c9562a","#a83d85","#2f8a40","#a87610","#6a5ae0","#0f7fc0","#c9403f"] },
        console: { label: qsTr("Console"), about: qsTr("Dark grey with green, like a mixing desk"), light: false,
            bg: "#17191b", rail: "#101213", panel: "#26292c", panel2: "#2f3236", well: "#1e2023",
            border: "#4c5257", text: "#f0f1ee", dim: "#b9bdb8", faint: "#a9ada8", accent: "#8be36b", accent2: "#7cc8ee",
            onAccent: "#0c1c06", danger: "#ff9a90", mute: "#ff5a50", track: "#0b0c0d", meterLo: "#8be36b", meterHi: "#ff9a90", cap: "#e9e7e1",
            popup: "#363a3e", navOn: "#363a3e", edge: "#2effffff",
            chan: ["#8be36b","#7cc8ee","#ffb866","#f58fb8","#e6d56a","#c9a2ff","#ff9a90","#6fd6b4","#d9d6cf"] }
    })
    // Text colours (text, dim, faint, accent, accent2, danger) reach 4.5:1 on
    // every surface they're drawn on, at 11-12 px too. `mute` is the red of a
    // muted fader button: a shape, not text, so it keeps each style's own red.
    // popup: a drop-down list. navOn: the open page's button in the side
    // rail. edge: the thin edge round the window with our own title bar.
    // closeBg / closeInk: the title bar's close button under the pointer.
    readonly property var c: styles[name] || styles.lantern
    // The (?) whose bubble is open: opening another one closes it, so two
    // bubbles never lie on top of each other (Info.qml).
    property Item openInfo: null
    // The app's font: Manrope (shipped in assets/fonts, SIL Open Font
    // License), in every style. The project owner picked it on Dec 15 2026.
    readonly property string font: "Manrope"
    // How round cards are; what stands in them is a little less round.
    readonly property int radius: 16

    // Mouse-wheel steps for a control: whole notches, with touchpad scrolling
    // added up until it makes a notch. Takes the event, so the page around
    // the control doesn't scroll as well. `area` keeps the leftover in its
    // `wheelRest` property.
    function wheelSteps(area, e) {
        e.accepted = true
        var d = e.angleDelta.y !== 0 ? e.angleDelta.y : e.pixelDelta.y * 4
        area.wheelRest += d
        var n = area.wheelRest > 0 ? Math.floor(area.wheelRest / 120) : Math.ceil(area.wheelRest / 120)
        area.wheelRest -= n * 120
        return n
    }
}

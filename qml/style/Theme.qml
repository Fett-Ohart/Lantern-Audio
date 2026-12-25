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
        lantern: { label: qsTr("Lantern"), about: qsTr("Night blue with a warm amber light"), font: "Manrope",
            bg: "#141b26", bg2: "#141b26", rail: "#0f151e", panel: "#1d2735", panel2: "#243144", well: "#18202c",
            border: "#3a4a61", text: "#f1f4f8", dim: "#afbbcb", faint: "#9cabbe", accent: "#ffcb57", accent2: "#8fb8ff",
            onAccent: "#1f1703", danger: "#ff9a8b", mute: "#ff6f5e", track: "#0c1119", meterLo: "#ffcb57", meterHi: "#ff9a8b", cap: "#ffffff",
            popup: "#1d2735", navOn: "#2a384c", edge: "#2effffff", closeBg: "#d9363e", closeInk: "#ffffff",
            radius: 16, capRadius: 9, ledMeter: false, glow: false, metal: false, light: false, scribble: false, upper: false,
            chan: ["#ffcb57","#8fb8ff","#ff9f7a","#6fd6b4","#c9a2ff","#ffe08f","#7fd3f0","#f58fb8","#a9d977"] },
        midnight: { label: qsTr("Midnight"), about: qsTr("Deep blue glass with soft neon"), font: "Manrope",
            bg: "#0b1024", bg2: "#1a0f3d", rail: "#0a0d1e", panel: "#12ffffff", panel2: "#0affffff", well: "#08ffffff",
            border: "#22ffffff", text: "#eef0ff", dim: "#a6acd6", faint: "#9196b8", accent: "#3fe0ff", accent2: "#ff5fd2",
            onAccent: "#0b1024", danger: "#ff6088", mute: "#ff4f7b", track: "#55000000", meterLo: "#3fe0ff", meterHi: "#ff5fd2", cap: "#ffffff",
            popup: "#1a1f45", navOn: "#243fe0ff", edge: "#2effffff", closeBg: "#d9363e", closeInk: "#ffffff",
            radius: 16, capRadius: 9, ledMeter: false, glow: true, metal: false, light: false, scribble: false, upper: false,
            chan: ["#3fe0ff","#ff5fd2","#8c7bff","#4dffb5","#ffb547","#ff6b6b","#5fa8ff","#d68cff","#7af0ff"] },
        ember: { label: qsTr("Ember"), about: qsTr("Warm dark with a soft brass accent"), font: "Manrope",
            bg: "#15120e", bg2: "#1b1712", rail: "#100d0a", panel: "#231d17", panel2: "#2b241c", well: "#1b1712",
            border: "#3a3026", text: "#f4ece1", dim: "#aea092", faint: "#9b8b7a", accent: "#d4a463", accent2: "#e8c890",
            onAccent: "#1b140c", danger: "#ff5d4a", mute: "#ff5d4a", track: "#120f0b", meterLo: "#c9a06a", meterHi: "#d97a5c", cap: "#fff4e0",
            popup: "#1b1712", navOn: "#24d4a463", edge: "#2effffff", closeBg: "#d9363e", closeInk: "#ffffff",
            radius: 14, capRadius: 5, ledMeter: false, glow: false, metal: false, light: false, scribble: false, upper: false,
            chan: ["#d4a463","#d98b6a","#56c7b8","#e0699b","#8fb84a","#e0c27e","#7fa7ff","#c78df5","#f08a5d"] },
        daylight: { label: qsTr("Daylight"), about: qsTr("Soft light grey, easy on the eyes"), font: "Manrope",
            bg: "#d8dde5", bg2: "#d1d7e0", rail: "#e1e5eb", panel: "#e7eaef", panel2: "#dde2e9", well: "#dde2e9",
            border: "#c3cad5", text: "#1c2430", dim: "#4a5767", faint: "#525d6c", accent: "#0f4ac0", accent2: "#0c40a5",
            onAccent: "#ffffff", danger: "#b51a1f", mute: "#e5484d", track: "#c9d0da", meterLo: "#2fb67a", meterHi: "#f0a030", cap: "#f0f2f5",
            popup: "#e7eaef", navOn: "#240f4ac0", edge: "#33000000", closeBg: "#d9363e", closeInk: "#ffffff",
            radius: 14, capRadius: 6, ledMeter: false, glow: false, metal: false, light: true, scribble: false, upper: false,
            chan: ["#2f6fed","#ef6c3a","#12a5a0","#c94fa0","#3ea34f","#e2a11b","#6a5ae0","#0f8fd8","#e0504f"] },
        console: { label: qsTr("Console"), about: qsTr("Analogue mixing desk: metal faders, LED meters"), font: "Manrope",
            bg: "#1a1b1d", bg2: "#202225", rail: "#141516", panel: "#34373c", panel2: "#2a2c30", well: "#1f2124",
            border: "#4a4e55", text: "#e9e6df", dim: "#bdb9b0", faint: "#bab8b3", accent: "#7dff6a", accent2: "#c8ff9c",
            onAccent: "#111111", danger: "#ff9d97", mute: "#ff3b30", track: "#0c0d0e", meterLo: "#59e85a", meterHi: "#ff3b30", cap: "#d9d6cf",
            popup: "#202225", navOn: "#2d3a2b", edge: "#2effffff", closeBg: "#d9363e", closeInk: "#ffffff",
            radius: 14, capRadius: 4, ledMeter: true, glow: false, metal: true, light: false, scribble: true, upper: true,
            chan: ["#e8e3d6","#e8e3d6","#e8e3d6","#e8e3d6","#e8e3d6","#e8e3d6","#e8e3d6","#e8e3d6","#e8e3d6"] }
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
    readonly property string font: c.font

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

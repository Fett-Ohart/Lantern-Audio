// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Shown over every page while the mixer's mic is unplugged and another
// Beacn mic is there. The other one never goes live by itself: that's the
// person's choice, made here (or on the Devices page).
import QtQuick
import LanternAudio

Rectangle {
    id: gone
    property bool demo: false
    readonly property var t: Theme.c
    readonly property var other: { const m = JSON.parse(SoundHub.mics_json || "[]"); return m.length > 0 ? m[0] : null }
    visible: !demo && SoundHub.mic_gone && other !== null && SoundHub.state === "on"
    width: line.width + 36; height: 56; radius: Math.min(t.radius, 14)
    color: t.bg; border.color: t.danger
    // Clicks on it don't reach the page underneath.
    MouseArea { anchors.fill: parent }
    Row {
        id: line
        x: 18; anchors.verticalCenter: parent.verticalCenter; spacing: 16
        Txt {
            objectName: "micgone:text"
            text: qsTr("Your mic is unplugged, so nobody hears you."); anchors.verticalCenter: parent.verticalCenter
        }
        PillButton {
            objectName: "micgone:use"
            text: gone.other ? qsTr("Use %1").arg(gone.other.label) : ""
            onClicked: if (gone.other) SoundHub.pick_mic(gone.other.name)
        }
    }
}

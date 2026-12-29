// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Shown over every page while the mixer's mic is unplugged and another
// one is there (Beacn's first). The other one never goes live by itself: that's the
// person's choice, made here (or on the Devices page).
import QtQuick
import LanternAudio

Rectangle {
    id: gone
    property bool demo: false
    readonly property var t: Theme.c
    readonly property var other: { const m = JSON.parse(SoundHub.mics_json || "[]"); return m.length > 0 ? m[0] : null }
    readonly property bool missing: SoundHub.mic_gone && other !== null
    // Let go of while it was muted: there's no mute button left for it.
    readonly property bool leftMuted: !missing && SoundHub.mic_left_muted
    visible: !demo && (missing || leftMuted) && SoundHub.state === "on"
    width: line.width + 36; height: 56; radius: 14
    color: t.bg; border.color: t.danger
    // Clicks on it don't reach the page underneath.
    MouseArea { anchors.fill: parent }
    Row {
        id: line
        x: 18; anchors.verticalCenter: parent.verticalCenter; spacing: 16
        Txt {
            objectName: "micgone:text"
            text: gone.leftMuted ? qsTr("The mic you stopped using is still muted, for every app.")
                : gone.other && gone.other.other && /beacn/i.test(gone.other.name) ? qsTr("Lantern has no mic right now, so nobody hears you.")
                : qsTr("Your mic is unplugged, so nobody hears you."); anchors.verticalCenter: parent.verticalCenter
        }
        PillButton {
            objectName: "micgone:use"
            text: gone.leftMuted ? qsTr("Unmute it") : gone.other ? qsTr("Use %1").arg(gone.other.label) : ""
            onClicked: if (gone.leftMuted) SoundHub.set_mic_muted(false); else if (gone.other) MixState.pickMic(gone.other.name)
        }
    }
}

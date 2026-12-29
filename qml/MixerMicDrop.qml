// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Which mic the mixer's Mic channel hears: Beacn's first, then every other
// one the computer has. None of the others is listened to before it's picked
// here, and the last line lets go of it again. (With a Beacn mic there,
// picking that one does: it would be the mixer's mic at once.)
import QtQuick
import LanternAudio

Drop {
    id: d
    property var devices: []
    readonly property var none: ({ name: "", label: qsTr("None of these") })
    readonly property var list: MixState.canLetGo ? MixState.mics.concat([none]) : MixState.mics
    // Two Mics have the same label in the sound settings, so name them as
    // the cards do.
    function label(m) {
        if (m.other === true || m.name === "") return m.label
        const dev = devices.find((q) => q.demo !== true && q.serial !== "" && m.name.indexOf(q.serial) >= 0)
        return dev ? dev.title : m.label
    }
    width: 300; implicitHeight: 32; size: 12; textColor: Theme.c.text
    Accessible.name: qsTr("Mic in the mixer")
    model: list.map((m) => label(m))
    currentIndex: list.findIndex((m) => m.name !== "" && m.name === SoundHub.mic_from)
    onActivated: (i) => MixState.pickMic(list[i].name)
}

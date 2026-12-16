// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Shown on a device page when there's no suitable device to show.
import QtQuick
import LanternAudio

Column {
    id: es
    property string what: "a Beacn Mic or Studio"
    signal tryDemo()
    readonly property var t: Theme.c
    objectName: "emptystate"
    spacing: 14; width: 520
    Txt { width: parent.width; horizontalAlignment: Text.AlignHCenter; font.pixelSize: 20; text: "Nothing to show yet" }
    // In demo mode with every pretend device unplugged, the button brings
    // the pretend devices back instead of offering demo mode again.
    Txt { width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: es.t.dim
        text: DeviceHub.demo ? "Plug in " + es.what + " to use this page, or a pretend one on the Devices page."
                             : "Plug in " + es.what + " to use this page. To look around without any hardware, try demo mode." }
    PillButton { anchors.horizontalCenter: parent.horizontalCenter; text: DeviceHub.demo ? "Bring back the pretend devices" : "Try demo mode"; primary: true; onClicked: es.tryDemo() }
}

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
    Txt { width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: es.t.dim
        text: "Plug in " + es.what + " to use this page. To look around without any hardware, try demo mode." }
    PillButton { anchors.horizontalCenter: parent.horizontalCenter; text: "Try demo mode"; primary: true; onClicked: es.tryDemo() }
}

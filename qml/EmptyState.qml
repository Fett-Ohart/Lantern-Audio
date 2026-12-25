// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Shown on a device page when there's no suitable device to show.
import QtQuick
import LanternAudio

Column {
    id: es
    property string what: qsTr("a Beacn Mic or Studio")
    signal tryDemo()
    readonly property var t: Theme.c
    objectName: "emptystate"
    spacing: 14; width: 520
    Txt { width: parent.width; horizontalAlignment: Text.AlignHCenter; font.pixelSize: 20; text: qsTr("Nothing to show yet") }
    // In demo mode with the pretend Mic unplugged, the button plugs in a
    // pretend one instead of offering demo mode again (the other pretend
    // devices and any demo changes stay as they are).
    Txt { width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: es.t.dim
        text: DeviceHub.demo ? qsTr("Plug in ") + es.what + qsTr(" to use this page, or a pretend one.")
                             : qsTr("Plug in ") + es.what + qsTr(" to use this page. To look around without any hardware, try demo mode.") }
    PillButton {
        objectName: "emptyplug"
        anchors.horizontalCenter: parent.horizontalCenter; primary: true
        text: DeviceHub.demo ? qsTr("Plug in a pretend Mic") : qsTr("Try demo mode")
        onClicked: { if (DeviceHub.demo) DeviceHub.demo_plug("mic"); else es.tryDemo() }
    }
}

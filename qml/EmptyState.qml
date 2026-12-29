// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Shown on a device page when there's no suitable device to show.
import QtQuick
import LanternAudio

Column {
    id: es
    property string what: qsTr("a Beacn Mic or Studio")
    // There's one, but it can't be used (locked, or another program has it).
    property var devices: []
    readonly property var stuck: devices.find((d) => (d.kind === "mic" || d.kind === "studio") && d.error !== "")
    // Offer the computer's other mics too, to pick from.
    property bool pickOther: false
    signal tryDemo()
    signal openDevices()
    readonly property var t: Theme.c
    objectName: "emptystate"
    spacing: 14; width: 520
    Txt { width: parent.width; horizontalAlignment: Text.AlignHCenter; font.pixelSize: 20; text: es.stuck ? qsTr("Your mic is plugged in, but Lantern can't use it yet") : qsTr("Nothing to show yet") }
    // In demo mode with the pretend Mic unplugged, the button plugs in a
    // pretend one instead of offering demo mode again (the other pretend
    // devices and any demo changes stay as they are).
    Txt { width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: es.t.dim
        text: es.stuck ? es.stuck.error : DeviceHub.demo ? qsTr("Plug in ") + es.what + qsTr(" to use this page, or a pretend one.")
                             : qsTr("Plug in ") + es.what + qsTr(" to use this page. To look around without any hardware, try demo mode.") }
    Txt { visible: others.visible; width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: es.t.dim; text: qsTr("Or use another mic you have. Lantern doesn't listen to any of them before you pick one.") }
    MixerMicDrop { id: others; objectName: "emptymic"; visible: es.pickOther && !DeviceHub.demo && MixState.otherMics.length > 0; devices: es.devices; anchors.horizontalCenter: parent.horizontalCenter }
    PillButton { objectName: "emptydevices"; visible: !!es.stuck; anchors.horizontalCenter: parent.horizontalCenter; primary: true; text: qsTr("Open Devices"); onClicked: es.openDevices() }
    PillButton {
        objectName: "emptyplug"; visible: !es.stuck
        anchors.horizontalCenter: parent.horizontalCenter; primary: true
        text: DeviceHub.demo ? qsTr("Plug in a pretend Mic") : qsTr("Try demo mode")
        onClicked: { if (DeviceHub.demo) DeviceHub.demo_plug("mic"); else es.tryDemo() }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The top of a device page: the page title and which device it's showing.
// Only devices of the listed kinds that work are offered. If the picked
// device is the wrong kind, or busy or locked, the first suitable one is
// picked; if there is none, `ready` is false and the page shows `EmptyState`
// instead.
import QtQuick
import LanternAudio

Item {
    id: dp
    property string title: ""
    property var kinds: ["mic", "studio"]
    property var devices: []
    readonly property var t: Theme.c
    readonly property var suitable: devices.filter((d) => kinds.indexOf(d.kind) >= 0 && d.error === "")
    readonly property var current: suitable.find((d) => d.id === DeviceHub.current_id)
    // The picked device is one of the suitable ones: the right kind, and
    // not busy or locked (those have no settings to show).
    readonly property bool ready: suitable.length > 0 && current !== undefined
    width: parent ? parent.width : 600; height: 58

    function fix() {
        if (!visible || suitable.length === 0) return
        if (current === undefined) DeviceHub.select(suitable[0].id)
    }
    // Picking changes the device list, so do it just after the current
    // update has finished rather than in the middle of it.
    onVisibleChanged: Qt.callLater(fix)
    onSuitableChanged: Qt.callLater(fix)
    onCurrentChanged: Qt.callLater(fix)
    Connections { target: DeviceHub; function onCurrent_kindChanged() { Qt.callLater(dp.fix) } }

    Txt { x: 24; y: 14; text: dp.title; font.pixelSize: 26; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
    Row {
        visible: dp.suitable.length > 0
        anchors.right: parent.right; anchors.rightMargin: 24; y: 12; spacing: 10
        Rectangle {
            visible: dp.current !== undefined && dp.current.demo === true
            anchors.verticalCenter: parent.verticalCenter
            width: tag.width + 16; height: 22; radius: 11; color: Qt.alpha(dp.t.accent2, 0.18)
            Txt { id: tag; anchors.centerIn: parent; text: qsTr("Pretend"); font.pixelSize: 12; color: dp.t.accent2 }
        }
        Drop {
            objectName: "devicepicker"
            width: 280; implicitHeight: 36; size: 13; textColor: dp.t.text
            model: dp.suitable.map((d) => d.name !== "" ? d.name + "  ·  " + d.model : d.kind === "other" ? d.title : d.title + "  ·  " + d.serial)
            currentIndex: dp.suitable.findIndex((d) => d.id === DeviceHub.current_id)
            onActivated: (i) => DeviceHub.select(dp.suitable[i].id)
        }
    }
}

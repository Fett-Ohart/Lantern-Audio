// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The firmware Update button on a device card, with its progress bar and a
// line of plain words. Everything else happens out of sight: no windows,
// no prompts. Stop works until the device itself is being updated.
import QtQuick
import LanternAudio

Column {
    id: fw
    required property var device
    readonly property var t: Theme.c
    readonly property bool mine: FirmwareUpdate.device_id === device.id
    readonly property bool running: FirmwareUpdate.busy && mine
    readonly property bool done: !FirmwareUpdate.busy && mine && FirmwareUpdate.outcome !== ""
    objectName: "firmware:" + device.id
    spacing: 6
    width: parent ? parent.width : 200

    PillButton {
        objectName: "fwupdate:" + fw.device.id
        visible: !fw.running && !fw.done && !FirmwareUpdate.busy
        text: "Update firmware"
        height: 28
        Accessible.description: "Checks for newer firmware for this " + fw.device.model + " and installs it"
        onClicked: FirmwareUpdate.start(fw.device.id, fw.device.model, fw.device.serial, fw.device.firmware)
    }

    // The bar. While there's no telling how far along it is, a short piece
    // slides back and forth.
    Rectangle {
        id: bar
        objectName: "fwbar:" + fw.device.id
        visible: fw.running
        width: parent.width; height: 6; radius: 3; color: fw.t.track
        clip: true
        Accessible.role: Accessible.ProgressBar
        Accessible.name: FirmwareUpdate.text
        Rectangle {
            visible: FirmwareUpdate.progress >= 0
            width: Math.max(bar.radius * 2, bar.width * Math.min(1, FirmwareUpdate.progress)); height: bar.height
            radius: bar.radius; color: fw.t.accent
            Behavior on width { NumberAnimation { duration: 200 } }
        }
        Rectangle {
            id: slider
            visible: FirmwareUpdate.progress < 0
            width: bar.width * 0.3; height: bar.height; radius: bar.radius; color: fw.t.accent
            SequentialAnimation on x {
                running: slider.visible; loops: Animation.Infinite
                NumberAnimation { from: -slider.width; to: bar.width; duration: 1200; easing.type: Easing.InOutQuad }
            }
        }
    }
    Txt {
        objectName: "fwtext:" + fw.device.id
        visible: fw.running
        text: FirmwareUpdate.text
        color: fw.t.dim; font.pixelSize: 12; width: parent.width; wrapMode: Text.WordWrap
    }
    Txt {
        id: stop
        objectName: "fwstop:" + fw.device.id
        visible: fw.running && FirmwareUpdate.can_cancel
        text: "Stop"; font.pixelSize: 11; color: stopArea.containsMouse || stop.activeFocus ? fw.t.accent : fw.t.faint
        MouseArea { id: stopArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
            onClicked: FirmwareUpdate.cancel() }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: "Stop the firmware update"
        Accessible.onPressAction: FirmwareUpdate.cancel()
        Keys.onSpacePressed: FirmwareUpdate.cancel()
        Keys.onReturnPressed: FirmwareUpdate.cancel()
    }
    Txt {
        objectName: "fwmessage:" + fw.device.id
        visible: fw.done
        text: FirmwareUpdate.message
        color: FirmwareUpdate.outcome === "failed" ? fw.t.danger : fw.t.dim
        font.pixelSize: 12; width: parent.width; wrapMode: Text.WordWrap
    }
    Txt {
        id: close
        objectName: "fwclose:" + fw.device.id
        visible: fw.done
        text: "OK"; font.pixelSize: 11; color: closeArea.containsMouse || close.activeFocus ? fw.t.accent : fw.t.faint
        MouseArea { id: closeArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
            onClicked: FirmwareUpdate.dismiss() }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: "Close the firmware update note"
        Accessible.onPressAction: FirmwareUpdate.dismiss()
        Keys.onSpacePressed: FirmwareUpdate.dismiss()
        Keys.onReturnPressed: FirmwareUpdate.dismiss()
    }
}

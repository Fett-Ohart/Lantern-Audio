// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// An on/off switch. Tied to a device setting when `key` is set; otherwise
// it just shows `checked` and sends `toggled`.
import QtQuick
import LanternAudio

Item {
    id: sw
    property string key: ""
    property string alsoKey: ""        // gets the same value (one EQ for both ears)
    property string label: ""
    property string help: ""           // a plain explanation behind a small (?)
    property string helpName: ""
    property bool checked: false
    signal toggled(bool on)
    readonly property var t: Theme.c
    readonly property bool bound: key !== ""
    readonly property bool on: bound ? ({ r: DeviceHub.revision, v: DeviceHub.value(key) }).v === 1 : checked
    readonly property bool enabledHere: bound ? ({ r: DeviceHub.revision, v: DeviceHub.has(key) }).v : true
    objectName: bound ? "toggle:" + key : ""
    implicitWidth: track.width + (label ? labelText.implicitWidth + 10 : 0) + (help ? helpIcon.width + 8 : 0)
    implicitHeight: 24
    opacity: enabledHere ? 1 : 0.4

    function flip() {
        if (!enabledHere) return false
        if (bound) {
            var v = on ? 0 : 1
            var ok = DeviceHub.set_value(key, v)
            if (ok && alsoKey !== "") ok = DeviceHub.set_value(alsoKey, v)
            return ok
        }
        toggled(!checked)
        return true
    }

    Rectangle {
        id: track
        width: 40; height: 22; radius: 11; anchors.verticalCenter: parent.verticalCenter
        color: sw.on ? sw.t.accent : sw.t.track
        border.color: sw.t.border
        Rectangle {
            width: 16; height: 16; radius: 8; y: 3; x: sw.on ? 21 : 3
            color: sw.on ? sw.t.onAccent : sw.t.cap
            Behavior on x { NumberAnimation { duration: 110 } }
        }
    }
    Txt { id: labelText; visible: sw.label !== ""; text: sw.label; x: track.width + 10; anchors.verticalCenter: parent.verticalCenter; color: sw.t.text }
    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: sw.flip() }
    activeFocusOnTab: true
    Accessible.role: Accessible.CheckBox
    Accessible.name: sw.label !== "" ? sw.label : (sw.helpName !== "" ? sw.helpName : sw.key)
    Accessible.checkable: true
    Accessible.checked: sw.on
    Accessible.onPressAction: sw.flip()
    Accessible.onToggleAction: sw.flip()
    Keys.onSpacePressed: sw.flip()
    Keys.onReturnPressed: sw.flip()
    Keys.onEnterPressed: sw.flip()
    Rectangle {
        objectName: "focusring"
        visible: sw.activeFocus; anchors.fill: track; anchors.margins: -3; radius: track.radius + 3
        color: "transparent"; border.width: 1; border.color: sw.t.accent
    }
    Info {
        id: helpIcon
        text: sw.help; name: sw.helpName
        x: (sw.label !== "" ? labelText.x + labelText.implicitWidth : track.width) + 8
        anchors.verticalCenter: parent.verticalCenter
    }
}

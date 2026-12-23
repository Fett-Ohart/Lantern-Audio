// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A small vertical slider for one EQ band, tied to a device setting.
// `alsoKey` gets the same value (used when both ears share one EQ).
import QtQuick
import LanternAudio

Item {
    id: bs
    property string key: ""
    property string alsoKey: ""
    property string label: ""
    readonly property var t: Theme.c
    readonly property var spec: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec(bs.key)) }).v
    readonly property real value: ({ r: DeviceHub.revision, v: DeviceHub.value(bs.key) }).v
    readonly property real pos: (value - spec.min) / (spec.max - spec.min)
    objectName: "band:" + key
    width: 36; height: 150

    function setValue(v) {
        var s = spec.step > 0 ? spec.step : 0.5
        v = Math.max(spec.min, Math.min(spec.max, Math.round(v / s) * s))
        var ok = DeviceHub.set_value(bs.key, v)
        if (ok && bs.alsoKey !== "") ok = DeviceHub.set_value(bs.alsoKey, v)
        return ok
    }

    // Tab reaches it; Up and Down move it half a dB, like a wheel notch.
    function nudge(steps) { setValue(value + steps * 0.5) }
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: bs.label !== "" ? bs.label : (bs.spec.label || qsTr("EQ band"))
    Accessible.description: (bs.value > 0 ? "+" : "") + bs.value.toFixed(1) + qsTr(" dB")
    Accessible.onIncreaseAction: nudge(1)
    Accessible.onDecreaseAction: nudge(-1)
    Keys.onUpPressed: nudge(1)
    Keys.onDownPressed: nudge(-1)
    Rectangle {
        objectName: "focusring"
        visible: bs.activeFocus; anchors.fill: parent; anchors.margins: -2; radius: 6
        color: "transparent"; border.width: 1; border.color: bs.t.accent
    }

    Txt { anchors.horizontalCenter: parent.horizontalCenter; text: (bs.value > 0 ? "+" : "") + bs.value.toFixed(1); font.pixelSize: 10; color: bs.activeFocus ? bs.t.accent : bs.t.dim }
    Rectangle {
        id: slot
        y: 18; height: 104; width: 4; radius: 2; anchors.horizontalCenter: parent.horizontalCenter; color: bs.t.track
        Rectangle { y: parent.height / 2; width: 12; height: 1; x: -4; color: bs.t.faint }
        Rectangle {
            width: parent.width; radius: 2; color: bs.t.accent
            y: Math.min(parent.height / 2, parent.height * (1 - bs.pos))
            height: Math.abs(parent.height * (bs.pos - 0.5))
        }
        Rectangle {
            width: 16; height: 8; radius: Theme.c.capRadius; x: -6
            y: slot.height * (1 - bs.pos) - 4
            color: bs.t.cap; border.color: bs.t.border
        }
        MouseArea {
            anchors.fill: parent; anchors.margins: -12
            cursorShape: Qt.SizeVerCursor
            preventStealing: true
            property real wheelRest: 0
            function set(y) { bs.setValue(bs.spec.min + (1 - (y - 12) / slot.height) * (bs.spec.max - bs.spec.min)) }
            // Takes focus like a knob, so the arrow keys then move this band.
            onPressed: (e) => { bs.forceActiveFocus(); set(e.y) }
            onPositionChanged: (e) => { if (pressed) set(e.y) }
            onDoubleClicked: bs.setValue(0)
            onWheel: (e) => { var n = Theme.wheelSteps(this, e); if (n !== 0) bs.setValue(bs.value + n * 0.5) }
        }
    }
    Txt { anchors.horizontalCenter: parent.horizontalCenter; y: 130; text: bs.label; font.pixelSize: 10; color: bs.t.faint }
}

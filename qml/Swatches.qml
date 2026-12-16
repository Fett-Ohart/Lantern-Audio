// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A row of colours to pick from, tied to a colour setting.
import QtQuick
import LanternAudio

Row {
    id: sw
    property string key: ""
    readonly property var t: Theme.c
    readonly property int current: { DeviceHub.revision; return Math.round(DeviceHub.value(sw.key)) }
    readonly property var colours: [0x3fe0ff, 0xff5fd2, 0x8c7bff, 0x4dffb5, 0xffb547, 0xff6b6b, 0x5fa8ff, 0xffffff, 0xd4a463, 0x7dff6a, 0xff3b30]
    objectName: "swatches:" + key
    spacing: 7
    function hex(n) { var s = n.toString(16); while (s.length < 6) s = "0" + s; return "#" + s }
    function pick(n) { return DeviceHub.set_value(sw.key, n) }
    Repeater {
        model: sw.colours
        Rectangle {
            required property var modelData
            readonly property bool chosen: sw.current === modelData
            width: 24; height: 24; radius: 12
            color: sw.hex(modelData)
            border.width: chosen ? 3 : 1
            border.color: chosen ? sw.t.text : sw.t.border
            MouseArea { anchors.fill: parent; anchors.margins: -2; cursorShape: Qt.PointingHandCursor; onClicked: sw.pick(parent.modelData) }
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A row of colours to pick from, tied to a colour setting.
import QtQuick
import LanternAudio

Row {
    id: sw
    property string key: ""
    readonly property var t: Theme.c
    readonly property int current: ({ r: DeviceHub.revision, v: Math.round(DeviceHub.value(sw.key)) }).v
    readonly property var colours: [0x3fe0ff, 0xff5fd2, 0x8c7bff, 0x4dffb5, 0xffb547, 0xff6b6b, 0x5fa8ff, 0xffffff, 0xd4a463, 0x7dff6a, 0xff3b30]
    // What a screen reader says for each colour, in the same order.
    readonly property var colourNames: [qsTr("Cyan"), qsTr("Pink"), qsTr("Violet"), qsTr("Mint"), qsTr("Amber"), qsTr("Coral"), qsTr("Sky blue"), qsTr("White"), qsTr("Brass"), qsTr("Green"), qsTr("Red")]
    objectName: "swatches:" + key
    spacing: 7
    function hex(n) { var s = n.toString(16); while (s.length < 6) s = "0" + s; return "#" + s }
    function pick(n) { return DeviceHub.set_value(sw.key, n) }
    Repeater {
        model: sw.colours
        Rectangle {
            id: swatch
            required property var modelData
            required property int index
            readonly property bool chosen: sw.current === modelData
            width: 24; height: 24; radius: 12
            color: sw.hex(modelData)
            border.width: chosen ? 3 : 1
            border.color: chosen ? sw.t.text : sw.t.border
            MouseArea { anchors.fill: parent; anchors.margins: -2; cursorShape: Qt.PointingHandCursor; onClicked: sw.pick(parent.modelData) }
            activeFocusOnTab: true
            Accessible.role: Accessible.RadioButton
            Accessible.name: sw.colourNames[swatch.index] + qsTr(", colour ") + (swatch.index + 1) + qsTr(" of ") + sw.colours.length
            Accessible.checkable: true
            Accessible.checked: swatch.chosen
            Accessible.onPressAction: sw.pick(swatch.modelData)
            Keys.onSpacePressed: sw.pick(swatch.modelData)
            Keys.onReturnPressed: sw.pick(swatch.modelData)
            Keys.onEnterPressed: sw.pick(swatch.modelData)
            Rectangle {
                visible: swatch.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: width / 2
                color: "transparent"; border.width: 1; border.color: sw.t.accent
            }
        }
    }
}

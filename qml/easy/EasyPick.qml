// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Two or three choices side by side, one of them picked ("Lanterns", "List").
import QtQuick
import LanternAudio

Rectangle {
    id: p
    property var choices: []
    property int current: 0
    property string says: ""           // what is picked here, for screen readers
    signal picked(int i)
    width: row.width + 6; height: Look.px(38) + 6; radius: Look.px(14); color: Look.c.well
    Row {
        id: row
        x: 3; y: 3
        Repeater {
            model: p.choices
            Rectangle {
                id: one
                required property string modelData
                required property int index
                readonly property bool on: p.current === index
                objectName: p.objectName + ":" + index
                width: words.implicitWidth + Look.px(34); height: Look.px(38); radius: Look.px(11)
                color: on ? Look.c.accent : "transparent"
                function go() { p.picked(index) }
                activeFocusOnTab: true
                Accessible.role: Accessible.RadioButton
                Accessible.name: (p.says !== "" ? p.says + ": " : "") + modelData
                Accessible.checkable: true
                Accessible.checked: on
                Accessible.onPressAction: go()
                Keys.onSpacePressed: go()
                Keys.onReturnPressed: go()
                Keys.onEnterPressed: go()
                EasyText { id: words; anchors.centerIn: parent; text: one.modelData; size: 14; strong: true; color: one.on ? Look.c.onAccent : Look.c.dim }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: one.go() }
                EasyRing { on: one.activeFocus }
            }
        }
    }
}

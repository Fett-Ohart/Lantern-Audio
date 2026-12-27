// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// An on/off switch with its words, in the Simple view.
import QtQuick
import LanternAudio

Item {
    id: s
    property string text: ""
    property bool checked: false
    signal toggled(bool on)
    implicitWidth: track.width + Look.px(10) + words.implicitWidth; implicitHeight: Look.px(40)
    opacity: enabled ? 1 : 0.45
    function flip() { if (enabled) toggled(!checked) }
    activeFocusOnTab: enabled
    Accessible.role: Accessible.CheckBox
    Accessible.name: text
    Accessible.checkable: true
    Accessible.checked: checked
    Accessible.onPressAction: flip()
    Accessible.onToggleAction: flip()
    Keys.onSpacePressed: flip()
    Keys.onReturnPressed: flip()
    Keys.onEnterPressed: flip()
    Rectangle {
        id: track
        width: Look.px(46); height: Look.px(26); radius: height / 2; anchors.verticalCenter: parent.verticalCenter
        color: s.checked ? Look.c.accent : Look.c.well
        border.color: s.checked ? Look.c.accent : Look.c.dim
        Rectangle {
            width: Look.px(20); height: width; radius: width / 2; anchors.verticalCenter: parent.verticalCenter
            x: s.checked ? parent.width - width - 3 : 3
            color: s.checked ? Look.c.onAccent : Look.c.dim
            Behavior on x { NumberAnimation { duration: 110 } }
        }
        EasyRing { on: s.activeFocus }
    }
    EasyText { id: words; text: s.text; font.weight: Font.DemiBold; x: track.width + Look.px(10); width: s.width - x; wrapMode: Text.WordWrap; anchors.verticalCenter: parent.verticalCenter }
    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: s.flip() }
}

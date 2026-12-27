// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A small slider for one loudness in dB, for a channel's extras. Drag,
// scroll or use the arrow keys; double-click puts it back to its rest.
import QtQuick
import LanternAudio

Item {
    id: s
    property string label: ""
    property real labelWidth: 110
    property real trackWidth: 170
    property real from: 0
    property real to: 1
    property real step: 1
    property real value: 0
    property real rest: NaN            // where a double-click puts it
    property bool plus: false          // a plus sign in front of boosts
    property bool dim: false
    signal moved(real v)
    readonly property var t: Theme.c
    readonly property real pos: Math.max(0, Math.min(1, (value - from) / (to - from)))
    property string shows: (plus && value > 0 ? "+" : "") + value.toFixed(step < 1 ? 1 : 0) + qsTr(" dB")
    width: labelWidth + 250; height: 20
    opacity: dim ? 0.5 : 1

    function setValue(v) {
        v = Math.max(from, Math.min(to, Math.round(v / step) * step))
        if (v !== value) moved(v)
    }
    function nudge(n) { setValue(value + n * step) }
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: s.label
    Accessible.description: s.shows
    Accessible.onIncreaseAction: nudge(1)
    Accessible.onDecreaseAction: nudge(-1)
    Keys.onRightPressed: nudge(1)
    Keys.onUpPressed: nudge(1)
    Keys.onLeftPressed: nudge(-1)
    Keys.onDownPressed: nudge(-1)
    Rectangle {
        visible: s.activeFocus; anchors.fill: parent; anchors.margins: -2; radius: 6
        color: "transparent"; border.width: 1; border.color: s.t.accent
    }

    Txt { text: s.label; font.pixelSize: 12; color: s.t.dim; anchors.verticalCenter: parent.verticalCenter; width: s.labelWidth - 6; elide: Text.ElideRight }
    Rectangle {
        id: slot
        x: s.labelWidth; width: s.trackWidth; height: 4; radius: 2; anchors.verticalCenter: parent.verticalCenter; color: s.t.track
        readonly property real mid: isNaN(s.rest) ? 0 : width * (s.rest - s.from) / (s.to - s.from)
        Rectangle { height: parent.height; radius: 2; color: s.t.accent; x: Math.min(slot.mid, slot.width * s.pos); width: Math.abs(slot.width * s.pos - slot.mid) }
        Rectangle { width: 8; height: 14; radius: 5; y: -5; x: slot.width * s.pos - 4; color: s.t.cap; border.color: s.t.border }
        MouseArea {
            anchors.fill: parent; anchors.margins: -8
            cursorShape: Qt.SizeHorCursor
            preventStealing: true
            function set(px) { s.setValue(s.from + (px - 8) / slot.width * (s.to - s.from)) }
            onPressed: (e) => { s.forceActiveFocus(); set(e.x) }
            onPositionChanged: (e) => { if (pressed) set(e.x) }
            onDoubleClicked: if (!isNaN(s.rest)) s.setValue(s.rest)
            onWheel: (e) => { const n = Theme.wheelSteps(this, e); if (n !== 0) s.nudge(n) }
        }
    }
    Txt { x: slot.x + slot.width + 12; text: s.shows; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter }
}

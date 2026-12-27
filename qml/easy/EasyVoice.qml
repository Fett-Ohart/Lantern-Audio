// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Your voice over the last seconds, as a row of bars.
import QtQuick
import LanternAudio

Row {
    id: v
    property real level: 0             // 0 to 1
    property bool running: true
    property int bars: 32
    property var past: []
    property real loudest: 0
    height: Look.px(40); spacing: 4
    Accessible.ignored: true
    onLevelChanged: loudest = Math.max(loudest, level)
    Timer {
        interval: 90; repeat: true; running: v.running && v.visible
        onTriggered: { const p = v.past.slice(1 - v.bars); p.push(Math.max(v.level, v.loudest)); v.loudest = 0; v.past = p }
    }
    Repeater {
        model: v.bars
        Rectangle {
            required property int index
            readonly property real l: v.past[index - v.bars + v.past.length] || 0
            width: 4; radius: 2; color: l > 0.35 ? Look.c.accent : Look.c.line; anchors.verticalCenter: parent.verticalCenter
            height: Math.max(4, v.height * Math.max(0, Math.min(1, (l - 0.25) / 0.7)))
        }
    }
}

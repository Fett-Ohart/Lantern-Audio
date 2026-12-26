// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A lantern you slide: the bar across it is the volume, and its light is how
// loud the sound is right now, up to the bar.
import QtQuick
import LanternAudio

Item {
    id: l
    property string says: ""
    property real value: 0             // 0 to 1
    property real level: 0
    property bool off: false
    readonly property real k: Look.size
    readonly property real glassTop: 46 * k
    readonly property real tall: 130 * k
    readonly property real handleAt: glassTop + tall * (1 - value)
    signal moved(real v)
    implicitWidth: 150 * k; implicitHeight: glassTop + tall + 22 * k
    function to(v) { l.moved(Math.max(0, Math.min(1, v))) }
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: says
    Accessible.description: Math.round(value * 100) + "%"
    Accessible.onIncreaseAction: to(value + 0.02)
    Accessible.onDecreaseAction: to(value - 0.02)
    Keys.onUpPressed: to(value + 0.02)
    Keys.onRightPressed: to(value + 0.02)
    Keys.onDownPressed: to(value - 0.02)
    Keys.onLeftPressed: to(value - 0.02)
    Keys.onPressed: (e) => {
        if (e.key === Qt.Key_PageUp) { to(value + 0.1); e.accepted = true }
        else if (e.key === Qt.Key_PageDown) { to(value - 0.1); e.accepted = true }
    }
    // The glass is one drawing, laid over the light: only a plain box
    // changes its height while sound plays.
    Item {
        x: 26 * l.k; width: 98 * l.k; y: l.glassTop; height: l.tall
        Rectangle { anchors.fill: parent; color: Look.c.well }
        Rectangle { y: parent.height * (1 - l.value); width: parent.width; height: parent.height - y; color: l.off ? Look.c.line : Look.c.accent; opacity: l.off ? 0.6 : 0.45 }
        Rectangle { visible: !l.off; width: parent.width; height: parent.height * l.value * Math.max(0, Math.min(1, l.level)); y: parent.height - height; color: Look.c.accent }
    }
    Canvas {
        id: glass
        width: parent.width; height: parent.height
        property color card: Look.c.panel
        property color line: Look.c.line
        property color hoop: Look.c.dim
        property color metal: Look.c.up
        property real k: l.k
        onCardChanged: requestPaint(); onLineChanged: requestPaint(); onHoopChanged: requestPaint(); onMetalChanged: requestPaint(); onKChanged: requestPaint()
        onPaint: {
            const g = getContext("2d"), t = 46, h = 130
            g.reset(); g.scale(k, k)
            // The card's colour over the two corners the slanted glass leaves.
            g.fillStyle = card
            g.beginPath(); g.moveTo(24, t - 1); g.lineTo(38, t - 1); g.lineTo(26, t + h); g.lineTo(24, t + h); g.closePath(); g.fill()
            g.beginPath(); g.moveTo(126, t - 1); g.lineTo(112, t - 1); g.lineTo(124, t + h); g.lineTo(126, t + h); g.closePath(); g.fill()
            g.strokeStyle = line; g.lineWidth = 2; g.lineJoin = "round"
            g.beginPath(); g.moveTo(38, t); g.lineTo(112, t); g.lineTo(124, t + h); g.lineTo(26, t + h); g.closePath(); g.stroke()
            g.strokeStyle = hoop; g.lineWidth = 4; g.lineCap = "round"
            g.beginPath(); g.arc(75, 28, 22, Math.PI, 0); g.stroke()
            function bar(x, y, w, h, r) { g.beginPath(); g.roundedRect(x, y, w, h, r, r); g.fillStyle = metal; g.fill(); g.strokeStyle = line; g.lineWidth = 1; g.stroke() }
            bar(35.5, 30.5, 79, 13, 6)
            bar(14.5, t + h + 3.5, 121, 14, 7)
        }
    }
    Rectangle {
        id: handle
        x: 19 * l.k; width: 112 * l.k; height: 26 * l.k; radius: height / 2; y: l.handleAt - height / 2
        color: Look.c.cap; border.color: Look.c.dim
        EasyText { anchors.centerIn: parent; text: Math.round(l.value * 100); size: 14; strong: true; color: "#1b2230" }
        EasyRing { on: l.activeFocus }
    }
    MouseArea {
        id: area
        x: 14 * l.k; width: 122 * l.k; y: l.glassTop - 14 * l.k; height: l.tall + 28 * l.k
        preventStealing: true; cursorShape: Qt.SizeVerCursor
        property real wheelRest: 0
        property real grip: 0
        function go(y) { l.to(1 - (y + area.y - grip - l.glassTop) / l.tall) }
        // Taking hold of the bar doesn't move it; a click beside it does.
        onPressed: (e) => { l.forceActiveFocus(Qt.MouseFocusReason); const off = e.y + area.y - l.handleAt; const held = Math.abs(off) <= handle.height / 2; grip = held ? off : 0; if (!held) go(e.y) }
        onPositionChanged: (e) => { if (pressed) go(e.y) }
        onWheel: (e) => { if (!Look.wheelIsFor(l)) { e.accepted = false; return } const n = Theme.wheelSteps(this, e); if (n !== 0) l.to(l.value + n * 0.02) }
    }
}

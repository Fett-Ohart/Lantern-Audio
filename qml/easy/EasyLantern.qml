// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A lantern you slide: the bar across it is the volume, and its light is how
// loud the sound is right now, up to the bar. A click on the bar, or Enter,
// lets you type the number.
import QtQuick
import QtQuick.Controls.Basic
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
    // Moving it by hand ends a glide.
    function to(v) { glide.stop(); l.moved(Math.max(0, Math.min(1, v))) }
    // To a typed number a little at a time, so it never jumps at anybody.
    function glideTo(v) { glide.goal = Math.max(0, Math.min(1, v)); glide.was = value; glide.restart() }
    readonly property bool gliding: glide.running
    Timer {
        id: glide
        property real goal: 0
        property real was: 0
        interval: 40; repeat: true
        onTriggered: {
            // Moved from somewhere else meanwhile: that wins.
            if (Math.abs(l.value - was) > 0.001) { stop(); return }
            const next = l.value < goal ? Math.min(goal, l.value + 0.02) : Math.max(goal, l.value - 0.02)
            l.moved(next)
            was = l.value
            if (next === goal) stop()
        }
    }
    readonly property alias typing: typed
    function type(first) { number.text = first === undefined ? Math.round(value * 100) : first; typed.open(); if (first === undefined) number.selectAll() }
    Popup {
        id: typed
        x: handle.x; y: handle.y; width: handle.width; height: handle.height; padding: 0; focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        onOpened: number.forceActiveFocus(Qt.PopupFocusReason)
        onClosed: if (number.took) { number.took = false; l.forceActiveFocus(Qt.PopupFocusReason) }
        background: Rectangle { radius: height / 2; color: Look.c.cap; border.width: 2; border.color: Look.c.accent }
        contentItem: TextInput {
            id: number
            objectName: l.objectName + ":number"
            property bool took: false
            function take() { const n = parseInt(text, 10); took = true; typed.close(); if (!isNaN(n)) l.glideTo(n / 100) }
            horizontalAlignment: TextInput.AlignHCenter; verticalAlignment: TextInput.AlignVCenter
            font.family: Theme.font; font.pixelSize: Look.px(14); font.weight: Font.Bold
            color: "#1b2230"; selectionColor: "#1b2230"; selectedTextColor: "#ffffff"
            maximumLength: 3; inputMethodHints: Qt.ImhDigitsOnly
            validator: RegularExpressionValidator { regularExpression: /[0-9]{0,3}/ }
            Accessible.name: qsTr("%1, type 0 to 100 and press Enter").arg(l.says)
            Keys.onReturnPressed: take()
            Keys.onEnterPressed: take()
        }
    }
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
    Keys.onReturnPressed: type()
    Keys.onEnterPressed: type()
    Keys.onPressed: (e) => {
        if (/^[0-9]$/.test(e.text)) { type(e.text); e.accepted = true }
        else if (e.key === Qt.Key_PageUp) { to(value + 0.1); e.accepted = true }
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
        // Pressed on the bar and not moved since: a click on it.
        property bool still: false
        property real from: 0
        function go(y) { l.to(1 - (y + area.y - grip - l.glassTop) / l.tall) }
        // Taking hold of the bar doesn't move it; a click beside it does.
        onPressed: (e) => { l.forceActiveFocus(Qt.MouseFocusReason); const off = e.y + area.y - l.handleAt; const held = Math.abs(off) <= handle.height / 2; grip = held ? off : 0; still = held; from = e.y; if (!held) go(e.y) }
        onPositionChanged: (e) => { if (still && Math.abs(e.y - from) < 4) return; still = false; if (pressed) go(e.y) }
        onReleased: if (still) { still = false; l.type() }
        onCanceled: still = false
        onWheel: (e) => { if (!Look.wheelIsFor(l)) { e.accepted = false; return } const n = Theme.wheelSteps(this, e); if (n !== 0) l.to(l.value + n * 0.02) }
    }
}

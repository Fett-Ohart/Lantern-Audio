// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A round knob tied to one device setting by its key. Drag up or down,
// scroll, or use the arrow keys to change it; double-click puts it back to
// its default. Range, steps and units come from the device interface.
import QtQuick
import LanternAudio

Item {
    id: k
    property string key: ""
    property string alsoKey: ""        // gets the same value (one EQ for both ears)
    property string label: ""          // empty: use the setting's own label
    property real size: 58
    property bool active: true         // false: shown dimmed (still works), e.g. gain on a cut filter
    readonly property var t: Theme.c
    // DeviceHub.revision (and current_id) carry no value of their own: they
    // only tell a binding to work itself out again. Never read one as a bare
    // statement ({ DeviceHub.revision; return ... }), as the comma form or
    // into an unused var: newer Qt (6.7 and later) compiles QML ahead of time
    // and drops such a read, and the binding then never updates. Put it in
    // the result instead: ({ r: DeviceHub.revision, v: ... }).v, or pass it
    // to a function as an argument, f(DeviceHub.revision).
    readonly property var spec: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec(k.key)) }).v
    readonly property real value: ({ r: DeviceHub.revision, v: DeviceHub.value(k.key) }).v
    readonly property real span: spec.max - spec.min
    readonly property real pos: span > 0 ? (value - spec.min) / span : 0
    readonly property bool enabledHere: ({ r: DeviceHub.revision, v: DeviceHub.has(k.key) }).v
    objectName: "knob:" + key
    // Wide enough for its title (Console's capitals are wider), up to a
    // limit so a row of knobs still fits; a longer title is cut short.
    width: Math.max(size + 10, 92, Math.min(Math.ceil(title.implicitWidth) + 4, 140)); height: size + 44
    opacity: enabledHere && active ? 1 : 0.4

    // Change the setting. The one place the knob writes, used by the mouse,
    // the wheel, the keys and the self-test.
    function setValue(v) {
        if (!enabledHere) return false
        var s = spec.step > 0 ? spec.step : span / 200
        v = Math.round((v - spec.min) / s) * s + spec.min
        v = Math.max(spec.min, Math.min(spec.max, v))
        var ok = DeviceHub.set_value(k.key, v)
        if (ok && k.alsoKey !== "") ok = DeviceHub.set_value(k.alsoKey, v)
        return ok
    }
    // A loudness goes up to its default a little at a time.
    function toDefault() {
        // (Both ears go up together the same way, with one EQ for both.)
        if (loudness && enabledHere && spec.default > value) {
            DeviceHub.ease_back(k.key, spec.default)
            if (k.alsoKey !== "") DeviceHub.ease_back(k.alsoKey, spec.default)
        }
        else setValue(spec.default)
    }
    function nudge(steps) { setValue(value + steps * (spec.step > 0 ? spec.step : span / 100)) }

    function text(v) {
        var u = spec.unit || ""
        var d = spec.step >= 1 ? 0 : (spec.step >= 0.1 ? 1 : 2)
        if (u === "Hz" && v >= 1000) return (v / 1000).toFixed(v >= 10000 ? 0 : 1) + qsTr(" kHz")
        if (u === ":1") return v.toFixed(1) + ":1"
        if (k.key === "headphones.balance") return v === 0 ? qsTr("Centre") : (v < 0 ? "L " + (-v).toFixed(0) : "R " + v.toFixed(0))
        return v.toFixed(d) + (u ? " " + u : "")
    }

    Txt {
        id: title
        objectName: "knobtitle"
        anchors.horizontalCenter: parent.horizontalCenter
        text: k.label || k.spec.label || ""
        font.pixelSize: 11; color: k.t.dim
        width: parent.width; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
    }
    Canvas {
        id: dial
        y: 16; anchors.horizontalCenter: parent.horizontalCenter
        width: k.size; height: k.size
        property real p: k.pos
        property color accent: k.t.accent
        property color track: k.t.track
        property color cap: k.t.metal ? "#c9c5bc" : (k.t.light ? "#f4f6f9" : k.t.panel2)
        onPChanged: requestPaint()
        onAccentChanged: requestPaint()
        onTrackChanged: requestPaint()
        onCapChanged: requestPaint()
        onPaint: {
            var g = getContext("2d"); g.reset()
            var cx = width / 2, cy = height / 2, r = width / 2 - 4
            var a0 = Math.PI * 0.75, a1 = Math.PI * 2.25, a = a0 + (a1 - a0) * p
            g.lineCap = "round"; g.lineWidth = 4
            g.strokeStyle = track; g.beginPath(); g.arc(cx, cy, r, a0, a1); g.stroke()
            g.strokeStyle = accent; g.beginPath(); g.arc(cx, cy, r, a0, a); g.stroke()
            g.fillStyle = cap; g.beginPath(); g.arc(cx, cy, r - 8, 0, Math.PI * 2); g.fill()
            g.strokeStyle = accent; g.lineWidth = 2.5
            g.beginPath(); g.moveTo(cx + Math.cos(a) * (r - 18), cy + Math.sin(a) * (r - 18))
            g.lineTo(cx + Math.cos(a) * (r - 10), cy + Math.sin(a) * (r - 10)); g.stroke()
        }
        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.SizeVerCursor
            // Keep the drag: without this the page around grabs it and scrolls.
            preventStealing: true
            property real wheelRest: 0
            property real startY: 0
            property real startV: 0
            onPressed: (e) => { startY = e.y; startV = k.value; k.forceActiveFocus() }
            onPositionChanged: (e) => { if (pressed) k.setValue(startV + (startY - e.y) / 150 * k.span) }
            onWheel: (e) => { var n = Theme.wheelSteps(this, e); if (n !== 0) k.nudge(n) }
            onDoubleClicked: k.toDefault()
        }
    }
    Txt {
        anchors.horizontalCenter: parent.horizontalCenter; anchors.top: dial.bottom; anchors.topMargin: 3
        text: k.enabledHere ? k.text(k.value) : "–"
        font.pixelSize: 12; font.weight: Font.DemiBold
        color: k.activeFocus ? k.t.accent : k.t.text
    }
    Keys.onUpPressed: nudge(1)
    Keys.onDownPressed: nudge(-1)
    Keys.onRightPressed: nudge(1)
    Keys.onLeftPressed: nudge(-1)
    // Wide ranges (20 Hz to 20 kHz) take forever one step at a time:
    // Page Up and Page Down jump a tenth of the way, Home and End to the ends.
    // A loudness (a level in dB, or how much bass and subwoofer to add)
    // never jumps up: one key rises a little at most, so a stray End can't
    // blast the headphones. Down is always fine.
    readonly property bool loudness: spec.unit === "dB" || /(^|\.)(bass|subwoofer)\.amount$|link_monitor_volume$/.test(key)
    readonly property real bigRise: loudness ? Math.min(span / 10, spec.unit === "dB" ? 3 : span / 10) : span / 10
    Keys.onPressed: (e) => {
        if (e.key === Qt.Key_PageUp) { setValue(value + bigRise); e.accepted = true }
        else if (e.key === Qt.Key_PageDown) { setValue(value - span / 10); e.accepted = true }
        else if (e.key === Qt.Key_Home) { setValue(spec.min); e.accepted = true }
        else if (e.key === Qt.Key_End) { setValue(loudness ? value + bigRise : spec.max); e.accepted = true }
    }
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: k.label || k.spec.label || k.key
    Accessible.description: k.enabledHere ? k.text(k.value) : qsTr("Not on this device")
    Accessible.onIncreaseAction: nudge(1)
    Accessible.onDecreaseAction: nudge(-1)
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A parametric EQ: a curve of all nine bands together, with a handle per
// band. Drag a handle to move that band; click one to edit its shape and
// width below. `prefix` picks which EQ ("eq" for the mic, or
// "headphones.eq.left" and "headphones.eq.right"). The curve is worked out
// the way a standard digital EQ does it (biquad filters at 48 kHz), so it
// shows the real shape, not a guess.
//
// Band shapes, in the device's order: 0 not set, 1 high cut, 2 low cut,
// 3 notch, 4 bell, 5 low shelf, 6 high shelf. Only bell and the shelves
// have a gain of their own.
import QtQuick
import LanternAudio

Item {
    id: eq
    readonly property var t: Theme.c
    property string prefix: "eq"
    property string mirror: ""          // another EQ that gets every change too
    readonly property int bands: 9
    property int picked: 1
    property bool on: true              // false: drawn flat and grey
    readonly property real fmin: 20
    readonly property real fmax: 20000
    readonly property real dbRange: 15
    objectName: "eqgraph:" + prefix
    // What the parts of a voice sound like, for a low, middle or high voice:
    // [words, from Hz, to Hz]. Rough guides, as every voice is different.
    property string voice: ""           // "", "low", "middle" or "high"
    property bool live: false           // draw the voice heard right now behind it
    readonly property var zones: {
        if (voice === "") return []
        var up = voice === "low" ? 0.8 : voice === "high" ? 1.6 : 1.1
        return [[qsTr("Rumble"), 20, 75 * up], [qsTr("Body"), 100 * up, 220 * up], [qsTr("Boxy"), 300 * up, 600 * up], [qsTr("Nasal"), 800 * up, 1300 * up],
                [qsTr("Clear"), 2300, 4200], [qsTr("S sounds"), 5000, 8500], [qsTr("Air"), 10500, 17000]]
    }
    implicitHeight: 230

    // The keyboard way in: Tab reaches the graph, Left and Right pick a
    // band (its controls below follow), Up and Down change its gain in the
    // same steps as the gain knob.
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: qsTr("EQ band ") + picked
    Accessible.description: (hasGain(values[picked - 1].type) ? values[picked - 1].gain.toFixed(1) + qsTr(" dB. ") : "")
                            + qsTr("Left and right pick a band, up and down change its gain.")
    Accessible.onIncreaseAction: nudgeGain(1)
    Accessible.onDecreaseAction: nudgeGain(-1)
    Keys.onPressed: (e) => {
        if (e.key === Qt.Key_Left) picked = Math.max(1, picked - 1)
        else if (e.key === Qt.Key_Right) picked = Math.min(bands, picked + 1)
        else if (e.key === Qt.Key_Up) nudgeGain(1)
        else if (e.key === Qt.Key_Down) nudgeGain(-1)
        else return
        e.accepted = true
    }
    function nudgeGain(dir) {
        var b = values[picked - 1]
        if (!b || !hasGain(b.type)) return false
        var s = JSON.parse(DeviceHub.spec(bandKey(picked) + "gain")) || {}
        var lo = s.min !== undefined ? s.min : -12, hi = s.max !== undefined ? s.max : 12
        var step = s.step > 0 ? s.step : 0.5
        var v = Math.round((b.gain + dir * step - lo) / step) * step + lo
        return put(".band" + picked + ".gain", Math.max(lo, Math.min(hi, v)))
    }

    function bandKey(n) { return prefix + ".band" + n + "." }
    function hasGain(type) { return type >= 4 && type <= 6 }

    // Current band values, refreshed whenever a setting changes.
    // (revision is passed in so the binding depends on it; see Knob.qml.)
    readonly property var values: eq.readValues(DeviceHub.revision)
    function readValues(rev) {
        var out = []
        for (var n = 1; n <= bands; n++) {
            var p = bandKey(n)
            out.push({ on: DeviceHub.value(p + "on") === 1, type: Math.round(DeviceHub.value(p + "type")),
                       freq: DeviceHub.value(p + "freq"), gain: DeviceHub.value(p + "gain"), q: DeviceHub.value(p + "q") })
        }
        return out
    }

    function xOf(f) { return plot.width * Math.log(f / fmin) / Math.log(fmax / fmin) }
    function fOf(x) { return fmin * Math.pow(fmax / fmin, Math.max(0, Math.min(1, x / plot.width))) }
    function yOf(db) { return plot.height / 2 - db / dbRange * plot.height / 2 }
    function dbOf(y) { return (plot.height / 2 - y) / (plot.height / 2) * dbRange }

    // One band's coefficients (Robert Bristow-Johnson's EQ cookbook), or
    // null for a band with no shape yet.
    function coeffs(b) {
        var fs = 48000, w0 = 2 * Math.PI * Math.min(b.freq, fs / 2 - 1) / fs, cw = Math.cos(w0), sw = Math.sin(w0)
        var q = Math.max(0.1, b.q), al = sw / (2 * q), A = Math.pow(10, b.gain / 40), sA = Math.sqrt(A)
        switch (b.type) {
        case 1: return [(1 - cw) / 2, 1 - cw, (1 - cw) / 2, 1 + al, -2 * cw, 1 - al]       // high cut
        case 2: return [(1 + cw) / 2, -(1 + cw), (1 + cw) / 2, 1 + al, -2 * cw, 1 - al]    // low cut
        case 3: return [1, -2 * cw, 1, 1 + al, -2 * cw, 1 - al]                            // notch
        case 4: return [1 + al * A, -2 * cw, 1 - al * A, 1 + al / A, -2 * cw, 1 - al / A]  // bell
        case 5: return [A * ((A + 1) - (A - 1) * cw + 2 * sA * al), 2 * A * ((A - 1) - (A + 1) * cw), A * ((A + 1) - (A - 1) * cw - 2 * sA * al),
                        (A + 1) + (A - 1) * cw + 2 * sA * al, -2 * ((A - 1) + (A + 1) * cw), (A + 1) + (A - 1) * cw - 2 * sA * al]
        case 6: return [A * ((A + 1) + (A - 1) * cw + 2 * sA * al), -2 * A * ((A - 1) + (A + 1) * cw), A * ((A + 1) + (A - 1) * cw - 2 * sA * al),
                        (A + 1) - (A - 1) * cw + 2 * sA * al, 2 * ((A - 1) - (A + 1) * cw), (A + 1) - (A - 1) * cw - 2 * sA * al]
        default: return null
        }
    }
    function bandDb(c, f) {
        var w = 2 * Math.PI * f / 48000, c1 = Math.cos(w), c2 = Math.cos(2 * w)
        var num = c[0] * c[0] + c[1] * c[1] + c[2] * c[2] + 2 * (c[0] * c[1] + c[1] * c[2]) * c1 + 2 * c[0] * c[2] * c2
        var den = c[3] * c[3] + c[4] * c[4] + c[5] * c[5] + 2 * (c[3] * c[4] + c[4] * c[5]) * c1 + 2 * c[3] * c[5] * c2
        return 10 * Math.log(Math.max(num, 1e-12) / Math.max(den, 1e-12)) / Math.LN10
    }
    // The whole EQ's boost or cut at one frequency, in dB.
    function totalDb(f) {
        if (!on) return 0
        var sum = 0
        for (var i = 0; i < values.length; i++) {
            if (!values[i].on) continue
            var c = coeffs(values[i])
            if (c) sum += bandDb(c, f)
        }
        return sum
    }
    // Bands at the same place would lie on top of each other (a new Mic has
    // three at 1 kHz), with only the last one in reach. So a handle that
    // would cover another one stands beside it, with a line to its own place.
    // The one being dragged stays under the pointer.
    property int dragged: 0
    readonly property var spots: {
        var out = [], order = [], w = plot.width
        for (var i = 0; i < bands; i++) if (i + 1 !== dragged) order.push(i)
        if (dragged > 0) order.unshift(dragged - 1)
        for (var k = 0; k < order.length; k++) {
            var n = order[k], b = values[n], x = xOf(b.freq), y = yOf(handleDb(b)), at = x
            for (var turn = 1; turn < 2 * bands; turn++) {
                var free = at >= 11 && at <= w - 11 || turn === 1
                for (var m = 0; m < out.length && free; m++) if (out[m] && Math.abs(out[m].x - at) < 22 && Math.abs(out[m].y - y) < 22) free = false
                if (free) break
                at = x + (turn % 2 ? 1 : -1) * Math.ceil(turn / 2) * 24
            }
            out[n] = { x: at, y: y, own: x }
        }
        return out
    }
    // Where a band's handle sits: bands with no gain sit on the 0 dB line.
    function handleDb(b) { return hasGain(b.type) ? b.gain : 0 }

    function put(key, v) {
        var ok = DeviceHub.set_value(prefix + key, v)
        if (ok && mirror !== "") ok = DeviceHub.set_value(mirror + key, v)
        return ok
    }
    // Move a band to a frequency and gain. Used by dragging and the self-test.
    function moveBand(n, freq, gain) {
        var k = ".band" + n + "."
        var ok = put(k + "freq", Math.round(Math.max(fmin, Math.min(fmax, freq))))
        if (hasGain(values[n - 1].type)) ok = put(k + "gain", Math.round(Math.max(-12, Math.min(12, gain)) * 10) / 10) && ok
        return ok
    }

    Rectangle {
        id: plot
        x: 34; y: 6; width: parent.width - 40; height: parent.height - 28
        radius: Math.min(eq.t.radius, 10)
        color: eq.t.well
        border.color: eq.t.border
        clip: true
        VoiceCurve { anchors.fill: parent; visible: eq.live; running: eq.live; pretend: DeviceHub.current_id.indexOf("demo:") === 0 }
        Canvas {
            id: curve
            anchors.fill: parent
            property var v: eq.values
            property bool on: eq.on
            property color accent: eq.t.accent
            property color grid: eq.t.faint
            onVChanged: requestPaint()
            onOnChanged: requestPaint()
            onAccentChanged: requestPaint()
            onWidthChanged: requestPaint()
            onPaint: {
                var g = getContext("2d"); g.reset()
                g.globalAlpha = 0.25; g.strokeStyle = grid; g.lineWidth = 1
                var marks = [50, 100, 200, 500, 1000, 2000, 5000, 10000]
                for (var i = 0; i < marks.length; i++) { var x = eq.xOf(marks[i]); g.beginPath(); g.moveTo(x, 0); g.lineTo(x, height); g.stroke() }
                for (var db = -12; db <= 12; db += 6) { var y = eq.yOf(db); g.beginPath(); g.moveTo(0, y); g.lineTo(width, y); g.stroke() }
                g.globalAlpha = 1
                g.beginPath()
                for (var px = 0; px <= width; px += 3) {
                    var yy = eq.yOf(Math.max(-eq.dbRange, Math.min(eq.dbRange, eq.totalDb(eq.fOf(px)))))
                    if (px === 0) g.moveTo(px, yy); else g.lineTo(px, yy)
                }
                g.strokeStyle = on ? accent : grid; g.lineWidth = 2.5; g.stroke()
                g.lineTo(width, height / 2); g.lineTo(0, height / 2); g.closePath()
                g.globalAlpha = 0.12; g.fillStyle = on ? accent : grid; g.fill()
            }
        }
        Repeater {
            model: eq.zones
            Item {
                id: zone
                required property var modelData
                required property int index
                x: eq.xOf(modelData[1]); width: eq.xOf(modelData[2]) - x; height: plot.height
                Rectangle { anchors.fill: parent; color: eq.t.text; opacity: zone.index % 2 ? 0.045 : 0.07 }
                Txt {
                    objectName: "eqzone"
                    anchors.horizontalCenter: parent.horizontalCenter; y: 6
                    text: zone.modelData[0]; font.pixelSize: 11; color: eq.t.dim
                }
            }
        }
        Repeater {
            model: eq.bands
            Rectangle {
                id: h
                required property int index
                readonly property var b: eq.values[index]
                readonly property bool isPicked: eq.picked === index + 1
                objectName: "eqhandle:" + eq.prefix + ":" + (index + 1)
                width: 22; height: 22; radius: 11
                readonly property var spot: eq.spots[index]
                x: spot.x - 11; y: spot.y - 11
                z: isPicked ? 2 : 1
                Rectangle {
                    visible: Math.abs(h.spot.x - h.spot.own) > 1
                    z: -1; y: 10; height: 1.5; color: eq.t.accent; opacity: 0.6
                    x: 11 + Math.min(0, h.spot.own - h.spot.x); width: Math.abs(h.spot.own - h.spot.x)
                }
                color: isPicked ? eq.t.accent : Qt.alpha(eq.t.accent, 0.25)
                border.color: eq.t.accent; border.width: 1.5
                opacity: b.on && b.type !== 0 ? 1 : 0.4
                Txt { anchors.centerIn: parent; text: h.index + 1; font.pixelSize: 11; font.weight: Font.Bold; color: h.isPicked ? eq.t.onAccent : eq.t.text }
                Rectangle {
                    visible: eq.activeFocus && h.isPicked; anchors.fill: parent; anchors.margins: -4; radius: width / 2
                    color: "transparent"; border.width: 1.5; border.color: eq.t.text
                }
                MouseArea {
                    anchors.fill: parent; anchors.margins: -3
                    cursorShape: Qt.SizeAllCursor
                    preventStealing: true
                    // A click only picks it; it moves once it's dragged.
                    property point from: Qt.point(0, 0)
                    onPressed: (e) => { eq.picked = h.index + 1; from = mapToItem(plot, e.x, e.y) }
                    onReleased: eq.dragged = 0
                    onCanceled: eq.dragged = 0
                    onPositionChanged: (e) => {
                        if (!pressed) return
                        var p = mapToItem(plot, e.x, e.y)
                        if (eq.dragged === 0 && Math.abs(p.x - from.x) + Math.abs(p.y - from.y) < 4) return
                        eq.dragged = h.index + 1
                        eq.moveBand(h.index + 1, eq.fOf(p.x), eq.dbOf(p.y))
                    }
                }
            }
        }
    }
    // Keyboard focus ring
    Rectangle {
        visible: eq.activeFocus
        x: plot.x - 3; y: plot.y - 3; width: plot.width + 6; height: plot.height + 6
        radius: plot.radius + 3; color: "transparent"; border.width: 1; border.color: eq.t.accent
    }
    // Axis labels
    Repeater {
        model: [[100, "100"], [1000, "1k"], [10000, "10k"]]
        Txt { required property var modelData; x: plot.x + eq.xOf(modelData[0]) - width / 2; y: plot.y + plot.height + 4; text: modelData[1]; font.pixelSize: 10; color: eq.t.faint }
    }
    Repeater {
        model: [12, 0, -12]
        Txt { required property var modelData; x: 0; width: 28; horizontalAlignment: Text.AlignRight; y: plot.y + eq.yOf(modelData) - 7
            text: (modelData > 0 ? "+" : "") + modelData; font.pixelSize: 10; color: eq.t.faint }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Your voice as the mic sends it right now, drawn behind the EQ: deep on the
// left, bright on the right, louder is higher (src/voice_graph.rs). A word
// says so when nothing arrives.
import QtQuick
import LanternAudio

Item {
    id: vc
    objectName: "voicecurve"
    property bool running: false
    property bool pretend: false        // demo mode: a made-up voice
    readonly property var t: Theme.c
    property var points: []
    property string heard: "-"          // "-" not heard, "" silent, "on"
    onRunningChanged: turn()
    onPretendChanged: turn()
    Component.onCompleted: turn()
    Component.onDestruction: if (running) SoundHub.set_voice_graph(false)
    function turn() {
        SoundHub.set_voice_graph(running && !pretend)
        if (!running) { points = []; heard = "-"; draw.requestPaint() }
    }
    function read(text) {
        heard = text === "-" || text === "" ? text : "on"
        points = heard === "on" ? text.split(",").map(Number) : []
        draw.requestPaint()
    }
    function madeUp(at) {
        var out = [], loud = 9 * Math.sin(at * 2.1) + 5 * Math.sin(at * 7.3)
        for (var i = 0; i < 96; i++) {
            var hill = (c, w) => Math.exp(-Math.pow((i - c) / w, 2))
            out.push(Math.round(-92 + (46 + loud) * hill(30, 9) + (26 + loud) * hill(50, 9 + 2 * Math.sin(at)) + (18 - loud) * hill(74, 8) + 3 * Math.sin(i * 1.7 + at * 9)))
        }
        return out.join(",")
    }
    // -80 dB at the bottom, -10 dB at the top. Bright sounds are much
    // quieter in every voice, so they're lifted 3 dB an octave to be seen.
    function high(i) {
        var octave = (i / (points.length - 1) * 3 - Math.log(50) / Math.LN10) * Math.log(10) / Math.LN2
        return Math.max(0, Math.min(1, (points[i] + 3 * octave + 80) / 70))
    }
    Timer { interval: 40; repeat: true; running: vc.running; onTriggered: vc.read(vc.pretend ? vc.madeUp(Date.now() / 1000) : SoundHub.voice_graph()) }
    // Only said once it lasts, so nothing flashes when the page opens.
    Timer { id: patience; interval: 1500; running: vc.running && vc.heard !== "on" }
    Canvas {
        id: draw
        anchors.fill: parent
        onWidthChanged: requestPaint()
        onPaint: {
            var g = getContext("2d"); g.reset()
            var p = vc.points, n = p.length
            if (n < 2) return
            g.beginPath(); g.moveTo(0, height)
            for (var i = 0; i < n; i++) g.lineTo(i * width / (n - 1), height * (1 - vc.high(i)))
            g.lineTo(width, height); g.closePath()
            g.fillStyle = vc.t.accent2; g.globalAlpha = 0.28; g.fill()
            g.beginPath()
            for (i = 0; i < n; i++) { var x = i * width / (n - 1), y = height * (1 - vc.high(i)); if (i) g.lineTo(x, y); else g.moveTo(x, y) }
            g.strokeStyle = vc.t.accent2; g.globalAlpha = 0.7; g.lineWidth = 1.5; g.stroke()
        }
    }
    Txt {
        objectName: "voicecurve:note"
        visible: vc.running && vc.heard !== "on" && !patience.running
        anchors.horizontalCenter: parent.horizontalCenter; anchors.bottom: parent.bottom; anchors.bottomMargin: 8
        font.pixelSize: 12; color: vc.t.dim
        text: vc.heard === "" ? qsTr("Quiet right now. Say something and your voice shows here.") : qsTr("No sound arrives from your mic, so there's no picture of your voice.")
    }
}

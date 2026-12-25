// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Is my mic loud enough?" while you talk: your voice drawn over the last
// seconds, with the good part marked, its loudest moment as a number, and a
// few words. It listens for the loudest moment of the last seconds,
// so it doesn't jump about with every word.
import QtQuick
import LanternAudio

Column {
    id: guide
    // The mic's level as the meters give it: 0 = -60 dB, 1 = full; -1 while
    // nothing is listening.
    property real level: -1
    property bool muted: false
    readonly property var t: Theme.c
    // Good peaks for a voice: about -20 to -6 dB.
    readonly property real low: 0.67
    readonly property real high: 0.90
    property real peak: 0
    property real quietFor: 0
    readonly property string word: level < 0 || muted ? "" : quietFor > 4 || peak < 0.35 ? "wait" : peak < low ? "quiet" : peak <= high ? "good" : "loud"
    spacing: 6
    visible: level >= 0

    onLevelChanged: { since = Math.max(since, level); if (level > peak) { peak = level; hold.restart() } }
    onMutedChanged: peak = 0
    // The loudest moment stays for two seconds, then sinks.
    Timer { id: hold; interval: 2000 }
    Timer {
        interval: 100; repeat: true; running: guide.visible
        onTriggered: {
            guide.quietFor = guide.level > 0.35 ? 0 : guide.quietFor + 0.1
            if (!hold.running) guide.peak = Math.max(guide.level, guide.peak - 0.01)
        }
    }
    // The last ten seconds, twenty a second: the loudest since the last one.
    readonly property int points: 200
    property var past: []
    property real since: 0
    function note(v) { past.push(Math.max(0, Math.min(1, v))); if (past.length > points) past.shift(); graph.requestPaint() }
    onVisibleChanged: past = []
    Timer {
        interval: 50; repeat: true; running: guide.visible
        onTriggered: { guide.note(guide.muted ? 0 : Math.max(guide.since, guide.level)); guide.since = 0 }
    }

    Rectangle {
        width: parent.width; height: 132; radius: Math.min(guide.t.radius, 8); color: guide.t.well; border.color: guide.t.border; clip: true
        function yOf(v) { return height * (1 - v) }
        id: box
        Rectangle { width: parent.width; height: box.yOf(guide.high); color: Qt.alpha(guide.t.danger, 0.22) }
        Rectangle { y: box.yOf(guide.high); width: parent.width; height: box.yOf(guide.low) - y; color: Qt.alpha(guide.t.accent, 0.22) }
        Txt { x: 8; y: box.yOf(guide.high) + 4; text: qsTr("Your voice here"); font.pixelSize: 11; color: guide.t.dim }
        Canvas {
            id: graph
            anchors.fill: parent
            property color line: guide.t.accent
            property color hot: guide.t.danger
            onPaint: {
                var g = getContext("2d"); g.reset()
                var n = guide.past.length
                if (n < 2) return
                var step = width / (guide.points - 1), x0 = width - (n - 1) * step
                g.beginPath(); g.moveTo(x0, height)
                for (var i = 0; i < n; i++) g.lineTo(x0 + i * step, height * (1 - guide.past[i]))
                g.lineTo(width, height); g.closePath()
                g.globalAlpha = 0.25; g.fillStyle = line; g.fill()
                g.globalAlpha = 1; g.lineWidth = 2; g.lineJoin = "round"
                g.beginPath()
                for (i = 0; i < n; i++) { var y = height * (1 - guide.past[i]); if (i === 0) g.moveTo(x0, y); else g.lineTo(x0 + i * step, y) }
                g.strokeStyle = guide.peak > guide.high ? hot : line; g.stroke()
            }
        }
        Rectangle { visible: guide.peak > 0.02; y: box.yOf(Math.min(1, guide.peak)); width: parent.width; height: 1; color: Qt.alpha(guide.t.text, 0.6) }
        Txt {
            objectName: "voicepeak"
            anchors.right: parent.right; anchors.rightMargin: 8; y: 5
            text: guide.peak > 0.02 ? qsTr("Loudest %1 dB").arg(Math.round(guide.peak * 60 - 60)) : ""
            font.pixelSize: 12; font.weight: Font.DemiBold
            color: guide.word === "loud" ? guide.t.danger : guide.word === "good" ? guide.t.accent : guide.t.text
        }
    }
    Txt {
        objectName: "voiceguide"
        width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: guide.word === "loud" ? guide.t.danger : guide.t.dim
        text: guide.muted ? qsTr("Your mic is muted.")
            : guide.word === "quiet" ? qsTr("A bit quiet. Turn Input gain up, or sit closer.")
            : guide.word === "good" ? qsTr("Good. That's a comfortable level.")
            : guide.word === "loud" ? qsTr("Too loud. Turn Input gain down a little.")
            : qsTr("Talk normally, and aim for the marked part.")
    }
}

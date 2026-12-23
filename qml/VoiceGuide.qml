// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Is my mic loud enough?" while you talk: a bar with the good part marked,
// and a few words. It listens for the loudest moment of the last seconds,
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

    onLevelChanged: if (level > peak) { peak = level; hold.restart() }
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

    Item {
        width: parent.width; height: 10
        Rectangle { anchors.fill: parent; radius: 5; color: guide.t.track }
        Rectangle { x: parent.width * guide.low; width: parent.width * (guide.high - guide.low); height: parent.height; color: Qt.alpha(guide.t.accent, 0.28) }
        Rectangle {
            width: Math.max(0, Math.min(1, guide.level)) * parent.width; height: parent.height; radius: 5
            color: guide.level > guide.high ? guide.t.danger : guide.t.accent
        }
        Rectangle { visible: guide.peak > 0.02; x: Math.min(parent.width - 2, guide.peak * parent.width); width: 2; height: parent.height; color: guide.t.text }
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

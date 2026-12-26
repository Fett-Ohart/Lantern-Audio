// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Across the top while the mic is still muted from an earlier time, so
// nobody talks for an hour before someone tells them.
import QtQuick
import LanternAudio

Rectangle {
    id: bar
    property bool shown: false
    property bool really: true   // or only in the mixer
    property bool some: false    // only for voice chat
    signal turnOn()
    visible: shown
    height: visible ? Math.max(Look.px(52), words.height + Look.px(16)) : 0
    color: Qt.alpha(Look.c.bad, 0.16)
    Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: Qt.alpha(Look.c.bad, 0.5) }
    EasyIcon { id: pic; name: "mute"; color: Look.c.bad; x: 24; anchors.verticalCenter: parent.verticalCenter }
    EasyText {
        id: words
        objectName: "stillmuted:text"
        anchors.left: pic.right; anchors.leftMargin: 12; anchors.right: on.left; anchors.rightMargin: 12; anchors.verticalCenter: parent.verticalCenter
        wrapMode: Text.WordWrap; strong: true
        text: bar.really ? qsTr("Your mic is muted. Nobody can hear you.") : bar.some ? qsTr("Your mic is muted for your friends in voice chat.") : qsTr("Your mic is muted in Lantern. Apps that use Lantern's mics can't hear you.")
    }
    EasyButton { id: on; objectName: "stillmuted:on"; anchors.right: parent.right; anchors.rightMargin: 18; anchors.verticalCenter: parent.verticalCenter; height: Look.px(38); kind: "main"; icon: "mic"; text: qsTr("Turn my mic on"); onClicked: bar.turnOn() }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A small (?) beside a setting most people won't know. It shows one or two
// plain sentences when you point at it, click or tap it, or reach it with
// Tab (tooltips alone don't work on touch screens or in Gaming Mode).
// Escape, or a click anywhere else, closes it again.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Item {
    id: info
    property string text: ""
    property string name: ""
    property bool pinned: false
    readonly property var t: Theme.c
    readonly property bool shown: text !== "" && (pinned || area.containsMouse || activeFocus)
    readonly property bool bubbleOpen: bubble.visible
    objectName: name !== "" ? "info:" + name : ""
    visible: text !== ""
    width: 18; height: 18
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: "What's this?"
    Accessible.description: text

    function toggle() { pinned = !pinned }

    onShownChanged: shown ? bubble.open() : bubble.close()
    Keys.onPressed: (e) => {
        if (e.key === Qt.Key_Space || e.key === Qt.Key_Return || e.key === Qt.Key_Enter) { toggle(); e.accepted = true }
        else if (e.key === Qt.Key_Escape) { pinned = false; focus = false; e.accepted = true }
    }

    Rectangle {
        anchors.fill: parent; radius: width / 2; color: "transparent"
        border.width: 1.5; border.color: info.shown ? info.t.accent : info.t.faint
        Text {
            anchors.centerIn: parent; text: "?"; textFormat: Text.PlainText
            font.family: Theme.font; font.pixelSize: 11; font.weight: Font.Bold
            color: info.shown ? info.t.accent : info.t.dim
        }
    }
    Rectangle {
        visible: info.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: width / 2
        color: "transparent"; border.width: 1; border.color: info.t.accent
    }
    MouseArea {
        id: area
        anchors.fill: parent; anchors.margins: -6
        hoverEnabled: true; cursorShape: Qt.PointingHandCursor
        onClicked: info.toggle()
    }

    TextMetrics { id: tm; font.family: Theme.font; font.pixelSize: 12; text: info.text }
    Popup {
        id: bubble
        objectName: info.name !== "" ? "infotext:" + info.name : ""
        y: info.height + 6; x: -8
        margins: 8
        padding: 10
        width: Math.min(300, tm.advanceWidth + 2 * padding + 2)
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent
        onClosed: { info.pinned = false; if (info.activeFocus) info.focus = false }
        background: Rectangle { color: info.t.bg; border.color: info.t.border; radius: 8 }
        contentItem: Txt {
            text: info.text; wrapMode: Text.WordWrap; font.pixelSize: 12; color: info.t.text
            font.capitalization: Font.MixedCase; font.letterSpacing: 0
        }
    }
}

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
    // Closed (Escape, a second click, a click elsewhere) while still pointed
    // at or focused: stays shut until the pointer comes back or focus moves.
    property bool hushed: false
    readonly property var t: Theme.c
    readonly property bool shown: text !== "" && !hushed && (pinned || area.containsMouse || activeFocus)
    readonly property bool bubbleOpen: bubble.visible
    readonly property alias bubble: bubble      // for the self-test
    objectName: name !== "" ? "info:" + name : ""
    visible: text !== ""
    width: 18; height: 18
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: "What's this?"
    Accessible.description: text

    // A second click (or Space) closes it, even with the pointer still on it.
    // (Hushing closes the bubble at once, and closing unpins, so read first.)
    function toggle() { const was = pinned; hushed = was && shown; pinned = !was }
    onActiveFocusChanged: hushed = false

    onShownChanged: shown ? bubble.open() : bubble.close()
    Keys.onPressed: (e) => {
        if (e.key === Qt.Key_Space || e.key === Qt.Key_Return || e.key === Qt.Key_Enter) { toggle(); e.accepted = true }
        else if (e.key === Qt.Key_Escape && shown) { pinned = false; hushed = true; e.accepted = true }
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
        onEntered: info.hushed = false
        // Opened by a click, the bubble takes focus, so Escape closes it.
        onClicked: { info.toggle(); if (info.pinned && !info.activeFocus) bubble.forceActiveFocus() }
    }

    TextMetrics { id: tm; font.family: Theme.font; font.pixelSize: 12; text: info.text }
    Popup {
        id: bubble
        objectName: info.name !== "" ? "infotext:" + info.name : ""
        // Parented to the click area, so a press anywhere on it (even just
        // outside the circle) isn't a press outside, which would close the
        // bubble only for the click to open it again.
        parent: area
        y: area.height; x: -2
        // Below the (?), or above it when there's no room below (near the
        // foot of the window), so it never covers its own (?).
        onAboutToShow: {
            const below = info.mapToItem(null, 0, info.height).y + 6
            const room = info.Window.height - margins
            y = below + implicitHeight > room && below - info.height - 12 - implicitHeight >= margins
                ? -implicitHeight : area.height
        }
        margins: 8
        padding: 10
        width: Math.min(300, tm.advanceWidth + 2 * padding + 2)
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent
        onClosed: { info.pinned = false; if (info.shown) info.hushed = true }
        background: Rectangle { color: info.t.bg; border.color: info.t.border; radius: 8 }
        contentItem: Txt {
            text: info.text; wrapMode: Text.WordWrap; font.pixelSize: 12; color: info.t.text
            font.capitalization: Font.MixedCase; font.letterSpacing: 0
        }
    }
}

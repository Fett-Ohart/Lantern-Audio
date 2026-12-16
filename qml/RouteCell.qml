// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One tick box in a routing grid: does this channel go to this mix?
// Reads and writes MixState, so every grid showing it agrees.
import QtQuick
import LanternAudio

Item {
    id: rc
    property int route: 0
    property int chan: 1
    property bool active: false
    readonly property var t: Theme.c
    objectName: "route:" + route + ":" + chan
    width: 80; height: 28
    function flip() { MixState.setRouted(rc.route, rc.chan, !rc.active) }
    Rectangle {
        anchors.centerIn: parent; width: 22; height: 22; radius: rc.t.metal ? 2 : 11
        color: rc.active ? (rc.t.metal ? "#1d2a1c" : rc.t.accent) : (cellArea.containsMouse ? Qt.rgba(rc.t.accent.r, rc.t.accent.g, rc.t.accent.b, 0.12) : "transparent")
        border.color: rc.active ? rc.t.accent : rc.t.faint; border.width: 1.5
        Icon { anchors.centerIn: parent; width: 16; height: 16; lw: 2.4; name: rc.active ? "on" : "off"
            color: rc.active ? (rc.t.metal ? rc.t.accent : rc.t.onAccent) : rc.t.faint }
    }
    MouseArea { id: cellArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: rc.flip() }
}

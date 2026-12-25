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
    // For screen readers: "Send Mic to Stream mix".
    readonly property string chanName: rc.chan >= 0 && rc.chan < MixState.chans.count ? MixState.chans.get(rc.chan).name : ""
    readonly property string routeName: rc.route >= 0 && rc.route < MixState.routes.count ? MixState.routes.get(rc.route).name : ""
    objectName: "route:" + route + ":" + chan
    width: 80; height: 28
    function flip() { MixState.setRouted(rc.route, rc.chan, !rc.active) }
    activeFocusOnTab: true
    Accessible.role: Accessible.CheckBox
    Accessible.name: qsTr("Send ") + rc.chanName + qsTr(" to ") + rc.routeName
    Accessible.checkable: true
    Accessible.checked: rc.active
    Accessible.onPressAction: rc.flip()
    Accessible.onToggleAction: rc.flip()
    Keys.onSpacePressed: rc.flip()
    Keys.onReturnPressed: rc.flip()
    Keys.onEnterPressed: rc.flip()
    Rectangle {
        id: box
        anchors.centerIn: parent; width: 22; height: 22; radius: rc.t.metal ? 2 : 11
        color: rc.active ? (rc.t.metal ? "#1d2a1c" : rc.t.accent) : (cellArea.containsMouse ? Qt.alpha(rc.t.accent, 0.12) : "transparent")
        border.color: rc.active ? rc.t.accent : rc.t.faint; border.width: 1.5
        Icon { anchors.centerIn: parent; width: 16; height: 16; lw: 2.4; name: rc.active ? "on" : "off"
            color: rc.active ? (rc.t.metal ? rc.t.accent : rc.t.onAccent) : rc.t.faint }
    }
    Rectangle {
        visible: rc.activeFocus; anchors.fill: box; anchors.margins: -3; radius: box.radius + 3
        color: "transparent"; border.width: 1; border.color: rc.t.accent
    }
    MouseArea { id: cellArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: rc.flip() }
    Tip { area: cellArea; text: rc.active ? qsTr("%1 goes to %2. Click to take it out.").arg(rc.chanName).arg(rc.routeName) : qsTr("%1 isn't in %2. Click to send it there.").arg(rc.chanName).arg(rc.routeName) }
}

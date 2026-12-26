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
    // For screen readers: "Your stream hears Mic".
    readonly property string chanName: rc.chan >= 0 && rc.chan < MixState.chans.count ? MixState.chans.get(rc.chan).name : ""
    readonly property string routeName: rc.route >= 0 && rc.route < MixState.whoNames.length ? MixState.whoNames[rc.route] : ""
    objectName: "route:" + route + ":" + chan
    width: 80; height: 28
    function flip() { MixState.setRouted(rc.route, rc.chan, !rc.active) }
    activeFocusOnTab: true
    Accessible.role: Accessible.CheckBox
    Accessible.name: qsTr("%1: hears %2").arg(rc.routeName).arg(rc.chanName)
    Accessible.checkable: true
    Accessible.checked: rc.active
    Accessible.onPressAction: rc.flip()
    Accessible.onToggleAction: rc.flip()
    Keys.onSpacePressed: rc.flip()
    Keys.onReturnPressed: rc.flip()
    Keys.onEnterPressed: rc.flip()
    Rectangle {
        id: box
        anchors.centerIn: parent; width: 24; height: 24; radius: 8
        color: rc.active ? rc.t.accent : (cellArea.containsMouse ? Qt.alpha(rc.t.accent, 0.12) : "transparent")
        border.color: rc.active ? rc.t.accent : rc.t.faint; border.width: 1.5
        EasyIcon { visible: rc.active; anchors.centerIn: parent; width: 18; height: 18; name: "check"; color: rc.t.onAccent }
    }
    Rectangle {
        visible: rc.activeFocus; anchors.fill: box; anchors.margins: -3; radius: box.radius + 3
        color: "transparent"; border.width: 1; border.color: rc.t.accent
    }
    MouseArea { id: cellArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: rc.flip() }
    Tip { area: cellArea; text: rc.active ? qsTr("%1: hears %2. Click to take it out.").arg(rc.routeName).arg(rc.chanName) : qsTr("%1: doesn't hear %2. Click to let it through.").arg(rc.routeName).arg(rc.chanName) }
}

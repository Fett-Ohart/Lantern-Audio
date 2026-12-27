// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A list of ready-made EQs for the headphones or the voice, with what the
// picked one is for, and Undo to go back to the EQ from before.
import QtQuick
import LanternAudio

Column {
    id: ep
    property string which: "headphones"        // or "voice"
    property string help: ""
    readonly property var t: Theme.c
    readonly property var list: JSON.parse(DeviceHub.eq_presets(which))
    readonly property string now: ({ r: DeviceHub.revision, v: DeviceHub.eq_preset(ep.which) }).v
    readonly property bool undo: ({ r: DeviceHub.revision, v: DeviceHub.can_undo_eq(ep.which) }).v
    readonly property var picked: list.find((p) => p.name === now)
    objectName: "eqpresets:" + which
    spacing: 6

    Row {
        spacing: 10
        Txt { text: qsTr("Ready-made EQ"); font.pixelSize: 12; color: ep.t.dim; anchors.verticalCenter: parent.verticalCenter }
        Drop {
            id: drop
            objectName: "eqpreset:" + ep.which
            width: 150; implicitHeight: 30; size: 12; textColor: ep.t.text
            model: ep.list.map((p) => p.label)
            function shownIndex() { return ep.list.findIndex((p) => p.name === ep.now) }
            currentIndex: shownIndex()
            // An EQ changed by hand isn't any of them.
            displayText: ep.now === "" ? qsTr("Your own") : ep.picked ? ep.picked.label : ep.now
            Accessible.name: qsTr("Ready-made EQ")
            onActivated: (i) => { DeviceHub.use_eq_preset(ep.which, ep.list[i].name); drop.currentIndex = Qt.binding(drop.shownIndex) }
        }
        Info { name: "eqpreset:" + ep.which; text: ep.help; anchors.verticalCenter: parent.verticalCenter }
        Txt {
            id: undoText
            objectName: "eqpreset:undo:" + ep.which
            visible: ep.undo
            anchors.verticalCenter: parent.verticalCenter
            text: qsTr("Undo"); font.pixelSize: 12; font.weight: Font.DemiBold; color: ep.t.accent
            function go() { if (undoText.activeFocus) drop.forceActiveFocus(Qt.TabFocusReason); DeviceHub.undo_eq(ep.which) }
            MouseArea { anchors.fill: parent; anchors.margins: -6; cursorShape: Qt.PointingHandCursor; onClicked: undoText.go() }
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Undo, back to your own EQ")
            Accessible.onPressAction: undoText.go()
            Keys.onSpacePressed: undoText.go()
            Keys.onReturnPressed: undoText.go()
            Keys.onEnterPressed: undoText.go()
            Rectangle {
                visible: undoText.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 4
                color: "transparent"; border.width: 1; border.color: ep.t.accent
            }
        }
    }
    // Always there, so the EQ under it never moves while a band is dragged.
    Txt {
        objectName: "eqpreset:about:" + ep.which
        text: ep.picked ? ep.picked.about : qsTr("Set up by you, or by another app."); font.pixelSize: 12; color: ep.t.dim
    }
}

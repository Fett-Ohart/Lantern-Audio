// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One sound button: press it to play its sound, press again to stop. An
// empty one asks for a sound, and a sound file can be dropped on any.
import QtQuick
import LanternAudio

Rectangle {
    id: pad
    property int index: 0
    property var it: ({ name: "", db: -12, missing: false })
    property bool playing: false
    property bool chosen: false            // being changed
    signal pressed()
    signal change()
    signal dropped(string file)
    readonly property var t: Theme.c
    readonly property bool empty: it.name === ""
    width: 172; height: 64; radius: Math.min(t.radius, 12)
    color: playing ? Qt.alpha(t.accent, 0.2) : area.containsMouse ? t.panel2 : t.panel
    border.color: playing || chosen || drop.containsDrag ? t.accent : t.border
    border.width: chosen || drop.containsDrag ? 2 : 1
    opacity: enabled ? 1 : 0.5
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: empty ? qsTr("Sound button %1, empty").arg(index + 1) : qsTr("Play %1").arg(it.name)
    Accessible.onPressAction: pad.pressed()
    Keys.onSpacePressed: pad.pressed()
    Keys.onReturnPressed: pad.pressed()
    Keys.onEnterPressed: pad.pressed()
    MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: pad.pressed() }
    DropArea {
        id: drop
        anchors.fill: parent; keys: ["text/uri-list"]
        onDropped: (d) => { if (d.hasUrls && d.urls.length === 1) { d.accept(Qt.CopyAction); pad.dropped(d.urls[0].toString()) } }
    }
    Txt { x: 10; y: 8; text: pad.index + 1; font.pixelSize: 11; color: pad.t.faint }
    Txt {
        x: 10; y: 26; width: parent.width - 46; elide: Text.ElideRight
        text: pad.empty ? qsTr("Pick a sound") : pad.it.name
        font.weight: pad.empty ? Font.Normal : Font.DemiBold
        color: pad.empty ? pad.t.dim : pad.it.missing ? pad.t.danger : pad.playing ? pad.t.accent : pad.t.text
    }
    Icon {
        id: gear
        visible: !pad.empty
        objectName: "padchange:" + pad.index
        name: "gear"; width: 18; height: 18; anchors.right: parent.right; anchors.rightMargin: 10; anchors.verticalCenter: parent.verticalCenter
        color: pad.chosen || gearArea.containsMouse ? pad.t.accent : pad.t.faint
        MouseArea { id: gearArea; anchors.fill: parent; anchors.margins: -8; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: pad.change() }
        Tip { area: gearArea; text: qsTr("Change %1").arg(pad.it.name) }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: qsTr("Change %1").arg(pad.it.name)
        Accessible.onPressAction: pad.change()
        Keys.onSpacePressed: pad.change()
        Keys.onReturnPressed: pad.change()
        Keys.onEnterPressed: pad.change()
        Rectangle { visible: gear.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 6; color: "transparent"; border.width: 1; border.color: pad.t.accent }
    }
    Rectangle { visible: pad.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: pad.radius + 3; color: "transparent"; border.width: 1; border.color: pad.t.accent }
}

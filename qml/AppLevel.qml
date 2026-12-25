// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// How loud one app plays, and its mute. The computer's sound remembers both
// for the app; the channel's fader comes on top of it.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Row {
    id: al
    property var app: ({ id: 0, name: "", level: 1, muted: false })
    readonly property var t: Theme.c
    readonly property bool muted: app.muted === true
    readonly property real level: Math.max(0, Math.min(1, app.level === undefined ? 1 : app.level))
    // What was just picked stays shown until the sound system has said it
    // back, so the handle never jumps under the pointer.
    property real mine: -1
    readonly property int appId: app.id
    onAppIdChanged: mine = -1
    // The app the handle was taken for: when apps come and go during a drag,
    // this row may be another one's all at once.
    property int held: 0
    Timer { id: settle; interval: 1500; onTriggered: if (!bar.pressed) al.mine = -1 }
    function set(v) { mine = v; settle.restart(); if (demo) pretended({ level: v }); else SoundHub.set_app_level(app.id, v) }
    function flip() { if (demo) pretended({ muted: !muted }); else SoundHub.set_app_mute(app.id, !muted) }
    // A pretend app: only what's shown here changes.
    property bool demo: false
    signal pretended(var what)
    spacing: 10

    Rectangle {
        id: hush
        objectName: "appmute"
        width: 28; height: 28; radius: 8; anchors.verticalCenter: parent.verticalCenter
        color: al.muted ? Qt.alpha(al.t.danger, 0.18) : al.t.navOn
        border.color: al.muted ? al.t.danger : hushArea.containsMouse ? al.t.accent : al.t.border
        EasyIcon { anchors.centerIn: parent; width: 18; height: 18; name: al.muted ? "mute" : "sound"; color: al.muted ? al.t.danger : al.t.text }
        MouseArea { id: hushArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: al.flip() }
        Tip { area: hushArea; text: al.muted ? qsTr("Let this app be heard again.") : qsTr("Silence only this app.") }
        activeFocusOnTab: true
        Accessible.role: Accessible.CheckBox
        Accessible.name: qsTr("Mute %1").arg(al.app.name)
        Accessible.checkable: true
        Accessible.checked: al.muted
        Accessible.onPressAction: al.flip()
        Keys.onSpacePressed: al.flip()
        Keys.onReturnPressed: al.flip()
        Rectangle { visible: hush.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: hush.radius + 3; color: "transparent"; border.color: al.t.accent }
    }
    Bar {
        id: bar
        objectName: "appbar"
        width: 104; height: 28; anchors.verticalCenter: parent.verticalCenter
        value: al.mine >= 0 ? al.mine : al.level
        opacity: al.muted ? 0.5 : 1
        onMoved: if (!pressed || al.held === al.appId) al.set(value)
        onPressedChanged: if (pressed) al.held = al.appId; else settle.restart()
        Accessible.name: qsTr("How loud %1 plays").arg(al.app.name)
        HoverHandler { id: barHover }
        ToolTip {
            visible: barHover.hovered && !bar.pressed; delay: 700
            padding: 9
            contentItem: Txt { text: qsTr("How loud this app plays. The channel's fader comes on top."); font.pixelSize: 12; color: al.t.text }
            background: Rectangle { radius: 10; color: al.t.popup; border.color: al.t.border }
        }
    }
    Txt { width: 38; text: Math.round((al.mine >= 0 ? al.mine : al.level) * 100) + "%"; font.pixelSize: 12; color: al.t.dim; horizontalAlignment: Text.AlignRight; anchors.verticalCenter: parent.verticalCenter }
}

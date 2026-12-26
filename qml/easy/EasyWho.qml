// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Who hears a lantern: two buttons, "You" and "Stream", filled while they do.
import QtQuick
import LanternAudio

Row {
    id: w
    property string name: ""           // the lantern's
    property bool you: true
    property bool stream: true
    signal pressed(string who)
    spacing: Look.px(6)
    component Chip: Rectangle {
        id: chip
        property bool on: false
        property string who: ""
        property string words: ""
        property string icon: ""
        property color fill: Look.c.accent
        property color ink: Look.c.onAccent
        width: inner.width + Look.px(20); height: Look.px(36); radius: height / 2
        color: on ? fill : "transparent"
        border.width: 1.5; border.color: on ? fill : area.containsMouse ? Look.c.text : Look.c.line
        activeFocusOnTab: true
        Accessible.role: Accessible.CheckBox
        Accessible.name: (who === "you" ? qsTr("You hear %1") : qsTr("Your stream hears %1")).arg(w.name)
        Accessible.checkable: true
        Accessible.checked: on
        Accessible.onPressAction: w.pressed(who)
        Accessible.onToggleAction: w.pressed(who)
        Keys.onSpacePressed: w.pressed(who)
        Keys.onReturnPressed: w.pressed(who)
        Keys.onEnterPressed: w.pressed(who)
        Row {
            id: inner
            anchors.centerIn: parent; spacing: Look.px(6)
            EasyIcon { name: chip.icon; size: 16; color: chip.on ? chip.ink : Look.c.dim; anchors.verticalCenter: parent.verticalCenter }
            EasyText { text: chip.words; size: 13; strong: true; color: chip.on ? chip.ink : Look.c.dim; font.strikeout: !chip.on; anchors.verticalCenter: parent.verticalCenter }
        }
        MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: w.pressed(chip.who) }
        EasyRing { on: chip.activeFocus }
    }
    Chip { objectName: w.objectName + ":you"; who: "you"; words: qsTr("You"); icon: "ear"; on: w.you }
    Chip { objectName: w.objectName + ":stream"; who: "stream"; words: qsTr("Stream"); icon: "stream"; on: w.stream; fill: Look.c.stream; ink: Look.c.onStream }
}

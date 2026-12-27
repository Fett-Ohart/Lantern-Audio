// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One line of the list: a name, its slider, its mute, and what comes after
// it (who hears it, or the lantern an app is on). In a small window, or with
// large words, the slider gets a line of its own.
import QtQuick
import LanternAudio

Item {
    id: r
    property string name: ""
    property string under: ""
    property bool small: false         // an app, not a whole lantern
    property bool roomy: true
    property real value: 0
    property real level: 0
    property bool muted: false
    property real heard: -1            // an app's own sound now, 0 to 1
    property int chan: -1              // a lantern's name opens its own panel
    signal namePressed(var at)
    function pressName() { nameBox.go() }
    default property alias after: end.data
    signal moved(real v)
    signal muteFlipped()
    readonly property real nameWidth: roomy ? Look.px(190) : width
    readonly property real tall: Look.px(small ? 50 : 56)
    implicitHeight: roomy ? tall : names.height + slider.height + Look.px(40) + Look.px(24)
    TapHandler { enabled: r.chan >= 0; acceptedButtons: Qt.RightButton; onTapped: r.namePressed(nameBox) }
    Column {
        id: names
        x: r.small ? Look.px(18) : 0; width: r.nameWidth - x - 8; y: r.roomy ? (r.tall - height) / 2 : Look.px(4)
        Item {
            id: nameBox
            objectName: r.chan >= 0 ? "easyname:" + r.chan : ""
            width: parent.width; height: nameText.height
            activeFocusOnTab: r.chan >= 0
            Accessible.role: r.chan >= 0 ? Accessible.Button : Accessible.StaticText
            Accessible.name: r.name
            Accessible.description: r.chan >= 0 ? qsTr("What plays on it, add an app, its name and its place") : ""
            Accessible.onPressAction: go()
            function go() { if (r.chan >= 0) r.namePressed(nameBox) }
            Keys.onSpacePressed: go()
            Keys.onReturnPressed: go()
            Keys.onEnterPressed: go()
            Keys.onMenuPressed: go()
            EasyIcon { visible: r.chan >= 0; name: "dots"; size: 18; color: nameArea.containsMouse ? Look.c.accent : Look.c.dim; anchors.verticalCenter: parent.verticalCenter; x: Math.min(nameText.implicitWidth, nameText.width) + 6 }
            MouseArea { id: nameArea; enabled: r.chan >= 0; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: nameBox.go() }
            EasyRing { on: nameBox.activeFocus }
            EasyText { id: nameText; width: parent.width - (r.chan >= 0 ? Look.px(26) : 0); elide: Text.ElideRight; text: r.name; strong: !r.small; font.weight: r.small ? Font.DemiBold : Font.Bold; size: r.small ? 15 : 16 }
        }
        LevelLine { visible: r.heard >= 0; width: Math.min(parent.width, Look.px(150)); height: Look.px(4); level: r.heard }
        EasyText { width: parent.width; elide: Text.ElideRight; visible: text !== ""; text: r.under; size: 13; color: Look.c.dim }
    }
    EasySlider {
        id: slider
        objectName: r.objectName + ":volume"
        x: r.roomy ? r.nameWidth : names.x; width: number.x - x - Look.px(8)
        y: r.roomy ? (r.tall - height) / 2 : names.y + names.height
        says: qsTr("%1, volume").arg(r.name); value: r.value; level: r.level; off: r.muted; thick: r.small ? 8 : 12
        onMoved: (v) => r.moved(v)
    }
    EasyText { id: number; text: Math.round(r.value * 100); strong: true; width: Look.px(38); horizontalAlignment: Text.AlignRight
        x: r.roomy ? mute.x - width - Look.px(14) : r.width - width; anchors.verticalCenter: slider.verticalCenter }
    EasyMute { id: mute; objectName: r.objectName + ":mute"; name: r.name; muted: r.muted; onClicked: r.muteFlipped()
        x: r.roomy ? end.x - width - Look.px(14) : names.x; y: r.roomy ? (r.tall - height) / 2 : slider.y + slider.height + Look.px(8) }
    Item { id: end; width: Look.px(200); height: childrenRect.height; x: r.roomy ? r.width - width : mute.x + mute.width + Look.px(14); y: mute.y + (mute.height - height) / 2 }
}

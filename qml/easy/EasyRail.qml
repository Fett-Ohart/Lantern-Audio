// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Simple view's pages, at the left, each with its name in words.
import QtQuick
import LanternAudio

Rectangle {
    id: rail
    property int page: 0
    signal picked(int page)
    Binding { target: Look; property: "name"; value: Theme.name }
    width: Look.px(196); color: Look.c.side
    Row {
        x: Look.px(22); y: Look.px(16); spacing: Look.px(10)
        EasyIcon { name: "lantern"; size: 28; EasyIcon { name: "flame"; size: 28; color: Look.c.accent } }
        EasyText { text: "Lantern"; size: 16; font.weight: Font.ExtraBold; anchors.verticalCenter: parent.verticalCenter }
    }
    Column {
        x: Look.px(12); y: Look.px(64); width: parent.width - 2 * x; spacing: Look.px(4)
        Repeater {
            model: [["sound", qsTr("Sound")], ["mic", qsTr("My mic")], ["pcs", qsTr("Other PCs")], ["gear", qsTr("Settings")]]
            Rectangle {
                id: it
                required property var modelData
                required property int index
                readonly property bool on: rail.page === index
                objectName: "easynav:" + index
                width: parent.width; height: Look.px(44); radius: Look.px(12)
                color: on ? Look.c.up : area.containsMouse ? Look.c.panel : "transparent"
                activeFocusOnTab: true
                Accessible.role: Accessible.PageTab
                Accessible.name: modelData[1]
                Accessible.selected: on
                Accessible.onPressAction: rail.picked(index)
                Keys.onSpacePressed: rail.picked(index)
                Keys.onReturnPressed: rail.picked(index)
                Keys.onEnterPressed: rail.picked(index)
                EasyIcon { name: it.modelData[0]; color: it.on ? Look.c.accent : Look.c.dim; x: Look.px(12); anchors.verticalCenter: parent.verticalCenter }
                EasyText { text: it.modelData[1]; strong: it.on; font.weight: it.on ? Font.Bold : Font.DemiBold; color: it.on ? Look.c.text : Look.c.dim; x: Look.px(43); anchors.verticalCenter: parent.verticalCenter }
                MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: rail.picked(it.index) }
                EasyRing { on: it.activeFocus }
            }
        }
    }
}

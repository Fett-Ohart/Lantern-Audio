// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Simple view's pages, at the left, each with its name in words.
import QtQuick
import LanternAudio

Rectangle {
    id: rail
    property int page: 0
    signal picked(int page)
    property string textSize: "normal"
    property var win: null
    property bool demo: false
    property bool canHide: false       // the hide-to-the-tray button
    signal recordPicked()
    property bool mixer: false         // a Mix or Mix Create is plugged in
    property bool waits: false         // files wait for an answer on Other PCs
    Binding { target: Look; property: "size"; value: ({ large: 1.15, largest: 1.3 })[rail.textSize] || 1 }
    Binding { target: Look; property: "name"; value: Theme.name }
    width: Look.px(196); color: Look.c.side
    Row {
        x: Look.px(22); y: Look.px(16); spacing: Look.px(10)
        EasyIcon { name: "lantern"; size: 28; EasyIcon { name: "flame"; size: 28; color: Look.c.accent } }
        EasyText { text: qsTr("Lantern"); size: 16; font.weight: Font.ExtraBold; anchors.verticalCenter: parent.verticalCenter }
    }
    // With our own title bar, the top moves the window too.
    Item {
        visible: rail.win !== null && rail.win.ownBar
        width: parent.width; height: Look.px(56)
        DragHandler { target: null; onActiveChanged: if (active) rail.win.startSystemMove() }
        TapHandler { onDoubleTapped: rail.win.maximizeButton() }
    }
    Column {
        x: Look.px(12); y: Look.px(64); width: parent.width - 2 * x; spacing: Look.px(4)
        Repeater {
            // The page's number comes last: it stays the same with and
            // without a mixer.
            model: [["sound", qsTr("Sound"), 0], ["mic", qsTr("My mic"), 1]].concat(rail.mixer ? [["mixer", qsTr("My mixer"), 4]] : [], [["pcs", qsTr("Other PCs"), 2], ["gear", qsTr("Settings"), 3]])
            Rectangle {
                id: it
                required property var modelData
                readonly property int index: modelData[2]
                readonly property bool on: rail.page === index
                objectName: "easynav:" + index
                width: parent.width; height: Look.px(44); radius: Look.px(12)
                color: on ? Look.c.up : area.containsMouse ? Look.c.panel : "transparent"
                activeFocusOnTab: true
                Accessible.role: Accessible.PageTab
                Accessible.name: modelData[1] + (dot.visible ? ", " + qsTr("a file is waiting") : "")
                Accessible.selected: on
                Accessible.onPressAction: rail.picked(index)
                Keys.onSpacePressed: rail.picked(index)
                Keys.onReturnPressed: rail.picked(index)
                Keys.onEnterPressed: rail.picked(index)
                EasyIcon { name: it.modelData[0]; color: it.on ? Look.c.accent : Look.c.dim; x: Look.px(12); anchors.verticalCenter: parent.verticalCenter }
                EasyText { text: it.modelData[1]; strong: it.on; font.weight: it.on ? Font.Bold : Font.DemiBold; color: it.on ? Look.c.text : Look.c.dim; x: Look.px(43); anchors.verticalCenter: parent.verticalCenter }
                Rectangle { id: dot; objectName: it.index === 2 ? "easynav:waits" : ""; visible: rail.waits && it.index === 2; width: Look.px(10); height: width; radius: width / 2; color: Look.c.accent; anchors.right: parent.right; anchors.rightMargin: Look.px(14); anchors.verticalCenter: parent.verticalCenter }
                MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: rail.picked(it.index) }
                EasyRing { on: it.activeFocus }
            }
        }
    }
    Column {
        x: Look.px(12); width: parent.width - 2 * x; spacing: Look.px(8)
        anchors.bottom: parent.bottom; anchors.bottomMargin: Look.px(16)
        // Recording, or keeping a replay: always in sight, and a press goes
        // to where it's turned off.
        EasyButton {
            objectName: "easyrecording"
            visible: Recording.recording || Recording.replaying
            width: parent.width; inList: true; icon: "rec"; kind: Recording.recording ? "bad" : "plain"
            text: Recording.recording ? qsTr("Recording %1").arg(Math.floor(Recording.seconds / 60) + ":" + String(Recording.seconds % 60).padStart(2, "0")) : qsTr("Replay is on")
            onClicked: rail.recordPicked()
        }
        EasyText { objectName: "easydemobadge"; visible: rail.demo; width: parent.width; wrapMode: Text.WordWrap; size: 13; color: Look.c.dim; leftPadding: Look.px(10); text: qsTr("Pretend sound and gear") }
        EasyButton { objectName: "easyhide"; visible: rail.canHide; width: parent.width; inList: true; icon: "down"; kind: "ghost"; text: qsTr("Hide in the tray"); onClicked: rail.win.hideToTray() }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A titled panel for one part of a page, such as the compressor. When
// `onKey` is set, the title has an on/off switch for that part, and the
// controls inside dim when it's off; a part the device doesn't have (older
// firmware, say) is hidden. The reset button puts the part's settings back
// to their defaults.
import QtQuick
import LanternAudio

Panel {
    id: sec
    property string title: ""
    property string known: ""          // what audio people call it, under the title
    property int span: 2                // columns it takes (Cells.qml)
    property string onKey: ""
    property string group: ""
    property string hint: ""
    property string help: ""           // a plain explanation behind a small (?)
    property bool experimental: false   // waits for a check on real gear
    default property alias content: body.data
    readonly property bool partOn: onKey === "" ? true : ({ r: DeviceHub.revision, v: DeviceHub.value(onKey) }).v === 1
    readonly property bool available: onKey === "" ? true : ({ r: DeviceHub.revision, v: DeviceHub.has(onKey) }).v
    visible: available
    objectName: "section:" + (group || title)
    implicitHeight: body.childrenRect.height + body.y + 18

    // The title wraps before it, and what stands behind it, reach Reset.
    readonly property real titleRoom: Math.max(60, width - 36 - (group !== "" ? resetText.width + 14 : 0) - (onKey !== "" ? sw.width + 10 : 0) - (experimental ? expBox.width + 10 : 0) - (help !== "" ? 28 : 0))
    // (Asking a wrapped text itself how wide it wants to be goes in a circle.)
    TextMetrics { id: titleSize; font: titleText.font; text: titleText.text }
    TextMetrics { id: knownSize; font: knownText.font; text: knownText.text }
    Row {
        id: head
        x: 18; y: 14; spacing: 10
        Toggle { id: sw; visible: sec.onKey !== ""; key: sec.onKey; anchors.verticalCenter: parent.verticalCenter; Accessible.name: sec.title }
        Column {
            anchors.verticalCenter: parent.verticalCenter
            Txt { id: titleText; width: Math.min(Math.ceil(titleSize.advanceWidth) + 1, sec.titleRoom); wrapMode: Text.WordWrap; text: sec.title; font.pixelSize: 16; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
            Txt { id: knownText; width: Math.min(Math.ceil(knownSize.advanceWidth) + 1, sec.titleRoom); wrapMode: Text.WordWrap; visible: sec.known !== ""; text: sec.known; font.pixelSize: 12; color: sec.t.dim }
        }
        Rectangle {
            id: expBox
            visible: sec.experimental
            width: expTag.implicitWidth + 18; height: 22; radius: 11; anchors.verticalCenter: parent.verticalCenter
            color: Qt.alpha(sec.t.accent2, 0.2)
            Txt { id: expTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 12; color: sec.t.accent2 }
        }
        Info { text: sec.help; name: sec.group || sec.title; anchors.verticalCenter: parent.verticalCenter }
    }
    Txt {
        id: resetText
        visible: sec.group !== ""
        objectName: "reset:" + sec.group
        anchors.right: parent.right; anchors.rightMargin: 18; y: 18
        text: qsTr("Reset"); font.pixelSize: 13; font.weight: Font.DemiBold; color: resetArea.containsMouse ? sec.t.accent : sec.t.dim
        MouseArea { id: resetArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: DeviceHub.reset_group(sec.group) }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: qsTr("Reset ") + sec.title
        Accessible.onPressAction: DeviceHub.reset_group(sec.group)
        Keys.onSpacePressed: DeviceHub.reset_group(sec.group)
        Keys.onReturnPressed: DeviceHub.reset_group(sec.group)
        Keys.onEnterPressed: DeviceHub.reset_group(sec.group)
        Rectangle {
            visible: resetText.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 4
            color: "transparent"; border.width: 1; border.color: sec.t.accent
        }
    }
    Item {
        id: body
        x: 18; y: head.y + head.height + 14
        width: sec.width - 36; height: childrenRect.height
        opacity: sec.partOn ? 1 : 0.45
        Behavior on opacity { NumberAnimation { duration: 120 } }
    }
}

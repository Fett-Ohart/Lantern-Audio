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
    implicitWidth: Math.max(body.childrenRect.width + 28, head.implicitWidth + 28 + (group !== "" ? resetText.implicitWidth + 20 : 0))
    implicitHeight: body.childrenRect.height + 58

    Row {
        id: head
        x: 14; y: 12; spacing: 10
        Toggle { visible: sec.onKey !== ""; key: sec.onKey; anchors.verticalCenter: parent.verticalCenter; Accessible.name: sec.title }
        Txt { text: sec.title; font.pixelSize: 14; font.weight: Font.DemiBold; anchors.verticalCenter: parent.verticalCenter }
        Rectangle {
            visible: sec.experimental
            width: expTag.implicitWidth + 18; height: 22; radius: 11; anchors.verticalCenter: parent.verticalCenter
            color: Qt.alpha(sec.t.accent2, 0.2)
            Txt { id: expTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 11; color: sec.t.accent2 }
        }
        Info { text: sec.help; name: sec.group || sec.title; anchors.verticalCenter: parent.verticalCenter }
    }
    Txt {
        id: resetText
        visible: sec.group !== ""
        objectName: "reset:" + sec.group
        anchors.right: parent.right; anchors.rightMargin: 14; y: 14
        text: qsTr("Reset"); font.pixelSize: 11; color: resetArea.containsMouse ? sec.t.accent : sec.t.faint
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
        x: 14; y: 46
        width: sec.width - 28; height: childrenRect.height
        opacity: sec.partOn ? 1 : 0.45
        Behavior on opacity { NumberAnimation { duration: 120 } }
    }
}

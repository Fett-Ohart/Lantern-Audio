// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A card with a title and what's in it below each other, for pages that
// aren't about one device (those use Section.qml). `span` is for Cells.qml.
import QtQuick
import LanternAudio

Panel {
    id: card
    property string title: ""
    property string help: ""
    property string helpName: title
    property bool experimental: false
    property int span: 2
    property alias gap: body.spacing
    default property alias content: body.data
    implicitHeight: body.y + body.height + 20

    Row {
        id: head
        x: 20; y: 16; spacing: 10
        Txt { text: card.title; font.pixelSize: 16; font.weight: Font.Bold; anchors.verticalCenter: parent.verticalCenter
            Accessible.role: Accessible.Heading; Accessible.name: text }
        Rectangle {
            objectName: "exp:" + card.helpName
            visible: card.experimental
            width: tag.implicitWidth + 18; height: 22; radius: 11; anchors.verticalCenter: parent.verticalCenter
            color: Qt.alpha(card.t.accent2, 0.18)
            Txt { id: tag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 12; color: card.t.accent2 }
        }
        Info { visible: card.help !== ""; text: card.help; name: card.helpName; anchors.verticalCenter: parent.verticalCenter }
    }
    Column {
        id: body
        x: 20; y: head.y + head.height + 12; width: card.width - 40; spacing: 12
    }
}

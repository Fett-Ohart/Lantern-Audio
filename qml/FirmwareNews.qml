// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A quiet line on a device card when Beacn has newer firmware for it, with
// the steps to update it on a Windows PC, folded away until asked for.
import QtQuick
import LanternAudio

Column {
    id: news
    required property var device
    readonly property var t: Theme.c
    property bool open: false
    // Beacn's own downloads page. Lantern never hosts Beacn's files.
    readonly property string beacnPage: "https://beacn.com/pages/downloads"
    property string openedLink: ""      // the self-test reads this instead of a browser opening
    objectName: "firmwarenews:" + device.id
    visible: device.newer !== undefined && device.newer !== "" && device.error === ""
    spacing: 6
    width: parent ? parent.width : 200

    function openLink() {
        news.openedLink = news.beacnPage
        if (!diagnostics.selftest) Qt.openUrlExternally(news.beacnPage)
    }

    component LinkText: Txt {
        id: lt
        signal opened()
        font.pixelSize: 12; font.underline: true
        color: ltArea.containsMouse || lt.activeFocus ? news.t.text : news.t.accent
        MouseArea { id: ltArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: lt.opened() }
        activeFocusOnTab: true
        Accessible.role: Accessible.Link
        Accessible.name: lt.text
        Accessible.onPressAction: lt.opened()
        Keys.onSpacePressed: lt.opened()
        Keys.onReturnPressed: lt.opened()
        Keys.onEnterPressed: lt.opened()
    }

    Txt {
        objectName: "firmwarenews:text"
        width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: news.t.accent2
        text: qsTr("Beacn has newer firmware: ") + (news.device.newer || "")
    }
    LinkText {
        objectName: "firmwarenews:how"
        // Not where Lantern Audio does it itself (FirmwareUpdatePanel).
        visible: !(FirmwareUpdate.offered() && news.device.model === "Beacn Mix")
        text: news.open ? qsTr("Hide the steps") : qsTr("How to update on Windows")
        onOpened: news.open = !news.open
    }
    Column {
        objectName: "firmwarenews:steps"
        visible: news.open
        width: parent.width; spacing: 6
        Repeater {
            model: [
                qsTr("Your ") + news.device.model + qsTr(" works fine here as it is, so there's no rush."),
                qsTr("1. On a Windows PC, download Beacn's app from the page below and install it."),
                qsTr("2. Plug your ") + news.device.model + qsTr(" into that PC and open Beacn's app."),
                qsTr("3. When it offers a firmware update, say yes. Don't unplug anything until it says it's done."),
                qsTr("4. Plug it back in here. Lantern Audio puts your settings back by itself.")
            ]
            Txt { required property string modelData; text: modelData; width: news.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: news.t.dim }
        }
        LinkText {
            objectName: "firmwarenews:link"
            text: qsTr("Beacn's download page")
            onOpened: news.openLink()
        }
        Txt {
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: news.t.faint
            text: qsTr("Checked against Beacn's release notes in ") + (news.device.newerAsOf || "") + qsTr(". Lantern Audio doesn't go online to check.")
        }
    }
}

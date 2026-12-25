// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The firmware Update button on a device card, with its progress bar and a
// line of plain words. Pressing Update first opens one small Lantern window
// that says where Beacn's app comes from and that it's deleted afterwards;
// Continue waits for an "I understand" tick (the project owner, Dec 16 2026).
// Everything after that happens out of sight: no other windows, no prompts.
// Stop works until the device itself is being updated.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Column {
    id: fw
    required property var device
    readonly property var t: Theme.c
    readonly property bool mine: FirmwareUpdate.device_id === device.id
    readonly property bool running: FirmwareUpdate.busy && mine
    readonly property bool done: !FirmwareUpdate.busy && mine && FirmwareUpdate.outcome !== ""
    objectName: "firmware:" + device.id
    spacing: 6
    width: parent ? parent.width : 200
    readonly property alias consent: consent
    // Beacn's own downloads page. Lantern never hosts Beacn's files.
    readonly property string beacnPage: "https://beacn.com/pages/downloads"
    property string openedLink: ""      // the self-test reads this instead of a browser opening

    function openLink() {
        fw.openedLink = fw.beacnPage
        if (!diagnostics.selftest) Qt.openUrlExternally(fw.beacnPage)
    }
    function begin() {
        // Beacn's app puts settings of its own on the device, so the
        // person's are saved first (Main.qml has them put back at the end).
        const why = DeviceHub.save_before_update()
        // Starting takes the file along, so it comes before closing forgets it.
        if (why !== "") FirmwareUpdate.refuse(fw.device.id, why)
        else {
            FirmwareUpdate.start(fw.device.id, fw.device.model, fw.device.serial, fw.device.firmware)
            if (!FirmwareUpdate.busy) DeviceHub.after_update()
        }
        consent.close()
    }

    PillButton {
        objectName: "fwupdate:" + fw.device.id
        visible: !fw.running && !fw.done && !FirmwareUpdate.busy && !DeviceHub.checking
        text: qsTr("Update firmware")
        height: 28
        Accessible.description: qsTr("Checks for newer firmware for this ") + fw.device.model + qsTr(" and installs it")
        // On a Linux too old for the updater, say so straight away rather
        // than asking for consent first.
        onClicked: FirmwareUpdate.system_ok() ? consent.open() : FirmwareUpdate.start(fw.device.id, fw.device.model, fw.device.serial, fw.device.firmware)
    }

    Popup {
        id: consent
        objectName: "fwconsent:" + fw.device.id
        property bool understood: false
        parent: fw.Window.window ? fw.Window.window.contentItem : fw
        x: parent ? Math.round((parent.width - width) / 2) : 0
        y: parent ? Math.round((parent.height - height) / 2) : 0
        width: Math.min(400, parent ? parent.width - 40 : 400); padding: 16
        modal: true; focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        // The backup way: the person downloads Beacn's installer themselves.
        property bool ownWay: false
        onAboutToShow: { understood = false; ownWay = false; FirmwareUpdate.forget_file() }
        onClosed: if (!FirmwareUpdate.busy) FirmwareUpdate.forget_file()
        background: Rectangle { radius: Math.min(fw.t.radius, 10); color: fw.t.light ? fw.t.panel : fw.t.bg2; border.color: fw.t.border }
        contentItem: Column {
            spacing: 12
            Txt {
                text: qsTr("Update your ") + fw.device.model + qsTr("'s firmware")
                font.weight: Font.DemiBold; font.pixelSize: 15; width: parent.width; wrapMode: Text.WordWrap
            }
            Txt {
                objectName: "fwconsent:text"
                width: parent.width; wrapMode: Text.WordWrap; color: fw.t.dim; font.pixelSize: 12
                text: consent.ownWay ? qsTr("Lantern Audio updates firmware with Beacn's own app. It uses the installer you give it, runs the app out of sight for this one update, then deletes both.")
                                     : qsTr("Lantern Audio updates firmware with Beacn's own app. It downloads the app from Beacn's public download link, runs it out of sight for this one update, then deletes it.")
            }
            Txt {
                id: link
                objectName: "fwconsent:link"
                text: qsTr("Beacn's download page")
                font.pixelSize: 12; font.underline: true
                color: linkArea.containsMouse || link.activeFocus ? fw.t.text : fw.t.accent
                MouseArea { id: linkArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                    onClicked: fw.openLink() }
                activeFocusOnTab: true
                Accessible.role: Accessible.Link
                Accessible.name: qsTr("Open Beacn's download page in your browser")
                Accessible.onPressAction: fw.openLink()
                Keys.onSpacePressed: fw.openLink()
                Keys.onReturnPressed: fw.openLink()
            }
            Row {
                spacing: 8
                Toggle {
                    objectName: "fwconsent:ownway"
                    label: qsTr("I'll download it myself")
                    checked: consent.ownWay
                    onToggled: (on) => { consent.ownWay = on; FirmwareUpdate.forget_file() }
                }
                Info { name: "fwownway"; anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Use this if you'd rather get the file from Beacn's page yourself, or if Lantern Audio's own download doesn't work. Pick the Mac version there: its name ends in .pkg. Lantern Audio runs it for you, so it works on Linux.") }
            }
            Rectangle {
                objectName: "fwconsent:box"
                visible: consent.ownWay
                width: parent.width; height: boxText.height + 28
                radius: Math.min(fw.t.radius, 8); color: drop.containsDrag ? Qt.alpha(fw.t.accent, 0.14) : fw.t.panel2
                border.color: drop.containsDrag || FirmwareUpdate.own_file !== "" ? fw.t.accent : fw.t.border
                DropArea {
                    id: drop
                    anchors.fill: parent; keys: ["text/uri-list"]
                    onDropped: (d) => { if (d.hasUrls && d.urls.length === 1) { d.accept(Qt.CopyAction); FirmwareUpdate.use_file(d.urls[0].toString()) } }
                }
                Column {
                    id: boxText
                    x: 14; y: 14; width: parent.width - 28; spacing: 8
                    Txt {
                        objectName: "fwconsent:file"
                        width: parent.width; wrapMode: Text.WrapAnywhere; maximumLineCount: 2; elide: Text.ElideRight; font.pixelSize: 12
                        text: FirmwareUpdate.own_file !== "" ? qsTr("Ready: ") + FirmwareUpdate.own_file : qsTr("Drop Beacn's Mac installer (.pkg) here")
                    }
                    Txt {
                        objectName: "fwconsent:fileproblem"
                        visible: text !== ""
                        width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: fw.t.danger
                        text: FirmwareUpdate.own_file_problem
                    }
                    PillButton { objectName: "fwconsent:pick"; height: 28; text: FirmwareUpdate.own_file !== "" ? qsTr("Pick another file") : qsTr("Pick the file"); onClicked: FirmwareUpdate.pick_file() }
                    Txt {
                        width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 11; color: fw.t.faint
                        text: qsTr("Once the update is done, this file is deleted. If it doesn't finish, the file stays so you can try again.")
                    }
                }
            }
            Txt {
                width: parent.width; wrapMode: Text.WordWrap; color: fw.t.dim; font.pixelSize: 12
                text: qsTr("This is experimental and hasn't been tried on real gear yet. Keep your ") + fw.device.model + qsTr(" plugged in until it's done.")
            }
            Txt {
                objectName: "fwconsent:backup"
                width: parent.width; wrapMode: Text.WordWrap; color: fw.t.dim; font.pixelSize: 12
                text: qsTr("First it saves a copy of your %1's current firmware on this computer, and it won't update without one. Lantern Audio stays open and keeps the computer awake until the update is done.").arg(fw.device.model)
            }
            Txt {
                objectName: "fwconsent:sound"
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
                text: qsTr("Take your headphones off until it's done: Beacn's app may play your mic in them loudly. Your own settings are saved first and put back at the end.")
            }
            Toggle {
                objectName: "fwconsent:understand"
                label: qsTr("I understand")
                checked: consent.understood
                onToggled: (on) => consent.understood = on
            }
            Row {
                spacing: 8; x: parent.width - width
                PillButton { objectName: "fwconsent:cancel"; text: qsTr("Not now"); onClicked: consent.close() }
                PillButton {
                    objectName: "fwconsent:continue"
                    text: qsTr("Continue"); primary: true
                    enabled: consent.understood && (!consent.ownWay || FirmwareUpdate.own_file !== "")
                    onClicked: if (enabled) fw.begin()
                }
            }
        }
    }

    // The bar. While there's no telling how far along it is, a short piece
    // slides back and forth.
    Rectangle {
        id: bar
        objectName: "fwbar:" + fw.device.id
        visible: fw.running
        width: parent.width; height: 6; radius: 3; color: fw.t.track
        clip: true
        Accessible.role: Accessible.ProgressBar
        Accessible.name: FirmwareUpdate.text
        Rectangle {
            visible: FirmwareUpdate.progress >= 0
            width: Math.max(bar.radius * 2, bar.width * Math.min(1, FirmwareUpdate.progress)); height: bar.height
            radius: bar.radius; color: fw.t.accent
            Behavior on width { NumberAnimation { duration: 200 } }
        }
        Rectangle {
            id: slider
            visible: FirmwareUpdate.progress < 0
            width: bar.width * 0.3; height: bar.height; radius: bar.radius; color: fw.t.accent
            SequentialAnimation on x {
                running: slider.visible; loops: Animation.Infinite
                NumberAnimation { from: -slider.width; to: bar.width; duration: 1200; easing.type: Easing.InOutQuad }
            }
        }
    }
    Txt {
        objectName: "fwtext:" + fw.device.id
        visible: fw.running
        text: FirmwareUpdate.text
        color: fw.t.dim; font.pixelSize: 12; width: parent.width; wrapMode: Text.WordWrap
    }
    Txt {
        id: stop
        objectName: "fwstop:" + fw.device.id
        visible: fw.running && FirmwareUpdate.can_cancel
        text: qsTr("Stop"); font.pixelSize: 11; color: stopArea.containsMouse || stop.activeFocus ? fw.t.accent : fw.t.faint
        MouseArea { id: stopArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
            onClicked: FirmwareUpdate.cancel() }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: qsTr("Stop the firmware update")
        Accessible.onPressAction: FirmwareUpdate.cancel()
        Keys.onSpacePressed: FirmwareUpdate.cancel()
        Keys.onReturnPressed: FirmwareUpdate.cancel()
    }
    Txt {
        objectName: "fwmessage:" + fw.device.id
        visible: fw.done
        text: FirmwareUpdate.message
        color: FirmwareUpdate.outcome === "failed" ? fw.t.danger : fw.t.dim
        font.pixelSize: 12; width: parent.width; wrapMode: Text.WordWrap
    }
    Txt {
        id: close
        objectName: "fwclose:" + fw.device.id
        visible: fw.done
        text: "OK"; font.pixelSize: 11; color: closeArea.containsMouse || close.activeFocus ? fw.t.accent : fw.t.faint
        MouseArea { id: closeArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
            onClicked: FirmwareUpdate.dismiss() }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: qsTr("Close the firmware update note")
        Accessible.onPressAction: FirmwareUpdate.dismiss()
        Keys.onSpacePressed: FirmwareUpdate.dismiss()
        Keys.onReturnPressed: FirmwareUpdate.dismiss()
    }
}

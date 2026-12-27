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
    readonly property bool mine: FirmwareUpdate.device_id === device.id || (device.serial !== "" && FirmwareUpdate.device_serial === device.serial)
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
    function openPage(url) {
        fw.openedLink = url
        if (!diagnostics.selftest) Qt.openUrlExternally(url)
    }
    // After a hard stop: Beacn's app in a window, the person presses.
    property bool record: false
    // Models nobody has updated through Lantern Audio yet.
    readonly property bool untried: fw.device.model !== "Beacn Mix" && fw.device.upToDate !== true
    function byHand() {
        const why = DeviceHub.save_before_update()
        if (why !== "") { FirmwareUpdate.refuse(fw.device.id, why); return }
        FirmwareUpdate.start_by_hand(fw.device.id, fw.device.model, fw.device.serial, fw.device.firmware, fw.record)
        if (!FirmwareUpdate.busy) DeviceHub.after_update()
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

    // Nothing newer is known for this device: no button that invites pressing.
    readonly property bool upToDate: fw.device.upToDate === true
    readonly property bool idle: !fw.running && !fw.done && !FirmwareUpdate.busy && !DeviceHub.checking
    // What makes an update impossible is said straight away, before asking
    // for consent and before any download: a Linux that's too old for the
    // updater, or other Beacn gear plugged in.
    function ask() {
        if (FirmwareUpdate.system_ok() && !FirmwareUpdate.others_in()) consent.open()
        else FirmwareUpdate.start(fw.device.id, fw.device.model, fw.device.serial, fw.device.firmware)
    }

    Column {
        objectName: "fwuptodate:" + fw.device.id
        visible: fw.idle && fw.upToDate
        width: parent.width; spacing: 4
        Row {
            spacing: 6
            Txt { text: qsTr("Up to date"); font.pixelSize: 12; color: fw.t.dim; anchors.verticalCenter: parent.verticalCenter }
            Info { name: "fwuptodate"; anchors.verticalCenter: parent.verticalCenter
                text: qsTr("This is the newest firmware Lantern Audio knows of for your %1, or newer, going by Beacn's release notes in %2. Lantern Audio doesn't go online to check. New versions of Lantern Audio bring a newer list.").arg(fw.device.model).arg(fw.device.newerAsOf || "") }
        }
        Txt {
            id: anyway
            objectName: "fwanyway:" + fw.device.id
            text: qsTr("Check with Beacn's app")
            font.pixelSize: 12; font.underline: true
            color: anywayArea.containsMouse || anyway.activeFocus ? fw.t.text : fw.t.faint
            MouseArea { id: anywayArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: fw.ask() }
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: anyway.text
            Accessible.description: qsTr("Runs Beacn's app to see whether it has newer firmware")
            Accessible.onPressAction: fw.ask()
            Keys.onSpacePressed: fw.ask()
            Keys.onReturnPressed: fw.ask()
            Keys.onEnterPressed: fw.ask()
        }
    }
    PillButton {
        objectName: "fwupdate:" + fw.device.id
        visible: fw.idle && !fw.upToDate
        text: qsTr("Update firmware")
        height: 28
        Accessible.description: qsTr("Checks for newer firmware for this ") + fw.device.model + qsTr(" and installs it")
        onClicked: fw.ask()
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
        background: Rectangle { radius: 10; color: fw.t.light ? fw.t.panel : Theme.c.popup; border.color: fw.t.border }
        contentItem: Column {
            spacing: 12
            Txt {
                text: fw.upToDate ? qsTr("Check your %1's firmware").arg(fw.device.model) : qsTr("Update your ") + fw.device.model + qsTr("'s firmware")
                font.weight: Font.DemiBold; font.pixelSize: 15; width: parent.width; wrapMode: Text.WordWrap
            }
            Txt {
                objectName: "fwconsent:text"
                width: parent.width; wrapMode: Text.WordWrap; color: fw.t.dim; font.pixelSize: 12
                text: consent.ownWay ? qsTr("Lantern Audio updates firmware with Beacn's own app. It uses the installer you give it, runs the app out of sight for this one update, then deletes both.")
                                     : qsTr("Lantern Audio updates firmware with Beacn's own app. It downloads the app from Beacn's public download link, runs it out of sight for this one update, then deletes it.")
            }
            Txt {
                objectName: "fwconsent:uptodate"
                visible: fw.upToDate
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
                text: qsTr("Your %1 already has the newest firmware Lantern Audio knows of, or newer. If Beacn's app offers one anyway, Lantern Audio stops there, and you decide.").arg(fw.device.model)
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
                radius: 8; color: drop.containsDrag ? Qt.alpha(fw.t.accent, 0.14) : fw.t.panel2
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
                        width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: fw.t.faint
                        text: qsTr("Once the update is done, this file is deleted. If it doesn't finish, the file stays so you can try again.")
                    }
                }
            }
            Txt {
                width: parent.width; wrapMode: Text.WordWrap; color: fw.t.dim; font.pixelSize: 12
                text: (fw.untried ? qsTr("This is experimental.") + " " : "") + qsTr("Unplug your other Beacn gear first, and keep your ") + fw.device.model + qsTr(" plugged in until it's done.")
            }
            Txt {
                objectName: "fwconsent:untried"
                visible: fw.untried
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: fw.t.danger
                text: qsTr("Nobody has updated a %1 with Lantern Audio yet. It should work, but if it goes wrong, your device may not work any more. To be on the safe side, use Beacn's own app on Windows.").arg(fw.device.model)
            }
            Txt {
                objectName: "fwconsent:oneway"
                visible: !fw.upToDate
                width: parent.width; wrapMode: Text.WordWrap; color: fw.t.dim; font.pixelSize: 12
                text: qsTr("There's no way back to your %1's old firmware afterwards. Lantern Audio stays open and keeps the computer awake until the update is done.").arg(fw.device.model)
            }
            Txt {
                objectName: "fwconsent:answers"
                width: parent.width; wrapMode: Text.WordWrap; color: fw.t.dim; font.pixelSize: 12
                text: fw.upToDate ? qsTr("Beacn's app asks a few things on the way. Lantern Audio answers for you: no to sending reports to Beacn, and no to the microphone. It doesn't press yes to an update here.")
                    : qsTr("Beacn's app asks a few things on the way. Lantern Audio answers for you: no to sending reports to Beacn, no to the microphone, and yes to the update. If anything looks different than expected, it stops before the update.")
            }
            Txt {
                objectName: "fwconsent:time"
                width: parent.width; wrapMode: Text.WordWrap; color: fw.t.dim; font.pixelSize: 12
                text: qsTr("It usually takes about 2 minutes, and the writing itself only a few seconds (measured on a Beacn Mix). The download comes on top, about %1 MB, and is deleted afterwards.").arg(consent.ownWay ? 160 : 410)
            }
            Txt {
                objectName: "fwconsent:sound"
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
                text: fw.device.model.indexOf("Mix") >= 0 ? qsTr("Your own settings are saved first and put back at the end.")
                                                           : qsTr("Take your headphones off until it's done: Beacn's app may play your mic in them loudly. Your own settings are saved first and put back at the end.")
            }
            Toggle {
                objectName: "fwconsent:understand"
                label: qsTr("I understand")
                checked: consent.understood
                onToggled: (on) => consent.understood = on
            }
            Row {
                spacing: 8; x: parent.width - width
                PillButton { objectName: "fwconsent:cancel"; text: qsTr("Not now"); primary: fw.untried; onClicked: consent.close() }
                PillButton {
                    objectName: "fwconsent:continue"
                    text: fw.upToDate ? qsTr("Check") : fw.untried ? qsTr("Update anyway") : qsTr("Continue"); primary: !fw.untried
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
        visible: fw.running && FirmwareUpdate.trouble === ""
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
        visible: fw.running && FirmwareUpdate.trouble === ""
        text: FirmwareUpdate.by_hand && (FirmwareUpdate.step === "start" || FirmwareUpdate.step === "update") ? qsTr("Beacn's app opens in its own window. Use the mouse there: No Thanks, then the X, then Continue. From your first press on, keep everything plugged in. When the box about the update has gone, it's done: then close the window.") : FirmwareUpdate.text
        color: fw.t.dim; font.pixelSize: 12; width: parent.width; wrapMode: Text.WordWrap
    }
    PillButton {
        objectName: "fwshow:" + fw.device.id
        height: 28
        visible: fw.running && !FirmwareUpdate.by_hand && (FirmwareUpdate.step === "start" || FirmwareUpdate.step === "update")
        text: FirmwareUpdate.showing ? qsTr("Hide it again") : qsTr("Show what's happening")
        Accessible.description: qsTr("Shows Beacn's app at work, only for looking")
        onClicked: FirmwareUpdate.show(!FirmwareUpdate.showing)
    }
    Column {
        objectName: "fwtrouble:" + fw.device.id
        visible: fw.running && FirmwareUpdate.trouble !== ""
        width: parent.width; spacing: 6
        Txt { objectName: "fwtroubletext:" + fw.device.id; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
            text: FirmwareUpdate.trouble === "plug"
                  ? qsTr("Plug in your %1, and no other Beacn gear. Then press Try again.").arg(fw.device.model)
                  : FirmwareUpdate.trouble === "ready"
                  ? qsTr("Beacn's app says the update didn't work, and is ready to try again.")
                  : qsTr("Beacn's app says the update didn't work. Unplug your %1, wait a few seconds and plug it in again. Keep Lantern Audio open.").arg(fw.device.model) }
        Row {
            spacing: 8
            PillButton { objectName: "fwagain:" + fw.device.id; height: 28; primary: true; visible: FirmwareUpdate.trouble !== "failed"; text: qsTr("Try again"); onClicked: FirmwareUpdate.try_again() }
            PillButton { objectName: "fwgiveup:" + fw.device.id; height: 28; text: qsTr("Stop here"); onClicked: FirmwareUpdate.stop_here() }
        }
    }
    // By hand only the person can tell that it's over.
    Column {
        objectName: "fwasksdone:" + fw.device.id
        visible: fw.running && FirmwareUpdate.asking_done
        width: parent.width; spacing: 6
        Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
            text: (FirmwareUpdate.by_hand || FirmwareUpdate.showing ? "" : qsTr("Press \"Show what's happening\" and look at Beacn's app.") + " ") + qsTr("It closes its update window when the update is done. Is that window gone? If it still says it's updating, leave it alone: stopping now could leave your device without working firmware.") }
        Row {
            spacing: 8
            PillButton { objectName: "fwitsdone:" + fw.device.id; height: 28; text: qsTr("Yes, it's gone"); onClicked: FirmwareUpdate.its_done() }
            PillButton { objectName: "fwnotyet:" + fw.device.id; height: 28; primary: true; text: qsTr("No, still updating"); onClicked: FirmwareUpdate.not_yet() }
        }
    }
    Txt {
        id: stop
        objectName: "fwstop:" + fw.device.id
        visible: fw.running && FirmwareUpdate.can_cancel
        text: qsTr("Stop"); font.pixelSize: 12; color: stopArea.containsMouse || stop.activeFocus ? fw.t.accent : fw.t.faint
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
    Column {
        objectName: "fwreport:" + fw.device.id
        visible: fw.done && FirmwareUpdate.report_folder !== ""
        width: parent.width; spacing: 6
        Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: fw.t.dim
            text: qsTr("There's a report in a folder: a log, and pictures of Beacn's window if there are any. Nothing was sent. Look through it first, as a picture can show your device's serial number. Then send it to us, on GitHub or with the contact form.") }
        Flow {
            width: parent.width; spacing: 8
            PillButton { objectName: "fwopenreport:" + fw.device.id; height: 28; text: qsTr("Open the report"); onClicked: FirmwareUpdate.open_report() }
            PillButton { objectName: "fwgithub:" + fw.device.id; height: 28; text: "GitHub"; onClicked: fw.openPage("https://github.com/Fett-Ohart/Lantern-Audio/issues/new/choose") }
            PillButton { objectName: "fwcontact:" + fw.device.id; height: 28; text: qsTr("Contact form"); onClicked: fw.openPage("https://runepaw.games/contact/") }
        }
    }
    Column {
        objectName: "fwbyhand:" + fw.device.id
        visible: fw.done && FirmwareUpdate.offer_by_hand
        width: parent.width; spacing: 6
        Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: fw.t.dim
            text: qsTr("You can also do it yourself: Lantern Audio shows you Beacn's app and you press the buttons. Do that only if you're sure what they mean. An update that goes wrong can leave your device without working firmware.") }
        Toggle { objectName: "fwrecord:" + fw.device.id; label: qsTr("Record Beacn's window for the report"); checked: fw.record; onToggled: (on) => fw.record = on }
        PillButton { objectName: "fwtrymyself:" + fw.device.id; height: 28; text: qsTr("Let me try it myself"); onClicked: fw.byHand() }
    }
    Txt {
        id: close
        objectName: "fwclose:" + fw.device.id
        visible: fw.done
        text: "OK"; font.pixelSize: 12; color: closeArea.containsMouse || close.activeFocus ? fw.t.accent : fw.t.faint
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

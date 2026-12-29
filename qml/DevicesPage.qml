// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Connected devices, plus pretend ones in demo mode. Click a device to
// pick it; a Mix or Mix Create shows its screen, button and knob settings
// here. In demo mode you can plug and unplug pretend devices to see the app
// cope with devices coming and going.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property var devices: []
    property bool scanning: false
    property bool demo: false
    signal rescan()
    signal tryDemo()
    signal openPage(int n)
    // Neither is offered yet (the self-test turns them on for its checks).
    property bool firmwareBackup: false
    property bool firmwareUpdate: FirmwareUpdate.offered()
    // Lantern checks a device's firmware itself after an update, from what
    // this page sees.
    // The whole list goes at once, so a device missing from it reads as
    // unplugged.
    // The device being updated keeps its card while it's off USB for a moment,
    // or unplugged because Beacn's app asked for it: what to do stands there.
    property var updated: null
    readonly property var cards: updated !== null && updated.serial === FirmwareUpdate.device_serial && (FirmwareUpdate.busy || FirmwareUpdate.outcome !== "") && !devices.some((d) => d.serial === updated.serial) ? devices.concat([updated]) : devices
    Connections {
        target: FirmwareUpdate
        function onBusyChanged() { if (FirmwareUpdate.busy) page.updated = page.devices.find((d) => d.serial !== "" && d.serial === FirmwareUpdate.device_serial) || page.updated }
    }
    onDevicesChanged: FirmwareUpdate.seen_all(devices.filter((d) => d.demo !== true).map((d) => d.serial + "\t" + (d.firmware || "") + "\t" + d.model).join("\n"))
    // A pretend Mix's knob or button was used on this page.
    signal mixInput(string id, bool turn, int index, int value)
    readonly property var t: Theme.c
    // A device that can't be opened for lack of permission brings up the
    // allow button; it stays up afterwards to show how it went, until the
    // rule is removed again.
    readonly property bool needAccess: devices.some((d) => d.error === UsbAccess.permission_problem())
    property bool askedHere: false
    Connections {
        target: UsbAccess
        function onAskingChanged() { if (UsbAccess.asking && page.needAccess) page.askedHere = true }
        // Once the rule is gone again (removed in Settings) and nothing needs
        // it, the panel goes until a device needs it again.
        function onInstalledChanged() { if (UsbAccess.installed === "no" && !page.needAccess) page.askedHere = false }
    }
    readonly property bool mixPicked: DeviceHub.current_kind === "mix" || DeviceHub.current_kind === "mixcreate"
    contentWidth: width; contentHeight: Math.max(height, content.height + 40)
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    // A small word to press on a card.
    component CardLink: Txt {
        id: link
        property string says: text
        signal pressed()
        anchors.verticalCenter: parent.verticalCenter
        font.pixelSize: 13; font.weight: Font.DemiBold; color: linkArea.containsMouse || link.activeFocus ? page.t.accent : page.t.dim
        MouseArea { id: linkArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: link.pressed() }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: link.says
        Accessible.onPressAction: link.pressed()
        Keys.onSpacePressed: link.pressed()
        Keys.onReturnPressed: link.pressed()
        Keys.onEnterPressed: link.pressed()
        Rectangle {
            visible: link.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 4
            color: "transparent"; border.width: 1; border.color: page.t.accent
        }
    }
    function icon(kind) { return kind === "mix" || kind === "mixcreate" ? "mixer" : kind === "studio" ? "sound" : "mic" }

    // Lantern was ended by force in the middle of a firmware update. Beacn's
    // app goes on by itself, and devices are left alone until it's over.
    Rectangle {
        id: oldUpdate
        objectName: "oldupdate"
        property bool running: FirmwareUpdate.left_running()
        visible: running; z: 10
        x: 24; y: 14; width: page.width - 48; height: oldText.height + 28; radius: 12
        color: page.t.panel; border.color: page.t.danger; border.width: 2
        Timer { running: oldUpdate.running; interval: 2000; repeat: true; onTriggered: oldUpdate.running = FirmwareUpdate.left_running() }
        Txt { id: oldText; x: 16; y: 14; width: parent.width - 32; wrapMode: Text.WordWrap; font.pixelSize: 14
            text: qsTr("A firmware update from before is still running, so Lantern Audio leaves your gear alone. Keep your device plugged in. If this is still here after 15 minutes, restart the computer.") }
    }

    Column {
        id: content
        visible: page.cards.length > 0
        x: 24; y: 14; spacing: 16; width: page.width - 48
        Item {
            width: parent.width; height: 58
            Txt { id: head; text: qsTr("Devices"); font.pixelSize: 26; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
            Txt { anchors.top: head.bottom; anchors.topMargin: 3; width: parent.width - 160; elide: Text.ElideRight; font.pixelSize: 14; color: page.t.dim
                text: page.demo ? qsTr("Pretend gear to look around with. What you change here goes nowhere.") : qsTr("Your Beacn gear shows up here by itself when you plug it in, and so does any other mic once you've picked it. Press one to pick it.") }
            PillButton { objectName: "lookagain"; visible: page.devices.some((d) => !d.demo); anchors.right: parent.right; y: 8; text: page.scanning ? qsTr("Looking…") : qsTr("Look again"); enabled: !page.scanning; onClicked: page.rescan() }
        }
        AccessPanel {
            visible: page.needAccess || page.askedHere
            width: Math.min(parent.width, 760)
            onLookAgain: page.rescan()
        }
        Flow {
            width: parent.width; spacing: 16
            Repeater {
                model: page.cards
                Panel {
                    id: card
                    required property var modelData
                    readonly property bool picked: modelData.id === DeviceHub.current_id
                    objectName: "devicecard:" + modelData.id
                    readonly property bool sim: modelData.id.indexOf("usb:sim.") === 0
                    width: Math.max(320, Math.min(400, (content.width - 32) / 3)); height: Math.max(150, info.implicitHeight + 66)
                    border.color: page.t.accent; border.width: picked ? 2 : 0
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: DeviceHub.select(card.modelData.id) }
                    // Tab reaches each card, Space or Enter picks it. The ring shows
                    // only with keyboard focus (a click doesn't focus the card).
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Button
                    Accessible.name: (card.modelData.name !== "" ? card.modelData.name + ", " : "") + (card.modelData.name !== "" ? card.modelData.model : card.modelData.title) + (card.picked ? qsTr(", picked") : "")
                    readonly property bool isOther: modelData.kind === "other"
                    Accessible.description: isOther ? otherSays.text : card.modelData.error !== "" ? card.modelData.error : qsTr("Serial ") + card.modelData.serial
                    Accessible.onPressAction: DeviceHub.select(card.modelData.id)
                    Keys.onSpacePressed: DeviceHub.select(card.modelData.id)
                    Keys.onReturnPressed: DeviceHub.select(card.modelData.id)
                    Keys.onEnterPressed: DeviceHub.select(card.modelData.id)
                    Rectangle {
                        objectName: "focusring"
                        visible: card.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: card.radius + 4
                        color: "transparent"; border.width: 1; border.color: page.t.accent
                    }
                    EasyIcon { name: page.icon(card.modelData.kind); color: page.t.accent; width: 32; height: 32; x: 20; y: 18 }
                    Column {
                        id: info
                        x: 68; y: 16; spacing: 4; width: parent.width - 84
                        Txt { objectName: "devicename:" + card.modelData.id; text: card.modelData.name !== "" ? card.modelData.name : card.modelData.title; font.pixelSize: 18; font.weight: Font.Bold; width: parent.width; elide: Text.ElideRight }
                        Txt { visible: card.modelData.name !== ""; text: card.modelData.model; color: page.t.dim; font.pixelSize: 12 }
                        Txt { id: otherSays; visible: card.isOther; width: parent.width; wrapMode: Text.WordWrap; text: qsTr("Your computer does the work on your voice for this one."); color: page.t.dim; font.pixelSize: 12 }
                        Txt { visible: card.modelData.error === "" && !card.isOther; text: qsTr("Serial ") + (card.modelData.serial !== "" ? card.modelData.serial : "unreadable"); color: page.t.dim; font.pixelSize: 12 }
                        Txt { visible: card.modelData.error === "" && !card.isOther; text: qsTr("Firmware ") + card.modelData.firmware; color: page.t.dim; font.pixelSize: 12 }
                        FirmwareNews { device: card.modelData }
                        FirmwareUpdatePanel {
                            visible: page.firmwareUpdate && !card.isOther && card.modelData.error === "" && card.modelData.demo !== true && card.modelData.serial !== ""
                            device: card.modelData
                        }
                        Txt { visible: card.modelData.error !== ""; objectName: "problem:" + card.modelData.id; text: card.modelData.error; color: page.t.danger; font.pixelSize: 12; width: parent.width; wrapMode: Text.WordWrap }
                        Txt { visible: card.modelData.error === "" && !card.modelData.writable; text: qsTr("Press Look again to read its settings"); color: page.t.faint; font.pixelSize: 12 }
                    }
                    Row {
                        anchors.right: parent.right; anchors.bottom: parent.bottom; anchors.margins: 16; spacing: 16
                        CardLink {
                            objectName: "rename:" + card.modelData.id
                            visible: card.modelData.serial !== "" && card.modelData.error === ""
                            text: qsTr("Rename"); says: qsTr("Rename ") + (card.modelData.name !== "" ? card.modelData.name : card.modelData.model)
                            onPressed: nameBox.ask(card.modelData)
                        }
                        CardLink {
                            objectName: "makefirst:" + card.modelData.id
                            visible: card.modelData.swap === true
                            text: qsTr("Make this number 1"); says: qsTr("Make %1 number 1").arg(card.modelData.title)
                            onPressed: DeviceHub.make_first(card.modelData.id)
                        }
                        CardLink {
                            objectName: "unplug:" + card.modelData.id
                            visible: card.modelData.demo === true
                            text: qsTr("Unplug"); says: qsTr("Unplug the pretend ") + card.modelData.title
                            onPressed: DeviceHub.demo_unplug(card.modelData.id)
                        }
                        Rectangle {
                            visible: card.sim
                            objectName: "simtag:" + card.modelData.id
                            width: simTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18)
                            Txt { id: simTag; anchors.centerIn: parent; text: qsTr("Simulated"); font.pixelSize: 12; color: page.t.accent2 }
                        }
                        Rectangle {
                            visible: card.modelData.demo === true
                            width: tag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18)
                            Txt { id: tag; anchors.centerIn: parent; text: qsTr("Pretend"); font.pixelSize: 12; color: page.t.accent2 }
                        }
                    }
                }
            }
        }
        // Two of the same device: each keeps its own settings.
        Row {
            objectName: "twinnote"
            visible: page.devices.some((d) => d.twin && d.error === "")
            spacing: 8
            Txt { text: qsTr("Two of the same device? Each one keeps its own settings."); color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
            Info { name: "twins"; anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Lantern Audio tells them apart by a scrambled code made from their serial numbers, kept only on this PC. The numbers after their names stay the same whichever port you use. If they're the wrong way round, Make this number 1 swaps their numbers and settings. Pick one here, or at the top of the Mic and Headphones pages, to change its settings.") }
        }
        // More than one mic: which one the mixer's Mic channel hears.
        Row {
            objectName: "mixermic"
            visible: !page.demo && (MixState.mics.length > 1 || MixState.otherMics.length > 0)
            spacing: 10
            Txt { text: qsTr("Mic in the mixer"); color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
            MixerMicDrop { objectName: "mixermicpick"; devices: page.devices }
            Info { name: "mixermic"; anchors.verticalCenter: parent.verticalCenter
                text: qsTr("The mixer's Mic channel, your mixes and your stream use this one. It can be any mic or headset your computer has. With one that isn't Beacn's, your computer does the work on your voice, and Lantern only listens to it once you've picked it here.") }
        }
        Row {
            visible: page.demo
            spacing: 10
            Txt { text: qsTr("Plug in a pretend"); color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
            Repeater {
                model: [["mic", qsTr("Mic")], ["studio", qsTr("Studio")], ["mix", qsTr("Mix")], ["mixcreate", qsTr("Mix Create")], ["other", qsTr("Other mic")]]
                PillButton { required property var modelData; objectName: "plug:" + modelData[0]; text: modelData[1]; onClicked: DeviceHub.demo_plug(modelData[0]) }
            }
        }

        // "Check this device" for a picked real Mic or Studio.
        GearCheckPanel {
            readonly property var picked: page.devices.find((d) => d.id === DeviceHub.current_id) || null
            visible: picked !== null && picked.demo !== true && picked.error === "" && (picked.kind === "mic" || picked.kind === "studio")
            device: picked
            width: Math.min(parent.width, 760)
        }

        // A picked Mix or Mix Create that works: its screen, knobs and
        // settings. (Not one that couldn't be opened.)
        MixPanel {
            objectName: "mixpanel"
            visible: page.mixPicked && page.devices.some((d) => d.id === DeviceHub.current_id && d.error === "")
            width: parent.width
            onInput: (id, turn, index, value) => page.mixInput(id, turn, index, value)
        }

        // Firmware backup for the picked device. Not offered for now: no
        // real device has been seen giving its firmware back. The self-test
        // shows it, so the code behind it stays tested.
        FirmwarePanel {
            readonly property var picked: page.devices.find((d) => d.id === DeviceHub.current_id) || null
            visible: page.firmwareBackup && ((picked !== null && picked.error === "") || holding)
            device: picked
            devices: page.devices
            width: Math.min(parent.width, 760)
        }

        Row {
            visible: !page.mixPicked && DeviceHub.current_kind !== ""
            spacing: 10
            PillButton { objectName: "devices:mic"; primary: true; text: qsTr("Mic settings"); onClicked: page.openPage(3) }
            PillButton { objectName: "devices:headphones"; visible: DeviceHub.current_kind !== "other"; text: qsTr("Headphones in it"); onClicked: page.openPage(4) }
        }
    }

    Column {
        visible: page.cards.length === 0
        objectName: "nodevices"
        anchors.centerIn: parent; spacing: 14; width: Math.min(page.width - 64, 520)
        Txt { width: parent.width; horizontalAlignment: Text.AlignHCenter; font.pixelSize: 20
            text: page.scanning ? qsTr("Looking for Beacn devices…") : qsTr("No Beacn devices found") }
        Txt { visible: !page.scanning; width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: page.t.dim
            text: page.demo ? qsTr("Plug in a Beacn Mic, Studio, Mix or Mix Create, or bring back the pretend devices.")
                            : qsTr("Plug in a Beacn Mic, Studio, Mix or Mix Create. To look around without any hardware, try demo mode.") }
        Txt { visible: anyMic.visible; width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: page.t.dim; text: qsTr("Or use another mic you have. Lantern doesn't listen to any of them before you pick one.") }
        MixerMicDrop { id: anyMic; objectName: "anymic"; visible: !page.scanning && !page.demo && MixState.otherMics.length > 0; anchors.horizontalCenter: parent.horizontalCenter }
        Row {
            anchors.horizontalCenter: parent.horizontalCenter; spacing: 10; visible: !page.scanning
            PillButton { text: qsTr("Look again"); onClicked: page.rescan() }
            PillButton { objectName: "demoagain"; text: page.demo ? qsTr("Bring back the pretend devices") : qsTr("Try demo mode"); primary: true; onClicked: page.tryDemo() }
        }
    }

    readonly property alias namePopup: nameBox
    Popup {
        id: nameBox
        objectName: "devicerename"
        parent: page; width: 340; padding: 14; modal: true; focus: true
        x: (page.width - width) / 2; y: Math.max(24, page.height / 3 - height / 2)
        background: Rectangle { radius: 10; color: page.t.popup; border.color: page.t.border }
        // The card can go while this is open (unplugged), so what it needs
        // is kept here.
        property string which: ""
        property string model: ""
        function ask(d) { which = d.id; model = d.model; field.text = d.name; err.text = ""; open(); field.forceActiveFocus(); field.selectAll() }
        function done() { err.text = DeviceHub.rename_device(which, field.text); if (err.text === "") close() }
        contentItem: Column {
            spacing: 8
            Txt { text: qsTr("Name this ") + nameBox.model; font.weight: Font.DemiBold; font.pixelSize: 14 }
            TextField {
                id: field
                objectName: "devicerename:field"
                width: 310; height: 34; maximumLength: 40; placeholderText: nameBox.model
                font.pixelSize: 14; font.family: Theme.font; color: page.t.text; placeholderTextColor: page.t.faint; selectByMouse: true
                background: Rectangle { radius: 8; color: page.t.panel2; border.color: field.activeFocus ? page.t.accent : page.t.border }
                onAccepted: nameBox.done()
            }
            Txt { id: err; objectName: "devicerename:error"; visible: text !== ""; color: page.t.danger; width: 310; wrapMode: Text.WordWrap; font.pixelSize: 12 }
            Txt { width: 310; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim; text: qsTr("The name stays on this computer. Leave it empty to go back to ") + nameBox.model + "." }
            Row { spacing: 8; x: 310 - width
                PillButton { text: qsTr("Cancel"); onClicked: nameBox.close() }
                PillButton { objectName: "devicerename:ok"; text: qsTr("Save"); primary: true; onClicked: nameBox.done() } }
        }
    }
}

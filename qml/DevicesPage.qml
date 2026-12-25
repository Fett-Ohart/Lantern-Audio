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
    // Neither is offered yet (the self-test turns them on for its checks).
    property bool firmwareBackup: false
    property bool firmwareUpdate: FirmwareUpdate.offered()
    // Lantern checks a device's firmware itself after an update, from what
    // this page sees.
    // The whole list goes at once, so a device missing from it reads as
    // unplugged.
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

    readonly property var mics: SoundHub.mics_json ? JSON.parse(SoundHub.mics_json) : []
    // Two Mics have the same label in the sound settings, so name them as
    // the cards do. The sound device's own name holds the serial number.
    function micLabel(m) {
        var d = page.devices.find((d) => d.demo !== true && d.serial !== "" && m.name.indexOf(d.serial) >= 0)
        return d ? d.title : m.label
    }
    // A small word to press on a card.
    component CardLink: Txt {
        id: link
        property string says: text
        signal pressed()
        anchors.verticalCenter: parent.verticalCenter
        font.pixelSize: 11; color: linkArea.containsMouse || link.activeFocus ? page.t.accent : page.t.dim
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
    function icon(kind) { return kind === "mix" || kind === "mixcreate" ? "device" : (kind === "studio" ? "strip" : "mic") }

    Column {
        id: content
        visible: page.devices.length > 0
        x: 24; y: 20; spacing: 14; width: page.width - 48
        Column {
            spacing: 6
            Txt { text: qsTr("Devices"); font.pixelSize: 24; font.weight: Font.Bold }
            Txt { text: page.demo ? qsTr("Demo mode is on, so pretend devices are listed too. Changes to them aren't sent anywhere.") : qsTr("Beacn devices plugged into this computer. Click one to pick it."); color: page.t.dim }
        }
        Row {
            visible: page.devices.some((d) => !d.demo)
            spacing: 12
            PillButton { objectName: "lookagain"; text: page.scanning ? qsTr("Looking…") : qsTr("Look again"); enabled: !page.scanning; onClicked: page.rescan() }
            Txt { anchors.verticalCenter: parent.verticalCenter; color: page.t.faint; font.pixelSize: 12
                text: qsTr("Devices show up here by themselves when you plug them in.") }
        }
        AccessPanel {
            visible: page.needAccess || page.askedHere
            width: Math.min(parent.width, 760)
            onLookAgain: page.rescan()
        }
        Flow {
            width: parent.width; spacing: 16
            Repeater {
                model: page.devices
                Panel {
                    id: card
                    required property var modelData
                    readonly property bool picked: modelData.id === DeviceHub.current_id
                    objectName: "devicecard:" + modelData.id
                    readonly property bool sim: modelData.id.indexOf("usb:sim.") === 0
                    width: 300; height: Math.max(132, info.implicitHeight + 56)
                    border.color: picked ? page.t.accent : page.t.border
                    border.width: picked ? 2 : 1
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: DeviceHub.select(card.modelData.id) }
                    // Tab reaches each card, Space or Enter picks it. The ring shows
                    // only with keyboard focus (a click doesn't focus the card).
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Button
                    Accessible.name: (card.modelData.name !== "" ? card.modelData.name + ", " : "") + (card.modelData.name !== "" ? card.modelData.model : card.modelData.title) + (card.picked ? qsTr(", picked") : "")
                    Accessible.description: card.modelData.error !== "" ? card.modelData.error : qsTr("Serial ") + card.modelData.serial
                    Accessible.onPressAction: DeviceHub.select(card.modelData.id)
                    Keys.onSpacePressed: DeviceHub.select(card.modelData.id)
                    Keys.onReturnPressed: DeviceHub.select(card.modelData.id)
                    Keys.onEnterPressed: DeviceHub.select(card.modelData.id)
                    Rectangle {
                        objectName: "focusring"
                        visible: card.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: card.radius + 4
                        color: "transparent"; border.width: 1; border.color: page.t.accent
                    }
                    Icon { name: page.icon(card.modelData.kind); color: page.t.accent; width: 34; height: 34; x: 18; y: 18 }
                    Column {
                        id: info
                        x: 66; y: 16; spacing: 4; width: parent.width - 80
                        Txt { objectName: "devicename:" + card.modelData.id; text: card.modelData.name !== "" ? card.modelData.name : card.modelData.title; font.pixelSize: 17; font.weight: Font.DemiBold; width: parent.width; elide: Text.ElideRight }
                        Txt { visible: card.modelData.name !== ""; text: card.modelData.model; color: page.t.dim; font.pixelSize: 12 }
                        Txt { visible: card.modelData.error === ""; text: qsTr("Serial ") + (card.modelData.serial !== "" ? card.modelData.serial : "unreadable"); color: page.t.dim; font.pixelSize: 12 }
                        Txt { visible: card.modelData.error === ""; text: qsTr("Firmware ") + card.modelData.firmware; color: page.t.dim; font.pixelSize: 12 }
                        FirmwareNews { device: card.modelData }
                        FirmwareUpdatePanel {
                            visible: page.firmwareUpdate && card.modelData.error === "" && card.modelData.demo !== true && card.modelData.serial !== ""
                            device: card.modelData
                        }
                        Txt { visible: card.modelData.error !== ""; objectName: "problem:" + card.modelData.id; text: card.modelData.error; color: page.t.danger; font.pixelSize: 12; width: parent.width; wrapMode: Text.WordWrap }
                        Txt { visible: card.modelData.error === "" && !card.modelData.writable; text: qsTr("Press Look again to read its settings"); color: page.t.faint; font.pixelSize: 11 }
                    }
                    Row {
                        anchors.right: parent.right; anchors.bottom: parent.bottom; anchors.margins: 12; spacing: 8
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
                            Txt { id: simTag; anchors.centerIn: parent; text: qsTr("Simulated"); font.pixelSize: 11; color: page.t.accent2 }
                        }
                        Rectangle {
                            visible: card.modelData.demo === true
                            width: tag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18)
                            Txt { id: tag; anchors.centerIn: parent; text: qsTr("Pretend"); font.pixelSize: 11; color: page.t.accent2 }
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
        // More than one Beacn mic: which one the mixer's Mic channel hears.
        Row {
            objectName: "mixermic"
            visible: !page.demo && page.mics.length > 1
            spacing: 10
            Txt { text: qsTr("Mic in the mixer"); color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
            Drop {
                objectName: "mixermicpick"
                width: 260; implicitHeight: 30; size: 12; textColor: page.t.text
                model: page.mics.map((m) => page.micLabel(m))
                currentIndex: page.mics.findIndex((m) => m.name === SoundHub.mic_from)
                onActivated: (i) => SoundHub.pick_mic(page.mics[i].name)
            }
            Info { name: "mixermic"; anchors.verticalCenter: parent.verticalCenter
                text: qsTr("You have more than one Beacn mic plugged in. The mixer's Mic channel, your mixes and your stream use this one.") }
        }
        Row {
            visible: page.demo
            spacing: 10
            Txt { text: qsTr("Plug in a pretend"); color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
            Repeater {
                model: [["mic", qsTr("Mic")], ["studio", qsTr("Studio")], ["mix", qsTr("Mix")], ["mixcreate", qsTr("Mix Create")]]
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

        Txt {
            visible: !page.mixPicked && DeviceHub.current_kind !== ""
            text: qsTr("Settings for a Mic or Studio are on the Mic and Headphones pages."); color: page.t.faint
        }
    }

    Column {
        visible: page.devices.length === 0
        objectName: "nodevices"
        anchors.centerIn: parent; spacing: 14; width: Math.min(page.width - 64, 520)
        Txt { width: parent.width; horizontalAlignment: Text.AlignHCenter; font.pixelSize: 20
            text: page.scanning ? qsTr("Looking for Beacn devices…") : qsTr("No Beacn devices found") }
        Txt { visible: !page.scanning; width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: page.t.dim
            text: page.demo ? qsTr("Plug in a Beacn Mic, Studio, Mix or Mix Create, or bring back the pretend devices.")
                            : qsTr("Plug in a Beacn Mic, Studio, Mix or Mix Create. To look around without any hardware, try demo mode.") }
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
        background: Rectangle { radius: Math.min(page.t.radius, 10); color: page.t.popup; border.color: page.t.border }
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
                background: Rectangle { radius: Math.min(page.t.radius, 8); color: page.t.panel2; border.color: field.activeFocus ? page.t.accent : page.t.border }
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

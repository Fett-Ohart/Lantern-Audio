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
    // Lantern checks a device's firmware itself after an update, from what
    // this page sees.
    // The whole list goes at once, so a device missing from it reads as
    // unplugged.
    onDevicesChanged: FirmwareUpdate.seen_all(devices.filter((d) => d.demo !== true && d.serial).map((d) => d.serial + "\t" + (d.firmware || "")).join("\n"))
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

    function icon(kind) { return kind === "mix" || kind === "mixcreate" ? "device" : (kind === "studio" ? "strip" : "mic") }

    Column {
        id: content
        visible: page.devices.length > 0
        x: 24; y: 20; spacing: 14; width: page.width - 48
        Column {
            spacing: 6
            Txt { text: "Devices"; font.pixelSize: 24; font.weight: Font.Bold }
            Txt { text: page.demo ? "Demo mode is on, so pretend devices are listed too. Changes to them aren't sent anywhere." : "Beacn devices plugged into this computer. Click one to pick it."; color: page.t.dim }
        }
        Row {
            visible: page.devices.some((d) => !d.demo)
            spacing: 12
            PillButton { objectName: "lookagain"; text: page.scanning ? "Looking…" : "Look again"; enabled: !page.scanning; onClicked: page.rescan() }
            Txt { anchors.verticalCenter: parent.verticalCenter; color: page.t.faint; font.pixelSize: 12
                text: "Devices show up here by themselves when you plug them in." }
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
                    width: 300; height: Math.max(132, info.implicitHeight + 52)
                    border.color: picked ? page.t.accent : page.t.border
                    border.width: picked ? 2 : 1
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: DeviceHub.select(card.modelData.id) }
                    // Tab reaches each card, Space or Enter picks it. The ring shows
                    // only with keyboard focus (a click doesn't focus the card).
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Button
                    Accessible.name: card.modelData.model + (card.picked ? ", picked" : "")
                    Accessible.description: card.modelData.error !== "" ? card.modelData.error : "Serial " + card.modelData.serial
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
                        Txt { text: card.modelData.model; font.pixelSize: 17; font.weight: Font.DemiBold; width: parent.width; elide: Text.ElideRight }
                        Txt { visible: card.modelData.error === ""; text: "Serial " + (card.modelData.serial !== "" ? card.modelData.serial : "unreadable"); color: page.t.dim; font.pixelSize: 12 }
                        Txt { visible: card.modelData.error === ""; text: "Firmware " + card.modelData.firmware; color: page.t.dim; font.pixelSize: 12 }
                        FirmwareUpdatePanel {
                            visible: card.modelData.error === "" && card.modelData.demo !== true && card.modelData.serial !== ""
                            device: card.modelData
                        }
                        Txt { visible: card.modelData.error !== ""; objectName: "problem:" + card.modelData.id; text: card.modelData.error; color: page.t.danger; font.pixelSize: 12; width: parent.width; wrapMode: Text.WordWrap }
                        Txt { visible: card.modelData.error === "" && !card.modelData.writable; text: "Press Look again to read its settings"; color: page.t.faint; font.pixelSize: 11 }
                    }
                    Row {
                        anchors.right: parent.right; anchors.bottom: parent.bottom; anchors.margins: 12; spacing: 8
                        Txt {
                            id: unplug
                            visible: card.modelData.demo === true
                            objectName: "unplug:" + card.modelData.id
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Unplug"; font.pixelSize: 11; color: unplugArea.containsMouse || unplug.activeFocus ? page.t.accent : page.t.faint
                            MouseArea { id: unplugArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                onClicked: DeviceHub.demo_unplug(card.modelData.id) }
                            activeFocusOnTab: true
                            Accessible.role: Accessible.Button
                            Accessible.name: "Unplug the pretend " + card.modelData.model
                            Accessible.onPressAction: DeviceHub.demo_unplug(card.modelData.id)
                            Keys.onSpacePressed: DeviceHub.demo_unplug(card.modelData.id)
                            Keys.onReturnPressed: DeviceHub.demo_unplug(card.modelData.id)
                            Keys.onEnterPressed: DeviceHub.demo_unplug(card.modelData.id)
                            Rectangle {
                                visible: unplug.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 4
                                color: "transparent"; border.width: 1; border.color: page.t.accent
                            }
                        }
                        Rectangle {
                            visible: card.sim
                            objectName: "simtag:" + card.modelData.id
                            width: simTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18)
                            Txt { id: simTag; anchors.centerIn: parent; text: "Simulated"; font.pixelSize: 11; color: page.t.accent2 }
                        }
                        Rectangle {
                            visible: card.modelData.demo === true
                            width: tag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18)
                            Txt { id: tag; anchors.centerIn: parent; text: "Pretend"; font.pixelSize: 11; color: page.t.accent2 }
                        }
                    }
                }
            }
        }
        Row {
            visible: page.demo
            spacing: 10
            Txt { text: "Plug in a pretend"; color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
            Repeater {
                model: [["mic", "Mic"], ["studio", "Studio"], ["mix", "Mix"], ["mixcreate", "Mix Create"]]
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

        // Firmware backup for the picked device (read-only). It stays while
        // the device is away in its firmware mode.
        FirmwarePanel {
            readonly property var picked: page.devices.find((d) => d.id === DeviceHub.current_id) || null
            visible: (picked !== null && picked.error === "") || holding
            device: picked
            devices: page.devices
            width: Math.min(parent.width, 760)
        }

        // Settings for a picked Mix or Mix Create
        Txt {
            objectName: "mixnotsent"
            visible: page.mixPicked && DeviceHub.current_id.indexOf("demo:") !== 0
            width: Math.min(parent.width, 760); wrapMode: Text.WordWrap; color: page.t.dim
            text: "These settings show here but can't be sent to a real Mix yet."
        }
        Flow {
            visible: page.mixPicked
            width: parent.width; spacing: 14
            Section {
                title: "Screen and buttons"; group: "display"; width: implicitWidth; height: implicitHeight
                Column {
                    spacing: 10
                    Row {
                        spacing: 10
                        Knob { key: "display.brightness"; label: "Screen" }
                        Knob { key: "buttons.brightness"; label: "Buttons" }
                        Column { spacing: 6; anchors.verticalCenter: parent.verticalCenter
                            Txt { text: "Dim the screen after"; font.pixelSize: 11; color: page.t.dim }
                            KeyDrop { key: "display.dim_after"; width: 160 } }
                    }
                    Txt { text: "Button colour"; font.pixelSize: 11; color: page.t.dim }
                    Swatches { key: "buttons.color" }
                    Toggle { visible: DeviceHub.current_kind === "mixcreate"; key: "faders.touch"; label: "Touch-sensitive faders" }
                }
            }
            Section {
                title: "Knob colours"; group: "knobs"; width: implicitWidth; height: implicitHeight
                Column {
                    spacing: 8
                    Txt { text: "Knob 1"; font.pixelSize: 11; color: page.t.dim }
                    Swatches { key: "knob1.color" }
                    Txt { text: "Knob 2"; font.pixelSize: 11; color: page.t.dim }
                    Swatches { key: "knob2.color" }
                    Txt { text: "Knob 3"; font.pixelSize: 11; color: page.t.dim }
                    Swatches { key: "knob3.color" }
                    Txt { text: "Knob 4"; font.pixelSize: 11; color: page.t.dim }
                    Swatches { key: "knob4.color" }
                }
            }
        }
        Txt {
            visible: !page.mixPicked && DeviceHub.current_kind !== ""
            text: "Settings for a Mic or Studio are on the Mic and Headphones pages."; color: page.t.faint
        }
    }

    Column {
        visible: page.devices.length === 0
        objectName: "nodevices"
        anchors.centerIn: parent; spacing: 14; width: Math.min(page.width - 64, 520)
        Txt { width: parent.width; horizontalAlignment: Text.AlignHCenter; font.pixelSize: 20
            text: page.scanning ? "Looking for Beacn devices…" : "No Beacn devices found" }
        Txt { visible: !page.scanning; width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: page.t.dim
            text: page.demo ? "Plug in a Beacn Mic, Studio, Mix or Mix Create, or bring back the pretend devices."
                            : "Plug in a Beacn Mic, Studio, Mix or Mix Create. To look around without any hardware, try demo mode." }
        Row {
            anchors.horizontalCenter: parent.horizontalCenter; spacing: 10; visible: !page.scanning
            PillButton { text: "Look again"; onClicked: page.rescan() }
            PillButton { objectName: "demoagain"; text: page.demo ? "Bring back the pretend devices" : "Try demo mode"; primary: true; onClicked: page.tryDemo() }
        }
    }
}

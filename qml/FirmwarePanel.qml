// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Firmware backup for the picked device, on the Devices page. Read-only:
// Lantern reads the device's firmware twice, checks both copies match and
// saves one, with a checksum and an info file, in a folder the person
// picks. Putting firmware back isn't here; that's a separate decision.
// The work is done by FirmwareBackup (src/firmware_hub.rs).
import QtQuick
import LanternAudio

Panel {
    id: box
    // The picked device's entry from DeviceHub.devices_json.
    property var device: null
    readonly property var t: Theme.c
    readonly property var ready: device ? JSON.parse(FirmwareBackup.readiness(device.id, device.kind, device.firmware)) : ({ state: "gone", text: "" })
    readonly property bool mine: device !== null && FirmwareBackup.for_id === device.id
    readonly property bool real: device !== null && device.id.indexOf("usb:") === 0 && device.id.indexOf("usb:sim.") !== 0
    readonly property bool canBackUp: (ready.state === "ready" || ready.state === "experimental") && !FirmwareBackup.busy
    objectName: "firmwarepanel"
    height: col.implicitHeight + 40

    Icon { name: "device"; color: box.t.accent; width: 30; height: 30; x: 22; y: 22 }
    Column {
        id: col
        x: 68; y: 20; width: box.width - 92; spacing: 10
        Row {
            spacing: 8
            Txt { objectName: "firmwarehead"; text: "Firmware backup"; font.pixelSize: 17; font.weight: Font.DemiBold }
            Rectangle {
                objectName: "firmwareexperimental"
                visible: box.real
                anchors.verticalCenter: parent.verticalCenter
                width: expTag.width + 16; height: 22; radius: 11; color: Qt.alpha(box.t.accent2, 0.18)
                Txt { id: expTag; anchors.centerIn: parent; text: "Experimental"; font.pixelSize: 11; color: box.t.accent2 }
            }
            Info {
                name: "firmware"
                anchors.verticalCenter: parent.verticalCenter
                text: "Firmware is the small program that runs inside your Beacn gear. A backup is a copy of it saved on this computer, so the version you have now isn't lost. Making one only reads from the device; it never changes it."
            }
        }
        Txt {
            objectName: "firmwarewhy"
            width: parent.width; wrapMode: Text.WordWrap; color: box.t.dim
            text: box.device ? "Save a copy of your " + box.device.model + "'s firmware (version " + box.device.firmware + ") in a folder you pick." : ""
        }
        Column {
            spacing: 4; width: parent.width
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: "•  Read-only: Lantern Audio reads the firmware twice and keeps it only if both copies match." }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: "•  Saved with a checksum and a small info file (model, version, date), never your serial number." }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: "•  It's a personal copy: Lantern Audio never uploads or shares it." }
        }
        Txt {
            objectName: "firmwarewarning"
            visible: box.real
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.accent2
            text: "Experimental: backing up real Beacn gear hasn't been tested on real devices yet. It only reads and never switches or changes your device. Whatever happens, please copy the details below into a bug report so we can make it work for everyone."
        }
        Txt {
            objectName: "firmwareready"
            visible: box.ready.state !== "ready" && box.ready.text !== ""
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.faint
            text: box.ready.text
        }
        Row {
            spacing: 10
            PillButton {
                objectName: "firmwarebackup"
                primary: true
                enabled: box.canBackUp
                text: FirmwareBackup.busy ? "Backing up…" : "Back up firmware…"
                onClicked: FirmwareBackup.back_up(box.device.id, box.device.kind, box.device.firmware)
            }
            PillButton {
                objectName: "firmwarecheck"
                enabled: !FirmwareBackup.busy && box.device !== null
                text: "Check a backup…"
                onClicked: FirmwareBackup.check_backup(box.device.id, box.device.kind)
            }
        }
        Txt {
            objectName: "firmwarenote"
            textFormat: Text.PlainText
            visible: box.mine && text !== ""
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
            color: FirmwareBackup.outcome === "saved" || FirmwareBackup.outcome === "checked" ? box.t.accent
                 : FirmwareBackup.outcome === "cancelled" ? box.t.dim : box.t.danger
            text: FirmwareBackup.note
        }
        Txt {
            objectName: "firmwarefolder"
            textFormat: Text.PlainText
            visible: box.mine && FirmwareBackup.folder_name !== "" && (FirmwareBackup.outcome === "saved" || FirmwareBackup.outcome === "checked")
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 11; color: box.t.faint
            text: "Folder: " + FirmwareBackup.folder_name
        }
        ReportBox {
            objectName: "firmwarereport"
            visible: box.real && (box.ready.report || "") !== ""
            width: parent.width
            report: (box.ready.report || "") + (box.mine && FirmwareBackup.note !== "" ? " Result: " + FirmwareBackup.note : "")
        }
    }
}

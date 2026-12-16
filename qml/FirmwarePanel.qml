// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Firmware backup for the picked device, on the Devices page. Read-only:
// Lantern switches the device into its firmware mode for a moment, reads
// its firmware twice, checks both copies match, switches it back and
// saves one copy, with a checksum and an info file, in a folder the
// person picks. Putting firmware back isn't here; that's a separate
// decision. The work is done by FirmwareBackup (src/firmware_hub.rs).
//
// While switched, the device leaves the USB bus and comes back with a new
// id, so the panel holds on to it ("held") until it's back, then picks it
// again.
import QtQuick
import LanternAudio

Panel {
    id: box
    // The picked device's entry from DeviceHub.devices_json.
    property var device: null
    // Every device's entry, to spot the backed-up one coming back.
    property var devices: []
    // The device being backed up, as it was when the backup started.
    property var held: null
    // Which device that is (kind and serial), kept apart from `held` so
    // `held` can follow it to its new id.
    property string heldKey: ""
    // The backup just ended; give the device a moment to come back.
    property bool justDone: false
    // It came back after the backup started (so it's no longer stuck).
    property bool cameBack: false
    readonly property var t: Theme.c
    readonly property var heldNow: heldKey !== "" ? (devices.find((d) => d.kind + "/" + d.serial === heldKey) || null) : null
    // Keep showing the device while it's away in its firmware mode, or
    // stuck there.
    readonly property bool holding: held !== null && (FirmwareBackup.busy
        || (!cameBack && heldNow === null && (FirmwareBackup.outcome === "stuck" || (justDone && FirmwareBackup.outcome !== ""))))
    readonly property var dev: holding ? held : device
    readonly property var ready: dev ? JSON.parse(FirmwareBackup.readiness(dev.id, dev.kind, dev.firmware)) : ({ state: "gone", text: "" })
    readonly property bool mine: dev !== null && (FirmwareBackup.for_id === dev.id
        || (FirmwareBackup.for_id !== "" && held !== null && dev.kind + "/" + dev.serial === heldKey && (FirmwareBackup.for_id === held.id || cameBack)))
    readonly property bool real: dev !== null && dev.id.indexOf("usb:") === 0 && dev.id.indexOf("usb:sim.") !== 0
    // Not while a profile is still turning the volume up or asking about
    // phantom power: the device leaves for a moment during a backup.
    readonly property bool canBackUp: (ready.state === "ready" || ready.state === "experimental") && !FirmwareBackup.busy && !holding
        && !DeviceHub.ramping && DeviceHub.phantom_question === ""
    readonly property string stageText: !box.dev ? ""
        : FirmwareBackup.stage === "switching" ? "Switching your " + box.dev.model + " into its firmware mode…"
        : FirmwareBackup.stage === "reading1" ? "Reading the firmware (copy 1 of 2)…"
        : FirmwareBackup.stage === "reading2" ? "Reading the firmware again (copy 2 of 2)…"
        : FirmwareBackup.stage === "returning" ? "Putting your " + box.dev.model + " back to normal…"
        : FirmwareBackup.busy ? "Getting ready…" : ""

    Connections {
        target: FirmwareBackup
        function onBusyChanged() {
            if (FirmwareBackup.busy && box.device !== null && FirmwareBackup.for_id === box.device.id) {
                box.held = box.device
                box.heldKey = box.device.serial !== "" ? box.device.kind + "/" + box.device.serial : ""
                box.cameBack = false
                box.justDone = false
            } else if (!FirmwareBackup.busy && box.held !== null) {
                box.justDone = true
                settle.restart()
            }
        }
    }
    Timer { id: settle; interval: 5000; onTriggered: box.justDone = false }
    // Back from its firmware mode with a new id: pick it again.
    onHeldNowChanged: {
        if (heldNow !== null && held !== null && heldNow.id !== held.id) {
            var id = heldNow.id
            held = heldNow
            cameBack = true
            Qt.callLater(function () { DeviceHub.select(id) })
        }
    }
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
                text: "Firmware is the small program that runs inside your Beacn gear. A backup is a copy of it saved on this computer, so the version you have now isn't lost. To read it, Lantern Audio switches the device into its firmware mode for a moment and then back. Making a backup only reads from the device; it never changes it."
            }
        }
        Txt {
            objectName: "firmwarewhy"
            width: parent.width; wrapMode: Text.WordWrap; color: box.t.dim
            text: box.dev ? "Save a copy of your " + box.dev.model + "'s firmware (version " + box.dev.firmware + ") in a folder you pick." : ""
        }
        Column {
            spacing: 4; width: parent.width
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: "•  Read-only: Lantern Audio reads the firmware twice and keeps it only if both copies match." }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: "•  Your device switches into its firmware mode while it's read, so its sound stops until it's back to normal." }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: "•  Saved with a checksum and a small info file (model, version, date), never your serial number." }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: "•  It's a personal copy: Lantern Audio never uploads or shares it." }
        }
        Txt {
            objectName: "firmwarewarning"
            visible: box.real
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.accent2
            text: "Experimental: backing up real Beacn gear hasn't been tested on real devices yet. It only reads and never changes your device, but it does switch it into its firmware mode for a moment. If your device doesn't come back by itself, unplug it, wait a few seconds and plug it back in. Whatever happens, please copy the details below into a bug report so we can make it work for everyone."
        }
        Txt {
            objectName: "firmwareready"
            visible: box.ready.state !== "ready" && box.ready.text !== ""
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.faint
            text: box.ready.text
        }
        Txt {
            objectName: "firmwarestage"
            visible: FirmwareBackup.busy && box.mine
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.accent
            text: box.stageText
        }
        Row {
            spacing: 10
            PillButton {
                objectName: "firmwarebackup"
                primary: true
                enabled: box.canBackUp
                text: FirmwareBackup.busy ? "Backing up…" : "Back up firmware…"
                onClicked: FirmwareBackup.back_up(box.dev.id, box.dev.kind, box.dev.firmware)
            }
            PillButton {
                objectName: "firmwarestop"
                visible: FirmwareBackup.busy && box.mine
                text: "Stop"
                onClicked: FirmwareBackup.stop()
            }
            PillButton {
                objectName: "firmwarecheck"
                enabled: !FirmwareBackup.busy && box.dev !== null
                text: "Check a backup…"
                onClicked: FirmwareBackup.check_backup(box.dev.id, box.dev.kind)
            }
        }
        Txt {
            objectName: "firmwarenote"
            textFormat: Text.PlainText
            visible: box.mine && text !== ""
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
            color: FirmwareBackup.outcome === "saved" || FirmwareBackup.outcome === "checked" ? box.t.accent
                 : FirmwareBackup.outcome === "cancelled" ? box.t.dim
                 : FirmwareBackup.outcome === "stuck" ? box.t.accent2 : box.t.danger
            text: FirmwareBackup.note
        }
        Txt {
            objectName: "firmwarefolder"
            textFormat: Text.PlainText
            visible: box.mine && FirmwareBackup.folder_name !== ""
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

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Firmware backup for the picked device, on the Devices page. A backup
// only reads: Lantern switches the device into its firmware mode for a
// moment, reads its firmware twice, checks both copies match, switches it
// back and saves one copy, with a checksum and an info file, in a folder
// the person picks.
//
// Putting a backup back (experimental) writes to the device. It always asks
// first. On real gear the button is greyed out until the person turns it
// on through three warnings, and it stays on only until Lantern Audio
// closes. The work is done by FirmwareBackup (src/firmware_hub.rs).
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
    // Turning on putting backups back on real gear: 0 not started, then
    // warning 1, 2 and 3.
    property int unlockStep: 0
    property bool understood: false
    // Writing has started in this job, so Stop no longer works.
    property bool writing: false
    readonly property var t: Theme.c
    readonly property var heldNow: heldKey !== "" ? (devices.find((d) => d.kind + "/" + d.serial === heldKey) || null) : null
    // Keep showing the device while it's away in its firmware mode, or
    // stuck there.
    readonly property bool holding: held !== null && (FirmwareBackup.busy
        || (!cameBack && heldNow === null && (FirmwareBackup.outcome === "stuck" || FirmwareBackup.outcome === "leftinmode"
            || FirmwareBackup.can_try_again || (justDone && FirmwareBackup.outcome !== ""))))
    readonly property var dev: holding ? held : device
    readonly property var ready: dev ? JSON.parse(FirmwareBackup.readiness(dev.id, dev.kind, dev.firmware)) : ({ state: "gone", text: "" })
    readonly property bool mine: dev !== null && (FirmwareBackup.for_id === dev.id
        || (FirmwareBackup.for_id !== "" && held !== null && dev.kind + "/" + dev.serial === heldKey && (FirmwareBackup.for_id === held.id || cameBack)))
    readonly property bool real: dev !== null && dev.id.indexOf("usb:") === 0 && dev.id.indexOf("usb:sim.") !== 0
    // Not while a profile is still turning the volume up or asking about
    // phantom power: the device leaves for a moment during a backup.
    readonly property bool canBackUp: (ready.state === "ready" || ready.state === "experimental") && !FirmwareBackup.busy && !holding
        && !DeviceHub.ramping && !DeviceHub.checking && DeviceHub.phantom_question === ""
    // Putting a backup back here: "ready", "locked" (real gear, not turned
    // on) or "no".
    readonly property string restoreState: ready.restore === "locked" && FirmwareBackup.real_restore_on ? "ready" : (ready.restore || "no")
    // Something to show under the backup or the put-back part.
    readonly property bool hasOutcome: mine && (FirmwareBackup.busy || FirmwareBackup.note !== "" || FirmwareBackup.can_try_again)
    readonly property bool canRestore: restoreState === "ready" && canBackUp && !(mine && FirmwareBackup.outcome === "confirm")
    readonly property string stageText: !box.dev ? ""
        : FirmwareBackup.stage === "writing" ? qsTr("Putting the firmware back… ") + FirmwareBackup.percent + qsTr("%. Don't unplug your ") + box.dev.model + "."
        : FirmwareBackup.stage === "checking" ? qsTr("Reading it back to check it matches the backup…")
        : FirmwareBackup.restoring && FirmwareBackup.stage === "reading1" ? qsTr("Reading what's on it now (copy 1 of 2)…")
        : FirmwareBackup.restoring && FirmwareBackup.stage === "reading2" ? qsTr("Reading what's on it now (copy 2 of 2)…")
        : FirmwareBackup.stage === "switching" ? qsTr("Switching your ") + box.dev.model + qsTr(" into its firmware mode…")
        : FirmwareBackup.stage === "reading1" ? qsTr("Reading the firmware (copy 1 of 2)…")
        : FirmwareBackup.stage === "reading2" ? qsTr("Reading the firmware again (copy 2 of 2)…")
        : FirmwareBackup.stage === "returning" ? qsTr("Putting your ") + box.dev.model + qsTr(" back to normal…")
        : FirmwareBackup.busy ? qsTr("Getting ready…") : ""

    Connections {
        target: FirmwareBackup
        function onBusyChanged() {
            if (FirmwareBackup.busy && box.device !== null && FirmwareBackup.for_id === box.device.id) {
                box.held = box.device
                box.heldKey = box.device.serial !== "" ? box.device.kind + "/" + box.device.serial : ""
                box.cameBack = false
                box.justDone = false
            }
            if (FirmwareBackup.busy) {
                box.writing = false
            } else if (!FirmwareBackup.busy && box.held !== null) {
                box.justDone = true
                settle.restart()
            }
        }
    }
    Connections {
        target: FirmwareBackup
        function onStageChanged() {
            if (FirmwareBackup.stage === "writing") box.writing = true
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
            Txt { objectName: "firmwarehead"; text: qsTr("Firmware backup"); font.pixelSize: 17; font.weight: Font.DemiBold }
            Rectangle {
                objectName: "firmwareexperimental"
                visible: box.real
                anchors.verticalCenter: parent.verticalCenter
                width: expTag.width + 16; height: 22; radius: 11; color: Qt.alpha(box.t.accent2, 0.18)
                Txt { id: expTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 11; color: box.t.accent2 }
            }
            Info {
                name: "firmware"
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Firmware is the small program that runs inside your Beacn gear. A backup is a copy of it saved on this computer, so the version you have now isn't lost. To read it, Lantern Audio switches the device into its firmware mode for a moment and then back. Making a backup only reads from the device; it never changes it.")
            }
        }
        Txt {
            objectName: "firmwarewhy"
            width: parent.width; wrapMode: Text.WordWrap; color: box.t.dim
            text: box.dev ? qsTr("Save a copy of your ") + box.dev.model + qsTr("'s firmware (version ") + box.dev.firmware + qsTr(") in a folder you pick.") : ""
        }
        Column {
            spacing: 4; width: parent.width
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: qsTr("•  Read-only: Lantern Audio reads the firmware twice and keeps it only if both copies match.") }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: qsTr("•  Your device switches into its firmware mode while it's read, so its sound stops until it's back to normal.") }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: qsTr("•  Saved with a checksum and a small info file (model, version, date), never your serial number.") }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: qsTr("•  It's a personal copy: Lantern Audio never uploads or shares it.") }
        }
        Txt {
            objectName: "firmwarewarning"
            visible: box.real
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.accent2
            text: qsTr("Experimental: backing up real Beacn gear hasn't been tested on real devices yet. It only reads and never changes your device, but it does switch it into its firmware mode for a moment. If your device doesn't come back by itself, unplug it, wait a few seconds and plug it back in. Whatever happens, please copy the details below into a bug report so we can make it work for everyone.")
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
                text: FirmwareBackup.busy && !FirmwareBackup.restoring ? qsTr("Backing up…") : qsTr("Back up firmware…")
                onClicked: FirmwareBackup.back_up(box.dev.id, box.dev.kind, box.dev.firmware)
            }
            PillButton {
                objectName: "firmwarecheck"
                enabled: !FirmwareBackup.busy && box.dev !== null
                text: qsTr("Check a backup…")
                onClicked: FirmwareBackup.check_backup(box.dev.id, box.dev.kind)
            }
        }
        Column { id: backupSlot; width: parent.width; visible: !FirmwareBackup.restoring && box.hasOutcome }

        // Putting a backup back.
        Rectangle { width: parent.width; height: 1; color: box.t.border }
        Row {
            spacing: 8
            Txt { objectName: "firmwarerestorehead"; text: qsTr("Put a backup back"); font.pixelSize: 15; font.weight: Font.DemiBold }
            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: restTag.width + 16; height: 22; radius: 11; color: Qt.alpha(box.t.accent2, 0.18)
                Txt { id: restTag; anchors.centerIn: parent; text: box.real ? qsTr("Very experimental") : qsTr("Experimental"); font.pixelSize: 11; color: box.t.accent2 }
            }
            Info {
                name: "firmwarerestore"
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("This writes a backup you made with Lantern Audio back onto the same model of device, for example to undo an update. Only Lantern Audio backups that still match their checksum are taken. What's on the device now is saved first, and after writing, Lantern Audio reads it back and checks it matches the backup.")
            }
        }
        Txt {
            objectName: "firmwarerestorewhy"
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
            text: box.real
                ? qsTr("This changes the firmware on your device. It has only been tested on simulated devices, never on real Beacn gear, and if it goes wrong your device could stop working.")
                : qsTr("This changes the firmware on your device. On this simulated device it's a made-up test image, so it's safe to try.")
        }
        Row {
            spacing: 10
            PillButton {
                objectName: "firmwarerestore"
                enabled: box.canRestore
                text: qsTr("Put a backup back…")
                onClicked: FirmwareBackup.choose_restore(box.dev.id, box.dev.kind, box.dev.firmware)
            }
            // Real gear: a warning button beside it, to turn it on.
            PillButton {
                objectName: "firmwareunlock"
                visible: box.real && !FirmwareBackup.real_restore_on && box.unlockStep === 0
                danger: true
                text: qsTr("Turn on at my own risk…")
                onClicked: { box.understood = false; box.unlockStep = 1 }
            }
            PillButton {
                objectName: "firmwarelock"
                visible: box.real && FirmwareBackup.real_restore_on
                enabled: !FirmwareBackup.busy
                text: qsTr("Turn it off")
                onClicked: FirmwareBackup.unlock_real_restore(false)
            }
        }
        Txt {
            objectName: "firmwareunlockedtext"
            visible: box.real && FirmwareBackup.real_restore_on
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.accent2
            text: qsTr("Putting backups back on real gear is on until you close Lantern Audio. You'll still be asked before anything is written.")
        }
        Column { id: restoreSlot; width: parent.width; visible: FirmwareBackup.restoring && box.hasOutcome }
        Rectangle {
            objectName: "firmwareunlockbox"
            visible: box.unlockStep > 0
            width: parent.width; height: unlockCol.implicitHeight + 28; radius: Math.min(box.t.radius, 12)
            color: Qt.alpha(box.t.danger, 0.10); border.color: box.t.danger
            Column {
                id: unlockCol
                x: 14; y: 14; width: parent.width - 28; spacing: 10
                Txt {
                    objectName: "firmwareunlockstep"
                    font.weight: Font.DemiBold; color: box.t.danger
                    text: qsTr("Warning ") + box.unlockStep + qsTr(" of 3")
                }
                Txt {
                    objectName: "firmwareunlocktext"
                    width: parent.width; wrapMode: Text.WordWrap; color: box.t.text
                    text: box.unlockStep === 1
                        ? qsTr("Putting firmware back on real Beacn gear is very experimental. It has only been tested on simulated devices so far, never on a real one.")
                        : box.unlockStep === 2
                        ? qsTr("If it goes wrong, for example the cable comes out or the device doesn't take it, your device could stop working, and Lantern Audio may not be able to fix it. Beacn may not be able to help either. Only use a backup you made of this same device.")
                        : qsTr("Last step. Turning this on lasts only until you close Lantern Audio. You'll still be asked to confirm each time before anything is written.")
                }
                Toggle {
                    objectName: "firmwareunderstand"
                    visible: box.unlockStep === 3
                    label: qsTr("I understand this could leave my device unusable")
                    checked: box.understood
                    onToggled: (on) => box.understood = on
                }
                Row {
                    spacing: 10
                    PillButton {
                        objectName: "firmwareunlocknext"
                        danger: box.unlockStep === 3
                        enabled: box.unlockStep < 3 || box.understood
                        text: box.unlockStep < 3 ? qsTr("Continue") : qsTr("Turn it on")
                        onClicked: {
                            if (box.unlockStep < 3) {
                                box.unlockStep += 1
                            } else {
                                FirmwareBackup.unlock_real_restore(true)
                                box.unlockStep = 0
                                box.understood = false
                            }
                        }
                    }
                    PillButton {
                        objectName: "firmwareunlockcancel"
                        text: qsTr("Keep it off")
                        onClicked: { box.unlockStep = 0; box.understood = false }
                    }
                }
            }
        }
        // What a job is doing, how it went, and what to press next: under
        // the backup or under putting a backup back, whichever it's about.
        Column {
            id: outcomeBox
            parent: FirmwareBackup.restoring ? restoreSlot : backupSlot
            width: parent ? parent.width : 0
            spacing: 10
            Txt {
                objectName: "firmwarestage"
                visible: FirmwareBackup.busy && box.mine
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.accent
                text: box.stageText
            }
                PillButton {
                    objectName: "firmwarestop"
                    visible: FirmwareBackup.busy && box.mine && !box.writing
                    text: qsTr("Stop")
                    onClicked: FirmwareBackup.stop()
                }
            Txt {
                objectName: "firmwarenote"
                textFormat: Text.PlainText
                visible: box.mine && text !== ""
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
                color: ["saved", "checked", "restored", "already"].indexOf(FirmwareBackup.outcome) >= 0 ? box.t.accent
                     : FirmwareBackup.outcome === "cancelled" ? box.t.dim
                     : FirmwareBackup.outcome === "confirm" ? box.t.text
                     : ["stuck", "leftinmode", "unchecked"].indexOf(FirmwareBackup.outcome) >= 0 ? box.t.accent2 : box.t.danger
                text: FirmwareBackup.note
            }
            Txt {
                objectName: "firmwarefolder"
                textFormat: Text.PlainText
                visible: box.mine && FirmwareBackup.folder_name !== ""
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 11; color: box.t.faint
                text: qsTr("Folder: ") + FirmwareBackup.folder_name
            }
            Row {
                objectName: "firmwareconfirm"
                visible: box.mine && FirmwareBackup.outcome === "confirm" && !FirmwareBackup.busy
                spacing: 10
                PillButton {
                    objectName: "firmwareconfirmyes"
                    danger: true
                    text: qsTr("Put it back")
                    onClicked: FirmwareBackup.confirm_restore()
                }
                PillButton {
                    objectName: "firmwareconfirmno"
                    text: qsTr("Cancel")
                    onClicked: FirmwareBackup.cancel_restore()
                }
            }
            PillButton {
                objectName: "firmwaretryagain"
                visible: box.mine && FirmwareBackup.can_try_again && !FirmwareBackup.busy
                primary: true
                text: qsTr("Try again")
                onClicked: FirmwareBackup.try_again()
            }
        }
        ReportBox {
            objectName: "firmwarereport"
            visible: box.real && (box.ready.report || "") !== ""
            width: parent.width
            report: (box.ready.report || "") + (box.mine && FirmwareBackup.note !== "" ? qsTr(" Result: ") + FirmwareBackup.note : "")
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Allow Lantern Audio to use your Beacn gear" (stage 8), shown on the
// Devices page when a device can't be opened for lack of permission. Laid
// out like a first-run setup screen (owner, Dec 16 2026: "take inspiration
// from actual installers, it should be clear without being confusing about
// why its being asked for it"): why, what changes, how to undo it, then
// one button. The work is done by UsbAccess (src/usb_access.rs).
import QtQuick
import LanternAudio

Panel {
    id: box
    signal lookAgain()
    readonly property var t: Theme.c
    readonly property bool ruleIn: UsbAccess.installed !== "no"
    objectName: "accesspanel"
    height: col.implicitHeight + 40

    Connections {
        target: UsbAccess
        function onOutcomeChanged() { if (UsbAccess.outcome === "done") box.lookAgain() }
    }
    // The rule can be added or removed outside the app: look again each
    // time the panel shows.
    onVisibleChanged: if (visible && !UsbAccess.asking) UsbAccess.check()
    Component.onCompleted: if (visible && !UsbAccess.asking) UsbAccess.check()

    Icon { name: "lock"; color: box.t.accent; width: 30; height: 30; x: 22; y: 22 }
    Column {
        id: col
        x: 68; y: 20; width: box.width - 92; spacing: 10
        Txt { objectName: "accesshead"; text: qsTr("Let Lantern Audio use your Beacn gear"); font.pixelSize: 17; font.weight: Font.DemiBold; width: parent.width; wrapMode: Text.WordWrap }
        Txt {
            objectName: "accesswhy"
            width: parent.width; wrapMode: Text.WordWrap; color: box.t.dim
            text: qsTr("Your computer keeps USB devices locked until you let an app use them. Lantern Audio needs this to read and change your Beacn gear's settings, without running as admin.")
        }
        Column {
            spacing: 4; width: parent.width
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: qsTr("•  What changes: one small rule file that unlocks Beacn devices for you, and nothing else.") }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: qsTr("•  Your computer asks for your password once, in its own window.") }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: qsTr("•  You can remove it any time in Settings.") }
        }
        PillButton {
            objectName: "accessallow"
            visible: !box.ruleIn
            primary: true
            enabled: !UsbAccess.asking
            text: UsbAccess.asking ? qsTr("Waiting for your password…") : qsTr("Allow Lantern Audio to use your Beacn gear")
            onClicked: UsbAccess.allow()
        }
        Txt {
            objectName: "accessreplug"
            visible: box.ruleIn && UsbAccess.outcome !== "done"
            width: parent.width; wrapMode: Text.WordWrap; color: box.t.text
            text: qsTr("The rule is in place. Unplug your Beacn gear, plug it back in, then press Look again.")
        }
        Txt {
            objectName: "accessnote"
            visible: text !== ""
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
            color: UsbAccess.outcome === "done" ? box.t.accent : UsbAccess.outcome === "cancelled" ? box.t.dim : box.t.danger
            text: UsbAccess.note
        }
    }
}

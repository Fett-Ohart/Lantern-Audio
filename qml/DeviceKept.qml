// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A Mic or Studio came in holding settings of its own (made on another
// computer or in another app). They were kept as a profile before the
// active profile went on it, so nothing is lost; this says so once and
// offers to use them instead (see Hub::keep_own in src/hub.rs).
import QtQuick
import LanternAudio

Rectangle {
    id: kept
    objectName: "devicekept"
    readonly property var t: Theme.c
    readonly property var note: { try { return JSON.parse(DeviceHub.kept_json || "null") } catch (e) { return null } }
    signal leaving()
    visible: note !== null
    height: keptCol.height + 28
    radius: Math.min(t.radius, 12)
    color: t.bg; border.color: t.accent
    MouseArea { anchors.fill: parent }
    function close() { kept.leaving(); DeviceHub.clear_kept() }
    Column {
        id: keptCol
        x: 18; y: 14; width: parent.width - 36; spacing: 8
        Row {
            spacing: 8
            Rectangle {
                objectName: "devicekept:experimental"
                anchors.verticalCenter: parent.verticalCenter
                width: keptTag.width + 16; height: 22; radius: 11; color: Qt.alpha(kept.t.accent2, 0.18)
                Txt { id: keptTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 11; color: kept.t.accent2 }
            }
            Txt { anchors.verticalCenter: parent.verticalCenter; font.weight: Font.DemiBold; font.pixelSize: 14
                text: kept.note !== null && kept.note.full ? qsTr("Couldn't keep your device's settings") : qsTr("Settings kept from your device") }
        }
        Txt {
            objectName: "devicekept:text"
            width: parent.width; wrapMode: Text.WordWrap; color: kept.t.dim; font.pixelSize: 12
            text: kept.note === null ? ""
                : kept.note.full ? qsTr("Your %1 had its own settings on it, but your list of profiles is full, so Lantern Audio couldn't save them before putting “%2” on it. Delete a profile you don't need to make room for next time.")
                    .arg(kept.note.device).arg(kept.note.active)
                : qsTr("Your %1 had its own settings on it, so Lantern Audio saved them as the profile “%2” before putting “%3” on it. Pick that profile any time to use them. When you don't need it any more and you're using another profile, choose “Delete another profile…” in the profile menu. Deleting it then doesn't change your %1.")
                    .arg(kept.note.device).arg(kept.note.profile).arg(kept.note.active)
        }
        Txt {
            width: parent.width; wrapMode: Text.WordWrap; color: kept.t.faint; font.pixelSize: 11
            text: qsTr("Not tried on real gear yet. If a profile shows up that you didn't expect, a bug report helps.")
        }
        // Right-aligned, in reading order, so Tab goes left to right.
        Row {
            spacing: 8; x: parent.width - width
            PillButton { objectName: "devicekept:use"; visible: kept.note !== null && !kept.note.full; text: qsTr("Use those settings"); onClicked: { const n = kept.note.profile; kept.close(); DeviceHub.switch_profile(n) } }
            PillButton { objectName: "devicekept:ok"; text: qsTr("OK"); primary: true; onClicked: kept.close() }
        }
    }
}

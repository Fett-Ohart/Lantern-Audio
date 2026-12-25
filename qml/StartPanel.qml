// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Start again: a whole set of voice settings in one press, and the way back.
// Beacn doesn't publish what a new Mic holds, so nothing here says factory.
import QtQuick
import LanternAudio

Column {
    id: sp
    readonly property var t: Theme.c
    readonly property var points: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.start_points()) }).v
    readonly property string cameWith: ({ r: DeviceHub.revision, v: DeviceHub.came_with() }).v
    // Until another profile goes on or the device is unplugged.
    readonly property bool undo: ({ r: DeviceHub.revision, i: DeviceHub.current_id, v: DeviceHub.can_undo_start_point() }).v
    spacing: 12
    Repeater {
        model: sp.points
        Column {
            id: point
            required property var modelData
            spacing: 4
            PillButton {
                objectName: "startpoint:" + point.modelData.code
                text: point.modelData.label
                onClicked: DeviceHub.use_start_point(point.modelData.code)
            }
            Txt { text: point.modelData.about; width: sp.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: sp.t.dim }
        }
    }
    Column {
        visible: sp.cameWith !== ""
        spacing: 4
        PillButton { objectName: "startpoint:own"; text: qsTr("What was on my Mic"); onClicked: DeviceHub.switch_profile(sp.cameWith) }
        Txt { text: qsTr("Switches to the profile “%1”, where Lantern Audio saved everything your Mic came in with, its lights and headphone settings too.").arg(sp.cameWith); width: sp.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: sp.t.dim }
    }
    PillButton {
        objectName: "startpoint:undo"
        visible: sp.undo; primary: true
        text: qsTr("Undo, back to what I had")
        onClicked: DeviceHub.undo_start_point()
    }
}

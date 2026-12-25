// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A privacy-safe bug report for something that went wrong: the details are
// shown in full, so the person sees exactly what they'd share, with a button
// to copy them. The details never hold addresses, keys, codes, PC names or
// ids (see failure_report in src/link_net.rs).
import QtQuick
import LanternAudio

Column {
    id: box
    property string report: ""
    readonly property var t: Theme.c
    width: 520; spacing: 6
    Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 11; color: box.t.dim
        text: qsTr("Details for a bug report (no addresses, keys, codes or PC names):") }
    Rectangle {
        width: parent.width; height: details.implicitHeight + 12; radius: Math.min(box.t.radius, 6)
        color: box.t.panel; border.color: box.t.border
        Txt { id: details; objectName: "reportdetails"; x: 8; y: 6; width: parent.width - 16; wrapMode: Text.WordWrap
            font.pixelSize: 11; color: box.t.dim; text: box.report }
    }
    PillButton {
        objectName: "reportcopy"
        text: copied ? qsTr("Copied") : qsTr("Copy details for a bug report")
        property bool copied: false
        onClicked: { holder.text = box.report; holder.selectAll(); holder.copy(); copied = true; again.restart() }
        Timer { id: again; interval: 2000; onTriggered: parent.copied = false }
    }
    // QML copies from a text box.
    TextEdit { id: holder; visible: false }
}

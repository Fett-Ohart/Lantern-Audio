// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Where files from other PCs go.
import QtQuick
import LanternAudio

Column {
    id: ff
    readonly property var t: Theme.c
    spacing: 8
    Flow {
        width: parent.width; spacing: 8
        Txt {
            objectName: "livefilesfolder"
            height: 36; verticalAlignment: Text.AlignVCenter; elide: Text.ElideMiddle
            width: Math.min(implicitWidth, ff.width)
            text: qsTr("Files from your PCs go to: %1").arg(LinkHub.files_folder !== "" ? LinkHub.files_folder : LinkHub.files_where)
        }
        PillButton { objectName: "livefilespick"; about: qsTr("for files from your PCs"); text: qsTr("Pick a folder..."); onClicked: LinkHub.live_files_pick_always() }
        PillButton { objectName: "livefilesreset"; visible: LinkHub.files_folder !== ""; text: qsTr("Use Downloads"); onClicked: LinkHub.live_files_folder("") }
        Info { name: "livefilesfolder"; height: 36; text: qsTr("Files you say yes to go there. Lantern Link still asks every time.") }
    }
}

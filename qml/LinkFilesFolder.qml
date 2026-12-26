// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Where files from other PCs go.
import QtQuick
import LanternAudio

Column {
    id: ff
    readonly property var t: Theme.c
    property string problem: ""
    Connections {
        target: LinkHub
        function onLive_files_told(id, way, problem) { if (way === "always") ff.problem = problem }
        function onFiles_folderChanged() { ff.problem = "" }
    }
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
        Item { width: about.width; height: 36; Info { id: about; anchors.verticalCenter: parent.verticalCenter; name: "livefilesfolder"; text: qsTr("Files you say yes to go there. Lantern Link still asks every time.") } }
    }
    Txt { objectName: "livefilesproblem"; visible: text !== ""; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: ff.t.danger; text: ff.problem }
}

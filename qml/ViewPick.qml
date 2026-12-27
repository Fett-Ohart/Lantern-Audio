// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Picks which of a part's two views (Simple or Advanced) the controls under
// it show. The Mic and Studio keep a separate set of settings for each
// view, and use the one picked here.
import QtQuick
import LanternAudio

Row {
    id: vp
    property string key: ""
    readonly property var t: Theme.c
    readonly property var spec: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec(vp.key)) }).v
    visible: ({ r: DeviceHub.revision, v: DeviceHub.has(vp.key) }).v
    spacing: 10
    Txt { text: vp.spec.label || ""; font.pixelSize: 12; color: vp.t.dim; anchors.verticalCenter: parent.verticalCenter }
    KeyDrop { key: vp.key; width: 130 }
    Info { name: "view:" + vp.key; anchors.verticalCenter: parent.verticalCenter
        text: qsTr("Each view has settings of its own. A profile keeps the ones of the view it's in. The other view's stay in the mic, the same for every profile.") }
}

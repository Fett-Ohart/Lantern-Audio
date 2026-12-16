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
    readonly property var spec: { DeviceHub.current_id; return JSON.parse(DeviceHub.spec(vp.key)) }
    visible: { DeviceHub.revision; return DeviceHub.has(vp.key) }
    spacing: 10
    Txt { text: vp.spec.label || ""; font.pixelSize: 11; color: vp.t.dim; anchors.verticalCenter: parent.verticalCenter }
    KeyDrop { key: vp.key; width: 130 }
}

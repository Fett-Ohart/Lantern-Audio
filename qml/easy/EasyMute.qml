// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Mute", which turns into a red "Muted" while it is.
import QtQuick
import LanternAudio

EasyButton {
    property string name: ""
    property bool muted: false
    property color fill: Look.c.up
    kind: muted ? "bad" : "plain"
    color: muted ? "transparent" : fill
    icon: muted ? "mute" : "sound"
    text: muted ? qsTr("Muted") : qsTr("Mute")
    says: (muted ? qsTr("%1 is muted. Press to hear it again.") : qsTr("Mute %1")).arg(name)
    width: Look.px(108)
}

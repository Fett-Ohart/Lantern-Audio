// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A simple button in the current style.
import QtQuick
import LanternAudio

Rectangle {
    id: b
    property string text: ""
    property bool primary: false
    signal clicked()
    readonly property var t: Theme.c
    width: label.width + 32; height: 36; radius: Math.min(t.radius, 18)
    color: primary ? t.accent : (area.containsMouse ? t.panel2 : t.panel)
    border.color: primary ? t.accent : t.border
    Txt { id: label; anchors.centerIn: parent; text: b.text; font.weight: Font.DemiBold; color: b.primary ? b.t.onAccent : b.t.text }
    MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: b.clicked() }
}

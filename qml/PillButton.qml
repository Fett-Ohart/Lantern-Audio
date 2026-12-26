// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A simple button in the current style.
import QtQuick
import LanternAudio

Rectangle {
    id: b
    property string text: ""
    property bool primary: false
    // A step that can't be taken back (putting firmware on a device).
    property bool danger: false
    // Read out after the name, to say what the button is for (which PC).
    property string about: ""
    signal clicked()
    readonly property var t: Theme.c
    width: label.width + 32; height: 36; radius: 12
    color: primary ? t.accent : danger ? Qt.alpha(t.danger, area.containsMouse ? 0.26 : 0.16) : t.navOn
    border.color: primary ? t.accent : danger ? t.danger : area.containsMouse ? t.dim : t.border
    // A button that can't be used now looks faded, as switches and knobs do.
    opacity: enabled ? 1 : 0.4
    // Reachable with Tab and usable with Space or Enter; the ring shows only
    // then, since a click doesn't give the button focus.
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: b.text
    Accessible.description: b.about
    Accessible.onPressAction: b.clicked()
    Keys.onSpacePressed: b.clicked()
    Keys.onReturnPressed: b.clicked()
    Keys.onEnterPressed: b.clicked()
    Rectangle {
        objectName: "focusring"
        visible: b.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: b.radius + 3
        color: "transparent"; border.width: 1; border.color: b.t.accent
    }
    Txt { id: label; anchors.centerIn: parent; text: b.text; font.weight: Font.DemiBold; color: b.primary ? b.t.onAccent : b.danger ? b.t.danger : b.t.text }
    MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: b.clicked() }
}

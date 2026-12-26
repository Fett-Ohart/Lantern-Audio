// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A button with words in the Simple view, with a drawing in front if it helps.
import QtQuick
import LanternAudio

Rectangle {
    id: b
    property string text: ""
    property string icon: ""
    property color dot: "transparent"  // a spot of color in front instead
    readonly property bool dotted: dot.a > 0
    property string says: ""           // for screen readers, if the words need more
    property string kind: "plain"      // plain, main, bad (something is off), ghost
    property bool inList: false          // words at the left (in a list)
    property bool picked: false
    property int size: 14
    property alias containsMouse: area.containsMouse
    signal clicked()
    readonly property color ink: kind === "main" ? Look.c.onAccent : kind === "bad" ? Look.c.bad : kind === "ghost" ? Look.c.dim : Look.c.text
    implicitWidth: words.natural + (icon !== "" || dotted ? Look.px(26) : 0) + Look.px(28); implicitHeight: Look.px(40)
    radius: Look.px(12)
    color: kind === "main" ? Look.c.accent : kind === "plain" ? Look.c.up : "transparent"
    border.width: kind === "bad" ? 1.5 : 1
    border.color: kind === "bad" ? Look.c.bad : kind === "main" ? Look.c.accent : area.containsMouse && kind !== "ghost" ? Look.c.dim : kind === "plain" ? Look.c.line : "transparent"
    opacity: enabled ? 1 : 0.45
    activeFocusOnTab: enabled
    Accessible.role: Accessible.Button
    Accessible.name: says !== "" ? says : text
    Accessible.onPressAction: if (enabled) clicked()
    Keys.onSpacePressed: clicked()
    Keys.onReturnPressed: clicked()
    Keys.onEnterPressed: clicked()
    Row {
        id: row
        spacing: Look.px(8)
        anchors.verticalCenter: parent.verticalCenter
        x: b.inList ? Look.px(14) : (parent.width - width) / 2
        EasyIcon { visible: b.icon !== ""; name: b.icon || "sound"; size: 18; color: b.ink; anchors.verticalCenter: parent.verticalCenter }
        Rectangle { visible: b.dotted; width: Look.px(16); height: width; radius: width / 2; color: b.dot; border.color: Look.c.dim; anchors.verticalCenter: parent.verticalCenter }
        EasyFit { id: words; text: b.text; size: b.size; font.weight: Font.DemiBold; color: b.ink; anchors.verticalCenter: parent.verticalCenter; elide: Text.ElideRight
            most: Math.max(0, b.width - Look.px(20) - (b.icon !== "" || b.dotted ? Look.px(26) : 0)) }
    }
    MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: b.clicked() }
    EasyRing { on: b.activeFocus }
}

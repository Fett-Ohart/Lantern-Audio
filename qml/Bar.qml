// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A slider from side to side in the current style.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Slider {
    id: bar
    readonly property var t: Theme.c
    property color ink: t.accent
    implicitWidth: 140; implicitHeight: 28; from: 0; to: 1; hoverEnabled: true
    background: Rectangle {
        x: bar.leftPadding; y: bar.topPadding + bar.availableHeight / 2 - 4; width: bar.availableWidth; height: 8; radius: 4; color: bar.t.track
        border.width: bar.t.light ? 1 : 0; border.color: bar.t.border
        Rectangle { width: Math.max(8, bar.visualPosition * parent.width); height: 8; radius: 4; color: bar.ink }
    }
    handle: Rectangle {
        x: bar.leftPadding + bar.visualPosition * (bar.availableWidth - width); y: bar.topPadding + bar.availableHeight / 2 - height / 2
        width: 18; height: 18; radius: 9; color: bar.t.cap; border.width: bar.t.light ? 1 : 0; border.color: bar.t.dim
        Rectangle { visible: bar.visualFocus; anchors.fill: parent; anchors.margins: -4; radius: 13; color: "transparent"; border.width: 2; border.color: bar.t.accent }
    }
}

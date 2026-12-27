// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A box to type in, in the Simple view.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

TextField {
    id: f
    property int size: 15
    implicitWidth: Look.px(240); implicitHeight: Look.px(44)
    leftPadding: Look.px(14); rightPadding: Look.px(14)
    font.pixelSize: Look.px(size); font.family: Theme.font; font.weight: Font.DemiBold
    color: Look.c.text; placeholderTextColor: Look.c.dim
    selectionColor: Look.c.accent; selectedTextColor: Look.c.onAccent; selectByMouse: true
    background: Rectangle { radius: Look.px(12); color: Look.c.well; border.color: f.activeFocus ? Look.c.accent : Look.c.line; border.width: f.activeFocus ? 2 : 1 }
}

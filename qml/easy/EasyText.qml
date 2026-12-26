// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Words in the Simple view.
import QtQuick
import LanternAudio

Text {
    property int size: 15
    property bool strong: false
    color: Look.c.text
    // Plain text always: names come from people, files and devices.
    textFormat: Text.PlainText
    font.family: Theme.font
    font.pixelSize: Look.px(size)
    font.weight: strong ? Font.Bold : Font.Normal
}

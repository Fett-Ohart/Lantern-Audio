// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A thin bar that moves with an app's sound, so it shows which one is making
// noise and how loud.
import QtQuick
import LanternAudio

Rectangle {
    id: line
    property real level: 0             // 0 to 1
    height: 5; radius: height / 2; color: Theme.c.track
    Accessible.ignored: true
    Rectangle {
        visible: line.level > 0.02
        width: Math.max(height, parent.width * Math.min(1, line.level)); height: parent.height; radius: parent.radius
        color: line.level > 0.93 ? Theme.c.danger : Theme.c.accent
    }
}

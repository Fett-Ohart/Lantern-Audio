// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A made-up voice level for a pretend mic: sentences with pauses between.
import QtQuick

QtObject {
    id: v
    property bool running: false
    property real level: -1
    property real clock: 0
    onRunningChanged: { clock = 0; level = running ? 0 : -1 }
    property Timer tick: Timer {
        interval: 50; repeat: true; running: v.running
        onTriggered: {
            const t = v.clock += 0.05
            const talks = Math.sin(t * 1.1) + 0.6 * Math.sin(t * 0.43 + 1) > -0.35
            const to = talks ? 0.70 + 0.10 * Math.sin(t * 7.3) + 0.08 * Math.sin(t * 12.1 + 2) : 0.12
            v.level = to > v.level ? to : Math.max(to, v.level - 0.05)
        }
    }
}

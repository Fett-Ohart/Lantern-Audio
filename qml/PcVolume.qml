// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// On PawOS, "All sound" and the PC's own volume are one: each follows the
// other (src/pc_volume.rs).
import QtQuick
import LanternAudio

Item {
    id: pc
    visible: false
    required property bool on
    property int turn: 0            // the last of the PC's we showed
    property real level: -1         // how "All sound" stood when they were the same
    property bool muted: false
    function look() {
        const s = JSON.parse(diagnostics.pc_volume()), c = MixState.chans.get(0)
        if (s.turn === undefined) { turn = 0; return }
        // The PC's own counts at the start, and after another headset came.
        if (turn > 0 && (Math.abs(c.you - level) > 0.0005 || c.youMuted !== muted)) {
            level = c.you; muted = c.youMuted
            diagnostics.set_pc_volume(level, muted)
        } else if (s.turn !== turn) {
            MixState.setOneLevel(0, "you", s.level)
            if (c.youMuted !== s.muted) MixState.toggleMute(0, "you")
            level = MixState.chans.get(0).you; muted = MixState.chans.get(0).youMuted
        }
        turn = s.turn
    }
    Timer { interval: 100; repeat: true; running: pc.on; onTriggered: pc.look(); onRunningChanged: pc.turn = 0 }
}

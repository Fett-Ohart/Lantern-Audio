// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A preview of the light ring on the Mic or Studio, drawn from the light
// settings. It only animates while it's on screen.
import QtQuick
import LanternAudio

Item {
    id: ring
    readonly property var t: Theme.c
    property real level: 0.5           // pretend voice level for "Follows your voice"
    property real clock: 0
    readonly property var s: {
        DeviceHub.revision
        return { mode: Math.round(DeviceHub.value("light.mode")), c1: DeviceHub.value("light.color1"), c2: DeviceHub.value("light.color2"),
                 bright: DeviceHub.value("light.brightness") / 100, speed: DeviceHub.value("light.speed") / 100,
                 meter: DeviceHub.value("light.meter") === 1, muted: DeviceHub.value("mic.mute") === 1, onMute: Math.round(DeviceHub.value("light.mute")) }
    }
    objectName: "lightring"
    width: 240; height: 240

    function rgb(n, a) { return Qt.rgba(((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255, a) }

    FrameAnimation {
        running: ring.visible && ring.s.mode !== 0 && ring.s.mode !== 5
        onTriggered: { ring.clock += frameTime * (0.3 + ring.s.speed * 2.2); canvas.requestPaint() }
    }
    onSChanged: canvas.requestPaint()

    Canvas {
        id: canvas
        anchors.fill: parent
        onPaint: {
            var g = getContext("2d"); g.reset()
            var cx = width / 2, cy = height / 2, r = width / 2 - 22, n = 24
            var s = ring.s, b = Math.max(0.08, s.bright)
            // body of the mic, seen from above
            g.fillStyle = ring.t.light ? "#c9d0da" : "#20232b"
            g.beginPath(); g.arc(cx, cy, r - 14, 0, Math.PI * 2); g.fill()
            for (var i = 0; i < n; i++) {
                var a = i / n * Math.PI * 2 - Math.PI / 2
                var col, alpha = b
                if (s.muted && s.onMute === 0) col = 0xff3b30
                else if (s.muted && s.onMute === 1) { col = 0x000000; alpha = 0 }
                else switch (s.mode) {
                case 0: col = s.c1; break
                case 1: col = i < n / 2 ? s.c1 : s.c2; break
                case 2: {
                    var lit = (0.35 + 0.65 * (0.5 + 0.5 * Math.sin(ring.clock * 3.1)) * ring.level)
                    col = i / n < lit ? s.c1 : s.c2; alpha = b * (i / n < lit ? 1 : 0.35); break
                }
                case 3: { var h = (i / n + ring.clock * 0.15) % 1; var c = Qt.hsla(h, 0.9, 0.55, 1)
                    col = (Math.round(c.r * 255) << 16) | (Math.round(c.g * 255) << 8) | Math.round(c.b * 255); break }
                case 4: col = s.c1; alpha = b * (0.25 + 0.75 * (0.5 + 0.5 * Math.sin(ring.clock * 2))); break
                default: col = 0x000000; alpha = 0
                }
                if (s.meter && !s.muted && s.mode !== 2 && s.mode !== 5 && i / n > 0.92 - ring.level * 0.25) alpha = Math.min(1, alpha + 0.3)
                g.fillStyle = ring.rgb(col, alpha)
                g.beginPath(); g.arc(cx + Math.cos(a) * r, cy + Math.sin(a) * r, 8, 0, Math.PI * 2); g.fill()
                if (alpha > 0.05) {
                    g.fillStyle = ring.rgb(col, alpha * 0.18)
                    g.beginPath(); g.arc(cx + Math.cos(a) * r, cy + Math.sin(a) * r, 15, 0, Math.PI * 2); g.fill()
                }
            }
            g.strokeStyle = ring.t.light ? "#9aa5b5" : "#3a3f4b"; g.lineWidth = 2
            g.beginPath(); g.arc(cx, cy, r - 14, 0, Math.PI * 2); g.stroke()
        }
    }
    Txt { anchors.centerIn: parent; text: ring.s.muted ? "Muted" : "Preview"; font.pixelSize: 12; color: ring.t.faint }
}

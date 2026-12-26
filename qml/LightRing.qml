// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A preview of the light ring on the Mic or Studio, drawn from the light
// settings. Styles are matched by name, since the Mic and Studio have
// different lists. It only animates while it's on screen.
import QtQuick
import QtQuick.Window
import LanternAudio

Item {
    id: ring
    readonly property var t: Theme.c
    property real level: 0.5           // pretend voice level for the level styles
    property bool live: false          // level is the real mic level, so don't wobble it
    property real clock: 0
    readonly property var modes: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec("light.mode")).codes || [] }).v
    // (revision is passed in so the binding depends on it; see Knob.qml.)
    readonly property var s: ring.readLight(DeviceHub.revision)
    function readLight(rev) {
        return { mode: ring.modes[Math.round(DeviceHub.value("light.mode"))] || qsTr("Solid"),
                 c1: DeviceHub.value("light.color1"), c2: DeviceHub.value("light.color2"),
                 bright: DeviceHub.value("light.brightness") / 100, speed: DeviceHub.value("light.speed") / 10,
                 muted: DeviceHub.value("mic.mute") === 1, onMute: Math.round(DeviceHub.value("light.mute_mode")),
                 muteColor: DeviceHub.value("light.mute_color") }
    }
    readonly property bool moving: s.mode !== "Solid" && !(s.muted && s.onMute !== 0)
    // This style mixes both colours, but they're the same, so it can only look
    // like one plain colour (seen on a real Mic: it looked like a broken light).
    readonly property bool sameColours: [qsTr("Solid"), qsTr("Spectrum")].indexOf(s.mode) < 0 && s.c1 === s.c2
    // What the chosen style does and which knobs mean something for it, so
    // the page doesn't offer ones that change nothing.
    readonly property bool byVoice: [qsTr("Solid"), qsTr("Spectrum"), qsTr("Gradient")].indexOf(s.mode) < 0
    readonly property bool usesColours: s.mode !== "Spectrum"
    readonly property bool usesSpeed: s.mode !== "Solid"
    readonly property string about: s.mode === "Solid" ? qsTr("One colour that stays the same.")
        : s.mode === "Spectrum" ? qsTr("All the colours of the rainbow, moving round. Speed sets how fast.")
        : s.mode === "Gradient" ? qsTr("Your two colours blend into each other. Speed sets how fast they move.")
        : s.mode === "Ring follows your voice" ? qsTr("Rests on your main colour and goes to the second one as you get louder. If you have to be loud for it, turn Level sensitivity up.")
        : qsTr("Reacts to sound, and doesn't change by itself. If you have to be loud for it, turn Level sensitivity up.")
    objectName: "lightring"
    width: 240; height: 240

    function rgb(n, a) { return Qt.rgba(((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255, a) }
    function mix(a, b, f) {
        var r = ((a >> 16) & 255) * (1 - f) + ((b >> 16) & 255) * f
        var g = ((a >> 8) & 255) * (1 - f) + ((b >> 8) & 255) * f
        var bl = (a & 255) * (1 - f) + (b & 255) * f
        return (Math.round(r) << 16) | (Math.round(g) << 8) | Math.round(bl)
    }
    function hue(h) { var c = Qt.hsla(h % 1, 0.9, 0.55, 1); return (Math.round(c.r * 255) << 16) | (Math.round(c.g * 255) << 8) | Math.round(c.b * 255) }
    // A steady made-up flicker for each light, for the sparkle styles.
    function twinkle(i) { var x = Math.sin(i * 12.9898 + Math.floor(ring.clock * 4) * 78.233) * 43758.5453; return x - Math.floor(x) }
    // The pretend voice level, moving a little.
    function voice() { return ring.live ? ring.level : ring.level * (0.55 + 0.45 * (0.5 + 0.5 * Math.sin(ring.clock * 3.1))) }

    // On screen for real: the window isn't hidden in the tray or minimized
    // (the ring itself stays visible then).
    readonly property bool onScreen: ring.visible && Window.window !== null && Window.window.visible
                                     && Window.window.visibility !== Window.Minimized
                                     && Window.window.drawn !== false   // minimized on Wayland
    readonly property bool animating: ring.onScreen && ring.moving
    FrameAnimation {
        running: ring.animating
        onTriggered: { ring.clock += frameTime * (0.6 + ring.s.speed * 0.5); canvas.requestPaint() }
    }
    onSChanged: canvas.requestPaint()
    // The mic body's colours come from the art style.
    onTChanged: canvas.requestPaint()
    onLevelChanged: if (ring.live && ring.visible) canvas.requestPaint()

    // Whether the last drawing used the light art style's colours (for the self-test).
    property bool drawnLight: false
    Canvas {
        id: canvas
        anchors.fill: parent
        onPaint: {
            var g = getContext("2d"); g.reset()
            ring.drawnLight = ring.t.light === true
            var cx = width / 2, cy = height / 2, r = width / 2 - 22, n = 24
            var s = ring.s, b = Math.max(0.08, s.bright), lvl = ring.voice()
            // body of the mic, seen from above
            g.fillStyle = ring.t.light ? "#c9d0da" : "#20232b"
            g.beginPath(); g.arc(cx, cy, r - 14, 0, Math.PI * 2); g.fill()
            for (var i = 0; i < n; i++) {
                var a = i / n * Math.PI * 2 - Math.PI / 2
                // How far up the ring this light is, from the bottom (0) to the top (1).
                var up = 1 - Math.abs(((i / n) + 0.5) % 1 * 2 - 1)
                var col = s.c1, alpha = b
                if (s.muted && s.onMute === 1) col = s.muteColor
                else if (s.muted && s.onMute === 2) alpha = 0
                else switch (s.mode) {
                case "Spectrum": col = ring.hue(i / n + ring.clock * 0.15); break
                case "Gradient": col = ring.mix(s.c1, s.c2, 0.5 + 0.5 * Math.sin(i / n * Math.PI * 2 + ring.clock)); break
                // (Seen on a real Mic: it rests on the main colour and blends into the second one.)
                case "Ring follows your voice": col = ring.mix(s.c1, s.c2, lvl); break
                case "Meter up": case "Peak meter": col = up <= lvl ? s.c1 : s.c2; alpha = b * (up <= lvl ? 1 : 0.3); break
                case "Meter down": col = (1 - up) <= lvl ? s.c1 : s.c2; alpha = b * ((1 - up) <= lvl ? 1 : 0.3); break
                case "Random sparkle": col = ring.twinkle(i) > 0.5 ? s.c1 : s.c2; alpha = b * (0.3 + 0.7 * ring.twinkle(i + 7)); break
                case "Sparkle meter": col = up <= lvl ? s.c1 : s.c2; alpha = b * (up <= lvl ? 0.5 + 0.5 * ring.twinkle(i) : 0.25); break
                default: col = s.c1
                }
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
    Txt { anchors.centerIn: parent; text: ring.s.muted ? qsTr("Muted") : qsTr("Preview"); font.pixelSize: 12; color: ring.t.faint }
}

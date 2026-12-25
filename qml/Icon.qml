// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Icons for Lantern Audio: the Solar set by 480 Design (CC BY 4.0), drawn
// from paths made by tools/make_icons.py (see THIRD_PARTY_NOTICES.md and the
// credit line in Settings). The lantern logo is our own drawing.
import QtQuick
import LanternAudio

Canvas {
    id: c
    property string name: "mixer"
    property color color: Theme.c.text
    property real lw: 2
    width: 24; height: 24
    onNameChanged: requestPaint()
    onColorChanged: requestPaint()
    onPaint: {
        var g = getContext("2d"); g.reset(); var s = Math.min(width, height) / 24;
        g.save(); g.translate((width - 24 * s) / 2, (height - 24 * s) / 2); g.scale(s, s);
        g.strokeStyle = c.color; g.fillStyle = c.color; g.lineWidth = c.lw; g.lineCap = "round"; g.lineJoin = "round";
        function L(a, b, x, y) { g.beginPath(); g.moveTo(a, b); g.lineTo(x, y); g.stroke(); }
        function C(x, y, r, f) { g.beginPath(); g.arc(x, y, r, 0, Math.PI * 2); if (f) g.fill(); else g.stroke(); }
        var pack = IconPaths.solar
        var ic = pack.icons[c.name]
        if (ic) {
            // One or more layers, each filled or stroked at its own
            // opacity (two-tone sets draw their lighter half as its own layer).
            g.save(); g.scale(24 / pack.vb, 24 / pack.vb)
            for (var k = 0; k < ic.layers.length; k++) {
                var ly = ic.layers[k]
                g.globalAlpha = ly.op
                g.fillRule = ly.rule === "evenodd" ? Qt.OddEvenFill : Qt.WindingFill
                g.beginPath(); g.path = ly.d
                if (ly.mode === "fill") g.fill()
                else { g.lineWidth = ly.lw * c.lw / 2; g.stroke() }
            }
            g.restore()
            if (ic.slash) { g.globalAlpha = 1; g.beginPath(); g.moveTo(3, 3); g.lineTo(21, 21); g.stroke() }
            g.restore(); return
        }
        function R(x, y, w, h, r) { g.beginPath(); g.moveTo(x + r, y); g.arcTo(x + w, y, x + w, y + h, r); g.arcTo(x + w, y + h, x, y + h, r);
            g.arcTo(x, y + h, x, y, r); g.arcTo(x, y, x + w, y, r); g.closePath(); g.stroke(); }
        // Our own lantern logo.
        if (c.name === "lantern") { L(9,3,15,3); R(7,6,10,13,3); L(12,6,12,4); C(12,12.5,2.6,true); L(8,21,16,21) }
        // Our own record sign.
        if (c.name === "record") { C(12, 12, 9, false); C(12, 12, 4, true) }
        // Our own flask, for the Experimental page.
        if (c.name === "flask") {
            L(9, 3, 15, 3)
            g.beginPath(); g.moveTo(10, 3); g.lineTo(10, 9); g.lineTo(4.8, 18.2); g.quadraticCurveTo(3.6, 21, 6.4, 21); g.lineTo(17.6, 21)
            g.quadraticCurveTo(20.4, 21, 19.2, 18.2); g.lineTo(14, 9); g.lineTo(14, 3); g.stroke()
            L(7, 15, 17, 15)
        }
        g.restore();
    }
}

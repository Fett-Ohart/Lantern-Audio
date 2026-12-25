// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Lays out boxes of different sizes like a Flow, but tucks each one into the
// highest gap it fits in, so a tall box leaves no empty space beside it. The
// Tab key still goes through them in the order they're written.
import QtQuick

Item {
    id: pack
    property real spacing: 14
    function place() {
        const done = []
        let bottom = 0
        // (Counted, not "for of": Qt 6.4's compiled QML can't walk an
        // item's children that way.)
        for (let i = 0; i < pack.children.length; i++) {
            const c = pack.children[i]
            if (!c.visible || c.width <= 0) continue
            let best = null
            for (const x of [0].concat(done.map((d) => d.right + spacing))) {
                if (x > 0 && x + c.width > width) continue
                const y = done.reduce((y, d) => d.left < x + c.width + spacing && d.right + spacing > x ? Math.max(y, d.bottom + spacing) : y, 0)
                if (best === null || y < best.y || (y === best.y && x < best.x)) best = { x: x, y: y }
            }
            c.x = best.x; c.y = best.y
            done.push({ left: best.x, right: best.x + c.width, bottom: best.y + c.height })
            bottom = Math.max(bottom, best.y + c.height)
        }
        height = bottom
    }
    // (A timer, not Qt.callLater: that one still calls after the page is gone.)
    Timer { id: soon; interval: 0; onTriggered: pack.place() }
    onWidthChanged: soon.restart()
    // (Straight to the timer: a function of this file would still be called
    // while the window is taken down, when the file's own names are gone.)
    Component.onCompleted: {
        for (let i = 0; i < pack.children.length; i++) { const c = pack.children[i]; c.widthChanged.connect(soon.restart); c.heightChanged.connect(soon.restart); c.visibleChanged.connect(soon.restart) }
        place()
    }
}

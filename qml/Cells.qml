// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Lays cards out in rows that line up: four columns in a wide page, two in a
// narrow one. A card's `span` says how many it takes; cards beside each other
// get the same height. The Tab key goes through them in the order written.
import QtQuick

Item {
    id: cells
    property real spacing: 14
    readonly property int columns: width >= 1000 ? 4 : 2
    function place() {
        // On a hidden page every card counts as hidden: keep the places.
        if (!visible) return
        const one = (width - spacing * (columns - 1)) / columns
        let row = [], used = 0, y = 0
        const finish = () => {
            const tall = row.reduce((t, c) => Math.max(t, c.implicitHeight), 0)
            let at = 0
            row.forEach((c, k) => {
                // What's left of a row goes to its last card.
                const n = k === row.length - 1 ? columns - at : Math.min(columns, c.span)
                c.x = at * (one + spacing); c.y = y; c.width = n * one + (n - 1) * spacing; c.height = tall
                at += n
            })
            if (row.length > 0) y += tall + spacing
            row = []; used = 0
        }
        // (Counted, not "for of": Qt 6.4's compiled QML can't walk an
        // item's children that way.)
        for (let i = 0; i < cells.children.length; i++) {
            const c = cells.children[i]
            if (!c.visible || c.span === undefined) continue
            if (used + Math.min(columns, c.span) > columns) finish()
            row.push(c); used += Math.min(columns, c.span)
        }
        finish()
        height = Math.max(0, y - spacing)
    }
    // (A timer, not Qt.callLater: that one still calls after the page is gone.)
    Timer { id: soon; interval: 0; onTriggered: cells.place() }
    onWidthChanged: soon.restart()
    // (At once, so a page is never seen before its cards are in place.)
    onVisibleChanged: place()
    // (Straight to the timer: a function of this file would still be called
    // while the window is taken down, when the file's own names are gone.)
    Component.onCompleted: {
        for (let i = 0; i < cells.children.length; i++) { const c = cells.children[i]; c.implicitHeightChanged.connect(soon.restart); c.visibleChanged.connect(soon.restart) }
        place()
    }
}

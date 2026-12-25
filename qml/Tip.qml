// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// What a button without words does: shown half a second after pointing at
// it, or when Tab reaches it. Put it inside the button and give it the
// button's MouseArea (with hoverEnabled) as `area`.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

ToolTip {
    id: tip
    property MouseArea area: null
    readonly property var t: Theme.c
    delay: 500
    visible: text !== "" && parent !== null && parent.visible && ((area !== null && area.containsMouse && !area.pressed) || parent.activeFocus)
    TextMetrics { id: tm; font.family: Theme.font; font.pixelSize: 12; text: tip.text }
    padding: 9
    // Long ones wrap instead of making one line across the window.
    contentItem: Txt { text: tip.text; font.pixelSize: 12; wrapMode: Text.WordWrap; color: tip.t.text }
    contentWidth: Math.min(tm.advanceWidth + 4, 250)
    background: Rectangle { radius: Math.min(tip.t.radius, 10); color: tip.t.popup; border.color: tip.t.border }
}

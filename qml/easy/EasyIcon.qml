// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One of the Simple view's line drawings (Look.qml). Never on its own: there
// are always words beside it.
import QtQuick
import LanternAudio

Canvas {
    id: c
    property string name: "sound"
    property color color: Look.c.text
    property int size: 20
    width: Look.px(size); height: width
    onNameChanged: requestPaint()
    onColorChanged: requestPaint()
    onPaint: {
        const g = getContext("2d"), s = width / 24
        g.reset(); g.scale(s, s)
        g.strokeStyle = c.color; g.lineWidth = 1.8; g.lineCap = "round"; g.lineJoin = "round"
        g.beginPath(); g.path = Look.paths[c.name] || ""; g.stroke()
    }
}

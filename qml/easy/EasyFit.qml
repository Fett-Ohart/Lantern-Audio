// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Words as wide as they are, up to `most`; past that they wrap or end in
// "…". Measured apart from the words shown, whose own width would go round
// in a circle.
import QtQuick

EasyText {
    id: f
    property real most: 0
    readonly property real natural: Math.ceil(whole.implicitWidth) + 1
    width: Math.max(0, Math.min(natural, most))
    // (Not a TextMetrics: on PawOS that makes letters a little narrower than
    // they're drawn, and "Mute" ended in "…".)
    Text { id: whole; visible: false; font: f.font; text: f.text; textFormat: Text.PlainText }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A card in the Simple view: a heading, if it has one, and what's in it
// under each other.
import QtQuick
import LanternAudio

Rectangle {
    id: card
    property string title: ""
    default property alias inside: col.data
    readonly property real inner: col.width
    radius: Look.px(18); color: Look.c.panel
    height: col.height + Look.px(36)
    Column {
        id: col
        x: Look.px(20); y: Look.px(18); width: card.width - 2 * x; spacing: Look.px(12)
        EasyText { visible: card.title !== ""; width: parent.width; wrapMode: Text.WordWrap; text: card.title; size: 17; strong: true; Accessible.role: Accessible.Heading; Accessible.name: text }
    }
}

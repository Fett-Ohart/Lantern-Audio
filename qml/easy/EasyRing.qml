// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The ring round what the keyboard is on. Put it inside a rounded box.
import QtQuick
import LanternAudio

Rectangle {
    property bool on: false
    objectName: "focusring"
    visible: on
    anchors.fill: parent; anchors.margins: -4
    radius: (parent.radius || 0) + 4
    color: "transparent"; border.width: 2; border.color: Look.c.text
}

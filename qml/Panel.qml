// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A card: a flat surface that things stand on. `inset` is one inside another.
import QtQuick
import LanternAudio

Rectangle {
    property bool inset: false
    readonly property var t: Theme.c
    radius: Theme.radius
    color: inset ? t.panel2 : t.panel
}

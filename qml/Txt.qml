// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Text in the current style's font and colours.
import QtQuick
import LanternAudio

Text {
    property bool caps: false
    color: Theme.c.text
    font.family: Theme.font
    font.pixelSize: 13
    font.capitalization: (Theme.c.upper || caps) ? Font.AllUppercase : Font.MixedCase
    font.letterSpacing: Theme.c.upper ? 0.6 : 0
}

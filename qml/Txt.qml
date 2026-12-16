// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Text in the current style's font and colours.
import QtQuick
import LanternAudio

Text {
    property bool caps: false
    color: Theme.c.text
    // Plain text always: names come from people, files and devices, and
    // must never be read as formatting or pictures to load.
    textFormat: Text.PlainText
    font.family: Theme.font
    font.pixelSize: 13
    font.capitalization: (Theme.c.upper || caps) ? Font.AllUppercase : Font.MixedCase
    font.letterSpacing: Theme.c.upper ? 0.6 : 0
    // In Console, dim and faint are nearly the same grey (both must be easy
    // to read on the metal), so dim labels stand out by a heavier weight.
    // Not where the text is cut to fit: the heavier letters are wider.
    font.weight: Theme.c.upper && elide === Text.ElideNone && Qt.colorEqual(color, Theme.c.dim) ? Font.Medium : Font.Normal
}

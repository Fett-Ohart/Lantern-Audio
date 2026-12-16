// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A dropdown that follows the art style.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

ComboBox {
    id: box
    property color textColor: Theme.c.dim
    property int size: Theme.c.upper ? 10 : 11
    readonly property var t: Theme.c
    implicitHeight: 26
    font.pixelSize: size
    contentItem: Txt {
        // Console's spaced capitals are set closer only when the choice
        // wouldn't fit otherwise ("Press: mute stream" on a mixer strip).
        readonly property bool tight: box.t.upper && spaced.width > width - 16
        leftPadding: tight ? 6 : 8; rightPadding: 8   // the arrow has its own room already
        text: box.displayText; color: box.textColor; font.pixelSize: box.size
        font.letterSpacing: tight ? -0.1 : (box.t.upper ? 0.6 : 0)
        font.weight: Font.Normal
        verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight
        TextMetrics {
            id: spaced
            text: box.displayText
            font.family: Theme.font; font.pixelSize: box.size
            font.capitalization: Font.AllUppercase; font.letterSpacing: 0.6
        }
    }
    indicator: Icon { name: "chev"; color: box.t.faint; width: 14; height: 14; x: box.width - width - 7; y: (box.height - height) / 2 }
    background: Rectangle {
        radius: Math.min(box.t.radius, 8)
        color: box.t.panel2
        // A thicker edge shows where keyboard focus is.
        border.color: box.visualFocus || box.hovered ? box.t.accent : box.t.border
        border.width: box.visualFocus ? 2 : 1
    }
    popup: Popup {
        y: box.height + 2; width: box.width; padding: 4
        implicitHeight: Math.min(contentItem.implicitHeight + 8, 300)
        contentItem: ListView { clip: true; implicitHeight: contentHeight; model: box.popup.visible ? box.delegateModel : null; currentIndex: box.highlightedIndex }
        background: Rectangle { radius: Math.min(box.t.radius, 8); color: box.t.light ? box.t.panel : (box.t.glow ? "#1a1f45" : box.t.bg2); border.color: box.t.border }
    }
    delegate: ItemDelegate {
        required property int index
        required property var modelData
        width: ListView.view ? ListView.view.width : box.width
        height: 28
        contentItem: Txt { text: modelData; font.pixelSize: box.size; color: index === box.currentIndex ? box.t.accent : box.t.text; verticalAlignment: Text.AlignVCenter }
        background: Rectangle { radius: 6; color: parent.highlighted || parent.hovered ? Qt.rgba(box.t.accent.r, box.t.accent.g, box.t.accent.b, 0.15) : "transparent" }
        highlighted: box.highlightedIndex === index
    }
}

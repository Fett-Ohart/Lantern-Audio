// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A dropdown that follows the art style.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

ComboBox {
    id: box
    property color textColor: Theme.c.text
    property int size: 12
    readonly property var t: Theme.c
    implicitHeight: 26
    font.pixelSize: size
    contentItem: Txt {
        leftPadding: 10; rightPadding: 8   // the arrow has its own room already
        text: box.displayText; color: box.textColor; font.pixelSize: box.size; font.weight: Font.DemiBold
        verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight
    }
    indicator: Icon { name: "chev"; color: box.t.faint; width: 14; height: 14; x: box.width - width - 7; y: (box.height - height) / 2 }
    background: Rectangle {
        radius: 10
        color: box.t.navOn
        // A thicker edge shows where keyboard focus is.
        border.color: box.visualFocus || box.hovered ? box.t.accent : box.t.border
        border.width: box.visualFocus ? 2 : 1
    }
    popup: Popup {
        y: box.height + 2; width: box.width; padding: 4
        implicitHeight: Math.min(contentItem.implicitHeight + 8, 300)
        contentItem: ListView { clip: true; implicitHeight: contentHeight; model: box.popup.visible ? box.delegateModel : null; currentIndex: box.highlightedIndex }
        background: Rectangle { radius: 8; color: box.t.popup; border.color: box.t.dim }
    }
    delegate: ItemDelegate {
        required property int index
        required property var modelData
        width: ListView.view ? ListView.view.width : box.width
        height: Math.max(30, box.size + 18)
        contentItem: Txt { text: modelData; font.pixelSize: box.size; color: index === box.currentIndex ? box.t.accent : box.t.text; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight }
        background: Rectangle { radius: 6; color: parent.highlighted || parent.hovered ? Qt.alpha(box.t.accent, 0.15) : "transparent" }
        highlighted: box.highlightedIndex === index
    }
}

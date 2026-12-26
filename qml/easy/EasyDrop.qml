// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A list to pick one thing from, in the Simple view.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

ComboBox {
    id: box
    property string icon: ""
    implicitHeight: Look.px(44)
    contentItem: Item {
        EasyIcon { id: pic; visible: box.icon !== ""; name: box.icon || "ear"; color: Look.c.accent; x: Look.px(12); anchors.verticalCenter: parent.verticalCenter }
        EasyText { x: box.icon !== "" ? Look.px(42) : Look.px(12); width: parent.width - x - Look.px(8); text: box.displayText; font.weight: Font.DemiBold; elide: Text.ElideRight; anchors.verticalCenter: parent.verticalCenter }
    }
    indicator: EasyIcon { name: "down"; size: 16; color: Look.c.dim; x: box.width - width - Look.px(12); y: (box.height - height) / 2 }
    background: Rectangle {
        radius: Look.px(12); color: Look.c.up; border.color: box.hovered ? Look.c.dim : Look.c.line
        EasyRing { on: box.visualFocus }
    }
    popup: Popup {
        y: box.height + 4; width: box.width; padding: 5
        implicitHeight: Math.min(contentItem.implicitHeight + 10, Look.px(320))
        contentItem: ListView { clip: true; implicitHeight: contentHeight; model: box.popup.visible ? box.delegateModel : null; currentIndex: box.highlightedIndex }
        background: Rectangle { radius: Look.px(12); color: Look.c.up; border.color: Look.c.dim }
    }
    delegate: ItemDelegate {
        id: one
        required property int index
        required property var modelData
        width: ListView.view ? ListView.view.width : box.width
        height: Look.px(40)
        highlighted: box.highlightedIndex === index
        Accessible.name: String(modelData)
        contentItem: EasyText { text: one.modelData; size: 14; font.weight: one.index === box.currentIndex ? Font.Bold : Font.Medium; color: one.highlighted ? Look.c.onAccent : Look.c.text; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight }
        background: Rectangle { radius: Look.px(9); color: one.highlighted ? Look.c.accent : "transparent" }
    }
}

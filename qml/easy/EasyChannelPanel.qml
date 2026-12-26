// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A lantern's own things, under its name: another name, its place in the
// row, and taking it away.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Popup {
    id: p
    property EasyMixer mixer: null
    property int chan: -1
    readonly property var row: mixer ? mixer.lanterns : []
    readonly property int at: row.indexOf(chan)
    // Asked first when others would hear its apps then.
    property bool asks: false
    property int into: -1
    function takeAway() { const c = chan; close(); MixState.setGone(c, true) }
    width: Math.min(Look.px(380), (parent && parent.Window.window ? parent.Window.window.width : 900) - 24)
    padding: Look.px(18); margins: 10; focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    onOpened: { asks = false; field.text = mixer.nameOf(chan); field.forceActiveFocus(Qt.PopupFocusReason) }
    // Only when it was changed: a name of ours stays translated.
    function rename() { const n = field.text.trim(); if (chan > 1 && n !== "" && n !== mixer.nameOf(chan)) MixState.rename(chan, n) }
    onAboutToHide: rename()
    // Past the next one that shows here.
    function move(by) { const next = row[at + by]; if (next !== undefined) MixState.placeChannel(chan, MixState.shown.indexOf(next)) }
    background: Rectangle { radius: Look.px(18); color: Look.c.up; border.width: 2; border.color: Look.c.accent }
    contentItem: Column {
        spacing: Look.px(12)
        Item {
            width: parent.width; height: Look.px(36)
            EasyText { text: qsTr("This lantern"); size: 17; strong: true; elide: Text.ElideRight; width: parent.width - shut.width - 8; anchors.verticalCenter: parent.verticalCenter }
            EasyButton { id: shut; objectName: "easychan:close"; anchors.right: parent.right; height: Look.px(36); kind: "ghost"; icon: "x"; text: qsTr("Close"); onClicked: p.close() }
        }
        EasyField { id: field; objectName: "easychan:name"; width: parent.width; maximumLength: 24; Accessible.name: qsTr("Its name"); onAccepted: p.close() }
        Flow {
            width: parent.width; spacing: Look.px(8)
            EasyButton { objectName: "easychan:earlier"; enabled: p.at > 0; color: Look.c.panel; text: qsTr("Move forward"); onClicked: p.move(-1) }
            EasyButton { objectName: "easychan:later"; enabled: p.at >= 0 && p.at < p.row.length - 1; color: Look.c.panel; text: qsTr("Move back"); onClicked: p.move(1) }
        }
        EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 13; color: Look.c.dim; text: qsTr("Taking it away keeps its settings. Its apps go to another lantern.") }
        EasyButton { objectName: "easychan:remove"; kind: "bad"; enabled: p.row.length > 1; visible: !leak.visible; text: qsTr("Take this lantern away"); onClicked: { p.into = MixState.leaksInto([p.chan]); if (p.into < 0) p.takeAway(); else { p.asks = true; stay.forceActiveFocus(Qt.TabFocusReason) } } }
        Column {
            id: leak
            objectName: "easychan:leak"
            visible: p.asks && p.into >= 0; width: parent.width; spacing: Look.px(8)
            EasyText { width: parent.width; wrapMode: Text.WordWrap; strong: true
                text: leak.visible ? (MixState.leaksElsewhere ? qsTr("In another setup, your stream or voice chat can't hear this one. Its apps go to %1, which they can hear there. Take it away?") : qsTr("Your stream or voice chat can't hear this one. Its apps go to %1, which they can hear. Take it away?")).arg(p.mixer.nameOf(p.into)) : "" }
            Flow {
                width: parent.width; spacing: Look.px(8)
                EasyButton { id: stay; objectName: "easychan:stay"; kind: "main"; text: qsTr("Leave it"); onClicked: p.asks = false }
                EasyButton { objectName: "easychan:anyway"; kind: "bad"; text: qsTr("Take it away"); onClicked: p.takeAway() }
            }
        }
    }
}

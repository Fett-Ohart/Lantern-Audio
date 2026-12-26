// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One app's own volume, its mute, and the lanterns it can move to. Opens
// under the app's button.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Popup {
    id: p
    property EasyMixer mixer: null
    property var app: null
    property string key: ""            // the app it's open for
    width: Math.min(Look.px(400), (parent && parent.Window.window ? parent.Window.window.width : 900) - 24)
    padding: Look.px(18)
    margins: 10
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    onOpened: slider.forceActiveFocus(Qt.PopupFocusReason)
    background: Rectangle { radius: Look.px(18); color: Look.c.up; border.width: 2; border.color: Look.c.accent }
    // (Here and not in the button: that one is gone as soon as this closes.)
    function moveTo(i) { const a = app; p.close(); mixer.moveApp(a, i) }
    contentItem: Column {
        spacing: Look.px(12)
        Item {
            width: parent.width; height: Look.px(36)
            EasyText { text: p.app ? p.app.name : ""; size: 17; strong: true; elide: Text.ElideRight; width: parent.width - close.width - 8; anchors.verticalCenter: parent.verticalCenter }
            EasyButton { id: close; objectName: "easyapp:close"; anchors.right: parent.right; height: Look.px(36); kind: "ghost"; icon: "x"; text: qsTr("Close"); onClicked: p.close() }
        }
        Item {
            width: parent.width; height: Look.px(40)
            EasySlider {
                id: slider
                objectName: "easyapp:volume"
                width: parent.width - number.width - mute.width - Look.px(20); anchors.verticalCenter: parent.verticalCenter
                says: p.app ? qsTr("%1's own volume").arg(p.app.name) : ""
                value: p.app ? p.app.level : 0; off: p.app !== null && p.app.muted
                onMoved: (v) => { if (p.app) p.mixer.setAppVolume(p.app, v) }
            }
            EasyText { id: number; text: Math.round(slider.value * 100); strong: true; width: Look.px(38); horizontalAlignment: Text.AlignRight; anchors.right: mute.left; anchors.rightMargin: Look.px(10); anchors.verticalCenter: parent.verticalCenter }
            EasyMute { id: mute; objectName: "easyapp:mute"; anchors.right: parent.right; name: p.app ? p.app.name : ""; muted: p.app !== null && p.app.muted; fill: Look.c.panel
                onClicked: p.mixer.setAppMuted(p.app, !p.app.muted) }
        }
        EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; strong: true; text: p.app && p.app.channel === 0 ? qsTr("Put it on a lantern") : qsTr("Move it to another lantern") }
        Flow {
            width: parent.width; spacing: Look.px(8)
            Repeater {
                model: p.mixer && p.app ? p.mixer.places.filter((x) => x.i !== p.app.channel) : []
                EasyButton {
                    required property var modelData
                    objectName: "easyapp:to:" + modelData.i
                    color: Look.c.panel
                    text: modelData.name
                    onClicked: p.moveTo(modelData.i)
                }
            }
        }
    }
}

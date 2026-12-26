// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Your mic at a glance: does it hear you, hear yourself, and mute.
import QtQuick
import LanternAudio

Rectangle {
    id: r
    property bool demo: false
    property var devices: []
    property real level: -1            // -1: nobody is listening to it now
    property bool roomy: true
    signal openMic()
    EasyMicState { id: mic; every: true; demo: r.demo; devices: r.devices; level: r.level }
    radius: Look.px(18); color: Look.c.panel
    height: flow.height + Look.px(28)
    Flow {
        id: flow
        x: Look.px(20); y: Look.px(14); width: parent.width - 2 * x; spacing: Look.px(16)
        Row {
            width: r.roomy ? parent.width - buttons.width - parent.spacing : parent.width; spacing: Look.px(14); height: Math.max(Look.px(48), words.height)
            EasyIcon { name: mic.muted ? "mute" : "mic"; size: 28; color: mic.muted ? Look.c.bad : Look.c.accent; anchors.verticalCenter: parent.verticalCenter }
            Column {
                id: words
                width: Math.min(implicitWidth, parent.width - Look.px(44)); anchors.verticalCenter: parent.verticalCenter
                EasyText { text: qsTr("Your mic"); size: 16; strong: true }
                // (Not from its own implicitWidth, which changes as it wraps.)
                TextMetrics { id: saysSize; font: saysText.font; text: mic.says }
                EasyText { id: saysText; objectName: "easymic:says"; width: Math.min(Math.ceil(saysSize.advanceWidth) + 2, words.parent.width - Look.px(44)); wrapMode: Text.WordWrap; size: 14; color: mic.muted ? Look.c.bad : Look.c.dim; text: mic.says }
            }
            EasyVoice { visible: mic.listening && parent.width - words.width > Look.px(44) + 8 * bars + Look.px(20); level: r.level; anchors.verticalCenter: parent.verticalCenter }
        }
        // (With large words and a reason to see, three don't fit in one row.)
        Flow {
            id: buttons
            readonly property real natural: (why.visible ? why.implicitWidth + spacing : 0) + (mic.there ? hear.implicitWidth + spacing + mute.implicitWidth : 0)
            width: Math.min(natural + 1, flow.width); spacing: Look.px(16)
            EasyButton { id: why; objectName: "easymic:trouble"; visible: mic.mics.length === 0 && mic.troubled.length > 0; height: Look.px(48); kind: "main"; text: qsTr("See why"); onClicked: r.openMic() }
            EasySwitch { id: hear; visible: mic.there; width: implicitWidth; objectName: "easymic:hear"; height: Look.px(48); text: qsTr("Hear myself"); checked: mic.hearing; onToggled: (on) => mic.setHearing(on) }
            EasyButton { id: mute; visible: mic.there; objectName: "easymic:mute"; height: Look.px(48); kind: mic.muted ? "bad" : "plain"; icon: mic.muted ? "mute" : "mic"; text: mic.muted ? qsTr("Muted") : qsTr("Mute my mic"); says: mic.muted ? qsTr("Your mic is muted. Press to unmute.") : text; onClicked: mic.setMuted(!mic.muted) }
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One mixer channel: name, two faders (your mix and stream mix), mute
// buttons, link, the apps routed to it and the knob/button choices.
import QtQuick
import LanternAudio

Panel {
    id: s
    property var ch            // one row of MixState.chans, plus its apps
    property int idx: 0
    property real level: 0
    signal open()              // the chevron: show this channel on the Channel page
    readonly property color cc: t.chan[(ch.colorSlot === undefined ? idx : ch.colorSlot) % t.chan.length]
    objectName: "strip:" + idx
    width: 147; height: 452

    Rectangle { // scribble strip for the Console style
        visible: s.t.scribble
        x: 10; y: 9; width: parent.width - 20; height: 26; radius: 1
        color: "#ece6d4"; rotation: s.idx % 2 ? 0.6 : -0.5
        Text { anchors.centerIn: parent; text: s.ch.name; font.pixelSize: 15; font.italic: true; font.bold: true; color: "#20283a"; textFormat: Text.PlainText }
    }
    Item {
        visible: !s.t.scribble
        width: parent.width; height: 42
        Icon { name: "drag"; color: s.t.faint; width: 14; height: 14; x: 8; anchors.verticalCenter: parent.verticalCenter }
        Txt { text: s.ch.name; anchors.centerIn: parent; font.pixelSize: 15; font.weight: Font.DemiBold }
        Icon { name: "chev"; color: chevArea.containsMouse ? s.t.accent : s.t.dim; width: 15; height: 15; anchors.right: parent.right; anchors.rightMargin: 8; anchors.verticalCenter: parent.verticalCenter
            rotation: -90
            MouseArea { id: chevArea; anchors.fill: parent; anchors.margins: -8; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: s.open() } }
        Rectangle {
            anchors.bottom: parent.bottom; x: 10; width: parent.width - 20; height: 3; radius: 2; color: s.cc
            Rectangle { visible: s.t.glow; anchors.fill: parent; anchors.margins: -3; radius: 4; color: Qt.rgba(s.cc.r, s.cc.g, s.cc.b, 0.25) }
        }
    }
    Icon { name: "lock"; color: s.t.faint; width: 14; height: 14; anchors.horizontalCenter: parent.horizontalCenter; y: 48 }
    Row {
        x: 14; y: 66; spacing: 11
        Fader {
            objectName: "fader:" + s.idx + ":you"
            value: s.ch.you; level: s.level; icon: "you"; muted: s.ch.youMuted; chan: s.cc
            onMoved: (v) => MixState.setLevel(s.idx, "you", v)
            onMuteToggled: MixState.toggleMute(s.idx, "you")
        }
        Fader {
            objectName: "fader:" + s.idx + ":stream"
            value: s.ch.stream; level: s.level * 0.97; icon: "stream"; muted: s.ch.streamMuted; selected: false; chan: s.cc
            onMoved: (v) => MixState.setLevel(s.idx, "stream", v)
            onMuteToggled: MixState.toggleMute(s.idx, "stream")
        }
    }
    Icon {
        name: s.ch.linked ? "link" : "unlink"; color: s.ch.linked ? s.t.accent : s.t.faint
        width: 18; height: 18; anchors.horizontalCenter: parent.horizontalCenter; y: 300
        MouseArea { anchors.fill: parent; anchors.margins: -6; cursorShape: Qt.PointingHandCursor; onClicked: MixState.setLinked(s.idx, !s.ch.linked) }
    }
    Rectangle {
        x: 8; y: 324; width: parent.width - 16; height: 62; radius: Math.min(s.t.radius, 8); color: s.t.well
        border.color: s.t.light ? s.t.border : "transparent"
        Column {
            x: 7; y: 6; spacing: 3
            Repeater {
                model: s.ch.apps
                Txt { required property var modelData; required property int index
                    text: modelData; font.pixelSize: 11; font.weight: Font.DemiBold; width: 125; elide: Text.ElideRight
                    color: index === 0 && s.idx <= 1 ? s.t.accent : s.t.dim }
            }
        }
        Txt { visible: s.ch.apps.length === 0; text: "Drop apps here"; font.pixelSize: 11; color: s.t.faint; anchors.centerIn: parent }
    }
    Drop { x: 8; y: 392; width: parent.width - 16; model: s.ch.main ? MixState.mainKnob : MixState.knobChoices
        currentIndex: s.ch.knob; onActivated: (i) => MixState.chans.setProperty(s.idx, "knob", i) }
    Drop { x: 8; y: 422; width: parent.width - 16; model: s.ch.main ? MixState.mainPress : MixState.pressChoices
        currentIndex: s.ch.press; onActivated: (i) => MixState.chans.setProperty(s.idx, "press", i) }
}

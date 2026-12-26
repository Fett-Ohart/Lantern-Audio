// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One mixer channel: name, two faders (your mix and stream mix), mute
// buttons, link and the apps routed to it. What a Mix's knob and button do
// for it is on the Channels page.
import QtQuick
import LanternAudio

Panel {
    id: s
    property var ch            // one row of MixState.chans, plus its apps
    property int idx: 0
    property real level: 0
    signal open()              // the chevron: show this channel on the Channel page
    // Dragged by its name to another place in the row (not Main Out): where
    // its left edge would be now.
    property bool held: false
    property real pulled: 0
    signal dragged(real to)
    signal nudged(int by)              // the same with the arrow keys
    signal openMic()           // the Mic's own knobs, on the Mic page
    readonly property color cc: t.chan[(ch.colorSlot === undefined ? idx : ch.colorSlot) % t.chan.length]
    objectName: "strip:" + idx
    width: 147; height: 380

    Item {
        width: parent.width; height: 42
        MouseArea {
            enabled: s.idx > 0; width: chev.x - 8; height: parent.height; hoverEnabled: true; preventStealing: true
            cursorShape: s.held ? Qt.ClosedHandCursor : enabled ? Qt.OpenHandCursor : Qt.ArrowCursor
            property real grabbed: 0
            onPressed: (e) => { grabbed = mapToItem(s, e.x, 0).x; s.pulled = s.x }
            onPositionChanged: (e) => {
                if (!pressed) return
                const to = mapToItem(s.parent, e.x, 0).x - grabbed
                if (!s.held && Math.abs(to - s.pulled) < 8) return
                s.pulled = to; s.held = true; s.dragged(to)
            }
            onReleased: s.held = false
            onCanceled: s.held = false
        }
        Item {
            id: grip
            objectName: "grip:" + s.idx
            visible: s.idx > 0; x: 8; width: 16; height: 20; anchors.verticalCenter: parent.verticalCenter
            EasyIcon { anchors.centerIn: parent; width: 16; height: 16; name: "grip"; color: grip.activeFocus || s.held ? s.t.accent : s.t.dim }
            MouseArea { id: gripArea; anchors.fill: parent; acceptedButtons: Qt.NoButton; hoverEnabled: true; cursorShape: Qt.OpenHandCursor }
            Tip { area: gripArea; text: qsTr("Drag to put this channel somewhere else in the row. With the keyboard: the left and right arrow keys.") }
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Move %1").arg(s.ch.name)
            Accessible.description: qsTr("The left and right arrow keys move it along the row")
            Accessible.onIncreaseAction: s.nudged(1)
            Accessible.onDecreaseAction: s.nudged(-1)
            Keys.onLeftPressed: s.nudged(-1)
            Keys.onRightPressed: s.nudged(1)
            Rectangle { visible: grip.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: 6; color: "transparent"; border.color: s.t.accent }
        }
                // Beside the chevron; a long name ends in "…".
        Txt { text: s.ch.name; anchors.centerIn: parent; width: parent.width - 60; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
            font.pixelSize: 15; font.weight: Font.Bold }
        Icon { id: chev; name: "chev"; color: chevArea.containsMouse ? s.t.accent : s.t.dim; width: 15; height: 15; anchors.right: parent.right; anchors.rightMargin: 8; anchors.verticalCenter: parent.verticalCenter
            rotation: -90
            MouseArea { id: chevArea; anchors.fill: parent; anchors.margins: -8; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: s.open() }
            Tip { area: chevArea; text: qsTr("Open this channel's own page: name, color, sound tools and apps.") }
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Open ") + s.ch.name
            Accessible.onPressAction: s.open()
            Keys.onSpacePressed: s.open()
            Keys.onReturnPressed: s.open()
            Keys.onEnterPressed: s.open()
            Rectangle {
                visible: chev.activeFocus; anchors.fill: parent; anchors.margins: -5; radius: 6
                color: "transparent"; border.width: 1; border.color: s.t.accent
            } }
        Rectangle {
            anchors.bottom: parent.bottom; x: 10; width: parent.width - 20; height: 3; radius: 2; color: s.cc
        }
    }
    // Muted some other way than the two buttons below (from a Mix, or on
    // the Channel page).
    Txt { objectName: "quiet:" + s.idx; visible: text !== ""; text: s.idx === 1 && DeviceHub.real_mic_mute === 1 ? qsTr("Your mic is muted") : MixState.quietText(s.idx); y: 44; x: 6; width: parent.width - 12; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
        font.pixelSize: 12; font.weight: Font.DemiBold; color: s.t.danger }
    Row {
        anchors.horizontalCenter: parent.horizontalCenter; y: 50; spacing: 8
        Fader {
            objectName: "fader:" + s.idx + ":you"
            value: s.ch.you; level: s.level; icon: "you"; muted: s.ch.youMuted
            label: s.ch.name + qsTr(", your mix")
            buttonTip: MixState.muteTip(s.ch.name, "you", s.ch.youMuted, s.idx === 1 && !micInMine)
            // (The mic can be left out of your headphones by Routing too.)
            readonly property bool micInMine: ({ on: MixState.mineOn, v: MixState.routed(0, 1) }).v
            onMoved: (v) => MixState.setLevel(s.idx, "you", v)
            onMuteToggled: MixState.toggleHear(s.idx)
        }
        Fader {
            objectName: "fader:" + s.idx + ":stream"
            value: s.ch.stream; level: s.level * 0.97; icon: "stream"; muted: s.ch.streamMuted
            label: s.ch.name + qsTr(", stream mix")
            buttonTip: MixState.muteTip(s.ch.name, "stream", s.ch.streamMuted, false)
            onMoved: (v) => MixState.setLevel(s.idx, "stream", v)
            onMuteToggled: MixState.toggleMute(s.idx, "stream")
        }
    }
    Icon {
        id: linkIcon
        name: s.ch.linked ? "link" : "unlink"; color: s.ch.linked ? s.t.accent : s.t.faint
        width: 18; height: 18; anchors.horizontalCenter: parent.horizontalCenter; y: 286
        MouseArea { id: linkArea; anchors.fill: parent; anchors.margins: -6; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: MixState.setLinked(s.idx, !s.ch.linked) }
        Tip { area: linkArea; text: MixState.linkTip(s.ch.linked) }
        activeFocusOnTab: true
        Accessible.role: Accessible.CheckBox
        Accessible.name: qsTr("Link ") + s.ch.name + qsTr("'s two mixes")
        Accessible.checkable: true
        Accessible.checked: s.ch.linked
        Accessible.onPressAction: MixState.setLinked(s.idx, !s.ch.linked)
        Accessible.onToggleAction: MixState.setLinked(s.idx, !s.ch.linked)
        Keys.onSpacePressed: MixState.setLinked(s.idx, !s.ch.linked)
        Keys.onReturnPressed: MixState.setLinked(s.idx, !s.ch.linked)
        Keys.onEnterPressed: MixState.setLinked(s.idx, !s.ch.linked)
        Rectangle {
            visible: linkIcon.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 6
            color: "transparent"; border.width: 1; border.color: s.t.accent
        }
    }
    Rectangle {
        x: 8; y: 310; width: parent.width - 16; height: 62; radius: 8; color: s.t.well
                Column {
            x: 7; y: 6; spacing: 3
            Repeater {
                // Three fit; more are counted.
                model: s.idx === 1 ? s.ch.apps.slice(0, 1) : s.ch.apps.length > 3 ? s.ch.apps.slice(0, 2).concat([qsTr("and %1 more").arg(s.ch.apps.length - 2)]) : s.ch.apps
                Txt { required property var modelData; required property int index
                    text: modelData; font.pixelSize: 12; font.weight: Font.DemiBold; width: s.width - 30; elide: Text.ElideRight
                    color: index === 0 && s.idx <= 1 ? s.t.accent : s.t.dim }
            }
        }
        // The Mic's own strip only sets how loud it is in the two mixes. How
        // loud your voice is comes from the Mic page, so lead there.
        PillButton {
            objectName: "micknobs"
            visible: s.idx === 1
            anchors.horizontalCenter: parent.horizontalCenter; anchors.bottom: parent.bottom; anchors.bottomMargin: 5
            height: 26; width: parent.width - 10; text: qsTr("Gain and voice")
            onClicked: s.openMic()
        }
        Txt { visible: s.ch.apps.length === 0 && s.idx !== 1; text: qsTr("No apps yet"); font.pixelSize: 12; color: s.t.faint; anchors.centerIn: parent }
    }
}

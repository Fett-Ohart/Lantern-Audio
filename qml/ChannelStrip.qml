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
    signal openMic()           // the Mic's own knobs, on the Mic page
    readonly property color cc: t.chan[(ch.colorSlot === undefined ? idx : ch.colorSlot) % t.chan.length]
    objectName: "strip:" + idx
    width: 147; height: 452

    Rectangle { // scribble strip for the Console style
        visible: s.t.scribble
        x: 10; y: 9; width: parent.width - 20; height: 26; radius: 1
        color: "#ece6d4"; rotation: s.idx % 2 ? 0.6 : -0.5
        Text { anchors.centerIn: parent; width: parent.width - 8; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: s.ch.name; font.pixelSize: 15; font.italic: true; font.bold: true; color: "#20283a"; textFormat: Text.PlainText }
    }
    Item {
        visible: !s.t.scribble
        width: parent.width; height: 42
        Icon { name: "drag"; color: s.t.faint; width: 14; height: 14; x: 8; anchors.verticalCenter: parent.verticalCenter }
        // Between the drag handle and the chevron; a long name ends in "…".
        Txt { text: s.ch.name; anchors.centerIn: parent; width: parent.width - 60; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
            font.pixelSize: 15; font.weight: Font.DemiBold }
        Icon { id: chev; name: "chev"; color: chevArea.containsMouse ? s.t.accent : s.t.dim; width: 15; height: 15; anchors.right: parent.right; anchors.rightMargin: 8; anchors.verticalCenter: parent.verticalCenter
            rotation: -90
            MouseArea { id: chevArea; anchors.fill: parent; anchors.margins: -8; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: s.open() }
            Tip { area: chevArea; text: qsTr("Open this channel's own page: name, colour, sound tools and apps.") }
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
            Rectangle { visible: s.t.glow; anchors.fill: parent; anchors.margins: -3; radius: 4; color: Qt.rgba(s.cc.r, s.cc.g, s.cc.b, 0.25) }
        }
    }
    // Muted some other way than the two buttons below (from a Mix, or on
    // the Channel page).
    Txt { objectName: "quiet:" + s.idx; visible: text !== ""; text: MixState.quietText(s.idx); y: 47; x: 6; width: parent.width - 12; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
        font.pixelSize: 11; font.weight: Font.DemiBold; color: s.t.danger }
    Icon {
        id: lockIcon
        objectName: "striplock:" + s.idx
        readonly property bool on: MixState.deckLock[s.idx]
        readonly property bool can: on || (MixState.onDeck(s.idx) && MixState.lockedCount < MixState.maxLocked)
        visible: MixState.quiet[s.idx] === "0000"
        name: "lock"; color: on || (can && lockArea.containsMouse) ? s.t.accent : s.t.faint; width: 14; height: 14; anchors.horizontalCenter: parent.horizontalCenter; y: 48
        function flip() { if (can) MixState.setDeckLock(s.idx, !on) }
        MouseArea { id: lockArea; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: lockIcon.flip() }
        Tip { area: lockArea; text: lockIcon.on ? qsTr("Kept on every page of a Mix Create. Click to let it change with the page.") : lockIcon.can ? qsTr("Keep this channel on every page of a Mix Create.") : qsTr("A Mix Create can keep only so many channels on every page.") }
        activeFocusOnTab: true
        Accessible.role: Accessible.CheckBox
        Accessible.name: qsTr("Keep ") + s.ch.name + qsTr(" on every page of a Mix Create")
        Accessible.checkable: true
        Accessible.checked: on
        Accessible.onPressAction: flip()
        Accessible.onToggleAction: flip()
        Keys.onSpacePressed: flip()
        Keys.onReturnPressed: flip()
        Keys.onEnterPressed: flip()
        Rectangle {
            visible: lockIcon.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 6
            color: "transparent"; border.width: 1; border.color: s.t.accent
        }
    }
    Row {
        x: 14; y: 66; spacing: 11
        Fader {
            objectName: "fader:" + s.idx + ":you"
            value: s.ch.you; level: s.level; icon: "you"; muted: s.ch.youMuted; chan: s.cc
            label: s.ch.name + qsTr(", your mix")
            caption: qsTr("You")
            buttonTip: MixState.muteTip(s.ch.name, "you", s.ch.youMuted, s.idx === 1 && !micInMine)
            // (The mic can be left out of your headphones by Routing too.)
            readonly property bool micInMine: ({ on: MixState.mineOn, v: MixState.routed(0, 1) }).v
            onMoved: (v) => MixState.setLevel(s.idx, "you", v)
            onMuteToggled: MixState.toggleMute(s.idx, "you")
        }
        Fader {
            objectName: "fader:" + s.idx + ":stream"
            value: s.ch.stream; level: s.level * 0.97; icon: "stream"; muted: s.ch.streamMuted; selected: false; chan: s.cc
            label: s.ch.name + qsTr(", stream mix")
            caption: qsTr("Stream")
            buttonTip: MixState.muteTip(s.ch.name, "stream", s.ch.streamMuted, false)
            onMoved: (v) => MixState.setLevel(s.idx, "stream", v)
            onMuteToggled: MixState.toggleMute(s.idx, "stream")
        }
    }
    Icon {
        id: linkIcon
        name: s.ch.linked ? "link" : "unlink"; color: s.ch.linked ? s.t.accent : s.t.faint
        width: 18; height: 18; anchors.horizontalCenter: parent.horizontalCenter; y: 300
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
        x: 8; y: 324; width: parent.width - 16; height: 62; radius: Math.min(s.t.radius, 8); color: s.t.well
        border.color: s.t.light ? s.t.border : "transparent"
        Column {
            x: 7; y: 6; spacing: 3
            Repeater {
                model: s.idx === 1 ? s.ch.apps.slice(0, 1) : s.ch.apps
                Txt { required property var modelData; required property int index
                    text: modelData; font.pixelSize: 11; font.weight: Font.DemiBold; width: 125; elide: Text.ElideRight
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
        Txt { visible: s.ch.apps.length === 0 && s.idx !== 1; text: qsTr("No apps yet"); font.pixelSize: 11; color: s.t.faint; anchors.centerIn: parent }
    }
    Drop { x: 8; y: 392; width: parent.width - 16; model: s.ch.main ? MixState.mainKnob : MixState.knobChoices
        currentIndex: s.ch.knob; onActivated: (i) => MixState.chans.setProperty(s.idx, "knob", i) }
    Drop { x: 8; y: 422; width: parent.width - 16; model: s.ch.main ? MixState.mainPress : MixState.pressChoices
        currentIndex: s.ch.press; onActivated: (i) => MixState.chans.setProperty(s.idx, "press", i) }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One mixer channel in detail: its name and colour, both faders, what the
// hardware knob and press do, the apps sending sound to it and which mixes
// it goes to. Everything here is shared with the Mixer and Routing pages.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    readonly property var t: Theme.c
    readonly property int sel: MixState.selected
    // The picked channel's row. Its properties update when the row changes.
    readonly property var c: MixState.chans.get(sel)
    // The channel's extra mutes (see MixState.quiet).
    readonly property string quiet: MixState.quiet[sel]
    readonly property color cc: t.chan[c.colorSlot % t.chan.length]
    contentWidth: Math.max(width, 1100); contentHeight: Math.max(height, extras.y + extras.height + 24)
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.horizontal: ScrollBar { objectName: "channelpage:hscroll"; policy: page.contentWidth > page.width ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    Txt { x: 24; y: 18; text: qsTr("Channel"); font.pixelSize: 24; font.weight: Font.Bold }
    Txt { x: 24; y: 52; text: qsTr("Pick a channel on the left to change it. The mixer shows the same channels."); color: page.t.dim }

    // Channel list
    Panel {
        x: 24; y: 84; width: 220; height: MixState.here.length * 46 + 16
        Column {
            x: 8; y: 8; spacing: 2
            Repeater {
                model: MixState.chans
                Rectangle {
                    id: row
                    required property int index
                    required property string name
                    required property int colorSlot
                    readonly property bool on: index === page.sel
                    objectName: "chanrow:" + index
                    visible: !MixState.gone[index]
                    width: 204; height: 44; radius: Math.min(page.t.radius, 10)
                    color: on ? Qt.alpha(page.t.accent, 0.14)
                              : (rowArea.containsMouse ? Qt.alpha(page.t.text, 0.05) : "transparent")
                    Rectangle { x: 12; anchors.verticalCenter: parent.verticalCenter; width: 10; height: 10; radius: 5; color: page.t.chan[row.colorSlot % page.t.chan.length] }
                    Txt { x: 32; anchors.verticalCenter: parent.verticalCenter; text: row.name; width: 160; elide: Text.ElideRight
                        font.weight: row.on ? Font.DemiBold : Font.Normal; color: row.on ? page.t.accent : page.t.text }
                    MouseArea { id: rowArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: MixState.selected = row.index }
                    activeFocusOnTab: true
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: row.name
                    Accessible.checkable: true
                    Accessible.checked: row.on
                    Accessible.onPressAction: MixState.selected = row.index
                    Keys.onSpacePressed: MixState.selected = row.index
                    Keys.onReturnPressed: MixState.selected = row.index
                    Keys.onEnterPressed: MixState.selected = row.index
                    Rectangle {
                        visible: row.activeFocus; anchors.fill: parent; anchors.margins: -2; radius: row.radius + 2
                        color: "transparent"; border.width: 1; border.color: page.t.accent
                    }
                }
            }
        }
    }

    // The picked channel
    Panel {
        id: detail
        x: 260; y: 84; width: Math.max(820, page.width - 284); height: 590

        Txt { x: 20; y: 18; text: qsTr("Name"); color: page.t.dim; font.pixelSize: 12 }
        TextField {
            id: nameField
            objectName: "channelname"
            x: 20; y: 38; width: 260; height: 36
            maximumLength: 24
            font.pixelSize: 15; font.family: Theme.font
            color: page.t.text
            selectByMouse: true
            background: Rectangle { radius: Math.min(page.t.radius, 8); color: page.t.panel2; border.color: nameField.activeFocus ? page.t.accent : page.t.border }
            // The channel being renamed, kept apart from the picked one, so a
            // new name never lands on the next channel picked (the project owner saw that).
            // The box's text is set here, not bound, so typing can't break it.
            property int editing: -1
            property bool loading: false
            function show() { loading = true; text = page.c.name; loading = false; editing = -1 }
            Component.onCompleted: show()
            onTextChanged: if (!loading) editing = page.sel
            // Save the typed name to the channel it was typed for, then show
            // the picked channel's name.
            function commit() {
                if (editing >= 0 && editing < MixState.chans.count) MixState.rename(editing, text)
                show()
            }
            onEditingFinished: commit()
            Connections {
                target: page
                function onSelChanged() { nameField.commit() }
            }
            Connections {
                target: MixState.chans
                function onDataChanged() { if (nameField.editing < 0) nameField.show() }
            }
        }
        Txt { visible: page.c.main; x: 296; y: 48; text: qsTr("Main Out is the sum of all channels."); color: page.t.faint; font.pixelSize: 12 }

        Row {
            visible: page.sel > 1; x: 296; y: 38; spacing: 10
            PillButton { objectName: "removechannel"; text: qsTr("Remove this channel"); onClicked: MixState.setGone(page.sel, true) }
            Info { name: "removechannel"; anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Takes the channel off the mixer and out of your computer's sound settings. It goes silent at once, and its apps move to your System channel, coming up slowly. Its settings are kept: \"Add a channel\" on the Mixer page brings it back. Removing System also turns off using it as your default output. Experimental: only tried on a test sound system so far.") }
            Rectangle {
                objectName: "exp:channels"
                width: chanTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18); anchors.verticalCenter: parent.verticalCenter
                Txt { id: chanTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 11; color: page.t.accent2 }
            }
        }
        Txt { x: 20; y: 92; text: qsTr("Colour"); color: page.t.dim; font.pixelSize: 12 }
        Row {
            objectName: "channelcolours"
            x: 20; y: 112; spacing: 8
            Repeater {
                model: page.t.chan.length
                Rectangle {
                    id: dot
                    required property int index
                    readonly property bool chosen: page.c.colorSlot === index
                    objectName: "channelcolour:" + index
                    width: 26; height: 26; radius: 13; color: page.t.chan[index]
                    border.width: chosen ? 3 : 1; border.color: chosen ? page.t.text : page.t.border
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: MixState.chans.setProperty(page.sel, "colorSlot", parent.index) }
                    activeFocusOnTab: true
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: qsTr("Colour ") + (dot.index + 1) + qsTr(" of ") + page.t.chan.length
                    Accessible.checkable: true
                    Accessible.checked: dot.chosen
                    Accessible.onPressAction: MixState.chans.setProperty(page.sel, "colorSlot", dot.index)
                    Keys.onSpacePressed: MixState.chans.setProperty(page.sel, "colorSlot", dot.index)
                    Keys.onReturnPressed: MixState.chans.setProperty(page.sel, "colorSlot", dot.index)
                    Keys.onEnterPressed: MixState.chans.setProperty(page.sel, "colorSlot", dot.index)
                    Rectangle {
                        visible: dot.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: width / 2
                        color: "transparent"; border.width: 1; border.color: page.t.accent
                    }
                }
            }
        }
        Txt { x: 20; y: 150; visible: page.t.scribble; text: qsTr("The Console style uses one colour for every strip."); color: page.t.faint; font.pixelSize: 11 }

        // Faders
        Txt { x: 20; y: 176; text: qsTr("Levels"); color: page.t.dim; font.pixelSize: 12 }
        Row {
            x: 20; y: 198; spacing: 26
            Column {
                spacing: 6
                Fader {
                    objectName: "chfader:you"
                    value: page.c.you; icon: "you"; muted: page.c.youMuted || page.quiet.charAt(0) === "1"; chan: page.cc
                    label: page.c.name + qsTr(", your mix")
                    buttonTip: MixState.muteTip(page.c.name, "you", muted, page.sel === 1 && !({ on: MixState.mineOn, v: MixState.routed(0, 1) }).v)
                    onMoved: (v) => MixState.setLevel(page.sel, "you", v)
                    onMuteToggled: MixState.toggleHear(page.sel)
                }
                Txt { anchors.horizontalCenter: parent.horizontalCenter; text: qsTr("Your mix"); font.pixelSize: 11; color: page.t.dim }
                Txt { anchors.horizontalCenter: parent.horizontalCenter; text: Math.round(page.c.you * 100) + "%"; font.pixelSize: 12; font.weight: Font.DemiBold }
            }
            Item {
                width: 30; height: 220
                Icon {
                    id: chLink
                    objectName: "chlink"
                    name: page.c.linked ? "link" : "unlink"; color: page.c.linked ? page.t.accent : page.t.faint
                    width: 22; height: 22; anchors.centerIn: parent
                    MouseArea { id: chLinkArea; anchors.fill: parent; anchors.margins: -6; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: MixState.setLinked(page.sel, !page.c.linked) }
                    Tip { area: chLinkArea; text: MixState.linkTip(page.c.linked) }
                    activeFocusOnTab: true
                    Accessible.role: Accessible.CheckBox
                    Accessible.name: qsTr("Link ") + page.c.name + qsTr("'s two mixes")
                    Accessible.checkable: true
                    Accessible.checked: page.c.linked
                    Accessible.onPressAction: MixState.setLinked(page.sel, !page.c.linked)
                    Accessible.onToggleAction: MixState.setLinked(page.sel, !page.c.linked)
                    Keys.onSpacePressed: MixState.setLinked(page.sel, !page.c.linked)
                    Keys.onReturnPressed: MixState.setLinked(page.sel, !page.c.linked)
                    Keys.onEnterPressed: MixState.setLinked(page.sel, !page.c.linked)
                    Rectangle {
                        visible: chLink.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 6
                        color: "transparent"; border.width: 1; border.color: page.t.accent
                    }
                }
            }
            Column {
                spacing: 6
                Fader {
                    objectName: "chfader:stream"
                    value: page.c.stream; icon: "stream"; muted: page.c.streamMuted || page.quiet.charAt(0) === "1"; chan: page.cc
                    label: page.c.name + qsTr(", stream mix")
                    buttonTip: MixState.muteTip(page.c.name, "stream", muted, false)
                    onMoved: (v) => MixState.setLevel(page.sel, "stream", v)
                    onMuteToggled: MixState.toggleMute(page.sel, "stream")
                }
                Txt { anchors.horizontalCenter: parent.horizontalCenter; text: qsTr("Stream mix"); font.pixelSize: 11; color: page.t.dim }
                Txt { anchors.horizontalCenter: parent.horizontalCenter; text: Math.round(page.c.stream * 100) + "%"; font.pixelSize: 12; font.weight: Font.DemiBold }
            }
        }
        Txt {
            x: 20; y: 486; width: 270; wrapMode: Text.WordWrap; font.pixelSize: 11; color: page.t.faint
            text: (page.c.linked ? qsTr("Linked: both faders move together.") : qsTr("Not linked: each fader moves on its own.")) + (page.quiet.charAt(0) === "1" ? qsTr(" Muted everywhere from a Mix; click either mute button to unmute that one.") : "")
        }

        // Hardware controls
        Column {
            x: 330; y: 176; spacing: 8; width: 240
            Row { spacing: 8
                Txt { text: qsTr("On a Mix or Mix Create"); color: page.t.dim; font.pixelSize: 12 }
                Info { name: "hardware"; text: MixState.pressHelp } }
            Drop {
                width: 240; implicitHeight: 30; size: 12; textColor: page.t.text
                model: page.c.main ? MixState.mainKnob : MixState.knobChoices
                currentIndex: page.c.knob
                onActivated: (i) => MixState.chans.setProperty(page.sel, "knob", i)
            }
            Drop {
                width: 240; implicitHeight: 30; size: 12; textColor: page.t.text
                model: page.c.main ? MixState.mainPress : MixState.pressChoices
                currentIndex: page.c.press
                onActivated: (i) => MixState.chans.setProperty(page.sel, "press", i)
            }
            // Mutes for just one of the mixes other people hear.
            // (On two lines where they don't fit on one: Console's capitals.)
            Flow {
                visible: !page.c.main; spacing: 8; width: parent.width
                Txt { text: qsTr("Mute only"); color: page.t.dim; font.pixelSize: 12; height: 24; verticalAlignment: Text.AlignVCenter }
                Repeater {
                    model: [qsTr("Stream"), qsTr("Chat"), qsTr("Recordings")]
                    Rectangle {
                        id: only
                        required property string modelData
                        required property int index
                        readonly property bool on: page.quiet.charAt(index + 1) === "1"
                        objectName: "muteonly:" + index
                        width: onlyText.implicitWidth + 14; height: 24; radius: Math.min(page.t.radius, 8)
                        color: on ? Qt.alpha(page.t.danger, 0.22) : "transparent"; border.color: on ? page.t.danger : page.t.border
                        Txt { id: onlyText; anchors.centerIn: parent; text: only.modelData; font.pixelSize: 11; color: only.on ? page.t.danger : page.t.dim }
                        function flip() { MixState.setOnly(page.sel, index + 1) }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: only.flip() }
                        activeFocusOnTab: true
                        Accessible.role: Accessible.CheckBox
                        Accessible.name: qsTr("Mute only in ") + modelData
                        Accessible.checkable: true
                        Accessible.checked: on
                        Accessible.onPressAction: flip()
                        Accessible.onToggleAction: flip()
                        Keys.onSpacePressed: flip()
                        Keys.onReturnPressed: flip()
                        Keys.onEnterPressed: flip()
                        Rectangle {
                            visible: only.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: only.radius + 3
                            color: "transparent"; border.width: 1; border.color: page.t.accent
                        }
                    }
                }
            }
            Item { width: 1; height: 4 }
            Txt { text: qsTr("Apps sending sound here"); color: page.t.dim; font.pixelSize: 12 }
            Rectangle {
                width: 240; height: 110; radius: Math.min(page.t.radius, 8); color: page.t.well; border.color: page.t.border
                Column {
                    x: 10; y: 8; spacing: 4
                    Repeater {
                        model: MixState.appsShown(page.demo)[page.sel]
                        Txt { required property var modelData; text: modelData; font.pixelSize: 12 }
                    }
                }
                Txt {
                    visible: MixState.appsShown(page.demo)[page.sel].length === 0
                    anchors.centerIn: parent; width: 210; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter
                    font.pixelSize: 11; color: page.t.faint
                    text: page.demo ? qsTr("No apps here yet. Pick this channel for one on the mixer's Apps tab.")
                        : SoundHub.state === "on" ? qsTr("No apps are playing into this channel right now.")
                        : qsTr("Apps show up here once Lantern Audio's sound devices are on in Settings.")
                }
            }
            // A capture card, a second mic: anything the computer hears.
            Row {
                visible: page.sel > 1; spacing: 8
                Txt { text: qsTr("Also plays an input"); color: page.t.dim; font.pixelSize: 12 }
                Info { name: "inputpick"; text: qsTr("Puts a capture card, a second mic or anything else plugged in as an input on this channel. Up to two channels can have one. If it's a mic and you listen on speakers, mute this channel in your mix, or the speakers can squeal. \"Mute the mic\" only mutes a Beacn mic, so mute this channel to silence another one. Experimental: only tried on a test sound system so far.") }
                Rectangle {
                    objectName: "exp:inputs"
                    width: inTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18); anchors.verticalCenter: parent.verticalCenter
                    Txt { id: inTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 11; color: page.t.accent2 }
                }
            }
            Drop {
                id: inputPick
                objectName: "inputpick"
                visible: page.sel > 1
                width: 240; implicitHeight: 30; size: 12; textColor: page.t.text
                readonly property string now: ({ v: MixState.inputs, n: MixState.inputOf(page.sel) }).n
                readonly property var list: MixState.inputs.list
                readonly property bool lost: now !== "" && !list.some((x) => x.name === now)
                enabled: !page.demo && (SoundHub.state === "on" || now !== "") && (now !== "" || MixState.inputs.picked.filter((p) => !MixState.gone[p.channel]).length < 2)
                opacity: enabled ? 1 : 0.5
                model: [qsTr("No input")].concat(list.map((x) => x.label)).concat(lost ? [qsTr("Your input (unplugged)")] : [])
                function shown() { return now === "" ? 0 : lost ? list.length + 1 : list.findIndex((x) => x.name === now) + 1 }
                currentIndex: shown()
                onActivated: (i) => {
                    if (i <= list.length && !MixState.pickInput(page.sel, i === 0 ? "" : list[i - 1].name)) currentIndex = Qt.binding(shown)
                }
            }
        }

        // Which mixes this channel goes to
        Column {
            x: 610; y: 176; spacing: 6; width: detail.width - 630
            Txt { text: qsTr("Goes to"); color: page.t.dim; font.pixelSize: 12 }
            Txt { visible: page.c.main; width: parent.width; wrapMode: Text.WordWrap; color: page.t.faint; font.pixelSize: 12
                text: qsTr("Main Out isn't sent to a mix itself: it's the sum of what you tick on the Routing page. You hear Your mix on the listening device you pick on the Mixer page.") }
            Repeater {
                model: page.c.main ? 0 : MixState.routes
                Row {
                    id: rr
                    required property int index
                    required property string name
                    required property string about
                    required property string on
                    spacing: 10
                    RouteCell { route: rr.index; chan: page.sel; active: rr.on.charAt(page.sel - 1) === "1"; width: 30; height: 40 }
                    Column {
                        anchors.verticalCenter: parent.verticalCenter
                        Txt { text: rr.name; font.weight: Font.DemiBold }
                        Txt { text: rr.about; font.pixelSize: 11; color: page.t.dim }
                    }
                }
            }
        }
    }

    ChannelExtras {
        id: extras
        objectName: "channelextras"
        x: 260; y: detail.y + detail.height + 16; width: detail.width; chan: page.sel
    }
}

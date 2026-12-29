// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// One mixer channel in detail: its name and colour, both faders, what the
// hardware knob and press do, the apps sending sound to it and which mixes
// it goes to. Everything here is shared with the Mixer and Who hears what.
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
    contentWidth: Math.max(width, 1040); contentHeight: Math.max(height, side.y + side.height + 24, cards.y + cards.height + 24)
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.horizontal: ScrollBar { objectName: "channelpage:hscroll"; policy: page.contentWidth > page.width ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    Txt { x: 24; y: 14; text: qsTr("Channels"); font.pixelSize: 26; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
    Txt { x: 24; y: 50; text: qsTr("Pick a channel to name it, set how loud it is and see what plays there."); font.pixelSize: 14; color: page.t.dim }

    // Channel list
    Panel {
        id: side
        x: 24; y: 88; width: 220; height: MixState.here.length * 58 + 14
        Column {
            x: 8; y: 8; spacing: 2
            Repeater {
                model: MixState.order.filter((i) => !MixState.gone[i])
                Rectangle {
                    id: row
                    required property int modelData
                    readonly property int index: modelData
                    readonly property var ch: MixState.chans.get(modelData)
                    readonly property string name: ch.name
                    readonly property var playing: MixState.appsShown(page.demo)[modelData]
                    readonly property bool on: index === page.sel
                    objectName: "chanrow:" + index
                    width: 204; height: 56; radius: 12
                    color: on ? page.t.accent : rowArea.containsMouse ? page.t.navOn : "transparent"
                    Rectangle { x: 10; anchors.verticalCenter: parent.verticalCenter; width: 5; height: 32; radius: 3; color: row.on ? page.t.onAccent : page.t.chan[row.ch.colorSlot % page.t.chan.length] }
                    Column {
                        x: 26; width: parent.width - x - 10; anchors.verticalCenter: parent.verticalCenter
                        Txt { width: parent.width; elide: Text.ElideRight; text: row.name; font.pixelSize: 15; font.weight: Font.Bold; color: row.on ? page.t.onAccent : page.t.text }
                        Txt { width: parent.width; elide: Text.ElideRight; font.pixelSize: 12; font.weight: Font.DemiBold; color: row.on ? page.t.onAccent : page.t.dim
                            text: row.modelData === 0 ? qsTr("All sound together") : row.playing.length > 0 ? row.playing.join(", ") : row.modelData === 1 ? qsTr("Your voice") : qsTr("No apps yet") }
                    }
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

    component Head: Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 16; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
    component Exp: Rectangle {
        width: expTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18); anchors.verticalCenter: parent.verticalCenter
        Txt { id: expTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 12; color: page.t.accent2 }
    }
    component Card: Panel {
        id: card
        default property alias inside: cardCol.data
        height: cardCol.height + 36
        Column { id: cardCol; x: 20; y: 18; width: card.width - 40; spacing: 12 }
    }
    // One of the channel's two volumes, with its mute.
    component Loud: Column {
        id: loud
        property string which: "you"
        property string words: ""
        readonly property bool yours: which === "you"
        readonly property bool muted: page.c[which + "Muted"] || page.quiet.charAt(0) === "1" // not text
        signal moved(real v)
        signal muteToggled()
        onMoved: (v) => MixState.setLevel(page.sel, which, v)
        onMuteToggled: yours ? MixState.toggleHear(page.sel) : MixState.toggleMute(page.sel, "stream")
        width: parent.width; spacing: 2
        Item {
            width: parent.width; height: 20
            Txt { text: loud.words; font.pixelSize: 14; font.weight: Font.DemiBold }
            Txt { anchors.right: parent.right; text: Math.round(page.c[loud.which] * 100); font.pixelSize: 14; font.weight: Font.Bold }
        }
        Row {
            width: parent.width; spacing: 12
            Bar {
                width: parent.width - hush.width - 12; height: 36; ink: loud.yours ? page.t.accent : page.t.accent2
                value: page.c[loud.which]; opacity: loud.muted ? 0.5 : 1
                Accessible.name: loud.words
                // Kept to the channel's own volume: the two can be linked.
                onMoved: { loud.moved(value); value = Qt.binding(() => page.c[loud.which]) }
            }
            PillButton {
                id: hush
                objectName: loud.objectName + ":mute"
                width: 104; danger: loud.muted; text: loud.muted ? qsTr("Muted") : qsTr("Mute")
                onClicked: loud.muteToggled()
            }
        }
    }

    Item {
        id: cards
        x: side.x + side.width + 14; y: 88; width: page.contentWidth - x - 24
        height: extras.y + extras.height
        readonly property int rightWide: Math.min(420, Math.floor(width * 0.42))
        readonly property int leftWide: width - rightWide - 14

        // The picked channel
        Column {
            id: first
            width: cards.leftWide; spacing: 14
            Card {
                width: parent.width
                Txt { text: qsTr("Name"); color: page.t.dim; font.weight: Font.DemiBold }
                TextField {
                    id: nameField
                    objectName: "channelname"
                    width: Math.min(300, parent.width); height: 40
                    maximumLength: 24
                    font.pixelSize: 15; font.family: Theme.font
                    color: page.t.text
                    selectByMouse: true
                    background: Rectangle { radius: 12; color: page.t.track; border.color: nameField.activeFocus ? page.t.accent : page.t.border }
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
                Row {
                    objectName: "channelcolours"
                    spacing: 9; height: 32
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
                            Accessible.name: qsTr("Color ") + (dot.index + 1) + qsTr(" of ") + page.t.chan.length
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
                Loud { objectName: "chfader:you"; which: "you"; words: qsTr("How loud for you") }
                Loud { objectName: "chfader:stream"; which: "stream"; words: qsTr("How loud for your stream") }
                Toggle { objectName: "chlink"; label: qsTr("Move both together"); checked: page.c.linked; onToggled: (on) => MixState.setLinked(page.sel, on) }
                Txt { visible: page.quiet !== "0000"; width: parent.width; wrapMode: Text.WordWrap; color: page.t.danger; text: MixState.quietText(page.sel) }
                Row {
                    visible: page.sel > 1; spacing: 10
                    PillButton { objectName: "removechannel"; visible: !leak.visible; text: qsTr("Remove this channel"); onClicked: { leak.into = MixState.leaksInto([page.sel]); if (leak.into < 0) MixState.setGone(page.sel, true); else leak.askedFor = page.sel } }
                    Info { name: "removechannel"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Takes the channel off the mixer and out of your computer's sound settings. It goes silent at once, and its apps move to your System channel (or another one, if System is gone), coming up slowly. Its settings are kept: \"Add a channel\" on the Mixer page brings it back. Removing System also turns off using it as your default output. Experimental: only tried on a test sound system so far.") }
                    Exp { objectName: "exp:channels" }
                }
                // Asked first when others would hear its apps then.
                Column {
                    id: leak
                    objectName: "removechannel:leak"
                    property int askedFor: -1
                    property int into: -1
                    visible: askedFor === page.sel && into >= 0; width: parent.width; spacing: 8
                    Txt { width: parent.width; wrapMode: Text.WordWrap; text: leak.visible ? (MixState.leaksElsewhere ? qsTr("In another setup, your stream or voice chat can't hear this channel. Its apps go to %1, which they can hear there. Remove it?") : qsTr("Your stream or voice chat can't hear this channel. Its apps go to %1, which they can hear. Remove it?")).arg(MixState.chans.get(leak.into).name) : "" }
                    Row {
                        spacing: 10
                        PillButton { objectName: "removechannel:stay"; text: qsTr("Leave it"); onClicked: leak.askedFor = -1 }
                        PillButton { objectName: "removechannel:anyway"; text: qsTr("Remove it"); onClicked: { leak.askedFor = -1; MixState.setGone(page.sel, true) } }
                    }
                }
            }
            Card {
                width: parent.width
                Row {
                    spacing: 8
                    Txt { text: qsTr("On a Mix or Mix Create"); font.pixelSize: 16; font.weight: Font.Bold }
                    Info { name: "hardware"; text: MixState.pressHelp; anchors.verticalCenter: parent.verticalCenter }
                }
                Row {
                    width: parent.width; spacing: 12
                    Drop {
                        width: (parent.width - 12) / 2; implicitHeight: 36; size: 13
                        Accessible.name: qsTr("What pressing its knob does")
                        model: page.c.main ? MixState.mainKnob : MixState.knobChoices
                        currentIndex: page.c.knob
                        onActivated: (i) => MixState.chans.setProperty(page.sel, "knob", i)
                    }
                    Drop {
                        width: (parent.width - 12) / 2; implicitHeight: 36; size: 13
                        Accessible.name: qsTr("What the button under it does")
                        model: page.c.main ? MixState.mainPress : MixState.pressChoices
                        currentIndex: page.c.press
                        onActivated: (i) => MixState.chans.setProperty(page.sel, "press", i)
                    }
                }
            }
        }
        Column {
            id: second
            x: cards.leftWide + 14; width: cards.rightWide; spacing: 14
            Card {
                width: parent.width
                Head { text: page.sel === 1 ? qsTr("Your mics") : page.c.main ? qsTr("You hear it on") : qsTr("Apps playing here") }
                Repeater {
                    model: MixState.appsShown(page.demo)[page.sel]
                    Txt { required property var modelData; width: parent.width; elide: Text.ElideRight; text: modelData; font.pixelSize: 14 }
                }
                Txt {
                    visible: MixState.appsShown(page.demo)[page.sel].length === 0
                    width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim
                    text: page.c.main ? qsTr("Pick where you hear everything at the top of the Mixer.") : page.sel === 1 ? qsTr("The mic you talk into. Its own settings are on the Mic page.")
                        : page.demo || SoundHub.state === "on" ? qsTr("No apps play here right now. Pick this channel for one under Apps playing now, on the Mixer.")
                        : qsTr("Apps show up here once Lantern's channels are switched on, on the Mixer.")
                }
            }
            // Which mixes this channel goes to
            Card {
                width: parent.width
                Head { text: qsTr("Who hears it") }
                Txt { visible: page.c.main; width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim
                    text: qsTr("Main Out is all the other channels together, so you choose this for each of them.") }
                Column {
                    visible: !page.c.main; width: parent.width
                    Repeater {
                        model: page.c.main ? 0 : MixState.routes
                        Row {
                            id: rr
                            required property int index
                            required property string on
                            spacing: 10
                            RouteCell { route: rr.index; chan: page.sel; active: rr.on.charAt(page.sel - 1) === "1"; width: 26; height: 34 }
                            Txt { text: MixState.whoNames[rr.index]; font.pixelSize: 14; font.weight: Font.DemiBold; anchors.verticalCenter: parent.verticalCenter }
                        }
                    }
                }
                // Mutes for just one of the mixes other people hear.
                Txt { visible: !page.c.main; text: qsTr("Mute it for now, only for"); color: page.t.dim }
                Row {
                    visible: !page.c.main; spacing: 8
                    Repeater {
                        model: [qsTr("Stream"), qsTr("Chat"), qsTr("Recordings")]
                        Rectangle {
                            id: only
                            required property string modelData
                            required property int index
                            // (Also when everything others hear is muted: a press
                            // then opens just this one, see setOnly.)
                            readonly property bool on: page.quiet.charAt(index + 1) === "1" || page.quiet.charAt(0) === "1" || page.c.streamMuted
                            objectName: "muteonly:" + index
                            width: onlyText.implicitWidth + 24; height: 34; radius: 12
                            color: on ? Qt.alpha(page.t.danger, 0.12) : page.t.navOn; border.color: on ? page.t.danger : page.t.border
                            Txt { id: onlyText; anchors.centerIn: parent; text: only.modelData; font.weight: Font.DemiBold; font.strikeout: only.on; color: only.on ? page.t.danger : page.t.text }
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
            }
            // A capture card, a second mic: anything the computer hears.
            Card {
                visible: page.sel > 1
                width: parent.width
                Row {
                    spacing: 8
                    Txt { text: qsTr("Also plays an input"); font.pixelSize: 16; font.weight: Font.Bold }
                    Info { name: "inputpick"; text: qsTr("Puts a capture card, a second mic or anything else plugged in as an input on this channel. Up to two channels can have one. If it's a mic and you listen on speakers, mute this channel in your mix, or the speakers can squeal. \"Mute the mic\" only mutes the mic you talk into (and every Beacn one), so mute this channel to silence another one. Experimental: only tried on a test sound system so far.") }
                    Exp { objectName: "exp:inputs" }
                }
                Drop {
                    id: inputPick
                    objectName: "inputpick"
                    width: parent.width; implicitHeight: 36; size: 13; textColor: page.t.text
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
        }
        ChannelExtras {
            id: extras
            objectName: "channelextras"
            y: Math.max(first.height, second.height) + 14; width: cards.width; chan: page.sel
        }
    }
}

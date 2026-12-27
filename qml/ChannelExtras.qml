// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A channel's extras on the Channel page: its EQ, noise gate and dipping
// while you talk, or the Stream mix's limiter on Main Out. The settings are
// MixState.fx; src/fx.rs does the rest.
import QtQuick
import QtQuick.Controls
import LanternAudio

Panel {
    id: box
    property int chan: 1
    readonly property var t: Theme.c
    readonly property var f: MixState.fx.ch[chan]
    // The mic's own come from the device itself.
    readonly property bool mic: chan === 1
    readonly property bool main: chan === 0
    // Room for whatever is shown under the title.
    height: Math.max(box.mic ? 0 : 240, (box.main ? limiter.y + limiter.height : box.mic ? micNote.y + micNote.height : chanFx.y + chanFx.height) + 18)

    Column {
        id: head
        x: 20; y: 16; width: box.width - 40; spacing: 4
        Row {
            spacing: 8
            Txt { text: box.main ? qsTr("Stream safety") : qsTr("Channel extras"); font.pixelSize: 16; font.weight: Font.Bold }
            Rectangle {
                objectName: "exp:extras"
                visible: !box.mic
                width: fxTag.width + 16; height: 22; radius: 11; color: Qt.alpha(box.t.accent2, 0.18); anchors.verticalCenter: parent.verticalCenter
                Txt { id: fxTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 12; color: box.t.accent2 }
            }
            Info {
                name: "extras"; anchors.verticalCenter: parent.verticalCenter
                text: box.main ? qsTr("Catches sudden loud sounds before your viewers hear them. It only turns them down, only on the Stream mix, and adds a tiny delay to it. The first time you turn it on, and when Lantern Audio opens or closes after that, the stream's sound can drop out for a moment, so do those before you go live. The tiny delay stays after you turn it off, until the sound devices are turned off in Settings.")
                    : qsTr("These change the channel's sound for you and everyone else who hears it, while Lantern Audio is running (in the tray is fine). A channel using one plays a tiny bit later. They come after the apps and before the faders. The first time you turn one on for a channel, and when Lantern Audio opens or closes after that, its sound can drop out for a moment, so do those before you go live. The tiny delay stays after you turn them off, until the sound devices are turned off in Settings. Removing background noise adds a little more delay of its own, and that part goes sooner, when Lantern Audio opens again.")
            }
        }
        // On its own line, so it wraps in a narrow window.
        Txt { objectName: "expnote:extras"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim; visible: !box.mic; text: qsTr("Only tried on a test sound system so far, so give it a listen before you go live.") }
        Txt {
            visible: !box.mic && SoundHub.state !== "on"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
            text: qsTr("These start working once Lantern Audio's sound devices are on in Settings.")
        }
    }
    Txt {
        id: micNote
        visible: box.mic; x: 20; y: head.y + head.height + 14; width: box.width - 40; wrapMode: Text.WordWrap; color: box.t.dim
        text: qsTr("Your mic's EQ, noise gate and more are on the Mic page. The device itself does them.")
    }

    // Main Out: the limiter.
    Column {
        id: limiter
        visible: box.main; x: 20; y: head.y + head.height + 12; spacing: 14
        Toggle {
            objectName: "fx:limit"
            label: qsTr("Stop sudden loud sounds on the stream")
            checked: MixState.fx.limit
            onToggled: (on) => MixState.setFx(0, "limit", on)
        }
        FxSlider {
            objectName: "fx:limitAt"
            label: qsTr("Loudest allowed"); from: -20; to: -1; value: MixState.fx.limitAt; dim: !MixState.fx.limit
            onMoved: (v) => MixState.setFx(0, "limitAt", v)
        }
    }

    // A channel: the EQ, then the gate and the dipping.
    Item {
        id: chanFx
        visible: !box.main && !box.mic; x: 20; y: head.y + head.height + 8; width: box.width - 40; height: 240
        Row {
            spacing: 10
            Txt { text: "EQ"; color: box.t.dim; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter }
            Drop {
                objectName: "fx:preset"
                width: 190; implicitHeight: 28; size: 12; textColor: box.t.text
                model: MixState.eqPresets.map((p) => p.name).concat([qsTr("Your own")])
                currentIndex: { const p = MixState.eqPresetOf(box.chan); return p < 0 ? MixState.eqPresets.length : p }
                onActivated: (i) => { if (i < MixState.eqPresets.length) MixState.setFx(box.chan, "eq", MixState.eqPresets[i].eq.slice()) }
            }
        }
        Column {
            y: 34; spacing: 2
            Repeater {
                model: MixState.eqLabels.length
                FxSlider {
                    required property int index
                    objectName: "fx:band" + index
                    label: MixState.eqLabels[index]; labelWidth: 60; plus: true
                    from: MixState.eqMin; to: MixState.eqMax; step: 0.5; value: box.f.eq[index]; rest: 0
                    onMoved: (v) => MixState.setBand(box.chan, index, v)
                }
            }
        }
        // The surround output comes and goes with a restart of the sound: the
        // same as in Settings.
        Column {
            objectName: "fx:restart"
            visible: SoundHub.rename_pending && SoundHub.state === "on"
            y: 174; width: 390; spacing: 8
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: box.t.dim
                text: qsTr("This needs a quick restart of your computer's sound.") }
            PillButton { objectName: "fx:restart:now"; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
        }
        Column {
            x: 420; spacing: 8
            Toggle {
                objectName: "fx:clean"
                label: qsTr("Remove background noise"); checked: box.f.clean
                help: qsTr("Takes fans, hiss and keyboard noise out of a voice, like a friend's in a voice chat. Only for channels with just voices: it takes music and game sounds for noise. It plays this channel a little later than the other extras do. That extra bit stays after you turn it off, until Lantern Audio opens again."); helpName: "clean"
                // It takes music for noise: on any channel but Chat, ask first.
                onToggled: (on) => { if (on && box.chan !== 2) askClean.open(); else MixState.setFx(box.chan, "clean", on) }
            }
            Txt { objectName: "fx:cleannote"; width: 300; wrapMode: Text.WordWrap; font.pixelSize: 11; color: box.t.dim; text: qsTr("Only for voices, like a call. Music and videos sound broken with it.") }
            Toggle {
                objectName: "fx:gate"
                label: qsTr("Noise gate"); checked: box.f.gate
                help: qsTr("Silences this channel while there's only quiet noise on it, like a friend's fan between sentences."); helpName: "gate"
                onToggled: (on) => MixState.setFx(box.chan, "gate", on)
            }
            FxSlider {
                objectName: "fx:gateAt"
                label: qsTr("Silence below"); from: -70; to: -20; value: box.f.gateAt; dim: !box.f.gate
                onMoved: (v) => MixState.setFx(box.chan, "gateAt", v)
            }
            Item { width: 1; height: 4 }
            Toggle {
                objectName: "fx:duck"
                label: qsTr("Quieter while you talk"); checked: box.f.duck
                help: qsTr("Turns this channel down while you talk into your Beacn mic, and back up when you stop. Lantern Audio only checks how loud the mic is; nothing is kept or sent. Your desktop may show its microphone sign while this is on."); helpName: "duck"
                onToggled: (on) => MixState.setFx(box.chan, "duck", on)
            }
            FxSlider {
                objectName: "fx:duckBy"
                label: qsTr("Quieter by"); from: 3; to: 30; value: box.f.duckBy; dim: !box.f.duck
                onMoved: (v) => MixState.setFx(box.chan, "duckBy", v)
            }
            Item { width: 1; height: 4 }
            Toggle {
                objectName: "fx:surround"
                label: qsTr("Surround sound for headphones"); checked: MixState.surround && MixState.surroundAt === box.chan
                help: qsTr("For games with 5.1 or 7.1 sound, so you hear where things are in plain headphones. It adds an output called Surround (Lantern Audio), which plays into this channel. Pick it for the game, in the game itself or in your computer's sound settings, and set the game to 7.1. Leave music, videos and stereo games on a normal channel: they gain nothing here. Turning it on or off needs a quick restart of your computer's sound. Your stream hears it the same way."); helpName: "surround"
                onToggled: (on) => MixState.setSurround(box.chan, on)
            }
        }
    }

    Popup {
        id: askClean
        readonly property alias words: askCol
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true; focus: true; padding: 20
        width: Math.min(460, parent ? parent.width - 24 : 460)
        onOpened: leave.forceActiveFocus()
        Overlay.modal: Rectangle { color: Qt.alpha("#000000", 0.5) }
        background: Rectangle { radius: 14; color: box.t.popup; border.color: box.t.accent }
        contentItem: Column {
            id: askCol
            spacing: 14
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 17; font.weight: Font.Bold; text: qsTr("Does music or a game play on %1?").arg(MixState.chans.get(box.chan).name); Accessible.role: Accessible.Heading; Accessible.name: text }
            Txt { width: parent.width; wrapMode: Text.WordWrap; color: box.t.dim; text: qsTr("Then leave this off. It keeps voices and takes out everything else, so music and game sounds would go missing or sound broken. It's for channels where only people talk.") }
            Row {
                spacing: 10
                PillButton { id: leave; objectName: "clean:leave"; primary: true; text: qsTr("Leave it off"); onClicked: askClean.close() }
                PillButton { objectName: "clean:on"; text: qsTr("Only voices here, turn it on"); onClicked: { MixState.setFx(box.chan, "clean", true); askClean.close() } }
            }
        }
    }
    readonly property alias askingClean: askClean
}

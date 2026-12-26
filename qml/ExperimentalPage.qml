// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Everything that still waits for a check on real gear or a real computer,
// in one place: the parts that stand on their own are set here, and the ones
// that belong to a device or a channel have a button that goes to them.
import QtQuick
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    property bool lightsOut: false
    signal lightsOutPicked(bool on)
    signal openPage(int number)
    signal openLight()
    readonly property var t: Theme.c
    contentHeight: col.height + 40; clip: true
    // [name, what it does, page number, name of its button]
    readonly property var places: [
        [qsTr("Channel extras"), qsTr("An EQ, a noise gate, quieter while you talk, surround for headphones and a second input, for each channel. Works with any headphones."), 2, "channel"],
        [qsTr("Tuned to your ears"), qsTr("A short listening test for the headphones plugged into a Beacn Mic or Studio."), 4, "ears"],
        [qsTr("Second port"), qsTr("A second computer, console or phone on a Beacn Studio."), 4, "port"],
        [qsTr("Record channels, instant replay and sound pads"), qsTr("Each channel in its own file, the last few minutes saved, and sounds on a button."), 8, "record"],
        [qsTr("Hear yourself and level lock"), qsTr("Listen to your own mic on any headphones, and stop other apps from changing its level."), 3, "mic"],
        [qsTr("Mix and Mix Create"), qsTr("Their knobs, buttons and screen."), 1, "mix"]
    ]

    Column {
        id: col
        x: 24; y: 14; spacing: 14; width: page.width - 48
        Txt { bottomPadding: -14; text: qsTr("Experimental"); font.pixelSize: 26; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
        Txt {
            objectName: "experimentalabout"
            width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim
            text: qsTr("These work in our tests, but nobody has tried them enough on real gear yet. They may act up. You can use them, leave them off, or tell us how they did with a bug report from Settings.")
        }
        Panel {
            width: parent.width; height: setCol.height + 32
            SetupPanel { id: setCol; objectName: "setups"; x: 20; y: 16; width: Math.min(parent.width - 40, 320) }
        }
        Panel {
            visible: SoundHub.enabled
            width: parent.width; height: sndCol.height + 32
            Column {
                id: sndCol
                x: 20; y: 16; width: parent.width - 40; spacing: 12
                Column {
                    visible: SoundHub.enabled; spacing: 4; width: parent.width
                    Row {
                        spacing: 8
                        Txt { text: qsTr("Sound"); font.pixelSize: 16; font.weight: Font.Bold; anchors.verticalCenter: parent.verticalCenter }
                    }
                    // On its own line, so it wraps in a narrow window.
                    Txt { objectName: "expnote:soundextras"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim; text: qsTr("Only tried on a test sound system so far, so give it a listen before you go live.") }
                }
                Row {
                    visible: SoundHub.enabled; spacing: 10
                    Toggle {
                        objectName: "keepdefaults"
                        // (Left on, it can still be turned off.)
                        enabled: SoundHub.keep_defaults || SoundHub.default_outputs || SoundHub.default_mic; opacity: enabled ? 1 : 0.4
                        label: qsTr("Keep my default sound devices the way I set them")
                        checked: SoundHub.keep_defaults
                        onToggled: (on) => SoundHub.set_keep_defaults_by_user(on)
                    }
                    Txt {
                        objectName: "keepdefaults:idle"
                        visible: SoundHub.keep_defaults && !SoundHub.default_outputs && !SoundHub.default_mic
                        anchors.verticalCenter: parent.verticalCenter; font.pixelSize: 12; color: page.t.dim
                        text: qsTr("(nothing to put back while both are off in Settings)")
                    }
                    Info {
                        name: "keepdefaults"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Some apps and games change your default output or microphone by themselves. With this on, Lantern Audio puts back the ones you turned on in Settings a moment later, whenever it's running. That includes a change you make yourself in your desktop's sound settings, so turn this off first if you want to pick another default for a while. Surround (Lantern Audio), while it's on, is one of Lantern Audio's own, so picking it is left alone. If something keeps changing them straight back, Lantern Audio stops after a few tries and says so in Settings, rather than fight over them.")
                    }
                }
                Row {
                    visible: SoundHub.enabled; spacing: 10
                    Toggle {
                        objectName: "fademutes"
                        label: qsTr("Fade when I mute or unmute a channel")
                        checked: SoundHub.fade
                        onToggled: (on) => SoundHub.set_fade_by_user(on)
                    }
                    Info {
                        name: "fademutes"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("A very short fade instead of a sudden cut. Your mic never fades: muting it is always instant.")
                    }
                }
                Row {
                    visible: SoundHub.enabled; spacing: 10
                    Toggle {
                        objectName: "crossfade"
                        label: qsTr("Crossfade when I switch mixer setups")
                        checked: SoundHub.crossfade
                        onToggled: (on) => SoundHub.set_crossfade_by_user(on)
                    }
                    Info {
                        name: "crossfade"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Your faders glide from one mixer setup to the next in about a second, instead of jumping. What gets quieter goes down first, then what gets louder comes up a little at a time, so nothing is suddenly loud: not in your ears, your stream, voice chat or the recordings. Your mic doesn't glide: it goes on or off for the new setup at once. Anything you change while it glides (a fader, a mute or a tick, by hand, a knob or a shortcut key) stays as you set it. Switching a device profile already brings your headphones up gently.")
                    }
                }
                Row {
                    visible: SoundHub.enabled; spacing: 10
                    Toggle {
                        objectName: "sortapps"
                        label: qsTr("Sort new apps into channels for me")
                        checked: SoundHub.sort_apps
                        onToggled: (on) => SoundHub.set_sort_apps_by_user(on)
                    }
                    Info {
                        name: "sortapps"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Voice chat apps go to Chat, music players to Music, browsers to Browser and Windows games to Game, the first time each one plays sound. Apps you move yourself stay where you put them, and a channel you renamed is left alone. Lantern goes by the app's name, so it won't know every app.")
                    }
                }
            }
        }
        Panel {
            width: parent.width; height: gearCol.height + 32
            Column {
                id: gearCol
                x: 20; y: 16; width: parent.width - 40; spacing: 12
                Txt { text: qsTr("Your Beacn gear"); font.pixelSize: 16; font.weight: Font.Bold }
                // Coming back after the computer sleeps (src/wake.rs). Nothing to
                // set: it's said here because it changes the devices by itself.
                Row {
                    spacing: 8
                    width: parent.width
                    Txt {
                        objectName: "wakenote"
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.min(parent.width - 40, implicitWidth)
                        wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.faint
                        text: qsTr("When your computer wakes from sleep, Lantern Audio puts your profile back on your Beacn gear by itself. Not tried on real gear yet.")
                    }
                    Info {
                        name: "wake"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Some devices forget their settings while a computer sleeps. Lantern Audio puts your profile back on a device that forgot it. If the headphones come back quieter than your profile (you turned them down on the device, say), they stay that way. If they come back at the device's factory volume, or louder than your profile, your profile's volume goes back on. Headphones come back up a little at a time, phantom power asks first, and a Mix gets its screen and lights again. You only hear about it if something couldn't be put back.")
                    }
                }
                // Light rings off at closing (src/lights_out.rs).
                Row {
                    spacing: 8
                    width: parent.width
                    Toggle {
                        objectName: "lightsout"
                        anchors.verticalCenter: parent.verticalCenter
                        label: qsTr("Turn the light ring off when Lantern Audio closes")
                        checked: page.lightsOut
                        onToggled: (on) => page.lightsOutPicked(on)
                    }
                    Info {
                        name: "lightsout"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("For a Beacn Mic or Studio. When you quit Lantern Audio or log out, their light rings go dark. Your profile keeps their brightness, so the lights come back when Lantern Audio starts again. Nothing changes while firmware is being updated or backed up.")
                    }
                }
                PillButton { objectName: "expopen:light"; text: qsTr("Pick the light's color"); onClicked: page.openLight() }
                Txt {
                    objectName: "lightsoutnote"
                    width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.faint
                    text: qsTr("Not tried on real gear yet. If the lights stay on or don't come back, a bug report helps.")
                }
            }
        }
        Panel {
            width: parent.width; height: moreCol.height + 32
            Column {
                id: moreCol
                x: 20; y: 16; width: parent.width - 40; spacing: 14
                Txt { text: qsTr("On other pages"); font.pixelSize: 16; font.weight: Font.Bold }
                Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim; text: qsTr("These belong to a channel or a device, so they stay next to it.") }
                Repeater {
                    model: page.places
                    Item {
                        id: place
                        required property var modelData
                        width: moreCol.width; height: Math.max(words.height, 32)
                        Column {
                            id: words
                            width: parent.width - 110; spacing: 2; anchors.verticalCenter: parent.verticalCenter
                            Txt { width: parent.width; wrapMode: Text.WordWrap; text: place.modelData[0] }
                            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim; text: place.modelData[1] }
                        }
                        PillButton { objectName: "expopen:" + place.modelData[3]; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter
                            text: qsTr("Open"); Accessible.name: qsTr("Open %1").arg(place.modelData[0]); onClicked: page.openPage(place.modelData[2]) }
                    }
                }
            }
        }
    }
}

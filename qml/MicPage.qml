// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Mic page: voice processing (EQ, gate, compressor and the rest) and
// the light ring, for a Beacn Mic or Studio, and the voice part for any
// other mic the person picked. Every control is tied to a
// setting of the device interface by its key, so the same page works for
// pretend devices now and real ones later.
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window
import LanternAudio

Item {
    id: page
    property var devices: []
    // The real mic level from 0 to 1, or -1 when none is being read.
    property real micLevel: -1
    // The page is on screen; a mic test ends when it isn't.
    property bool onScreen: visible
    signal tryDemo()
    signal openDevices()
    readonly property var t: Theme.c
    property int tab: 0
    // Keys mustn't reach a control on the tab just hidden.
    onTabChanged: Qt.callLater(page.dropHiddenFocus)
    function dropHiddenFocus() { if (Window.activeFocusItem !== null && !Window.activeFocusItem.visible) page.forceActiveFocus() }
    // Not Beacn's: no lights and no headphones in it, and the computer does
    // the voice work.
    readonly property bool isOther: DeviceHub.current_kind === "other"
    onIsOtherChanged: if (isOther) tab = 0
    readonly property bool studio: DeviceHub.current_kind === "studio"
    // The Mic's no-driver mode (USB compliance mode), for consoles and
    // phones. Firmware 1.2.0.188 and newer has it.
    readonly property bool hasNoDriver: ({ r: DeviceHub.revision, v: DeviceHub.has("mic.driverless") }).v
    // Waiting for a yes: 1 to turn on, 0 to turn off, -1 none.
    property int askNoDriver: -1
    onVisibleChanged: if (!visible) askNoDriver = -1
    Connections { target: DeviceHub; function onCurrent_idChanged() { page.askNoDriver = -1 } }

    DevicePicker { id: picker; title: qsTr("Mic"); kinds: ["mic", "studio", "other"]; devices: page.devices }

    EmptyState { visible: !picker.ready; pickOther: true; devices: page.devices; anchors.centerIn: parent; onTryDemo: page.tryDemo(); onOpenDevices: page.openDevices() }

    Row {
        visible: picker.ready
        x: 26; y: 66; spacing: 22
        Repeater {
            model: page.isOther ? [qsTr("Voice")] : [qsTr("Voice"), qsTr("Light color")]
            Column {
                id: micTab
                required property var modelData; required property int index
                objectName: "mictab:" + index
                spacing: 4
                activeFocusOnTab: true
                Accessible.role: Accessible.PageTab
                Accessible.name: modelData
                Accessible.selected: page.tab === index
                Accessible.onPressAction: page.tab = index
                Keys.onSpacePressed: page.tab = index
                Keys.onReturnPressed: page.tab = index
                Keys.onEnterPressed: page.tab = index
                Item { width: tabRow.width; height: tabRow.height
                    Row { id: tabRow; spacing: 8
                    // The light's own color, so it's easy to spot.
                    Rectangle { visible: micTab.index === 1; width: 14; height: 14; radius: 7; color: lightRing.rgb(lightRing.s.c1, 1); border.color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
                    Txt { text: micTab.modelData; font.pixelSize: 16; font.weight: Font.DemiBold; color: page.tab === micTab.index ? page.t.accent : page.t.text }
                    }
                    MouseArea { anchors.fill: parent; anchors.margins: -6; cursorShape: Qt.PointingHandCursor; onClicked: page.tab = index }
                    // Keyboard focus ring round the tab and its underline.
                    Rectangle {
                        visible: micTab.activeFocus; anchors.fill: parent; anchors.margins: -5; anchors.bottomMargin: -11; radius: 4
                        color: "transparent"; border.width: 1; border.color: page.t.accent
                    } }
                Rectangle { width: parent.width; height: 2; color: page.tab === index ? page.t.accent : "transparent" }
            }
        }
    }

    // Voice tab
    Flickable {
        id: voice
        visible: picker.ready && page.tab === 0
        x: 0; y: 100; width: parent.width; height: parent.height - 100
        contentWidth: width; contentHeight: voiceFlow.height + 30
        clip: true; boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: voice.contentHeight > voice.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

        Cells {
            id: voiceFlow
            x: 24; width: voice.width - 48
            Section {
                id: micSec
                span: 2
                title: qsTr("How loud you are"); known: qsTr("Mic level"); group: "mic"
                help: qsTr("Input gain is how much sound the mic picks up. To computer is how loud your voice goes to your computer. Hear your mic is how loud you hear your own voice in the mic's headphones.") + (page.isOther ? qsTr(" With a mic that isn't Beacn's, your computer does the work on your voice, so if you hear yourself live, it's a tiny bit late.") : "")
                Column {
                    spacing: 10
                    Row {
                        id: micKnobs
                        spacing: 6
                        Knob { key: "mic.gain" }
                        Knob { key: "mic.output_gain"; label: qsTr("To computer") }
                        // The same setting as on the Headphones page.
                        Knob { visible: !page.isOther; key: "headphones.monitor" }
                    }
                    // (Nothing to hear on a pretend mic, so it makes some up.)
                    PretendVoice { id: made; running: page.onScreen && DeviceHub.current_id.indexOf("demo:") === 0 }
                    VoiceGuide {
                        id: guide
                        objectName: "guide"
                        width: micSec.width - 36
                        // With two mics the meter hears the mixer's one, so
                        // it can't say anything about the other.
                        readonly property string serial: { const d = page.devices.find((d) => d.id === DeviceHub.current_id); return d ? d.serial : "" }
                        readonly property bool heard: ({ o: SoundHub.mic_from, g: SoundHub.mic_gone, a: SoundHub.other_mic, m: MixState.mics, v: MixState.micIsMine(serial) }).v
                        level: made.running ? made.level : heard ? page.micLevel : -1
                        muted: ({ r: DeviceHub.revision, v: DeviceHub.value("mic.mute") === 1 }).v
                    }
                    Toggle { key: "mic.mute"; label: qsTr("Mute the mic"); helpName: "mute"
                        help: qsTr("While this is on, your computer gets only silence from the mic, so no app and none of Lantern's mixes can hear you. If Lantern Audio is closed while it's on, the mic stays muted until it's plugged in again, you log out, or the computer or its sound restarts.") }
                    Row { spacing: 10; Txt { y: 9; text: qsTr("With a key"); color: page.t.dim } KeyPick { action: "mic"; what: qsTr("Mute the mic"); width: micSec.width - 130 } }
                    Column {
                        objectName: "mic:shut"
                        visible: SoundHub.mic_shut && guide.heard && DeviceHub.current_id.indexOf("demo:") !== 0
                        width: micSec.width - 36; spacing: 8
                        Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.danger; text: qsTr("This mic is muted, or turned all the way down, in your computer's own sound settings, so nobody hears you.") }
                        PillButton { objectName: "mic:open"; text: qsTr("Turn it on"); onClicked: SoundHub.open_mic() }
                    }
                    // The mute is made in PipeWire, so without it there's none.
                    Txt {
                        objectName: "mic:mutenote"
                        visible: SoundHub.state === "missing" && DeviceHub.current_id.indexOf("demo:") !== 0
                        width: micSec.width - 36; wrapMode: Text.WordWrap
                        font.pixelSize: 12; color: page.t.danger
                        text: qsTr("Lantern Audio can't mute the mic without PipeWire, so it isn't muted now.")
                    }
                    // Without USB the mute still works (it's PipeWire's), but
                    // not for what doesn't go through PipeWire.
                    Txt {
                        objectName: "mic:usbmutenote"
                        readonly property var dev: page.devices.find((d) => d.id === DeviceHub.current_id)
                        visible: SoundHub.state !== "missing" && !!dev && dev.error !== ""
                        width: micSec.width - 36; wrapMode: Text.WordWrap
                        font.pixelSize: 12; color: page.t.dim
                        text: qsTr("Lantern Audio can't reach this mic over USB right now, so only the mute works here. It silences the mic for every app that gets sound through your desktop's sound system, but an app that records straight from the mic can still hear you, and the mic's own light won't show it.")
                    }
                    Row {
                        spacing: 8
                        Toggle {
                            objectName: "miclevellock"
                            label: qsTr("Keep my mic's level")
                            checked: SoundHub.mic_level_lock
                            onToggled: (on) => SoundHub.set_mic_level_lock_by_user(on)
                        }
                        Info {
                            name: "miclevellock"; anchors.verticalCenter: parent.verticalCenter
                            text: qsTr("Some voice chat apps turn your mic up and down by themselves. While this is on, Lantern Audio puts your mic back to the level it has now in your computer's sound settings, within a few seconds. A mic turned all the way down stays down.")
                        }
                    }
                    Toggle { visible: page.studio; key: "studio.phantom"; label: qsTr("Phantom power (48 V)"); helpName: "phantom"
                        help: qsTr("Power that some microphones need through their cable, mostly condenser mics. Only turn it on if your mic needs it.") }
                }
            }

            Section {
                id: hearSec
                title: qsTr("Hear yourself")
                help: qsTr("Records up to 10 seconds of your mic with its own settings in it (EQ, noise gate and the rest), and plays it back where you choose: this computer's sound, or for example the headphones in your Beacn. Change a setting and record again to compare. If this mic goes through the Mixer, its Mic slider is here too: move it while you listen until you like it. It's the one that sets how loud other people get your mic. Recordings are never saved or sent anywhere, and they're wiped when you leave this page.")
                span: 1
                MicTestPanel { width: hearSec.width - 36; active: page.onScreen && page.tab === 0 && picker.ready; mine: DeviceHub.current_id.indexOf("demo:") === 0 || guide.heard }
            }

            Section {
                id: startSec
                visible: startPanel.points.length > 0
                title: qsTr("Start again")
                help: qsTr("Lantern's suggestion sets the whole voice part of your mic in one press: gain, equalizer, noise gate, noise removal, compressor and effects. It leaves your lights, headphones and mute as they are. Not a factory reset: only Beacn knows what a brand-new mic holds.")
                span: 1
                StartPanel { id: startPanel; width: startSec.width - 36 }
            }

            Section {
                id: eqSec
                help: qsTr("Turns parts of your voice up or down, from deep to bright.")
                title: qsTr("How your voice sounds"); known: qsTr("Equalizer"); group: "eq"
                span: 4
                Column {
                    spacing: 10
                    Row {
                        spacing: 22
                        ViewPick { key: "eq.mode" }
                        EqPresets { which: "voice"
                            help: qsTr("Starting points for different voices. Picking one replaces the EQ below; Undo brings yours back. Change anything you like after.") }
                    }
                    Row {
                        spacing: 10
                        Txt { text: qsTr("Show what's where for"); font.pixelSize: 12; color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
                        Drop {
                            id: voiceKind
                            objectName: "voicekind"
                            width: 150; currentIndex: 2
                            model: [qsTr("Nothing"), qsTr("A low voice"), qsTr("A middle voice"), qsTr("A high voice")]
                            Accessible.name: qsTr("Show what's where for")
                        }
                        Info { text: qsTr("Marks which part of the curve makes a voice sound boomy, nasal, clear and so on. It only helps you find your way and changes nothing. Every voice is a bit different."); name: "voicekind"; anchors.verticalCenter: parent.verticalCenter }
                    }
                    EqEditor { objectName: "voiceeq"; prefix: "eq"; live: page.onScreen && page.tab === 0 && picker.ready; width: eqSec.width - 36; voice: ["", "low", "middle", "high"][voiceKind.currentIndex] || "" }
                }
            }

            Section {
                help: qsTr("Cleans out steady background noise, like a fan or hum, while you talk.")
                title: qsTr("Static and hum"); known: qsTr("Noise removal"); onKey: "suppressor.on"; group: "suppressor"; span: 2
                Row {
                    spacing: 8
                    Knob { key: "suppressor.amount" }
                    Column {
                        visible: !page.isOther
                        spacing: 8; anchors.verticalCenter: parent.verticalCenter
                        Txt { text: qsTr("Style"); font.pixelSize: 12; color: page.t.dim }
                        KeyDrop { key: "suppressor.style"; width: 130 }
                    }
                    Knob { visible: !page.isOther; key: "suppressor.sensitivity" }
                    Knob { visible: !page.isOther; key: "suppressor.adapt" }
                }
            }
            Section {
                help: qsTr("Mutes your mic while you're not talking, so quiet background sounds like a fan or keyboard don't get through.")
                title: qsTr("Keyboard between words"); known: qsTr("Noise gate"); onKey: "gate.on"; group: "gate"; span: 2
                hint: qsTr("Closes the mic when you're not talking")
                Column {
                    spacing: 8
                    ViewPick { key: "gate.mode" }
                    Row { spacing: 4; Knob { key: "gate.threshold" } Knob { key: "gate.ratio" } Knob { key: "gate.attack" } Knob { key: "gate.release" } }
                }
            }
            Section {
                help: qsTr("Evens out your voice, so quiet words are easier to hear and loud ones don't get too loud.")
                title: qsTr("Even out loud and quiet"); known: qsTr("Compressor"); onKey: "compressor.on"; group: "compressor"; span: 2
                Column {
                    spacing: 8
                    ViewPick { key: "compressor.mode" }
                    Row { spacing: 4; Knob { key: "compressor.threshold" } Knob { key: "compressor.ratio" } Knob { key: "compressor.attack" }
                          Knob { key: "compressor.release" } Knob { key: "compressor.makeup" } }
                }
            }
            Section {
                help: qsTr("Softens sharp \"s\" and \"sh\" sounds in your voice.")
                title: qsTr("Sharp S sounds"); known: qsTr("De-esser"); onKey: "deesser.on"; group: "deesser"; span: 1
                Row { Knob { key: "deesser.amount" } }
            }
            Section {
                help: qsTr("Adds a little brightness and clarity to your voice.")
                title: qsTr("Shine"); known: qsTr("Sparkle"); onKey: "exciter.on"; group: "exciter"; span: 1
                Row { spacing: 4; Knob { key: "exciter.amount" } Knob { key: "exciter.freq" } }
            }
            Section {
                help: qsTr("Adds warmth and fullness to the low part of your voice.")
                title: qsTr("Fullness"); known: qsTr("Low boost"); onKey: "bass.on"; group: "bass"; span: 1
                Row {
                    spacing: 8
                    Knob { key: "bass.amount" }
                    Column {
                        visible: ({ r: DeviceHub.revision, v: DeviceHub.has("bass.preset") }).v
                        spacing: 8; anchors.verticalCenter: parent.verticalCenter
                        Txt { text: qsTr("Style"); font.pixelSize: 12; color: page.t.dim }
                        KeyDrop { key: "bass.preset"; width: 110 }
                    }
                }
            }
            Section {
                help: qsTr("Adds extra-deep bass under your voice for a fuller, radio-style sound.")
                title: qsTr("Depth"); known: qsTr("Deep bass"); onKey: "subwoofer.on"; group: "subwoofer"; span: 1
                Row { Knob { key: "subwoofer.amount" } }
            }
            Section {
                id: noDriverSec
                objectName: "section:nodriver"
                visible: page.hasNoDriver && !page.studio
                title: qsTr("Consoles and phones"); experimental: true
                help: qsTr("A games console or a phone can't install Beacn's driver. No-driver mode is meant to let the Mic work with them as a plain USB mic. Lantern Audio never changes this by itself: profiles, Reset and the device check leave it as it is.")
                span: 2
                Column {
                    spacing: 10
                    width: noDriverSec.width - 36
                    Txt {
                        objectName: "nodriver:note"
                        width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim
                        text: qsTr("Not tried on a real Mic yet. If something here doesn't work, a bug report helps.")
                    }
                    Toggle {
                        objectName: "nodriver:switch"
                        label: qsTr("No-driver mode")
                        checked: ({ r: DeviceHub.revision, v: DeviceHub.value("mic.driverless") }).v === 1
                        onToggled: (on) => page.askNoDriver = on ? 1 : 0
                    }
                    // Changing it makes the Mic show up afresh, so it's
                    // asked about first.
                    Panel {
                        objectName: "nodriver:ask"; inset: true
                        visible: page.askNoDriver >= 0
                        width: parent.width; height: noDriverAsk.height + 24
                        Column {
                            id: noDriverAsk
                            x: 12; y: 12; spacing: 10; width: parent.width - 24
                            Txt {
                                width: parent.width; wrapMode: Text.Wrap
                                text: (page.askNoDriver === 1 ? qsTr("Turn no-driver mode on? ") : qsTr("Turn no-driver mode off? "))
                                      + qsTr("The Mic may disconnect for a moment and come back, so anything using it can lose your voice for a few seconds.")
                                      + (page.askNoDriver === 0 ? qsTr(" A console or phone may stop working with the Mic until it's turned back on.") : "")
                            }
                            Row {
                                spacing: 8
                                PillButton {
                                    objectName: "nodriver:yes"; primary: true
                                    text: page.askNoDriver === 1 ? qsTr("Turn it on") : qsTr("Turn it off")
                                    onClicked: { DeviceHub.set_value("mic.driverless", page.askNoDriver); page.askNoDriver = -1 }
                                }
                                PillButton { objectName: "nodriver:no"; text: qsTr("Keep it as it is"); onClicked: page.askNoDriver = -1 }
                            }
                        }
                    }
                }
            }
        }
    }

    // Lighting tab
    Flickable {
        id: lighting
        visible: picker.ready && page.tab === 1
        x: 0; y: 100; width: parent.width; height: parent.height - 100
        contentWidth: width; contentHeight: lightSec.height + 30
        clip: true; boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: lighting.contentHeight > lighting.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

        Section {
            id: lightSec
            x: 24; title: qsTr("Light ring"); group: "light"
            width: page.width - 48; height: implicitHeight
            Column {
                spacing: 18
                Row {
                    spacing: 30
                    LightRing { id: lightRing; level: page.micLevel >= 0 ? page.micLevel : 0.6; live: page.micLevel >= 0 }
                    Column {
                        spacing: 12
                        Row {
                            spacing: 16
                            Column { spacing: 6
                                Txt { text: qsTr("Light style"); font.pixelSize: 12; color: page.t.dim }
                                KeyDrop { key: "light.mode"; width: 210 } }
                            Column { spacing: 6; visible: lightRing.byVoice
                                Txt { text: qsTr("Level from"); font.pixelSize: 12; color: page.t.dim }
                                KeyDrop { key: "light.meter_source"; width: 140 } }
                        }
                        Txt { objectName: "light:about"; width: 420; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim; text: lightRing.about }
                        Txt { visible: lightRing.usesColours; text: qsTr("Main color"); font.pixelSize: 12; color: page.t.dim }
                        Swatches { visible: lightRing.usesColours; key: "light.color1" }
                        Txt { visible: lightRing.usesColours && lightRing.s.mode !== "Solid"; text: qsTr("Second color"); font.pixelSize: 12; color: page.t.dim }
                        Swatches { visible: lightRing.usesColours && lightRing.s.mode !== "Solid"; key: "light.color2" }
                        Txt {
                            objectName: "light:same"
                            visible: lightRing.sameColours
                            width: 420; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.danger
                            text: qsTr("Both colors are the same, so this style looks like one plain color. Pick two different ones.")
                        }
                        Row { spacing: 4; Knob { key: "light.brightness" } Knob { visible: lightRing.usesSpeed; key: "light.speed" } Knob { visible: lightRing.byVoice; key: "light.meter_sensitivity"; label: qsTr("Level sensitivity") } }
                        Row {
                            spacing: 16
                            Column { spacing: 6
                                Txt { text: qsTr("When muted"); font.pixelSize: 12; color: page.t.dim }
                                KeyDrop { key: "light.mute_mode"; width: 160 } }
                            Column { spacing: 6
                                Txt { text: qsTr("When the computer sleeps"); font.pixelSize: 12; color: page.t.dim }
                                KeyDrop { key: "light.sleep_mode"; width: 160 } }
                        }
                        Txt { text: qsTr("Mute color"); font.pixelSize: 12; color: page.t.dim }
                        Swatches { key: "light.mute_color" }
                        Knob { key: "light.sleep_brightness"; label: qsTr("Sleep brightness") }
                    }
                }
                Column {
                    visible: lightRing.modes.length === 8   // a Mic; nobody has seen a Studio do this
                    spacing: 6
                    Toggle { objectName: "miclights"; label: qsTr("Keep the lights on"); checked: SoundHub.mic_lights; onToggled: (on) => SoundHub.set_mic_lights_by_user(on) }
                    Txt { width: 700; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim
                        text: qsTr("Your mic turns its lights off a few minutes after the last app stops using it. With this on, Lantern Audio keeps listening while it's open, so your computer shows the mic as in use. Nothing is recorded, kept or sent.") }
                }
            }
        }
    }
}

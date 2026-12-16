// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Mic page: voice processing (EQ, gate, compressor and the rest) and
// the light ring, for a Beacn Mic or Studio. Every control is tied to a
// setting of the device interface by its key, so the same page works for
// pretend devices now and real ones later.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Item {
    id: page
    property var devices: []
    signal tryDemo()
    readonly property var t: Theme.c
    property int tab: 0
    readonly property bool studio: DeviceHub.current_kind === "studio"

    DevicePicker { id: picker; title: "Mic"; kinds: ["mic", "studio"]; devices: page.devices }

    EmptyState { visible: !picker.ready; anchors.centerIn: parent; onTryDemo: page.tryDemo() }

    Row {
        visible: picker.ready
        x: 26; y: 66; spacing: 22
        Repeater {
            model: ["Voice", "Lighting"]
            Column {
                required property var modelData; required property int index
                objectName: "mictab:" + index
                spacing: 4
                Txt { text: modelData; font.pixelSize: 14; font.weight: Font.DemiBold; caps: true; color: page.tab === index ? page.t.accent : page.t.dim
                    MouseArea { anchors.fill: parent; anchors.margins: -6; cursorShape: Qt.PointingHandCursor; onClicked: page.tab = index } }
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

        Flow {
            id: voiceFlow
            x: 24; width: voice.width - 48; spacing: 14

            Section {
                title: "Mic"; group: "mic"
                width: 300; height: implicitHeight
                Column {
                    spacing: 10
                    Row {
                        spacing: 6
                        Knob { key: "mic.gain" }
                        Column {
                            spacing: 8; anchors.verticalCenter: parent.verticalCenter
                            Txt { text: "Voice preset"; font.pixelSize: 11; color: page.t.dim }
                            KeyDrop { key: "mic.preset"; width: 170 }
                        }
                    }
                    Toggle { key: "mic.mute"; label: "Mute the mic" }
                    Column {
                        visible: page.studio; spacing: 8
                        Txt { text: "Studio input"; font.pixelSize: 11; color: page.t.dim }
                        KeyDrop { key: "studio.input"; width: 220 }
                        Toggle { key: "studio.phantom"; label: "Phantom power (48 V)" }
                    }
                }
            }

            Section {
                id: eqSec
                title: "Equaliser"; onKey: "eq.on"; group: "eq"
                width: Math.min(voiceFlow.width, 720); height: implicitHeight
                readonly property string bandKey: "eq.band" + eqGraph.picked + "."
                Column {
                    spacing: 12
                    EqGraph { id: eqGraph; width: eqSec.width - 28; height: 230 }
                    Row {
                        spacing: 14
                        Column {
                            spacing: 8; anchors.verticalCenter: parent.verticalCenter
                            Txt { text: "Band " + eqGraph.picked; font.weight: Font.DemiBold }
                            Toggle { key: eqSec.bandKey + "on"; label: "On" }
                        }
                        Column {
                            spacing: 8; anchors.verticalCenter: parent.verticalCenter
                            Txt { text: "Shape"; font.pixelSize: 11; color: page.t.dim }
                            KeyDrop { key: eqSec.bandKey + "type"; width: 140 }
                        }
                        Knob { key: eqSec.bandKey + "freq" }
                        // Cuts and notches have no gain of their own.
                        Knob { key: eqSec.bandKey + "gain"; active: eqGraph.values[eqGraph.picked - 1].type < 3 }
                        Knob { key: eqSec.bandKey + "q" }
                    }
                }
            }

            Section {
                title: "Noise gate"; onKey: "gate.on"; group: "gate"; width: implicitWidth; height: implicitHeight
                hint: "Closes the mic when you're not talking"
                Row { spacing: 4; Knob { key: "gate.threshold" } Knob { key: "gate.ratio" } Knob { key: "gate.attack" } Knob { key: "gate.release" } }
            }
            Section {
                title: "Compressor"; onKey: "compressor.on"; group: "compressor"; width: implicitWidth; height: implicitHeight
                Row { spacing: 4; Knob { key: "compressor.threshold" } Knob { key: "compressor.ratio" } Knob { key: "compressor.attack" }
                      Knob { key: "compressor.release" } Knob { key: "compressor.makeup" } }
            }
            Section {
                title: "De-esser"; onKey: "deesser.on"; group: "deesser"; width: implicitWidth; height: implicitHeight
                Row { Knob { key: "deesser.amount" } }
            }
            Section {
                title: "Sparkle"; onKey: "exciter.on"; group: "exciter"; width: implicitWidth; height: implicitHeight
                Row { spacing: 4; Knob { key: "exciter.amount" } Knob { key: "exciter.freq" } }
            }
            Section {
                title: "Low boost"; onKey: "bass.on"; group: "bass"; width: implicitWidth; height: implicitHeight
                Row { Knob { key: "bass.amount" } }
            }
            Section {
                title: "Noise removal"; onKey: "suppressor.on"; group: "suppressor"; width: implicitWidth; height: implicitHeight
                Row {
                    spacing: 8
                    Knob { key: "suppressor.amount" }
                    Column {
                        spacing: 8; anchors.verticalCenter: parent.verticalCenter
                        Txt { text: "Style"; font.pixelSize: 11; color: page.t.dim }
                        KeyDrop { key: "suppressor.style"; width: 130 }
                    }
                }
            }
            Section {
                title: "Limiter"; onKey: "limiter.on"; group: "limiter"; width: implicitWidth; height: implicitHeight
                Row { Knob { key: "limiter.threshold" } }
            }
        }
    }

    // Lighting tab
    Flickable {
        id: lighting
        visible: picker.ready && page.tab === 1
        x: 0; y: 100; width: parent.width; height: parent.height - 100
        contentWidth: width; contentHeight: 560
        clip: true; boundsBehavior: Flickable.StopAtBounds

        Section {
            id: lightSec
            x: 24; title: "Light ring"; group: "light"
            width: Math.min(page.width - 48, 900); height: implicitHeight
            Row {
                spacing: 30
                LightRing { level: 0.6 }
                Column {
                    spacing: 12
                    Row {
                        spacing: 16
                        Column { spacing: 6
                            Txt { text: "Light style"; font.pixelSize: 11; color: page.t.dim }
                            KeyDrop { key: "light.mode"; width: 200 } }
                        Column { spacing: 6
                            Txt { text: "When muted"; font.pixelSize: 11; color: page.t.dim }
                            KeyDrop { key: "light.mute"; width: 160 } }
                    }
                    Txt { text: "Main colour"; font.pixelSize: 11; color: page.t.dim }
                    Swatches { key: "light.color1" }
                    Txt { text: "Second colour"; font.pixelSize: 11; color: page.t.dim }
                    Swatches { key: "light.color2" }
                    Row { spacing: 4; Knob { key: "light.brightness" } Knob { key: "light.speed" } }
                    Toggle { key: "light.meter"; label: "Show your level on the ring" }
                }
            }
        }
    }
}

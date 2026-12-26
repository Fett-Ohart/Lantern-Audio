// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// How everything sounds where the person listens, in the Advanced view: the
// same one choice as on Simple's Sound page (qml/easy/EasyHear.qml).
import QtQuick
import LanternAudio

Panel {
    id: panel
    objectName: "hearpanel"
    property bool demo: false
    implicitHeight: body.height + 32; height: implicitHeight
    Column {
        id: body
        x: 20; y: 16; width: parent.width - 40; spacing: 10
        Row {
            spacing: 10
            Txt { text: qsTr("How everything sounds"); font.pixelSize: 16; font.weight: Font.Bold; anchors.verticalCenter: parent.verticalCenter
                Accessible.role: Accessible.Heading; Accessible.name: text }
            Info { name: "hear"; anchors.verticalCenter: parent.verticalCenter
                text: qsTr("One choice for all you hear, on any headphones or speakers. Only you hear it: your stream, voice chat and recordings stay as they are. It never makes things louder, and it works while Lantern Audio is running.") }
        }
        Flow {
            width: parent.width; spacing: 16
            Drop {
                objectName: "hear:sound"; width: 200; implicitHeight: 32; size: 13
                Accessible.name: qsTr("How everything sounds")
                model: MixState.sounds.map((s) => s.name)
                currentIndex: MixState.soundAt
                onActivated: (i) => MixState.pickSound(i)
            }
            Row {
                visible: MixState.soundAt > 0; spacing: 10; height: 32
                Txt { id: weak; text: qsTr("How much"); color: panel.t.dim; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter }
                Bar { objectName: "hear:strength"; width: 180; value: SoundHub.hear_strength; stepSize: 0.05; enabled: SoundHub.hear_on; opacity: enabled ? 1 : 0.4; anchors.verticalCenter: parent.verticalCenter
                    Accessible.name: qsTr("How much of it"); onMoved: MixState.setSound(value, SoundHub.hear_on) }
                Txt { text: Math.round(SoundHub.hear_strength * 100) + "%"; width: 38; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter }
            }
            Toggle { objectName: "hear:on"; visible: MixState.soundAt > 0; height: 32; label: qsTr("On (switch it to compare)"); checked: SoundHub.hear_on; onToggled: (on) => MixState.setSound(SoundHub.hear_strength, on) }
        }
        Txt { objectName: "hear:about"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: panel.t.dim; text: MixState.soundNote }
        Txt { objectName: "hear:off"; visible: !panel.demo && MixState.soundAt > 0 && SoundHub.state !== "on"; width: parent.width; wrapMode: Text.WordWrap
            text: qsTr("It starts once Lantern's channels are on: turn them on at the top of the Mixer page.") }
        Txt { visible: MixState.twoEqs; width: parent.width; wrapMode: Text.WordWrap; text: qsTr("Your Beacn device also changes the sound of the headphones plugged into it, so you hear both together.") }
        PillButton { objectName: "hear:onlythis"; visible: MixState.twoEqs; text: qsTr("Use only this one"); onClicked: MixState.deviceEqOff() }
        PillButton { objectName: "hear:restart"; visible: MixState.soundWaits; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
    }
}

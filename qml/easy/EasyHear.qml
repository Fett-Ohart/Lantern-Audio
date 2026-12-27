// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// How everything sounds where the person listens: one plain choice, how much
// of it, and a switch to compare. On Simple's Sound page.
import QtQuick
import LanternAudio

Column {
    id: hear
    property bool roomy: true
    spacing: Look.px(8)
    Flow {
        id: line
        width: parent.width; spacing: Look.px(24)
        Column {
            id: choice
            width: hear.roomy ? Math.min(Look.px(400), parent.width / 2) : parent.width; spacing: Look.px(6)
            EasyText { text: qsTr("How it sounds"); size: 14; font.weight: Font.DemiBold; color: Look.c.dim }
            Flow {
                width: parent.width; spacing: Look.px(10)
                EasyDrop {
                    objectName: "easy:sound"
                    width: Math.min(parent.width, Look.px(240)); icon: "sound"
                    Accessible.name: qsTr("How it sounds")
                    model: MixState.sounds.map((s) => s.name)
                    currentIndex: MixState.soundAt
                    onActivated: (i) => MixState.pickSound(i)
                }
                EasySwitch { objectName: "easy:soundon"; visible: MixState.soundAt > 0; height: Look.px(44); text: qsTr("On"); checked: SoundHub.hear_on
                    Accessible.description: qsTr("Switch it off and on to compare"); onToggled: (on) => MixState.setSound(SoundHub.hear_strength, on) }
            }
        }
        Column {
            visible: MixState.soundAt > 0
            width: hear.roomy ? parent.width - choice.width - parent.spacing : parent.width; spacing: Look.px(8)
            Item {
                width: parent.width; height: much.height
                EasyText { id: much; text: qsTr("How much of it"); strong: true }
                EasyText { text: Math.round(SoundHub.hear_strength * 100); strong: true; anchors.right: parent.right }
            }
            EasySlider { objectName: "easy:soundmuch"; width: parent.width; says: qsTr("How much of it"); value: SoundHub.hear_strength; off: !SoundHub.hear_on; step: 0.05; onMoved: (v) => MixState.setSound(v, true) }
        }
    }
    EasyText { objectName: "easy:soundnote"; width: parent.width; wrapMode: Text.WordWrap; size: 13; color: Look.c.dim; text: MixState.soundNote }
    EasyText { visible: MixState.twoEqs; width: parent.width; wrapMode: Text.WordWrap; strong: true; text: qsTr("Your Beacn device also changes the sound of the headphones plugged into it, so you hear both together.") }
    EasyButton { objectName: "easy:onlythis"; visible: MixState.twoEqs; text: qsTr("Use only this one"); onClicked: MixState.deviceEqOff() }
    EasyButton { objectName: "easy:soundrestart"; kind: "main"; visible: MixState.soundWaits; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
}

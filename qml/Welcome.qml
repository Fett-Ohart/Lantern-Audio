// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A short look round the app, the first time it opens (and again from
// Settings). A small card in the corner turns the pages itself; everything
// behind it keeps working, and nothing is switched on or changed.
import QtQuick
import LanternAudio

Rectangle {
    id: tour
    property int step: 0
    readonly property var t: Theme.c
    // Turn to this page; `place` is a part of it to bring into view.
    signal turnTo(int page, string place)
    signal finished()

    readonly property var steps: [
        { page: 0, place: "", title: qsTr("Welcome to Lantern Audio"),
          text: qsTr("Here's a quick look around, in six short steps. You can use the app while this is open, and nothing changes unless you change it.") },
        { page: 1, place: "", title: qsTr("Your Beacn gear"),
          text: qsTr("Plug in your Beacn gear and it shows up here by itself. If your computer keeps it locked, a button here asks to allow it. No gear yet? Demo mode in Settings lets you try everything with pretend devices.") },
        { page: 6, place: "sound", title: qsTr("Add the channels"),
          text: qsTr("Chat, Music, Game and the others can join your computer's sound settings, so each app gets its own fader. Turn on the first switch here when you're ready. Your sound stops for a second or two while they're added.") },
        { page: 5, place: "", title: qsTr("Choose who hears what"),
          text: qsTr("Each mix has its own list of channels. You could hear your music while your voice chat doesn't. To move an app to another channel, use the Apps tab on the Mixer page.") },
        { page: 3, place: "", title: qsTr("Your mic"),
          text: qsTr("Set how loud and how clear your voice is here. The page next to it does the same for your headphones. The small (?) signs say what each setting does.") },
        { page: 7, place: "", title: qsTr("Got a second PC?"),
          text: qsTr("Lantern Link sends sound between your own PCs, with no extra cables. That's the whole tour. You'll find it again at the bottom of Settings.") }
    ]
    readonly property var now: steps[step]
    onStepChanged: if (visible) turnTo(steps[step].page, steps[step].place)
    onVisibleChanged: if (visible) { step = 0; turnTo(steps[0].page, "") }

    width: 400; height: col.height + 32; radius: Math.min(t.radius, 14)
    color: t.bg; border.color: t.accent
    Accessible.role: Accessible.Dialog
    Accessible.name: now.title
    Accessible.description: now.text
    // Clicks on the card stay on the card.
    MouseArea { anchors.fill: parent; hoverEnabled: true }

    Column {
        id: col
        x: 18; y: 16; width: parent.width - 36; spacing: 10
        Txt { objectName: "tour:title"; width: parent.width; wrapMode: Text.WordWrap; text: tour.now.title; font.pixelSize: 16; font.weight: Font.Bold }
        Txt { objectName: "tour:text"; width: parent.width; wrapMode: Text.WordWrap; text: tour.now.text; font.pixelSize: 12; color: tour.t.dim }
        Item {
            width: parent.width; height: 36
            Row {
                anchors.verticalCenter: parent.verticalCenter; spacing: 6
                Accessible.role: Accessible.StaticText
                Accessible.name: qsTr("Step ") + (tour.step + 1) + qsTr(" of ") + tour.steps.length
                Repeater {
                    model: tour.steps.length
                    Rectangle {
                        required property int index
                        width: 7; height: 7; radius: 4
                        color: index === tour.step ? tour.t.accent : tour.t.faint
                    }
                }
            }
            Row {
                anchors.right: parent.right; spacing: 8
                PillButton { objectName: "tour:skip"; visible: tour.step === 0; text: qsTr("Skip"); onClicked: tour.finished() }
                PillButton { objectName: "tour:back"; visible: tour.step > 0; text: qsTr("Back"); onClicked: tour.step -= 1 }
                PillButton {
                    objectName: "tour:next"; primary: true
                    readonly property bool last: tour.step === tour.steps.length - 1
                    text: last ? qsTr("Done") : qsTr("Next")
                    onClicked: if (last) tour.finished(); else tour.step += 1
                }
            }
        }
    }
}

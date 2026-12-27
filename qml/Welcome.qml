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
    property bool simple: false        // which view it shows round in
    // Turn to this page; `place` is a part of it to bring into view.
    signal turnTo(int page, string place)
    signal finished()

    readonly property var steps: simple ? easySteps : allSteps
    // Another view picked on the way: start again there. (But the last step
    // says to press Advanced, so that ends it.)
    onSimpleChanged: if (visible) { if (!simple && step === easySteps.length - 1) finished(); else { step = 0; turnTo(steps[0].page, "") } }
    readonly property var easySteps: [
        { page: 0, place: "", title: qsTr("Welcome to Lantern"),
          text: qsTr("Every lantern is a kind of sound: music, games, your friends. Slide it up or down to make that louder or quieter. Under it you see which apps play there.") },
        { page: 0, place: "", title: qsTr("Who hears it"),
          text: qsTr("You and Stream say who hears a lantern. Press one to turn it on or off. Your friends in voice chat normally hear just your mic.") },
        { page: 1, place: "", title: qsTr("Your mic"),
          text: qsTr("Does something about your voice bother you? Press what it is, move the one slider that helps, and listen to yourself.") },
        { page: 2, place: "", title: qsTr("Got a second PC?"),
          text: qsTr("Your PCs can share sound, their screens and files here, with no extra cables.") },
        { page: 0, place: "", title: qsTr("Want every knob?"),
          text: qsTr("Press Advanced at the top to see everything, and Simple to come back here. Your settings stay the same. That's all! You'll find this tour again in Settings.") }
    ]
    readonly property var allSteps: [
        { page: 0, place: "", title: qsTr("Welcome to Lantern Audio"),
          text: qsTr("Here's a quick look around, in six short steps. You can use the app while this is open, and nothing changes unless you change it.") },
        { page: 1, place: "", title: qsTr("Your Beacn gear"),
          text: qsTr("Plug in your Beacn gear and it shows up here by itself. If your computer keeps it locked, a button here asks to allow it. No gear yet? Demo mode in Settings lets you try everything with pretend devices.") },
        { page: 6, place: "sound", title: qsTr("Add the channels"),
          text: qsTr("System, Game and any channel you add can join your computer's sound settings, so each app gets its own fader. Turn on the switch under Sound here when you're ready. Your sound stops for a second or two while they're added.") },
        { page: 5, place: "", title: qsTr("Choose who hears what"),
          text: qsTr("Each mix has its own list of channels. You could hear your music while your voice chat doesn't. To move an app to another channel, use the list of apps on the Mixer page.") },
        { page: 3, place: "", title: qsTr("Your mic"),
          text: qsTr("Set how loud and how clear your voice is here. The page next to it does the same for your headphones. The small (?) signs say what each setting does.") },
        { page: 7, place: "", title: qsTr("Got a second PC?"),
          text: qsTr("Lantern Link shares sound, your screen and files between your own PCs, with no extra cables. That's the whole tour. You'll find it again in Settings.") }
    ]
    readonly property var now: steps[step]
    onStepChanged: if (visible) turnTo(steps[step].page, steps[step].place)
    onVisibleChanged: if (visible) { step = 0; turnTo(steps[0].page, "") }

    width: Look.px(400); height: col.height + 32; radius: Look.px(16)
    color: Look.c.panel; border.width: 2; border.color: Look.c.accent
    Accessible.role: Accessible.Dialog
    Accessible.name: now.title
    Accessible.description: now.text
    // Clicks on the card stay on the card.
    MouseArea { anchors.fill: parent; hoverEnabled: true }

    Column {
        id: col
        x: 18; y: 16; width: parent.width - 36; spacing: 10
        EasyText { objectName: "tour:title"; width: parent.width; wrapMode: Text.WordWrap; text: tour.now.title; size: 17; font.weight: Font.ExtraBold }
        EasyText { objectName: "tour:text"; width: parent.width; wrapMode: Text.WordWrap; text: tour.now.text; size: 14 }
        Item {
            width: parent.width; height: Look.px(40)
            Row {
                anchors.verticalCenter: parent.verticalCenter; spacing: 6
                Accessible.role: Accessible.StaticText
                Accessible.name: qsTr("Step ") + (tour.step + 1) + qsTr(" of ") + tour.steps.length
                Repeater {
                    model: tour.steps.length
                    Rectangle {
                        required property int index
                        width: 7; height: 7; radius: 4
                        color: index === tour.step ? Look.c.accent : Look.c.line
                    }
                }
            }
            Row {
                anchors.right: parent.right; spacing: 8
                EasyButton { objectName: "tour:skip"; visible: tour.step === 0; text: qsTr("Skip"); onClicked: tour.finished() }
                EasyButton { objectName: "tour:back"; visible: tour.step > 0; text: qsTr("Back"); onClicked: tour.step -= 1 }
                EasyButton {
                    objectName: "tour:next"; kind: "main"
                    readonly property bool last: tour.step === tour.steps.length - 1
                    text: last ? qsTr("Done") : qsTr("Next")
                    onClicked: if (last) tour.finished(); else tour.step += 1
                }
            }
        }
    }
}

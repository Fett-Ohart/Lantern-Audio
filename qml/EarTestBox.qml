// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The ear tuning window: getting ready, a check that the room is quiet, an
// example, the listening test itself, and the results. The test is
// src/ear_tuning.rs; this window only shows it and passes on the presses.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Popup {
    id: box
    objectName: "eartest"
    readonly property var t: Theme.c
    // "fit", "room", "how", "run", "done" or "view" (a saved result).
    property string step: "fit"
    property bool pretend: false
    // The real mic level from 0 to 1, or -1 when none is being read.
    property real micLevel: -1
    readonly property bool listening: opened && step === "room"
    property string usedOn: ""             // the device Lantern set up for the test
    property var shown: [[], []]           // the chart: how each pitch compares, per ear
    property string shownName: ""
    readonly property alias pages: stack   // for the self-test
    readonly property alias nameField: nameInput

    anchors.centerIn: parent
    width: Math.min(560, parent ? parent.width - 40 : 560); padding: 22
    modal: true; focus: true
    // A click beside the window mustn't end a test half-way.
    closePolicy: Popup.CloseOnEscape
    background: Rectangle { radius: Math.min(box.t.radius, 14); color: box.t.light ? box.t.bg : box.t.bg2; border.color: box.t.border }

    function begin() { step = "fit"; listenAgain(); open() }
    function view(saved) {
        shown = JSON.parse(EarTest.compare(JSON.stringify(saved.ears)))
        shownName = saved.name; step = "view"; open()
    }
    // Both ears need their own sound, as loud as each other, and the
    // person's own mic in the headphones would drown the beeps. DeviceHub
    // remembers how it was; the profile keeps it too, so an unplugged device
    // gets it back when it's plugged in again.
    function prepare() { usedOn = DeviceHub.current_id; DeviceHub.lend_for_test() }
    function putBack() { if (usedOn !== "") { DeviceHub.end_test(usedOn); usedOn = "" } }
    // No beep before the device has really taken all of that ("example" or
    // "start" waits here until then).
    property string waitsFor: ""
    function example() { prepare(); waitsFor = "example"; whenReady() }
    function start() { prepare(); waitsFor = "start"; whenReady() }
    function whenReady() {
        var ready = waitsFor === "" ? -1 : DeviceHub.test_ready()
        if (ready < 0) return
        var what = waitsFor
        waitsFor = ""
        if (ready === 0) { putBack(); EarTest.not_set_up(); return }
        var output = SoundHub.beacn_output(DeviceHub.current_serial())
        if (what === "example") EarTest.example(output, DeviceHub.ear_eq(), pretend)
        else if (EarTest.start(output, DeviceHub.ear_eq(), pretend)) { step = "run"; heardButton.forceActiveFocus() }
    }
    Timer { interval: 50; repeat: true; running: box.opened && box.waitsFor !== ""; onTriggered: box.whenReady() }
    function finish() {
        putBack()
        shown = JSON.parse(EarTest.compare(EarTest.results()))
        nameInput.text = qsTr("My ears"); nameError.text = ""
        step = "done"
        nameInput.forceActiveFocus(); nameInput.selectAll()
    }
    function save() {
        nameError.text = DeviceHub.save_tuning(nameInput.text, EarTest.results())
        if (nameError.text === "") close()
    }
    onClosed: { waitsFor = ""; EarTest.stop(); putBack() }
    Connections { target: Qt.application; function onAboutToQuit() { box.close() } }
    Connections {
        target: DeviceHub
        function onCurrent_idChanged() { if (box.opened) box.close() }
    }
    Connections { target: EarTest; function onStateChanged() { if (box.opened && EarTest.state === "done" && box.step === "run") box.finish() } }
    Timer { interval: 50; repeat: true; running: box.opened && (EarTest.state === "running" || box.step === "how"); onTriggered: EarTest.tick() }

    // The room check: the loudest the mic hears over four seconds.
    property real roomPeak: 0
    property int roomTicks: 0
    property int roomWaited: 0             // tenths of a second without the mic's level
    readonly property int roomLength: 40
    // The noise gate and noise removal hide what the room sounds like.
    readonly property bool roomHidden: ({ r: DeviceHub.revision, v: DeviceHub.value("gate.on") === 1 || DeviceHub.value("suppressor.on") === 1 || DeviceHub.value("mic.mute") === 1 }).v
    readonly property string roomSays: roomHidden ? "" : roomTicks < roomLength ? qsTr("Listening to your room…")
        : roomPeak <= 0 ? qsTr("Lantern Audio couldn't hear your mic, so listen for yourself: is it quiet?")
        : roomPeak < 0.15 ? qsTr("Your room is quiet. Good to go.")
        : roomPeak < 0.3 ? qsTr("There's a little noise. It'll work, but quieter is better.")
        : qsTr("Your room is noisy now. Soft beeps will be hard to hear, so try again when it's quieter.")
    Timer { interval: 100; repeat: true; running: box.listening && !box.roomHidden && box.roomTicks < box.roomLength
        onTriggered: box.roomTick() }
    function listenAgain() { roomPeak = 0; roomTicks = 0; roomWaited = 0 }
    // Only time the mic was really heard counts, so a meter still finding
    // the mic never makes the room seem quiet. After ten seconds of that,
    // it says it couldn't hear.
    function roomTick() {
        if (micLevel < 0 && !pretend) {
            roomWaited += 1
            if (roomWaited >= 100) { roomPeak = 0; roomTicks = roomLength }
            return
        }
        roomTicks += 1
        if (roomTicks > 8) roomPeak = Math.max(roomPeak, micLevel)
    }

    component Words: Txt { width: stack.width; wrapMode: Text.WordWrap; font.pixelSize: 13; color: box.t.dim; lineHeight: 1.15 }
    component Buttons: Row { spacing: 8; anchors.right: parent.right }

    contentItem: Column {
        id: stack
        spacing: 14
        Txt {
            objectName: "eartest:title"
            width: stack.width; font.pixelSize: 18; font.weight: Font.DemiBold; elide: Text.ElideRight
            text: ({ fit: qsTr("Get comfortable"), room: qsTr("Is it quiet?"), how: qsTr("What to listen for"), run: qsTr("Press when you hear a beep"), done: qsTr("Your results"), view: box.shownName })[box.step]
        }

        // 1. Getting ready
        Words { visible: box.step === "fit"; text: qsTr("Put your headphones on the way you usually wear them, left on the left, and set a volume that's comfortable for music. Leave the volume alone after that, here and on your desktop.") }
        Words { visible: box.step === "fit"; text: qsTr("The test takes about six minutes. It isn't a medical hearing test. If you're worried about your hearing, see a doctor or a hearing specialist.") }
        Words { visible: box.step === "fit" && box.pretend; color: box.t.accent2; text: qsTr("This is a pretend device, so no sound is played.") }
        Buttons {
            visible: box.step === "fit"
            PillButton { text: qsTr("Cancel"); onClicked: box.close() }
            PillButton { objectName: "eartest:next1"; text: qsTr("Next"); primary: true; onClicked: { box.listenAgain(); box.step = "room" } }
        }

        // 2. The room
        Words { visible: box.step === "room"; text: qsTr("Stop music, games and videos, and turn off fans if you can.") }
        Words { objectName: "eartest:room"; visible: box.step === "room"; color: box.t.text
            text: box.roomHidden ? qsTr("Your noise gate, noise removal or mute is on, which hides room noise from Lantern Audio. Listen for yourself: is it quiet?") : box.roomSays }
        Buttons {
            visible: box.step === "room"
            PillButton { visible: !box.roomHidden && box.roomTicks >= box.roomLength; text: qsTr("Check again"); onClicked: box.listenAgain() }
            PillButton { objectName: "eartest:next2"; text: qsTr("Next"); primary: true; onClicked: box.step = "how" }
        }

        // 3. How it works
        Words { visible: box.step === "how"; text: qsTr("You'll hear soft beeps in one ear at a time, first the left, then the right. Press the button (or the space bar) every time you hear one, even if it's so faint you're only just sure. Many are meant to be too quiet to hear, and nobody hears them all.") }
        Words { visible: box.step === "how"; text: qsTr("For the test, Lantern Audio turns off “Hear your mic”, mono and balance. They come back after.") }
        Words { visible: box.step === "how" && EarTest.problem !== ""; objectName: "eartest:problem"; color: box.t.danger; text: EarTest.problem }
        Buttons {
            visible: box.step === "how"
            PillButton { objectName: "eartest:example"; text: qsTr("Play an example"); onClicked: box.example() }
            PillButton { objectName: "eartest:start"; text: qsTr("Start the test"); primary: true; onClicked: box.start() }
        }

        // 4. The test
        Repeater {
            model: [[qsTr("Left ear"), "left"], [qsTr("Right ear"), "right"]]
            Item {
                id: bar
                required property var modelData
                readonly property real part: modelData[1] === "left" ? EarTest.left : EarTest.right
                visible: box.step === "run"
                width: stack.width; height: 20
                Txt { text: bar.modelData[0]; font.pixelSize: 12; color: box.t.dim; anchors.verticalCenter: parent.verticalCenter }
                Rectangle {
                    x: 80; width: parent.width - 80; height: 8; radius: 4; color: box.t.track; anchors.verticalCenter: parent.verticalCenter
                    Rectangle { width: parent.width * bar.part; height: 8; radius: 4; color: box.t.accent; Behavior on width { NumberAnimation { duration: 200 } } }
                }
                Accessible.role: Accessible.ProgressBar
                Accessible.name: bar.modelData[0]
            }
        }
        Rectangle {
            id: heardButton
            objectName: "eartest:heard"
            visible: box.step === "run"
            width: stack.width; height: 120; radius: Math.min(box.t.radius, 16)
            enabled: EarTest.state === "running"
            opacity: enabled ? 1 : 0.4
            color: heardArea.pressed ? Qt.alpha(box.t.accent, 0.35) : Qt.alpha(box.t.accent, 0.16)
            border.color: box.t.accent; border.width: activeFocus ? 2 : 1
            Txt { anchors.centerIn: parent; text: qsTr("I heard it"); font.pixelSize: 20; font.weight: Font.DemiBold }
            // On the press, not the release: the moment matters.
            MouseArea { id: heardArea; anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onPressed: { heardButton.forceActiveFocus(); EarTest.heard() } }
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("I heard it")
            Accessible.onPressAction: EarTest.heard()
            Keys.onPressed: (e) => {
                if (e.key !== Qt.Key_Space && e.key !== Qt.Key_Return && e.key !== Qt.Key_Enter) return
                if (!e.isAutoRepeat) EarTest.heard()
                e.accepted = true
            }
        }
        Words { visible: box.step === "run" && EarTest.stray > 5; color: box.t.accent2; text: qsTr("Some presses came while nothing was playing. Wait until you're fairly sure you hear a beep.") }
        Words { visible: box.step === "run" && EarTest.problem !== ""; color: box.t.danger; text: EarTest.problem }
        Buttons {
            visible: box.step === "run"
            PillButton { text: qsTr("Stop"); onClicked: box.close() }
            PillButton { objectName: "eartest:pause"; visible: EarTest.state === "running" || EarTest.state === "paused"; text: EarTest.state === "paused" ? qsTr("Carry on") : qsTr("Pause")
                onClicked: { if (EarTest.state === "paused") { EarTest.resume(); heardButton.forceActiveFocus() } else EarTest.pause() } }
            PillButton { visible: EarTest.state === "idle"; text: qsTr("Start again"); primary: true; onClicked: box.start() }
        }

        // 5. The results
        Words { visible: box.step === "done" || box.step === "view"; text: qsTr("Higher means you hear that pitch better than most of the others, lower means less well. Small ups and downs are normal, and headphones cause some of them.") }
        Item {
            objectName: "eartest:chart"
            visible: box.step === "done" || box.step === "view"
            width: stack.width; height: 190
            Canvas {
                id: chart
                x: 0; width: parent.width; height: 166
                property var v: box.shown
                property color leftColor: box.t.accent
                property color rightColor: box.t.accent2
                property color grid: box.t.faint
                onVChanged: requestPaint()
                onVisibleChanged: requestPaint()
                onLeftColorChanged: requestPaint()
                onWidthChanged: requestPaint()
                function px(i) { return 30 + i * (width - 60) / 6 }
                function py(db) { return height / 2 - Math.max(-30, Math.min(30, db)) / 30 * (height / 2 - 10) }
                onPaint: {
                    var g = getContext("2d"); g.reset()
                    g.strokeStyle = grid; g.globalAlpha = 0.3; g.lineWidth = 1
                    for (var db = -20; db <= 20; db += 10) { g.beginPath(); g.moveTo(10, py(db)); g.lineTo(width - 10, py(db)); g.stroke() }
                    g.globalAlpha = 1; g.lineWidth = 2.5
                    for (var e = 0; e < 2; e++) {
                        var line = v[e] || []
                        g.strokeStyle = e === 0 ? leftColor : rightColor; g.fillStyle = g.strokeStyle
                        g.beginPath()
                        for (var i = 0; i < line.length; i++) { if (i === 0) g.moveTo(px(i), py(line[i])); else g.lineTo(px(i), py(line[i])) }
                        g.stroke()
                        for (i = 0; i < line.length; i++) { g.beginPath(); g.arc(px(i), py(line[i]), 4, 0, Math.PI * 2); g.fill() }
                    }
                }
            }
            Repeater {
                model: ["125", "250", "500", "1k", "2k", "4k", "8k"]
                Txt { required property var modelData; required property int index; x: chart.px(index) - width / 2; y: 170; text: modelData; font.pixelSize: 11; color: box.t.dim }
            }
        }
        Row {
            visible: box.step === "done" || box.step === "view"
            spacing: 18
            Repeater {
                model: [[qsTr("Left ear"), box.t.accent], [qsTr("Right ear"), box.t.accent2]]
                Row { id: key; required property var modelData; spacing: 6
                    Rectangle { width: 12; height: 12; radius: 6; color: key.modelData[1]; anchors.verticalCenter: parent.verticalCenter }
                    Txt { text: key.modelData[0]; font.pixelSize: 12 } }
            }
        }
        TextField {
            id: nameInput
            objectName: "eartest:name"
            visible: box.step === "done"
            width: stack.width; height: 36; maximumLength: 40
            font.pixelSize: 14; font.family: Theme.font; color: box.t.text; selectByMouse: true
            Accessible.name: qsTr("Name for these results")
            background: Rectangle { radius: Math.min(box.t.radius, 8); color: box.t.panel2; border.color: nameInput.activeFocus ? box.t.accent : box.t.border }
            onAccepted: box.save()
        }
        Txt { id: nameError; objectName: "eartest:nameerror"; visible: box.step === "done" && text !== ""; color: box.t.danger; font.pixelSize: 12 }
        Buttons {
            visible: box.step === "done"
            PillButton { text: qsTr("Take it again"); onClicked: box.start() }
            PillButton { objectName: "eartest:save"; text: qsTr("Save and use"); primary: true; onClicked: box.save() }
        }
        Buttons { visible: box.step === "view"; PillButton { objectName: "eartest:close"; text: qsTr("Close"); primary: true; onClicked: box.close() } }
    }
}

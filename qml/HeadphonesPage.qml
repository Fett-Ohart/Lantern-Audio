// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Headphones page: volume, hearing your own mic, balance, headphone
// type and the headphone EQ. Newer firmware has a nine-band EQ for each ear
// (or one for both); older firmware has bass, mids and treble.
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window
import LanternAudio

Item {
    id: page
    property var devices: []
    // The real mic level from 0 to 1, or -1 when none is being read.
    property real micLevel: -1
    // The ear tuning window is checking how quiet the room is.
    readonly property bool listening: earTest.listening
    readonly property alias earTestBox: earTest      // for the self-test
    signal tryDemo()
    readonly property var t: Theme.c
    readonly property bool linked: ({ r: DeviceHub.revision, v: DeviceHub.value("headphones.eq.linked") === 1 }).v
    readonly property bool earEq: ({ r: DeviceHub.revision, v: DeviceHub.has("headphones.eq.left.band1.on") }).v
    readonly property bool oldEq: ({ r: DeviceHub.revision, v: DeviceHub.has("headphones.eq.bass.on") }).v
    readonly property var parts: ["on", "type", "freq", "gain", "q"]

    // Turning "same EQ for both ears" on copies the left ear to the right,
    // so what you see is what both ears get.
    function setLinked(on) {
        // A listening test gives each ear its own EQ, so one EQ for both
        // means going without it.
        if (on && DeviceHub.value("headphones.tuning") !== 0)
            DeviceHub.use_tuning(0, DeviceHub.value("headphones.tuning.low"), DeviceHub.value("headphones.tuning.high"))
        var ok = DeviceHub.set_value("headphones.eq.linked", on ? 1 : 0)
        if (ok && on)
            for (var n = 1; n <= 9; n++)
                for (var i = 0; i < parts.length; i++) {
                    var k = ".band" + n + "." + parts[i]
                    ok = DeviceHub.set_value("headphones.eq.right" + k, DeviceHub.value("headphones.eq.left" + k)) && ok
                }
        return ok
    }
    // Switching it rebuilds the ear EQs: keyboard focus in one of them would
    // drop to the window, so it moves to the switch first.
    function eqHasFocus() { for (let q = Window.activeFocusItem; q; q = q.parent) if (q === eqParts) return true; return false }

    // Notes that look after the listener's ears. Each kind shows once per
    // visit to this page (and per device), so it never nags while a band is
    // being dragged.
    property string earNote: ""
    property var earSeen: ({})
    // Focus in the note moves to the EQ switch, so it isn't lost with it.
    function closeNote() {
        for (let q = Window.activeFocusItem; q; q = q.parent) if (q === earBox) { linkSwitch.forceActiveFocus(); break }
        earNote = ""
    }
    function freshVisit() { earNote = ""; earSeen = ({}) }
    onVisibleChanged: freshVisit()
    Connections {
        target: DeviceHub
        function onEar_warning(what) {
            if (!page.visible || page.earSeen[what] === true) return
            page.earSeen[what] = true
            page.earNote = what
        }
        function onCurrent_idChanged() { page.freshVisit() }
    }

    DevicePicker { id: picker; title: "Headphones"; kinds: ["mic", "studio"]; devices: page.devices }
    EmptyState { visible: !picker.ready; anchors.centerIn: parent; onTryDemo: page.tryDemo() }

    EarTestBox { id: earTest; parent: page; micLevel: page.micLevel; pretend: DeviceHub.current_id.indexOf("demo:") === 0 }

    Flickable {
        id: body
        visible: picker.ready
        x: 0; y: 70; width: parent.width; height: parent.height - 70
        contentWidth: width; contentHeight: col.height + 30
        clip: true; boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: body.contentHeight > body.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

        Column {
            id: col
            x: 24; spacing: 14; width: body.width - 48

            Section {
                title: "Headphones"; group: "headphones"
                width: Math.min(col.width, 900); height: implicitHeight
                Row {
                    spacing: 6
                    Knob { key: "headphones.level"; label: "Volume" }
                    Knob { key: "headphones.monitor" }
                    Knob { key: "headphones.balance" }
                    Item { width: 18; height: 1 }
                    Column {
                        spacing: 12; anchors.verticalCenter: parent.verticalCenter
                        Column { spacing: 6
                            Txt { text: "Headphone type"; font.pixelSize: 11; color: page.t.dim }
                            KeyDrop { key: "headphones.type"; width: 180 } }
                        Toggle { key: "headphones.mono"; label: "Mono (same sound in both ears)" }
                        Toggle { key: "headphones.fx"; label: "Hear your mic with its effects" }
                    }
                }
            }

            EarTuning {
                visible: page.earEq
                width: Math.min(col.width, 900); height: implicitHeight
                onTakeTest: earTest.begin()
                onSeeResults: (saved) => earTest.view(saved)
            }

            Section {
                id: eqSec
                visible: page.earEq
                title: "Headphone EQ"; group: "headphones.eq"
                help: "Changes how things sound in your headphones only. It doesn't change what others hear."
                width: Math.min(col.width, 900); height: implicitHeight
                Column {
                    id: eqParts
                    spacing: 12
                    EqPresets { which: "headphones"
                        help: "Starting points for what you listen to. Picking one replaces the EQ below for both ears; Undo brings yours back. It changes only your headphones, not what others hear." }
                    Toggle {
                        id: linkSwitch
                        objectName: "toggle:headphones.eq.linked"
                        label: "Same EQ for both ears"
                        checked: page.linked
                        onToggled: (on) => { if (page.eqHasFocus()) linkSwitch.forceActiveFocus(); page.setLinked(on) }
                    }
                    Repeater {
                        model: page.linked ? [["left", "Both ears"]] : [["left", "Left ear"], ["right", "Right ear"]]
                        Column {
                            id: ear
                            required property var modelData
                            spacing: 6
                            Txt { text: ear.modelData[1]; font.weight: Font.DemiBold }
                            EqEditor {
                                prefix: "headphones.eq." + ear.modelData[0]
                                mirror: page.linked ? "headphones.eq.right" : ""
                                width: eqSec.width - 28
                            }
                        }
                    }
                }
            }

            Section {
                visible: page.oldEq
                title: "Headphone EQ"; group: "headphones.eq"
                help: "Changes how things sound in your headphones only. It doesn't change what others hear."
                width: Math.min(col.width, 900); height: implicitHeight
                Column {
                    spacing: 12
                    EqPresets { which: "headphones"
                        help: "Starting points for what you listen to. Picking one replaces the EQ below for both ears; Undo brings yours back. It changes only your headphones, not what others hear." }
                    Row {
                        spacing: 30
                        Repeater {
                            model: [["bass", "Bass"], ["mids", "Mids"], ["treble", "Treble"]]
                            Column {
                                id: tone
                                required property var modelData
                                spacing: 8
                                Toggle { key: "headphones.eq." + tone.modelData[0] + ".on"; label: tone.modelData[1] }
                                BandSlider { key: "headphones.eq." + tone.modelData[0] + ".amount" }
                            }
                        }
                }
                }
            }
        }
    }

    // Shown when a change makes the headphones a lot louder, or
    // when the ears had to be kept close together.
    Rectangle {
        id: earBox
        objectName: "earnote"
        visible: page.earNote !== "" && picker.ready
        // Floats over the foot of the page: in the page it would push the
        // EQ down under the pointer in the middle of a drag. To the right,
        // clear of the EQ's own knobs.
        anchors.right: parent.right; anchors.rightMargin: 24
        anchors.bottom: parent.bottom; anchors.bottomMargin: 20
        width: Math.min(parent.width - 48, 400); height: earCol.height + 26
        radius: Math.min(page.t.radius, 12)
        color: page.t.bg; border.color: page.t.accent
        Column {
            id: earCol
            x: 14; y: 12; width: parent.width - 28; spacing: 8
            Txt { objectName: "earnote:title"; font.weight: Font.DemiBold; font.pixelSize: 14; width: parent.width; wrapMode: Text.WordWrap
                text: page.earNote === "gap" ? "Both ears stay close together" : "That's a big boost" }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim
                text: page.earNote === "gap"
                    ? "Lantern Audio keeps the same band within 4 dB in your left and right ear, so one of them moved to match. To move both together, turn on \u201cSame EQ for both ears\u201d."
                    : "Turning up one part of the sound this much makes your headphones louder overall. To look after your hearing, turn the volume down a little." }
            Row {
                spacing: 8
                PillButton { objectName: "earnote:quieter"; visible: page.earNote === "boost"; text: "Turn volume down 3 dB"; primary: true
                    onClicked: { earOk.DeviceHub.set_value("headphones.level", Math.max(-70, DeviceHub.value("headphones.level") - 3)); page.closeNote() } }
                PillButton { id: earOk; objectName: "earnote:ok"; text: "OK"; onClicked: page.closeNote() }
            }
        }
    }
}

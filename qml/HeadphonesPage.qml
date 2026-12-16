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
    signal tryDemo()
    readonly property var t: Theme.c
    readonly property bool linked: ({ r: DeviceHub.revision, v: DeviceHub.value("headphones.eq.linked") === 1 }).v
    readonly property bool earEq: ({ r: DeviceHub.revision, v: DeviceHub.has("headphones.eq.left.band1.on") }).v
    readonly property bool oldEq: ({ r: DeviceHub.revision, v: DeviceHub.has("headphones.eq.bass.on") }).v
    readonly property var parts: ["on", "type", "freq", "gain", "q"]

    // Turning "same EQ for both ears" on copies the left ear to the right,
    // so what you see is what both ears get.
    function setLinked(on) {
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

    DevicePicker { id: picker; title: "Headphones"; kinds: ["mic", "studio"]; devices: page.devices }
    EmptyState { visible: !picker.ready; anchors.centerIn: parent; onTryDemo: page.tryDemo() }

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

            Section {
                id: eqSec
                visible: page.earEq
                title: "Headphone EQ"; group: "headphones.eq"
                help: "Changes how things sound in your headphones only. It doesn't change what others hear."
                width: Math.min(col.width, 900); height: implicitHeight
                Column {
                    id: eqParts
                    spacing: 12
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

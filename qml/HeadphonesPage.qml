// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Headphones page: volume, hearing your own mic, balance, headphone
// type and a ten-band EQ for each ear (or one for both).
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Item {
    id: page
    property var devices: []
    signal tryDemo()
    readonly property var t: Theme.c
    readonly property var bands: [31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]
    readonly property bool linked: { DeviceHub.revision; return DeviceHub.value("headphones.eq.linked") === 1 }

    // Turning "same EQ for both ears" on copies the left ear to the right,
    // so what you see is what both ears get.
    function setLinked(on) {
        var ok = DeviceHub.set_value("headphones.eq.linked", on ? 1 : 0)
        if (ok && on)
            for (var i = 0; i < bands.length; i++)
                ok = DeviceHub.set_value("headphones.eq.right." + bands[i], DeviceHub.value("headphones.eq.left." + bands[i])) && ok
        return ok
    }
    function bandLabel(hz) { return hz >= 1000 ? (hz / 1000) + "k" : String(hz) }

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
                    Knob { key: "studio.line_out"; visible: DeviceHub.current_kind === "studio" }
                    Item { width: 18; height: 1 }
                    Column {
                        spacing: 12; anchors.verticalCenter: parent.verticalCenter
                        Column { spacing: 6
                            Txt { text: "Headphone type"; font.pixelSize: 11; color: page.t.dim }
                            KeyDrop { key: "headphones.type"; width: 180 } }
                        Toggle { key: "headphones.mono"; label: "Mono (same sound in both ears)" }
                    }
                }
            }

            Section {
                id: eqSec
                title: "Headphone EQ"; onKey: "headphones.eq.on"; group: "headphones.eq"
                width: Math.min(col.width, 900); height: implicitHeight
                Column {
                    spacing: 12
                    Toggle {
                        objectName: "toggle:headphones.eq.linked"
                        label: "Same EQ for both ears"
                        checked: page.linked
                        onToggled: (on) => page.setLinked(on)
                    }
                    Repeater {
                        model: page.linked ? [["left", "Both ears"]] : [["left", "Left ear"], ["right", "Right ear"]]
                        Column {
                            id: ear
                            required property var modelData
                            spacing: 4
                            Txt { text: ear.modelData[1]; font.weight: Font.DemiBold }
                            Row {
                                spacing: 18
                                Repeater {
                                    model: page.bands
                                    BandSlider {
                                        required property var modelData
                                        key: ["headphones.eq", ear.modelData[0], modelData].join(".")
                                        alsoKey: page.linked ? "headphones.eq.right." + modelData : ""
                                        label: page.bandLabel(modelData)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

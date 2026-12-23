// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Headphones page: volume, hearing your own mic, balance, headphone
// type and the headphone EQ. Newer firmware has a nine-band EQ for each ear
// (or one for both); older firmware has bass, mids and treble. A Studio
// also shows its second USB port here.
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
    // The Studio's second USB port (Beacn calls it "Link"). Shown only, not
    // changed yet; experimental until a real Studio has been tried.
    readonly property bool hasPort: ({ r: DeviceHub.revision, v: DeviceHub.has("studio.driverless") }).v
    readonly property var port: JSON.parse(DeviceHub.second_port_json || "{}")
    // Where sound goes to and from the second port (Lantern Audio's own
    // routing through PipeWire; nothing is sent to the Studio for this).
    readonly property var portRoutes: JSON.parse(SoundHub.port_json || "{}")
    readonly property var mixNames: ["Your mix", "Stream mix", "Voice chat mic", "Recording 2", "Recording 3"]
    readonly property var channelNames: {
        var m = JSON.parse(SoundHub.mixer_json || "{}")
        var n = (m.names || []).slice(2, 9)
        return n.length === 7 ? n : ["Chat", "Music", "Browser", "Game", "System", "Extra 1", "Extra 2"]
    }
    // Driverless mode waiting for a yes: 1 to turn on, 0 to turn off, -1 none.
    property int askDriverless: -1
    onVisibleChanged: if (!visible) askDriverless = -1
    function onOff(key) { return ({ r: DeviceHub.revision, v: DeviceHub.value(key) }).v === 1 ? "On" : "Off" }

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
                id: portSec
                objectName: "section:secondport"
                visible: page.hasPort
                title: "Second port"
                help: "The Studio's second USB port takes a second computer, a console or a phone. Its sound can play in your headphones, and a second computer can show which of its apps are playing."
                width: Math.min(col.width, 900); height: implicitHeight
                Column {
                    spacing: 10
                    width: portSec.width - 28
                    Row {
                        spacing: 8
                        Rectangle {
                            objectName: "portexperimental"
                            width: portTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18)
                            Txt { id: portTag; anchors.centerIn: parent; text: "Experimental"; font.pixelSize: 11; color: page.t.accent2 }
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Not tried on a real Studio yet. If something here doesn't work, a bug report helps."
                            font.pixelSize: 12; color: page.t.dim
                        }
                    }
                    Toggle {
                        id: driverlessSwitch
                        objectName: "port:driverless"
                        label: "Driverless mode"
                        checked: page.onOff("studio.driverless") === "On"
                        help: "On: a console, phone or computer on the second port works without installing anything. Off: a second computer running a Link helper app can show its apps here and send each one to its own channel."
                        helpName: "driverless"
                        onToggled: (on) => page.askDriverless = on ? 1 : 0
                    }
                    // Changing it makes the second port show up afresh on the
                    // other side, so it's asked about first.
                    Panel {
                        objectName: "port:driverlessask"; inset: true
                        visible: page.askDriverless >= 0
                        width: parent.width; height: askCol.height + 24
                        Column {
                            id: askCol
                            x: 12; y: 12; spacing: 10; width: parent.width - 24
                            Txt {
                                width: parent.width; wrapMode: Text.Wrap
                                text: (page.askDriverless === 1 ? "Turn driverless mode on? " : "Turn driverless mode off? ")
                                      + "Whatever is plugged into the second port loses its sound for a moment while it finds the Studio again."
                                      + (page.askDriverless === 0 ? " A console or phone may stop working with the Studio until it's turned back on." : "")
                            }
                            Row {
                                spacing: 8
                                PillButton {
                                    objectName: "port:driverlessyes"; primary: true
                                    text: page.askDriverless === 1 ? "Turn it on" : "Turn it off"
                                    onClicked: { DeviceHub.set_value("studio.driverless", page.askDriverless); page.askDriverless = -1 }
                                }
                                PillButton { objectName: "port:driverlessno"; text: "Keep it as it is"; onClicked: page.askDriverless = -1 }
                            }
                        }
                    }
                    Row {
                        spacing: 18
                        Toggle { key: "studio.link_monitor"; label: "Hear the second port in your headphones"; anchors.verticalCenter: parent.verticalCenter }
                        Knob { key: "studio.link_monitor_volume"; label: "Its volume"; size: 46; active: page.onOff("studio.link_monitor") === "On" }
                    }
                    Grid {
                        columns: 2; columnSpacing: 16; rowSpacing: 8
                        Txt { text: "Send to the second port"; height: 30; verticalAlignment: Text.AlignVCenter }
                        Drop {
                            objectName: "port:out"
                            width: 220; implicitHeight: 30; size: 12; textColor: page.t.text
                            model: ["Nothing"].concat(page.mixNames)
                            currentIndex: (page.portRoutes.outMix === undefined ? -1 : page.portRoutes.outMix) + 1
                            onActivated: (i) => SoundHub.pick_port_out(i - 1)
                        }
                        Txt { text: "Play the second port's sound in"; height: 30; verticalAlignment: Text.AlignVCenter }
                        Drop {
                            objectName: "port:in"
                            width: 220; implicitHeight: 30; size: 12; textColor: page.t.text
                            model: ["Nowhere"].concat(page.channelNames)
                            // The mixer counts Chat as 2; the list has "Nowhere" first.
                            currentIndex: page.portRoutes.inChannel > 1 ? page.portRoutes.inChannel - 1 : 0
                            onActivated: (i) => SoundHub.pick_port_in(i === 0 ? -1 : i + 1)
                        }
                    }
                    Txt {
                        objectName: "port:routenote"
                        width: parent.width; wrapMode: Text.Wrap; font.pixelSize: 12
                        color: page.portRoutes.echo || page.portRoutes.rate === 48000 ? page.t.danger : page.t.dim
                        visible: text !== ""
                        text: page.portRoutes.found && page.portRoutes.rate === 48000 ? "Sample rate is set to 48 kHz in Settings, so the second port's sound may stop. Automatic or 96 kHz there fixes it."
                              : SoundHub.state !== "on" ? "Sending and playing the second port's sound works once Sound devices is on in Settings."
                              : !page.portRoutes.found ? "Your computer's sound settings don't show the Studio's second port yet. Pick the Studio's \"Link\" profile in your sound settings (older Linux versions don't have it)."
                              : page.portRoutes.echo ? "The channel the second port plays in is ticked for the mix you send to it, so the second computer hears itself. Untick it on the Routing page, or pick another channel or mix."
                              : ""
                    }
                    Txt {
                        objectName: "port:rate"
                        visible: page.portRoutes.found && page.portRoutes.rate === 96000
                        text: "Your computer's sound runs at 96 kHz while the second port is plugged in, which the Studio needs."
                        width: parent.width; wrapMode: Text.Wrap; font.pixelSize: 12; color: page.t.dim
                    }
                    Txt {
                        objectName: "port:status"
                        font.weight: Font.DemiBold
                        text: page.port.problem ? page.port.problem
                              : !page.port.known ? "Lantern Audio hasn't asked the Studio about a second computer yet."
                              : page.port.connected ? (page.port.apps.length === 0 ? "A second computer is connected. Nothing is playing on it right now."
                                                       : "A second computer is connected. Playing on it:")
                              : "No second computer is sending app names. A console or phone won't, and that's fine."
                        wrapMode: Text.Wrap; width: parent.width
                    }
                    Repeater {
                        objectName: "port:apps"
                        model: page.port.connected ? page.port.apps : []
                        Row {
                            id: portApp
                            required property var modelData
                            spacing: 10
                            Txt { width: 260; height: 30; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight; text: portApp.modelData.name }
                            Drop {
                                objectName: "portapp:" + portApp.modelData.name
                                width: 140; implicitHeight: 30; size: 12; textColor: page.t.text
                                model: ["Main", "Link 1", "Link 2", "Link 3", "Link 4"]
                                currentIndex: portApp.modelData.channel
                                onActivated: (i) => DeviceHub.move_port_app(portApp.modelData.name, i)
                                Accessible.name: "Channel for " + portApp.modelData.name
                            }
                        }
                    }
                    Txt {
                        objectName: "port:note"
                        visible: !!page.port.note
                        text: page.port.note || ""
                        color: page.t.danger; width: parent.width; wrapMode: Text.Wrap
                    }
                    PillButton {
                        objectName: "port:check"
                        text: "Check again"
                        visible: !({ r: DeviceHub.revision, v: DeviceHub.current_id.startsWith("demo:") }).v
                        onClicked: DeviceHub.check_second_port()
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

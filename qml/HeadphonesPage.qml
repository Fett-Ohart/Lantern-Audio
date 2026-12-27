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
    property bool demo: false
    // The real mic level from 0 to 1, or -1 when none is being read.
    property real micLevel: -1
    // The ear tuning window is checking how quiet the room is.
    readonly property bool listening: earTest.listening
    readonly property alias earTestBox: earTest      // for the self-test
    signal tryDemo()
    signal openDevices()
    signal openChannel()
    readonly property var t: Theme.c
    readonly property bool linked: ({ r: DeviceHub.revision, v: DeviceHub.value("headphones.eq.linked") === 1 }).v
    readonly property bool earEq: ({ r: DeviceHub.revision, v: DeviceHub.has("headphones.eq.left.band1.on") }).v
    readonly property bool oldEq: ({ r: DeviceHub.revision, v: DeviceHub.has("headphones.eq.bass.on") }).v
    readonly property var parts: ["on", "type", "freq", "gain", "q"]
    // The Studio's second USB port (Beacn calls it "Link"). Shown only, not
    // changed yet; experimental until a real Studio has been tried.
    readonly property bool hasPort: ({ r: DeviceHub.revision, v: DeviceHub.has("studio.driverless") }).v
    readonly property var port: JSON.parse(DeviceHub.second_port_json || "{}")
    // Driverless mode waiting for a yes: 1 to turn on, 0 to turn off, -1 none.
    property int askDriverless: -1
    function isOn(key) { return ({ r: DeviceHub.revision, v: DeviceHub.value(key) }).v === 1 }

    // Turning "same EQ for both ears" on copies the left ear to the right,
    // so what you see is what both ears get.
    function setLinked(on) { return DeviceHub.link_ears(on) }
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
    onVisibleChanged: { freshVisit(); if (!visible) askDriverless = -1 }
    Connections {
        target: DeviceHub
        function onEar_warning(what) {
            if (!page.visible || page.earSeen[what] === true) return
            page.earSeen[what] = true
            page.earNote = what
        }
        function onCurrent_idChanged() { page.freshVisit(); page.askDriverless = -1 }
    }

    // Works without any Beacn gear, so it's there before the rest.
    Loader { id: alone; active: !picker.ready; x: 24; y: 70; width: parent.width - 48; sourceComponent: HearPanel { demo: page.demo } }

    DevicePicker { id: picker; title: qsTr("Headphones"); kinds: ["mic", "studio"]; devices: page.devices }
    EmptyState { visible: !picker.ready; anchors.centerIn: parent; anchors.verticalCenterOffset: 35 + alone.height / 2; onTryDemo: page.tryDemo(); devices: page.devices; onOpenDevices: page.openDevices() }

    EarTestBox { id: earTest; parent: page; micLevel: page.micLevel; pretend: DeviceHub.current_id.indexOf("demo:") === 0 }

    Flickable {
        id: body
        visible: picker.ready
        x: 0; y: 70; width: parent.width; height: parent.height - 70
        contentWidth: width; contentHeight: col.height + 30
        clip: true; boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: body.contentHeight > body.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

        Cells {
            id: col
            x: 24; width: body.width - 48

            HearPanel { readonly property int span: 4; demo: page.demo }

            // The device does the headphone EQ itself, for its own socket.
            Panel {
                objectName: "socketnote"
                visible: page.earEq || page.oldEq
                readonly property int span: 4
                implicitHeight: sock.height + 24; inset: true
                Row {
                    id: sock
                    x: 14; y: 12; spacing: 14
                    Txt { width: col.width - 28 - 14 - toChannel.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Everything below is for headphones plugged into the Beacn device itself. The choice above works on anything you listen on, and each channel has an EQ of its own on the Channels page.") }
                    PillButton { id: toChannel; objectName: "socketnote:open"; text: qsTr("Open Channels"); anchors.verticalCenter: parent.verticalCenter; onClicked: page.openChannel() }
                }
            }

            Section {
                title: qsTr("Loudness"); group: "headphones"
                span: 2
                // (Wraps in a narrow window.)
                Flow {
                    width: parent.width; spacing: 14
                    Row {
                        spacing: 6
                        Knob { key: "headphones.level"; label: qsTr("Volume") }
                        Knob { key: "headphones.monitor" }
                        Knob { key: "headphones.balance" }
                    }
                    Column {
                        spacing: 12
                        Column { spacing: 6
                            Txt { text: qsTr("Headphone type"); font.pixelSize: 12; color: page.t.dim }
                            KeyDrop { key: "headphones.type"; width: 180 } }
                        Toggle { key: "headphones.mono"; label: qsTr("Mono (same sound in both ears)") }
                        Toggle { key: "headphones.fx"; label: qsTr("Hear your mic with its effects") }
                    }
                }
            }

            EarTuning {
                visible: page.earEq
                span: 2
                onTakeTest: earTest.begin()
                onSeeResults: (saved) => earTest.view(saved)
            }

            Section {
                id: portSec
                objectName: "section:secondport"
                visible: page.hasPort
                title: qsTr("Second port")
                help: qsTr("The Studio's second USB port takes a second computer, a console or a phone. Its sound can play in your headphones, and a second computer can show which of its apps are playing.")
                span: 4
                Column {
                    spacing: 10
                    width: portSec.width - 36
                    Row {
                        spacing: 8
                        Rectangle {
                            objectName: "portexperimental"
                            width: portTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18)
                            Txt { id: portTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 12; color: page.t.accent2 }
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            text: qsTr("Not tried on a real Studio yet. If something here doesn't work, a bug report helps.")
                            font.pixelSize: 12; color: page.t.dim
                        }
                    }
                    Toggle {
                        id: driverlessSwitch
                        objectName: "port:driverless"
                        label: qsTr("Driverless mode")
                        checked: page.isOn("studio.driverless")
                        help: qsTr("On: a console, phone or computer on the second port works without installing anything. Off: a second computer running a Link helper app can show its apps here and send each one to its own channel.")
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
                                text: (page.askDriverless === 1 ? qsTr("Turn driverless mode on? ") : qsTr("Turn driverless mode off? "))
                                      + qsTr("Whatever is plugged into the second port loses its sound for a moment while it finds the Studio again.")
                                      + (page.askDriverless === 0 ? qsTr(" A console or phone may stop working with the Studio until it's turned back on.") : "")
                            }
                            Row {
                                spacing: 8
                                PillButton {
                                    objectName: "port:driverlessyes"; primary: true
                                    text: page.askDriverless === 1 ? qsTr("Turn it on") : qsTr("Turn it off")
                                    onClicked: { DeviceHub.set_value("studio.driverless", page.askDriverless); page.askDriverless = -1 }
                                }
                                PillButton { objectName: "port:driverlessno"; text: qsTr("Keep it as it is"); onClicked: page.askDriverless = -1 }
                            }
                        }
                    }
                    Row {
                        spacing: 18
                        Toggle { key: "studio.link_monitor"; label: qsTr("Hear the second port in your headphones"); anchors.verticalCenter: parent.verticalCenter }
                        Knob { key: "studio.link_monitor_volume"; label: qsTr("Its volume"); size: 46; active: page.isOn("studio.link_monitor") }
                    }
                    PortRoutes { width: parent.width }
                    Txt {
                        objectName: "port:status"
                        font.weight: Font.DemiBold
                        text: page.port.problem ? page.port.problem
                              : !page.port.known ? qsTr("Lantern Audio hasn't asked the Studio about a second computer yet.")
                              : page.port.connected ? (page.port.apps.length === 0 ? qsTr("A second computer is connected. Nothing is playing on it right now.")
                                                       : qsTr("A second computer is connected. Playing on it:"))
                              : qsTr("No second computer is sending app names. A console or phone won't, and that's fine.")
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
                                model: [qsTr("Main"), qsTr("Link 1"), qsTr("Link 2"), qsTr("Link 3"), qsTr("Link 4")]
                                currentIndex: portApp.modelData.channel
                                onActivated: (i) => DeviceHub.move_port_app(portApp.modelData.name, i)
                                Accessible.name: qsTr("Channel for ") + portApp.modelData.name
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
                        text: qsTr("Check again")
                        visible: !({ r: DeviceHub.revision, v: DeviceHub.current_id.startsWith("demo:") }).v
                        onClicked: DeviceHub.check_second_port()
                    }
                }
            }

            Section {
                id: eqSec
                visible: page.earEq
                title: qsTr("Headphones in your Beacn"); known: qsTr("Its own headphone EQ"); group: "headphones.eq"
                help: qsTr("The Beacn device does this one itself, only for headphones plugged into it. If you listen there and also picked a sound at the top of this page, you hear both together. It doesn't change what others hear.")
                span: 4
                Column {
                    id: eqParts
                    spacing: 12
                    EqPresets { which: "headphones"
                        help: qsTr("Starting points for what you listen to. Picking one replaces the EQ below for both ears; Undo brings yours back. It changes only your headphones, not what others hear.") }
                    Toggle {
                        id: linkSwitch
                        objectName: "toggle:headphones.eq.linked"
                        label: qsTr("Same EQ for both ears")
                        checked: page.linked
                        onToggled: (on) => { if (page.eqHasFocus()) linkSwitch.forceActiveFocus(); page.setLinked(on) }
                    }
                    Repeater {
                        model: page.linked ? [["left", qsTr("Both ears")]] : [["left", qsTr("Left ear")], ["right", qsTr("Right ear")]]
                        Column {
                            id: ear
                            required property var modelData
                            spacing: 6
                            Txt { text: ear.modelData[1]; font.weight: Font.DemiBold }
                            EqEditor {
                                prefix: "headphones.eq." + ear.modelData[0]
                                mirror: page.linked ? "headphones.eq.right" : ""
                                width: eqSec.width - 36
                            }
                        }
                    }
                }
            }

            Section {
                visible: page.oldEq
                title: qsTr("Headphones in your Beacn"); known: qsTr("Its own headphone EQ"); group: "headphones.eq"
                help: qsTr("The Beacn device does this one itself, only for headphones plugged into it. If you listen there and also picked a sound at the top of this page, you hear both together. It doesn't change what others hear.")
                span: 4
                Column {
                    spacing: 12
                    EqPresets { which: "headphones"
                        help: qsTr("Starting points for what you listen to. Picking one replaces the EQ below for both ears; Undo brings yours back. It changes only your headphones, not what others hear.") }
                    Row {
                        spacing: 30
                        Repeater {
                            model: [["bass", qsTr("Bass")], ["mids", qsTr("Mids")], ["treble", qsTr("Treble")]]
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
        radius: 12
        color: page.t.bg; border.color: page.t.accent
        Column {
            id: earCol
            x: 14; y: 12; width: parent.width - 28; spacing: 8
            Txt { objectName: "earnote:title"; font.weight: Font.DemiBold; font.pixelSize: 14; width: parent.width; wrapMode: Text.WordWrap
                text: page.earNote === "gap" ? qsTr("Both ears stay close together") : qsTr("That's a big boost") }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim
                text: page.earNote === "gap"
                    ? qsTr("Lantern Audio keeps the same band within 4 dB in your left and right ear, so one of them moved to match. To move both together, turn on \u201cSame EQ for both ears\u201d.")
                    : qsTr("Turning up one part of the sound this much makes your headphones louder overall. To look after your hearing, turn the volume down a little.") }
            Row {
                spacing: 8
                PillButton { objectName: "earnote:quieter"; visible: page.earNote === "boost"; text: qsTr("Turn volume down 3 dB"); primary: true
                    onClicked: { DeviceHub.set_value("headphones.level", Math.max(-70, DeviceHub.value("headphones.level") - 3)); page.closeNote() } }
                PillButton { id: earOk; objectName: "earnote:ok"; text: "OK"; onClicked: page.closeNote() }
            }
        }
    }
}

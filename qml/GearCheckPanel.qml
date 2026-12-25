// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Check this device": Lantern tries the picked Mic or Studio by itself and
// says how it went, with details to share (see src/gear_check.rs). Looking
// only comes first; trying each setting waits until that went well.
import QtQuick
import LanternAudio

Panel {
    id: panel
    property var device: null
    readonly property var t: Theme.c
    readonly property bool mine: device !== null && DeviceHub.check_id === device.id
    readonly property bool running: DeviceHub.checking && mine
    readonly property bool done: !DeviceHub.checking && mine && DeviceHub.check_summary !== ""
    // Looking went well for this device, so trying settings is offered.
    property string lookedAt: ""
    readonly property bool looked: device !== null && lookedAt === device.id
    property bool trying: false
    objectName: "gearcheck"
    height: box.height + 32

    function start(tryIt) {
        panel.trying = tryIt
        DeviceHub.check_device(tryIt)
    }
    Connections {
        target: DeviceHub
        function onCheckingChanged() {
            if (!DeviceHub.checking && DeviceHub.check_good && panel.mine) panel.lookedAt = DeviceHub.check_id
        }
    }

    Column {
        id: box
        x: 18; y: 16; spacing: 10; width: parent.width - 36
        Row {
            spacing: 8
            Txt { text: qsTr("Check this device"); font.pixelSize: 16; font.weight: Font.DemiBold }
            Info { objectName: "gearcheckinfo"; anchors.verticalCenter: parent.verticalCenter
                name: "Check this device"
                text: qsTr("Looking reads every setting twice and changes nothing. Trying each setting moves most of them one small step and puts them straight back. The lights may flicker. What you hear of your own voice goes quiet meanwhile and comes back gently. Your headphones are never made louder, and firmware is never touched.") }
        }
        Txt { width: parent.width; wrapMode: Text.WordWrap; color: panel.t.dim; font.pixelSize: 12
            text: qsTr("Lantern Audio tries the device by itself and tells you how it went. Start with a look, which changes nothing.") }
        Row {
            spacing: 10; visible: !panel.running
            PillButton { objectName: "gearlook"; text: qsTr("Look only"); primary: !panel.looked; enabled: !DeviceHub.checking && !DeviceHub.ramping && !FirmwareBackup.busy && !FirmwareUpdate.busy; onClicked: panel.start(false) }
            PillButton { objectName: "geartry"; text: qsTr("Try each setting"); primary: panel.looked; enabled: panel.looked && !DeviceHub.checking && !DeviceHub.ramping && !FirmwareBackup.busy && !FirmwareUpdate.busy; onClicked: panel.start(true) }
        }
        Rectangle {
            objectName: "gearbar"
            visible: panel.running; width: parent.width; height: 6; radius: 3; color: panel.t.track
            Accessible.role: Accessible.ProgressBar
            Accessible.name: qsTr("Checking the device")
            Rectangle { width: Math.max(6, parent.width * DeviceHub.check_progress); height: parent.height; radius: 3; color: panel.t.accent }
        }
        Row {
            visible: panel.running; spacing: 10
            Txt { anchors.verticalCenter: parent.verticalCenter; color: panel.t.dim; font.pixelSize: 12
                text: panel.trying ? qsTr("Trying each setting and putting it back…") : qsTr("Reading every setting…") }
            PillButton { objectName: "gearstop"; text: qsTr("Stop"); onClicked: DeviceHub.stop_check() }
        }
        Txt { objectName: "gearsummary"; visible: panel.done; width: parent.width; wrapMode: Text.WordWrap
            text: DeviceHub.check_summary; color: DeviceHub.check_good ? panel.t.text : panel.t.danger }
        ReportBox { objectName: "gearreport"; visible: panel.done && DeviceHub.check_report !== ""; width: parent.width; report: DeviceHub.check_report }
    }
}

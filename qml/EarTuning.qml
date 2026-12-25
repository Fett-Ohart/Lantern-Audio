// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Tuned to your ears": pick a saved listening test for the headphones, how
// much of it to use, or take a new one (EarTestBox.qml).
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Section {
    id: tuned
    title: qsTr("Tuned to your ears")
    help: qsTr("A short listening test finds which sounds each ear hears less well, and turns those up a little in your headphones. It isn't a medical hearing test. Your results stay on this computer.")
    signal takeTest()
    signal seeResults(var saved)
    readonly property var saved: tuned.readSaved(DeviceHub.revision)
    function readSaved(rev) { try { return JSON.parse(DeviceHub.tunings()) } catch (e) { return [] } }
    readonly property real usedId: ({ r: DeviceHub.revision, v: DeviceHub.value("headphones.tuning") }).v
    readonly property int usedIndex: saved.findIndex((s) => s.id === usedId)
    readonly property var used: usedIndex >= 0 ? saved[usedIndex] : null
    function pick(id) { return DeviceHub.use_tuning(id, DeviceHub.value("headphones.tuning.low"), DeviceHub.value("headphones.tuning.high")) }
    // For the self-test, which can't reach inside popups otherwise.
    readonly property alias renamePopup: renameBox
    readonly property alias deletePopup: deleteBox

    Column {
        spacing: 10
        Row {
            spacing: 10
            Rectangle {
                width: tag.implicitWidth + 18; height: 22; radius: 11; anchors.verticalCenter: parent.verticalCenter
                color: Qt.alpha(tuned.t.accent2, 0.2)
                Txt { id: tag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 11; color: tuned.t.accent2 }
            }
            Txt { text: qsTr("Not tried on real Beacn headphones yet, so trust your ears over the chart."); font.pixelSize: 12; color: tuned.t.dim; anchors.verticalCenter: parent.verticalCenter }
        }
        Row {
            spacing: 14
            Column {
                spacing: 8; anchors.verticalCenter: parent.verticalCenter
                Row {
                    spacing: 10
                    Drop {
                        id: list
                        objectName: "tuning:pick"
                        width: 210; implicitHeight: 30; size: 12; textColor: tuned.t.text
                        model: [qsTr("None")].concat(tuned.saved.map((s) => s.name))
                        // Follows the model too: a changed list puts the box
                        // back to its first entry (see KeyDrop.qml).
                        function shownIndex() { return list.model !== undefined ? tuned.usedIndex + 1 : -1 }
                        currentIndex: shownIndex()
                        Accessible.name: qsTr("Listening test to use")
                        onActivated: (i) => { tuned.pick(i === 0 ? 0 : tuned.saved[i - 1].id); list.currentIndex = Qt.binding(list.shownIndex) }
                    }
                    PillButton { objectName: "tuning:new"; height: 30; text: tuned.saved.length === 0 ? qsTr("Take the listening test") : qsTr("New test"); primary: tuned.saved.length === 0; onClicked: tuned.takeTest() }
                }
                // Kept in place (dimmed) with none picked, so nothing jumps.
                Row {
                    spacing: 8; enabled: tuned.used !== null
                    PillButton { objectName: "tuning:results"; height: 28; text: qsTr("See results"); onClicked: tuned.seeResults(tuned.used) }
                    PillButton { objectName: "tuning:rename"; height: 28; text: qsTr("Rename"); onClicked: renameBox.ask() }
                    PillButton { objectName: "tuning:delete"; height: 28; text: qsTr("Delete"); onClicked: deleteBox.open() }
                }
            }
            Row {
                spacing: 4; enabled: tuned.used !== null
                Knob { key: "headphones.tuning.low"; active: tuned.used !== null }
                Knob { key: "headphones.tuning.high"; active: tuned.used !== null }
            }
        }
    }

    Popup {
        id: renameBox
        objectName: "tuningrename"
        parent: list; y: list.height + 6; width: 320; padding: 14; modal: true; focus: true
        background: Rectangle { radius: Math.min(tuned.t.radius, 10); color: tuned.t.popup; border.color: tuned.t.border }
        property real which: 0
        function ask() { which = tuned.used.id; field.text = tuned.used.name; err.text = ""; open(); field.forceActiveFocus(); field.selectAll() }
        function done() { err.text = DeviceHub.rename_tuning(which, field.text); if (err.text === "") close() }
        contentItem: Column {
            spacing: 8
            Txt { text: qsTr("Rename"); font.weight: Font.DemiBold; font.pixelSize: 14 }
            TextField {
                id: field
                objectName: "tuningrename:field"
                width: 290; height: 34; maximumLength: 40
                font.pixelSize: 14; font.family: Theme.font; color: tuned.t.text; selectByMouse: true
                background: Rectangle { radius: Math.min(tuned.t.radius, 8); color: tuned.t.panel2; border.color: field.activeFocus ? tuned.t.accent : tuned.t.border }
                onAccepted: renameBox.done()
            }
            Txt { id: err; objectName: "tuningrename:error"; visible: text !== ""; color: tuned.t.danger; width: 290; wrapMode: Text.WordWrap; font.pixelSize: 12 }
            Row { spacing: 8; x: 290 - width
                PillButton { text: qsTr("Cancel"); onClicked: renameBox.close() }
                PillButton { objectName: "tuningrename:ok"; text: qsTr("Rename"); primary: true; onClicked: renameBox.done() } }
        }
    }
    Popup {
        id: deleteBox
        objectName: "tuningdelete"
        parent: list; y: list.height + 6; width: 320; padding: 14; modal: true; focus: true
        background: Rectangle { radius: Math.min(tuned.t.radius, 10); color: tuned.t.popup; border.color: tuned.t.border }
        contentItem: Column {
            spacing: 10
            Txt { text: tuned.used ? qsTr("Delete “") + tuned.used.name + "”?" : ""; font.weight: Font.DemiBold; font.pixelSize: 14; width: 290; elide: Text.ElideRight }
            Txt { text: qsTr("Its results are gone for good, and your headphones go back to the EQ without it."); color: tuned.t.dim; width: 290; wrapMode: Text.WordWrap; font.pixelSize: 12 }
            Row { spacing: 8; x: 290 - width
                PillButton { text: qsTr("Keep it"); onClicked: deleteBox.close() }
                PillButton { objectName: "tuningdelete:ok"; text: qsTr("Delete"); primary: true; onClicked: { deleteBox.close(); if (tuned.used) DeviceHub.delete_tuning(tuned.used.id) } } }
        }
    }
}

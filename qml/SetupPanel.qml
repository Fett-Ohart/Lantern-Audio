// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Mixer setups on the Mixer page: pick one, make a copy, rename or delete
// it. src/setups.rs keeps them.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Column {
    id: sp
    readonly property var t: Theme.c
    readonly property var names: { try { return JSON.parse(SoundHub.setups_json) } catch (e) { return [] } }
    // "", "new", "rename" or "delete": what's being asked.
    property string ask: ""
    property string trouble: ""
    spacing: 8

    function start(what) { trouble = ""; ask = what; if (what !== "delete") { field.text = what === "rename" ? SoundHub.setup : ""; field.forceActiveFocus(); field.selectAll() } }
    function done() {
        if (ask === "delete") MixState.deleteSetup()
        else {
            trouble = ask === "new" ? MixState.addSetup(field.text) : SoundHub.rename_setup(field.text)
            if (trouble !== "") return
        }
        ask = ""
    }

    Row {
        spacing: 8
        Txt { text: qsTr("Mixer setup"); font.weight: Font.DemiBold }
        Info {
            name: "setups"; anchors.verticalCenter: parent.verticalCenter
            text: qsTr("Keeps the mixer's faders, mutes, routing and channel extras under a name, like one for streaming and one for just you. Changes you make go into the one you're using. Switching changes mutes too, so check your Mic channel after. Your devices' own settings are in Profile, and channel names stay the same everywhere. Experimental: only tried on a test sound system so far.")
        }
        Rectangle {
            objectName: "exp:setups"
            width: setTag.width + 16; height: 22; radius: 11; color: Qt.alpha(sp.t.accent2, 0.18); anchors.verticalCenter: parent.verticalCenter
            Txt { id: setTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 11; color: sp.t.accent2 }
        }
    }
    Drop {
        objectName: "setuppick"
        width: sp.width; implicitHeight: 32; size: 13; textColor: sp.t.text
        model: sp.names
        currentIndex: sp.names.indexOf(SoundHub.setup)
        onActivated: (i) => { if (sp.names[i] !== SoundHub.setup) { sp.ask = ""; MixState.switchSetup(sp.names[i]) } }
    }
    Row {
        visible: sp.ask === ""; spacing: 6
        PillButton { objectName: "setup:new"; text: qsTr("New"); height: 28; onClicked: sp.start("new") }
        PillButton { objectName: "setup:rename"; text: qsTr("Rename"); height: 28; onClicked: sp.start("rename") }
        PillButton { objectName: "setup:delete"; text: qsTr("Delete"); height: 28; enabled: sp.names.length > 1; onClicked: sp.start("delete") }
    }
    TextField {
        id: field
        objectName: "setup:name"
        visible: sp.ask === "new" || sp.ask === "rename"
        width: sp.width; height: 32; maximumLength: 24
        placeholderText: qsTr("Name"); placeholderTextColor: sp.t.faint
        font.pixelSize: 13; font.family: Theme.font; color: sp.t.text; selectByMouse: true
        background: Rectangle { radius: Math.min(sp.t.radius, 8); color: sp.t.panel2; border.color: field.activeFocus ? sp.t.accent : sp.t.border }
        onAccepted: sp.done()
        Keys.onEscapePressed: sp.ask = ""
    }
    Txt {
        visible: text !== ""; width: sp.width; wrapMode: Text.WordWrap; font.pixelSize: 12
        color: sp.trouble !== "" ? sp.t.danger : sp.t.dim
        text: sp.trouble !== "" ? sp.trouble : sp.ask === "new" ? qsTr("It starts as a copy of this one.")
            : sp.ask === "delete" ? qsTr("Delete “%1”? The mixer switches to “%2”.").arg(SoundHub.setup).arg(sp.names.find((n) => n !== SoundHub.setup) || "") : ""
    }
    Row {
        visible: sp.ask !== ""; spacing: 6
        PillButton { objectName: "setup:cancel"; text: qsTr("Cancel"); height: 28; onClicked: { sp.ask = ""; sp.trouble = "" } }
        PillButton { objectName: "setup:ok"; text: sp.ask === "delete" ? qsTr("Delete") : sp.ask === "new" ? qsTr("Create") : qsTr("Rename"); height: 28; primary: true; onClicked: sp.done() }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Where sound goes to and from a Beacn Studio's second USB port: which mix
// is sent out of it, and which channel its sound plays in. This is Lantern
// Audio's own routing through PipeWire; nothing is sent to the Studio for
// it, so it works on either computer (the one on the first port or the one
// on the second). Experimental until a real Studio has been tried.
import QtQuick
import LanternAudio

Column {
    id: box
    spacing: 10
    // Starts the controls' objectNames, so two copies can be told apart.
    property string tag: "port"
    readonly property var t: Theme.c
    readonly property var routes: JSON.parse(SoundHub.port_json || "{}")
    readonly property var mixNames: [qsTr("Your mix"), qsTr("Stream mix"), qsTr("Voice chat mic"), qsTr("Recording 2"), qsTr("Recording 3")]
    Grid {
        columns: 2; columnSpacing: 16; rowSpacing: 8
        Txt { text: qsTr("Send to the second port"); height: 30; verticalAlignment: Text.AlignVCenter }
        Drop {
            objectName: box.tag + ":out"
            width: 220; implicitHeight: 30; size: 12; textColor: box.t.text
            model: [qsTr("Nothing")].concat(box.mixNames)
            currentIndex: (box.routes.outMix === undefined ? -1 : box.routes.outMix) + 1
            onActivated: (i) => SoundHub.pick_port_out(i - 1)
        }
        Txt { text: qsTr("Play the second port's sound in"); height: 30; verticalAlignment: Text.AlignVCenter }
        Drop {
            objectName: box.tag + ":in"
            width: 220; implicitHeight: 30; size: 12; textColor: box.t.text
            model: [qsTr("Nowhere")].concat(MixState.places.map((p) => p.name))
            currentIndex: MixState.places.findIndex((p) => p.i === box.routes.inChannel) + 1
            onActivated: (i) => SoundHub.pick_port_in(i === 0 ? -1 : MixState.places[i - 1].i)
        }
    }
    Txt {
        objectName: box.tag + ":routenote"
        width: parent.width; wrapMode: Text.Wrap; font.pixelSize: 12
        color: box.routes.echo || box.routes.rate === 48000 ? box.t.danger : box.t.dim
        visible: text !== ""
        text: box.routes.found && box.routes.rate === 48000 ? qsTr("Sample rate is set to 48 kHz in Settings, so the second port's sound may stop. Automatic or 96 kHz there fixes it.")
              : SoundHub.state !== "on" ? qsTr("Sending and playing the second port's sound works once Lantern Audio's channels are added to your sound settings. You can do that in Settings.")
              : !box.routes.found ? qsTr("Your computer's sound settings don't show the Studio's second port yet. Pick the Studio's \"Link\" profile in your sound settings (older Linux versions don't have it).")
              : box.routes.echo ? qsTr("The channel the second port plays in is ticked for the mix you send to it, so the second computer hears itself. Take it out under Who hears what, or pick another channel or mix.")
              : ""
    }
    Txt {
        objectName: box.tag + ":rate"
        visible: box.routes.found && box.routes.rate === 96000
        text: qsTr("Your computer's sound runs at 96 kHz while the second port is plugged in, which the Studio needs.")
        width: parent.width; wrapMode: Text.Wrap; font.pixelSize: 12; color: box.t.dim
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Routing page: the whole grid of which channel goes to which mix, and
// where each mix plays. The same grid is under the mixer; both read
// MixState, so a tick on one shows on the other at once.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    readonly property var t: Theme.c
    readonly property var outputs: [qsTr("Desk headset"), qsTr("Speakers"), qsTr("Stream software"), qsTr("Voice chat app"), qsTr("Recorder")]
    property var playsOn: [0, 2, 3, 4, 4]
    // Outside demo mode only Your mix plays on a device: the listening
    // device picked on the Mixer page. The other mixes are mics for apps.
    readonly property string listenLabel: {
        if (SoundHub.listen_gone) return qsTr("Not plugged in")
        if (SoundHub.listen_on === "") return qsTr("No device yet")
        var a = []
        try { a = JSON.parse(SoundHub.outputs_json) } catch (e) {}
        var o = Array.isArray(a) ? a.find(x => x.name === SoundHub.listen_on) : undefined
        return o && o.label ? o.label : SoundHub.listen_on
    }
    contentWidth: Math.max(width, 1220); contentHeight: Math.max(height, 560, portPanel.visible ? portPanel.y + portPanel.height + 24 : 0)
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.horizontal: ScrollBar { policy: page.contentWidth > page.width ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    Txt { x: 24; y: 18; text: qsTr("Routing"); font.pixelSize: 24; font.weight: Font.Bold }
    Txt { x: 24; y: 52; text: qsTr("Tick a box to send a channel to a mix. Main Out is always the sum of what you tick."); color: page.t.dim }

    Panel {
        objectName: "routinggrid"
        x: 24; y: 86; width: 1180; height: MixState.routes.count * 56 + 70
        // Column titles: the channels after Main Out
        Row {
            x: 260; y: 16
            Repeater {
                model: MixState.chans
                Item {
                    required property int index; required property string name; required property int colorSlot
                    visible: index > 0 && !MixState.gone[index]; width: visible ? 80 : 0; height: 24
                    Rectangle { anchors.horizontalCenter: parent.horizontalCenter; y: 0; width: 18; height: 3; radius: 2; color: page.t.chan[colorSlot % page.t.chan.length] }
                    Txt { anchors.horizontalCenter: parent.horizontalCenter; y: 6; width: 76; text: name; horizontalAlignment: Text.AlignHCenter
                        font.pixelSize: 12; font.weight: Font.DemiBold; elide: Text.ElideRight }
                }
            }
        }
        Txt { x: 920; y: 22; text: qsTr("Plays on"); font.pixelSize: 12; font.weight: Font.DemiBold; color: page.t.dim }
        Column {
            x: 16; y: 52; spacing: 8
            Repeater {
                model: MixState.routes
                Rectangle {
                    id: rr
                    required property int index; required property string name; required property string about; required property string on
                    width: 1148; height: 48; radius: Math.min(page.t.radius, 10)
                    color: index % 2 ? "transparent" : Qt.alpha(page.t.text, 0.03)
                    Column {
                        x: 10; anchors.verticalCenter: parent.verticalCenter; width: 230
                        Txt { text: rr.name; font.weight: Font.DemiBold }
                        Txt { text: rr.about; font.pixelSize: 11; color: page.t.dim; width: 230; elide: Text.ElideRight }
                    }
                    Row {
                        x: 244; anchors.verticalCenter: parent.verticalCenter
                        Repeater { model: 8
                            RouteCell { required property int index; visible: !MixState.gone[index + 1]; route: rr.index; chan: index + 1; active: rr.on.charAt(index) === "1" } }
                    }
                    Drop {
                        x: 904; anchors.verticalCenter: parent.verticalCenter; width: 230; implicitHeight: 30; size: 12; textColor: page.t.text
                        objectName: "playson:" + rr.index
                        model: page.demo ? page.outputs : [rr.index === 0 ? page.listenLabel : qsTr("Not played here")]
                        currentIndex: page.demo ? page.playsOn[rr.index] : 0
                        onActivated: (i) => { var p = page.playsOn.slice(); p[rr.index] = i; page.playsOn = p }
                    }
                }
            }
        }
    }
    // A Beacn Studio's second port, on either computer: shown when its
    // sound devices are there.
    Panel {
        id: portPanel
        objectName: "routingport"
        readonly property bool found: !!JSON.parse(SoundHub.port_json || "{}").found
        visible: found && !page.demo
        x: 24; y: 86 + MixState.routes.count * 56 + 124; width: 1180; height: portBox.height + 58
        Row {
            x: 16; y: 14; spacing: 8
            Txt { text: qsTr("Beacn Studio second port"); font.pixelSize: 14; font.weight: Font.DemiBold; anchors.verticalCenter: parent.verticalCenter }
            Rectangle {
                width: rTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18); anchors.verticalCenter: parent.verticalCenter
                Txt { id: rTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 11; color: page.t.accent2 }
            }
        }
        PortRoutes { id: portBox; tag: "routingport"; x: 16; y: 46; width: parent.width - 32 }
    }
    Txt {
        x: 24; y: 86 + MixState.routes.count * 56 + 84; width: 1100; wrapMode: Text.WordWrap; color: page.t.faint; font.pixelSize: 12
        text: page.demo ? qsTr("Demo mode: the outputs under Plays on are pretend. Your ticks still change your real sound when Lantern Audio's channels are on in Settings.")
                        : qsTr("Your mix plays on the listening device you pick on the Mixer page. The other mixes can't be sent to an output from here yet.")
    }
}

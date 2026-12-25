// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// An EQ graph with the picked band's controls under it. Used for the mic
// EQ and for each ear's headphone EQ. With `mirror` set, every change goes
// to that EQ too (one EQ for both ears).
import QtQuick
import LanternAudio

Column {
    id: ed
    property string prefix: "eq"
    property string mirror: ""
    property string voice: ""           // see EqGraph
    property bool live: false           // see EqGraph
    readonly property var t: Theme.c
    readonly property alias graph: graph
    readonly property string bandKey: prefix + ".band" + graph.picked + "."
    readonly property string mirrorKey: mirror === "" ? "" : mirror + ".band" + graph.picked + "."
    function also(what) { return mirrorKey === "" ? "" : mirrorKey + what }
    spacing: 12

    EqGraph { id: graph; prefix: ed.prefix; mirror: ed.mirror; voice: ed.voice; live: ed.live; width: ed.width; height: 230 }
    Row {
        spacing: 14
        Column {
            spacing: 8; anchors.verticalCenter: parent.verticalCenter
            Txt { text: qsTr("Band ") + graph.picked; font.weight: Font.DemiBold }
            Toggle { key: ed.bandKey + "on"; alsoKey: ed.also("on"); label: qsTr("On") }
        }
        Column {
            spacing: 8; anchors.verticalCenter: parent.verticalCenter
            Txt { text: qsTr("Shape"); font.pixelSize: 11; color: ed.t.dim }
            KeyDrop { key: ed.bandKey + "type"; alsoKey: ed.also("type"); width: 140 }
        }
        Knob { key: ed.bandKey + "freq"; alsoKey: ed.also("freq") }
        // Cuts and notches have no gain of their own.
        Knob { key: ed.bandKey + "gain"; alsoKey: ed.also("gain"); active: graph.hasGain(graph.values[graph.picked - 1].type) }
        Knob { key: ed.bandKey + "q"; alsoKey: ed.also("q") }
    }
}

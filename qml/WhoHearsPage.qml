// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Who hears what: which channel goes to which mix, as a map with lines or
// as tick boxes. The tick boxes are under the mixer too. All of them read
// MixState, so a change in one shows in the others at once.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    property bool asBoxes: false       // the tick boxes, not the map
    signal viewPicked(bool boxes)
    readonly property var t: Theme.c
    contentWidth: Math.max(width, 820); contentHeight: Math.max(height, col.height + 48)
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.horizontal: ScrollBar { policy: page.contentWidth > page.width ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    // The mixes in the words of who hears them, in MixState.routes' order.
    // `about` says where the sound comes out.
    readonly property var who: [
        { name: MixState.whoNames[0], pic: "ear", ink: t.accent, about: "" },
        { name: MixState.whoNames[1], pic: "stream", ink: t.accent2, about: qsTr("In OBS, pick the mic \"Stream mix\"") },
        { name: MixState.whoNames[2], pic: "chat", ink: t.chan[4], about: qsTr("In Discord, pick the mic \"Voice chat mic\"") },
        { name: MixState.whoNames[3], pic: "rec", ink: t.chan[3], about: qsTr("An extra track, the mic \"Recording 2\"") },
        { name: MixState.whoNames[4], pic: "rec", ink: t.chan[7], about: qsTr("An extra track, the mic \"Recording 3\"") }]
    readonly property var apps: MixState.appsShown(demo)
    // The channels in the mixer's order, without the ones taken away.
    readonly property var shownChans: MixState.order.filter((i) => i > 0 && !MixState.gone[i])
    // The channel picked on the map; Mic when it has gone.
    property int picked: 5
    readonly property int chan: MixState.gone[picked] ? 1 : picked
    // Everything the lines depend on, so they're drawn again when it changes.
    property int stamp: 0
    Connections { target: MixState.routes; function onDataChanged() { page.stamp++ } }
    Connections { target: MixState.chans; function onDataChanged() { page.stamp++ } }
    function nameOf(i) { return ({ s: stamp, n: MixState.names, v: MixState.chans.get(i).name }).v }
    function hears(r, i) { return ({ s: stamp, v: MixState.routed(r, i) }).v }

    component Pic: EasyIcon { width: 22; height: 22 }

    Column {
        id: col
        x: 24; y: 14; width: page.contentWidth - 48; spacing: 16
        Item {
            width: parent.width; height: 58
            Txt { id: head; text: qsTr("Who hears what"); font.pixelSize: 26; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
            Txt { objectName: "whohears:about"; readonly property bool off: !page.demo && !SoundHub.enabled
                anchors.top: head.bottom; anchors.topMargin: 3; width: parent.width - views.width - 20; elide: Text.ElideRight; font.pixelSize: 14; color: off ? page.t.danger : page.t.dim
                text: off ? qsTr("Lantern's channels are off, so this does nothing yet. Turn them on, on the Mixer page.") : page.asBoxes ? qsTr("Tick who should hear each channel.") : qsTr("Press a channel, then press who should hear it.") }
            EasyPick {
                id: views
                objectName: "whoview"
                anchors.right: parent.right; y: 4
                says: qsTr("Show as")
                choices: [qsTr("Map"), qsTr("Tick boxes")]
                current: page.asBoxes ? 1 : 0
                onPicked: (i) => page.viewPicked(i === 1)
            }
        }

        // ---- The map ----
        Item {
            id: map
            objectName: "whomap"
            visible: !page.asBoxes
            readonly property real leftWide: Math.min(400, width * 0.36)
            readonly property real rightWide: Math.min(340, width * 0.32)
            readonly property real room: page.height - 116 - (page.demo ? 36 : 0) - (portPanel.visible ? portPanel.height + 16 : 0)
            readonly property real rowStep: Math.max(62, Math.min(80, (room + 10) / page.shownChans.length))
            readonly property real whoStep: Math.max(118, Math.min(128, (room + 12) / page.who.length))
            width: parent.width; height: Math.max(page.shownChans.length * rowStep - 10, page.who.length * whoStep - 12)
            Canvas {
                id: lines
                x: map.leftWide; width: map.width - map.leftWide - map.rightWide; height: map.height
                readonly property string follows: [page.stamp, page.chan, page.shownChans, map.rowStep, map.whoStep, Theme.name, map.visible].join()
                onFollowsChanged: requestPaint()
                onPaint: {
                    const g = getContext("2d")
                    g.reset(); g.lineCap = "round"
                    // Where each line starts and ends: side by side, so no
                    // two lie on each other.
                    const out = page.shownChans.map((i) => page.who.map((w, r) => r).filter((r) => MixState.routed(r, i)))
                    const into = page.who.map((w, r) => page.shownChans.filter((i) => MixState.routed(r, i)))
                    const draw = (bold) => page.shownChans.forEach((i, row) => {
                        if ((i === page.chan) !== bold) return
                        out[row].forEach((r, k) => {
                            const y0 = row * map.rowStep + (map.rowStep - 10) / 2 + (k - (out[row].length - 1) / 2) * 9
                            const n = into[r].length, y1 = r * map.whoStep + (map.whoStep - 12) / 2 + (into[r].indexOf(i) - (n - 1) / 2) * Math.min(10, (map.whoStep - 34) / n)
                            g.strokeStyle = page.who[r].ink; g.globalAlpha = bold ? 1 : 0.38; g.lineWidth = bold ? 5 : 2.5
                            g.beginPath(); g.moveTo(2, y0); g.bezierCurveTo(width * 0.5, y0, width * 0.5, y1, width - 2, y1); g.stroke()
                        })
                    })
                    draw(false); draw(true)
                }
            }
            Repeater {
                model: page.shownChans
                Rectangle {
                    id: from
                    required property int modelData
                    required property int index
                    readonly property bool on: modelData === page.chan
                    readonly property string said: page.nameOf(modelData)
                    // Muted: the line is there and still nobody hears it.
                    readonly property string quiet: {
                        page.stamp
                        if (MixState.quietText(modelData) !== "") return MixState.quietText(modelData)
                        const c = MixState.chans.get(modelData)
                        return c.youMuted && c.streamMuted ? qsTr("Muted everywhere") : c.youMuted && page.hears(0, modelData) ? qsTr("Muted for you") : c.streamMuted ? qsTr("Muted for everyone else") : ""
                    }
                    readonly property var playing: page.apps[modelData] || []
                    objectName: "whochan:" + modelData
                    y: index * map.rowStep; width: map.leftWide; height: map.rowStep - 10; radius: 14
                    color: on || fromArea.containsMouse ? page.t.panel2 : page.t.panel
                    border.width: on ? 2 : 0; border.color: page.t.text
                    function go() { page.picked = modelData }
                    Column {
                        x: 20; width: parent.width - 40; anchors.verticalCenter: parent.verticalCenter; spacing: 1
                        Txt { width: parent.width; elide: Text.ElideRight; text: from.said; font.pixelSize: 16; font.weight: Font.Bold }
                        Txt { width: parent.width; elide: Text.ElideRight; font.pixelSize: 13; color: from.quiet !== "" ? page.t.danger : page.t.dim
                            text: from.quiet !== "" ? from.quiet : from.playing.length > 0 ? from.playing.join(", ") : from.modelData === 1 ? qsTr("Your voice") : qsTr("No apps yet") }
                    }
                    MouseArea { id: fromArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: from.go() }
                    activeFocusOnTab: true
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: said
                    Accessible.description: {
                        const h = page.who.filter((w, r) => page.hears(r, modelData)).map((w) => w.name)
                        return (h.length > 0 ? qsTr("Heard by: %1").arg(h.join(", ")) : qsTr("Nobody hears it")) + (quiet !== "" ? ". " + quiet : "")
                    }
                    Accessible.checkable: true
                    Accessible.checked: on
                    Accessible.onPressAction: go()
                    Keys.onSpacePressed: go()
                    Keys.onReturnPressed: go()
                    Keys.onEnterPressed: go()
                    Rectangle { visible: from.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 18; color: "transparent"; border.width: 2; border.color: page.t.accent }
                }
            }
            Repeater {
                model: page.who
                Rectangle {
                    id: to
                    required property var modelData
                    required property int index
                    readonly property bool on: page.hears(index, page.chan)
                    objectName: "who:" + index
                    x: map.width - map.rightWide; y: index * map.whoStep; width: map.rightWide; height: map.whoStep - 12; radius: 16
                    color: toArea.containsMouse ? page.t.panel2 : page.t.panel
                    border.width: 2; border.color: on ? modelData.ink : page.t.border
                    function flip() { MixState.setRouted(index, page.chan, !on) }
                    MouseArea { id: toArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: to.flip() }
                    Pic { id: pic; x: 16; y: 14; name: to.modelData.pic; color: to.modelData.ink }
                    Column {
                        x: 48; y: 11; width: parent.width - x - 52
                        Txt { width: parent.width; elide: Text.ElideRight; text: to.modelData.name; font.pixelSize: 16; font.weight: Font.Bold }
                        Txt { width: parent.width; elide: Text.ElideRight; font.pixelSize: 13; color: to.on ? page.t.text : page.t.dim
                            text: (to.on ? qsTr("Hears %1") : qsTr("Doesn't hear %1")).arg(page.nameOf(page.chan)) }
                    }
                    Rectangle {
                        anchors.right: parent.right; anchors.rightMargin: 14; y: 13; width: 26; height: 26; radius: 8
                        color: to.on ? to.modelData.ink : "transparent"; border.width: 2; border.color: to.on ? to.modelData.ink : page.t.faint
                        Pic { visible: to.on; anchors.centerIn: parent; width: 18; height: 18; name: "check"; color: page.t.light ? "#ffffff" : "#10151d" }
                    }
                    ListenPick { objectName: "wholisten"; visible: to.index === 0; demo: page.demo; x: 14; width: parent.width - 28; implicitHeight: 32; anchors.bottom: parent.bottom; anchors.bottomMargin: 10 }
                    Txt { visible: to.index > 0; x: 16; width: parent.width - 32; elide: Text.ElideRight; anchors.bottom: parent.bottom; anchors.bottomMargin: 14; text: to.modelData.about; font.pixelSize: 12; color: page.t.dim }
                    activeFocusOnTab: true
                    Accessible.role: Accessible.CheckBox
                    Accessible.name: qsTr("%1: hears %2").arg(modelData.name).arg(page.nameOf(page.chan))
                    Accessible.description: modelData.about
                    Accessible.checkable: true
                    Accessible.checked: on
                    Accessible.onPressAction: flip()
                    Accessible.onToggleAction: flip()
                    Keys.onSpacePressed: flip()
                    Keys.onReturnPressed: flip()
                    Keys.onEnterPressed: flip()
                    Rectangle { visible: to.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 20; color: "transparent"; border.width: 2; border.color: page.t.accent }
                }
            }
        }

        // ---- The tick boxes ----
        Panel {
            id: grid
            objectName: "whoboxes"
            visible: page.asBoxes
            readonly property real nameWide: Math.min(330, width * 0.32)
            readonly property real cell: (width - nameWide - 24) / Math.max(1, page.shownChans.length)
            width: parent.width; height: 62 + page.who.length * 66 + 10
            Row {
                x: grid.nameWide; y: 22
                Repeater {
                    model: page.shownChans
                    Txt { required property int modelData; width: grid.cell; text: page.nameOf(modelData); horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; font.pixelSize: 14; font.weight: Font.DemiBold }
                }
            }
            Repeater {
                model: page.who
                Item {
                    id: line
                    required property var modelData
                    required property int index
                    y: 56 + index * 66; width: grid.width; height: 66
                    Rectangle { x: 16; width: parent.width - 32; height: 1; color: page.t.border; opacity: 0.6 }
                    Pic { x: 20; anchors.verticalCenter: parent.verticalCenter; name: line.modelData.pic; color: line.modelData.ink }
                    Column {
                        x: 54; width: grid.nameWide - x - 8; anchors.verticalCenter: parent.verticalCenter; spacing: 1
                        Txt { width: parent.width; elide: Text.ElideRight; text: line.modelData.name; font.pixelSize: 16; font.weight: Font.Bold }
                        Txt { visible: line.index > 0; width: parent.width; elide: Text.ElideRight; text: line.modelData.about; font.pixelSize: 12; color: page.t.dim }
                        ListenPick { visible: line.index === 0; demo: page.demo; width: parent.width - 10; implicitHeight: 30 }
                    }
                    Row {
                        x: grid.nameWide; anchors.verticalCenter: parent.verticalCenter
                        Repeater {
                            model: page.shownChans
                            RouteCell { required property int modelData; width: grid.cell; height: 44; route: line.index; chan: modelData; active: page.hears(line.index, modelData) }
                        }
                    }
                }
            }
        }

        // A Beacn Studio's second port, on either computer: shown when its
        // sound devices are there.
        Panel {
            id: portPanel
            objectName: "whoport"
            readonly property bool found: !!JSON.parse(SoundHub.port_json || "{}").found
            visible: found && !page.demo
            width: parent.width; height: portBox.height + 66
            Row {
                x: 20; y: 16; spacing: 10
                Txt { text: qsTr("Beacn Studio second port"); font.pixelSize: 16; font.weight: Font.Bold; anchors.verticalCenter: parent.verticalCenter }
                Rectangle {
                    width: rTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18); anchors.verticalCenter: parent.verticalCenter
                    Txt { id: rTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 12; color: page.t.accent2 }
                }
            }
            PortRoutes { id: portBox; tag: "whoport"; x: 20; y: 50; width: parent.width - 40 }
        }
        Txt {
            visible: page.demo
            width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim; font.pixelSize: 13
            text: qsTr("The devices and apps here are pretend. What you change still changes your real sound if Lantern's channels are switched on in Settings.")
        }
    }
}

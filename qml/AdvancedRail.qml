// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Advanced view's pages, at the left, in three groups. A wide window
// shows each name beside its drawing; a narrow one shows it underneath, and
// a short narrow one only on hover.
import QtQuick
import LanternAudio

Rectangle {
    id: rail
    property int page: 0
    property bool wide: true
    property var win: null
    property bool demo: false
    property bool canHide: false       // the hide-to-the-tray button
    property bool waits: false         // files wait for an answer on Other PCs
    signal picked(int page)
    readonly property var t: Theme.c
    width: wide ? 196 : 76; color: t.rail
    // A page's number is its place in Main.qml; the order here is only the
    // order on screen. [drawing, name, page number, short name]
    readonly property var pages: [
        ["", qsTr("Sound")],
        ["mixer", qsTr("Mixer"), 0], ["strip", qsTr("Channels"), 2], ["route", qsTr("Who hears what"), 5, qsTr("Who hears")], ["rec", qsTr("Recording and sounds"), 8, qsTr("Recording")],
        ["", qsTr("Your gear")],
        ["usb", qsTr("Devices"), 1], ["mic", qsTr("Mic"), 3], ["ear", qsTr("Headphones"), 4],
        ["", qsTr("More")],
        ["pcs", qsTr("Other PCs"), 7], ["gear", qsTr("Settings"), 6], ["flask", qsTr("Experimental"), 9]]
    readonly property var shownPages: wide ? pages : pages.filter((p) => p[0] !== "")

    component Pic: Canvas {
        property string name: ""
        property color ink: rail.t.dim
        width: 22; height: 22
        onNameChanged: requestPaint()
        onInkChanged: requestPaint()
        onPaint: {
            const g = getContext("2d")
            g.reset(); g.scale(width / 24, width / 24)
            g.strokeStyle = ink; g.lineWidth = 1.8; g.lineCap = "round"; g.lineJoin = "round"
            g.beginPath(); g.path = Look.paths[name] || ""; g.stroke()
        }
    }
    component Ring: Rectangle {
        anchors.fill: parent; anchors.margins: -3; radius: parent.radius + 3
        color: "transparent"; border.width: 2; border.color: rail.t.accent
    }

    Item {
        x: rail.wide ? 22 : (rail.width - width) / 2; y: rail.wide ? 16 : 14; width: 28; height: 28
        Pic { anchors.fill: parent; name: "lantern"; ink: rail.t.text }
        Pic { anchors.fill: parent; name: "flame"; ink: rail.t.accent }
        Txt { visible: rail.wide; x: 38; anchors.verticalCenter: parent.verticalCenter; text: qsTr("Lantern"); font.pixelSize: 16; font.weight: Font.ExtraBold }
    }
    // With our own title bar, the top of the rail moves the window too.
    Item {
        visible: rail.win !== null && rail.win.ownBar
        width: parent.width; height: 50
        DragHandler { target: null; onActiveChanged: if (active) rail.win.startSystemMove() }
        TapHandler { onDoubleTapped: rail.win.maximizeButton() }
    }
    Column {
        id: nav
        // The page buttons stand between the lantern and what's at the foot.
        // In a short window they get smaller, so the last is never covered.
        readonly property int names: 10
        readonly property real room: rail.height - y - foot.height - foot.anchors.bottomMargin - 10
        readonly property int full: rail.wide ? 42 : 56
        readonly property int gap: room < names * (full + 6) + (rail.wide ? 90 : 0) ? 2 : rail.wide ? 4 : 8
        readonly property real forNames: room - (rail.wide ? 3 * 28 : 0) - gap * rail.shownPages.length
        readonly property int itemSize: Math.max(rail.wide ? 28 : 34, Math.min(full, Math.floor(forNames / names)))
        x: rail.wide ? 12 : 10; y: rail.wide ? 56 : 52; width: rail.width - 2 * x; spacing: gap
        Repeater {
            model: rail.shownPages
            Item {
                id: entry
                required property var modelData
                readonly property bool heading: modelData[0] === ""
                readonly property int pageNo: heading ? -1 : modelData[2]
                readonly property bool on: !heading && pageNo === rail.page
                objectName: heading ? "" : "nav:" + pageNo
                width: nav.width; height: heading ? 28 : nav.itemSize
                Txt { visible: entry.heading; x: 12; anchors.bottom: parent.bottom; anchors.bottomMargin: 3; text: entry.heading ? entry.modelData[1] : ""; font.pixelSize: 12; font.weight: Font.DemiBold; color: rail.t.dim }
                // The narrow rail's names stand under their drawings.
                readonly property bool under: !heading && !rail.wide && height >= 46
                Rectangle {
                    id: box
                    visible: !entry.heading; anchors.fill: parent; radius: 12
                    color: entry.on ? rail.t.navOn : hover.containsMouse ? rail.t.panel : "transparent"
                    Pic { name: entry.heading ? "" : entry.modelData[0]; ink: entry.on ? rail.t.accent : rail.t.dim
                        x: rail.wide ? 12 : (box.width - width) / 2; y: entry.under ? 7 : (box.height - height) / 2 }
                    Txt {
                        objectName: "navname"
                        visible: rail.wide || entry.under
                        text: entry.heading ? "" : rail.wide ? entry.modelData[3] === undefined || entry.pageNo === 5 ? entry.modelData[1] : entry.modelData[3] : entry.modelData[3] || entry.modelData[1]
                        x: rail.wide ? 43 : -8; y: rail.wide ? (box.height - height) / 2 : box.height - height - 6
                        width: rail.wide ? box.width - x - 8 : box.width + 16; horizontalAlignment: rail.wide ? Text.AlignLeft : Text.AlignHCenter; elide: Text.ElideRight
                        // A longer word gets a little smaller rather than cut.
                        fontSizeMode: Text.HorizontalFit; minimumPixelSize: rail.wide ? 11 : 9
                        font.pixelSize: rail.wide ? 15 : 11; font.weight: entry.on ? Font.Bold : Font.DemiBold
                        color: entry.on ? rail.t.text : rail.t.dim
                    }
                    Rectangle { id: dot; objectName: entry.pageNo === 7 ? "nav:waits" : ""; visible: rail.waits && entry.pageNo === 7; width: 10; height: 10; radius: 5; color: rail.t.accent; x: rail.wide ? box.width - 22 : box.width / 2 + 10; y: rail.wide ? (box.height - height) / 2 : 5 }
                    MouseArea { id: hover; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: rail.picked(entry.pageNo) }
                    Tip { area: hover; text: rail.wide || entry.under || entry.heading ? "" : entry.modelData[1]; x: box.width + 10; y: (box.height - height) / 2 }
                    Ring { visible: entry.activeFocus }
                }
                // Tab reaches each page button, Space or Enter opens it.
                activeFocusOnTab: !heading
                Accessible.role: heading ? Accessible.Heading : Accessible.PageTab
                Accessible.name: modelData[1] + (dot.visible ? ", " + qsTr("a file is waiting") : "")
                Accessible.selected: on
                Accessible.onPressAction: if (!heading) rail.picked(pageNo)
                Keys.onSpacePressed: rail.picked(pageNo)
                Keys.onReturnPressed: rail.picked(pageNo)
                Keys.onEnterPressed: rail.picked(pageNo)
            }
        }
    }
    component FootButton: Rectangle {
        id: fb
        property string pic: ""
        property string words: ""
        property string says: words
        property color ink: rail.t.dim
        property color fill: "transparent"
        signal clicked()
        width: foot.width; height: rail.wide ? 36 : 30; radius: 12
        color: fbArea.containsMouse ? rail.t.navOn : fill
        Pic { visible: rail.wide || fb.words === ""; name: fb.pic; ink: fb.ink; width: 20; height: 20; x: rail.wide ? 12 : (fb.width - width) / 2; anchors.verticalCenter: parent.verticalCenter }
        Txt { x: rail.wide ? 43 : 2; width: fb.width - x - (rail.wide ? 8 : 2); horizontalAlignment: rail.wide ? Text.AlignLeft : Text.AlignHCenter; elide: Text.ElideRight
            anchors.verticalCenter: parent.verticalCenter; text: fb.words; font.pixelSize: rail.wide ? 14 : 11; font.weight: Font.DemiBold; color: fb.ink }
        MouseArea { id: fbArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: fb.clicked() }
        Tip { area: fbArea; text: rail.wide && fb.says === fb.words ? "" : fb.says }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: says
        Accessible.onPressAction: fb.clicked()
        Keys.onSpacePressed: fb.clicked()
        Keys.onReturnPressed: fb.clicked()
        Keys.onEnterPressed: fb.clicked()
        Ring { visible: fb.activeFocus }
    }
    Column {
        id: foot
        anchors.bottom: parent.bottom; anchors.bottomMargin: 14; x: nav.x; width: nav.width; spacing: 6
        // Hide to the tray: the way to "minimize to tray" on desktops that
        // don't tell apps about their own minimize button.
        FootButton { objectName: "hidebutton"; visible: rail.canHide; pic: "down"; words: rail.wide ? qsTr("Hide in the tray") : ""; says: qsTr("Hide in the tray"); onClicked: rail.win.hideToTray() }
        // Recording, or keeping a replay: in sight on every page, and a
        // press goes to where it's turned off.
        FootButton {
            objectName: "recbadge"
            visible: Recording.recording || Recording.replaying
            readonly property string clock: Math.floor(Recording.seconds / 60) + ":" + String(Recording.seconds % 60).padStart(2, "0")
            pic: "rec"; ink: Recording.recording ? rail.t.danger : rail.t.accent; fill: Qt.alpha(ink, 0.16)
            words: Recording.recording ? (rail.wide ? qsTr("Recording %1").arg(clock) : clock) : rail.wide ? qsTr("Replay is on") : qsTr("Replay")
            says: Recording.recording ? qsTr("Recording") : qsTr("Instant replay is on")
            onClicked: rail.picked(8)
        }
        Txt { objectName: "demobadge"; visible: rail.demo; width: parent.width; leftPadding: rail.wide ? 12 : 0; horizontalAlignment: rail.wide ? Text.AlignLeft : Text.AlignHCenter
            text: rail.wide ? qsTr("Pretend sound and gear") : qsTr("Demo"); font.pixelSize: 12; font.weight: Font.DemiBold; color: rail.t.accent2; wrapMode: Text.WordWrap }
    }
}

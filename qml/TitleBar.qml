// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Our own title bar (Settings > Window and tray > Title bar, on by default).
// Drag it to move the window, double-click it to maximize, and use our own
// minimize, maximize and close buttons. Because the buttons are ours, the
// minimize button can hide the window to the tray even on Wayland, where the
// desktop never tells apps about its own minimize button.
import QtQuick
import QtQuick.Window
import LanternAudio

Item {
    id: bar
    property var win
    signal minimizeClicked()
    signal maximizeClicked()
    signal closeClicked()
    readonly property var t: Theme.c
    readonly property bool maximized: win !== undefined && win !== null && win.visibility === Window.Maximized
    height: 34
    property real textLeft: 16      // where the window's name may start

    // Moving the window: the desktop does the actual move, so it snaps and
    // tiles like any other window.
    DragHandler {
        target: null
        grabPermissions: PointerHandler.CanTakeOverFromAnything
        onActiveChanged: if (active && bar.win) bar.win.startSystemMove()
    }
    TapHandler {
        acceptedButtons: Qt.LeftButton
        onDoubleTapped: bar.maximizeClicked()
    }

    Txt {
        objectName: "titletext"
        x: bar.textLeft; width: Math.max(0, buttons.x - x - 12); elide: Text.ElideRight
        anchors.verticalCenter: parent.verticalCenter
        text: bar.win ? bar.win.title : ""
        font.pixelSize: 12
        color: bar.t.faint
    }

    Row {
        id: buttons
        anchors.right: parent.right
        anchors.top: parent.top
        WinButton { objectName: "tb:min"; kind: "min"; tip: qsTr("Minimize"); onClicked: bar.minimizeClicked() }
        WinButton { objectName: "tb:max"; kind: bar.maximized ? "restore" : "max"; tip: bar.maximized ? qsTr("Restore") : qsTr("Maximize"); onClicked: bar.maximizeClicked() }
        WinButton { objectName: "tb:close"; kind: "close"; tip: qsTr("Close"); danger: true; onClicked: bar.closeClicked() }
    }

    component WinButton: Rectangle {
        id: b
        property string kind
        property string tip
        readonly property MouseArea hover: area
        property bool danger: false
        signal clicked()
        width: 46; height: 34
        color: area.containsMouse
               ? (danger ? bar.t.closeBg : Qt.alpha(bar.t.text, area.pressed ? 0.16 : 0.09))
               : "transparent"
        readonly property color ink: area.containsMouse && danger ? bar.t.closeInk : (area.containsMouse ? bar.t.text : bar.t.dim)
        Accessible.role: Accessible.Button
        Accessible.name: tip
        Accessible.onPressAction: b.clicked()
        Canvas {
            id: glyph
            anchors.centerIn: parent
            width: 12; height: 12
            readonly property string kind: b.kind
            readonly property color ink: b.ink
            onKindChanged: requestPaint()
            onInkChanged: requestPaint()
            onPaint: {
                var g = getContext("2d")
                g.reset()
                g.strokeStyle = ink
                g.lineWidth = 1.2
                g.beginPath()
                if (kind === "min") { g.moveTo(1, 6.5); g.lineTo(11, 6.5) }
                else if (kind === "max") { g.rect(1.5, 1.5, 9, 9) }
                else if (kind === "restore") {
                    g.rect(1.5, 3.5, 7, 7)
                    g.moveTo(3.5, 3.5); g.lineTo(3.5, 1.5); g.lineTo(10.5, 1.5); g.lineTo(10.5, 8.5); g.lineTo(8.5, 8.5)
                } else { g.moveTo(1.5, 1.5); g.lineTo(10.5, 10.5); g.moveTo(10.5, 1.5); g.lineTo(1.5, 10.5) }
                g.stroke()
            }
        }
        MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; onClicked: b.clicked() }
        Tip { area: b.hover; text: b.tip }
    }
}

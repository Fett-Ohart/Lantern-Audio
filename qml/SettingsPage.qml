// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Settings: art style, what the window's buttons do, which title bar, and
// demo mode. All saved for next time. The credit for the icons and font is
// at the bottom.
import QtQuick
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    signal demoToggled(bool on)
    property string closeAction: "tray"
    property string minimizeAction: "tray"
    property bool startInTray: false
    property bool trayWorks: true
    signal closeActionPicked(string action)
    signal minimizeActionPicked(string action)
    signal startInTrayPicked(bool on)
    property bool startAtLogin: false
    property string loginError: ""
    signal startAtLoginPicked(bool on)
    property bool ownTitleBar: true
    signal ownTitleBarPicked(bool on)
    readonly property bool wayland: Qt.platform.pluginName === "wayland"
    readonly property var t: Theme.c
    contentHeight: col.height + 40; clip: true

    Column {
        id: col
        x: 24; y: 20; spacing: 10; width: page.width - 48
        Txt { text: "Settings"; font.pixelSize: 24; font.weight: Font.Bold }
        Item { width: 1; height: 6 }
        Txt { text: "Look"; font.pixelSize: 16; font.weight: Font.DemiBold }
        Txt { text: "Pick a style. Everything stays in the same place; only the colours and shapes change."; color: page.t.dim }
        Flow {
            width: parent.width; spacing: 14
            Repeater {
                model: Theme.order
                Rectangle {
                    id: card
                    required property var modelData
                    readonly property var s: Theme.styles[modelData]
                    readonly property bool chosen: Theme.name === modelData
                    width: 250; height: 170; radius: 14
                    color: page.t.panel2
                    border.width: chosen ? 2 : 1
                    border.color: chosen ? page.t.accent : (cardArea.containsMouse ? page.t.dim : page.t.border)
                    // a tiny preview drawn in that style's own colours
                    Rectangle {
                        x: 12; y: 12; width: parent.width - 24; height: 92; radius: Math.min(card.s.radius, 10); clip: true
                        gradient: Gradient { GradientStop { position: 0; color: card.s.bg } GradientStop { position: 1; color: card.s.bg2 } }
                        Rectangle { width: 22; height: parent.height; color: card.s.rail }
                        Row {
                            x: 32; y: 10; spacing: 6
                            Repeater {
                                model: 5
                                Rectangle {
                                    required property int index
                                    width: 30; height: 72; radius: Math.min(card.s.radius, 6); color: card.s.metal ? "#34373c" : (card.s.light ? card.s.panel : card.s.panel2)
                                    border.color: card.s.border
                                    Rectangle { x: 13; y: 8; width: 4; height: 56; radius: 2; color: card.s.track }
                                    Rectangle { x: 13; y: 64 - height; width: 4; height: 20 + index * 7; radius: 2; color: card.s.chan[index] }
                                    Rectangle { x: 7; y: 64 - (20 + index * 7) - 3; width: 16; height: 6; radius: card.s.capRadius; color: card.s.cap }
                                }
                            }
                        }
                    }
                    Column {
                        x: 14; y: 112; spacing: 2
                        Row { spacing: 8
                            Txt { text: card.s.label; font.pixelSize: 15; font.weight: Font.DemiBold }
                            Txt { visible: card.modelData === "midnight"; text: "default"; font.pixelSize: 11; color: page.t.faint; anchors.baseline: parent.children[0].baseline } }
                        Txt { text: card.s.about; font.pixelSize: 11; color: page.t.dim; width: 222; elide: Text.ElideRight }
                    }
                    Rectangle {
                        visible: card.chosen; width: 22; height: 22; radius: 11; color: page.t.accent
                        anchors.right: parent.right; anchors.top: parent.top; anchors.margins: 6
                        Icon { anchors.centerIn: parent; width: 14; height: 14; lw: 2.6; name: "on"; color: page.t.onAccent }
                    }
                    MouseArea { id: cardArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Theme.name = card.modelData }
                }
            }
        }
        Item { width: 1; height: 14 }
        Txt { text: "Window and tray"; font.pixelSize: 16; font.weight: Font.DemiBold }
        Txt { width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim
            text: "Lantern Audio keeps an icon in the tray, so your devices keep working with the window out of the way. Use Quit in the tray icon's menu to close it for good." }
        Grid {
            columns: 2; columnSpacing: 16; rowSpacing: 10
            Txt { text: "When I close the window"; height: 30; verticalAlignment: Text.AlignVCenter }
            Drop {
                objectName: "closeaction"
                width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                model: ["Keep running in the tray", "Quit Lantern Audio"]
                currentIndex: page.closeAction === "quit" ? 1 : 0
                onActivated: (i) => page.closeActionPicked(i === 1 ? "quit" : "tray")
            }
            Txt { text: "When I minimize the window"; height: 30; verticalAlignment: Text.AlignVCenter }
            Drop {
                objectName: "minimizeaction"
                width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                model: ["Hide it in the tray", "Keep it on the taskbar"]
                currentIndex: page.minimizeAction === "taskbar" ? 1 : 0
                onActivated: (i) => page.minimizeActionPicked(i === 1 ? "taskbar" : "tray")
            }
            Txt { text: "When Lantern Audio starts"; height: 30; verticalAlignment: Text.AlignVCenter }
            Drop {
                objectName: "startaction"
                width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                model: ["Open the window", "Start hidden in the tray"]
                currentIndex: page.startInTray ? 1 : 0
                onActivated: (i) => page.startInTrayPicked(i === 1)
            }
            Txt { text: "When I log in"; height: 30; verticalAlignment: Text.AlignVCenter }
            Drop {
                objectName: "loginaction"
                width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                model: ["Don't start Lantern Audio", "Start it in the tray"]
                currentIndex: page.startAtLogin ? 1 : 0
                onActivated: (i) => page.startAtLoginPicked(i === 1)
            }
            Txt { text: "Title bar"; height: 30; verticalAlignment: Text.AlignVCenter }
            Drop {
                objectName: "titlebaraction"
                width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                model: ["Lantern Audio's own", "My desktop's"]
                currentIndex: page.ownTitleBar ? 0 : 1
                onActivated: (i) => page.ownTitleBarPicked(i === 0)
            }
        }
        Txt {
            objectName: "loginnote"
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
            color: page.loginError !== "" ? page.t.danger : page.t.faint
            text: page.loginError !== "" ? page.loginError
                : "Starting at login keeps your profile on your devices whenever they're plugged in, with the window out of the way."
        }
        Txt {
            visible: !page.trayWorks
            width: parent.width; wrapMode: Text.WordWrap; color: page.t.danger; font.pixelSize: 12
            text: "Your desktop isn't showing tray icons right now, so for now closing the window quits and minimizing uses the taskbar."
        }
        Txt {
            visible: page.trayWorks && page.wayland && page.minimizeAction === "tray" && !page.ownTitleBar
            width: parent.width; wrapMode: Text.WordWrap; color: page.t.faint; font.pixelSize: 12
            text: "With your desktop's title bar on Wayland, its minimize button uses the taskbar, because the desktop doesn't tell apps when it's pressed. To hide to the tray, click the tray icon or the tray button at the bottom left, or switch back to Lantern Audio's own title bar."
        }
        Item { width: 1; height: 14 }
        Txt { text: "Demo mode"; font.pixelSize: 16; font.weight: Font.DemiBold }
        Row {
            spacing: 14
            Rectangle {
                id: sw; objectName: "demoswitch"; width: 46; height: 26; radius: 13
                color: page.demo ? page.t.accent : page.t.track; border.color: page.t.border
                Rectangle { width: 20; height: 20; radius: 10; y: 3; x: page.demo ? 23 : 3; color: page.demo ? page.t.onAccent : page.t.cap
                    Behavior on x { NumberAnimation { duration: 120 } } }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: page.demoToggled(!page.demo) }
            }
            Txt { anchors.verticalCenter: sw.verticalCenter; width: col.width - 70; wrapMode: Text.WordWrap; color: page.t.dim
                text: "Shows pretend devices and moving meters, so you can try every screen without hardware. Nothing is sent to real devices." }
        }
        Item { width: 1; height: 14 }
        Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 11; color: page.t.faint
            text: "Lantern Audio is an independent app. It isn't made by or affiliated with Beacn." }
        Txt { objectName: "credits"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 11; color: page.t.faint
            text: "Icons: Solar icons by 480 Design, CC BY 4.0 (creativecommons.org/licenses/by/4.0), turned into drawing paths for this app. Font: Manrope by The Manrope Project Authors, SIL Open Font License 1.1." }
    }
}

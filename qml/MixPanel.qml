// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A picked Mix or Mix Create on the Devices page: a live copy of its screen,
// which channels its knobs turn, and its screen, light and knob settings. In
// demo mode the pretend one's knobs and buttons can be used here.
import QtQuick
import LanternAudio

Column {
    id: panel
    readonly property var t: Theme.c
    readonly property string id: DeviceHub.current_id
    readonly property bool create: DeviceHub.current_kind === "mixcreate"
    readonly property bool pretend: id.indexOf("demo:") === 0
    // Hidden in the tray, there's no need to follow the device's screen.
    readonly property bool onScreen: visible && Window.window !== null && Window.window.visible && Window.window.visibility !== Window.Minimized
    readonly property var deck: ({ r: MixDeck.revision, v: onScreen ? JSON.parse(MixDeck.state_json(panel.id)) : {} }).v
    signal input(string id, bool turn, int index, int value)
    spacing: 14

    // One small button: an arrow, a plus and so on.
    component Small: Rectangle {
        id: small
        property string text: ""
        property string name: ""
        signal clicked()
        signal pushed(bool down)
        width: 30; height: 26; radius: 8
        color: smallArea.pressed ? Qt.alpha(panel.t.accent, 0.25) : smallArea.containsMouse ? panel.t.panel2 : "transparent"
        border.color: activeFocus ? panel.t.accent : panel.t.border
        opacity: enabled ? 1 : 0.35
        activeFocusOnTab: enabled
        Accessible.role: Accessible.Button
        Accessible.name: name
        Accessible.onPressAction: clicked()
        Keys.onSpacePressed: clicked()
        Keys.onReturnPressed: clicked()
        Keys.onEnterPressed: clicked()
        Txt { anchors.centerIn: parent; text: small.text; font.pixelSize: 13; font.weight: Font.DemiBold; color: panel.t.dim }
        MouseArea { id: smallArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
            onClicked: small.clicked(); onPressed: small.pushed(true); onReleased: small.pushed(false); onCanceled: small.pushed(false) }
        Tip { area: smallArea; text: small.name }
    }

    // ---- What it is -----------------------------------------------------
    Panel {
        // The Mix is tried on a real one; the Mix Create isn't yet.
        visible: !panel.pretend && panel.create
        width: Math.min(panel.width, 760); height: exp.height + 24; inset: true
        Column {
            id: exp
            x: 14; y: 12; width: parent.width - 28; spacing: 6
            Row {
                spacing: 8
                Rectangle {
                    objectName: "mixexperimental"
                    width: expTag.width + 16; height: 22; radius: 11; color: Qt.alpha(panel.t.accent2, 0.18)
                    Txt { id: expTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 12; color: panel.t.accent2 }
                }
                Txt { text: qsTr("Nobody has tried this on a real Mix Create yet"); font.weight: Font.DemiBold; anchors.verticalCenter: parent.verticalCenter }
            }
            Txt { width: parent.width; wrapMode: Text.WordWrap; color: panel.t.dim; font.pixelSize: 12
                text: qsTr("It was built and tested on a simulated one, and its little sister, the Mix, works on real gear. If its screen freezes or looks wrong, close Lantern Audio, unplug the device, plug it back in, and send a bug report from Settings. Other apps for it, like Beacn's own, can't use it while Lantern Audio is open.") }
        }
    }

    // ---- Its screen -----------------------------------------------------
    Cells {
        width: panel.width
        Section {
            title: qsTr("Its screen now")
            help: panel.create
                ? qsTr("A live copy of the device's screen. Turn a knob for volume. Press it to mute, or hold it for half a second to swap your two listening devices. The button under each knob mutes too. The mix button switches between turning Your mix and the Stream mix, and the half-moon buttons go to the next four channels.")
                : qsTr("A live copy of the device's screen. Turn a knob for volume. Press it to mute, or hold it for half a second to swap your two listening devices. A Mix has four knobs, so it shows four channels at a time. More of them make pages: a shortcut key turns them, see Channels on the knobs.")
            Column {
                spacing: 8
                Rectangle {
                    objectName: "mixscreen"
                    width: 480; height: 288; radius: 6; color: "#000000"; border.color: panel.t.border; clip: true
                    Item {
                        width: 800; height: 480; scale: 0.6; transformOrigin: Item.TopLeft
                        Repeater {
                            model: 9
                            Image {
                                required property int index
                                readonly property var part: panel.deck.parts ? panel.deck.parts[index] : null
                                objectName: "mixpart:" + index
                                x: part ? part.x : 0; y: part ? part.y : 0
                                source: part ? part.url : ""
                                // (Its own size would shrink on a screen set to 150 % or 200 %.)
                                width: part ? part.w : 0; height: part ? part.h : 0
                                cache: false; smooth: true
                            }
                        }
                    }
                }
                // The knobs and buttons: on a pretend one they can be used.
                Row {
                    visible: panel.pretend
                    Repeater {
                        model: 4
                        Column {
                            id: knobCol
                            required property int index
                            width: 120; spacing: 6
                            Row {
                                anchors.horizontalCenter: parent.horizontalCenter; spacing: 3
                                Small { text: "−"; name: qsTr("Turn knob %1 down").arg(knobCol.index + 1); objectName: "mixturn:" + knobCol.index + ":-"; onClicked: panel.input(panel.id, true, knobCol.index, -5) }
                                Small { width: 44; text: qsTr("Press"); name: qsTr("Press knob %1").arg(knobCol.index + 1); objectName: "mixknob:" + knobCol.index
                                    onPushed: (down) => panel.input(panel.id, false, 8 + knobCol.index, down ? 1 : 0)
                                    // From the keyboard there's no holding.
                                    Keys.onSpacePressed: { pushed(true); pushed(false) }
                                    Keys.onReturnPressed: { pushed(true); pushed(false) }
                                    Keys.onEnterPressed: { pushed(true); pushed(false) }
                                    Accessible.onPressAction: { pushed(true); pushed(false) } }
                                Small { text: "+"; name: qsTr("Turn knob %1 up").arg(knobCol.index + 1); objectName: "mixturn:" + knobCol.index + ":+"; onClicked: panel.input(panel.id, true, knobCol.index, 5) }
                            }
                            Small {
                                visible: panel.create
                                objectName: "mixbutton:" + knobCol.index
                                anchors.horizontalCenter: parent.horizontalCenter
                                width: 100; name: qsTr("Press button %1").arg(knobCol.index + 1)
                                onClicked: { panel.input(panel.id, false, 12 + knobCol.index, 1); panel.input(panel.id, false, 12 + knobCol.index, 0) }
                                Rectangle { anchors.centerIn: parent; width: 70; height: 6; radius: 3; color: (panel.deck.lights && panel.deck.lights[knobCol.index]) || "transparent" }
                            }
                        }
                    }
                }
                Row {
                    visible: panel.pretend && panel.create
                    anchors.horizontalCenter: parent.horizontalCenter; spacing: 8
                    function tap(b) { panel.input(panel.id, false, b, 1); panel.input(panel.id, false, b, 0) }
                    Small { text: "‹"; name: qsTr("The channels before these"); objectName: "mixpage:left"; enabled: panel.deck.page > 0; onClicked: parent.tap(1) }
                    Small { width: 130; text: panel.deck.stream ? qsTr("Turning: Stream") : qsTr("Turning: Yours"); name: qsTr("Turn the other mix's faders"); objectName: "mixswitch"; onClicked: parent.tap(0) }
                    Small { text: "›"; name: qsTr("The next channels"); objectName: "mixpage:right"; enabled: panel.deck.page + 1 < panel.deck.pages; onClicked: parent.tap(2) }
                }
            }
        }

        // ---- Which channels are on the knobs ----------------------------
        Section {
            title: qsTr("Channels on the knobs")
            help: qsTr("Tick the channels you want on the knobs and put them in order. Four fit at a time") + (panel.create ? qsTr("; the half-moon buttons go to the next four") : qsTr("; a key or the numbers below go to the others")) + qsTr(". A locked channel keeps its knob on every page (three at most). Main Out can have a knob too: it turns Main Out in the mix the device is showing") + (panel.create ? qsTr(", Your mix or the Stream mix, and both while its two faders are linked.") : qsTr(", Your mix."))
            Column {
                spacing: 4
                Repeater {
                    // The ones on the knobs in their order, then the rest.
                    model: MixState.knobs.concat(MixState.here.filter((c) => MixState.deck.indexOf(c) < 0))
                    Row {
                        id: deckRow
                        required property int modelData
                        required property int index
                        readonly property bool on: MixState.deck.indexOf(modelData) >= 0
                        readonly property bool locked: MixState.deckLock[modelData]
                        objectName: "deckrow:" + index
                        spacing: 6
                        Toggle { objectName: "deckon:" + deckRow.modelData; checked: deckRow.on; helpName: deckName.text + qsTr(" on the knobs"); onToggled: (on) => MixState.setOnDeck(deckRow.modelData, on); anchors.verticalCenter: parent.verticalCenter }
                        Txt { id: deckName; width: 128; elide: Text.ElideRight; anchors.verticalCenter: parent.verticalCenter; color: deckRow.on ? panel.t.text : panel.t.faint
                            // The model row changes when a channel is renamed.
                            text: MixState.chans.get(deckRow.modelData).name }
                        Small { text: "↑"; name: qsTr("Move %1 up").arg(deckName.text); objectName: "deckup:" + deckRow.modelData; enabled: deckRow.on && deckRow.index > 0; onClicked: MixState.moveOnDeck(deckRow.modelData, -1) }
                        Small { text: "↓"; name: qsTr("Move %1 down").arg(deckName.text); objectName: "deckdown:" + deckRow.modelData; enabled: deckRow.on && deckRow.index + 1 < MixState.knobs.length; onClicked: MixState.moveOnDeck(deckRow.modelData, 1) }
                        Small {
                            visible: panel.create || deckRow.locked || MixState.knobs.length > 4
                            name: (deckRow.locked ? qsTr("Unlock ") : qsTr("Lock ")) + deckName.text; objectName: "decklock:" + deckRow.modelData
                            enabled: deckRow.on && (deckRow.locked || MixState.lockedCount < MixState.maxLocked)
                            onClicked: MixState.setDeckLock(deckRow.modelData, !deckRow.locked)
                            Icon { anchors.centerIn: parent; name: "lock"; width: 14; height: 14; color: deckRow.locked ? panel.t.accent : panel.t.faint }
                        }
                    }
                }
                Item { width: 1; height: 4 }
                PillButton { objectName: "deckrow"; enabled: !MixState.deckAsRow; text: qsTr("Same as the Mixer page"); onClicked: MixState.followRow() }
                PageKeys { width: 340; device: panel.id; deck: panel.deck; create: panel.create }
            }
        }
    }

    // ---- Settings -------------------------------------------------------
    Cells {
        width: panel.width
        Section {
            title: panel.create ? qsTr("Screen and buttons") : qsTr("Screen and knobs"); group: "display"
            Column {
                spacing: 10
                Row {
                    spacing: 10
                    Knob { key: "display.brightness"; label: qsTr("Screen") }
                    Knob { visible: panel.create; key: "buttons.brightness"; label: qsTr("Buttons") }
                    Column { spacing: 6; anchors.verticalCenter: parent.verticalCenter
                        Txt { text: qsTr("Dim the screen after"); font.pixelSize: 12; color: panel.t.dim }
                        KeyDrop { key: "display.dim_after"; width: 160 }
                        Txt { text: qsTr("Each step of a knob"); font.pixelSize: 12; color: panel.t.dim }
                        KeyDrop { key: "knobs.speed"; width: 160 } }
                }
                Toggle { key: "display.meters"; label: qsTr("Show sound levels"); helpName: "mixmeters"
                    help: qsTr("Small moving meters on the device's screen. For the Mic's to move, Lantern listens to how loud it is all the time, so your computer may show the mic as in use. Nothing is recorded, kept or sent. Switch this off and it stops.") }
                Toggle { key: "display.greeting"; label: qsTr("Greet me with a little lantern"); helpName: "mixgreeting"
                    help: qsTr("When you start Lantern Audio or plug the device in, a small lantern drops onto its screen, gulps down a flame, lights up and fades into your mixer. Pressing or turning a knob skips it. Turn this off for less movement.") }
            }
        }
        Section {
            visible: panel.create
            title: qsTr("Button lights"); group: "knobs"
            help: qsTr("The button under a knob is lit in its channel's color, and turns red while it's muting. Change a channel's color on the Channels page.")
            Column {
                spacing: 8
                Toggle { key: "buttons.follow"; label: qsTr("Match the channels' colors") }
                Column {
                    visible: ({ r: DeviceHub.revision, v: DeviceHub.value("buttons.follow") }).v !== 1
                    spacing: 8
                    Repeater {
                        model: 4
                        Column { required property int index; spacing: 4
                            Txt { text: qsTr("Button ") + (parent.index + 1); font.pixelSize: 12; color: panel.t.dim }
                            Swatches { key: "knob" + (parent.index + 1) + ".color" } }
                    }
                }
                Txt { text: qsTr("Mix and page buttons"); font.pixelSize: 12; color: panel.t.dim }
                Swatches { key: "buttons.color" }
            }
        }
    }
}

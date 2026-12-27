// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "My mixer" in the Simple view, while a Mix or Mix Create is plugged in: a
// live copy of its screen, which lanterns are on the knobs, and how bright it
// is. The same settings as on Advanced's Devices page (MixPanel.qml), which
// has the rest.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property var devices: []
    signal advanced()
    signal lookAgain()
    readonly property var mixers: devices.filter((d) => d.kind === "mix" || d.kind === "mixcreate")
    readonly property var picked: mixers.find((d) => d.id === DeviceHub.current_id) || null
    readonly property bool create: picked !== null && picked.kind === "mixcreate"
    readonly property bool works: picked !== null && picked.error === ""
    // The page shows a mixer: if something else is picked, pick the first.
    function pickMixer() { if (visible && picked === null && mixers.length > 0) DeviceHub.select(mixers[0].id) }
    onVisibleChanged: Qt.callLater(pickMixer)
    onPickedChanged: Qt.callLater(pickMixer)
    onMixersChanged: Qt.callLater(pickMixer)
    // As on the lanterns (EasyMixer.nameOf); a name of the person's own stays.
    function nameOf(i, name) { return i === 0 && name === "Main Out" ? qsTr("All sound") : i === 6 && name === "System" ? qsTr("Everything else") : i === 1 && name === "Mic" ? qsTr("My mic") : name }
    // Hidden in the tray, there's no need to follow its screen.
    readonly property bool onScreen: visible && Window.window !== null && Window.window.visible && Window.window.visibility !== Window.Minimized
    readonly property var deck: ({ r: MixDeck.revision, v: onScreen && picked !== null ? JSON.parse(MixDeck.state_json(picked.id)) : {} }).v

    readonly property real edge: Look.px(28)
    readonly property real inner: width - 2 * edge
    readonly property bool roomy: inner >= Look.px(840)
    contentWidth: width; contentHeight: col.height + 2 * edge
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    component Bright: Column {
        id: br
        property string key: ""
        property string text: ""
        readonly property var spec: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec(br.key)) }).v
        readonly property real from: spec.min || 0
        readonly property real span: Math.max(1, (spec.max || 0) - from)
        width: parent.width; spacing: Look.px(4)
        EasyText { width: parent.width; wrapMode: Text.WordWrap; text: br.text }
        EasySlider {
            objectName: "easymix:" + br.key; width: Math.min(parent.width, Look.px(420)); says: br.text
            value: ({ r: DeviceHub.revision, v: (DeviceHub.value(br.key) - br.from) / br.span }).v
            onMoved: (v) => DeviceHub.set_value(br.key, Math.round(br.from + v * br.span))
        }
    }
    component Pick: Column {
        id: pk
        property string key: ""
        property string text: ""
        width: parent.width; spacing: Look.px(4)
        EasyText { width: parent.width; wrapMode: Text.WordWrap; text: pk.text }
        EasyDrop {
            objectName: "easymix:" + pk.key; width: Math.min(parent.width, Look.px(300)); Accessible.name: pk.text
            readonly property int now: ({ r: DeviceHub.revision, v: Math.round(DeviceHub.value(pk.key)) }).v
            model: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec(pk.key)).options || [] }).v
            function shownIndex() { return model !== undefined ? now : -1 }
            currentIndex: shownIndex()
            onActivated: (i) => { DeviceHub.set_value(pk.key, i); currentIndex = Qt.binding(shownIndex) }
        }
    }

    Column {
        id: col
        x: page.edge; y: page.edge; width: page.inner; spacing: Look.px(16)
        Column {
            width: parent.width; spacing: Look.px(4)
            EasyText { width: parent.width; wrapMode: Text.WordWrap; text: qsTr("My mixer"); size: 26; strong: true; Accessible.role: Accessible.Heading; Accessible.name: text }
            EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim
                text: page.create ? qsTr("What your Beacn Mix Create shows, and what its knobs turn.") : qsTr("What your Beacn Mix shows, and what its knobs turn.") }
        }
        EasyDrop {
            objectName: "easymix:which"
            visible: page.mixers.length > 1; width: Math.min(parent.width, Look.px(320)); Accessible.name: qsTr("Which mixer")
            model: page.mixers.map((d) => d.name !== "" ? d.name : d.title)
            currentIndex: model === undefined ? -1 : page.mixers.findIndex((d) => d.id === DeviceHub.current_id)
            onActivated: (i) => DeviceHub.select(page.mixers[i].id)
        }
        EasyCard {
            objectName: "easymix:problem"
            visible: page.picked !== null && !page.works; width: parent.width
            EasyText { visible: !access.visible; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.bad; text: page.picked ? page.picked.error : "" }
            AccessPanel { id: access; objectName: "easymix:allow"; width: parent.width; visible: page.picked !== null && page.picked.error === UsbAccess.permission_problem(); onLookAgain: page.lookAgain() }
            EasyButton { visible: !access.visible; text: qsTr("Look again"); onClicked: page.lookAgain() }
        }
        Flow {
            visible: page.works; width: parent.width; spacing: Look.px(16)
            EasyCard {
                id: screenCard
                width: page.roomy ? (parent.width - parent.spacing) / 2 : parent.width; title: qsTr("Its screen now")
                Rectangle {
                    objectName: "easymix:screen"
                    width: Math.min(parent.width, Look.px(480)); height: width * 0.6; radius: Look.px(8); color: "#000000"; border.color: Look.c.line; clip: true
                    Accessible.role: Accessible.Graphic; Accessible.name: qsTr("A live copy of its screen")
                    Item {
                        width: 800; height: 480; scale: parent.width / 800; transformOrigin: Item.TopLeft
                        Repeater {
                            model: 9
                            Image {
                                required property int index
                                readonly property var part: page.deck.parts ? page.deck.parts[index] : null
                                objectName: "easymix:part:" + index
                                x: part ? part.x : 0; y: part ? part.y : 0
                                source: part ? part.url : ""
                                // (Its own size would shrink on a screen set to 150 % or 200 %.)
                                width: part ? part.w : 0; height: part ? part.h : 0
                                cache: false; smooth: true
                            }
                        }
                    }
                }
                Bright { key: "display.brightness"; text: qsTr("How bright the screen is") }
                Bright { visible: page.create; key: "buttons.brightness"; text: qsTr("How bright the buttons are") }
                Pick { key: "display.dim_after"; text: qsTr("Dim the screen after") }
                EasySwitch {
                    objectName: "easymix:meters"; width: parent.width; text: qsTr("Moving bars for how loud each one is")
                    checked: ({ r: DeviceHub.revision, v: DeviceHub.value("display.meters") > 0.5 }).v
                    onToggled: (on) => DeviceHub.set_value("display.meters", on ? 1 : 0)
                }
                EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim
                    text: qsTr("For your mic's bar, Lantern listens to how loud it is all the time, so your computer may show the mic as in use. Nothing is recorded, kept or sent.") }
            }
            EasyCard {
                width: screenCard.width; title: qsTr("On the knobs")
                EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim
                    text: page.create ? qsTr("From left to right. Four fit at a time; the half-moon buttons go to the next four.") : qsTr("From left to right. Four fit at a time; the others are on the next pages.") }
                Column {
                    width: parent.width; spacing: Look.px(4)
                    Repeater {
                        // The ones on the knobs in their order, then the rest.
                        model: MixState.knobs.concat(MixState.here.filter((c) => MixState.deck.indexOf(c) < 0))
                        Item {
                            id: row
                            required property int modelData
                            required property int index
                            readonly property bool on: MixState.deck.indexOf(modelData) >= 0
                            readonly property string name: page.nameOf(modelData, MixState.chans.get(modelData).name)
                            width: parent.width; height: Look.px(44)
                            EasySwitch { objectName: "easymix:on:" + row.modelData; width: up.x - Look.px(8); anchors.verticalCenter: parent.verticalCenter; text: row.name; checked: row.on; onToggled: (v) => MixState.setOnDeck(row.modelData, v) }
                            EasyButton { id: up; objectName: "easymix:up:" + row.modelData; width: Look.px(44); height: Look.px(38); anchors.right: down.left; anchors.rightMargin: Look.px(6); anchors.verticalCenter: parent.verticalCenter
                                text: "↑"; says: qsTr("Move %1 to the left").arg(row.name); enabled: row.on && row.index > 0; onClicked: MixState.moveOnDeck(row.modelData, -1) }
                            EasyButton { id: down; objectName: "easymix:down:" + row.modelData; width: Look.px(44); height: Look.px(38); anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter
                                text: "↓"; says: qsTr("Move %1 to the right").arg(row.name); enabled: row.on && row.index + 1 < MixState.knobs.length; onClicked: MixState.moveOnDeck(row.modelData, 1) }
                        }
                    }
                }
                EasyButton { objectName: "easymix:same"; visible: !MixState.deckAsRow; text: qsTr("Same order as my lanterns"); onClicked: MixState.followRow() }
                PageKeys { width: parent.width; device: page.picked ? page.picked.id : ""; deck: page.deck; create: page.create }
            }
        }
        EasyButton { objectName: "easymix:more"; visible: page.works; kind: "ghost"; text: qsTr("More about it in Advanced"); onClicked: page.advanced() }
    }
}

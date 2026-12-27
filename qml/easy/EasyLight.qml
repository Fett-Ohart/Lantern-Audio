// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The mic's light on "My mic": its color, how bright it is and what it
// does. The rest is under "Light color" on Advanced's Mic page.
import QtQuick
import LanternAudio

Rectangle {
    id: card
    objectName: "easylight"
    property bool roomy: true
    property real level: -1
    signal more()
    readonly property color now: ring.rgb(ring.s.c1, 1)
    function first() { (ring.usesColours ? firstRow.dots.itemAt(Math.max(0, one.colours.indexOf(ring.s.c1))) : style).forceActiveFocus(Qt.TabFocusReason) }
    Swatches { id: one; visible: false }
    radius: Look.px(18); color: Look.c.panel
    height: Math.max(ring.height, side.height) + Look.px(36)
    readonly property bool beside: width > Look.px(620)
    readonly property var bright: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec("light.brightness")) }).v

    LightRing { id: ring; visible: card.beside; scale: 1; x: Look.px(18); anchors.verticalCenter: parent.verticalCenter; level: card.level >= 0 ? card.level : 0.6; live: card.level >= 0 }
    Column {
        id: side
        x: card.beside ? ring.x + ring.width + Look.px(24) : Look.px(18); y: Look.px(18); width: parent.width - x - Look.px(18); spacing: Look.px(12)
        EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 17; font.weight: Font.ExtraBold; text: qsTr("Light color"); Accessible.role: Accessible.Heading; Accessible.name: text }
        Swatch { id: firstRow; visible: ring.usesColours; key: "light.color1" }
        EasyText { visible: !ring.usesColours; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: qsTr("It shows every color of the rainbow now. Pick another style to choose one yourself.") }
        Column {
            visible: ring.usesColours && ring.s.mode !== "Solid"; width: parent.width; spacing: Look.px(8)
            EasyText { width: parent.width; wrapMode: Text.WordWrap; text: qsTr("The second color") }
            Swatch { key: "light.color2" }
        }
        Column {
            width: parent.width; spacing: Look.px(4)
            EasyText { text: qsTr("How bright") }
            EasySlider {
                objectName: "easylight:bright"; width: Math.min(parent.width, Look.px(420)); says: qsTr("How bright the light is")
                readonly property real span: Math.max(1, card.bright.max - card.bright.min)
                value: ({ r: DeviceHub.revision, v: (DeviceHub.value("light.brightness") - card.bright.min) / span }).v
                onMoved: (v) => DeviceHub.set_value("light.brightness", Math.round(card.bright.min + v * span))
            }
        }
        Column {
            width: parent.width; spacing: Look.px(4)
            EasyText { text: qsTr("Light style") }
            EasyDrop {
                id: style
                objectName: "easylight:style"
                width: Math.min(side.width, Look.px(300)); Accessible.name: qsTr("Light style")
                readonly property int now: ({ r: DeviceHub.revision, v: Math.round(DeviceHub.value("light.mode")) }).v
                model: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec("light.mode")).options || [] }).v
                function shownIndex() { return model !== undefined ? now : -1 }
                currentIndex: shownIndex()
                onActivated: (i) => { DeviceHub.set_value("light.mode", i); currentIndex = Qt.binding(shownIndex) }
            }
        }
        Column {
            width: parent.width; spacing: Look.px(8)
            EasyText { text: qsTr("When your mic is muted") }
            EasyDrop {
                objectName: "easylight:muted"
                width: Math.min(side.width, Look.px(300)); Accessible.name: qsTr("The light when your mic is muted")
                readonly property int now: ({ r: DeviceHub.revision, v: Math.round(DeviceHub.value("light.mute_mode")) }).v
                model: [qsTr("The light stays as it is"), qsTr("It gets its own color"), qsTr("The light goes off")]
                function shownIndex() { return now }
                currentIndex: shownIndex()
                onActivated: (i) => { DeviceHub.set_value("light.mute_mode", i); currentIndex = Qt.binding(shownIndex) }
            }
            Swatch { visible: ring.s.onMute === 1; key: "light.mute_color" }
        }
        EasyButton { objectName: "easylight:more"; height: Look.px(44); text: qsTr("More about the light"); onClicked: card.more() }
    }

    component Swatch: Flow {
        id: sw
        property string key: ""
        readonly property int now: ({ r: DeviceHub.revision, v: Math.round(DeviceHub.value(sw.key)) }).v
        width: parent.width; spacing: Look.px(10)
        readonly property alias dots: dots
        Swatches { id: names; visible: false }
        Repeater {
            id: dots
            model: names.colours
            Rectangle {
                id: dot
                required property var modelData
                required property int index
                readonly property bool on: sw.now === modelData
                function go() { DeviceHub.set_value(sw.key, dot.modelData) }
                objectName: "easylight:" + sw.key + ":" + index
                width: Look.px(38); height: width; radius: width / 2; color: names.hex(modelData)
                border.width: on ? 4 : 1; border.color: on ? Look.c.text : Look.c.line
                activeFocusOnTab: true
                Accessible.role: Accessible.RadioButton; Accessible.name: names.colourNames[index]; Accessible.checkable: true; Accessible.checked: on
                Accessible.onPressAction: go()
                Keys.onSpacePressed: go()
                Keys.onReturnPressed: go()
                Keys.onEnterPressed: go()
                EasyIcon { visible: dot.on; anchors.centerIn: parent; name: "check"; color: "#101010" }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: dot.go() }
                EasyRing { on: dot.activeFocus }
            }
        }
    }
}

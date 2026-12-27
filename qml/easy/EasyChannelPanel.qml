// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A lantern's own things, under its name: another name, what plays on it and
// what else can, its place in the row, and taking it away.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Popup {
    id: p
    property EasyMixer mixer: null
    property int chan: -1
    property bool demo: false
    // Kept as text: the apps come in anew several times a second, and new
    // buttons each time couldn't be pressed.
    readonly property string onIt: listed((a) => a.channel === chan)
    readonly property string others: listed((a) => a.channel !== chan)
    function listed(which) { return opened && mixer ? JSON.stringify(mixer.apps.filter(which).map((a) => ({ key: a.key, name: a.name }))) : "[]" }
    function put(key, to) {
        const a = mixer.apps.find((x) => x.key === key)
        // The button pressed goes away with this.
        field.forceActiveFocus(Qt.OtherFocusReason)
        if (a) mixer.moveApp(a, to)
    }
    // Where something taken out goes.
    readonly property int home: MixState.gone[6] ? row.find((i) => i !== chan) ?? -1 : 6
    readonly property var row: mixer ? mixer.lanterns : []
    readonly property int at: row.indexOf(chan)
    // Asked first when others would hear its apps then.
    property bool asks: false
    property int into: -1
    function takeAway() { const c = chan; close(); MixState.setGone(c, true) }
    width: Math.min(Look.px(380), (parent && parent.Window.window ? parent.Window.window.width : 900) - 24)
    height: Math.min(col.height + 2 * padding, (parent && parent.Window.window ? parent.Window.window.height : 700) - 20)
    padding: Look.px(18); margins: 10; focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    onOpened: { asks = false; flick.contentY = 0; field.text = mixer.nameOf(chan)
        const button = moved < 0 ? earlier : moved > 0 ? later : null, other = moved < 0 ? later : earlier
        moved = 0
        ;(button === null ? field : button.enabled ? button : other).forceActiveFocus(Qt.PopupFocusReason)
    }
    // Only when it was changed: a name of ours stays translated.
    function rename() { const n = field.text.trim(); if (chan > 1 && n !== "" && n !== mixer.nameOf(chan)) MixState.rename(chan, n) }
    onAboutToHide: rename()
    // Past the next one that shows here.
    function move(by) { const next = row[at + by]; if (next === undefined) return; rename(); moved = by; placed(); if (!MixState.placeChannel(chan, MixState.shown.indexOf(next))) moved = 0 }
    // Which way it was just moved: the panel comes back with that button.
    property int moved: 0
    signal placed()
    background: Rectangle { radius: Look.px(18); color: Look.c.up; border.width: 2; border.color: Look.c.accent }
    contentItem: Flickable {
        id: flick
        clip: true; contentWidth: width; contentHeight: col.height; boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: flick.contentHeight > flick.height + 1 ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
        // What the keyboard is on stays in sight.
        readonly property Item at: p.opened && Window.window ? Window.window.activeFocusItem : null
        onAtChanged: {
            let inside = false
            for (let i = at; i; i = i.parent) if (i === col) inside = true
            if (!inside) return
            const y = at.mapToItem(col, 0, 0).y
            if (y < contentY) contentY = Math.max(0, y - 8)
            else if (y + at.height > contentY + height) contentY = Math.min(contentHeight - height, y + at.height - height + 8)
        }
      Column {
        id: col
        width: flick.width - (flick.contentHeight > flick.height + 1 ? Look.px(14) : 0)
        spacing: Look.px(12)
        Item {
            width: parent.width; height: Look.px(36)
            EasyText { text: qsTr("This lantern"); size: 17; strong: true; elide: Text.ElideRight; width: parent.width - shut.width - 8; anchors.verticalCenter: parent.verticalCenter }
            EasyButton { id: shut; objectName: "easychan:close"; anchors.right: parent.right; height: Look.px(36); kind: "ghost"; icon: "x"; text: qsTr("Close"); onClicked: p.close() }
        }
        EasyField { id: field; objectName: "easychan:name"; width: parent.width; maximumLength: 24; Accessible.name: qsTr("Its name"); onAccepted: p.close()
            Keys.onEscapePressed: { text = p.mixer.nameOf(p.chan); p.close() } }
        EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; strong: true; text: qsTr("Plays here now") }
        EasyText { visible: p.onIt === "[]"; width: parent.width; wrapMode: Text.WordWrap; size: 13; color: Look.c.dim; text: p.opened && p.mixer.besides(p.chan).join(", ") || qsTr("No apps playing") }
        Repeater {
            model: JSON.parse(p.onIt)
            Item {
                id: here
                required property var modelData
                width: col.width; height: Look.px(36)
                EasyText { text: here.modelData.name; elide: Text.ElideRight; width: parent.width - (out.visible ? out.width + 8 : 0); anchors.verticalCenter: parent.verticalCenter }
                EasyButton { id: out; objectName: "easychan:out:" + here.modelData.name; visible: p.home > 0 && p.home !== p.chan; anchors.right: parent.right; height: Look.px(36); color: Look.c.panel; text: qsTr("Move to %1").arg(p.mixer && p.home > 0 ? p.mixer.nameOf(p.home) : "")
                    Accessible.name: qsTr("Move %1 to %2").arg(here.modelData.name).arg(p.mixer && p.home > 0 ? p.mixer.nameOf(p.home) : ""); onClicked: p.put(here.modelData.key, p.home) }
            }
        }
        EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; strong: true; text: qsTr("Add an app") }
        EasyText { visible: p.others === "[]"; width: parent.width; wrapMode: Text.WordWrap; size: 13; color: Look.c.dim; text: qsTr("No other app is playing. Start its sound first, then it shows here.") }
        Flow {
            visible: p.others !== "[]"; width: parent.width; spacing: Look.px(8)
            Repeater {
                model: JSON.parse(p.others)
                EasyButton {
                    required property var modelData
                    objectName: "easychan:add:" + modelData.name
                    color: Look.c.panel; icon: "plus"; text: modelData.name
                    width: Math.min(implicitWidth, parent.width)
                    Accessible.name: qsTr("Add %1").arg(modelData.name)
                    onClicked: p.put(modelData.key, p.chan)
                }
            }
        }
        Column {
            readonly property string now: ({ v: MixState.inputs, n: MixState.inputOf(p.chan) }).n
            visible: !p.demo && (now !== "" || MixState.inputs.list.length > 0 && MixState.inputs.picked.filter((x) => !MixState.gone[x.channel]).length < 2)
            width: parent.width; spacing: Look.px(8)
            EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; strong: true; text: qsTr("Or something plugged in, like a capture card or a second mic") }
            EasyDrop {
                id: plugged
                objectName: "easychan:input"
                readonly property string now: parent.now
                readonly property var list: MixState.inputs.list
                readonly property bool lost: now !== "" && !list.some((x) => x.name === now)
                width: parent.width; Accessible.name: qsTr("Something plugged in")
                model: [qsTr("Nothing")].concat(list.map((x) => x.label)).concat(lost ? [qsTr("Your input (unplugged)")] : [])
                function shown() { return now === "" ? 0 : lost ? list.length + 1 : list.findIndex((x) => x.name === now) + 1 }
                currentIndex: shown()
                onActivated: (i) => {
                    if (i <= list.length) MixState.pickInput(p.chan, i === 0 ? "" : list[i - 1].name)
                    currentIndex = Qt.binding(shown)
                }
            }
        }
        Rectangle { width: parent.width; height: 1; color: Look.c.line }
        Flow {
            width: parent.width; spacing: Look.px(8)
            EasyButton { id: earlier; objectName: "easychan:earlier"; enabled: p.at > 0; color: Look.c.panel; text: qsTr("Move forward"); onClicked: p.move(-1) }
            EasyButton { id: later; objectName: "easychan:later"; enabled: p.at >= 0 && p.at < p.row.length - 1; color: Look.c.panel; text: qsTr("Move back"); onClicked: p.move(1) }
        }
        EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 13; color: Look.c.dim; text: p.chan === 6 && SoundHub.default_outputs ? qsTr("Taking it away keeps its settings. Its apps go to another lantern, and new apps play past Lantern until it's back.") : qsTr("Taking it away keeps its settings. Its apps go to another lantern.") }
        EasyButton { objectName: "easychan:remove"; kind: "bad"; enabled: p.row.length > 1; visible: !leak.visible; text: qsTr("Take this lantern away"); onClicked: { p.into = MixState.leaksInto([p.chan]); if (p.into < 0) p.takeAway(); else { p.asks = true; stay.forceActiveFocus(Qt.TabFocusReason) } } }
        Column {
            id: leak
            objectName: "easychan:leak"
            visible: p.asks && p.into >= 0; width: parent.width; spacing: Look.px(8)
            EasyText { width: parent.width; wrapMode: Text.WordWrap; strong: true
                text: leak.visible ? (MixState.leaksElsewhere ? qsTr("In another setup, your stream or voice chat can't hear this one. Its apps go to %1, which they can hear there. Take it away?") : qsTr("Your stream or voice chat can't hear this one. Its apps go to %1, which they can hear. Take it away?")).arg(p.mixer.nameOf(p.into)) : "" }
            Flow {
                width: parent.width; spacing: Look.px(8)
                EasyButton { id: stay; objectName: "easychan:stay"; kind: "main"; text: qsTr("Leave it"); onClicked: p.asks = false }
                EasyButton { objectName: "easychan:anyway"; kind: "bad"; text: qsTr("Take it away"); onClicked: p.takeAway() }
            }
        }
      }
    }
}

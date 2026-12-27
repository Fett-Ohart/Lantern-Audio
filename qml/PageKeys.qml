// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// More than four channels on the knobs of a Mix or Mix Create make pages:
// which one shows, and a key for each. On the Devices page (MixPanel.qml)
// and on "My mixer" (easy/EasyMyMixer.qml).
import QtQuick
import QtQuick.Window
import LanternAudio

Column {
    id: pg
    property string device: ""         // its id
    property var deck: ({})            // MixDeck.state_json of it
    property bool create: false
    property string how: ShortcutKeys.state
    readonly property int pages: deck.pages || 1
    readonly property int size: 14
    readonly property var list: { try { return JSON.parse(ShortcutKeys.keys_json) } catch (e) { return [] } }
    // The keys picked in Lantern itself, known while they're off too.
    readonly property var saved: { try { return JSON.parse(ShortcutKeys.own_json) } catch (e) { return [] } }
    readonly property bool none: !saved.some((k) => /^page[123]$/.test(k.id))
    property bool soon: false          // switched on just now, for our keys
    property bool asked: false
    property bool taking: false
    property string wrong: ""
    onListChanged: if (!taking) wrong = ""     // (another key was picked since)
    readonly property bool noWay: asked && !!Window.window && Window.window.noShortcutKeys === true
    spacing: Look.px(8)

    // Ctrl+Alt+1, 2 and 3 in one press. A key that does something else
    // already keeps doing that.
    function suggest() {
        wrong = ""
        if (how === "own") take()
        else { soon = true; asked = true; ShortcutKeys.suggest_pages(); Window.window.setShortcutKeys(true) }   // (a desktop that asks by itself gets them as a suggestion: cpp/shortcuts.cpp)
    }
    function take() {
        const held = Qt.ControlModifier | Qt.AltModifier, not = []
        taking = true
        for (let n = 1; n <= 3; n++) {
            // (10 to 12 are the keyboard's own numbers for 1 to 3 in the top
            // row. A key goes by that number: its name differs by keyboard.)
            const code = 9 + n
            if (saved.some((k) => k.id === "page" + n)) continue
            const no = saved.some((k) => k.code === code && k.held === held) ? qsTr("You use that key for something else in Lantern Audio.")
                : ShortcutKeys.pick_key("page" + n, Qt.Key_0 + n, code, held)
            if (no !== "") not.push("Ctrl+Alt+" + n + ": " + no)
        }
        taking = false
        wrong = not.join("\n")
        // The button is gone now: the keyboard goes on from the first key.
        if (!button.visible && picks.count > 0) picks.itemAt(0).goTo()
    }
    onHowChanged: if (soon && how !== "asking") { soon = false; if (how === "own") take() }

    EasyText {
        objectName: "pagesnote"
        width: parent.width; wrapMode: Text.WordWrap; size: pg.size; color: Look.c.dim
        text: pg.pages < 2 ? qsTr("Put more than four channels on the knobs, and they make pages of four. A key takes you from page to page.")
            : pg.create ? qsTr("Your channels make %1 pages. The half-moon buttons turn the page, and so can a key, from any program.").arg(pg.pages)
            : qsTr("Your channels make %1 pages. Press a number to turn the page, or give it a key that works in any program.").arg(pg.pages)
    }
    Row {
        visible: pg.pages > 1; spacing: Look.px(8)
        Repeater {
            model: pg.pages
            EasyButton {
                required property int index
                objectName: "showpage:" + (index + 1)
                width: Look.px(44); height: Look.px(38); kind: pg.deck.page === index ? "main" : "plain"
                text: String(index + 1); says: pg.deck.page === index ? qsTr("Page %1, showing now").arg(index + 1) : qsTr("Show page %1").arg(index + 1)
                onClicked: MixDeck.show_page(pg.device, index + 1)
            }
        }
    }
    EasyText {
        objectName: "pagekeysnone"
        visible: button.visible; width: parent.width; wrapMode: Text.WordWrap; size: pg.size
        text: qsTr("No keys turn the page yet. Press this to turn them on, or pick your own below.")
    }
    EasyButton {
        id: button
        objectName: "pagekeys"
        visible: pg.pages > 1 && pg.none && pg.how !== "on" && !pg.noWay
        enabled: pg.how !== "asking"
        height: Look.px(38); text: qsTr("Turn on Ctrl+Alt+1, 2 and 3"); onClicked: pg.suggest()
    }
    EasyText {
        objectName: "pagekeyswrong"
        visible: text !== ""; width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.bad
        text: pg.wrong !== "" ? pg.wrong : pg.noWay ? qsTr("Your desktop can't set shortcut keys for apps this way. Settings says how to make one yourself.") : ""
    }
    Repeater {
        id: picks
        model: pg.pages > 1 ? [["page1", qsTr("Page 1")], ["page2", qsTr("Page 2")]].concat(pg.pages > 2 ? [["page3", qsTr("Page 3")]] : [], [["nextpage", qsTr("Next page")]]) : []
        Row {
            id: one
            required property var modelData
            function goTo() { key.goTo() }
            width: pg.width; spacing: Look.px(8)
            EasyText { id: label; width: Look.px(90); height: Look.px(38); verticalAlignment: Text.AlignVCenter; size: pg.size; text: one.modelData[1] }
            KeyPick { id: key; width: Math.min(natural, parent.width - label.width - parent.spacing); action: one.modelData[0]; what: one.modelData[1] }
        }
    }
}

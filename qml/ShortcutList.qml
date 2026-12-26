// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// What can have a shortcut key, each with its key (KeyPick.qml): the ones
// most people want, and all of them when asked. In both Settings pages.
import QtQuick
import LanternAudio

Column {
    id: list_
    property bool all: false
    property bool simple: false
    property bool cant: false   // the desktop was asked just now and has no way
    readonly property var usual: ["mic", "louder", "quieter", "stream", "replay", "swap"]
    readonly property var list: { try { return JSON.parse(ShortcutKeys.keys_json) } catch (e) { return [] } }
    readonly property int size: simple ? 15 : 13
    // Under a heading for each kind, as the list comes.
    function startsGroup(i) { return i === 0 || (i < list.length && list[i - 1].group !== list[i].group) }
    // The usual ones, and any other that has a key.
    function inSight(k) { return all || usual.indexOf(k.id) >= 0 || k.keys !== "" }
    spacing: Look.px(8)
    EasyText {
        objectName: "shortcutkeysnote"
        visible: text !== ""
        width: parent.width; wrapMode: Text.WordWrap; size: 14
        color: ShortcutKeys.state === "asking" ? Look.c.dim : Look.c.bad
        text: ShortcutKeys.state === "asking" ? qsTr("Your desktop is asking which keys to use. Look for its window.")
            : ShortcutKeys.state === "refused" ? qsTr("No keys were picked. Press a button below to be asked once more.")
            : list_.cant || ShortcutKeys.state === "missing"
            ? (list_.cant ? qsTr("Your desktop can't set shortcut keys for apps this way, so this is off again.") : qsTr("Your desktop can't set shortcut keys for apps this way."))
              + " " + qsTr("You can still make your own:") + "\n"
              + (list_.simple ? qsTr("1. In Advanced's Settings, turn on \"Let other programs on this PC control Lantern Audio\".") : qsTr("1. Turn on the switch below, \"Let other programs on this PC control Lantern Audio\".")) + "\n"
              + qsTr("2. Open your desktop's keyboard settings and add a custom shortcut.") + "\n"
              + qsTr("3. As the command, use lantern-audio do mic toggle to mute and unmute your mic. (With the AppImage, put its own file name in place of lantern-audio.)") + "\n"
              + qsTr("4. Click the new shortcut's key binding and press the key you want.") : ""
    }
    Repeater {
        model: list_.list.length
        Column {
            id: one
            required property int index
            readonly property var key: list_.list[index] || ({ id: "", about: "", group: "", keys: "" })
            visible: list_.inSight(key)
            width: list_.width; spacing: Look.px(6)
            EasyText {
                objectName: "shortcutgroup:" + one.key.group
                visible: list_.all && list_.startsGroup(one.index)
                topPadding: one.index === 0 ? 0 : Look.px(8)
                text: one.key.group; size: 14; font.weight: Font.Bold; color: Look.c.dim
            }
            Flow {
                objectName: "shortcut:" + one.key.id
                width: parent.width; spacing: Look.px(6)
                readonly property bool wide: width >= Look.px(480)
                EasyText { width: parent.wide ? parent.width * 0.55 : parent.width; height: parent.wide ? Math.max(implicitHeight, Look.px(38)) : implicitHeight; verticalAlignment: Text.AlignVCenter; wrapMode: Text.WordWrap; size: list_.size; text: one.key.about }
                KeyPick { width: parent.wide ? parent.width * 0.45 - parent.spacing : parent.width; action: one.key.id; what: one.key.about }
            }
        }
    }
    EasyButton { objectName: "shortcutkeysall"; height: Look.px(38); text: list_.all ? qsTr("Show fewer") : qsTr("Show everything that can have a key"); onClicked: list_.all = !list_.all }
}

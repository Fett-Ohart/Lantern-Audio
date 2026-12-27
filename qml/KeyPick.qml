// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The key for one shortcut (src/shortcut_keys.rs). Where the desktop looks
// after shortcut keys, it asks; where it can't (Linux Mint, say), press the
// button and then the key.
import QtQuick
import QtQuick.Window
import LanternAudio

Column {
    id: kp
    property string action: ""         // which shortcut, by its id
    property string what: ""           // what it does, for screen readers
    property string how: ShortcutKeys.state
    // Every key we hold is let go while one is picked, or a used one would act.
    property var listen: (on) => ShortcutKeys.listen(on)
    readonly property var mine: { try { return JSON.parse(ShortcutKeys.keys_json).find((k) => k.id === kp.action) || {} } catch (e) { return {} } }
    property bool catching: false
    property bool soon: false          // switched on just now, to pick a key
    property string wrong: ""
    property bool cant: false
    // Asked from here, and the desktop has no way to do it.
    property bool asked: false
    readonly property bool noWay: asked && !!Window.window && Window.window.noShortcutKeys === true
    // As wide as its button, or as its words need.
    readonly property real natural: note.visible ? Look.px(320) : pick.implicitWidth + (forget.visible ? forget.implicitWidth + Look.px(8) : 0)
    width: natural; spacing: 0

    function begin() {
        wrong = ""; cant = false
        if (how === "own") { catching = true; catcher.forceActiveFocus(); listen(false) }   // (in this order: another one still waiting takes them back when it loses the focus)
        else if (how === "on") cant = !ShortcutKeys.change_keys()
        else { soon = true; asked = true; Window.window.setShortcutKeys(true) }   // (off until now)
    }
    function goTo() { pick.forceActiveFocus() }
    function end() { if (!catching) return; catching = false; listen(true) }
    onHowChanged: if (soon && how !== "asking") { soon = false; if (how === "own") begin() }
    onVisibleChanged: if (!visible) end()
    Component.onDestruction: end()

    Item {
        id: catcher
        objectName: "keycatch:" + kp.action
        width: 1; height: 0
        onActiveFocusChanged: if (!activeFocus) kp.end()
        // Before the window's own keys get it.
        Keys.onShortcutOverride: (e) => { if (kp.catching) e.accepted = true }
        Keys.onPressed: (e) => {
            if (!kp.catching) return
            e.accepted = true
            if ([Qt.Key_Shift, Qt.Key_Control, Qt.Key_Alt, Qt.Key_Meta, Qt.Key_AltGr, Qt.Key_Super_L, Qt.Key_Super_R, Qt.Key_CapsLock, Qt.Key_NumLock].indexOf(e.key) >= 0 || e.isAutoRepeat) return
            if (e.key === Qt.Key_Escape && e.modifiers === Qt.NoModifier) { kp.end(); pick.forceActiveFocus(); return }
            kp.wrong = ShortcutKeys.pick_key(kp.action, e.key, e.nativeScanCode, e.modifiers)
            if (kp.wrong === "") { kp.end(); pick.forceActiveFocus() }
            else kp.listen(false)
        }
    }
    Flow {
        width: parent.width; spacing: Look.px(8)
        EasyButton {
            id: pick
            objectName: "keypick:" + kp.action
            height: Look.px(38); kind: kp.catching ? "main" : "plain"
            text: kp.catching ? qsTr("Press the key now") : kp.mine.keys ? kp.mine.keys : qsTr("Set a key")
            says: kp.catching ? qsTr("Press the key now. Escape: never mind") : kp.mine.keys ? qsTr("%1: %2. Change the key").arg(kp.what).arg(kp.mine.keys) : qsTr("%1: set a key").arg(kp.what)
            onClicked: kp.catching ? kp.end() : kp.begin()
        }
        EasyButton {
            id: forget
            objectName: "keyforget:" + kp.action
            visible: kp.how === "own" && !kp.catching && !!kp.mine.keys
            height: Look.px(38); kind: "ghost"; icon: "x"; text: qsTr("Take it off"); says: qsTr("%1: take its key off").arg(kp.what)
            onClicked: { kp.wrong = ""; ShortcutKeys.forget_key(kp.action); pick.forceActiveFocus() }
        }
    }
    EasyText {
        id: note
        objectName: "keywrong:" + kp.action
        visible: text !== ""; width: parent.width; wrapMode: Text.WordWrap; size: 14
        color: kp.catching && kp.wrong === "" || kp.cant ? Look.c.dim : Look.c.bad
        text: kp.wrong !== "" ? kp.wrong
            : kp.catching ? qsTr("An F key, or two of Ctrl, Alt and Shift with another key. Escape: never mind.")
            : kp.mine.busy ? qsTr("Another program has this key right now. Pick another one.")
            : kp.noWay ? qsTr("Your desktop can't set shortcut keys for apps this way. Settings says how to make one yourself.")
            : kp.cant ? qsTr("You can change them in your desktop's own settings, under keyboard shortcuts. Look for Lantern Audio.") : ""
    }
}

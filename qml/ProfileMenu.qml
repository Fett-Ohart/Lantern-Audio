// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The profile picker on the Mixer page: the list of profiles, and a button
// with everything else (new, rename, delete, back up, restore).
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Item {
    id: root
    objectName: "profilemenu"
    readonly property var t: Theme.c
    readonly property var names: root.readNames(DeviceHub.revision)
    function readNames(rev) { try { return JSON.parse(DeviceHub.profiles_json) } catch (e) { return [] } }
    readonly property string active: DeviceHub.active_profile
    implicitWidth: 250; implicitHeight: 32
    // For the self-test, which can't reach inside popups otherwise.
    readonly property alias menuPopup: menu
    readonly property alias namePopup: nameBox
    readonly property alias deletePopup: confirmDelete
    readonly property alias notePopup: notePop

    function say(text) { note.text = text; if (text !== "") { notePop.open(); noteTimer.restart() } }

    Drop {
        id: pick
        objectName: "profilepick"
        width: parent.width - 40; height: parent.height
        textColor: root.t.text; size: 13
        model: root.names
        currentIndex: root.names.indexOf(root.active)
        onActivated: (i) => { if (!DeviceHub.switch_profile(root.names[i])) root.say(DeviceHub.profile_message) }
    }

    Rectangle {
        id: gear
        objectName: "profilemenu:open"
        x: parent.width - 32; width: 32; height: parent.height
        radius: Math.min(root.t.radius, 8)
        color: gearArea.containsMouse ? root.t.panel2 : "transparent"
        border.color: gearArea.containsMouse || menu.visible ? root.t.accent : root.t.border
        Icon { name: "gear"; color: root.t.dim; width: 18; height: 18; anchors.centerIn: parent }
        MouseArea { id: gearArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: root.openMenu(false) }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: "Manage profiles"
        Accessible.onPressAction: root.openMenu(true)
        Keys.onSpacePressed: root.openMenu(true)
        Keys.onReturnPressed: root.openMenu(true)
        Keys.onEnterPressed: root.openMenu(true)
        Rectangle {
            visible: gear.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: gear.radius + 3
            color: "transparent"; border.width: 1; border.color: root.t.accent
        }
    }

    // Opened from the keyboard, the menu puts focus on its first item:
    // arrow keys or Tab move, Space or Enter picks, Escape closes and goes
    // back to the gear. Opened with the mouse, no item takes focus, so no
    // ring shows.
    function openMenu(byKey) { menu.byKey = byKey; menu.open() }
    function moveInMenu(from, step) {
        var n = menuItems.count
        for (var i = 1; i <= n; i++) {
            var it = menuItems.itemAt(((from + step * i) % n + n) % n)
            if (it && it.enabled) { it.forceActiveFocus(Qt.TabFocusReason); return }
        }
    }

    // Everything else about profiles.
    Popup {
        id: menu
        objectName: "profilemenu:menu"
        property bool byKey: false
        focus: true
        // Opened with the mouse, the menu itself holds focus (Escape still
        // closes it), so no item left focused from an earlier visit shows a
        // ring or answers Enter. Down or Tab then reaches the first item.
        onOpened: if (byKey) root.moveInMenu(-1, 1); else menu.contentItem.forceActiveFocus()
        onClosed: if (byKey) gear.forceActiveFocus(Qt.TabFocusReason)
        x: root.width - width; y: -height - 6; width: 260; padding: 6
        background: Rectangle { radius: Math.min(root.t.radius, 10); color: root.t.light ? root.t.panel : root.t.bg2; border.color: root.t.border }
        contentItem: Column {
            spacing: 2
            Keys.onPressed: (e) => {
                const back = e.key === Qt.Key_Up || e.key === Qt.Key_Backtab || (e.key === Qt.Key_Tab && (e.modifiers & Qt.ShiftModifier))
                if (back) root.moveInMenu(0, -1)
                else if (e.key === Qt.Key_Down || e.key === Qt.Key_Tab) root.moveInMenu(-1, 1)
                else return
                e.accepted = true
            }
            Repeater {
                id: menuItems
                model: [
                    { id: "new", text: "New profile…" },
                    { id: "rename", text: "Rename “" + root.active + "”…" },
                    { id: "delete", text: "Delete “" + root.active + "”", off: root.names.length < 2 },
                    { id: "backup", text: "Back up all profiles…", off: DeviceHub.demo },
                    { id: "restore", text: "Restore from a backup…", off: DeviceHub.demo }
                ]
                Rectangle {
                    id: menuItem
                    required property var modelData
                    required property int index
                    objectName: "profilemenu:" + modelData.id
                    width: 248; height: 30; radius: 6
                    enabled: !modelData.off
                    color: (item.containsMouse || activeFocus) && !modelData.off ? Qt.rgba(root.t.accent.r, root.t.accent.g, root.t.accent.b, 0.15) : "transparent"
                    Accessible.role: Accessible.MenuItem
                    Accessible.name: modelData.text
                    Accessible.onPressAction: root.choose(modelData.id)
                    Keys.onPressed: (e) => {
                        if (e.key === Qt.Key_Down || (e.key === Qt.Key_Tab && !(e.modifiers & Qt.ShiftModifier))) root.moveInMenu(menuItem.index, 1)
                        else if (e.key === Qt.Key_Up || e.key === Qt.Key_Backtab) root.moveInMenu(menuItem.index, -1)
                        else if (e.key === Qt.Key_Space || e.key === Qt.Key_Return || e.key === Qt.Key_Enter) root.choose(modelData.id)
                        else if (e.key === Qt.Key_Escape) menu.close()
                        else return
                        e.accepted = true
                    }
                    Rectangle {
                        visible: menuItem.activeFocus; anchors.fill: parent; radius: parent.radius
                        color: "transparent"; border.width: 1; border.color: root.t.accent
                    }
                    Txt { x: 10; anchors.verticalCenter: parent.verticalCenter; width: 230; elide: Text.ElideRight
                        text: modelData.text; color: modelData.off ? root.t.faint : root.t.text }
                    MouseArea {
                        id: item; anchors.fill: parent; hoverEnabled: true
                        cursorShape: modelData.off ? Qt.ArrowCursor : Qt.PointingHandCursor
                        onClicked: if (!modelData.off) root.choose(modelData.id)
                    }
                }
            }
            Txt {
                visible: DeviceHub.demo; width: 248; leftPadding: 10; rightPadding: 10; topPadding: 4
                wrapMode: Text.WordWrap; font.pixelSize: 11; color: root.t.dim
                text: "Demo mode has its own pretend profiles. Turn it off to back up your own."
            }
        }
    }

    function choose(what) {
        menu.close()
        if (what === "new") { nameBox.ask("new", "New profile", "It starts as a copy of “" + active + "”.", "") }
        else if (what === "rename") { nameBox.ask("rename", "Rename profile", "", active) }
        else if (what === "delete") { confirmDelete.open() }
        else if (what === "backup") { DeviceHub.back_up_profiles(); say(DeviceHub.profile_message) }
        else if (what === "restore") { DeviceHub.restore_profiles(); say(DeviceHub.profile_message) }
    }

    // Asks for a profile name.
    Popup {
        id: nameBox
        objectName: "profilename"
        property string mode: ""
        property string heading: ""
        property string hint: ""
        x: root.width - width; y: -height - 6; width: 320; padding: 14
        modal: true; focus: true
        background: Rectangle { radius: Math.min(root.t.radius, 10); color: root.t.light ? root.t.panel : root.t.bg2; border.color: root.t.border }
        function ask(m, h, tip, start) {
            mode = m; heading = h; hint = tip; field.text = start; err.text = ""
            open(); field.forceActiveFocus(); field.selectAll()
        }
        function done() {
            // The 40-character limit counts halves of an emoji, so the last
            // one can be cut in two; drop a half left at the end.
            var s = field.text
            if (/[\uD800-\uDBFF]$/.test(s)) s = s.slice(0, -1)
            const ok = mode === "new" ? DeviceHub.create_profile(s) : DeviceHub.rename_profile(root.active, s)
            if (ok) close(); else err.text = DeviceHub.profile_message
        }
        contentItem: Column {
            spacing: 8
            Txt { text: nameBox.heading; font.weight: Font.DemiBold; font.pixelSize: 14 }
            Txt { visible: text !== ""; text: nameBox.hint; color: root.t.dim; width: 290; wrapMode: Text.WordWrap; font.pixelSize: 12 }
            TextField {
                id: field
                objectName: "profilename:field"
                width: 290; height: 34; maximumLength: 40
                font.pixelSize: 14; font.family: Theme.font
                color: root.t.text; selectByMouse: true
                background: Rectangle { radius: Math.min(root.t.radius, 8); color: root.t.panel2; border.color: field.activeFocus ? root.t.accent : root.t.border }
                onAccepted: nameBox.done()
            }
            Txt { id: err; objectName: "profilename:error"; visible: text !== ""; color: root.t.danger; width: 290; wrapMode: Text.WordWrap; font.pixelSize: 12 }
            // Right-aligned, in reading order, so Tab goes left to right.
            Row {
                spacing: 8; x: 290 - width
                PillButton { text: "Cancel"; onClicked: nameBox.close() }
                PillButton { objectName: "profilename:ok"; text: nameBox.mode === "new" ? "Create" : "Rename"; primary: true; onClicked: nameBox.done() }
            }
        }
    }

    // Deleting asks first, since it can't be undone.
    Popup {
        id: confirmDelete
        objectName: "profiledelete"
        x: root.width - width; y: -height - 6; width: 320; padding: 14
        modal: true; focus: true
        background: Rectangle { radius: Math.min(root.t.radius, 10); color: root.t.light ? root.t.panel : root.t.bg2; border.color: root.t.border }
        contentItem: Column {
            spacing: 10
            Txt { text: "Delete “" + root.active + "”?"; font.weight: Font.DemiBold; font.pixelSize: 14; width: 290; elide: Text.ElideRight }
            Txt { text: "Its settings are gone for good, and your devices switch to “" + (root.names.find(n => n !== root.active) || "") + "”."; color: root.t.dim; width: 290; wrapMode: Text.WordWrap; font.pixelSize: 12 }
            Row {
                spacing: 8; x: 290 - width
                PillButton { objectName: "profiledelete:keep"; text: "Keep it"; onClicked: confirmDelete.close() }
                PillButton { objectName: "profiledelete:ok"; text: "Delete"; primary: true
                    onClicked: { confirmDelete.close(); if (!DeviceHub.delete_profile(root.active)) root.say(DeviceHub.profile_message) } }
            }
        }
    }

    // A short note after a backup or restore, or when something can't be done.
    Popup {
        id: notePop
        objectName: "profilenote"
        x: root.width - width; y: -height - 6; width: 300; padding: 12
        background: Rectangle { radius: Math.min(root.t.radius, 10); color: root.t.light ? root.t.panel : root.t.bg2; border.color: root.t.accent }
        contentItem: Txt { id: note; objectName: "profilenote:text"; width: 276; wrapMode: Text.WordWrap; font.pixelSize: 12 }
        Timer { id: noteTimer; interval: 7000; onTriggered: notePop.close() }
    }
}

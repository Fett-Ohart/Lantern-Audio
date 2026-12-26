// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The profile picker on the Mixer page: the list of profiles, and a button
// with everything else (new, rename, delete, back up, restore). A profile
// that isn't in use can be deleted from the list of the others without
// putting it on the devices first.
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
    // The active profile's snapshots, newest first.
    readonly property var snaps: root.readSnaps(DeviceHub.revision)
    function readSnaps(rev) { try { return JSON.parse(DeviceHub.snapshots()) } catch (e) { return [] } }
    // (Asked again when the list of profiles changes.)
    function nextName(list) { return DeviceHub.profile_after_delete() }
    function when(made) { return made > 0 ? Qt.formatDateTime(new Date(made * 1000), Qt.locale().dateTimeFormat(Locale.ShortFormat)) : "" }
    implicitWidth: 250; implicitHeight: 32
    // For the self-test, which can't reach inside popups otherwise.
    readonly property alias menuPopup: menu
    readonly property alias namePopup: nameBox
    readonly property alias deletePopup: confirmDelete
    readonly property alias othersPopup: othersBox
    readonly property alias notePopup: notePop
    readonly property alias snapPopup: snapBox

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
        Tip { area: gearArea; text: menu.visible ? "" : qsTr("Manage profiles") }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: qsTr("Manage profiles")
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
                    { id: "new", text: qsTr("New profile…") },
                    { id: "rename", text: qsTr("Rename “") + root.active + "”…" },
                    { id: "delete", text: qsTr("Delete “") + root.active + "”", off: root.names.length < 2 },
                    { id: "deleteother", text: qsTr("Delete another profile…"), off: root.names.length < 2 },
                    { id: "snap", text: qsTr("Save a snapshot…") },
                    { id: "back", text: qsTr("Go back to a snapshot…"), off: root.snaps.length === 0 },
                    { id: "backup", text: qsTr("Back up all profiles…"), off: DeviceHub.demo },
                    { id: "restore", text: qsTr("Restore from a backup…"), off: DeviceHub.demo }
                ]
                Rectangle {
                    id: menuItem
                    required property var modelData
                    required property int index
                    objectName: "profilemenu:" + modelData.id
                    width: 248; height: 30; radius: 6
                    enabled: !modelData.off
                    color: (item.containsMouse || activeFocus) && !modelData.off ? Qt.alpha(root.t.accent, 0.15) : "transparent"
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
                text: qsTr("Demo mode has its own pretend profiles. Turn it off to back up your own.")
            }
        }
    }

    function choose(what) {
        menu.close()
        if (what === "new") { nameBox.ask("new", qsTr("New profile"), qsTr("It starts as a copy of “") + active + "”.", "") }
        else if (what === "rename") { nameBox.ask("rename", qsTr("Rename profile"), "", active) }
        else if (what === "delete") { confirmDelete.ask(root.active) }
        else if (what === "deleteother") { othersBox.open() }
        else if (what === "snap") {
            const today = new Date()
            nameBox.ask("snap", qsTr("Save a snapshot"), qsTr("It keeps “") + active + qsTr("” as it is right now, so you can try things and go back."),
                        Qt.locale().toString(today, "MMM d, ") + Qt.locale().toString(today, Qt.locale().timeFormat(Locale.ShortFormat)))
        }
        else if (what === "back") { snapBox.open() }
        else if (what === "backup") { DeviceHub.back_up_profiles(); say(DeviceHub.profile_message) }
        else if (what === "restore") { DeviceHub.restore_profiles(); say(DeviceHub.profile_message) }
    }

    // Asks for a profile name.
    Popup {
        id: nameBox
        objectName: "profilename"
        property string mode: ""
        // The profile it was opened for: another one can come on meanwhile
        // (a key, a knob on the Mix), and that one isn't meant.
        property string of: ""
        property string heading: ""
        property string hint: ""
        x: root.width - width; y: -height - 6; width: 320; padding: 14
        modal: true; focus: true
        background: Rectangle { radius: Math.min(root.t.radius, 10); color: root.t.light ? root.t.panel : root.t.bg2; border.color: root.t.border }
        // A copy or a snapshot of another profile than the one it names.
        Connections { target: root; function onActiveChanged() { if (nameBox.opened && nameBox.mode !== "rename") nameBox.close() } }
        function ask(m, h, tip, start) {
            mode = m; of = root.active; heading = h; hint = tip; field.text = start; err.text = ""
            open(); field.forceActiveFocus(); field.selectAll()
        }
        function done() {
            // The 40-character limit counts halves of an emoji, so the last
            // one can be cut in two; drop a half left at the end.
            var s = field.text
            if (/[\uD800-\uDBFF]$/.test(s)) s = s.slice(0, -1)
            const ok = mode === "new" ? DeviceHub.create_profile(s) : mode === "snap" ? DeviceHub.take_snapshot(s) : DeviceHub.rename_profile(of, s)
            if (ok) { close(); if (mode === "snap") root.say(DeviceHub.profile_message) } else err.text = DeviceHub.profile_message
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
                PillButton { text: qsTr("Cancel"); onClicked: nameBox.close() }
                PillButton { objectName: "profilename:ok"; text: nameBox.mode === "new" ? qsTr("Create") : nameBox.mode === "snap" ? qsTr("Save") : qsTr("Rename"); primary: true; onClicked: nameBox.done() }
            }
        }
    }

    // Deleting asks first, since it can't be undone.
    Popup {
        id: confirmDelete
        objectName: "profiledelete"
        // The profile to delete: the one in use, or another one.
        property string target: ""
        function ask(name) { target = name; open() }
        x: root.width - width; y: -height - 6; width: 320; padding: 14
        modal: true; focus: true
        background: Rectangle { radius: Math.min(root.t.radius, 10); color: root.t.light ? root.t.panel : root.t.bg2; border.color: root.t.border }
        contentItem: Column {
            spacing: 10
            Txt { text: qsTr("Delete “") + confirmDelete.target + "”?"; font.weight: Font.DemiBold; font.pixelSize: 14; width: 290; elide: Text.ElideRight }
            Txt {
                objectName: "profiledelete:text"
                text: confirmDelete.target === root.active
                    ? qsTr("Its settings are gone for good, and your devices switch to “") + root.nextName(root.names) + "”."
                    : qsTr("Its settings are gone for good. Nothing changes on your devices.")
                color: root.t.dim; width: 290; wrapMode: Text.WordWrap; font.pixelSize: 12
            }
            Row {
                spacing: 8; x: 290 - width
                PillButton { objectName: "profiledelete:keep"; text: qsTr("Keep it"); onClicked: confirmDelete.close() }
                PillButton { objectName: "profiledelete:ok"; text: qsTr("Delete"); primary: true
                    onClicked: { confirmDelete.close(); if (!DeviceHub.delete_profile(confirmDelete.target)) root.say(DeviceHub.profile_message) } }
            }
        }
    }

    // The profiles not in use, to delete one without putting it on the
    // devices first.
    Popup {
        id: othersBox
        objectName: "profileothers"
        readonly property var others: root.names.filter(n => n !== root.active)
        x: root.width - width; y: -height - 6; width: 320; padding: 14
        modal: true; focus: true
        background: Rectangle { radius: Math.min(root.t.radius, 10); color: root.t.light ? root.t.panel : root.t.bg2; border.color: root.t.border }
        function remove(name) { close(); confirmDelete.ask(name) }
        contentItem: Column {
            spacing: 8
            Txt { text: qsTr("Delete another profile"); font.weight: Font.DemiBold; font.pixelSize: 14 }
            Txt { text: qsTr("The profile you're using stays on your devices."); color: root.t.dim; width: 292; wrapMode: Text.WordWrap; font.pixelSize: 12 }
            Flickable {
                id: othersView
                width: 292; height: Math.min(contentHeight, 236)
                contentWidth: width; contentHeight: othersList.height
                clip: true; boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar { policy: othersView.contentHeight > othersView.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
                Column {
                    id: othersList
                    width: 280; spacing: 4
                    Repeater {
                        id: otherRows
                        model: othersBox.others
                        Rectangle {
                            id: otherRow
                            required property var modelData
                            readonly property string name: modelData
                            readonly property alias deleteButton: dropOther
                            width: othersList.width; height: 38; radius: 6; color: root.t.panel2
                            Txt { x: 10; anchors.verticalCenter: parent.verticalCenter; width: parent.width - 94; elide: Text.ElideRight
                                text: otherRow.modelData; font.pixelSize: 13 }
                            PillButton { id: dropOther; text: qsTr("Delete"); height: 28; width: 64
                                anchors.right: parent.right; anchors.rightMargin: 8; anchors.verticalCenter: parent.verticalCenter
                                Accessible.name: qsTr("Delete the profile ") + otherRow.modelData
                                onClicked: othersBox.remove(otherRow.modelData) }
                        }
                    }
                }
            }
            PillButton { objectName: "profileothers:close"; text: qsTr("Close"); x: 292 - width; onClicked: othersBox.close() }
        }
        readonly property alias rows: otherRows
    }

    // The active profile's snapshots, to go back to or delete.
    Popup {
        id: snapBox
        objectName: "snapshots"
        x: root.width - width; y: -height - 6; width: 360; padding: 14
        modal: true; focus: true
        background: Rectangle { radius: Math.min(root.t.radius, 10); color: root.t.light ? root.t.panel : root.t.bg2; border.color: root.t.border }
        // (Here and not in the row, which is gone once its snapshot is.)
        function remove(name) { closeSnaps.forceActiveFocus(); DeviceHub.delete_snapshot(name); if (root.snaps.length === 0) close() }
        function back(name) { close(); DeviceHub.go_back(name); root.say(DeviceHub.profile_message) }
        contentItem: Column {
            spacing: 8
            Txt { text: qsTr("Go back to a snapshot"); font.weight: Font.DemiBold; font.pixelSize: 14 }
            Txt { text: qsTr("Your devices change to match. What you have now is kept as a snapshot too."); color: root.t.dim; width: 332; wrapMode: Text.WordWrap; font.pixelSize: 12 }
            Flickable {
                id: snapView
                width: 332; height: Math.min(contentHeight, 236)
                contentWidth: width; contentHeight: snapList.height
                clip: true; boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar { policy: snapView.contentHeight > snapView.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
                Column {
                    id: snapList
                    width: 320; spacing: 4
                    Repeater {
                        id: snapRows
                        model: root.snaps
                        Rectangle {
                            id: snapRow
                            required property var modelData
                            required property int index
                            objectName: "snapshot:" + index
                            readonly property alias goButton: goBack
                            readonly property alias deleteButton: drop
                            width: snapList.width; height: 44; radius: 6; color: root.t.panel2
                            Column {
                                x: 10; anchors.verticalCenter: parent.verticalCenter; width: parent.width - 166
                                Txt { width: parent.width; elide: Text.ElideRight; text: snapRow.modelData.name; font.pixelSize: 13 }
                                Txt { width: parent.width; elide: Text.ElideRight; text: root.when(snapRow.modelData.made); font.pixelSize: 11; color: root.t.dim }
                            }
                            Row {
                                anchors.right: parent.right; anchors.rightMargin: 8; anchors.verticalCenter: parent.verticalCenter; spacing: 6
                                PillButton { id: goBack; text: qsTr("Go back"); height: 28; width: 76
                                    Accessible.name: qsTr("Go back to ") + snapRow.modelData.name
                                    onClicked: snapBox.back(snapRow.modelData.name) }
                                PillButton { id: drop; text: qsTr("Delete"); height: 28; width: 64
                                    Accessible.name: qsTr("Delete the snapshot ") + snapRow.modelData.name
                                    // The row goes away: keep keyboard focus in the box.
                                    onClicked: snapBox.remove(snapRow.modelData.name) }
                            }
                        }
                    }
                }
            }
            PillButton { id: closeSnaps; objectName: "snapshots:close"; text: qsTr("Close"); x: 332 - width; onClicked: snapBox.close() }
        }
        readonly property alias rows: snapRows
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

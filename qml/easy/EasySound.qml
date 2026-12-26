// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Simple view's first page: slide a lantern, press an app. The same
// things as a list are one switch away.
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    property bool asList: false
    signal listPicked(bool on)
    property var devices: []
    // Real levels from the window (Main Out, Mic, Chat..Extra 2, Stream).
    property var live: []
    property bool micHeard: false
    signal openMic()

    readonly property EasyMixer mixer: mixer_
    EasyMixer { id: mixer_; demo: page.demo }

    readonly property real edge: Look.px(28)
    readonly property real gap: Look.px(12)
    readonly property real inner: width - 2 * edge
    readonly property bool roomy: inner >= Look.px(840)
    // Room for two things beside each other, also in the smallest window, so
    // the lanterns aren't pushed out of sight.
    readonly property bool paired: inner >= Look.px(620)
    contentWidth: width; contentHeight: col.height + 2 * edge
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    // Demo mode's pretend sound.
    property var demoLevels: [0, 0, 0, 0, 0, 0, 0, 0, 0]
    readonly property var levels: demo ? demoLevels : live
    property real clock: 0
    readonly property bool onScreen: visible && Window.window !== null && Window.window.visible && Window.window.visibility !== Window.Minimized && Window.window.drawn !== false
    FrameAnimation {
        running: page.demo && page.onScreen
        onTriggered: {
            page.clock += frameTime
            const out = []
            for (let i = 0; i < MixState.chans.count; i++) {
                const wobble = 0.5 + 0.25 * Math.sin(page.clock * (2.1 + i * 0.7)) + 0.25 * Math.sin(page.clock * (5.3 + i * 1.3) + i)
                const to = MixState.chans.get(i).activity * (0.55 + 0.45 * wobble), was = page.demoLevels[i] || 0
                out.push(to > was ? to : was + (to - was) * Math.min(1, frameTime * 6))
            }
            page.demoLevels = out
            MixState.pretendToHear(page.clock)
        }
    }

    readonly property var noApp: ({ name: "", key: "", channel: 0, level: 0, muted: false, ids: [] })

    // ---- One app's panel -------------------------------------------------
    property string openKey: ""
    readonly property alias appPanel: panel
    EasyAppPanel {
        id: panel
        mixer: mixer_
        app: page.openKey === "" ? null : mixer_.apps.find((a) => a.key === page.openKey) || null
        onAppChanged: if (app === null && opened) close()      // it stopped playing
        onClosed: { const b = parent; page.openKey = ""; if (b && b.forceActiveFocus) b.forceActiveFocus(Qt.PopupFocusReason) }
    }
    // Beside its button, so that stays in sight; under it when there's no room.
    function openApp(app, button) {
        openKey = app.key
        panel.parent = button
        const at = button.mapToItem(null, 0, 0).x, space = Look.px(10), wide = Window.window.width
        const right = at + button.width + space + panel.width < wide, left = at - space - panel.width > 0
        panel.x = right ? button.width + space : left ? -panel.width - space : 0
        panel.y = right || left ? -Look.px(20) : button.height + 6
        panel.open()
    }

    // ---- Dragging an app to a lantern ------------------------------------
    property var dragged: null
    property point dragAt: Qt.point(0, 0)
    property int dropOn: -1
    function dragTo(item, x, y) {
        dragAt = item.mapToItem(page.contentItem, x, y)
        dropOn = -1
        for (let k = 0; k < cards.count; k++) {
            const c = cards.itemAt(k), p = c.mapFromItem(page.contentItem, dragAt.x, dragAt.y)
            if (p.x >= 0 && p.y >= 0 && p.x < c.width && p.y < c.height) dropOn = c.modelData
        }
    }
    function drop() { const a = dragged, to = dropOn; dragged = null; dropOn = -1; if (a && to > 0) mixer_.moveApp(a, to) }

    // ---- A lantern's own panel, and dragging it to another place ----------
    readonly property alias ownPanel: own
    EasyChannelPanel { id: own; mixer: mixer_; demo: page.demo; onPlaced: page.again = chan; onClosed: if (parent) parent.forceActiveFocus(Qt.PopupFocusReason) }
    // Moved in the row, which is made anew then: its panel opens again there.
    property int again: -1
    function openOwn(i, button) { own.chan = i; own.parent = button; own.x = 0; own.y = button.height + 6; own.open() }
    property int pulled: -1            // the lantern being dragged
    function dropLantern() {
        const from = pulled, to = dropOn
        pulled = -1; dropOn = -1
        if (from > 1 && to > 1 && from !== to) MixState.placeChannel(from, MixState.shown.indexOf(to))
    }
    readonly property alias adding: adder
    EasyAdd { id: adder; simple: true; demo: page.demo }

    // Its name: press it for its own panel, drag it to move the lantern.
    component Name: Item {
        id: nm
        property int chan: -1
        property string text: ""
        property bool middle: false
        property int size: 16
        objectName: "easyname:" + chan
        implicitHeight: Math.max(nmText.height, Look.px(28))
        function go() { page.openOwn(chan, nm) }
        Component.onCompleted: if (page.again === chan) { page.again = -1; Qt.callLater(go) }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: text
        Accessible.description: qsTr("What plays on it, add an app, its name and its place")
        Accessible.onPressAction: go()
        Keys.onSpacePressed: go()
        Keys.onReturnPressed: go()
        Keys.onEnterPressed: go()
        Keys.onMenuPressed: go()
        EasyText { id: nmText; text: nm.text; size: nm.size; font.weight: Font.ExtraBold; elide: Text.ElideRight; anchors.verticalCenter: parent.verticalCenter
            x: nm.middle ? Look.px(24) : 0; width: nm.width - x - Look.px(24); horizontalAlignment: nm.middle ? Text.AlignHCenter : Text.AlignLeft }
        EasyIcon { name: "dots"; size: 18; color: nmArea.containsMouse ? Look.c.accent : Look.c.dim; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter }
        MouseArea {
            id: nmArea
            anchors.fill: parent; hoverEnabled: true; preventStealing: true; cursorShape: page.pulled >= 0 ? Qt.ClosedHandCursor : Qt.PointingHandCursor
            property point from
            onPressed: (e) => from = Qt.point(e.x, e.y)
            onPositionChanged: (e) => {
                if (!pressed || page.asList) return
                if (page.pulled < 0 && Math.abs(e.x - from.x) + Math.abs(e.y - from.y) > 10) page.pulled = nm.chan
                if (page.pulled >= 0) page.dragTo(nm, e.x, e.y)
            }
            onReleased: { if (page.pulled >= 0) page.dropLantern(); else nm.go() }
            onCanceled: { page.pulled = -1; page.dropOn = -1 }
        }
        EasyRing { on: nm.activeFocus }
    }

    component Card: Rectangle { radius: Look.px(18); color: Look.c.panel }

    component AppButton: Rectangle {
        id: ab
        property var app: null
        objectName: "easyapp:" + app.name
        height: Look.px(38); radius: Look.px(10); color: Look.c.up
        border.width: 2; border.color: page.openKey === app.key ? Look.c.accent : abArea.containsMouse ? Look.c.dim : "transparent"
        opacity: page.dragged && page.dragged.key === app.key ? 0.4 : 1
        function go() { page.openApp(app, ab) }
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: (app.muted ? qsTr("%1, muted") : "%1").arg(app.name)
        Accessible.description: qsTr("Its own volume, or move it to another lantern")
        Accessible.onPressAction: go()
        Keys.onSpacePressed: go()
        Keys.onReturnPressed: go()
        Keys.onEnterPressed: go()
        EasyText { text: ab.app.name; size: 14; font.weight: Font.DemiBold; elide: Text.ElideRight; x: Look.px(10); width: arrow.x - x - 4; anchors.verticalCenter: parent.verticalCenter; anchors.verticalCenterOffset: -Look.px(2); color: ab.app.muted ? Look.c.bad : Look.c.text }
        LevelLine { x: Look.px(10); width: parent.width - 2 * x; height: Look.px(4); anchors.bottom: parent.bottom; anchors.bottomMargin: Look.px(3); level: ab.app.muted ? 0 : mixer_.heard(ab.app) }
        EasyIcon { id: arrow; name: ab.app.muted ? "mute" : "down"; size: 14; color: ab.app.muted ? Look.c.bad : Look.c.dim; x: parent.width - width - Look.px(10); anchors.verticalCenter: parent.verticalCenter }
        MouseArea {
            id: abArea
            anchors.fill: parent; hoverEnabled: true; preventStealing: true; cursorShape: page.dragged ? Qt.ClosedHandCursor : Qt.PointingHandCursor
            property point from
            property bool moved: false
            onPressed: (e) => { from = Qt.point(e.x, e.y); moved = false }
            onPositionChanged: (e) => {
                if (!pressed || page.asList) return
                if (!moved && Math.abs(e.x - from.x) + Math.abs(e.y - from.y) > 10) { moved = true; page.dragged = ab.app }
                if (moved) page.dragTo(ab, e.x, e.y)
            }
            onReleased: { if (moved) page.drop(); else ab.go() }
            onCanceled: { page.dragged = null; page.dropOn = -1 }
        }
        EasyRing { on: ab.activeFocus }
    }

    Column {
        id: col
        x: page.edge; y: Look.px(12); width: page.inner; spacing: Look.px(16)

        // Title, and lanterns or list.
        Flow {
            width: parent.width; spacing: Look.px(16)
            Column {
                width: page.paired ? parent.width - view.width - parent.spacing : parent.width
                EasyText { text: qsTr("Sound"); size: 26; font.weight: Font.ExtraBold; Accessible.role: Accessible.Heading; Accessible.name: text }
                EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim
                    text: page.asList ? qsTr("Slide to make something louder or quieter. Press You or Stream to choose who hears it.")
                                      : qsTr("Slide a lantern up or down. Press an app for its own volume, or to move it.") }
            }
            EasyPick { id: view; objectName: "easyview"; choices: [qsTr("Lanterns"), qsTr("List")]; current: page.asList ? 1 : 0; says: qsTr("Show your sound as"); onPicked: (i) => page.listPicked(i === 1) }
        }

        // Nothing here moves any sound until Lantern's channels are on.
        Card {
            objectName: "easy:off"
            visible: !mixer_.working
            width: parent.width; height: offCol.height + Look.px(36)
            border.width: offCol.looking ? 0 : 2; border.color: Look.c.accent
            Column {
                id: offCol
                x: Look.px(20); y: Look.px(18); width: parent.width - 2 * x; spacing: Look.px(10)
                readonly property bool looking: SoundHub.state === "starting"      // not read yet
                readonly property bool busy: SoundHub.state === "restarting" || looking
                readonly property bool step: SoundHub.state === "restart" && SoundHub.enabled
                EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 17; strong: true; text: offCol.looking ? qsTr("Looking at your sound…") : offCol.busy ? qsTr("Restarting your computer's sound…") : offCol.step ? qsTr("One step left") : qsTr("Lantern isn't looking after your sound yet") }
                EasyText { width: parent.width; wrapMode: Text.WordWrap; visible: !offCol.busy; color: SoundHub.state === "missing" ? Look.c.bad : Look.c.dim
                    text: SoundHub.state === "missing" ? SoundHub.problem
                        : offCol.step ? qsTr("Your computer's sound needs a quick restart to light the lanterns. Everything goes quiet for a second or two.")
                        : qsTr("Turn it on, and your apps play through these lanterns. You can turn it off again in Settings.") }
                EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.bad; visible: SoundHub.problem !== "" && SoundHub.state !== "missing" && !offCol.busy; text: SoundHub.problem }
                EasyButton { objectName: "easy:turnon"; kind: "main"; visible: !SoundHub.enabled && SoundHub.state !== "missing" && !offCol.busy; text: qsTr("Turn it on"); onClicked: SoundHub.set_enabled_by_user(true) }
                EasyButton { objectName: "easy:restart"; kind: "main"; visible: offCol.step; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
            }
        }

        // After an update: some of what's new starts with the next restart of
        // the sound. (A picked sound asks for it beside itself.)
        Card {
            objectName: "easy:updated"
            visible: !page.demo && mixer_.working && SoundHub.state === "on" && (SoundHub.update_pending || SoundHub.name_waits) && !SoundHub.channel_waits && !MixState.soundWaits
            width: parent.width; height: news.height + Look.px(28)
            Flow {
                id: news
                x: Look.px(20); y: Look.px(14); width: parent.width - 2 * x; spacing: Look.px(16)
                EasyFit { height: Math.max(Look.px(40), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap
                    text: !SoundHub.update_pending ? qsTr("Your lanterns already work. Other programs show their new names after a quick restart of the sound, or the next time you log in.")
                        : qsTr("Lantern has something new for your sound. It starts after a quick restart of the sound, or the next time you log in.") }
                EasyButton { objectName: "easy:updaterestart"; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
            }
        }

        // What you listen on, and how loud everything is.
        Card {
            width: parent.width; height: hear.y + hear.height + Look.px(18)
            EasyHear { id: hear; x: listen.x; y: listen.y + listen.height + Look.px(16); width: listen.width; roomy: page.paired }
            Flow {
                id: listen
                x: Look.px(20); y: Look.px(18); width: parent.width - 2 * x; spacing: Look.px(24)
                Column {
                    id: where
                    width: page.paired ? Math.min(Look.px(400), parent.width / 2) : parent.width; spacing: Look.px(6)
                    EasyText { text: qsTr("You hear everything on"); size: 14; font.weight: Font.DemiBold; color: Look.c.dim }
                    Flow {
                        width: parent.width; spacing: Look.px(10)
                        EasyDrop {
                            objectName: "easy:listening"
                            width: Math.min(parent.width - (test.visible && page.roomy ? test.width + parent.spacing : 0), Look.px(320)); icon: "ear"
                            Accessible.name: qsTr("You hear everything on")
                            // Say so while nothing is picked or it's unplugged:
                            // the first in the list would look like the choice.
                            readonly property bool there: mixer_.outputs.some((o) => o.name === SoundHub.listen_on)
                            readonly property bool extra: !page.demo && !there
                            model: page.demo ? [qsTr("Desk headset"), qsTr("Speakers")] : (extra ? [SoundHub.listen_gone ? qsTr("Not plugged in") : qsTr("Nothing yet")] : []).concat(mixer_.outputs.map((o) => o.label))
                            currentIndex: model === undefined ? -1 : page.demo ? MixState.demoListen : extra ? 0 : mixer_.outputs.findIndex((o) => o.name === SoundHub.listen_on)
                            onActivated: (i) => { const k = extra ? i - 1 : i; if (page.demo) MixState.demoListen = i; else if (k >= 0 && k < mixer_.outputs.length) SoundHub.pick_listening(mixer_.outputs[k].name) }
                        }
                        // Three notes, out of whatever is picked here.
                        EasyButton { id: test; objectName: "easy:test"; visible: mixer_.working && SoundHub.state === "on"; height: Look.px(44); icon: "play"; text: qsTr("Test sound"); onClicked: SoundHub.test_sound(6) }
                    }
                    EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 13; color: Look.c.dim; visible: !page.demo && (SoundHub.listen_gone || SoundHub.listen_instead)
                        text: SoundHub.listen_gone ? qsTr("Plug in headphones or speakers, and you hear it again.") : qsTr("Your usual one isn't there, so it plays here.") }
                }
                Column {
                    width: page.paired ? parent.width - where.width - parent.spacing : parent.width; spacing: Look.px(8)
                    Item {
                        width: parent.width; height: allName.height
                        EasyText { id: allName; text: mixer_.allMuted ? qsTr("All sound (muted)") : qsTr("All sound"); strong: true; color: mixer_.allMuted ? Look.c.bad : Look.c.text }
                        EasyText { text: Math.round(mixer_.allSound * 100); strong: true; anchors.right: parent.right }
                    }
                    Row {
                        width: parent.width; spacing: Look.px(14)
                        EasySlider { objectName: "easy:all"; width: parent.width - allMute.width - parent.spacing; anchors.verticalCenter: parent.verticalCenter; thick: 16; says: qsTr("All sound"); value: mixer_.allSound; level: page.levels[0] || 0; off: mixer_.allMuted
                            // Only what you hear: the stream's own loudness stays.
                            onMoved: (v) => MixState.setOneLevel(0, "you", v) }
                        EasyMute { id: allMute; objectName: "easy:allmute"; name: qsTr("All sound"); muted: mixer_.allMuted; onClicked: MixState.toggleMute(0, "you") }
                    }
                }
            }
        }

        // A button on a Mix can do this, so it has to show.
        Card {
            objectName: "easy:nostream"
            visible: mixer_.streamSilent
            width: parent.width; height: hush.height + Look.px(28)
            Flow {
                id: hush
                x: Look.px(20); y: Look.px(14); width: parent.width - 2 * x; spacing: Look.px(16)
                EasyFit { height: Math.max(Look.px(40), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap; strong: true; color: Look.c.bad; text: qsTr("Your stream is muted: it hears none of this.") }
                EasyButton { objectName: "easy:wakestream"; icon: "stream"; text: qsTr("Let it hear you again"); onClicked: mixer_.wakeStream() }
            }
        }

        // Apps that don't play through a lantern.
        Card {
            objectName: "easy:homeless"
            visible: mixer_.working && mixer_.homeless.length > 0
            width: parent.width; height: lost.height + Look.px(28)
            Column {
                id: lost
                x: Look.px(20); y: Look.px(14); width: parent.width - 2 * x; spacing: Look.px(8)
                EasyText { width: parent.width; wrapMode: Text.WordWrap; strong: true; text: qsTr("Not on a lantern yet. Press one to choose where it goes.") }
                Flow { width: parent.width; spacing: Look.px(8); Repeater { model: mixer_.homeless.length; AppButton { required property int index; app: mixer_.homeless[index] || page.noApp; width: Look.px(190) } } }
            }
        }

        // Something plays in a channel that isn't in the row.
        Repeater {
            model: !mixer_.working || mixer_.busyHidden === "[]" ? 0 : mixer_.hiddenOnes.length
            Card {
                id: tucked
                required property int index
                readonly property var one: mixer_.hiddenOnes[index] || ({ i: -1, name: "", what: "" })
                readonly property var apps: mixer_.appsIn(one.i)
                objectName: "easy:hidden:" + one.i
                width: parent.width; height: tuck.height + Look.px(28)
                Flow {
                    id: tuck
                    x: Look.px(20); y: Look.px(14); width: parent.width - 2 * x; spacing: Look.px(12)
                    EasyFit { height: Math.max(Look.px(44), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap
                        text: qsTr("Playing in %1, which isn't shown here: %2").arg(tucked.one.name).arg(tucked.one.what) }
                    EasyButton { objectName: "easy:hidden:show"; height: Look.px(44); text: qsTr("Show %1").arg(tucked.one.name); onClicked: MixState.show(tucked.one.i) }
                    EasyDrop {
                        objectName: "easy:hidden:move"
                        visible: tucked.apps.length > 0
                        width: Math.min(parent.width, Look.px(240)); Accessible.name: qsTr("Move it to another lantern")
                        model: [qsTr("Move it to…")].concat(mixer_.lanterns.map((i) => mixer_.nameOf(i)))
                        currentIndex: 0
                        onActivated: (k) => { const to = mixer_.lanterns[k - 1]; currentIndex = 0; if (k > 0) tucked.apps.forEach((a) => mixer_.moveApp(a, to)) }
                    }
                    EasyButton { objectName: "easy:hidden:leave"; height: Look.px(44); kind: "ghost"; text: qsTr("It's fine there"); onClicked: MixState.leaveHidden(tucked.one.i, true) }
                }
            }
        }

        // ---- The lanterns -----------------------------------------------
        Grid {
            id: grid
            visible: !page.asList
            readonly property int count: mixer_.lanterns.length + (adding.visible ? 1 : 0)
            columns: Math.max(1, Math.min(count, Math.floor((page.inner + page.gap) / (Look.px(176) + page.gap))))
            readonly property real each: (page.inner - (columns - 1) * page.gap) / columns
            spacing: page.gap
            Repeater {
                id: cards
                model: page.asList ? [] : mixer_.lanterns
                Card {
                    id: card
                    required property int modelData
                    required property int index
                    readonly property var look: ({ n: mixer_.seen, v: mixer_.look(modelData) }).v
                    readonly property var apps: mixer_.appsIn(modelData)
                    // As tall as the tallest in its row.
                    readonly property int most: { let n = 1; const r = Math.floor(index / grid.columns); mixer_.lanterns.forEach((c, k) => { if (Math.floor(k / grid.columns) === r) n = Math.max(n, mixer_.appsIn(c).length) }); return n }
                    objectName: "easycard:" + modelData
                    width: grid.each; height: upper.height + Look.px(24) + Look.px(10) + most * Look.px(44)
                    border.width: page.dropOn === modelData ? 2 : 0; border.color: Look.c.accent
                    TapHandler { acceptedButtons: Qt.RightButton; onTapped: called.go() }
                    Column {
                        id: upper
                        y: Look.px(14); x: Look.px(10); width: parent.width - 2 * x; spacing: Look.px(10)
                        Name { id: called; width: parent.width; middle: true; chan: card.modelData; text: card.look.name }
                        EasyLantern { objectName: "easylantern:" + card.modelData; anchors.horizontalCenter: parent.horizontalCenter; says: qsTr("%1, volume").arg(card.look.name)
                            value: card.look.value; level: page.levels[card.modelData] || 0; off: card.look.muted; onMoved: (v) => mixer_.setVolume(card.modelData, v)
                            gliding: MixState.glides[card.modelData] !== undefined; onGlideTo: (v) => MixState.glideTo(card.modelData, v) }
                        EasyWho { objectName: "easywho:" + card.modelData; anchors.horizontalCenter: parent.horizontalCenter; name: card.look.name; you: card.look.you; stream: card.look.stream
                            onPressed: (who) => mixer_.setHears(card.modelData, who, !mixer_.hears(card.modelData, who)) }
                        EasyMute { objectName: "easymute:" + card.modelData; width: parent.width; name: card.look.name; muted: card.look.muted; onClicked: mixer_.flipMute(card.modelData) }
                    }
                    Column {
                        y: upper.y + upper.height + Look.px(10); x: upper.x; width: upper.width; spacing: Look.px(6)
                        Repeater { model: card.apps.length; AppButton { required property int index; app: card.apps[index] || page.noApp; width: upper.width } }
                        EasyText { visible: card.apps.length === 0; width: parent.width; height: Look.px(34); horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter; text: mixer_.besides(card.modelData).join(", ") || qsTr("No apps playing"); size: 13; color: Look.c.dim; elide: Text.ElideRight }
                    }
                }
            }
            Card {
                id: adding
                objectName: "easyadd:open"
                visible: !page.asList && MixState.spare > 0
                width: grid.each; height: Math.max(Look.px(300), cards.count > 0 && cards.itemAt(0) ? cards.itemAt(0).height : 0)
                color: "transparent"; border.width: 2; border.color: addArea.containsMouse ? Look.c.accent : Look.c.line
                function go() { adder.begin() }
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("Add a lantern")
                Accessible.onPressAction: go()
                Keys.onSpacePressed: go()
                Keys.onReturnPressed: go()
                Keys.onEnterPressed: go()
                Column {
                    anchors.centerIn: parent; width: parent.width - Look.px(24); spacing: Look.px(10)
                    EasyIcon { name: "plus"; size: 34; color: Look.c.accent; anchors.horizontalCenter: parent.horizontalCenter }
                    EasyText { width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; strong: true; text: qsTr("Add a lantern") }
                    EasyText { width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; size: 13; color: Look.c.dim; text: qsTr("For music, a browser, friends or anything else") }
                }
                MouseArea { id: addArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: adding.go() }
                EasyRing { on: adding.activeFocus }
            }
        }

        // ---- The same as a list -----------------------------------------
        Card {
            visible: page.asList
            width: parent.width; height: list.height + Look.px(28)
            Column {
                id: list
                x: Look.px(20); y: Look.px(14); width: parent.width - 2 * x
                Repeater {
                    model: page.asList ? mixer_.lanterns : []
                    Column {
                        id: line
                        required property int modelData
                        required property int index
                        readonly property var look: ({ n: mixer_.seen, v: mixer_.look(modelData) }).v
                        readonly property var apps: mixer_.appsIn(modelData)
                        width: list.width
                        Rectangle { visible: line.index > 0; width: parent.width; height: 1; color: Look.c.line }
                        Item { width: 1; height: Look.px(10) }
                        EasyRow {
                            objectName: "easyrow:" + line.modelData
                            width: parent.width; name: line.look.name; roomy: page.roomy; chan: line.modelData
                            onNamePressed: (at) => page.openOwn(line.modelData, at)
                            Component.onCompleted: if (page.again === chan) { page.again = -1; Qt.callLater(pressName) }
                            under: line.apps.length === 0 ? mixer_.besides(line.modelData).join(", ") || qsTr("No apps playing") : line.apps.length === 1 ? "" : qsTr("%1 apps").arg(line.apps.length)
                            value: line.look.value; level: page.levels[line.modelData] || 0; muted: line.look.muted
                            onMoved: (v) => mixer_.setVolume(line.modelData, v)
                            onMuteFlipped: mixer_.flipMute(line.modelData)
                            EasyWho { objectName: "easywho:" + line.modelData; name: line.look.name; you: line.look.you; stream: line.look.stream
                                onPressed: (who) => mixer_.setHears(line.modelData, who, !mixer_.hears(line.modelData, who)) }
                        }
                        Repeater {
                            model: line.apps.length
                            EasyRow {
                                id: appRow
                                required property int index
                                readonly property var app: line.apps[index] || page.noApp
                                objectName: "easyrow:" + app.name
                                width: line.width; name: app.name; roomy: page.roomy; small: true
                                value: app.level; muted: app.muted; heard: app.muted ? 0 : mixer_.heard(app)
                                onMoved: (v) => mixer_.setAppVolume(app, v)
                                onMuteFlipped: mixer_.setAppMuted(app, !app.muted)
                                EasyDrop {
                                    objectName: "easyrow:" + appRow.app.name + ":place"
                                    width: Look.px(200); implicitHeight: Look.px(40)
                                    Accessible.name: qsTr("The lantern %1 is on").arg(appRow.app.name)
                                    model: mixer_.places.map((p) => qsTr("In %1").arg(p.name))
                                    function at() { return model === undefined ? -1 : mixer_.places.findIndex((p) => p.i === appRow.app.channel) }
                                    currentIndex: at()
                                    // (Another app can have this row by the time one is picked.)
                                    property string openedFor: ""
                                    popup.onAboutToShow: openedFor = appRow.app.key
                                    onActivated: (i) => {
                                        // (This row went away while its list was open.)
                                        if (typeof at !== "function") return
                                        const other = openedFor !== "" && openedFor !== appRow.app.key
                                        openedFor = ""
                                        // (First: a move can end this row.)
                                        currentIndex = Qt.binding(at)
                                        if (!other && mixer_.places[i]) mixer_.moveApp(appRow.app, mixer_.places[i].i)
                                    }
                                }
                            }
                        }
                        Item { width: 1; height: Look.px(10) }
                    }
                }
            }
        }

        Flow {
            width: parent.width; spacing: Look.px(10)
            EasyButton { objectName: "easyadd:line"; visible: page.asList && MixState.spare > 0; icon: "plus"; text: qsTr("Add a lantern"); onClicked: adder.begin() }
            EasyButton { objectName: "easyadd:fewer"; visible: MixState.spare === 0; text: qsTr("Too many lanterns?"); onClicked: adder.begin() }
        }
        // (Only with sound devices from before there were spare ones.)
        Card {
            objectName: "easy:waits"
            visible: !page.demo && SoundHub.state === "on" && SoundHub.channel_waits
            width: parent.width; height: waits.height + Look.px(28)
            Flow {
                id: waits
                x: Look.px(20); y: Look.px(14); width: parent.width - 2 * x; spacing: Look.px(16)
                EasyFit { height: Math.max(Look.px(40), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap; strong: true; text: qsTr("Your new lantern needs one quick restart of your computer's sound.") }
                EasyButton { objectName: "easy:waits:restart"; kind: "main"; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
            }
        }

        // A Mix that's there, but can't be used: why, and the button for it.
        Card {
            objectName: "easymix:trouble"
            readonly property var stuck: page.devices.filter((d) => d.kind.indexOf("mix") === 0 && d.error !== "")
            visible: stuck.length > 0
            width: parent.width; height: mixWhy.height + Look.px(40)
            border.width: 2; border.color: Look.c.accent
            Column {
                id: mixWhy
                x: Look.px(20); y: Look.px(20); width: parent.width - 2 * x; spacing: Look.px(12)
                EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 17; strong: true; text: qsTr("Your Beacn mixer is plugged in, but Lantern can't use it yet") }
                EasyText { objectName: "easymix:why"; visible: !mixAccess.visible; width: parent.width; wrapMode: Text.WordWrap; text: parent.parent.stuck.length > 0 ? parent.parent.stuck[0].error : "" }
                AccessPanel { id: mixAccess; objectName: "easymix:access"; width: parent.width; visible: parent.parent.stuck.some((d) => d.error === UsbAccess.permission_problem()); onLookAgain: DeviceHub.refresh() }
                EasyButton { visible: !mixAccess.visible; text: qsTr("Look again"); onClicked: DeviceHub.refresh() }
            }
        }

        EasyMicRow { width: parent.width; demo: page.demo; devices: page.devices; level: page.demo ? page.levels[1] || 0 : page.micHeard ? page.levels[1] || 0 : -1; roomy: page.roomy; onOpenMic: page.openMic() }
    }

    // The app being dragged, under the pointer.
    Rectangle {
        visible: page.dragged !== null || page.pulled >= 0
        x: page.dragAt.x - width / 2; y: page.dragAt.y - height / 2; z: 9
        width: ghost.implicitWidth + Look.px(28); height: Look.px(34); radius: Look.px(10); color: Look.c.accent
        EasyText { id: ghost; anchors.centerIn: parent; text: page.dragged ? page.dragged.name : page.pulled >= 0 ? mixer_.nameOf(page.pulled) : ""; size: 14; strong: true; color: Look.c.onAccent }
    }
}

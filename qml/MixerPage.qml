// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The mixer: every channel with its two faders, the apps playing now, and
// who hears what. In demo mode the levels move on their own, so the screen
// can be tried without any hardware.
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    readonly property var t: Theme.c
    contentWidth: Math.max(width, 1250); contentHeight: Math.max(height, foot.y + foot.height + 20)
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.horizontal: ScrollBar { policy: page.contentWidth > page.width ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    signal openChannel(int i)
    signal openMic()
    readonly property var chans: MixState.chans
    // Apps sending sound to each channel (pretend ones in demo mode).
    readonly property var apps: MixState.appsShown(demo)
    readonly property bool soundOn: SoundHub.state === "on"
    // Main Out's top fader (how loud Your mix plays), for the listening
    // volume slider. Read when the mixer changes.
    property real mainYou: 0
    function readMainYou() { mainYou = chans.count > 0 ? chans.get(0).you : 0 }
    Connections { target: MixState.chans; function onDataChanged() { page.readMainYou() } }
    Component.onCompleted: { readMainYou() }
    // The strips share the width, up to a size that still looks right; in a
    // window wider than that, everything stands in the middle.
    readonly property real wide: Math.min(contentWidth - 48, 1500)
    readonly property real side: Math.floor((contentWidth - wide) / 2)
    // (Few channels get wider strips, but not silly ones.)
    readonly property real step: Math.min(212, (wide + 8) / Math.max(1, MixState.shown.length + (MixState.spare > 0 ? 1 : 0)))

    // Real levels from the window (Main Out, Mic, Chat..Extra 2, Stream).
    property var live: []
    // Pretend audio levels for demo mode, updated every frame.
    property var demoLevels: [0, 0, 0, 0, 0, 0, 0, 0, 0]
    readonly property var levels: demo ? demoLevels : live
    property real clock: 0
    // On screen for real: the window isn't hidden in the tray or minimized
    // (the page itself stays visible then).
    readonly property bool onScreen: page.visible && Window.window !== null && Window.window.visible
                                     && Window.window.visibility !== Window.Minimized
                                     && Window.window.drawn !== false   // minimized on Wayland
    readonly property bool animating: page.demo && page.onScreen
    FrameAnimation {
        running: page.animating
        onTriggered: {
            page.clock += frameTime
            var out = []
            for (var i = 0; i < chans.count; i++) {
                var a = chans.get(i).activity
                var wobble = 0.5 + 0.25 * Math.sin(page.clock * (2.1 + i * 0.7)) + 0.25 * Math.sin(page.clock * (5.3 + i * 1.3) + i)
                var target = a * (0.55 + 0.45 * wobble)
                var prev = page.demoLevels[i] || 0
                out.push(target > prev ? target : prev + (target - prev) * Math.min(1, frameTime * 6))
            }
            page.demoLevels = out
            MixState.pretendToHear(page.clock)
        }
    }
    onDemoChanged: if (!demo) demoLevels = [0, 0, 0, 0, 0, 0, 0, 0, 0]

    Item {
        x: page.side; y: 78
        Repeater {
            model: chans
            ChannelStrip {
                required property int index
                required property var model
                idx: index
                readonly property int place: MixState.shown.indexOf(index)
                x: held ? Math.max(page.step * 0.5, Math.min((MixState.shown.length - 0.5) * page.step, pulled)) : place * page.step
                z: held ? 2 : 0
                Behavior on x { enabled: page.visible; NumberAnimation { duration: held ? 0 : 140; easing.type: Easing.OutCubic } }
                width: page.step - 8
                onDragged: (to) => MixState.placeChannel(index, Math.round(to / page.step))
                onNudged: (by) => MixState.nudge(index, by)
                visible: MixState.shown.indexOf(index) >= 0
                ch: ({ name: model.name, you: model.you, stream: model.stream, youMuted: model.youMuted || MixState.isQuiet(index, 0), streamMuted: model.streamMuted || MixState.isQuiet(index, 0),
                       linked: model.linked, main: model.main, colorSlot: model.colorSlot, knob: model.knob, press: model.press, apps: page.apps[index] })
                level: page.levels[index] || 0
                onOpen: page.openChannel(index)
                onOpenMic: page.openMic()
            }
        }
        // One more, while there's room.
        Panel {
            id: more
            objectName: "addchannel"
            function go() { adder.begin() }
            visible: MixState.spare > 0
            x: MixState.shown.length * page.step; width: page.step - 8; height: 380
            color: moreArea.containsMouse ? page.t.navOn : "transparent"; border.width: 1; border.color: more.activeFocus || moreArea.containsMouse ? page.t.accent : page.t.border
            Column {
                anchors.centerIn: parent; width: parent.width - 20; spacing: 10
                EasyIcon { width: 30; height: 30; name: "plus"; color: page.t.accent; anchors.horizontalCenter: parent.horizontalCenter }
                Txt { width: parent.width; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; text: qsTr("Add a channel"); font.pixelSize: 15; font.weight: Font.Bold }
            }
            MouseArea { id: moreArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: adder.begin() }
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Add a channel")
            Accessible.onPressAction: adder.begin()
            Keys.onSpacePressed: adder.begin()
            Keys.onReturnPressed: adder.begin()
            Keys.onEnterPressed: adder.begin()
        }
    }
    readonly property alias adding: adder
    EasyAdd { id: adder; demo: page.demo }

    // Where you hear it, a try-out sound and the profile.
    Item {
        x: page.side; y: 10; width: page.wide; height: 60
        Txt { id: title; text: qsTr("Mixer"); font.pixelSize: 26; font.weight: Font.Bold; anchors.verticalCenter: parent.verticalCenter; Accessible.role: Accessible.Heading; Accessible.name: text }
        PillButton { objectName: "fewerchannels"; visible: MixState.spare === 0; x: title.width + 14; anchors.verticalCenter: parent.verticalCenter; text: qsTr("Too many?"); Accessible.name: qsTr("Too many channels?"); onClicked: adder.begin() }
        PillButton {
            objectName: "hiddenbusy"
            // The first hidden channel something plays in.
            readonly property int at: MixState.hidden.findIndex((h, i) => h && !MixState.gone[i] && !MixState.fine[i] && (page.apps[i] !== undefined && page.apps[i].length > 0 || MixState.portHere && MixState.portIn === i || MixState.inputs.picked.some((x) => x.channel === i && MixState.inputs.list.some((l) => l.name === x.name))))
            readonly property string called: ({ n: MixState.names, v: at < 0 ? "" : MixState.chans.get(at).name }).v
            visible: at > 0; x: title.width + 14; anchors.verticalCenter: parent.verticalCenter
            text: qsTr("Show %1, it's in use").arg(called)
            Accessible.name: at < 0 ? "" : qsTr("%1 isn't shown, but something plays in it. Show it").arg(called)
            onClicked: MixState.show(at)
        }
        Row {
            anchors.right: parent.right; y: 4; spacing: 14
            Column {
                spacing: 3
                Txt {
                    objectName: "listengone"
                    // Lantern plays elsewhere, or nowhere, while the picked one is away.
                    readonly property bool away: !page.demo && (SoundHub.listen_gone || SoundHub.listen_instead)
                    width: 200; fontSizeMode: Text.HorizontalFit; minimumPixelSize: 9; font.pixelSize: 12; font.weight: Font.DemiBold; color: away ? page.t.danger : page.t.dim
                    text: !away ? qsTr("You hear everything on") : SoundHub.listen_gone ? qsTr("Silent until it's back") : qsTr("Yours is gone, so here")
                }
                ListenPick { id: listenPick; objectName: "listening"; demo: page.demo; width: 200 }
            }
            // How loud you hear Your mix: the same as Main Out's fader. Only
            // that one: a linked Main Out would also move the Stream mix,
            // and your audience would hear the change.
            Column {
                spacing: 3
                Txt { text: qsTr("How loud for you"); font.pixelSize: 12; font.weight: Font.DemiBold; color: page.t.dim }
                Bar { objectName: "listeningvolume"; width: 140; height: 34; value: page.mainYou; Accessible.name: qsTr("Listening volume"); onMoved: MixState.setOneLevel(0, "you", value) }
            }
            // The second device to listen on. Holding a knob on a Mix or Mix
            // Create for half a second, or the button here, swaps the two.
            Column {
                spacing: 3
                Txt { text: qsTr("Second device, to swap to"); font.pixelSize: 12; font.weight: Font.DemiBold; color: page.t.dim }
                Row {
                    height: 34; spacing: 8
                    Drop {
                        objectName: "listening2"
                        width: 170; implicitHeight: 34; size: 13
                        Accessible.name: qsTr("Second device, to swap to")
                        model: page.demo ? [qsTr("Desk headset"), qsTr("Speakers")] : [qsTr("No second device")].concat(listenPick.labels)
                        currentIndex: model === undefined ? -1 : page.demo ? 1 - MixState.demoListen : 1 + listenPick.outputs.findIndex(o => o.name === SoundHub.listen_second)
                        onActivated: (i) => { if (page.demo) MixState.demoListen = 1 - i; else SoundHub.pick_second_listening(i > 0 && i <= listenPick.outputs.length ? listenPick.outputs[i - 1].name : "") }
                    }
                    PillButton {
                        id: swap
                        objectName: "swaplistening"
                        readonly property bool can: page.demo || (SoundHub.listen_second !== "" && listenPick.outputs.some(o => o.name === SoundHub.listen_second))
                        enabled: can; height: 34; text: qsTr("Swap")
                        function go() { if (can) MixState.swapListening(page.demo) }
                        onClicked: go()
                    }
                }
            }
            Column {
                spacing: 3
                Txt { text: qsTr("Profile"); font.pixelSize: 12; font.weight: Font.DemiBold; color: page.t.dim }
                ProfileMenu { width: 200; height: 34 }
            }
        }
    }

    Item {
        id: foot
        x: page.side; y: 470; width: page.wide; height: Math.max(236, Math.min(300, page.height - 490))
        Panel {
            id: appsCard
            objectName: "mixerapps"
            width: Math.floor(parent.width * 0.44); height: parent.height
            // The apps playing now. In demo mode pretend ones, kept here.
            readonly property var apps: page.demo ? MixState.demoLive : page.soundOn ? MixState.liveApps : []
            readonly property int count: apps.length
            function pretendTo(id, what) { MixState.changePretend(id, what) }
            Txt { visible: !offCol.visible; x: 20; y: 16; text: qsTr("Apps playing now"); font.pixelSize: 16; font.weight: Font.Bold }
            Txt { visible: appsCard.count === 0 && !offCol.visible && !changed.visible; anchors.centerIn: parent; width: parent.width - 60; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: page.t.dim
                text: qsTr("No apps are playing sound right now. They show up here when they do.") }
            // A channel added, taken away or renamed: the same as in Settings.
            Column {
                id: changed
                objectName: "channelrestart"
                visible: page.soundOn && (SoundHub.channel_waits || SoundHub.update_pending || SoundHub.name_waits) && !page.demo
                x: 20; y: 46; width: parent.width - 40; spacing: 8
                Txt { width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim
                    text: SoundHub.channel_waits ? qsTr("Your new channel needs a quick restart of your computer's sound, just this once. Sound stops for a second or two.")
                        : !SoundHub.update_pending ? qsTr("Your channels already work. Other programs show their new names after a quick restart of the sound, or the next time you log in.")
                        : qsTr("Lantern has something new for your sound. It starts after a quick restart of the sound, or the next time you log in.") }
                PillButton { objectName: "channelrestart:now"; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
            }
            ListView {
                visible: appsCard.count > 0 && !offCol.visible
                readonly property real startsAt: changed.visible ? changed.y + changed.height + 10 : 48
                x: 20; y: startsAt; width: parent.width - 32; height: parent.height - startsAt - 12
                clip: true; spacing: 8; boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar { policy: parent.contentHeight > parent.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
                // Counted, so a new report changes what a row shows and doesn't
                // make the rows again under a slider being dragged.
                model: appsCard.count
                delegate: Row {
                    id: arow
                    required property int index
                    readonly property var modelData: appsCard.apps[index] || ({ id: 0, name: "", channel: 0, level: 1, muted: false })
                    spacing: 8
                    Column {
                        width: Math.max(80, arow.ListView.view ? arow.ListView.view.width - 362 : 100); spacing: 4; anchors.verticalCenter: parent.verticalCenter
                        Txt { width: parent.width; text: arow.modelData.name; elide: Text.ElideRight }
                        LevelLine { objectName: "apphears:" + arow.index; width: parent.width - 6; level: arow.modelData.muted ? 0 : MixState.appLevel(arow.modelData.id) }
                    }
                    Drop {
                        id: appBox
                        objectName: "appchannel:" + arow.index
                        width: 132; implicitHeight: 32; size: 13
                        // Chat to Extra 2 by their names (the Mic channel takes
                        // no apps), plus "somewhere else": an app sent elsewhere,
                        // or one to take out of Lantern's channels.
                        model: MixState.places.map((p) => p.name).concat([qsTr("Not a Lantern channel")])
                        // Depends on the model too: renaming a channel makes a
                        // new list, which puts the box back to the first entry.
                        function shownIndex() {
                            if (appBox.model === undefined) return -1
                            const at = MixState.places.findIndex((p) => p.i === arow.modelData.channel)
                            return at >= 0 ? at : appBox.count - 1
                        }
                        currentIndex: shownIndex()
                        // A move that's refused leaves the app where it was, so
                        // show that again. (A move that works brings a new list.)
                        // "Not a Lantern channel" forgets the app's channel and
                        // sends it back to the default output.
                        property int openedFor: 0
                        popup.onAboutToShow: openedFor = arow.modelData.id
                        onActivated: (i) => {
                            // Another app may have this row by now.
                            const other = openedFor !== 0 && openedFor !== arow.modelData.id
                            openedFor = 0
                            if (page.demo) { if (i < MixState.places.length) appsCard.pretendTo(arow.modelData.id, { channel: MixState.places[i].i }); appBox.currentIndex = Qt.binding(appBox.shownIndex); return }
                            var ok = other ? false
                                   : i < MixState.places.length ? SoundHub.move_app(arow.modelData.id, MixState.places[i].i)
                                   : (arow.modelData.channel >= 2 && SoundHub.forget_app(arow.modelData.id))
                            if (ok && i < MixState.places.length) MixState.show(MixState.places[i].i)
                            if (!ok) appBox.currentIndex = Qt.binding(appBox.shownIndex)
                        }
                    }
                    AppLevel { objectName: "applevel:" + arow.index; app: arow.modelData; demo: page.demo; onPretended: (what) => appsCard.pretendTo(arow.modelData.id, what); anchors.verticalCenter: parent.verticalCenter }
                }
            }
            // Without the channels in the computer's sound nothing here moves
            // any sound: say so, and switch them on from here.
            Column {
                id: offCol
                objectName: "channelsoff"
                visible: !page.demo && !page.soundOn
                readonly property bool looking: SoundHub.state === "starting"      // not read yet
                x: 20; y: 16; width: parent.width - 40; spacing: 10
                Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 16; font.weight: Font.Bold
                    visible: SoundHub.state !== "restarting"
                    text: offCol.looking ? qsTr("Looking at your sound…") : SoundHub.state === "restart" && SoundHub.enabled ? qsTr("One step left") : qsTr("The channels aren't switched on") }
                Txt { width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim; visible: !offCol.looking
                    text: SoundHub.state === "restarting" ? qsTr("Restarting your computer's sound…")
                        : SoundHub.state === "missing" ? SoundHub.problem
                        : SoundHub.state === "restart" && SoundHub.enabled ? qsTr("Your computer's sound needs a quick restart to add the channels. Sound stops for a second or two. Or wait, and they appear next time you log in.")
                        : qsTr("Your apps don't go through this mixer yet, so its faders don't change what you hear. Switch the channels on to use it.") }
                Txt { width: parent.width; wrapMode: Text.WordWrap; color: page.t.danger
                    visible: SoundHub.problem !== "" && SoundHub.state !== "missing" && SoundHub.state !== "restarting"; text: SoundHub.problem }
                PillButton { objectName: "channelsoff:on"; visible: !offCol.looking && !SoundHub.enabled && SoundHub.state !== "missing" && SoundHub.state !== "restarting"; primary: true
                    text: qsTr("Switch the channels on"); onClicked: SoundHub.set_enabled_by_user(true) }
                PillButton { objectName: "channelsoff:restart"; visible: SoundHub.enabled && SoundHub.state === "restart"; primary: true
                    text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
            }
        }
        Panel {
            id: routing
            objectName: "mixerrouting"
            x: appsCard.width + 12; width: parent.width - x; height: parent.height
            readonly property var chansHere: MixState.shown.filter((i) => i > 0)
            readonly property real cell: (width - 176) / Math.max(1, chansHere.length)
            Txt { x: 20; y: 16; width: 134; fontSizeMode: Text.HorizontalFit; minimumPixelSize: 11; text: qsTr("Who hears what"); font.pixelSize: 16; font.weight: Font.Bold }
            Row {
                x: 160; y: 20
                Repeater {
                    model: routing.chansHere
                    Txt { required property int modelData; width: routing.cell; text: ({ n: MixState.names, v: MixState.chans.get(modelData).name }).v; horizontalAlignment: Text.AlignHCenter; font.pixelSize: 13; font.weight: Font.DemiBold; color: page.t.dim; elide: Text.ElideRight }
                }
            }
            Column {
                y: 46; spacing: 0
                Repeater {
                    model: MixState.routes
                    Row {
                        id: rrow
                        required property int index; required property string on
                        Txt { leftPadding: 20; width: 160; height: 36; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight; font.pixelSize: 14; font.weight: Font.DemiBold
                            text: MixState.whoNames[rrow.index] }
                        Repeater {
                            model: routing.chansHere
                            RouteCell { required property int modelData; width: routing.cell; height: 36; route: rrow.index; chan: modelData; active: rrow.on.charAt(modelData - 1) === "1" }
                        }
                    }
                }
            }
        }
    }
}

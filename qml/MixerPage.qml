// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The mixer: same layout and flow as the official app, with our own art and
// words. In demo mode the meters move on their own so the screen can be tried
// without any hardware.
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    readonly property var t: Theme.c
    contentWidth: Math.max(width, 1386); contentHeight: Math.max(height, 830)
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.horizontal: ScrollBar { policy: page.contentWidth > page.width ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    signal openChannel(int i)
    signal openMic()
    readonly property var chans: MixState.chans
    // Apps sending sound to each channel (pretend ones in demo mode).
    readonly property var apps: MixState.appsShown(demo)
    // Real outputs (speakers, headphones) from SoundHub: [{name, label}].
    readonly property var outputs: {
        try { var a = JSON.parse(SoundHub.outputs_json); return Array.isArray(a) ? a : [] } catch (e) { return [] }
    }
    readonly property bool soundOn: SoundHub.state === "on"
    // Main Out's top fader (how loud Your mix plays), for the listening
    // volume slider. Read when the mixer changes.
    property real mainYou: 0
    function readMainYou() { mainYou = chans.count > 0 ? chans.get(0).you : 0 }
    Connections { target: MixState.chans; function onDataChanged() { page.readMainYou() } }
    Component.onCompleted: { readMainYou(); contentItem.transform = [middle] }
    // In a window wider than the mixer it stands in the middle.
    Translate { id: middle; x: Math.max(0, Math.floor((page.width - 1386) / 2)) }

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
        }
    }
    onDemoChanged: if (!demo) demoLevels = [0, 0, 0, 0, 0, 0, 0, 0, 0]

    // The strips' order on screen: System beside Main Out, the rest as
    // numbered. Only the drawing: names, settings and a Mix's knobs keep
    // their channel numbers.
    readonly property var order: [0, 6, 1, 2, 3, 4, 5, 7, 8]
    function placeOf(i) { return order.slice(0, order.indexOf(i)).filter((k) => !MixState.gone[k]).length }
    Item {
        x: 8; y: 8
        Repeater {
            model: chans
            ChannelStrip {
                required property int index
                required property var model
                idx: index
                x: page.placeOf(index) * 153
                visible: !MixState.gone[index]
                ch: ({ name: model.name, you: model.you, stream: model.stream, youMuted: model.youMuted || MixState.isQuiet(index, 0), streamMuted: model.streamMuted || MixState.isQuiet(index, 0),
                       linked: model.linked, main: model.main, colorSlot: model.colorSlot, knob: model.knob, press: model.press, apps: page.apps[index] })
                level: page.levels[index] || 0
                onOpen: page.openChannel(index)
                onOpenMic: page.openMic()
            }
        }
        // Channels taken away, to add again.
        Panel {
            objectName: "addchannel"
            visible: MixState.here.length < 9
            x: MixState.gone.filter((g) => !g).length * 153
            width: 147; height: 452
            Column {
                x: 12; y: 14; width: parent.width - 24; spacing: 8
                Txt { width: parent.width; text: qsTr("Add a channel"); font.weight: Font.DemiBold; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight }
                Rectangle {
                    objectName: "exp:addchannel"
                    width: addTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18); anchors.horizontalCenter: parent.horizontalCenter
                    Txt { id: addTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 11; color: page.t.accent2 }
                }
                Repeater {
                    model: [2, 3, 4, 5, 6, 7, 8]
                    PillButton {
                        required property int modelData
                        objectName: "addchannel:" + modelData
                        visible: MixState.gone[modelData]
                        width: 123; height: 30; text: "+ " + ({ n: MixState.names, v: MixState.chans.get(modelData).name }).v
                        onClicked: MixState.setGone(modelData, false)
                    }
                }
            }
        }
    }

    // Listening device, stream output and profile.
    Panel {
        x: 8; y: 470; width: 1370; height: 86; inset: page.t.metal
        Txt { text: qsTr("Your listening device"); x: 14; y: 8; font.weight: Font.DemiBold }
        Drop {
            objectName: "listening"
            x: 14; y: 30; width: 220; textColor: page.t.accent; size: 13
            // While the picked one is unplugged it's shown as such, first,
            // and the others can still be picked.
            readonly property bool gone: !page.demo && SoundHub.listen_gone
            // Nothing plays through Lantern while its channels are off or no
            // device is in use yet. Say so: showing the first in the list
            // looked as if that one had been picked.
            readonly property bool none: !page.demo && !gone && page.outputs.length > 0 && !page.outputs.some(o => o.name === SoundHub.listen_on)
            readonly property bool extra: gone || none
            model: page.demo ? [qsTr("Desk headset"), qsTr("Speakers")] : none ? [qsTr("None yet")].concat(page.outputs.map(o => o.label)) : gone ? [qsTr("Not plugged in")].concat(page.outputs.map(o => o.label)) : (page.outputs.length > 0 ? page.outputs.map(o => o.label) : [qsTr("No device yet")])
            // Depends on the model too: a new list (a device came or went)
            // puts the box back to its first entry.
            currentIndex: model === undefined ? -1 : page.demo ? MixState.demoListen : extra ? 0 : Math.max(0, page.outputs.findIndex(o => o.name === SoundHub.listen_on))
            onActivated: (i) => { const k = extra ? i - 1 : i; if (page.demo) MixState.demoListen = i; else if (k >= 0 && k < page.outputs.length) SoundHub.pick_listening(page.outputs[k].name) }
        }
        // The second device to listen on. Holding a knob on a Mix or Mix
        // Create for half a second, or the button here, swaps the two.
        Drop {
            objectName: "listening2"
            x: 14; y: 58; width: 192
            model: page.demo ? [qsTr("Desk headset"), qsTr("Speakers")] : [qsTr("No second device")].concat(page.outputs.map(o => o.label))
            currentIndex: model === undefined ? -1 : page.demo ? 1 - MixState.demoListen : 1 + page.outputs.findIndex(o => o.name === SoundHub.listen_second)
            onActivated: (i) => { if (page.demo) MixState.demoListen = 1 - i; else SoundHub.pick_second_listening(i > 0 && i <= page.outputs.length ? page.outputs[i - 1].name : "") }
        }
        Icon {
            id: swap
            objectName: "swaplistening"
            readonly property bool can: page.demo || (SoundHub.listen_second !== "" && page.outputs.some(o => o.name === SoundHub.listen_second))
            name: "route"; color: !can ? page.t.faint : swapArea.containsMouse || activeFocus ? page.t.accent : page.t.dim
            opacity: can ? 1 : 0.5
            width: 18; height: 18; x: 213; y: 61
            function go() { if (can) MixState.swapListening(page.demo) }
            MouseArea { id: swapArea; anchors.fill: parent; anchors.margins: -5; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: swap.go() }
            Tip { area: swapArea; text: swap.can ? qsTr("Swap to your second listening device.") : qsTr("Pick a second listening device first, then this swaps the two.") }
            activeFocusOnTab: can
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Swap the two listening devices")
            Accessible.onPressAction: swap.go()
            Keys.onSpacePressed: swap.go()
            Keys.onReturnPressed: swap.go()
            Keys.onEnterPressed: swap.go()
            Rectangle {
                visible: swap.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 5
                color: "transparent"; border.width: 1; border.color: page.t.accent
            }
        }
        // How loud you hear Your mix: the same as Main Out's top fader. Only
        // that one: a linked Main Out would also move the Stream mix, and
        // your audience would hear the change.
        Slider {
            id: listen; objectName: "listeningvolume"
            x: 250; y: 26; width: 200; from: 0; to: 1; value: page.mainYou
            Accessible.name: qsTr("Listening volume")
            onMoved: MixState.setOneLevel(0, "you", value)
            background: Rectangle { x: listen.leftPadding; y: listen.topPadding + listen.availableHeight / 2 - 2; width: listen.availableWidth; height: 4; radius: 2; color: page.t.track
                border.color: listen.visualFocus ? page.t.accent : page.t.border; border.width: listen.visualFocus ? 2 : 1
                Rectangle { width: listen.visualPosition * parent.width; height: 4; radius: 2; color: page.t.accent } }
            handle: Rectangle { x: listen.leftPadding + listen.visualPosition * (listen.availableWidth - 14); y: listen.topPadding + listen.availableHeight / 2 - 7
                width: 14; height: 14; radius: 7; color: page.t.cap; border.color: page.t.border }
        }
        Meter { x: 352; y: -42; width: 4; height: 196; rotation: 90; level: page.levels[0] || 0 }
        Txt {
            objectName: "listengone"
            visible: !page.demo && (SoundHub.listen_gone || SoundHub.listen_instead)
            x: 250; y: 60; width: 260; elide: Text.ElideRight; color: page.t.dim; font.pixelSize: 11
            text: SoundHub.listen_gone ? qsTr("Your mix is silent until it's back.") : qsTr("Yours isn't there, so it plays here.")
        }
        Txt { text: qsTr("Stream output"); x: 520; y: 8; font.weight: Font.DemiBold }
        // Pretend only: picking the stream's output isn't made yet.
        Drop { visible: page.demo; x: 520; y: 34; width: 230; implicitHeight: 32; textColor: page.t.accent; size: 14; model: [qsTr("Stream mix"), qsTr("Recording 2"), qsTr("Recording 3")] }
        Meter { x: 858; y: -40; width: 4; height: 180; rotation: 90; level: page.demo ? (page.levels[0] || 0) * 0.9 : (page.levels[9] || 0) }
        Icon { name: "stream"; color: page.t.dim; width: 26; height: 26; x: 966; y: 34 }
        Txt { text: qsTr("Profile"); x: 1100; y: 8; font.weight: Font.DemiBold }
        ProfileMenu { x: 1100; y: 34; width: 250; height: 32 }
    }

    // Apps and routing tabs.
    property int tab: 1
    // Keys mustn't reach a control on the tab just hidden (a click on a tab
    // doesn't move focus, so Space would still flip a hidden routing tick).
    onTabChanged: Qt.callLater(page.dropHiddenFocus)
    function dropHiddenFocus() { if (Window.activeFocusItem !== null && !Window.activeFocusItem.visible) page.forceActiveFocus() }
    Row {
        x: 10; y: 566; spacing: 22
        Repeater {
            model: [qsTr("Apps"), qsTr("Routing")]
            Column {
                id: mixTab
                required property var modelData; required property int index
                objectName: "mixertab:" + index
                spacing: 4
                activeFocusOnTab: true
                Accessible.role: Accessible.PageTab
                Accessible.name: modelData
                Accessible.selected: page.tab === index
                Accessible.onPressAction: page.tab = index
                Keys.onSpacePressed: page.tab = index
                Keys.onReturnPressed: page.tab = index
                Keys.onEnterPressed: page.tab = index
                Txt { text: modelData; font.pixelSize: 14; font.weight: Font.DemiBold; caps: true; color: page.tab === index ? page.t.accent : page.t.dim
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: page.tab = index }
                    // Keyboard focus ring round the tab and its underline.
                    Rectangle {
                        visible: mixTab.activeFocus; anchors.fill: parent; anchors.margins: -5; anchors.bottomMargin: -11; radius: 4
                        color: "transparent"; border.width: 1; border.color: page.t.accent
                    } }
                Rectangle { width: parent.width; height: 2; color: page.tab === index ? page.t.accent : "transparent" }
            }
        }
    }
    Panel {
        objectName: "mixerapps"
        visible: page.tab === 0
        x: 300; y: 600; width: 800; height: 214; inset: true
        readonly property bool live: !page.demo && page.soundOn && MixState.liveApps.length > 0
        Txt { visible: !parent.live; anchors.centerIn: parent; width: 600; wrapMode: Text.WordWrap; horizontalAlignment: Text.AlignHCenter; color: page.t.dim
            text: page.demo ? qsTr("Pick a channel for an app to send its sound there. (Pretend apps in demo mode.)")
                : page.soundOn ? qsTr("No apps are playing sound right now. They show up here when they do.")
                : qsTr("Apps playing sound show up here once Lantern Audio's sound devices are on. You can turn them on in Settings.") }
        ListView {
            visible: parent.live
            x: 14; y: 10; width: parent.width - 28; height: parent.height - 20
            clip: true; spacing: 6
            // Counted, so a new report changes what a row shows and doesn't
            // make the rows again under a slider being dragged.
            model: parent.live ? MixState.liveApps.length : 0
            delegate: Row {
                id: arow
                required property int index
                readonly property var modelData: MixState.liveApps[index] || ({ id: 0, name: "", channel: 0, level: 1, muted: false })
                spacing: 12
                Txt { width: 210; text: arow.modelData.name; elide: Text.ElideRight; anchors.verticalCenter: parent.verticalCenter }
                Drop {
                    id: appBox
                    objectName: "appchannel:" + arow.index
                    width: 240; implicitHeight: 28; size: 12; textColor: page.t.text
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
                        var ok = other ? false
                               : i < MixState.places.length ? SoundHub.move_app(arow.modelData.id, MixState.places[i].i)
                               : (arow.modelData.channel >= 2 && SoundHub.forget_app(arow.modelData.id))
                        if (!ok) appBox.currentIndex = Qt.binding(appBox.shownIndex)
                    }
                }
                AppLevel { objectName: "applevel:" + arow.index; app: arow.modelData; anchors.verticalCenter: parent.verticalCenter }
            }
        }
    }
    Panel {
        id: routing
        objectName: "mixerrouting"
        visible: page.tab === 1
        x: 300; y: 600; width: 800; height: 214; inset: true
        Row { x: 150; y: 10
            Repeater { model: page.chans
                Txt { required property int index; required property string name
                    visible: index > 0 && !MixState.gone[index]; width: visible ? 80 : 0; text: name
                    horizontalAlignment: Text.AlignHCenter; font.pixelSize: 12; font.weight: Font.DemiBold; elide: Text.ElideRight } } }
        Column {
            x: 14; y: 40; spacing: 6
            Repeater {
                model: MixState.routes
                Row {
                    id: rrow
                    required property int index; required property string name; required property string on
                    Txt { text: rrow.name; width: 136; font.pixelSize: 12; font.weight: Font.DemiBold; anchors.verticalCenter: parent.verticalCenter }
                    Repeater {
                        model: 8
                        RouteCell {
                            required property int index
                            width: 80; height: 28; visible: !MixState.gone[index + 1]
                            route: rrow.index; chan: index + 1; active: rrow.on.charAt(index) === "1"
                        }
                    }
                }
            }
        }
    }

    // A channel added, taken away or renamed: the same as in Settings.
    Column {
        objectName: "channelrestart"
        visible: page.soundOn && SoundHub.rename_pending && !page.demo
        x: 10; y: 612; width: 270; spacing: 10
        Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim
            text: qsTr("Your channel changes need a quick restart of your computer's sound. Sound stops for a second or two.") }
        PillButton { objectName: "channelrestart:now"; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
    }
    // Without the channels in the computer's sound nothing here moves any
    // sound: say so, and switch them on from here.
    Rectangle {
        objectName: "channelsoff"
        visible: !page.demo && !page.soundOn
        x: 10; y: 604; width: 274; height: offCol.height + 24; radius: Math.min(page.t.radius, 10)
        color: page.t.panel2; border.color: page.t.accent
        Column {
            id: offCol
            x: 14; y: 12; width: parent.width - 28; spacing: 10
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.weight: Font.DemiBold
                visible: SoundHub.state !== "restarting"
                text: SoundHub.state === "restart" && SoundHub.enabled ? qsTr("One step left") : qsTr("The channels aren't switched on") }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim
                text: SoundHub.state === "restarting" ? qsTr("Restarting your computer's sound…")
                    : SoundHub.state === "missing" ? SoundHub.problem
                    : SoundHub.state === "restart" && SoundHub.enabled ? qsTr("Your computer's sound needs a quick restart to add the channels. Sound stops for a second or two. Or wait, and they appear next time you log in.")
                    : qsTr("Your apps don't go through this mixer yet, so its faders don't change what you hear. Switch the channels on to use it.") }
            Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.danger
                visible: SoundHub.problem !== "" && SoundHub.state !== "missing" && SoundHub.state !== "restarting"; text: SoundHub.problem }
            PillButton { objectName: "channelsoff:on"; visible: !SoundHub.enabled && SoundHub.state !== "missing" && SoundHub.state !== "restarting"; primary: true
                text: qsTr("Switch the channels on"); onClicked: SoundHub.set_enabled_by_user(true) }
            PillButton { objectName: "channelsoff:restart"; visible: SoundHub.enabled && SoundHub.state === "restart"; primary: true
                text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
        }
    }
}

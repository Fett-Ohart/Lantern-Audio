// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Add a channel (a lantern, in the Simple view) in one go: its name, and the
// apps or the input that play in it. Both views open this one.
import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Basic
import LanternAudio

Popup {
    id: p
    property bool demo: false
    property bool simple: false        // it says "lantern" there
    property var picked: ({})          // the apps' keys
    property string input: ""
    readonly property string name: field.text.trim()
    // An extra one Simple doesn't show, as nothing is in it, can be used too.
    readonly property int hidden: simple && MixState.spare === 0 ? mixer.order.find((i) => mixer.lanterns.indexOf(i) < 0) ?? -1 : -1
    readonly property bool room: MixState.spare > 0 || hidden > 0
    // One that was taken away and is called this comes back as it was.
    readonly property var back: MixState.waiting.find((r) => [r.name, called(r)].some((n) => n.toLowerCase() === name.toLowerCase())) || null
    // The Simple view has its own word for System.
    function called(r) { return simple ? mixer.nameOf(r.i) : r.name }
    readonly property int forgets: room && hidden < 0 && name !== "" && !back && MixState.touched(MixState.freshPlace) ? MixState.freshPlace : -1
    // Every place may hold a channel that's only hidden: then one of those
    // can be shown, but there's none for a new name.
    readonly property bool fits: back !== null || hidden > 0 || MixState.freshPlace > 0
    signal added(int i)
    EasyMixer { id: mixer; demo: p.demo }
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true; focus: true
    width: Math.min(Look.px(560), parent ? parent.width - 24 : 560)
    height: Math.min(col.height + 2 * padding, parent ? parent.height - 24 : 700)
    padding: Look.px(20)
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    function begin() { picked = ({}); input = ""; field.text = ""; flick.contentY = 0; open() }
    onOpened: (room ? field : close_).forceActiveFocus(Qt.PopupFocusReason)
    function pick(app) { const k = Object.assign({}, picked); if (k[app.key]) delete k[app.key]; else k[app.key] = true; picked = k }
    // "Browser" ticks the browsers that are playing, and so on: to change
    // before anything moves.
    function useReady(r) {
        field.text = called(r)
        const k = {}
        if (r.name === MixState.factory[r.i]) mixer.apps.forEach((a) => { if (SoundHub.usual_channel(a.name) === r.i) k[a.key] = true })
        picked = k
    }
    function go() {
        if (name === "" || !room || !fits) return
        const apps = mixer.apps.filter((a) => picked[a.key]), from = input
        // Apps the stream didn't hear stay private in a new one.
        const places = apps.map((a) => a.channel).filter((c) => c > 0)
        const made = MixState.addChannel(back && name === called(back) ? back.name : name, back ? back.i : hidden, places)
        if (made < 0) return
        apps.forEach((a) => mixer.moveApp(a, made))
        if (from !== "") MixState.pickInput(made, from)
        close(); added(made)
    }
    Overlay.modal: Rectangle { color: Qt.alpha("#000000", 0.5) }
    background: Rectangle { objectName: "easyadd:box"; radius: Look.px(18); color: Look.c.panel; border.width: 2; border.color: Look.c.accent }
    contentItem: Flickable {
        id: flick
        clip: true; contentWidth: width; contentHeight: col.height; boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: flick.contentHeight > flick.height + 1 ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
        Column {
            id: col
            width: flick.width - (flick.contentHeight > flick.height + 1 ? Look.px(14) : 0); spacing: Look.px(14)
            Item {
                width: parent.width; height: Math.max(title.height, close_.height)
                EasyText { id: title; width: parent.width - close_.width - 8; wrapMode: Text.WordWrap; size: 20; font.weight: Font.ExtraBold; anchors.verticalCenter: parent.verticalCenter
                    text: !p.room ? qsTr("All nine are in use") : p.simple ? qsTr("Add a lantern") : qsTr("Add a channel"); Accessible.role: Accessible.Heading; Accessible.name: text }
                EasyButton { id: close_; objectName: "easyadd:close"; anchors.right: parent.right; height: Look.px(36); kind: "ghost"; icon: "x"; text: qsTr("Close"); onClicked: p.close() }
            }
            EasyText { visible: !p.room; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim
                text: qsTr("That's as many as there can be. Take one away first, and its place is free for a new one.") }
            Column {
                visible: p.room; width: parent.width; spacing: Look.px(8)
                EasyText { text: qsTr("What should it be called?"); strong: true }
                EasyField { id: field; objectName: "easyadd:name"; width: parent.width; maximumLength: 24; placeholderText: qsTr("For example: Podcasts"); Accessible.name: qsTr("Its name"); onAccepted: p.go() }
                Flow {
                    visible: ready.count > 0; width: parent.width; spacing: Look.px(8)
                    Repeater {
                        id: ready
                        model: MixState.waiting
                        EasyButton { required property var modelData; objectName: "easyadd:ready:" + modelData.i; height: Look.px(36); text: p.called(modelData); says: qsTr("Call it %1").arg(text)
                            border.color: p.name === text ? Look.c.accent : Look.c.line; onClicked: p.useReady(modelData) }
                    }
                }
            }
            Column {
                visible: p.room && mixer.apps.length > 0; width: parent.width; spacing: Look.px(8)
                EasyText { width: parent.width; wrapMode: Text.WordWrap; text: qsTr("Which apps play in it? (You can change this any time.)"); strong: true }
                Flow {
                    width: parent.width; spacing: Look.px(8)
                    Repeater {
                        model: mixer.apps.length
                        EasyButton {
                            required property int index
                            readonly property var app: mixer.apps[index] || ({ key: "", name: "" })
                            readonly property bool on: p.picked[app.key] === true
                            objectName: "easyadd:app:" + app.name
                            width: Math.min(implicitWidth, parent.width)
                            height: Look.px(38); kind: on ? "main" : "plain"; icon: on ? "check" : ""; text: app.name
                            Accessible.role: Accessible.CheckBox; Accessible.checkable: true; Accessible.checked: on
                            onClicked: p.pick(app)
                        }
                    }
                }
            }
            Column {
                visible: p.room && !p.demo && MixState.inputs.list.length > 0 && MixState.inputs.picked.filter((x) => !MixState.gone[x.channel]).length < 2
                width: parent.width; spacing: Look.px(8)
                EasyText { width: parent.width; wrapMode: Text.WordWrap; text: qsTr("Or something plugged in, like a capture card or a second mic"); strong: true }
                EasyDrop {
                    objectName: "easyadd:input"
                    readonly property var list: MixState.inputs.list
                    width: parent.width; Accessible.name: qsTr("Something plugged in")
                    model: [qsTr("Nothing")].concat(list.map((x) => x.label))
                    currentIndex: p.input === "" ? 0 : list.findIndex((x) => x.name === p.input) + 1
                    onActivated: (i) => p.input = i === 0 ? "" : list[i - 1].name
                }
            }
            EasyText { objectName: "easyadd:forgets"; visible: p.forgets > 0; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim
                text: visible ? qsTr("Every place has been used, so this one takes the place of %1, and the settings %1 had are forgotten.").arg(MixState.chans.get(p.forgets).name) : "" }
            EasyText { objectName: "easyadd:full"; visible: p.room && !p.fits && p.name !== ""; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: qsTr("All nine places are in use. Pick one of the ready names above to show it.") }
            EasyButton { objectName: "easyadd:go"; visible: p.room; enabled: p.name !== "" && p.fits; kind: "main"; height: Look.px(46); icon: "plus"; text: p.simple ? qsTr("Add this lantern") : qsTr("Add this channel"); onClicked: p.go() }
            // Fewer again: nothing is lost, each can be added again.
            Column {
                id: fewer
                property bool asks: false
                property int into: -1
                Connections { target: p; function onOpened() { fewer.asks = false } }
                visible: MixState.more; width: parent.width; spacing: Look.px(8)
                Rectangle { width: parent.width; height: 1; color: Look.c.line }
                EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim
                    text: p.simple ? qsTr("Too many? Keep only %1 and %2. Apps in the others go to %1, and each one can be added again with its settings.").arg(mixer.nameOf(6)).arg(mixer.nameOf(5))
                        : qsTr("Too many? Keep only Main Out, System, Mic and Game. Apps in the others go to System, and each one can be added again with its settings.") }
                EasyButton { objectName: "easyadd:basics"; visible: !leak.visible; text: qsTr("Keep only the basic ones"); onClicked: { fewer.into = MixState.leaksInto(MixState.shown.filter((i) => MixState.basics.indexOf(i) < 0), MixState.basics); if (fewer.into < 0) { MixState.keepBasics(); p.close() } else { fewer.asks = true; stay.forceActiveFocus(Qt.TabFocusReason) } } }
                // Asked first when others would hear those apps then.
                Column {
                    id: leak
                    objectName: "easyadd:leak"
                    visible: fewer.asks && fewer.into >= 0; width: parent.width; spacing: Look.px(8)
                    EasyText { width: parent.width; wrapMode: Text.WordWrap; strong: true
                        text: leak.visible ? (MixState.leaksElsewhere ? qsTr("In another setup, your stream or voice chat can't hear all of these. Their apps go to %1, which they can hear there. Take them away?") : qsTr("Your stream or voice chat can't hear all of these. Their apps go to %1, which they can hear. Take them away?")).arg(p.simple ? mixer.nameOf(fewer.into) : MixState.chans.get(fewer.into).name) : "" }
                    Flow {
                        width: parent.width; spacing: Look.px(8)
                        EasyButton { id: stay; objectName: "easyadd:stay"; kind: "main"; text: qsTr("Leave them"); onClicked: fewer.asks = false }
                        EasyButton { objectName: "easyadd:anyway"; kind: "bad"; text: qsTr("Take them away"); onClicked: { MixState.keepBasics(); p.close() } }
                    }
                }
            }
        }
    }
}

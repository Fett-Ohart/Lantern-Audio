// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Video with one linked PC, in the Simple view: watch what it shows, or show
// it a screen, a window or a camera of this one. Nothing is sent until Start
// showing is pressed here and Watch is pressed there. How large and how fast
// is in Advanced (LinkVideoPart.qml).
import QtQuick
import LanternAudio

Column {
    id: v
    property var peer: ({})
    property bool demo: false          // pretend: nothing is shown or sent
    signal pretend(var video)
    readonly property var video: peer.video || ({})
    readonly property string pid: peer.id || ""
    readonly property string out: video.out || ""
    readonly property string offered: video.offered || ""
    readonly property bool can: video.can === true
    // What's being set up: "", "screen", "window" or "camera".
    property string kind: ""
    property string thing: ""
    property var things: null
    property string problem: ""
    // The one picked has gone (a window that was closed). Nothing takes its
    // place by itself: the wrong thing would be shown.
    property bool lost: false
    readonly property bool ready: things !== null && things.ready === true
    readonly property bool asks: ready && (kind === "screen" ? things.asksScreen === true : kind === "window" && things.asksWindow === true)
    readonly property var choices: !ready ? [] : (kind === "screen" ? things.screens : kind === "window" ? things.windows : kind === "camera" ? things.cameras : null) || []
    readonly property var kinds: [["screen", qsTr("Show my screen")], ["window", qsTr("Show a window")], ["camera", qsTr("Show my camera")]]
    spacing: Look.px(10)
    onPidChanged: { kind = ""; problem = "" }
    onVisibleChanged: if (!visible) { kind = ""; problem = "" }

    function look() {
        if (kind === "") return
        let got = { ready: true, screens: [{ id: "s", label: qsTr("Main screen") }], windows: [{ id: "w", label: qsTr("Your game") }], cameras: [{ id: "c", label: qsTr("Webcam") }] }
        if (!demo) try { got = JSON.parse(LinkHub.live_video_things()) } catch (e) { return }
        if (got && JSON.stringify(got) !== JSON.stringify(things)) things = got
        if (choices.some((c) => c.id === thing)) return
        if (thing !== "") lost = true
        thing = !lost && choices.length > 0 ? choices[0].id : ""
    }
    function setUp(k) {
        kind = k; thing = ""; lost = false; problem = ""
        if (!demo && video.note && out === "") LinkHub.live_video_stop(pid)      // it has been read by now
        look()
    }
    function pretendTo(what) { v.pretend(Object.assign({}, v.video, what)) }
    function begin() {
        if (demo) pretendTo({ out: "waiting", what: kind })
        else problem = LinkHub.live_video_start(pid, kind, asks ? "" : thing)
        if (problem === "") kind = ""; else next = null
    }
    function end() { if (demo) pretendTo({ out: "" }); else LinkHub.live_video_stop(pid) }
    function see(on) { if (demo) pretendTo({ watching: on }); else LinkHub.live_video_watch(pid, on) }
    // A pressed button goes away, so the keyboard goes to the one that comes.
    property var next: null
    function hand(from, to) { next = from.activeFocus ? to : null; if (next) handed.restart() }
    Timer { id: handed; interval: 50; repeat: true; property int tries: 0
        onRunningChanged: tries = 0
        onTriggered: { if (v.next && v.next.visible) { v.next.forceActiveFocus(Qt.TabFocusReason); v.next = null } if (!v.next || ++tries > 40) { v.next = null; stop() } } }
    Timer { interval: 1000; repeat: true; triggeredOnStart: true; running: v.kind !== "" && v.visible; onTriggered: v.look() }

    // ---- What it shows ----
    Flow {
        visible: v.offered !== ""
        width: parent.width; spacing: Look.px(12)
        EasyFit { objectName: "easyvideo:offer"; height: Math.max(Look.px(40), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap; strong: true
            text: v.offered === "camera" ? qsTr("It's showing its camera") : v.offered === "window" ? qsTr("It's showing a window") : qsTr("It's showing its screen") }
        EasyButton { id: watch; objectName: "easyvideo:watch"; kind: "main"; icon: "play"; visible: v.video.watching !== true; text: qsTr("Watch"); Accessible.description: v.peer.name || ""; onClicked: { v.hand(watch, unwatch); v.see(true) } }
        EasyButton { id: unwatch; objectName: "easyvideo:unwatch"; visible: v.video.watching === true; text: qsTr("Stop watching"); Accessible.description: v.peer.name || ""; onClicked: { v.hand(unwatch, watch); v.see(false) } }
    }

    // ---- What this one shows ----
    Flow {
        visible: v.can && v.out === "" && v.kind === ""
        width: parent.width; spacing: Look.px(10)
        Repeater {
            id: offers
            model: v.kinds
            EasyButton { required property var modelData; objectName: "easyvideo:" + modelData[0]; icon: modelData[0] === "screen" ? "stream" : ""; text: modelData[1]; Accessible.description: v.peer.name || ""; onClicked: { v.hand(this, never); v.setUp(modelData[0]) } }
        }
    }
    EasyText { objectName: "easyvideo:old"; visible: v.video.old === true && v.peer.here === true; width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: qsTr("To show it your screen, update Lantern on that PC.") }
    EasyText { objectName: "easyvideo:note"; visible: text !== "" && v.out === ""; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.bad; text: v.problem !== "" ? v.problem : v.video.note || "" }

    Column {
        objectName: "easyvideo:setup"
        visible: v.can && v.out === "" && v.kind !== ""
        width: parent.width; spacing: Look.px(10)
        EasyDrop {
            objectName: "easyvideo:thing"
            visible: !v.asks && v.choices.length > 0
            width: Math.min(parent.width, Look.px(420))
            Accessible.name: v.kind === "camera" ? qsTr("Which camera?") : v.kind === "window" ? qsTr("Which window?") : qsTr("Which screen?")
            readonly property int at: v.choices.findIndex((c) => c.id === v.thing)
            model: (at < 0 ? [qsTr("Pick again")] : []).concat(v.choices.map((c) => c.label))
            currentIndex: model === undefined ? -1 : Math.max(0, at)
            onActivated: (i) => { const k = at < 0 ? i - 1 : i; if (k >= 0 && k < v.choices.length) { v.lost = false; v.thing = v.choices[k].id } }
        }
        EasyText {
            objectName: "easyvideo:about"
            width: parent.width; wrapMode: Text.WordWrap
            text: !v.ready ? qsTr("Looking for what can be shown…")
                : v.asks ? qsTr("Press Start showing, and your desktop asks what to share.")
                : v.choices.length === 0 ? (v.kind === "camera" ? qsTr("No camera found. Plug one in and it shows up here.") : v.kind === "window" ? qsTr("No open window found. Open one and it shows up here.") : qsTr("This PC's screen can't be shown."))
                : v.lost ? qsTr("The one you picked isn't there any more. Pick again.")
                : v.kind === "window" ? qsTr("Only that window is shown, even when another one covers it.")
                : v.kind === "screen" ? qsTr("They see everything on that screen, private messages too, until you stop.")
                : qsTr("They see your camera until you stop.")
        }
        Flow {
            width: parent.width; spacing: Look.px(10)
            EasyButton { id: start; objectName: "easyvideo:start"; kind: "main"; icon: "play"; text: qsTr("Start showing"); enabled: v.asks || v.thing !== ""; Accessible.description: v.peer.name || ""
                onClicked: { v.hand(start, stopIt); v.problem = ""; v.begin() } }
            EasyButton { id: never; objectName: "easyvideo:never"; text: qsTr("Never mind"); onClicked: { v.hand(never, offers.itemAt(0)); v.setUp("") } }
        }
    }

    Flow {
        objectName: "easyvideo:showing"
        visible: v.out !== ""
        width: parent.width; spacing: Look.px(12)
        Item { width: Look.px(12); height: Look.px(40); Rectangle { width: Look.px(12); height: width; radius: width / 2; color: Look.c.bad; anchors.verticalCenter: parent.verticalCenter } }
        EasyFit {
            objectName: "easyvideo:state"
            height: Math.max(Look.px(40), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width - Look.px(24); wrapMode: Text.WordWrap; strong: true
            text: v.out === "opening" ? qsTr("Starting…")
                : v.out === "waiting" ? qsTr("Ready. Now press Watch on that PC.")
                : v.video.hidden === true ? qsTr("That window is minimized, so they see nothing new. Open it again.")
                : v.video.what === "camera" ? qsTr("They can see your camera") : v.video.what === "window" ? qsTr("They can see your window") : qsTr("They can see your screen")
        }
        EasyButton { id: stopIt; objectName: "easyvideo:stop"; kind: "bad"; text: qsTr("Stop showing"); Accessible.description: v.peer.name || ""; onClicked: { v.hand(stopIt, offers.itemAt(0)); v.end() } }
    }
}

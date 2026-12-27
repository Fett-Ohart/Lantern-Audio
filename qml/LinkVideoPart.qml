// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The video part of a paired PC's card: watch what that PC shows, and pick
// something here to show it. Nothing is sent until Start showing is pressed
// here and Watch is pressed there. (link_video.rs; LinkVideo.qml has the
// windows that show what comes in.)
import QtQuick
import LanternAudio

Column {
    id: v
    property var peer: ({})
    property int labelW: 80
    property real roomW: 600
    readonly property var t: Theme.c
    readonly property var video: peer.video || ({})
    readonly property string pid: peer.id || ""
    readonly property string pcName: peer.name || qsTr("the other PC")
    readonly property string out: video.out || ""
    readonly property string offered: video.offered || ""
    // What's being set up: "", "screen", "window" or "camera".
    property string kind: ""
    property string thing: ""
    property var things: null
    readonly property real inX: labelW + 8
    readonly property bool ready: things !== null && things.ready === true
    readonly property bool asks: ready && (kind === "screen" ? things.asksScreen === true : (kind === "window" ? things.asksWindow === true : false))
    readonly property var choices: !ready ? [] : (kind === "screen" ? things.screens : (kind === "window" ? things.windows : (kind === "camera" ? things.cameras : [])))
    spacing: 12

    // One of several to pick from.
    component Choice: Row {
        id: ch
        property string name: ""
        property var options: []
        property string value: ""
        signal picked(string value)
        function focusOn(value) {
            for (var i = 0; i < pills.count; i++) {
                var it = pills.itemAt(i)
                if (it !== null && it.modelData[0] === value) it.forceActiveFocus()
            }
        }
        spacing: 8
        Repeater {
            id: pills
            model: ch.options
            PillButton {
                required property var modelData
                objectName: ch.name + ":" + modelData[0]
                text: modelData[1]; about: v.pcName
                primary: ch.value === modelData[0]
                onClicked: ch.picked(modelData[0])
            }
        }
    }
    component Small: Txt { wrapMode: Text.WordWrap; font.pixelSize: 12; color: v.t.dim }

    function look() {
        if (kind === "") return
        var got = null
        try { got = JSON.parse(LinkHub.live_video_things()) } catch (e) { return }
        if (got && JSON.stringify(got) !== JSON.stringify(things)) things = got
        keepThing()
    }
    // Keep the entry that was picked while the list changes around it. When
    // it's gone (a window that was closed), nothing takes its place by
    // itself: the wrong thing would be shown.
    property bool lost: false
    function keepThing() {
        for (var i = 0; i < choices.length; i++) if (choices[i].id === thing) return
        if (thing !== "") lost = true
        thing = !lost && choices.length > 0 ? choices[0].id : ""
    }
    function chosenAt() {
        for (var i = 0; i < choices.length; i++) if (choices[i].id === thing) return i
        return lost ? -1 : 0
    }
    function setUp(k) {
        kind = k; thing = ""; lost = false; problem = ""
        // A note about what was shown last has been read by now.
        if (video.note && out === "") LinkHub.live_video_stop(pid)
        look()
    }
    property string problem: ""
    function begin() {
        hand = startBtn.activeFocus ? "stop" : ""
        problem = LinkHub.live_video_start(pid, kind, asks ? "" : thing)
        if (problem === "") kind = ""
        else { hand = ""; look() }
    }
    // A button that goes away once it's pressed hands the keyboard to the one
    // that comes in its place, so the next press lands where it should.
    property string hand: ""
    function handOver() {
        if (hand === "stop" && out !== "") { hand = ""; stopBtn.forceActiveFocus() }
        else if (hand === "kind" && out === "" && kind === "") { hand = ""; kinds.focusOn("screen") }
        else if (hand === "unwatch" && video.watching === true) { hand = ""; unwatchBtn.forceActiveFocus() }
        else if (hand === "watch" && video.watching !== true && offered !== "") { hand = ""; watchBtn.forceActiveFocus() }
    }
    onVideoChanged: if (hand !== "") Qt.callLater(handOver)
    // Only for a moment: later on the keyboard may be busy elsewhere.
    onHandChanged: if (hand !== "") handTimer.restart()
    Timer { id: handTimer; interval: 2000; onTriggered: v.hand = "" }
    // It stopped by itself (the desktop's dialog was cancelled, say) while
    // the keyboard was on Stop showing.
    onOutChanged: if (out === "" && hand === "" && (stopBtn.activeFocus || stopHad)) { hand = "kind"; Qt.callLater(handOver) }
    property bool stopHad: false
    function stopLeft() { stopHad = stopBtn.activeFocus }
    function quality(rows, rate, sharp) { LinkHub.live_video_quality(pid, rows, rate, sharp) }
    // Never what was picked for another PC, should a card change hands.
    onPidChanged: { kind = ""; thing = ""; lost = false; problem = ""; hand = "" }
    onVisibleChanged: if (!visible) { kind = ""; problem = ""; hand = "" }
    Timer { interval: v.ready ? 1000 : 200; repeat: true; triggeredOnStart: true; running: v.kind !== "" && v.visible; onTriggered: v.look() }

    // ---- What the other PC shows ----------------------------------------
    Column {
        visible: v.offered !== ""
        width: v.roomW; spacing: 8
        Flow {
            width: parent.width; spacing: 8
            Txt { width: v.labelW; height: 36; verticalAlignment: Text.AlignVCenter; text: qsTr("Video:"); color: v.t.dim }
            Txt {
                objectName: "video:" + v.pid + ":offer"
                height: 36; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight
                width: Math.max(0, Math.min(implicitWidth + 4, v.roomW - v.inX))
                text: (v.offered === "window" ? qsTr("%1 is showing a window") : v.offered === "camera" ? qsTr("%1 is showing its camera") : qsTr("%1 is showing its screen")).arg(v.pcName)
            }
            PillButton { id: watchBtn; about: v.pcName; objectName: "video:" + v.pid + ":watch"; visible: v.video.watching !== true; text: qsTr("Watch"); primary: true; onClicked: { v.hand = activeFocus ? "unwatch" : ""; LinkHub.live_video_watch(v.pid, true) } }
            PillButton { id: unwatchBtn; about: v.pcName; objectName: "video:" + v.pid + ":unwatch"; visible: v.video.watching === true; text: qsTr("Stop watching"); onClicked: { v.hand = activeFocus ? "watch" : ""; LinkHub.live_video_watch(v.pid, false) } }
        }
        Small {
            objectName: "video:" + v.pid + ":camera"
            visible: v.video.camera === true
            x: v.inX; width: Math.min(600, v.roomW - x)
            text: qsTr("For OBS, add a PipeWire video capture source and pick \"Lantern Link: video from %1\".").arg(v.pcName)
        }
    }

    Small {
        objectName: "video:" + v.pid + ":nothing"
        visible: v.offered === "" && v.video.can === true && v.out === "" && v.kind === ""
        x: v.inX; width: Math.min(600, v.roomW - x)
        text: qsTr("%1 isn't showing anything right now. To see it here, start it on that PC. These buttons show this PC over there:").arg(v.pcName)
    }

    // ---- What this PC shows ----------------------------------------------
    Flow {
        visible: v.video.can === true && v.out === ""
        width: v.roomW; spacing: 8
        Txt { width: v.labelW; height: 36; verticalAlignment: Text.AlignVCenter; text: v.offered !== "" ? "" : qsTr("Video:"); color: v.t.dim }
        Choice {
            id: kinds
            name: "video:" + v.pid
            options: [["screen", qsTr("Show a screen")], ["window", qsTr("Show a window")], ["camera", qsTr("Show a camera")]]
            value: v.kind
            onPicked: (k) => v.setUp(v.kind === k ? "" : k)
        }
        Item { width: 18; height: 36; Info { name: "video"; anchors.centerIn: parent; text: qsTr("Lets someone at %1 see a screen, one window or a camera of this PC, beside the sound. Nothing is sent until you press Start showing here and Watch is pressed there. It goes straight to that PC, always locked.").arg(v.pcName) } }
    }
    Small {
        objectName: "video:" + v.pid + ":cant"
        visible: v.peer.here === true && v.video.old === true
        x: v.inX; width: Math.min(600, v.roomW - x)
        text: qsTr("To show video to %1, update Lantern Link or Lantern Audio there.").arg(v.pcName)
    }
    Small {
        objectName: "video:" + v.pid + ":note"
        visible: text !== "" && v.out === ""
        x: v.inX; width: Math.min(600, v.roomW - x); color: v.t.danger
        text: v.problem !== "" ? v.problem : (v.video.note || "")
    }

    // Setting it up
    Column {
        objectName: "video:" + v.pid + ":setup"
        visible: v.kind !== "" && v.out === "" && v.video.can === true
        x: v.inX; width: v.roomW - x; spacing: 12
        Drop {
            id: pick
            objectName: "video:" + v.pid + ":thing"
            visible: !v.asks && v.choices.length > 0
            width: Math.min(420, parent.width); implicitHeight: 34; size: 13
            Accessible.name: v.kind === "camera" ? qsTr("Camera") : v.kind === "window" ? qsTr("Window") : qsTr("Screen")
            Accessible.description: v.pcName
            model: v.choices.map(function (c) { return c.label })
            displayText: currentIndex < 0 ? qsTr("Pick again") : currentText
            // A new list puts the box back to its first entry by itself.
            function showPicked() { currentIndex = v.chosenAt() }
            onModelChanged: Qt.callLater(pick.showPicked)
            Connections { target: v; function onThingChanged() { Qt.callLater(pick.showPicked) } }
            onActivated: (i) => { v.lost = false; v.thing = v.choices[i].id }
        }
        Small {
            objectName: "video:" + v.pid + ":lost"
            visible: v.lost && v.thing === "" && !v.asks && v.choices.length > 0
            width: Math.min(600, parent.width); color: v.t.danger
            text: qsTr("The one you picked isn't there any more. Pick again.")
        }
        Small {
            objectName: "video:" + v.pid + ":about"
            width: Math.min(600, parent.width)
            text: !v.ready ? qsTr("Looking for what can be shown...")
                : v.asks ? (v.kind === "window" ? qsTr("When you press Start showing, your desktop asks which window to share.") : qsTr("When you press Start showing, your desktop asks which screen to share."))
                : v.choices.length === 0 ? (v.kind === "camera" ? qsTr("No camera was found. Plug one in and it shows up here.")
                                            : (v.kind === "window" ? qsTr("No open window was found. Open one and it shows up here.") : qsTr("This PC's screens can't be read.")))
                : v.kind === "window" ? qsTr("Only that window is shown, even when another one covers it.")
                : v.kind === "screen" ? qsTr("Everything on that screen can be seen there, private messages too, until you stop.")
                : qsTr("The picture from that camera can be seen there until you stop.")
        }
        Txt {
            objectName: "video:" + v.pid + ":notyet"
            visible: v.asks || v.thing !== ""
            width: Math.min(600, parent.width); wrapMode: Text.WordWrap; font.weight: Font.Bold
            text: qsTr("Nothing is shown yet. Press Start showing to begin.")
        }
    }

    Row {
        visible: v.kind !== "" && v.out === "" && v.video.can === true
        x: v.inX; spacing: 8
        PillButton { id: startBtn; about: v.pcName; objectName: "video:" + v.pid + ":start"; text: qsTr("Start showing"); primary: true; enabled: v.asks || v.thing !== ""; onClicked: v.begin() }
        PillButton { about: v.pcName; objectName: "video:" + v.pid + ":never"; text: qsTr("Never mind"); onClicked: { var k = v.kind; if (activeFocus) kinds.focusOn(k); v.setUp("") } }
    }

    // While it's on
    Flow {
        objectName: "video:" + v.pid + ":showing"
        visible: v.out !== ""
        width: v.roomW; spacing: 8
        Txt { width: v.labelW; height: 36; verticalAlignment: Text.AlignVCenter; text: v.offered !== "" ? "" : qsTr("Video:"); color: v.t.dim }
        Item { width: 10; height: 36; Rectangle { width: 10; height: 10; radius: 5; color: v.t.danger; anchors.verticalCenter: parent.verticalCenter } }
        Txt {
            objectName: "video:" + v.pid + ":state"
            height: 36; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight
            width: Math.max(0, Math.min(implicitWidth + 4, v.roomW - v.inX - 18))
            readonly property string shown: v.video.words || (v.video.what === "window" ? qsTr("a window") : v.video.what === "camera" ? qsTr("your camera") : qsTr("your screen"))
            text: (v.out === "opening" ? qsTr("Starting to show %1") : qsTr("Showing %1")).arg(shown)
                + (v.peer.silent === true && v.out !== "opening" ? " · " + qsTr("trying to reach %1").arg(v.pcName)
                    : v.out === "waiting" ? " · " + qsTr("nobody has pressed Watch there yet")
                    : v.out === "on" && v.video.w > 0 ? " · " + qsTr("%1 x %2, %3 a second").arg(v.video.w).arg(v.video.h).arg(v.video.fps) + (v.video.card === true ? " · " + qsTr("by the graphics card") : "") : "")
        }
        PillButton { id: stopBtn; about: v.pcName; onActiveFocusChanged: activeFocus ? v.stopHad = true : Qt.callLater(v.stopLeft); objectName: "video:" + v.pid + ":stop"; text: qsTr("Stop showing"); onClicked: { v.hand = activeFocus ? "kind" : ""; LinkHub.live_video_stop(v.pid) } }
    }
    Small {
        objectName: "video:" + v.pid + ":hidden"
        visible: v.out === "on" && v.video.hidden === true
        x: v.inX; width: Math.min(600, v.roomW - x); color: v.t.danger
        text: qsTr("That window is minimized, so %1 sees nothing new. Open it again to go on.").arg(v.pcName)
    }
    Small {
        objectName: "video:" + v.pid + ":less"
        visible: v.out === "on" && v.video.less === true
        x: v.inX; width: Math.min(600, v.roomW - x)
        text: qsTr("Made smaller or slower for now, so it keeps up with the network and this PC.")
    }

    // How it should look: before and while it's shown
    Column {
        visible: v.video.can === true && (v.out !== "" || v.kind !== "")
        x: v.inX; width: v.roomW - x; spacing: 8
        Row {
            spacing: 8
            Txt { width: 64; text: qsTr("Best for:"); color: v.t.dim; anchors.verticalCenter: parent.verticalCenter }
            Choice {
                name: "videofor:" + v.pid
                options: [["motion", qsTr("Games and video")], ["sharp", qsTr("Text and desktop")]]
                value: v.video.sharp === true ? "sharp" : "motion"
                onPicked: (k) => v.quality(v.video.rows, v.video.rate, k === "sharp")
            }
            Info { name: "videofor"; anchors.verticalCenter: parent.verticalCenter; text: qsTr("When the network is slow, Games and video keeps the movement smooth and lets the picture get softer. Text and desktop keeps small letters sharp and lets it move less smoothly.") }
        }
        Row {
            spacing: 8
            Txt { width: 64; text: qsTr("Size:"); color: v.t.dim; anchors.verticalCenter: parent.verticalCenter }
            Choice {
                name: "videosize:" + v.pid
                options: [["720", qsTr("720p")], ["1080", qsTr("1080p")], ["1440", qsTr("1440p")], ["2160", qsTr("4K")]]
                value: String(v.video.rows || 1080)
                onPicked: (k) => v.quality(Number(k), v.video.rate, v.video.sharp === true)
            }
            Info { name: "videosize"; anchors.verticalCenter: parent.verticalCenter; text: qsTr("The largest picture to send. 1080p suits most PCs. Larger ones look sharper but work both PCs and the network harder. Lantern makes it smaller by itself when it has to.") }
        }
        Small {
            objectName: "video:" + v.pid + ":enough"
            visible: v.out === "on" && v.video.enough === true
            x: 72; width: Math.min(520, parent.width - x)
            text: (v.video.what === "window" ? qsTr("Your window is %1 x %2, so the picture doesn't get larger than that.") : v.video.what === "camera" ? qsTr("Your camera is %1 x %2, so the picture doesn't get larger than that.") : qsTr("Your screen is %1 x %2, so the picture doesn't get larger than that.")).arg(v.video.wholeW).arg(v.video.wholeH)
        }
        Row {
            spacing: 8
            Txt { width: 64; text: qsTr("Speed:"); color: v.t.dim; anchors.verticalCenter: parent.verticalCenter }
            Choice {
                name: "videorate:" + v.pid
                options: [["30", qsTr("30 a second")], ["60", qsTr("60 a second")]]
                value: String(v.video.rate || 60)
                onPicked: (k) => v.quality(v.video.rows, Number(k), v.video.sharp === true)
            }
            Info { name: "videorate"; anchors.verticalCenter: parent.verticalCenter; text: qsTr("How many pictures are sent each second. 60 moves more smoothly, 30 is easier on both PCs.") }
        }
    }
}

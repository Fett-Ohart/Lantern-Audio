// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Lantern Link's video beyond its cards: the windows with what other PCs
// show, a desktop message when one starts showing or watching, and the PCs
// themselves for the bar on top of every page and the tray (Main.qml).
import QtQuick
import QtQml.Models
import LanternAudio

Item {
    id: vid
    // The person sees Lantern right now, so no message is needed.
    property bool inFront: false
    signal tell(string title, string text)
    visible: false

    // The Link page asks often while it's open. Hidden, someone may still
    // start or stop showing something, so it's looked at here too.
    readonly property bool busy: pcs.some((p) => p.video && (p.video.out || p.video.watching))
    Timer { interval: vid.busy ? 250 : 1000; repeat: true; running: LinkHub.live_running; onTriggered: LinkHub.live_refresh() }
    readonly property var pcs: LinkHub.live_running && LinkHub.live_json ? JSON.parse(LinkHub.live_json).pcs || [] : []
    onPcsChanged: follow()

    // A window for each PC being watched, kept as long as it is.
    ListModel { id: watching }
    readonly property alias windows: made
    Instantiator {
        id: made
        model: watching
        delegate: LinkVideoWindow {
            required property string wid
            objectName: "videowindow:" + wid
            pid: wid; visible: true
            peer: vid.pcs.find((p) => p.id === wid) || ({})
            onStopped: LinkHub.live_video_watch(wid, false)
        }
    }
    // What was said last about each PC, so each change is told once, and the
    // same message about a PC once in 20 seconds at most, however often it
    // changes its mind.
    property var saidOf: ({})
    property var toldAt: ({})
    function tellOnce(key, title, text) {
        var now = Date.now()
        if (inFront || (toldAt[key] !== undefined && now - toldAt[key] < 20000)) return
        toldAt[key] = now
        tell(title, text)
    }
    function follow() {
        var said = {}
        for (var i = 0; i < pcs.length; i++) {
            var p = pcs[i], v = p.video || ({})
            var at = -1
            for (var k = 0; k < watching.count; k++) if (watching.get(k).wid === p.id) at = k
            if (v.watching === true && at < 0) watching.append({ wid: p.id })
            else if (v.watching !== true && at >= 0) watching.remove(at)
            var was = saidOf[p.id] || ({ offered: "", out: "" })
            // While a PC is out of touch its offer is unknown, not gone.
            said[p.id] = { offered: p.here && p.silent !== true ? v.offered || "" : was.offered, out: v.out || "" }
            if (v.offered && v.offered !== was.offered && v.watching !== true)
                tellOnce(p.id + ":offer:" + v.offered, (v.offered === "window" ? qsTr("%1 wants to show you a window") : v.offered === "camera" ? qsTr("%1 wants to show you its camera") : qsTr("%1 wants to show you its screen")).arg(p.name),
                    qsTr("Open Lantern Link in Lantern Audio and press Watch to see it."))
            if (v.out === "on" && was.out !== "on")
                tellOnce(p.id + ":watch:" + v.what, (v.what === "window" ? qsTr("%1 is watching a window of yours") : v.what === "camera" ? qsTr("%1 is watching your camera") : qsTr("%1 is watching your screen")).arg(p.name),
                    qsTr("Press Stop showing in Lantern Audio to end it."))
        }
        for (var j = watching.count - 1; j >= 0; j--) if (!pcs.some((p) => p.id === watching.get(j).wid)) watching.remove(j)
        saidOf = said
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Lantern Link's files beyond its cards: a desktop message when another PC
// wants to send some and when they've ended, and keeping the folder picked.
import QtQuick
import LanternAudio

Item {
    id: files
    property var pcs: []
    // The person sees Lantern right now, and the page with the question.
    property bool inFront: false
    property bool onLinkPage: false
    property bool simple: false        // the page has another name there
    signal tell(string title, string text)
    signal folderPicked(string folder)
    visible: false

    // What was said last about each PC's files, so each change is told once.
    property var saidOf: ({})
    property var toldAt: ({})
    onPcsChanged: follow()
    function follow() {
        var said = {}
        for (var i = 0; i < pcs.length; i++) {
            var p = pcs[i], f = p.files || ({}), ways = ["into", "out"]
            for (var k = 0; k < 2; k++) {
                var s = f[ways[k]], key = p.id + ":" + ways[k]
                if (!s) continue
                said[key] = s.batch + ":" + s.state
                if (said[key] === saidOf[key]) continue
                if (s.state === "asking" && ways[k] === "into") {
                    // Asked again and again, it's told once in 20 seconds.
                    var now = Date.now()
                    if ((inFront && onLinkPage) || (toldAt[key] !== undefined && now - toldAt[key] < 20000)) continue
                    toldAt[key] = now
                    tell(s.title, simple ? qsTr("Open Other PCs in Lantern Audio to say yes or no.") : qsTr("Open Lantern Link in Lantern Audio to say yes or no."))
                } else if (!inFront && (s.state === "done" || s.state === "no" || (s.state === "failed" && saidOf[key] !== undefined))) {
                    tell(s.title, s.state === "done" && ways[k] === "into" && s.where ? qsTr("In %1.").arg(s.where) : "")
                }
            }
        }
        saidOf = said
    }
    Connections { target: LinkHub; function onFiles_folderChanged() { files.folderPicked(LinkHub.files_folder) } }
}

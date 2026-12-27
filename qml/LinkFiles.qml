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
    signal tell(string title, string text)
    // A question: a message that stays until it's seen ("" takes it away).
    signal ask(string title, string text)
    // What waits for a yes or no, in words, or "".
    readonly property var asking: pcs.filter((p) => p.files && p.files.into && p.files.into.state === "asking")
    readonly property string waitingText: asking.length === 0 ? "" : asking.length > 1 ? qsTr("Files from %1 PCs are waiting for your answer").arg(asking.length) : String(asking[0].files.into.title || qsTr("A file is waiting for your answer"))
    readonly property bool seen: waitingText === "" || (inFront && onLinkPage)
    onSeenChanged: if (seen) { up = ""; ask("", "") }
    // What the message that stays says now: when one of two questions goes,
    // it names the other. (A little later, so it isn't said again and again.)
    property string up: ""
    onWaitingTextChanged: if (up !== "") reword.start()
    Timer { id: reword; interval: 1500; onTriggered: if (!files.seen && files.up !== "" && files.up !== files.waitingText) files.put(files.waitingText) }
    function put(title) { up = title; ask(title, qsTr("Open Other PCs in Lantern Audio to say yes or no.")); reword.start() }
    signal folderPicked(string folder)
    visible: false

    // What was said last about each PC's files, so each change is told once.
    property var saidOf: ({})
    property var toldAt: ({})
    onPcsChanged: follow()
    // A question came too soon after the last one: looked at again until
    // it's told, also when nothing else changes.
    property bool held: false
    Timer { interval: 1000; repeat: true; running: files.held; onTriggered: files.follow() }
    function follow() {
        var said = {}, held = false
        for (var i = 0; i < pcs.length; i++) {
            var p = pcs[i], f = p.files || ({}), ways = ["into", "out"]
            for (var k = 0; k < 2; k++) {
                var s = f[ways[k]], key = p.id + ":" + ways[k]
                if (!s) continue
                said[key] = s.batch + ":" + s.state
                if (said[key] === saidOf[key]) continue
                if (s.state === "asking" && ways[k] === "into") {
                    // Asked again and again, it's told once in 20 seconds, a
                    // new question as soon as those are over.
                    var now = Date.now()
                    if (inFront && onLinkPage) continue
                    if (toldAt[key] !== undefined && now - toldAt[key] < 20000) { said[key] = saidOf[key]; held = true; continue }
                    toldAt[key] = now
                    put(s.title)
                } else if (!inFront && (s.state === "done" || s.state === "no" || (s.state === "failed" && saidOf[key] !== undefined))) {
                    tell(s.title, s.state === "done" && ways[k] === "into" && s.where ? qsTr("In %1.").arg(s.where) : "")
                }
            }
        }
        saidOf = said
        files.held = held
    }
    Connections { target: LinkHub; function onFiles_folderChanged() { files.folderPicked(LinkHub.files_folder) } }
}

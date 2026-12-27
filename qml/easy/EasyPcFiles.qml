// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Files with one linked PC, in the Simple view: send some to it, or
// (`incoming`, at the top of the card) say yes or no to files from it. The
// same as LinkFilesPart.qml in Advanced; what's said about files on their way
// comes from Lantern Link itself.
import QtQuick
import LanternAudio

Column {
    id: f
    property var peer: ({})
    property bool incoming: false
    property bool demo: false          // pretend: nothing is sent
    // Files dropped anywhere on this go to the PC.
    property Item dropOn: null
    readonly property var files: peer.files || ({})
    readonly property string pid: peer.id || ""
    readonly property string way: incoming ? "in" : "out"
    readonly property var side: (incoming ? files.into : files.out) || null
    readonly property var s: side || ({})
    readonly property bool asks: incoming && s.state === "asking"
    readonly property bool runs: ["looking", "asking", "going"].indexOf(s.state) >= 0
    readonly property bool ready: !incoming && files.can === true && !runs
    readonly property bool there: side !== null || (!incoming && peer.saved === true && peer.here === true && peer.way !== "off" && (files.can === true || files.old === true))
    property string problem: ""
    readonly property bool some: there || problem !== ""       // a problem stays to be read a while
    spacing: Look.px(10)
    onProblemChanged: if (gone.running) gone.restart()
    Timer { id: gone; interval: 15000; running: f.problem !== "" && !f.there; onTriggered: f.problem = "" }
    onVisibleChanged: if (!visible) problem = ""
    onPidChanged: problem = ""

    // A press meant for what was here a moment ago does nothing.
    property bool fresh: false
    readonly property string key: (s.batch || "") + ":" + (s.state || "") + (s.hidden === true ? ":hidden" : "")
    property string was: ":"
    onKeyChanged: {
        if (key === was) return
        was = key
        fresh = true; settled.restart(); settle.restart()
        // They've arrived: "already on their way" is over too.
        if (!incoming && s.state && !runs) problem = ""
    }
    Timer { id: settled; interval: 400; onTriggered: f.fresh = false }
    // The card just moved: a second press meant for a button that went would
    // hit another one, so for a moment none on the card count.
    Timer { id: settle; interval: 700 }
    MouseArea { objectName: "easyfiles:settling:" + f.way; parent: f.dropOn; anchors.fill: parent; z: 10; visible: f.dropOn !== null && settle.running }

    readonly property string pretend: qsTr("This PC is only pretend, so nothing is sent.")
    function send(urls) {
        const list = Array.from(urls).map(String)
        if (list.length > 0) problem = demo ? pretend : LinkHub.live_files_send(pid, JSON.stringify(list))
    }
    Connections {
        target: LinkHub
        function onLive_files_told(id, way, problem) { if (id === f.pid && way === f.way) f.problem = problem }
    }
    DropArea {
        id: drop
        objectName: f.incoming ? "" : "easyfiles:droparea"
        parent: f.dropOn; anchors.fill: parent
        enabled: f.dropOn !== null && !f.incoming && f.visible && f.files.can === true   // when some are on their way, it says so
        keys: ["text/uri-list"]
        onDropped: (d) => { if (d.hasUrls) { d.accept(Qt.CopyAction); f.send(d.urls) } }
        Rectangle {
            anchors.fill: parent; visible: drop.containsDrag; radius: Look.px(18)
            color: Qt.alpha(Look.c.accent, 0.16); border.color: Look.c.accent; border.width: 2
            Rectangle {
                anchors.centerIn: parent; width: dropText.width + Look.px(32); height: Look.px(48); radius: Look.px(12); color: Look.c.accent
                EasyFit { id: dropText; anchors.centerIn: parent; most: drop.width - Look.px(80); elide: Text.ElideRight; strong: true; color: Look.c.onAccent; text: qsTr("Let go to send it to %1").arg(f.peer.name || "") }
            }
        }
    }

    // ---- What's on its way, or asked ----
    EasyText { objectName: "easyfiles:" + f.way + ":title"; visible: f.side !== null; width: parent.width; wrapMode: Text.Wrap; strong: true
        color: f.s.state === "failed" || f.s.state === "no" ? Look.c.bad : Look.c.text; text: f.s.title || "" }
    Rectangle {
        objectName: "easyfiles:" + f.way + ":bar"
        visible: f.s.state === "going"
        width: Math.min(Look.px(420), parent.width); height: Look.px(10); radius: height / 2; color: Look.c.well
        Accessible.role: Accessible.ProgressBar
        Accessible.name: (f.s.title || "") + ", " + Math.floor((f.s.part || 0) * 100) + "%"
        Rectangle { width: Math.max(parent.height, parent.width * (f.s.part || 0)); height: parent.height; radius: height / 2; color: Look.c.accent }
    }
    EasyText { visible: text !== ""; width: parent.width; wrapMode: Text.Wrap; size: 14; color: Look.c.dim; text: f.s.detail || "" }
    EasyText { objectName: "easyfiles:where"; visible: f.asks; width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim
        text: qsTr("Only save files you expect. They go into %1.").arg(LinkHub.files_where) }
    // Just picked: it can be the place for all that come later too.
    EasySwitch { objectName: "easyfiles:always"; visible: f.incoming && f.s.picked === true; width: parent.width; text: qsTr("Always put them there"); checked: f.s.always === true
        onToggled: (on) => { f.problem = LinkHub.live_files_always(f.pid, on) ? "" : qsTr("That folder can't be kept. Pick another one.") } }
    Flow {
        visible: f.side !== null
        width: parent.width; spacing: Look.px(10)
        EasyButton {
            objectName: "easyfiles:" + f.way + ":yes"
            visible: f.asks || f.s.saved === true
            kind: f.asks ? "main" : "plain"; text: f.asks ? qsTr("Save") : qsTr("Show in folder"); Accessible.description: f.peer.name || ""
            onClicked: {
                if (f.fresh) return
                if (!f.asks) { f.problem = LinkHub.live_files_show(f.pid) ? "" : qsTr("The folder couldn't be opened. Look in %1.").arg(f.s.where); return }
                if (activeFocus) no.forceActiveFocus()
                f.problem = LinkHub.live_files_answer(f.pid, f.s.batch, true, "") ? "" : qsTr("That question isn't there any more.")
            }
        }
        EasyButton { objectName: "easyfiles:in:elsewhere"; visible: f.asks; text: qsTr("Save somewhere else…"); Accessible.description: f.peer.name || ""
            onClicked: if (!f.fresh) { f.problem = ""; LinkHub.live_files_pick_folder(f.pid, f.s.batch) } }
        EasyButton {
            id: no
            objectName: "easyfiles:" + f.way + ":no"
            text: f.asks ? qsTr("No thanks") : f.runs ? qsTr("Stop") : qsTr("OK"); Accessible.description: f.peer.name || ""
            onClicked: {
                if (f.fresh) return
                f.problem = ""
                const leaves = activeFocus && !(f.runs && !f.asks)
                if (f.asks) LinkHub.live_files_answer(f.pid, f.s.batch, false, ""); else LinkHub.live_files_stop(f.pid, f.way)
                if (leaves && pick.visible) pick.forceActiveFocus()
            }
        }
        // Names stay hidden while this PC shows its screen. Last, so nothing
        // moves when it goes.
        EasyButton { objectName: "easyfiles:" + f.way + ":reveal"; visible: f.s.hidden === true; text: qsTr("Show the name"); Accessible.description: f.peer.name || ""
            onClicked: { if (f.fresh) return; if (activeFocus) no.forceActiveFocus(); LinkHub.live_files_reveal(f.pid, f.s.batch) } }
    }

    Flow {
        visible: f.ready
        width: parent.width; spacing: Look.px(12)
        EasyButton { id: pick; objectName: f.incoming ? "" : "easyfiles:send"; text: qsTr("Send files…"); Accessible.description: f.peer.name || ""; onClicked: { f.problem = f.demo ? f.pretend : ""; if (!f.demo) LinkHub.live_files_pick(f.pid) } }
        EasyFit { height: Math.max(Look.px(40), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: qsTr("or drop them here. They arrive only if someone there presses Save.") }
    }
    EasyText { objectName: "easyfiles:old"; visible: !f.incoming && f.peer.here === true && f.files.old === true; width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: qsTr("To send it files, update Lantern on that PC.") }
    EasyText { objectName: "easyfiles:" + f.way + ":problem"; visible: text !== ""; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.bad; text: f.problem }
}

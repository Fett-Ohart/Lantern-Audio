// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Other PCs" in the Simple view: Lantern Link with the person's PCs at home.
// Link them once with a code, then two switches for each: send my sound to
// it, play its sound here. The rest (another home, keys, addresses) is in
// Advanced (LinkHomePanel.qml).
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    property string pcName: ""         // what other PCs see; "" means "Lantern PC"
    signal pcNamePicked(string name)
    signal advanced()

    readonly property real edge: Look.px(28)
    readonly property real inner: width - 2 * edge
    readonly property bool roomy: inner >= Look.px(700)
    contentWidth: width; contentHeight: col.height + 2 * edge
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    readonly property var l: LinkHub.live_json ? JSON.parse(LinkHub.live_json) : ({ on: false })
    // Demo mode has one pretend PC, and nothing is sent.
    property bool demoOn: true
    property var demoPc: ({ id: "demo", name: qsTr("Streaming PC"), state: "paired", code: "", here: true, saved: true, way: "both", mix: "stream", hear: true, level: 0.8, video: { can: true, out: "", offered: "screen", watching: false }, files: { can: true } })
    readonly property bool on: demo ? demoOn : LinkHub.live_running && l.on === true
    readonly property var pcs: !on ? [] : demo ? [demoPc] : l.pcs || []
    readonly property var noPc: ({ id: "", name: "", state: "found", code: "", here: false, saved: false, way: "send", mix: "stream", hear: true, level: 1 })
    readonly property string myName: demo ? qsTr("Gaming PC") : on && l.me ? l.me.name : pcName !== "" ? pcName : LinkHub.pc_name()
    Timer { interval: 250; repeat: true; running: page.visible && !page.demo && LinkHub.live_running; onTriggered: LinkHub.live_refresh() }

    function turn(v) { if (demo) { demoOn = v; return } LinkHub.home_wanted = v; if (v) LinkHub.live_start(); else LinkHub.live_stop() }
    function change(p, what) {
        if (demo) { demoPc = Object.assign({}, demoPc, what); return }
        if (what.way !== undefined) LinkHub.live_set_way(p.id, what.way)
        if (what.mix !== undefined) LinkHub.live_set_mix(p.id, what.mix)
        if (what.hear !== undefined || what.level !== undefined)
            LinkHub.live_set_hear(p.id, what.hear !== undefined ? what.hear : p.hear, what.level !== undefined ? what.level : p.level)
    }
    function sends(p) { return p.way === "send" || p.way === "both" }
    function receives(p) { return p.way === "receive" || p.way === "both" }
    function wayOf(send, receive) { return send && receive ? "both" : send ? "send" : receive ? "receive" : "off" }
    // Its sound may arrive only for apps such as OBS (picked in Advanced):
    // then it isn't played here, and stays as it is until the switch is used.
    function plays(p) { return receives(p) && p.hear }
    function setPlays(p, v) { if (v) change(p, { way: wayOf(sends(p), true), hear: true }); else change(p, { way: wayOf(sends(p), false) }) }
    function says(p) {
        if (!p.saved) return p.state === "showing" ? qsTr("Type this code on that PC") : p.state === "waiting" ? qsTr("It shows a code. Type it here.") : qsTr("Found. Not linked yet.")
        if (p.state === "showing") return qsTr("Type this code on that PC")
        if (p.state === "waiting") return qsTr("It shows a code. Type it here.")
        if (p.way === "off") return qsTr("Linked, but both switches are off")
        if (p.offThere) return qsTr("Lantern was closed there, or this PC is switched off there")
        if (p.state === "away" && p.inAnotherHome && l.awayOn !== true) return qsTr("This one is in another home. To reach it, turn on \"Link with a PC in another home\". The button at the bottom takes you there.")
        if (p.silent) return qsTr("Lost it for a moment. Looking for it…")
        if (p.forgot) return qsTr("It's on, but this PC may be switched off or unlinked there. Turn it on there, or link again.")
        return p.state === "paired" && p.here ? qsTr("Connected") : qsTr("Not there right now. Is it on, with Lantern open?")
    }

    Column {
        id: col
        x: page.edge; y: Look.px(12); width: page.inner; spacing: Look.px(16)

        Flow {
            width: parent.width; spacing: Look.px(16)
            Column {
                width: page.roomy ? parent.width - link.width - parent.spacing : parent.width
                EasyText { text: qsTr("Other PCs"); size: 26; font.weight: Font.ExtraBold; Accessible.role: Accessible.Heading; Accessible.name: text }
                EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: qsTr("Share sound, your screen and files with another PC of yours. No extra cables.") }
            }
            EasySwitch { id: link; objectName: "easypcs:on"; width: implicitWidth; text: qsTr("Link my PCs"); checked: page.on || (!page.demo && LinkHub.home_wanted && LinkHub.live_port_taken); onToggled: (v) => page.turn(v) }
        }

        EasyCard {
            objectName: "easypcs:error"
            visible: !page.demo && LinkHub.live_error !== ""
            width: parent.width; border.width: 2; border.color: Look.c.bad
            EasyText { width: parent.width; wrapMode: Text.WordWrap; text: LinkHub.live_error }
            EasyButton { visible: !page.on; text: qsTr("Open this in Advanced"); onClicked: page.advanced() }
        }

        // How it goes, while there's no other PC yet.
        EasyCard {
            objectName: "easypcs:how"
            visible: !page.on || page.pcs.length === 0
            width: parent.width
            title: page.on ? qsTr("Looking for your other PC…") : qsTr("How it works")
            Repeater {
                model: [page.on ? qsTr("Open Lantern on the other PC. On Windows, that's the Lantern Link app.") : qsTr("Turn on “Link my PCs” here."),
                        page.on ? qsTr("Turn on linking with your PCs at home there too. Both PCs need to be on the same home network.") : qsTr("Do the same on your other PC. On Windows, use the Lantern Link app."),
                        qsTr("Type the code one shows into the other. You only do that once.")]
                Row {
                    id: how
                    required property string modelData
                    required property int index
                    width: parent.width; spacing: Look.px(12)
                    Rectangle { width: Look.px(30); height: width; radius: width / 2; color: Look.c.up; EasyText { anchors.centerIn: parent; text: how.index + 1; size: 14; strong: true; color: Look.c.accent } }
                    EasyText { width: parent.width - Look.px(42); wrapMode: Text.WordWrap; text: how.modelData; anchors.verticalCenter: parent.verticalCenter }
                }
            }
            EasyButton { objectName: "easypcs:turnon"; visible: !link.checked; kind: "main"; text: qsTr("Link my PCs"); onClicked: page.turn(true) }
            EasyButton { objectName: "easypcs:again"; visible: page.on; text: qsTr("Look again"); onClicked: LinkHub.live_find_now() }
        }

        // A shortcut key or a button box can mute everything at once.
        EasyCard {
            objectName: "easypcs:muted"
            visible: !page.demo && page.on && (LinkHub.live_send_muted || LinkHub.live_receive_muted)
            width: parent.width; border.width: 2; border.color: Look.c.bad
            EasyText { width: parent.width; wrapMode: Text.WordWrap; strong: true
                text: LinkHub.live_send_muted && LinkHub.live_receive_muted ? qsTr("Muted both ways: your PCs hear nothing from each other.")
                    : LinkHub.live_send_muted ? qsTr("What you send is muted: your other PCs hear nothing from this one.") : qsTr("Your other PCs are muted here.") }
            EasyButton { objectName: "easypcs:unmute"; icon: "sound"; text: qsTr("Unmute"); onClicked: { LinkHub.live_mute("send", "unmute"); LinkHub.live_mute("receive", "unmute") } }
        }

        // ---- One card for each PC. A count, not the list itself, so a
        // half-typed code or a slider being moved stays while it refreshes.
        Repeater {
            model: page.pcs.length
            EasyCard {
                id: card
                required property int index
                readonly property var p: page.pcs[index] || page.noPc
                readonly property bool asks: p.state === "showing" || p.state === "waiting"
                readonly property string pid: p.id
                property bool sure: false
                property real held: -1          // the slider's own place while it moves
                onPidChanged: { code.text = ""; sure = false; held = -1 }
                objectName: "easypc:" + p.name
                width: col.width
                Item {
                    width: parent.width; height: Math.max(Look.px(48), names.height)
                    EasyIcon { id: pic; name: "pcs"; size: 34; color: card.p.state === "paired" && card.p.here ? Look.c.accent : Look.c.dim; anchors.verticalCenter: parent.verticalCenter }
                    Column {
                        id: names
                        x: Look.px(50); width: parent.width - x; anchors.verticalCenter: parent.verticalCenter
                        EasyText { width: parent.width; elide: Text.ElideRight; text: card.p.name; size: 18; font.weight: Font.ExtraBold }
                        EasyText { objectName: "easypc:says"; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: page.says(card.p) }
                    }
                }
                EasyPcFiles { objectName: "easypc:filesin"; incoming: true; visible: some; peer: card.p; demo: page.demo; width: parent.width; dropOn: card }
                // Linking: a code, once.
                Row {
                    objectName: "easypc:code"
                    visible: card.p.state === "showing"; spacing: Look.px(6)
                    Accessible.role: Accessible.StaticText; Accessible.name: String(card.p.code).split("").join(" ")
                    Repeater {
                        model: String(card.p.code || "").split("")
                        Rectangle { id: digit; required property string modelData; width: Look.px(44); height: Look.px(56); radius: Look.px(12); color: Look.c.well
                            EasyText { anchors.centerIn: parent; text: digit.modelData; size: 26; strong: true } }
                    }
                }
                EasyButton { objectName: "easypc:stopcode"; visible: card.p.state === "showing"; text: qsTr("Not now"); onClicked: LinkHub.live_turn_down(card.p.id) }
                Flow {
                    visible: card.p.state === "waiting"; width: parent.width; spacing: Look.px(10)
                    EasyField { id: code; objectName: "easypc:typed"; width: Look.px(170); size: 20; maximumLength: 7; placeholderText: "123 456"; Accessible.name: qsTr("The code from the other PC")
                        inputMethodHints: Qt.ImhDigitsOnly; validator: RegularExpressionValidator { regularExpression: /[0-9 -]{0,7}/ }
                        onAccepted: go.clicked() }
                    EasyButton { id: go; objectName: "easypc:go"; height: code.height; kind: "main"; text: qsTr("Link them"); onClicked: { const six = code.text.replace(/[^0-9]/g, "").length === 6; LinkHub.live_enter_code(card.p.id, code.text); if (six) code.text = "" } }
                    EasyButton { objectName: "easypc:notnow"; height: code.height; text: qsTr("Not now"); onClicked: { LinkHub.live_turn_down(card.p.id); code.text = "" } }
                }
                EasyButton {
                    objectName: "easypc:link"
                    // Also for one that's saved but doesn't answer: it may have
                    // unlinked this PC.
                    visible: card.p.state === "found" || (card.p.state === "away" && card.p.way !== "off" && !card.p.offThere && !card.p.inAnotherHome)
                    kind: card.p.saved ? "plain" : "main"; text: card.p.saved ? qsTr("Link again") : qsTr("Link this PC")
                    onClicked: LinkHub.live_pair(card.p.id)
                }
                // Linked: the two switches.
                Rectangle { visible: card.p.saved && !card.asks; width: parent.width; height: 1; color: Look.c.line }
                Flow {
                    visible: card.p.saved && !card.asks; width: parent.width; spacing: Look.px(16)
                    EasySwitch { objectName: "easypc:send"; width: page.roomy ? Look.px(300) : parent.width; text: qsTr("Send my sound to it"); checked: page.sends(card.p)
                        onToggled: (v) => page.change(card.p, { way: page.wayOf(v, page.receives(card.p)) }) }
                    EasyDrop {
                        id: mix
                        objectName: "easypc:mix"
                        readonly property var codes: ["stream", "you", "voicechat"]
                        visible: page.sends(card.p); width: Math.min(parent.width, Look.px(300)); implicitHeight: Look.px(40)
                        Accessible.name: qsTr("What it gets")
                        model: [qsTr("What my stream hears"), qsTr("What I hear"), qsTr("What my friends hear")]
                        currentIndex: codes.indexOf(card.p.mix)
                        onActivated: (i) => { page.change(card.p, { mix: codes[i] }); currentIndex = Qt.binding(() => codes.indexOf(card.p.mix)) }
                    }
                }
                Flow {
                    visible: card.p.saved && !card.asks; width: parent.width; spacing: Look.px(16)
                    EasySwitch { objectName: "easypc:play"; width: page.roomy ? Look.px(300) : parent.width; text: qsTr("Play its sound here"); checked: page.plays(card.p)
                        onToggled: (v) => page.setPlays(card.p, v) }
                    Row {
                        visible: page.plays(card.p); width: page.roomy ? parent.width - Look.px(316) : parent.width; height: Look.px(40); spacing: Look.px(10)
                        EasySlider { objectName: "easypc:volume"; width: parent.width - Look.px(48); anchors.verticalCenter: parent.verticalCenter; says: qsTr("%1, volume").arg(card.p.name)
                            value: card.held >= 0 ? card.held : card.p.level
                            onMoved: (v) => { card.held = v; page.change(card.p, { level: v }); letGo.restart() } }
                        EasyText { anchors.verticalCenter: parent.verticalCenter; width: Look.px(38); horizontalAlignment: Text.AlignRight; strong: true; text: Math.round((card.held >= 0 ? card.held : card.p.level) * 100) }
                        Timer { id: letGo; interval: 900; onTriggered: card.held = -1 }
                    }
                }
                EasyText { objectName: "easypc:nohere"; visible: card.p.saved && page.receives(card.p) && !card.p.hear; width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: qsTr("Its sound comes in for apps like OBS only. That was picked in Advanced.") }
                EasyText { objectName: "easypc:onlysend"; visible: card.p.state === "paired" && card.p.here && page.sends(card.p) && card.p.theyPlay === false; width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: qsTr("It doesn't play your sound yet. On that PC, turn on “Play its sound here”, or in the Lantern Link app pick “Receives from it” or “Both” and check it isn't paused.") }
                Column {
                    visible: card.p.tooLoud === true; width: parent.width; spacing: Look.px(8)
                    EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.bad; strong: true; text: qsTr("Its sound got much too loud, so Lantern stopped it to protect your ears.") }
                    EasyButton { objectName: "easypc:again"; icon: "play"; text: qsTr("Play it again"); onClicked: LinkHub.live_play_again(card.p.id) }
                }
                // Pictures beside the sound.
                Rectangle { visible: film.visible && film.height > 0; width: parent.width; height: 1; color: Look.c.line }
                EasyPcVideo { id: film; objectName: "easypc:video"; peer: card.p; demo: page.demo; width: parent.width; onPretend: (w) => page.change(card.p, { video: w })
                    visible: card.p.saved && !card.asks && card.p.way !== "off" && !!card.p.video && (card.p.here || !!card.p.video.out) }
                Rectangle { visible: post.visible; width: parent.width; height: 1; color: Look.c.line }
                EasyPcFiles { id: post; objectName: "easypc:files"; visible: some && !card.asks; peer: card.p; demo: page.demo; width: parent.width; dropOn: card }
                Flow {
                    visible: card.p.saved && !card.asks; width: parent.width; spacing: Look.px(10)
                    EasyButton { objectName: "easypc:unlink"; visible: !card.sure; kind: "ghost"; text: qsTr("Unlink this PC"); onClicked: card.sure = true }
                    EasyText { visible: card.sure; height: Look.px(40); verticalAlignment: Text.AlignVCenter; text: qsTr("Unlink it? You'd need a new code to link it again.") }
                    EasyButton { objectName: "easypc:unlink:yes"; visible: card.sure; kind: "bad"; text: qsTr("Unlink"); onClicked: { card.sure = false; if (!page.demo) LinkHub.live_forget(card.p.id) } }
                    EasyButton { visible: card.sure; text: qsTr("Keep it"); onClicked: card.sure = false }
                }
            }
        }

        // What Lantern Link has to say (a wrong code, another version).
        EasyCard {
            objectName: "easypcs:note"
            visible: !page.demo && page.on && ((page.l.note || "") !== "" || page.l.otherVersion === true || (page.l.mixTrouble || "") !== "")
            width: parent.width
            EasyText { visible: (page.l.note || "") !== ""; width: parent.width; wrapMode: Text.WordWrap; text: page.l.note || "" }
            EasyButton { objectName: "easypcs:newcode"; visible: !!page.l.retry; kind: "main"; text: qsTr("New code"); onClicked: LinkHub.live_pair(page.l.retry) }
            EasyText { visible: page.l.otherVersion === true; width: parent.width; wrapMode: Text.WordWrap; text: qsTr("Another PC here has a different version of Lantern. Update Lantern on both PCs, then they can link.") }
            EasyText { visible: (page.l.mixTrouble || "") !== ""; width: parent.width; wrapMode: Text.WordWrap; text: SoundHub.enabled ? qsTr("Your sound can't be sent just yet. Lantern tries again in a moment.") : qsTr("To send your sound, Lantern has to look after it first. You can turn that on from the Sound page.") }
        }

        EasyCard {
            width: parent.width
            property bool naming: false
            id: me
            Flow {
                width: parent.width; spacing: Look.px(12)
                EasyFit { height: Look.px(44); verticalAlignment: Text.AlignVCenter; most: parent.width; elide: Text.ElideRight
                    text: me.naming ? qsTr("Your other PCs see this one as") : qsTr("Your other PCs see this one as “%1”").arg(page.myName) }
                EasyButton { objectName: "easypcs:rename"; visible: !me.naming && !page.demo; height: Look.px(44); text: qsTr("Change the name"); onClicked: { nameBox.text = page.pcName; me.naming = true; nameBox.forceActiveFocus() } }
                EasyField { id: nameBox; objectName: "easypcs:name"; visible: me.naming; maximumLength: 40; placeholderText: qsTr("Lantern PC"); Accessible.name: qsTr("This PC's name"); onAccepted: save.clicked() }
                EasyButton { id: save; objectName: "easypcs:save"; visible: me.naming; height: Look.px(44); kind: "main"; text: qsTr("Save")
                    onClicked: {
                        me.naming = false
                        // (The length limit can cut an emoji in half.)
                        let n = nameBox.text
                        if (/[\uD800-\uDBFF]$/.test(n)) n = n.slice(0, -1)
                        page.pcNamePicked(n.trim())
                    } }
            }
            Flow {
                width: parent.width; spacing: Look.px(12)
                EasyFit { height: Math.max(Look.px(40), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: qsTr("A PC in another home, or a friend's PC?") }
                EasyButton { objectName: "easypcs:more"; text: qsTr("Open it in Advanced"); onClicked: page.advanced() }
            }
        }
    }
}

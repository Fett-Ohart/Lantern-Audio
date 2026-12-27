// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Lantern Link between this PC and your other Lantern Audio PCs at home
// (link_live.rs): find them, pair with a code, then for each paired PC pick
// Send, Receive or Both and which mix to send. Paired PCs are remembered
// and connect again by themselves. Addresses stay hidden until Show.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Panel {
    id: home
    objectName: "linkhome"
    property bool lockSound: true
    signal lockSoundPicked(bool on)
    signal videoCardPicked(bool on)
    // The name other PCs at home see; empty means "Lantern PC". Never the
    // PC's own (host) name, since that can hold a person's name.
    property string pcName: ""
    signal pcNamePicked(string name)
    property bool renaming: false
    property bool askingNewKey: false
    signal tryDemo()
    readonly property var t: Theme.c
    readonly property var l: LinkHub.live_json ? JSON.parse(LinkHub.live_json) : ({ on: false })
    readonly property bool on: LinkHub.live_running && l.on === true
    readonly property var pcs: on && l.pcs ? l.pcs : []
    // Their ids, in the same order: what the cards are made from.
    ListModel { id: ids }
    onPcsChanged: syncIds()
    Component.onCompleted: syncIds()
    function syncIds() {
        for (var i = ids.count - 1; i >= 0; i--) if (!pcs.some((p) => p.id === ids.get(i).pid)) ids.remove(i)
        for (var j = 0; j < pcs.length; j++) {
            var at = -1
            for (var k = 0; k < ids.count; k++) if (ids.get(k).pid === pcs[j].id) { at = k; break }
            if (at < 0) ids.insert(j, { pid: pcs[j].id })
            else if (at !== j) ids.move(at, j, 1)
        }
    }
    // Which PC's address is showing (by id); hidden until Show.
    property string shownAddress: ""
    // This home's internet address shows only after Show.
    property bool showPublic: false
    readonly property bool awayOn: on && l.awayOn === true
    function routerText(st) {
        if (st === "open") return qsTr("Your router lets Lantern Link in while this is on. Give the other person this home's internet address, or type theirs below.")
        if (st === "refused") return qsTr("Your router didn't let Lantern Link in by itself (UPnP is off, or it said no). You can still type the other home's address below if their router lets Lantern Link in. Or open port ") + home.l.port + qsTr(" (UDP) to this PC in your router's settings.")
        if (st === "silent") return qsTr("No router answered. A VPN on this PC often causes that, since this PC can't reach your own router through it. Without a VPN, turn on UPnP in your router's settings, or open port ") + home.l.port + qsTr(" (UDP) to this PC there. Only one of the two homes has to let Lantern Link in: if theirs does, type their address below.")
        if (st === "taken") return qsTr("Another PC in this home already has Lantern Link's way in through the router. Turn \"Link with a PC in another home\" off on that PC, or link from that PC instead.")
        if (st === "shared") return qsTr("Your internet provider shares one internet address between many homes, so PCs outside can't reach this one. Type the other home's address below instead: their router has to let Lantern Link in.")
        return qsTr("Asking your router to let Lantern Link in…")
    }
    height: Math.max(260, body.y + body.height + 24)

    Timer { interval: 250; repeat: true; running: home.visible && LinkHub.live_running; onTriggered: LinkHub.live_refresh() }
    // The sound bars of the connected PCs.
    property var bars: ({})
    Timer { interval: 50; repeat: true; running: home.visible && LinkHub.live_running && home.pcs.some((p) => p.state === "paired" && p.here)
        onTriggered: { try { home.bars = JSON.parse(LinkHub.live_levels() || "{}") } catch (e) { home.bars = {} } } }

    function wayText(w) { return w === "send" ? qsTr("Send") : w === "receive" ? qsTr("Receive") : w === "both" ? qsTr("Both") : qsTr("Off") }
    function stateText(p) {
        if (p.saved && p.state !== "showing" && p.state !== "waiting") {
            if (p.way === "off") return qsTr("Not connected (Off)")
            if (p.offThere) return qsTr("Not connected (closed or switched off on that PC)")
        }
        if (p.silent) return qsTr("Lost contact, looking for it")
        if (p.state === "paired") return p.here ? (p.inAnotherHome ? qsTr("Paired over the internet and connected") : qsTr("Paired and connected")) : qsTr("Paired, not connected right now")
        if (p.state === "away") return qsTr("Paired, not connected right now")
        if (p.state === "showing") return qsTr("Type this code on that PC:")
        if (p.state === "waiting") return qsTr("Wants to pair: type the code it shows")
        return qsTr("Found, not paired")
    }
    function soundText(p) {
        if (p.saved && p.way === "off") return qsTr("No connection to this PC, and it doesn't come back by itself. It stays paired: press one of the others to connect again.")
        if (p.state !== "paired" || !p.here) return ""
        var parts = []
        // That PC only gets sound while it's set to Receive or Both there.
        if (p.way === "send" || p.way === "both") parts.push(qsTr("Sending ") + p.mixName + (p.theyPlay ? "" : qsTr(" once that PC is set to receive it and isn't paused")))
        if (p.way === "receive" || p.way === "both") parts.push(p.tooLoud ? qsTr("Its sound is stopped") : !p.playing ? qsTr("Ready to play its sound: nothing comes from it right now")
            : p.heard ? qsTr("You hear its sound where you listen to everything else") : p.hear ? qsTr("Its sound arrives, but there's nothing to play it on") : qsTr("Its sound arrives, only for apps like OBS"))
        return parts.join(". ") + (p.locked ? qsTr(". Locked.") : qsTr(". Not locked (both PCs at home with the switch off)."))
    }

    Txt { x: 20; y: 16; text: qsTr("Your PCs at home"); font.pixelSize: 16; font.weight: Font.Bold }
    Txt { id: homeDesc; objectName: "linkhomedesc"; x: 20; y: 42; width: parent.width - 40; wrapMode: Text.WordWrap; color: home.t.dim; font.pixelSize: 12
        text: qsTr("Link this PC with your other PCs that run Lantern Audio or the Lantern Link app, on your home network. Pair once with a code and they find each other by themselves after that. ")
            + qsTr("For each PC you pick whether this PC sends its sound, plays the sound that PC sends, or both. Sound you receive plays where you listen, and apps like OBS can record it as \"Lantern Link: from\" that PC.") }

    Column {
        id: body
        x: 20; y: homeDesc.y + homeDesc.height + 18; width: parent.width - 40; spacing: 12

        Row {
            spacing: 24
            Toggle {
                id: liveToggle
                objectName: "livetoggle"
                label: qsTr("Link with my PCs at home")
                help: qsTr("Lets this PC find your other PCs with Lantern Audio or the Lantern Link app on your home network, so you can pair them and share sound, your screen and files.")
                helpName: "livetoggle"
                // (Also on while it waits for its port, so it can be put off.)
                checked: home.on || LinkHub.home_wanted && LinkHub.live_port_taken
                onToggled: (v) => { LinkHub.home_wanted = v; if (v) LinkHub.live_start(); else LinkHub.live_stop() }
            }
            PillButton { objectName: "livefind"; visible: home.on; text: qsTr("Look again"); onClicked: LinkHub.live_find_now() }
        }

        // Mutes for every paired PC at once (shortcut keys can do these too).
        Row {
            visible: home.on || LinkHub.live_send_muted || LinkHub.live_receive_muted
            spacing: 8
            PillButton {
                objectName: "livemutesend"
                text: LinkHub.live_send_muted ? qsTr("Unmute what this PC sends") : qsTr("Mute what this PC sends")
                danger: LinkHub.live_send_muted
                onClicked: LinkHub.live_mute("send", "toggle")
            }
            PillButton {
                objectName: "livemutereceive"
                text: LinkHub.live_receive_muted ? qsTr("Unmute what this PC plays") : qsTr("Mute what this PC plays")
                danger: LinkHub.live_receive_muted
                onClicked: LinkHub.live_mute("receive", "toggle")
            }
            Info { name: "livemutes"; anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Mutes Link for all your paired PCs at once, and stays muted until you unmute it, even after Lantern Audio restarts. While muted, Link keeps running but sends or plays silence. When you unmute, the sound fades back in over a second. Shortcut keys can do this too: see Settings.") }
        }
        Txt {
            objectName: "livemuted"
            visible: LinkHub.live_send_muted || LinkHub.live_receive_muted
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.danger
            text: LinkHub.live_send_muted && LinkHub.live_receive_muted ? qsTr("Link is muted both ways: your other PCs get silence from this PC, and their sound plays as silence here.")
                : LinkHub.live_send_muted ? qsTr("Sending is muted: your other PCs get silence from this PC.")
                : qsTr("Playing is muted: sound from your other PCs plays as silence here.")
        }

        // The name other PCs see, and a way to change it.
        Row {
            spacing: 10
            Txt { anchors.verticalCenter: parent.verticalCenter; color: home.t.dim; font.pixelSize: 12; text: qsTr("Other PCs see this PC as:") }
            Txt { objectName: "livethispc"; visible: !home.renaming; anchors.verticalCenter: parent.verticalCenter; font.pixelSize: 13; font.weight: Font.DemiBold
                text: home.on && home.l.me ? home.l.me.name : (home.pcName !== "" ? home.pcName : LinkHub.pc_name()) }
            Txt { visible: !home.renaming && home.on; anchors.verticalCenter: parent.verticalCenter; color: home.t.faint; font.pixelSize: 12; text: home.on && home.l.me ? home.l.me.short : "" }
            PillButton { objectName: "liverename"; visible: !home.renaming; text: qsTr("Rename")
                onClicked: { nameField.text = home.pcName; home.renaming = true; nameField.forceActiveFocus() } }
            TextField {
                id: nameField
                objectName: "livenamefield"
                visible: home.renaming
                width: 260; height: 36; maximumLength: 40
                placeholderText: qsTr("Lantern PC"); placeholderTextColor: home.t.faint
                font.pixelSize: 14; font.family: Theme.font; color: home.t.text; selectByMouse: true
                background: Rectangle { radius: 8; color: home.t.panel; border.color: nameField.activeFocus ? home.t.accent : home.t.border }
                onAccepted: nameSave.clicked()
            }
            PillButton { id: nameSave; objectName: "livenamesave"; visible: home.renaming; text: qsTr("Save"); primary: true
                onClicked: {
                    home.renaming = false
                    // The length limit counts UTF-16 units, so it can cut an
                    // emoji in half: drop the half that's left.
                    var n = nameField.text
                    if (/[\uD800-\uDBFF]$/.test(n)) n = n.slice(0, -1)
                    home.pcNamePicked(n.trim())
                } }
            PillButton { objectName: "livenamecancel"; visible: home.renaming; text: qsTr("Cancel"); onClicked: home.renaming = false }
        }
        Txt {
            objectName: "livenamenote"
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.faint
            text: qsTr("Lantern Audio never sends your computer's own name. Other PCs at home see the name above, so they can tell your PCs apart. Leave it empty for \"Lantern PC\".")
        }

        Txt {
            objectName: "liveerror"
            visible: LinkHub.live_error !== ""
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.danger
            text: LinkHub.live_error
        }
        // The key file is damaged: a new key is the way out, and it always
        // asks first, because every pairing goes with the old one.
        Row {
            visible: !home.on && LinkHub.live_key_damaged && !home.askingNewKey
            spacing: 10
            PillButton { objectName: "livenewkey"; text: qsTr("Make a new key"); onClicked: { home.askingNewKey = true; Qt.callLater(newKeyNo.forceActiveFocus) } }
            Info { name: "livenewkey"; anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Each PC has its own secret key, made the first time Lantern Link starts. Your other PCs know this PC by it, and it locks the sound between you.") }
        }
        Column {
            objectName: "livenewkeyask"
            visible: !home.on && LinkHub.live_key_damaged && home.askingNewKey
            width: parent.width; spacing: 10
            Txt { width: parent.width; wrapMode: Text.WordWrap; color: home.t.text
                text: qsTr("Your paired PCs won't know this PC any more. The list here is cleared, and you pair each one again with a six-digit code. On those PCs, remove the old entry for this PC.") }
            Row {
                spacing: 10
                PillButton { objectName: "livenewkeyyes"; text: qsTr("Make a new key"); primary: true
                    onClicked: { home.askingNewKey = false; if (LinkHub.live_new_key()) { LinkHub.home_wanted = true; LinkHub.live_start() } } }
                PillButton { id: newKeyNo; objectName: "livenewkeyno"; text: qsTr("Not now"); onClicked: home.askingNewKey = false }
            }
        }
        ReportBox { visible: !home.on && LinkHub.live_error !== "" && LinkHub.net_report !== ""; report: LinkHub.net_report }

        Txt {
            objectName: "liveoff"
            visible: !home.on
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.faint
            text: qsTr("While this is off, this PC doesn't look for other PCs and nothing is sent or received. While it's on, this PC tells other PCs at home the name above, so they can find it.")
        }

        Txt {
            objectName: "livenone"
            visible: home.on && home.pcs.length === 0
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 13
            text: qsTr("Looking for your other PCs. On the other PC, turn on \"Link with my PCs at home\" in Lantern Audio, or open the Lantern Link app. Both PCs need to be on the same home network.")
        }

        // By id, not the list itself: each card stays its own PC's while the
        // list refreshes, grows or changes its order, so a half-typed code or
        // a screen being picked isn't lost and never ends up at another PC.
        Repeater {
            model: ids
            Panel {
                id: card
                required property string pid
                readonly property var p: home.pcs.find((p) => p.id === pid) || ({ id: pid, name: "", short: "", state: "found", code: "", here: false, saved: false, way: "send", mix: "stream", mixName: "", address: "", locked: true, playing: false, theyPlay: false })
                objectName: "livepc:" + p.name
                readonly property bool barsShown: p.state === "paired" && p.here && p.way !== "off"
                inset: true
                width: body.width
                height: cardCol.y + cardCol.height + 14
                Icon { x: 16; y: 16; name: "stream"; width: 24; height: 24; color: card.p.state === "paired" && card.p.here ? home.t.accent : home.t.dim }
                Column {
                    objectName: "livebars:" + card.p.name
                    visible: card.barsShown
                    x: card.width - width - 18; y: 22; spacing: 5
                    readonly property var now: home.bars[card.p.id] || [0, 0]
                    Repeater {
                        model: 2
                        Rectangle {
                            id: bar
                            required property int index
                            width: 190; height: 6; radius: 3; color: home.t.track
                            Rectangle { width: parent.width * Math.max(0, Math.min(1, bar.parent.now[bar.index])); height: 6; radius: 3; color: home.t.accent }
                        }
                    }
                }
                Column {
                    id: cardCol
                    x: 52; y: 14; width: card.width - 68; spacing: 8
                    Row {
                        spacing: 10
                        Txt { text: card.p.name; font.weight: Font.DemiBold; elide: Text.ElideRight; width: Math.min(implicitWidth, 360, card.barsShown ? Math.max(80, cardCol.width - 236 - shortId.width - stateLine.width - (delayLine.visible ? delayLine.width + 10 : 0)) : 360) }
                        Txt { id: shortId; text: card.p.short; color: home.t.faint; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter }
                        Txt { id: stateLine; objectName: "livestate:" + card.p.name; text: home.stateText(card.p); color: home.t.dim; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter }
                        Txt { id: delayLine; objectName: "livedelay:" + card.p.name; visible: card.p.state === "paired" && card.p.here && card.p.delayMs > 0; text: qsTr("%1 ms delay").arg(Math.round(card.p.delayMs)); color: home.t.dim; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter }
                        Txt { objectName: "livecode:" + card.p.name; visible: card.p.state === "showing"; text: card.p.code; font.pixelSize: 20; font.letterSpacing: 3; font.weight: Font.Bold; color: home.t.accent; anchors.verticalCenter: parent.verticalCenter }
                    }
                    LinkFilesPart { objectName: "livefilesin:" + card.p.name; incoming: true; visible: some; peer: card.p; roomW: cardCol.width; dropOn: card }
                    // Saved here, but its saved key doesn't connect: it's off,
                    // or it removed this PC while this one was off.
                    Txt {
                        objectName: "liveawayhint:" + card.p.name
                        visible: card.p.state === "away" && card.p.way !== "off" && !card.p.offThere
                        width: cardCol.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.dim
                        text: card.p.inAnotherHome && !home.awayOn
                            ? qsTr("This PC is in another home. Turn on \"Link with a PC in another home\" below to connect to it.")
                            : qsTr("If it's on, this PC may be switched off or removed there. To pair again, press Pair.")
                    }
                    // Not paired yet
                    PillButton {
                        objectName: "livepair:" + card.p.name
                        // Also on a saved PC that isn't connected: if it's on,
                        // it may have removed this PC while this one was off.
                        visible: card.p.state === "found" || (card.p.state === "away" && card.p.way !== "off" && !card.p.offThere && (!card.p.inAnotherHome || home.awayOn))
                        text: qsTr("Pair"); primary: true
                        onClicked: LinkHub.live_pair(card.p.id)
                    }
                    PillButton { objectName: "livestopcode:" + card.p.name; visible: card.p.state === "showing"; text: qsTr("Not now")
                        onClicked: LinkHub.live_turn_down(card.p.id) }
                    Row {
                        visible: card.p.state === "waiting"
                        spacing: 8
                        TextField {
                            id: code
                            objectName: "livecodefield:" + card.p.name
                            width: 150; height: 36
                            maximumLength: 7
                            placeholderText: "123 456"
                            placeholderTextColor: home.t.faint
                            inputMethodHints: Qt.ImhDigitsOnly
                            // Digits only (a space or dash between them is fine).
                            validator: RegularExpressionValidator { regularExpression: /[0-9 -]{0,7}/ }
                            font.pixelSize: 16; font.family: Theme.font; font.letterSpacing: 2
                            color: home.t.text
                            selectByMouse: true
                            background: Rectangle { radius: 8; color: home.t.panel; border.color: code.activeFocus ? home.t.accent : home.t.border }
                            onAccepted: typed.clicked()
                        }
                        PillButton { id: typed; objectName: "livetyped:" + card.p.name; text: qsTr("Pair"); primary: true
                            onClicked: { const six = code.text.replace(/[^0-9]/g, "").length === 6; LinkHub.live_enter_code(card.p.id, code.text); if (six) code.text = "" } }
                        PillButton { objectName: "livenotnow:" + card.p.name; text: qsTr("Not now")
                            onClicked: { LinkHub.live_turn_down(card.p.id); code.text = "" } }
                    }
                    // Paired: which way, and which mix
                    Row {
                        visible: card.p.saved
                        spacing: 8
                        Txt { text: qsTr("This PC:"); color: home.t.dim; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter; width: 80 }
                        Repeater {
                            model: [["send", qsTr("Sends to it")], ["receive", qsTr("Receives from it")], ["both", qsTr("Both")], ["off", qsTr("Off")]]
                            PillButton {
                                required property var modelData
                                objectName: "liveway:" + card.p.name + ":" + modelData[0]
                                text: modelData[1]
                                primary: card.p.way === modelData[0]
                                onClicked: LinkHub.live_set_way(card.p.id, modelData[0])
                            }
                        }
                        Info { name: "liveway"; anchors.verticalCenter: parent.verticalCenter
                            text: qsTr("Pick whether this PC sends its sound to the other PC, plays sound from it, or both. Off ends the connection to that PC until you press one of the others; it stays paired.") }
                    }
                    Row {
                        visible: card.p.saved && (card.p.way === "send" || card.p.way === "both")
                        spacing: 8
                        Txt { text: qsTr("Send:"); color: home.t.dim; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter; width: 80 }
                        Repeater {
                            model: [["stream", qsTr("Stream mix")], ["you", qsTr("Your mix")], ["voicechat", qsTr("Voice chat mic")]]
                            PillButton {
                                required property var modelData
                                objectName: "livemix:" + card.p.name + ":" + modelData[0]
                                text: modelData[1]
                                primary: card.p.mix === modelData[0]
                                onClicked: LinkHub.live_set_mix(card.p.id, modelData[0])
                            }
                        }
                        Info { name: "livemix"; anchors.verticalCenter: parent.verticalCenter
                            text: qsTr("Stream mix is what your stream hears. Your mix is what you hear in your headphones. Voice chat mic is what your voice chat app hears.") }
                    }
                    // Its sound, here: heard or not, and how loud.
                    Row {
                        id: hearRow
                        visible: card.p.saved && (card.p.way === "receive" || card.p.way === "both")
                        spacing: 8
                        // The slider's own place while it's being moved.
                        property real mine: -1
                        Txt { text: qsTr("Play it:"); color: home.t.dim; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter; width: 80 }
                        Repeater {
                            model: [[true, qsTr("Where you listen")], [false, qsTr("Only for OBS and other apps")]]
                            PillButton {
                                required property var modelData
                                objectName: "livehear:" + card.p.name + ":" + modelData[0]
                                text: modelData[1]
                                primary: card.p.hear === modelData[0]
                                onClicked: LinkHub.live_set_hear(card.p.id, modelData[0], card.p.level)
                            }
                        }
                        Slider {
                            id: hearBar
                            objectName: "livelevel:" + card.p.name
                            visible: card.p.hear
                            width: 160; height: 30; from: 0; to: 1; anchors.verticalCenter: parent.verticalCenter
                            value: hearRow.mine >= 0 ? hearRow.mine : card.p.level
                            hoverEnabled: true
                            onMoved: { hearRow.mine = value; LinkHub.live_set_hear(card.p.id, true, value) }
                            onPressedChanged: if (!pressed) hearRow.mine = -1
                            Accessible.name: qsTr("How loud %1 plays").arg(card.p.name)
                            background: Rectangle { x: hearBar.leftPadding; y: hearBar.topPadding + hearBar.availableHeight / 2 - 2; width: hearBar.availableWidth; height: 4; radius: 2; color: home.t.track
                                border.color: hearBar.visualFocus ? home.t.accent : home.t.border; border.width: hearBar.visualFocus ? 2 : 1
                                Rectangle { width: hearBar.visualPosition * parent.width; height: 4; radius: 2; color: home.t.accent } }
                            handle: Rectangle { x: hearBar.leftPadding + hearBar.visualPosition * (hearBar.availableWidth - 14); y: hearBar.topPadding + hearBar.availableHeight / 2 - 7
                                width: 14; height: 14; radius: 7; color: home.t.cap; border.color: home.t.border }
                        }
                        Txt { visible: card.p.hear; width: 38; text: Math.round(hearBar.value * 100) + "%"; font.pixelSize: 12; color: home.t.dim; anchors.verticalCenter: parent.verticalCenter }
                        Info { name: "livehear"; anchors.verticalCenter: parent.verticalCenter
                            text: qsTr("Its sound plays in your headphones or speakers, together with Your mix, and Main Out's slider turns both up or down. It's never part of what this PC sends. Apps like OBS can record it either way: pick \"Lantern Link: from\" that PC as a mic there.") }
                    }
                    PillButton {
                        objectName: "liveagain:" + card.p.name
                        visible: card.p.tooLoud === true
                        text: qsTr("Play again"); primary: true
                        onClicked: LinkHub.live_play_again(card.p.id)
                    }
                    Txt {
                        objectName: "livesound:" + card.p.name
                        visible: text !== ""
                        width: cardCol.width; wrapMode: Text.WordWrap; font.pixelSize: 12
                        text: home.soundText(card.p)
                    }
                    LinkVideoPart { objectName: "livevideo:" + card.p.name; visible: card.p.saved && card.p.way !== "off" && (card.p.here || !!(card.p.video && card.p.video.out)); peer: card.p; roomW: cardCol.width }
                    LinkFilesPart { objectName: "livefiles:" + card.p.name; visible: some; peer: card.p; roomW: cardCol.width; dropOn: card }
                    Row {
                        spacing: 8
                        PillButton {
                            objectName: "liveshow:" + card.p.name
                            text: home.shownAddress === card.p.id ? qsTr("Hide address") : qsTr("Show address")
                            onClicked: home.shownAddress = home.shownAddress === card.p.id ? "" : card.p.id
                        }
                        Txt {
                            objectName: "liveaddress:" + card.p.name
                            visible: home.shownAddress === card.p.id
                            anchors.verticalCenter: parent.verticalCenter
                            font.pixelSize: 12; color: home.t.dim
                            text: card.p.address
                        }
                        PillButton {
                            objectName: "liveforget:" + card.p.name
                            visible: card.p.saved && !askRemove.visible
                            text: qsTr("Remove")
                            onClicked: { askRemove.visible = true; keepIt.forceActiveFocus() }
                        }
                    }
                    Column {
                        id: askRemove
                        objectName: "liveforgetask:" + card.p.name
                        visible: false; spacing: 10; width: cardCol.width
                        Txt { width: parent.width; wrapMode: Text.WordWrap; text: qsTr("Remove %1? You'd need a new code to pair again.").arg(card.p.name) }
                        Row {
                            spacing: 8
                            PillButton { objectName: "liveforgetyes:" + card.p.name; text: qsTr("Remove"); primary: true; onClicked: { askRemove.visible = false; LinkHub.live_forget(card.p.id) } }
                            PillButton { id: keepIt; objectName: "liveforgetno:" + card.p.name; text: qsTr("Keep it"); onClicked: askRemove.visible = false }
                        }
                    }
                }
            }
        }

        Txt {
            objectName: "livenote"
            visible: home.on && home.l.note !== ""
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
            text: home.on ? home.l.note : ""
        }
        // After a wrong code: a new one is one press away.
        PillButton {
            objectName: "livenewcode"
            visible: home.on && !!home.l.retry
            text: qsTr("New code"); primary: true
            onClicked: LinkHub.live_pair(home.l.retry)
        }
        ReportBox { visible: home.on && home.l.report !== ""; report: home.on ? home.l.report : "" }
        Txt {
            objectName: "liveotherversion"
            visible: home.on && home.l.otherVersion === true
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.danger
            text: qsTr("Another PC at home runs a different version of Lantern Link, so this PC can't link with it. Update Lantern Audio or the Lantern Link app on both PCs to the newest version.")
        }
        Txt {
            objectName: "livemixtrouble"
            visible: home.on && home.l.mixTrouble !== ""
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.danger
            text: !home.on ? ""
                : qsTr("Link couldn't read the ") + home.l.mixTrouble + ". "
                    + (!SoundHub.enabled ? qsTr("In Settings, turn on \"Add Lantern Audio's channels to my sound settings\", then try again.")
                    : SoundHub.state === "restart" ? qsTr("Restart your computer's sound in Settings so Link can read it.")
                    : qsTr("Link will try again in a moment."))
        }

        // A PC in another home, over the internet.
        Column {
            objectName: "liveawaysection"
            visible: home.on
            width: parent.width; spacing: 10
            Toggle {
                objectName: "liveaway"
                label: qsTr("Link with a PC in another home")
                help: qsTr("Lets this PC link with a PC somewhere else (a friend's, or your own in another home) over the internet. While it's on, Lantern Audio asks your router to let Lantern Link in. Over the internet the sound is always locked.")
                helpName: "liveaway"
                checked: home.awayOn
                onToggled: (v) => { home.showPublic = false; LinkHub.live_set_away(v) }
            }
            Txt {
                objectName: "liveawayoff"
                visible: !home.awayOn
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.faint
                text: qsTr("While this is off, nothing from the internet is read and your router isn't asked to let anything in. PCs you paired over the internet stay in your list for when it's on.")
            }
            Txt {
                objectName: "liverouter"
                visible: home.awayOn
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
                color: home.awayOn && (home.l.routerState === "refused" || home.l.routerState === "silent" || home.l.routerState === "taken" || home.l.routerState === "shared") ? home.t.dim : home.t.text
                text: home.awayOn ? home.routerText(home.l.routerState) : ""
            }
            Row {
                visible: home.awayOn && home.l.publicAddress !== ""
                spacing: 10
                Txt { anchors.verticalCenter: parent.verticalCenter; color: home.t.dim; font.pixelSize: 12; text: qsTr("This home's internet address:") }
                PillButton { objectName: "livepublicshow"; text: home.showPublic ? qsTr("Hide") : qsTr("Show"); onClicked: home.showPublic = !home.showPublic }
                Txt { objectName: "livepublic"; visible: home.showPublic; anchors.verticalCenter: parent.verticalCenter; font.pixelSize: 13; font.weight: Font.DemiBold
                    text: home.awayOn ? home.l.publicAddress : "" }
                Info { name: "livepublic"; anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Only give this to people you want to link with. It tells them roughly where you are, like any internet address.") }
            }
            Row {
                visible: home.awayOn
                spacing: 8
                TextField {
                    id: awayAddr
                    objectName: "liveawayaddress"
                    width: 280; height: 36; maximumLength: 255
                    placeholderText: qsTr("Their internet address, like 203.0.113.7")
                    placeholderTextColor: home.t.faint
                    font.pixelSize: 14; font.family: Theme.font; color: home.t.text; selectByMouse: true
                    enabled: !home.l.reaching
                    background: Rectangle { radius: 8; color: home.t.panel; border.color: awayAddr.activeFocus ? home.t.accent : home.t.border }
                    onAccepted: awayGo.clicked()
                }
                PillButton { id: awayGo; objectName: "liveawayconnect"; visible: !home.l.reaching; text: qsTr("Connect"); primary: true
                    onClicked: LinkHub.live_connect_to(awayAddr.text) }
                PillButton { objectName: "liveawaystop"; visible: home.awayOn && home.l.reaching === true; text: qsTr("Stop")
                    onClicked: LinkHub.live_stop_reaching() }
                Info { name: "liveawayaddress"; anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Ask the other person for the internet address their Lantern Link or Lantern Audio shows. Once their PC answers, this PC shows a code for them to type.") }
            }
            Txt {
                objectName: "liveawayreaching"
                visible: home.awayOn && home.l.reaching === true
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.dim
                text: qsTr("Reaching that PC…")
            }
            Txt {
                objectName: "liveawayerror"
                visible: home.awayOn && home.l.reachError !== ""
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.danger
                text: home.awayOn ? home.l.reachError : ""
            }
        }

        Toggle {
            objectName: "livelocksound"
            label: qsTr("Lock the sound (recommended)")
            help: qsTr("Scrambles the sound so only the PC you paired with can hear it. Keep this on.")
            helpName: "livelocksound"
            checked: home.lockSound
            onToggled: (v) => home.lockSoundPicked(v)
        }
        Txt {
            objectName: "livelocknote"
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
            color: home.lockSound ? home.t.faint : home.t.dim
            text: home.lockSound
                ? qsTr("Only the PCs you paired with can hear the sound. Pairing and the keys are always locked.")
                : qsTr("Over the internet the sound is always locked. At home, locking the sound is an extra safety step we recommend, so we suggest leaving it on. With it off, the sound goes across unlocked only while both PCs are on your home network and both have this switch off. Pairing and the keys always stay locked.")
        }
        LinkFilesFolder { width: parent.width }
        // Only where a card that can do it was found.
        Toggle {
            objectName: "livevideocard"
            visible: home.on && home.l.videoCardThere === true
            label: qsTr("Use the graphics card for video (Experimental)")
            help: qsTr("Newer graphics cards can make AV1 video, which looks better at the same speed and leaves the processor free for games. Lantern Audio tests the card for a moment first and uses the processor when the test fails or the other PC can't show AV1. It's new and hasn't been tried on many cards, so turn it off if the video looks wrong.")
            helpName: "livevideocard"
            checked: home.on && home.l.videoCard === true
            onToggled: (v) => home.videoCardPicked(v)
        }
        Txt {
            objectName: "livevideocardnote"
            visible: home.on && !!home.l.videoCardNote
            width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: home.t.danger
            text: home.on ? home.l.videoCardNote || "" : ""
        }
        Row {
            spacing: 12
            Txt { anchors.verticalCenter: parent.verticalCenter; color: home.t.faint; font.pixelSize: 12
                text: qsTr("Want to see how it works with pretend PCs first?") }
            PillButton { objectName: "linktrydemo"; text: qsTr("Try demo mode"); onClicked: home.tryDemo() }
        }
    }
}

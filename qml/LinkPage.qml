// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Link page: Lantern Link, our own way to send sound to another of your
// PCs (for example a streaming PC). Pair the PCs with a code, pick which
// mixes go across, and see that the sound arrives.
//
// For the foundation it runs between pretend copies on this PC (demo mode):
// real packets, real pairing steps, every block checked. Real PCs come later.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    // Lantern Link's home-network switch (saved in the settings).
    property bool lockSound: true
    signal tryDemo()
    signal lockSoundPicked(bool on)
    signal videoCardPicked(bool on)
    property string pcName: ""
    signal pcNamePicked(string name)
    onLockSoundChanged: LinkHub.net_set_lock_sound(lockSound)
    readonly property var t: Theme.c
    readonly property var s: LinkHub.state_json ? JSON.parse(LinkHub.state_json) : ({ running: false })
    readonly property bool on: LinkHub.running && s.running === true
    readonly property string other: on ? s.other.state : "none"
    readonly property string otherSide: on ? s.other.otherSide : "none"
    readonly property bool paired: other === "paired" && otherSide === "paired"
    readonly property var n: LinkHub.net_json ? JSON.parse(LinkHub.net_json) : ({ on: false })
    readonly property bool netOn: LinkHub.net_running && n.on === true
    // The test panel shows the other PC's address only after "Show address".
    property bool netAddressShown: false
    // This home's own internet address stays hidden the same way: it's the
    // most private address on the page, and the page may be on a stream.
    property bool netOwnShown: false
    onNetOnChanged: if (!netOn) { netAddressShown = false; netOwnShown = false }
    contentWidth: Math.max(width, page.demo ? 1180 : 824); contentHeight: Math.max(height, page.demo ? netPanel.y + netPanel.height + 150 : homePanel.y + homePanel.height + 120)
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.horizontal: ScrollBar { objectName: "linkpage:hscroll"; policy: page.contentWidth > page.width ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    // The pretend copies run while demo mode is on.
    function sync() {
        if (demo && !LinkHub.running) LinkHub.start_demo()
        else if (!demo && LinkHub.running) LinkHub.stop_demo()
        // The test listener only runs in demo mode, and stops when demo mode does.
        if (!demo && LinkHub.net_running) LinkHub.net_stop()
        // Real Link with PCs at home doesn't run in demo mode.
        if (demo && LinkHub.live_running) LinkHub.live_stop()
    }
    onDemoChanged: sync()
    Component.onCompleted: { LinkHub.net_set_lock_sound(lockSound); sync() }
    Timer { interval: 200; repeat: true; running: page.visible && LinkHub.running; onTriggered: LinkHub.refresh() }
    Timer { interval: 250; repeat: true; running: page.visible && LinkHub.net_running; onTriggered: LinkHub.net_refresh() }

    function pct(x) { return Math.round(x) }
    function stateText(st) {
        return st === "paired" ? qsTr("Paired") : st === "waiting" ? qsTr("Wants to pair: type its code below")
             : st === "showing" ? qsTr("Showing a code") : st === "found" ? qsTr("Found, not paired") : qsTr("Not found yet")
    }

    Txt { x: 24; y: 14; text: qsTr("Other PCs"); font.pixelSize: 26; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
    Txt { x: 24; y: 50; font.pixelSize: 14; width: page.contentWidth - 48; wrapMode: Text.WordWrap; color: page.t.dim
        text: qsTr("Share sound, your screen and files with your other PCs. This is Lantern Link: only PCs you pair with a code can send or receive.") }

    // ---- This PC and the other PC -----------------------------------------
    Panel {
        id: pcs
        visible: page.demo
        x: 24; y: 92; width: 740; height: 420

        Txt { x: 20; y: 16; text: qsTr("Your PCs"); font.pixelSize: 16; font.weight: Font.Bold }
        Row {
            x: 20; y: 50; spacing: 16
            // This PC
            Panel {
                inset: true; width: 340; height: 150
                Icon { x: 16; y: 16; name: "device"; width: 26; height: 26; color: page.t.accent }
                Txt { x: 52; y: 16; text: qsTr("This PC"); font.weight: Font.DemiBold }
                Txt { objectName: "linkthispc"; x: 52; y: 36; width: 270; elide: Text.ElideRight; color: page.t.dim; font.pixelSize: 12
                    text: page.on ? page.s.thisPc.name + "  ·  " + page.s.thisPc.id : LinkHub.pc_name() }
                Txt { x: 16; y: 72; text: qsTr("Type the other PC's code here"); color: page.t.dim; font.pixelSize: 12; visible: page.other === "waiting" }
                Row {
                    x: 16; y: 92; spacing: 8; visible: page.other === "waiting"
                    TextField {
                        id: codeField
                        objectName: "linkcodefield"
                        width: 150; height: 36
                        maximumLength: 7
                        placeholderText: "123 456"
                        placeholderTextColor: page.t.faint
                        inputMethodHints: Qt.ImhDigitsOnly
                        // Digits only (a space or dash between them is fine).
                        validator: RegularExpressionValidator { regularExpression: /[0-9 -]{0,7}/ }
                        font.pixelSize: 16; font.family: Theme.font; font.letterSpacing: 2
                        color: page.t.text
                        selectByMouse: true
                        background: Rectangle { radius: 8; color: page.t.panel; border.color: codeField.activeFocus ? page.t.accent : page.t.border }
                        onAccepted: pairBtn.clicked()
                    }
                    PillButton { id: pairBtn; objectName: "linkpair"; text: qsTr("Pair"); primary: true
                        onClicked: { LinkHub.enter_code(codeField.text); codeField.text = "" } }
                }
                Txt { visible: page.paired; x: 16; y: 66; width: 310; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim
                    text: qsTr("Paired with ") + (page.on ? page.s.other.name : "") + qsTr(". Sound goes only to PCs you pair.") }
                PillButton { objectName: "linkforget"; visible: page.paired; x: 16; y: 104; text: qsTr("Unpair"); onClicked: LinkHub.forget() }
            }
            // The other PC (pretend)
            Panel {
                inset: true; width: 340; height: 150
                opacity: page.on ? 1 : 0.5
                Icon { x: 16; y: 16; name: "stream"; width: 26; height: 26; color: page.paired ? page.t.accent : page.t.dim }
                Txt { x: 52; y: 16; width: 270; elide: Text.ElideRight; font.weight: Font.DemiBold
                    text: page.on ? page.s.other.name : "Streaming PC" }
                Txt { objectName: "linkstate"; x: 52; y: 36; width: 270; elide: Text.ElideRight; color: page.paired ? page.t.accent : page.t.dim; font.pixelSize: 12
                    text: page.on ? page.stateText(page.other) : qsTr("Not found yet") }
                // The code the other PC shows, as it would on its own screen.
                Column {
                    x: 16; y: 66; spacing: 2; visible: page.on && page.s.other.code !== ""
                    Txt { text: qsTr("Its screen shows"); color: page.t.dim; font.pixelSize: 12 }
                    Txt { objectName: "linkcode"; text: page.on ? page.s.other.code.substring(0, 3) + " " + page.s.other.code.substring(3) : ""
                        font.pixelSize: 30; font.weight: Font.Bold; font.letterSpacing: 4; color: page.t.accent }
                }
                PillButton {
                    objectName: "linkask"; x: 16; y: 100
                    visible: page.on && !page.paired && page.s.other.code === ""
                    text: page.other === "found" ? qsTr("Press Pair on that PC") : qsTr("Press Pair again")
                    onClicked: LinkHub.other_asks_to_pair()
                }
            }
        }
        Txt {
            objectName: "linknote"
            x: 20; y: 214; width: 700; wrapMode: Text.WordWrap; color: page.t.danger; font.pixelSize: 12
            text: page.on ? page.s.note : LinkHub.last_error
            visible: text !== ""
        }

        // Sound both ways
        Row {
            x: 20; y: 244; spacing: 12
            Toggle {
                objectName: "linksend"
                label: qsTr("Send demo sound both ways")
                help: qsTr("Demo mode only: plays pretend sound between two pretend PCs on this computer, so you can see how Lantern Link works.")
                helpName: "linksend"
                checked: page.on && page.s.sending
                opacity: page.paired ? 1 : 0.4
                onToggled: (v) => { if (page.paired) LinkHub.set_sending(v) }
            }
        }
        Row {
            x: 20; y: 282; spacing: 16
            Repeater {
                model: [["toOther", qsTr("This PC to the other PC")], ["fromOther", qsTr("The other PC to this PC")]]
                Panel {
                    id: dirPanel
                    required property var modelData
                    readonly property var d: page.on ? page.s[modelData[0]] : null
                    objectName: "link:" + modelData[0]
                    inset: true; width: 340; height: 120
                    Txt { x: 14; y: 10; text: dirPanel.modelData[1]; font.weight: Font.DemiBold; font.pixelSize: 12 }
                    Row {
                        x: 14; y: 34; spacing: 4; height: 72
                        Meter { height: 72; width: 6; level: dirPanel.d ? dirPanel.d.heard.peakL * 2 : 0 }
                        Meter { height: 72; width: 6; level: dirPanel.d ? dirPanel.d.heard.peakR * 2 : 0 }
                    }
                    Grid {
                        x: 46; y: 34; columns: 2; columnSpacing: 14; rowSpacing: 3
                        Txt { text: qsTr("Arrived exactly"); color: page.t.dim; font.pixelSize: 12 }
                        Txt { objectName: "linkexact:" + dirPanel.modelData[0]; text: dirPanel.d ? dirPanel.d.heard.exact : 0; font.pixelSize: 12 }
                        Txt { text: qsTr("Changed on the way"); color: page.t.dim; font.pixelSize: 12 }
                        Txt { text: dirPanel.d ? dirPanel.d.heard.changed : 0; font.pixelSize: 12; color: dirPanel.d && dirPanel.d.heard.changed > 0 ? page.t.danger : page.t.text }
                        Txt { text: qsTr("Lost"); color: page.t.dim; font.pixelSize: 12 }
                        Txt { text: dirPanel.d ? dirPanel.d.stats.lost : 0; font.pixelSize: 12; color: dirPanel.d && dirPanel.d.stats.lost > 0 ? page.t.danger : page.t.text }
                        Txt { text: qsTr("Delay"); color: page.t.dim; font.pixelSize: 12 }
                        Txt { objectName: "linkdelay:" + dirPanel.modelData[0]; font.pixelSize: 12
                            text: dirPanel.d && dirPanel.d.stats.played > 0 ? dirPanel.d.stats.delayAvg.toFixed(1) + qsTr(" ms (worst ") + dirPanel.d.stats.delayMax.toFixed(1) + ")" : "–" }
                    }
                }
            }
        }
    }

    // ---- What to send ------------------------------------------------------
    Panel {
        objectName: "linksends"
        visible: page.demo
        x: 780; y: 92; width: 376; height: 270
        Txt { x: 20; y: 16; text: qsTr("What to send"); font.pixelSize: 16; font.weight: Font.Bold }
        Txt { x: 20; y: 42; width: 336; wrapMode: Text.WordWrap; color: page.t.dim; font.pixelSize: 12
            text: qsTr("Each mix you tick shows up on the paired PC as its own sound device.") }
        Column {
            x: 20; y: 84; spacing: 12
            Repeater {
                model: MixState.routes
                Toggle {
                    required property int index; required property string name
                    objectName: "linkmix:" + index
                    label: name
                    checked: MixState.linkSent(index) && MixState.linkSends !== ""
                    onToggled: (v) => MixState.setLinkSent(index, v)
                }
            }
        }
    }

    // ---- A stranger tries ----------------------------------------------------
    Panel {
        visible: page.demo
        x: 780; y: 378; width: 376; height: 134
        opacity: page.on ? 1 : 0.5
        Txt { x: 20; y: 16; text: qsTr("Strangers stay out"); font.pixelSize: 16; font.weight: Font.Bold }
        Txt { objectName: "linkstrangertext"; x: 20; y: 42; width: 336; wrapMode: Text.WordWrap; color: page.t.dim; font.pixelSize: 12
            text: page.on && page.s.stranger.tries > 0
                  ? qsTr("A pretend unknown PC sent ") + page.s.stranger.tries + qsTr(" bits of sound. This PC refused ") + page.s.stranger.refused + qsTr(" and played ") + page.s.stranger.heard + "."
                  : qsTr("See what happens when a PC that isn't paired tries to send sound here.") }
        PillButton { objectName: "linkstranger"; x: 20; y: 86; text: qsTr("Let a stranger try"); enabled: page.on; onClicked: LinkHub.stranger_tries() }
    }

    // ---- Test with a PC somewhere else ---------------------------------------
    // Listens for the Lantern Link test app on another PC (at home, or in
    // another home over the internet, with the router asked to let it in
    // while this is on) and sends it a test sound.
    Panel {
        id: netPanel
        objectName: "linknet"
        visible: page.demo
        x: 24; y: 528; width: 1132; height: Math.max(330, netLeft.y + netLeft.height + 20, netRight.visible ? netRight.y + netRight.height + 20 : 0)
        readonly property var r: page.netOn && page.n.remote ? page.n.remote : null
        // What the home router said about letting the test app in.
        readonly property var router: page.netOn && page.n.router ? page.n.router : ({ state: "looking", outside: "", why: "", noLimit: false })
        readonly property string home: page.netOn && page.n.home ? page.n.home : ""
        readonly property string findMine: qsTr("Your router didn't say your internet address: search \"what is my IP\" in a web browser on this PC and send them the number it shows.")
        // Only about a PC in another home. A PC at home always uses the
        // home address shown above it, whatever the router said, so nothing
        // here may read as "Link doesn't work" (owner's test, Dec 16 2026).
        readonly property string atHomeFine: qsTr(" PCs at home aren't affected.")
        function addressText() {
            if (!page.netOn) return ""
            var r = router
            if (r.state === "looking") return qsTr("Asking your router to let a PC in another home connect…")
            if (r.state === "open")
                return r.outside !== "" ? qsTr("Your router lets it in while this is on. Send the other person your internet address (Copy it below, or Show it).")
                                        : qsTr("Your router lets it in while this is on. ") + findMine
            if (r.state === "shared")
                return qsTr("Your internet provider shares one internet address between several homes (or there's a second router in front of yours), so a PC in another home can't reach this one, and nothing was opened.") + atHomeFine
            if (r.state === "taken")
                return qsTr("Another PC at home already uses port ") + page.n.port + qsTr(" on your router for this, so a PC in another home can't reach this one right now. Turn this off on the other PC first.") + atHomeFine
            if (r.state === "none")
                return qsTr("Your router didn't let a PC in another home in by itself (its automatic setting, called UPnP, may be off).") + atHomeFine
                     + qsTr(" If you can change your router's settings, forward UDP port ") + page.n.port + qsTr(" to this PC") + (home !== "" ? ", " + home : "") + qsTr(", then send the other person ")
                     + (r.outside !== "" ? qsTr("your internet address (Copy it below, or Show it).") : qsTr("your internet address: search \"what is my IP\" in a web browser on this PC."))
            return ""
        }

        Txt { x: 20; y: 16; text: qsTr("Test with a PC somewhere else"); font.pixelSize: 16; font.weight: Font.Bold }
        Txt { id: netDesc; objectName: "linknetdesc"; x: 20; y: 42; width: 1090; wrapMode: Text.WordWrap; color: page.t.dim; font.pixelSize: 12
            text: qsTr("Send a test sound to the Lantern Link test app on another PC, at home or in another home over the internet. No Beacn gear needed. Only test sounds go out, never your real sound. The pairing is always locked with keys, and so is the sound unless you turn off Lock the sound below, so only the PC you pair with can hear it.") }
        Toggle {
            objectName: "linknettoggle"
            id: netToggle
            x: 20; y: netDesc.y + netDesc.height + 12
            label: qsTr("Let the test app connect")
            help: qsTr("Lets the Lantern Link test app on another PC pair with this one and get a test sound, to check that sound gets through. Turn it off when you're done.")
            helpName: "linknettoggle"
            checked: page.netOn
            onToggled: (v) => { if (v) LinkHub.net_start(); else LinkHub.net_stop() }
        }
        Column {
            x: 20; y: netToggle.y + 36; width: 520; spacing: 8
            visible: !page.netOn && LinkHub.net_error !== ""
            Txt {
                objectName: "linkneterror"
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.danger
                text: LinkHub.net_error
            }
            ReportBox { visible: LinkHub.net_report !== ""; report: LinkHub.net_report }
        }

        // Holds the text for "Copy the address" (QML copies from a text box).
        TextEdit { id: copyBox; visible: false }

        // Where to connect, then pairing
        Column {
            id: netLeft
            x: 20; y: netToggle.y + 36; width: 520; spacing: 8
            visible: page.netOn
            // A PC at home: the address, first and big.
            Txt {
                objectName: "linknethomelabel"
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 13
                text: netPanel.home !== "" ? qsTr("On a PC at home, type this address in the test app:") : qsTr("No home network found. Check that this PC is online.")
            }
            Row {
                spacing: 12; visible: netPanel.home !== ""
                Txt { objectName: "linknethome"; text: netPanel.home; font.pixelSize: 26; font.weight: Font.Bold; color: page.t.accent; anchors.verticalCenter: parent.verticalCenter }
                PillButton {
                    objectName: "linknethomecopy"; anchors.verticalCenter: parent.verticalCenter
                    text: copied ? qsTr("Copied") : qsTr("Copy")
                    property bool copied: false
                    onClicked: { copyBox.text = netPanel.home; copyBox.selectAll(); copyBox.copy(); copied = true; homeCopiedTimer.restart() }
                    Timer { id: homeCopiedTimer; interval: 2000; onTriggered: parent.copied = false }
                }
            }
            Item { width: 1; height: 2 }
            // A PC in another home: only here does the router come up.
            Txt {
                objectName: "linknetawayhead"
                visible: netPanel.addressText() !== ""
                text: qsTr("For a PC in another home"); font.pixelSize: 13; font.weight: Font.DemiBold; color: page.t.dim
            }
            Txt {
                objectName: "linknetaddress"
                visible: text !== ""
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim
                text: netPanel.addressText()
            }
            Row {
                spacing: 8
                visible: page.netOn && netPanel.router.outside !== "" && (netPanel.router.state === "open" || netPanel.router.state === "none")
                PillButton {
                    objectName: "linknetcopy"
                    text: copied ? qsTr("Copied") : qsTr("Copy the address")
                    property bool copied: false
                    onClicked: { copyBox.text = netPanel.router.outside; copyBox.selectAll(); copyBox.copy(); copied = true; copiedTimer.restart() }
                    Timer { id: copiedTimer; interval: 2000; onTriggered: parent.copied = false }
                }
                PillButton {
                    objectName: "linknetownshow"
                    text: page.netOwnShown ? qsTr("Hide") : qsTr("Show")
                    onClicked: page.netOwnShown = !page.netOwnShown
                }
                Txt {
                    objectName: "linknetown"
                    visible: page.netOwnShown
                    anchors.verticalCenter: parent.verticalCenter
                    font.pixelSize: 12; color: page.t.dim
                    text: netPanel.router.outside
                }
            }
            Txt {
                objectName: "linknetprivacy"
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.faint
                visible: page.netOn && netPanel.router.state !== "off" && netPanel.router.state !== "shared"
                text: qsTr("The other person sees your home's internet address, and you see theirs. The way in closes when you turn this off")
                      + (netPanel.router.noLimit ? qsTr(" (this router keeps it until then, or until it restarts).") : qsTr(" (or by itself within an hour if Lantern Audio stops suddenly)."))
            }
            Item { width: 1; height: 4 }
            Txt { objectName: "linknetstate"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 13
                color: page.netOn && page.n.paired ? page.t.accent : page.t.text
                text: !page.netOn ? "" : page.n.asked ? (page.n.paired ? qsTr("Paired with ") + page.n.pairedName + qsTr(". Another PC, ") + page.n.askedName + "," : page.n.askedName) + qsTr(" wants to pair. If that's the PC you expect, type the code it shows:")
                     : page.n.paired ? qsTr("Paired with ") + page.n.pairedName + (page.n.overInternet ? qsTr(", over the internet") : "")
                     : page.n.showing !== "" ? qsTr("Type this code on the other PC:  ") + page.n.showing.substring(0, 3) + " " + page.n.showing.substring(3)
                     : page.n.peers.length > 0 ? qsTr("Found ") + page.n.peers[0].name + qsTr(". Waiting for it to ask to pair.")
                     : qsTr("Waiting for the test app to connect…") }
            // The other PC's address stays hidden until asked for: over the
            // internet it's someone's home address, and this page may be on a stream.
            Row {
                spacing: 8; visible: page.netOn && (page.n.asked || page.n.paired)
                PillButton {
                    objectName: "linknetshowaddress"
                    text: page.netAddressShown ? qsTr("Hide address") : qsTr("Show address")
                    onClicked: page.netAddressShown = !page.netAddressShown
                }
                Txt {
                    objectName: "linknetotheraddress"
                    visible: page.netAddressShown
                    anchors.verticalCenter: parent.verticalCenter
                    font.pixelSize: 12; color: page.t.dim
                    text: page.netOn ? (page.n.asked ? page.n.askedFrom : page.n.paired ? page.n.pairedFrom : "") : ""
                }
            }
            Row {
                spacing: 8; visible: page.netOn && page.n.asked
                TextField {
                    id: netCode
                    objectName: "linknetcode"
                    width: 150; height: 36; maximumLength: 7
                    placeholderText: "123 456"; placeholderTextColor: page.t.faint
                    inputMethodHints: Qt.ImhDigitsOnly
                    validator: RegularExpressionValidator { regularExpression: /[0-9 -]{0,7}/ }
                    font.pixelSize: 16; font.family: Theme.font; font.letterSpacing: 2
                    color: page.t.text; selectByMouse: true
                    background: Rectangle { radius: 8; color: page.t.panel; border.color: netCode.activeFocus ? page.t.accent : page.t.border }
                    onAccepted: netPair.clicked()
                }
                PillButton { id: netPair; objectName: "linknetpair"; text: qsTr("Pair"); primary: true
                    onClicked: { LinkHub.net_enter_code(netCode.text); netCode.text = "" } }
                PillButton { objectName: "linknetnotnow"; text: qsTr("Not now")
                    onClicked: { LinkHub.net_turn_down(); netCode.text = "" } }
            }
            Txt { objectName: "linknetnote"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim
                visible: text !== ""; text: page.netOn ? (LinkHub.net_error !== "" ? LinkHub.net_error : page.n.note) : "" }
            Txt { objectName: "linknetversion"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.danger
                visible: page.netOn && !page.n.paired && page.n.otherVersion === true
                text: qsTr("The other PC runs a different version of Lantern Link. Update both to the newest version.") }
            ReportBox { visible: page.netOn && !page.n.paired && (page.n.report || "") !== ""; report: page.netOn ? (page.n.report || "") : "" }
            // For another copy of Lantern Audio, or when the test app can't reach this PC.
            Row {
                spacing: 8; visible: page.netOn && !page.n.paired
                TextField {
                    id: netAddr
                    objectName: "linknetconnectaddr"
                    width: 220; height: 32
                    placeholderText: qsTr("Or connect to an address"); placeholderTextColor: page.t.faint
                    font.pixelSize: 13; font.family: Theme.font; color: page.t.text; selectByMouse: true
                    background: Rectangle { radius: 8; color: page.t.panel; border.color: netAddr.activeFocus ? page.t.accent : page.t.border }
                    onAccepted: netConnect.clicked()
                }
                PillButton { id: netConnect; objectName: "linknetconnect"; text: qsTr("Connect"); onClicked: LinkHub.net_connect(netAddr.text) }
            }
        }

        // What to send, and what the other PC hears
        Column {
            id: netRight
            x: 580; y: netToggle.y; width: 530; spacing: 10
            visible: page.netOn
            Row {
                spacing: 8
                Repeater {
                    model: [["tones", qsTr("Test tones")], ["music", qsTr("Music")], ["leftright", qsTr("Left, then right")]]
                    PillButton {
                        required property var modelData
                        objectName: "linknetsound:" + modelData[0]
                        text: modelData[1]
                        primary: page.netOn && page.n.sound === modelData[0]
                        onClicked: LinkHub.net_set_sound(modelData[0])
                    }
                }
            }
            Toggle {
                objectName: "linknetsend"
                label: qsTr("Send the test sound")
                help: qsTr("Plays a short test sound on the paired PC, so you can hear that Lantern Link works. Only test sounds go out, never your real sound.")
                helpName: "linknetsend"
                checked: page.netOn && page.n.sending
                opacity: page.netOn && page.n.paired ? 1 : 0.4
                onToggled: (v) => { if (page.netOn && page.n.paired) LinkHub.net_set_sending(v) }
            }
            // The home-network switch (owner, Dec 16 2026): on by default,
            // with a clear but calm word about turning it off.
            Toggle {
                objectName: "linknetlocksound"
                label: qsTr("Lock the sound (recommended)")
                help: qsTr("Scrambles the sound so only the PC you paired with can hear it. Keep this on.")
                helpName: "linknetlocksound"
                checked: page.lockSound
                onToggled: (v) => page.lockSoundPicked(v)
            }
            Txt {
                objectName: "linknetlocknote"
                width: 530; wrapMode: Text.WordWrap; font.pixelSize: 12
                color: page.lockSound ? page.t.faint : page.t.dim
                text: page.lockSound
                    ? qsTr("Only the PC you paired with can hear the sound.")
                    : qsTr("At home, locking the sound is an extra safety step we recommend, so we suggest leaving it on. With it off, the sound goes across unlocked only while both PCs are on your home network and both have this switch off. Pairing and the keys always stay locked, and over the internet the sound is always locked.")
            }
            Txt {
                objectName: "linknetsoundlocked"
                visible: page.netOn && page.n.paired
                font.pixelSize: 12; color: page.n.soundLocked === false ? page.t.text : page.t.dim
                text: page.n.soundLocked === false ? qsTr("Sound right now: not locked (both PCs are at home with the switch off)") : qsTr("Sound right now: locked")
            }
            Panel {
                inset: true; width: 530; height: 128
                Txt { x: 14; y: 10; text: qsTr("What the other PC hears"); font.weight: Font.DemiBold; font.pixelSize: 12 }
                Grid {
                    x: 14; y: 34; columns: 4; columnSpacing: 18; rowSpacing: 4
                    Txt { text: qsTr("Arrived"); color: page.t.dim; font.pixelSize: 12 }
                    Txt { objectName: "linknetreceived"; text: netPanel.r ? netPanel.r.received : "–"; font.pixelSize: 12 }
                    Txt { text: qsTr("Delay"); color: page.t.dim; font.pixelSize: 12 }
                    Txt { objectName: "linknetdelay"; font.pixelSize: 12
                        text: netPanel.r && netPanel.r.played > 0 ? netPanel.r.delayAvg.toFixed(0) + qsTr(" ms (worst ") + netPanel.r.delayMax.toFixed(0) + ")" : "–" }
                    Txt { text: qsTr("Lost"); color: page.t.dim; font.pixelSize: 12 }
                    Txt { text: netPanel.r ? netPanel.r.lost : "–"; font.pixelSize: 12; color: netPanel.r && netPanel.r.lost > 0 ? page.t.danger : page.t.text }
                    Txt { text: qsTr("Round trip"); color: page.t.dim; font.pixelSize: 12 }
                    Txt { text: page.netOn && page.n.roundTrip > 0 ? page.n.roundTrip.toFixed(0) + qsTr(" ms") : "–"; font.pixelSize: 12 }
                    Txt { text: qsTr("Paused"); color: page.t.dim; font.pixelSize: 12 }
                    Txt { text: netPanel.r ? netPanel.r.underruns + (netPanel.r.underruns === 1 ? qsTr(" time") : qsTr(" times")) : "–"; font.pixelSize: 12 }
                    Txt { text: qsTr("Holding back"); color: page.t.dim; font.pixelSize: 12 }
                    Txt { text: netPanel.r ? netPanel.r.buffer.toFixed(0) + qsTr(" ms") : "–"; font.pixelSize: 12 }
                }
                Txt { x: 14; y: 98; width: 500; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.faint
                    visible: page.netOn && page.n.overInternet
                    text: qsTr("Over the internet the delay is higher than it will be at home on one network.") }
            }
        }
    }

    // ---- When it's not demo mode, and what's still to come ------------------
    // ---- Your real PCs at home (outside demo mode) ---------------------------
    LinkHomePanel {
        id: homePanel
        visible: !page.demo
        x: 24; y: 92; width: page.contentWidth - 48
        lockSound: page.lockSound
        onLockSoundPicked: (on) => page.lockSoundPicked(on)
        onVideoCardPicked: (on) => page.videoCardPicked(on)
        pcName: page.pcName
        onPcNamePicked: (n) => page.pcNamePicked(n)
        onTryDemo: page.tryDemo()
    }

    Column {
        x: 24; y: page.demo ? netPanel.y + netPanel.height + 14 : homePanel.y + homePanel.height + 14; width: page.contentWidth - 48; spacing: 10
        Txt {
            width: parent.width; wrapMode: Text.WordWrap; color: page.t.faint; font.pixelSize: 12
            text: qsTr("Lantern Link is our own product for sharing sound, video and files privately between your PCs, made for Lantern Audio and built into it. It's original code, unofficial and not affiliated with Beacn. ")
                + (page.demo ? qsTr("In demo mode it runs between pretend copies on this PC, or sends test sounds to the Lantern Link test app on another PC.")
                             : qsTr("It links PCs that run Lantern Audio or the Lantern Link app, which Windows PCs can use too."))
        }
    }
}

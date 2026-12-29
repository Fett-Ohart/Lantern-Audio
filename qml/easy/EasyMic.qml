// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "My mic" in the Simple view: pick what bothers you, in the words people
// use for it, and get the one slider that matters. Nothing changes until
// that slider is moved, and Undo puts back what was there.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    property var devices: []
    property real micLevel: -1         // 0 to 1, or -1 when none is being read
    property bool onScreen: visible
    signal tryDemo()
    signal moreLight()

    readonly property real edge: Look.px(28)
    readonly property real inner: width - 2 * edge
    readonly property bool roomy: inner >= Look.px(840)
    contentWidth: width; contentHeight: col.height + 2 * edge
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    EasyMicState { id: mic; demo: page.demo; devices: page.devices; level: page.heard ? page.micLevel : -1 }
    readonly property bool ready: mic.mics.some((d) => d.id === DeviceHub.current_id)
    // The page shows a mic: if something else is picked, pick the first.
    function pickMic() { if (visible && !ready && mic.mics.length > 0) DeviceHub.select(mic.mics[0].id) }
    // Changed in Advanced meanwhile, or by another profile: that's the new
    // starting point for Undo.
    onVisibleChanged: { Qt.callLater(pickMic); if (visible) start(current) }
    Connections { target: DeviceHub; function onActive_profileChanged() { page.start(page.current) } }
    // With two mics the level is the one of the mixer's mic, which says
    // nothing about the other.
    readonly property var mixerMics: MixState.mics
    readonly property string serial: { const d = devices.find((q) => q.id === DeviceHub.current_id); return d ? d.serial : "" }
    readonly property bool heard: ({ o: SoundHub.mic_from, g: SoundHub.mic_gone, a: SoundHub.other_mic, m: mixerMics, v: MixState.micIsMine(serial) }).v
    readonly property var asMixerMic: demo || heard || serial === "" ? null : mixerMics.find((q) => q.name === SoundHub.beacn_mic(serial)) || null
    // Which mic: the devices, then every other mic the computer has, and a
    // way to let go of one of those.
    readonly property var choices: {
        const own = mic.mics.map((d) => ({ text: d.name !== "" ? d.name : d.title, id: d.id, node: "" }))
        if (demo) return own
        const more = MixState.otherMics.filter((m) => m.name !== SoundHub.mic_from).map((m) => ({ text: m.label, id: "", node: m.name }))
        // (A Beacn mic the computer hears but Lantern can't reach.)
        const plain = MixState.otherPicked ? mixerMics.filter((m) => !m.other && !mic.mics.some((d) => SoundHub.beacn_mic(d.serial) === m.name)).map((m) => ({ text: m.label, id: "", node: m.name })) : []
        return own.concat(plain, more, MixState.canLetGo ? [{ text: qsTr("None of these"), id: "", node: "" }] : [])
    }
    function choose(c) { if (c.id !== "") DeviceHub.select(c.id); else MixState.pickMic(c.node) }
    signal lookAgain()
    onReadyChanged: { Qt.callLater(pickMic); if (ready) start(current) }
    onDevicesChanged: Qt.callLater(pickMic)
    Component.onCompleted: { Qt.callLater(pickMic); start(current) }
    Connections { target: DeviceHub; function onCurrent_idChanged() { page.kept = ({}); page.start(page.current) } }

    // ---- What people say, and the one setting behind it ------------------
    // from and to: the setting at the slider's left and right end. `on`: the
    // switch of that part of the mic, off while the slider is at `offAt`.
    readonly property var fixes: [
        { code: "pops", says: qsTr("My P's and B's pop"), slider: qsTr("How much of the thump is taken out"), less: qsTr("Nothing"), more: qsTr("A lot, but a thinner voice"),
          key: "eq.band1.freq", from: 20, to: 200, on: "eq.band1.on", offAt: 0, place: qsTr("Equalizer, the Low cut"),
          tip: qsTr("Talk a little past the mic instead of straight into it. That stops most pops before they start.") },
        { code: "keyboard", says: qsTr("My keyboard is too loud"), slider: qsTr("How much keyboard gets through"), less: qsTr("Less, but words may get cut off"), more: qsTr("Everything"),
          key: "gate.threshold", from: -20, to: -80, on: "gate.on", offAt: 1, place: qsTr("Noise gate, Threshold"),
          tip: qsTr("This quiets the keyboard between your words. While you talk, bring the mic closer to your mouth, with the keyboard behind it.") },
        { code: "hum", says: qsTr("There's static or a hum"), slider: qsTr("How much background noise is taken out"), less: qsTr("Nothing"), more: qsTr("All of it, but a flatter voice"),
          key: "suppressor.amount", from: 0, to: 100, on: "suppressor.on", offAt: 0, place: qsTr("Noise removal, Amount"),
          tip: qsTr("Fans and air conditioning count too. Point the back of the mic at them.") },
        { code: "sharp", says: qsTr("My S's are too sharp"), slider: qsTr("How soft your S sounds get"), less: qsTr("As they are"), more: qsTr("Very soft, may start to lisp"),
          key: "deesser.amount", from: 0, to: 100, on: "deesser.on", offAt: 0, place: qsTr("De-esser, Amount"),
          tip: qsTr("Turn the mic a little to the side, so your breath goes past it.") },
        { code: "cut", says: qsTr("My words get cut off"), slider: qsTr("How softly you can talk"), less: qsTr("Only loud talking gets through"), more: qsTr("Everything gets through"),
          key: "gate.threshold", from: -20, to: -80, on: "gate.on", offAt: 1, place: qsTr("Noise gate, Threshold"),
          tip: qsTr("This is the same slider as for a loud keyboard. Look for the place where your words stay whole and the keyboard stays out.") },
        { code: "quiet", says: qsTr("I'm too quiet"), slider: qsTr("How loud other people hear you"), less: qsTr("Quieter"), more: qsTr("Louder"),
          key: "mic.output_gain", from: 0, to: 12, on: "", offAt: -1, place: qsTr("Mic, To computer"),
          tip: qsTr("A hand's width from your mouth is a good place for the mic. Closer always beats louder.") },
        { code: "thin", says: qsTr("My voice sounds thin"), slider: qsTr("How much warmth is added"), less: qsTr("None"), more: qsTr("A lot, may get boomy"),
          key: "bass.amount", from: 0, to: 10, on: "bass.on", offAt: 0, place: qsTr("Low boost, Amount"),
          tip: qsTr("The closer you are to the mic, the deeper you sound.") },
        { code: "dull", says: qsTr("My voice sounds dull"), slider: qsTr("How much brightness is added"), less: qsTr("None"), more: qsTr("A lot, may get harsh"),
          key: "exciter.amount", from: 0, to: 100, on: "exciter.on", offAt: 0, place: qsTr("Sparkle, Amount"),
          tip: qsTr("Check that you talk into the front of the mic. From the back, every voice sounds dull.") }
    ]
    property int current: 0
    readonly property var fix: fixes[current]
    property var kept: ({})            // solved, this time round
    property var before: ({})          // key: value, from when the fix was opened

    // The low cut works on one of the equalizer's nine bands: the one that
    // is a low cut already, else one that does nothing now.
    readonly property int lowCut: 2
    property int band: 0
    function findBand() {
        const v = (n, what) => DeviceHub.value("eq.band" + n + "." + what)
        for (let n = 1; n <= 9; n++) if (v(n, "type") === lowCut) return n
        for (let n = 1; n <= 9; n++) if (v(n, "on") === 0 || v(n, "type") === 0 || (v(n, "type") >= 4 && v(n, "gain") === 0)) return n
        return 0
    }
    // (Written as band 1 above; the band in use takes its place.)
    function real(key) { return key.replace("eq.band1.", "eq.band" + band + ".") }
    readonly property bool possible: ({ r: DeviceHub.revision, b: band, v: ready && (fix.code !== "pops" || band > 0) && DeviceHub.has(real(fix.key)) }).v
    // Where the slider is: read from the mic every time, never kept here.
    function place(rev) {
        if (!possible) return 0
        if (fix.code === "pops" && DeviceHub.value(real("eq.band1.type")) !== lowCut) return 0
        if (fix.on !== "" && DeviceHub.value(real(fix.on)) !== 1) return fix.offAt
        return Math.max(0, Math.min(1, (DeviceHub.value(real(fix.key)) - fix.from) / (fix.to - fix.from)))
    }
    readonly property real at: ({ b: band, f: fix, v: place(DeviceHub.revision) }).v
    // A key press moves it one fiftieth, or one of the mic's own steps where
    // those are bigger.
    readonly property real stride: ({ id: DeviceHub.current_id, v: possible ? Math.max(0.02, JSON.parse(DeviceHub.spec(real(fix.key))).step / Math.abs(fix.to - fix.from)) : 0.02 }).v
    function changed(rev) { for (const k in before) if (Math.abs(DeviceHub.value(k) - before[k]) > 1e-6) return true; return false }
    readonly property bool dirty: ({ b: before, v: ready && changed(DeviceHub.revision) }).v

    function start(i) {
        current = i
        if (playing) MicTest.stop()
        if (!ready) { before = ({}); return }
        if (fixes[i].code === "pops") band = findBand()
        const b = {}
        const keys = [fixes[i].key, fixes[i].on].concat(fixes[i].code === "pops" ? ["eq.band1.type"] : [])
        for (const k of keys) if (k !== "" && DeviceHub.has(real(k))) b[real(k)] = DeviceHub.value(real(k))
        before = b
    }
    function move(p) {
        if (!possible) return
        const s = JSON.parse(DeviceHub.spec(real(fix.key))), step = s.step > 0 ? s.step : 1
        const v = Math.max(s.min, Math.min(s.max, Math.round((fix.from + (fix.to - fix.from) * p) / step) * step))
        if (fix.on !== "" && p === fix.offAt) { DeviceHub.set_value(real(fix.on), 0); return }
        if (fix.code === "pops" && DeviceHub.value(real("eq.band1.type")) !== lowCut) DeviceHub.set_value(real("eq.band1.type"), lowCut)
        DeviceHub.set_value(real(fix.key), v)
        if (fix.on !== "" && DeviceHub.value(real(fix.on)) !== 1) DeviceHub.set_value(real(fix.on), 1)
    }
    function undo() { for (const k in before) DeviceHub.ease_back(k, before[k]) }
    function keep() { const k = Object.assign({}, kept); k[fix.code] = true; kept = k; start(current) }

    // ---- Hear it back ----------------------------------------------------
    // The same recorder as "Hear yourself" in Advanced (MicTest): nothing is
    // saved or sent, and leaving the page wipes it.
    readonly property bool recording: MicTest.state === "recording"
    readonly property bool playing: MicTest.state === "playing"
    property bool mine: false          // this page asked for what's going on
    readonly property bool inUse: onScreen && ready
    onInUseChanged: if (!inUse && mine) { MicTest.forget(); mine = false }
    Component.onDestruction: if (mine) MicTest.forget()
    Timer {
        interval: 50; repeat: true; running: page.mine && !check.visible && (page.recording || page.playing)
        onTriggered: {
            page.level(SoundHub.heard_on())
            MicTest.tick()
            // It could record ten seconds; five are enough here.
            if (page.recording && MicTest.filled >= 0.5) MicTest.stop()
        }
    }
    // As loud as other people get it: the Mixer's Mic slider is in it.
    readonly property bool through: DeviceHub.current_id.indexOf("demo:") === 0 || ({ o: SoundHub.mic_from, m: SoundHub.mics_json, v: MixState.micThrough(SoundHub.beacn_mic(DeviceHub.current_serial())) }).v
    function level(out) { MicTest.listening_level(SoundHub.level_on(out)); MicTest.mixer_level(through ? MixState.micOut : 1) }
    function record() {
        mine = true
        const out = SoundHub.heard_on()
        page.level(out)
        MicTest.record(SoundHub.mic_sound(SoundHub.beacn_mic(DeviceHub.current_serial())), out, DeviceHub.current_id.indexOf("demo:") === 0)
    }
    function play(which) {
        if (playing && MicTest.playing === which) { MicTest.stop(); return }
        const out = SoundHub.heard_on()
        page.level(out)
        MicTest.play_on(out)
        MicTest.play(which)
    }

    component Card: Rectangle { radius: Look.px(18); color: Look.c.panel }

    Column {
        id: col
        x: page.edge; y: Look.px(12); width: page.inner; spacing: Look.px(16)

        Flow {
            width: parent.width; spacing: Look.px(16)
            Column {
                width: page.roomy ? parent.width - muteButton.width - parent.spacing : parent.width
                EasyText { text: qsTr("My mic"); size: 26; font.weight: Font.ExtraBold; Accessible.role: Accessible.Heading; Accessible.name: text }
                EasyText { objectName: "mymic:says"; width: parent.width; wrapMode: Text.WordWrap; color: mic.muted ? Look.c.bad : Look.c.dim; text: mic.says }
            }
            EasyButton { id: muteButton; visible: mic.there; objectName: "mymic:mute"; height: Look.px(44); kind: mic.muted ? "bad" : "plain"; icon: mic.muted ? "mute" : "mic"; text: mic.muted ? qsTr("Muted") : qsTr("Mute my mic")
                says: mic.muted ? qsTr("Your mic is muted. Press to unmute.") : text; onClicked: mic.setMuted(!mic.muted) }
        }
        Flow {
            visible: page.ready; width: parent.width; spacing: Look.px(10)
            EasyFit { height: Math.max(Look.px(38), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap; text: qsTr("Mute it with a key, in any game or app") }
            KeyPick { action: "mic"; what: qsTr("Mute my mic"); width: Math.min(parent.width, natural) }
            // The light's card is at the end of a long page.
            EasyButton { objectName: "mymic:light"; visible: light.visible; height: Look.px(38); text: qsTr("Light color"); dot: light.now
                onClicked: { page.contentY = Math.max(0, Math.min(page.contentHeight - page.height, light.y)); light.first() } }
        }

        Card {
            objectName: "mymic:none"
            visible: !page.ready && mic.troubled.length === 0
            width: parent.width; height: none.height + Look.px(40)
            Column {
                id: none
                x: Look.px(20); y: Look.px(20); width: parent.width - 2 * x; spacing: Look.px(12)
                EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 17; strong: true; text: page.choices.length > 0 ? qsTr("Which mic do you talk into?") : qsTr("Plug in your mic or headset") }
                EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: page.choices.length > 0 ? qsTr("Lantern doesn't listen to any of them before you pick one. A Beacn Mic or Studio shows up by itself when you plug it in.") : qsTr("It shows up here by itself. Without one you can still look around with a pretend mic.") }
                Repeater {
                    model: page.ready ? [] : page.choices
                    EasyButton { required property var modelData; required property int index; objectName: "mymic:use" + index; width: Math.min(implicitWidth, none.width); icon: "mic"; text: modelData.text; onClicked: page.choose(modelData) }
                }
                EasyButton { objectName: "mymic:demo"; text: qsTr("Try it with a pretend mic"); onClicked: page.tryDemo() }
            }
        }

        // It's there, but can't be used: why, and the button that allows it.
        Card {
            objectName: "mymic:trouble"
            visible: mic.troubled.length > 0
            width: parent.width; height: why.height + Look.px(40)
            border.width: 2; border.color: Look.c.accent
            Column {
                id: why
                x: Look.px(20); y: Look.px(20); width: parent.width - 2 * x; spacing: Look.px(12)
                EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 17; strong: true; text: page.ready ? qsTr("Another mic is plugged in, but Lantern can't use it yet") : qsTr("Your mic is plugged in, but Lantern can't use it yet") }
                EasyText { objectName: "mymic:why"; visible: !access.visible; width: parent.width; wrapMode: Text.WordWrap; text: mic.troubled.length > 0 ? mic.troubled[0].error : "" }
                AccessPanel { id: access; objectName: "mymic:access"; width: parent.width; visible: mic.troubled.some((d) => d.error === UsbAccess.permission_problem()); onLookAgain: page.lookAgain() }
                EasyButton { visible: !access.visible; text: qsTr("Look again"); onClicked: page.lookAgain() }
            }
        }

        // More than one mic: which one this page is about.
        Row {
            visible: page.ready && page.choices.length > 1; spacing: Look.px(12)
            EasyText { text: qsTr("Which mic?"); font.weight: Font.DemiBold; anchors.verticalCenter: parent.verticalCenter }
            EasyDrop { objectName: "mymic:pick"; icon: "mic"; width: Look.px(300); Accessible.name: qsTr("Which mic?")
                model: page.choices.map((c) => c.text)
                currentIndex: model === undefined ? -1 : page.choices.findIndex((c) => c.id !== "" && c.id === DeviceHub.current_id)
                onActivated: (i) => page.choose(page.choices[i]) }
        }

        Flow {
            objectName: "mymic:other"
            visible: page.asMixerMic !== null
            width: parent.width; spacing: Look.px(12)
            EasyFit { height: Math.max(Look.px(40), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap; text: qsTr("Your apps hear the other mic.") }
            EasyButton { text: qsTr("Let them hear this one"); onClicked: if (page.asMixerMic) SoundHub.pick_mic(page.asMixerMic.name) }
        }

        Card {
            visible: page.ready && page.heard && page.micLevel >= 0
            width: parent.width; height: Look.px(84)
            EasyVoice { x: Look.px(20); height: Look.px(60); anchors.verticalCenter: parent.verticalCenter; bars: Math.max(1, Math.floor((parent.width - 2 * x) / 8)); level: mic.muted ? 0 : Math.max(0, page.micLevel) }
        }

        Flow {
            visible: page.ready
            width: parent.width; spacing: Look.px(16)
            Card {
                id: listCard
                width: page.roomy ? Look.px(320) : parent.width; height: page.roomy ? Math.max(listCol.height, fixCol.height) + Look.px(36) : listCol.height + Look.px(36)
                Column {
                    id: listCol
                    x: Look.px(18); y: Look.px(18); width: parent.width - 2 * x; spacing: Look.px(12)
                    EasyButton { objectName: "check:open"; width: parent.width; height: Look.px(48); kind: "main"; icon: "mic"; text: qsTr("Check my mic for me"); onClicked: check.begin() }
                    EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: qsTr("Takes 30 seconds. You decide what to keep.") }
                    EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 17; font.weight: Font.ExtraBold; text: qsTr("Or fix one thing yourself") }
                    Grid {
                        id: listGrid
                        columns: page.roomy || listCol.width < Look.px(560) ? 1 : 2; spacing: Look.px(8)
                        Repeater {
                            model: page.fixes
                            EasyButton {
                                id: one
                                required property var modelData
                                required property int index
                                objectName: "fix:" + modelData.code
                                width: (listCol.width - (listGrid.columns - 1) * listGrid.spacing) / listGrid.columns; height: Look.px(48)
                                inList: true; size: 15; text: modelData.says; kind: page.current === index ? "main" : "plain"
                                border.color: page.current === index ? Look.c.accent : containsMouse ? Look.c.dim : "transparent"
                                says: page.kept[modelData.code] ? qsTr("%1. Done.").arg(text) : text
                                Accessible.checkable: true
                                Accessible.checked: page.current === index
                                onClicked: page.start(index)
                                EasyIcon { visible: page.kept[one.modelData.code] === true; name: "check"; color: one.ink; anchors.right: parent.right; anchors.rightMargin: Look.px(12); anchors.verticalCenter: parent.verticalCenter }
                            }
                        }
                    }
                }
            }
            Card {
                width: page.roomy ? parent.width - listCard.width - parent.spacing : parent.width; height: page.roomy ? listCard.height : fixCol.height + Look.px(36)
                Column {
                    id: fixCol
                    x: Look.px(24); y: Look.px(18); width: parent.width - 2 * x; spacing: Look.px(16)
                    Column {
                        width: parent.width; spacing: 4
                        EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 22; font.weight: Font.ExtraBold; text: page.fix.says }
                        EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim
                            text: page.possible ? qsTr("Move this until you like what you hear.") : qsTr("Every part of your equalizer is in use already, so this one is best done in Advanced.") }
                    }
                    Column {
                        visible: page.possible
                        width: parent.width; spacing: Look.px(4)
                        EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 17; strong: true; text: page.fix.slider }
                        EasySlider { objectName: "fix:slider"; width: parent.width; thick: 16; says: page.fix.slider; value: page.at; step: page.stride
                            onMoved: (v) => page.move(v) }
                        Item {
                            width: parent.width; height: Math.max(lessWords.height, moreWords.height)
                            EasyText { id: lessWords; width: parent.width / 2 - 8; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: page.fix.less }
                            EasyText { id: moreWords; width: parent.width / 2 - 8; anchors.right: parent.right; horizontalAlignment: Text.AlignRight; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: page.fix.more }
                        }
                    }
                    // How loud others hear you is easier to see than to say.
                    PretendVoice { id: made; running: page.onScreen && page.fix.code === "quiet" && DeviceHub.current_id.indexOf("demo:") === 0 }
                    VoiceGuide {
                        objectName: "fix:guide"
                        visible: page.fix.code === "quiet" && level >= 0
                        width: parent.width; size: Look.px(14); muted: mic.muted
                        level: made.running ? made.level : page.heard ? page.micLevel : -1
                        more: qsTr("A bit quiet. Move the slider up, or sit closer.")
                        less: qsTr("Too loud. Move the slider down a little.")
                    }
                    Column {
                        width: parent.width; spacing: Look.px(8)
                        EasyText { text: qsTr("Hear it back"); strong: true }
                        Flow {
                            width: parent.width; spacing: Look.px(10)
                            EasyButton { objectName: "fix:record"; height: Look.px(48); icon: "rec"; enabled: page.recording || !(mic.ownMuted || mic.shut)
                                text: page.recording ? qsTr("Stop and listen") : qsTr("Record 5 seconds"); onClicked: page.recording ? MicTest.stop() : page.record() }
                            EasyButton { objectName: "fix:before"; height: Look.px(48); icon: "play"; enabled: MicTest.takes > 1 && !page.recording
                                readonly property bool on: page.playing && MicTest.playing === 1
                                text: on ? qsTr("Stop") : qsTr("Before"); says: on ? text : qsTr("Play the recording before this one"); border.color: on ? Look.c.accent : Look.c.line; onClicked: page.play(1) }
                            EasyButton { objectName: "fix:now"; height: Look.px(48); icon: "play"; enabled: MicTest.takes > 0 && !page.recording
                                readonly property bool on: page.playing && MicTest.playing === 0
                                text: on ? qsTr("Stop") : qsTr("Now"); says: on ? text : qsTr("Play the newest recording"); border.color: on ? Look.c.accent : Look.c.line; onClicked: page.play(0) }
                        }
                        Rectangle { width: parent.width; height: Look.px(4); radius: 2; color: Look.c.well
                            Rectangle { width: parent.width * Math.min(1, MicTest.filled * (page.recording ? 2 : 1)); height: parent.height; radius: 2; color: Look.c.accent } }
                        Column {
                            visible: page.through && MicTest.takes > 0
                            width: parent.width; spacing: Look.px(4)
                            EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; text: qsTr("Your mic's volume for other people. Move it while you listen.") }
                            EasySlider { objectName: "fix:volume"; width: parent.width; says: qsTr("Your mic's volume for other people"); off: MixState.micOutMuted; value: MixState.micOut; onMoved: (v) => MixState.setLevel(1, "stream", v) }
                        }
                        EasyText { objectName: "fix:note"; width: parent.width; wrapMode: Text.WordWrap; size: 14; color: MicTest.problem !== "" ? Look.c.bad : Look.c.dim
                            text: MicTest.problem !== "" ? MicTest.problem
                                : page.recording && MicTest.filled === 0 ? qsTr("Waiting for your mic. Talk once the line starts to fill.")
                                : page.recording ? qsTr("Recording. Talk the way you normally do.")
                                : mic.ownMuted || mic.shut ? qsTr("Your mic is muted. Unmute it to record.")
                                : page.playing && page.through && MixState.micOut < 0.15 ? qsTr("Your mic's volume is almost all the way down, so there's hardly anything to hear. Move it up.")
                                : page.playing && page.through && MixState.micOutMuted ? qsTr("Your mic is muted for other people now. You still hear your recording here.")
                                : MicTest.takes === 0 ? qsTr("Record once, move the slider at the top, then record again. That way you can compare.")
                                : MicTest.takes === 1 ? qsTr("Now move the slider at the top and record again to compare.")
                                : qsTr("Press Before and Now to hear what changed.") }
                        EasySwitch { objectName: "fix:live"; width: parent.width; text: qsTr("Or hear myself live while I move it"); checked: mic.hearing; onToggled: (on) => mic.setHearing(on) }
                        EasyText { objectName: "fix:late"; visible: mic.isOther && mic.hearing; width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: qsTr("You hear yourself a tiny bit late, because your computer does the work on your voice. Other people don't notice.") }
                    }
                    Rectangle {
                        width: parent.width; height: tip.height + Look.px(24); radius: Look.px(12); color: Look.c.up
                        Column {
                            id: tip
                            x: Look.px(14); y: Look.px(12); width: parent.width - 2 * x
                            EasyText { text: qsTr("What helps even more"); size: 14; strong: true }
                            EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; text: page.fix.tip }
                        }
                    }
                    Flow {
                        width: parent.width; spacing: Look.px(10)
                        EasyButton { objectName: "fix:keep"; height: Look.px(44); kind: "main"; icon: "check"; text: qsTr("Keep it"); enabled: page.dirty; onClicked: page.keep() }
                        EasyButton { objectName: "fix:undo"; height: Look.px(44); text: qsTr("Undo"); enabled: page.dirty; onClicked: page.undo() }
                        EasyText { height: Look.px(44); verticalAlignment: Text.AlignVCenter; size: 14; color: Look.c.dim; text: qsTr("In Advanced: %1").arg(page.fix.place) }
                    }
                }
            }
        }
        EasyLight { id: light; visible: page.ready && ({ r: DeviceHub.revision, v: DeviceHub.has("light.mode") }).v; width: parent.width; roomy: page.roomy; level: page.heard ? page.micLevel : -1; onMore: page.moreLight() }
    }
    readonly property alias checking: check
    EasyMicCheck {
        id: check
        state_: mic
        heard_: page.demo || page.heard; other: page.asMixerMic !== null
        level: page.heard ? page.micLevel : -1
        onScreen: page.onScreen
        onKept: page.start(page.current)
    }
}

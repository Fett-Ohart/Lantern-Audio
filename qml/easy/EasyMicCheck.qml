// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Check my mic for me": be quiet, type, talk, and Lantern Audio says what
// it would change and why. The person hears before and after, and keeps it
// or not. While it listens to the room and the keyboard, the mic's noise
// gate and noise removal are off, or there would be nothing to measure; they
// go back on before the talking starts.
import QtQuick
import QtQuick.Controls
import LanternAudio

Popup {
    id: p
    property var state_: null          // the EasyMicState
    property real level: -1            // as the meters give it: 0 = -60 dB, 1 = full
    property bool heard_: true         // apps, and so Lantern, hear this mic
    property bool other: false         // they hear another one, and can change to this one
    property bool onScreen: true
    signal kept()
    readonly property bool demo: DeviceHub.current_id.indexOf("demo:") === 0
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true; focus: true
    width: Math.min(Look.px(600), parent ? parent.width - 24 : 600)
    height: Math.min(col.height + 8 + 2 * padding, parent ? parent.height - 24 : 700)
    padding: Look.px(22)
    closePolicy: Popup.CloseOnEscape

    // ready, quiet, type, talk, advice, again, compare or problem
    property string step: "ready"
    readonly property var lasts: ({ quiet: 7, type: 8, talk: 11, again: 11 })
    readonly property bool listening: lasts[step] !== undefined
    property real pace: 1              // faster, for the self-test
    property real gone: 0              // seconds into this step
    property var heard: ({ quiet: [], type: [], talk: [] })
    property string trouble: ""
    property var plan: ({ changes: [], hard: false, trouble: "" })
    property bool applied: false
    property string device: ""

    function begin() { trouble = ""; applied = false; plan = { changes: [], hard: false, trouble: "" }; device = DeviceHub.current_id; step = "ready"; open(); next_.forceActiveFocus() }
    function val(k) { return DeviceHub.value(k) }
    function change(k, v) {
        // (Only lent until Keep: the profile still has the person's own, so
        // an unplugged mic gets those back.)
        if (DeviceHub.has(k)) DeviceHub.lend(k, v)
    }
    function putBack() { if (device !== "") DeviceHub.end_test(device); applied = false }
    function fail(why) { MicTest.forget(); putBack(); trouble = why; step = "problem" }

    function start() {
        if (state_.ownMuted || state_.shut) { fail(qsTr("Your mic is muted. Unmute it and try again.")); return }
        if (!heard_) { fail(other ? qsTr("Your apps hear the other mic right now, so I can't listen to this one. Close this, press \"Let them hear this one\", then try again.") : qsTr("I can't listen to this mic right now. Unplug it, plug it in again, and try once more.")); return }
        heard = { quiet: [], type: [], talk: [] }
        device = DeviceHub.current_id
        change("gate.on", 0); change("suppressor.on", 0)
        go("quiet")
    }
    function go(s) {
        gone = 0; step = s
        if (s === "talk") putBack()
        if (s === "talk" || s === "again") {
            const out = SoundHub.heard_on()
            // Before and after are compared at the same loudness, whatever the
            // Mixer's slider is at.
            MicTest.mixer_level(1)
            MicTest.listening_level(SoundHub.level_on(out))
            if (!MicTest.record(SoundHub.mic_sound(SoundHub.beacn_mic(DeviceHub.current_serial())), out, demo)) { fail(MicTest.problem); return }
        }
    }
    function done() {
        if (step === "quiet") go("type")
        else if (step === "type") go("talk")
        else {
            // (Only recorded for now: it plays when asked to.)
            if (MicTest.state === "recording") MicTest.stop()
            if (MicTest.state === "playing") MicTest.stop()
            if (MicTest.problem !== "") { fail(MicTest.problem); return }
            if (step === "again") { step = "compare"; return }
            const now = {}
            for (const k of ["gate.on", "gate.threshold", "suppressor.on", "suppressor.amount", "mic.output_gain", "mic.gain", "compressor.on", "compressor.makeup"]) now[k] = DeviceHub.has(k) ? val(k) : null
            const room = {}
            for (const k of ["gate.threshold", "suppressor.amount", "mic.output_gain", "mic.gain"]) room[k] = DeviceHub.has(k) ? JSON.parse(DeviceHub.spec(k)) : null
            plan = advise(heard, now, room)
            if (plan.trouble === "voice") fail(qsTr("I couldn't hear you well enough over the room. Sit closer to the mic, talk the way you normally do, and try again."))
            else step = "advice"
        }
    }
    function tryIt() { for (const c of plan.changes) change(c.key, c.to); applied = true; go("again") }
    function keep() { DeviceHub.keep_lent(device); applied = false; close(); kept() }

    // ---- What was heard, and what that calls for --------------------------
    // Nothing but arithmetic, so it can be tested. `heard`: levels as the
    // meters give them. `now`: the settings; `room`: their smallest, largest
    // and step.
    function part(list, share) { const s = list.slice().sort((a, b) => a - b); return s.length === 0 ? -60 : s[Math.min(s.length - 1, Math.floor(s.length * share))] }
    function advise(heard, now, room) {
        const dB = (l) => l.map((v) => v * 60 - 60)
        const quiet = dB(heard.quiet), type = dB(heard.type), talk = dB(heard.talk)
        const hum = part(quiet, 0.8), keys = Math.max(hum, part(type, 0.95)), voice = part(talk, 0.9)
        if (quiet.length < 20 || talk.length < 40 || voice < -45 || voice < hum + 10) return { changes: [], hard: false, trouble: "voice" }
        // The softer parts of what was said, without the pauses.
        const soft = part(talk.filter((v) => v > Math.max(hum + 3, voice - 25)), 0.2)
        const fit = (k, v) => { const r = room[k], s = r.step > 0 ? r.step : 1; return Math.max(r.min, Math.min(r.max, Math.round(v / s) * s)) }
        const out = []
        let hard = false, input = 0
        // Loud moments around -12 dB suit voice chat and streams alike.
        const aim = -12
        if (voice < aim - 5 || voice > aim + 5) {
            let need = aim - voice
            if (now["mic.output_gain"] !== null) {
                const to = fit("mic.output_gain", now["mic.output_gain"] + need)
                need -= to - now["mic.output_gain"]
                if (to !== now["mic.output_gain"]) out.push({ key: "mic.output_gain", what: aim > voice ? "louder" : "softer", from: now["mic.output_gain"], to: to })
            }
            // What's left comes from the mic itself, a little at most.
            if (Math.abs(need) > 2 && now["mic.gain"] !== null) {
                const to = fit("mic.gain", now["mic.gain"] + Math.max(-8, Math.min(6, need)))
                input = to - now["mic.gain"]
                if (input !== 0) out.push({ key: "mic.gain", what: out.length > 0 ? "" : aim > voice ? "louder" : "softer", from: now["mic.gain"], to: to })
            }
        }
        // The gate listens before the mic makes things louder.
        if (keys > -57 && now["gate.threshold"] !== null) {
            const added = (now["mic.output_gain"] || 0) + (now["compressor.on"] === 1 ? now["compressor.makeup"] || 0 : 0)
            const above = keys - added + 4, below = soft - added - 3
            hard = above > below
            const to = fit("gate.threshold", Math.max(-75, Math.min(above, below) + input))
            if (now["gate.on"] !== 1 || Math.abs(to - now["gate.threshold"]) >= 3) out.push({ key: "gate.threshold", what: "gate", from: now["gate.on"] === 1 ? now["gate.threshold"] : null, to: to }, { key: "gate.on", what: "", from: now["gate.on"], to: 1 })
        }
        // The more of the room there is under a voice, the more to take out.
        // (Never all of it: that makes a voice flat.)
        if (hum > -57 && now["suppressor.amount"] !== null) {
            const to = fit("suppressor.amount", Math.round(Math.max(30, Math.min(80, 105 - (voice - hum))) / 5) * 5)
            if (now["suppressor.on"] !== 1 || Math.abs(to - now["suppressor.amount"]) >= 10) out.push({ key: "suppressor.amount", what: "noise", from: now["suppressor.on"] === 1 ? now["suppressor.amount"] : null, to: to }, { key: "suppressor.on", what: "", from: now["suppressor.on"], to: 1 })
        }
        return { changes: out, hard: hard, trouble: "" }
    }
    function sayWhat(c) {
        return c.what === "louder" ? qsTr("Make you louder. You're a bit quiet for other people.") : c.what === "softer" ? qsTr("Make you a little quieter, so loud moments don't crackle.")
            : c.what === "gate" ? qsTr("Close the mic between your words, so your keyboard stays out.") : c.what === "noise" ? qsTr("Take the hum of your room out from under your voice.") : ""
    }
    function sayWhere(c) {
        const name = { "mic.output_gain": qsTr("To computer"), "mic.gain": qsTr("Input gain"), "gate.threshold": qsTr("Noise gate"), "suppressor.amount": qsTr("Noise removal") }[c.key]
        const n = (v) => Math.round(v * 10) / 10
        return qsTr("%1: %2 now, %3 then").arg(name).arg(c.from === null ? qsTr("off") : n(c.from)).arg(n(c.to))
    }

    // ---- Listening --------------------------------------------------------
    property real made: 0              // a pretend mic's level
    readonly property real sound: demo ? made : level
    function pretend() {
        const t = gone
        made = step === "quiet" ? 0.16 + 0.02 * Math.sin(t * 9) : step === "type" ? (Math.sin(t * 23) > 0.6 ? 0.42 : 0.17)
             : (Math.sin(t * 1.1) + 0.6 * Math.sin(t * 0.43 + 1) > -0.35 ? 0.60 + 0.08 * Math.sin(t * 7.3) + 0.05 * Math.sin(t * 12.1) : 0.16)
    }
    Timer {
        interval: 50; repeat: true; running: p.visible && p.listening
        onTriggered: {
            if (p.step === "talk" || p.step === "again") {
                MicTest.tick()
                if (MicTest.state !== "recording") { p.done(); return }
                // The clock waits until the recording really runs.
                if (MicTest.filled === 0) return
            }
            p.gone += 0.05 * p.pace
            if (p.demo) p.pretend()
            // (The first second is for the mic to settle and the person to
            // read what to do.)
            if (p.gone > 1.5 && p.sound >= 0 && p.heard[p.step]) p.heard[p.step].push(p.sound)
            if (p.gone >= p.lasts[p.step]) p.done()
        }
    }
    Connections {
        target: DeviceHub
        function onCurrent_idChanged() {
            if (p.visible && p.step !== "ready" && p.step !== "problem" && DeviceHub.current_id !== p.device) p.fail(qsTr("The mic was unplugged or changed, so the check stopped."))
        }
    }
    Connections { target: Qt.application; function onAboutToQuit() { p.close() } }
    // A recording being played.
    Timer { interval: 50; repeat: true; running: p.visible && p.step === "compare"; onTriggered: { MicTest.mixer_level(1); MicTest.listening_level(SoundHub.level_on(SoundHub.heard_on())); MicTest.tick() } }
    function hear(which) {
        if (MicTest.state === "playing" && MicTest.playing === which) { MicTest.stop(); return }
        const out = SoundHub.heard_on()
        MicTest.mixer_level(1); MicTest.listening_level(SoundHub.level_on(out)); MicTest.play_on(out); MicTest.play(which)
    }
    // However it ends, nothing stays behind that wasn't kept.
    onClosed: { MicTest.forget(); putBack(); step = "ready" }
    onOnScreenChanged: if (!onScreen && visible) close()

    Overlay.modal: Rectangle { color: Qt.alpha("#000000", 0.5) }
    background: Rectangle { radius: Look.px(18); color: Look.c.panel; border.width: 2; border.color: Look.c.accent }
    contentItem: Flickable {
        id: flick
        clip: true; contentWidth: width; contentHeight: col.height + 8; boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: flick.contentHeight > flick.height + 1 ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
        Column {
            id: col
            // (Room for the ring round a button at the edge.)
            x: 4; y: 4; width: flick.width - 8 - (flick.contentHeight > flick.height + 1 ? Look.px(14) : 0); spacing: Look.px(16)
            EasyText {
                objectName: "check:title"
                width: parent.width; wrapMode: Text.WordWrap; size: 24; font.weight: Font.ExtraBold; Accessible.role: Accessible.Heading; Accessible.name: text
                text: p.step === "ready" ? qsTr("Check my mic for me") : p.step === "quiet" ? qsTr("1 of 3: be quiet") : p.step === "type" ? qsTr("2 of 3: type on your keyboard")
                    : p.step === "talk" ? qsTr("3 of 3: now talk") : p.step === "again" ? qsTr("Say the same again") : p.step === "problem" ? qsTr("That didn't work")
                    : p.step === "compare" ? qsTr("Which one do you like?") : p.plan.changes.length > 0 ? qsTr("This is what I'd change") : qsTr("Your mic is fine as it is")
            }
            EasyText {
                objectName: "check:says"
                width: parent.width; wrapMode: Text.WordWrap; size: 16; color: p.step === "problem" ? Look.c.bad : Look.c.dim
                text: p.step === "ready" ? qsTr("Three short steps: be quiet, type a bit, then talk. After that I tell you what I'd change, and you hear the difference before you decide. Your voice stays on this computer and is forgotten when you close this.")
                    : p.step === "quiet" ? qsTr("Say nothing for a moment. I'm listening to your room.") : p.step === "type" ? qsTr("Type the way you do when you play or chat, without talking.")
                    : p.step === "talk" ? qsTr("Tell me what you did today, the way you talk to your friends.") : p.step === "again" ? qsTr("The changes are on. Talk like you did before, so you can compare.")
                    : p.step === "problem" ? p.trouble : p.step === "compare" ? qsTr("Listen to both. Nothing stays unless you press Keep.")
                    : p.plan.changes.length > 0 ? qsTr("Nothing is changed yet.") : qsTr("You're loud enough, and there's little noise around you. I'd leave everything alone.")
            }
            Column {
                visible: p.listening; width: parent.width; spacing: Look.px(10)
                EasyVoice { width: parent.width; height: Look.px(56); bars: Math.max(1, Math.floor(width / 8)); level: Math.max(0, p.sound) }
                Rectangle { objectName: "check:bar"; width: parent.width; height: Look.px(8); radius: height / 2; color: Look.c.well
                    Rectangle { width: parent.width * Math.min(1, p.gone / (p.lasts[p.step] || 1)); height: parent.height; radius: height / 2; color: Look.c.accent } }
            }
            Repeater {
                model: p.step === "advice" || p.step === "compare" ? p.plan.changes.filter((c) => c.what !== "" || c.key === "mic.gain") : []
                Column {
                    required property var modelData
                    width: col.width; spacing: 2
                    EasyText { visible: text !== ""; width: parent.width; wrapMode: Text.WordWrap; size: 16; strong: true; text: p.sayWhat(parent.modelData) }
                    EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: p.sayWhere(parent.modelData) }
                }
            }
            EasyText { visible: p.plan.hard && (p.step === "advice" || p.step === "compare"); width: parent.width; wrapMode: Text.WordWrap; size: 14
                text: qsTr("Your keyboard is nearly as loud as your softest words, so some of it will still come through. Moving the mic closer to your mouth helps more than any setting.") }
            Flow {
                visible: p.step === "compare"; width: parent.width; spacing: Look.px(10)
                EasyButton { objectName: "check:before"; height: Look.px(48); icon: "play"; readonly property bool on: MicTest.state === "playing" && MicTest.playing === 1
                    text: on ? qsTr("Stop") : qsTr("Before"); border.color: on ? Look.c.accent : Look.c.line; onClicked: p.hear(1) }
                EasyButton { objectName: "check:after"; height: Look.px(48); icon: "play"; readonly property bool on: MicTest.state === "playing" && MicTest.playing === 0
                    text: on ? qsTr("Stop") : qsTr("After"); border.color: on ? Look.c.accent : Look.c.line; onClicked: p.hear(0) }
            }
            Flow {
                width: parent.width; spacing: Look.px(10)
                EasyButton {
                    id: next_
                    objectName: "check:next"
                    visible: !p.listening && !(p.step === "advice" && p.plan.changes.length === 0)
                    height: Look.px(48); kind: "main"; icon: p.step === "compare" ? "check" : p.step === "problem" ? "" : "mic"
                    text: p.step === "ready" ? qsTr("Start, and be quiet") : p.step === "advice" ? qsTr("Put it on and talk once more") : p.step === "compare" ? qsTr("Keep it") : qsTr("Try again")
                    onClicked: p.step === "advice" ? p.tryIt() : p.step === "compare" ? p.keep() : p.start()
                }
                EasyButton { objectName: "check:no"; height: Look.px(48); text: p.applied ? qsTr("Undo, back to how it was") : p.listening ? qsTr("Stop") : qsTr("Close"); onClicked: p.close() }
            }
        }
    }
}

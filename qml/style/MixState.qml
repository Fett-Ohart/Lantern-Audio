// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The mixer's channels and routing, shared by the Mixer, Channel and Routing
// pages so a change on one shows on the others at once.
//
// The names, routing, faders, mutes, colours, fader links and knob and
// press choices are saved (sound.json); the sound ones, when
// sound devices are on in Settings, drive PipeWire through SoundHub. The
// meters' "activity" and the demo apps are pretend data for demo mode.
pragma Singleton
import QtQuick
import LanternAudio

QtObject {
    id: mix

    // The channel the Channel page is showing.
    property int selected: 1

    property ListModel chans: ListModel {
        ListElement { name: "Main Out"; you: 0.72; stream: 0.80; youMuted: false; streamMuted: false; linked: true; main: true; colorSlot: 0; knob: 0; press: 0; activity: 0.8 }
        ListElement { name: "Mic"; you: 0.82; stream: 0.82; youMuted: true; streamMuted: false; linked: true; main: false; colorSlot: 1; knob: 0; press: 0; activity: 0.35 }
        ListElement { name: "Chat"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 2; knob: 0; press: 0; activity: 0 }
        ListElement { name: "Music"; you: 0.66; stream: 0.66; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 3; knob: 1; press: 0; activity: 0.7 }
        ListElement { name: "Browser"; you: 0.40; stream: 0.40; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 4; knob: 0; press: 0; activity: 0.5 }
        ListElement { name: "Game"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 5; knob: 0; press: 1; activity: 0.75 }
        ListElement { name: "System"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 6; knob: 0; press: 0; activity: 0.15 }
        ListElement { name: "Extra 1"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 7; knob: 0; press: 0; activity: 0 }
        ListElement { name: "Extra 2"; you: 0.55; stream: 0.55; youMuted: false; streamMuted: false; linked: true; main: false; colorSlot: 8; knob: 0; press: 0; activity: 0 }
    }

    // Apps sending sound to each channel (pretend ones in demo mode).
    // (The pretend ones move between channels too: {id, name, channel, level,
    // muted}. One whose channel is away plays in System.)
    property var pretendApps: [
        { id: 1, name: qsTr("Music player"), channel: 3, level: 0.9, muted: false }, { id: 2, name: qsTr("Web browser"), channel: 4, level: 1, muted: false },
        { id: 3, name: qsTr("Your game"), channel: 5, level: 1, muted: false }, { id: 4, name: "Steam", channel: 5, level: 0.6, muted: false },
        { id: 5, name: qsTr("Voice chat"), channel: 2, level: 0.8, muted: false }, { id: 6, name: qsTr("Notifications"), channel: 6, level: 1, muted: false }]
    readonly property var demoLive: pretendApps.map((a) => gone[a.channel] ? Object.assign({}, a, { channel: gone[6] ? here.find((i) => i > 1) || 0 : 6 }) : a)
    function changePretend(id, what) { pretendApps = pretendApps.map((a) => a.id === id ? Object.assign({}, a, what) : a) }
    readonly property var demoApps: [[qsTr("Desk headset"), qsTr("Speakers")], [qsTr("Lantern mic"), qsTr("Webcam mic")]]
        .concat([2, 3, 4, 5, 6, 7, 8].map((i) => demoLive.filter((a) => a.channel === i).map((a) => a.name)))
    property var noApps: [[], [], [], [], [], [], [], [], []]

    // Real apps playing sound, from SoundHub: [{id, name, channel}].
    readonly property var liveApps: {
        try { var a = JSON.parse(SoundHub.apps_json); return Array.isArray(a) ? a : [] } catch (e) { return [] }
    }
    // How loud each app is right now, {id: 0 to 1}: up at once, and gently
    // down, like the other meters.
    property var appLevels: ({})
    function hearApps(text, still) {
        let now
        try { now = JSON.parse(text) } catch (e) { now = {} }
        const out = {}
        for (const id in now) out[id] = Math.min(1, Number(now[id]) || 0)
        if (!still) for (const id in appLevels) { const l = appLevels[id] - 0.025; if (l > (out[id] || 0)) out[id] = l }
        if (Object.keys(out).length > 0 || Object.keys(appLevels).length > 0) appLevels = out
    }
    // Demo mode's.
    function pretendToHear(clock) {
        const out = {}
        for (const a of demoLive) if (!a.muted) out[a.id] = a.level * [0.7, 0.5, 0.8, 0.6, 0.45, 0.2][a.id - 1] * (0.75 + 0.15 * Math.sin(clock * (2.3 + a.id * 0.6)) + 0.1 * Math.sin(clock * (6.1 + a.id)))
        appLevels = out
    }
    function appLevel(id) { return appLevels[id] || 0 }
    // The real apps' names, per channel (none when sound devices are off).
    readonly property var liveAppNames: {
        var out = [[], [], [], [], [], [], [], [], []]
        for (var i = 0; i < liveApps.length; i++) {
            var a = liveApps[i]
            if (a.channel >= 2 && a.channel <= 8) out[a.channel].push(String(a.name))
        }
        return out
    }
    function appsShown(demo) { return demo ? demoApps : liveAppNames }

    // What pressing a knob, and the button under it on a Mix Create, mutes.
    // src/mix_surface.rs holds the same lists in the same order. "Stream" is
    // everything other people hear: the Stream mix, voice chat and the
    // recordings (on Main Out, only the Stream mix). Main Out has only the
    // first three.
    readonly property var knobChoices: [qsTr("Knob: mute all"), qsTr("Knob: mute stream"), qsTr("Knob: mute yours"), qsTr("Knob: stream only"), qsTr("Knob: chat only"), qsTr("Knob: recordings")]
    readonly property var pressChoices: [qsTr("Button: stream"), qsTr("Button: all"), qsTr("Button: yours"), qsTr("Button: stream only"), qsTr("Button: chat only"), qsTr("Button: recordings")]
    readonly property var mainKnob: knobChoices.slice(0, 3)
    readonly property var mainPress: pressChoices.slice(0, 3)
    readonly property string pressHelp: qsTr("What pressing a knob on a Mix or Mix Create mutes, and the button under it on a Mix Create. Stream means everything other people hear: the Stream mix, voice chat and the recordings. Stream only, chat only and recordings mute just that one. On Main Out, mute all silences everything, and stream is just the Stream mix. Shortcut keys that mute a channel \"as its Button setting says\" follow this Button setting, with or without a Mix.")

    // Each channel's extra mutes, one letter each: everywhere, only the
    // Stream mix, only voice chat, only the recordings.
    // The mixer's mutes only reach other programs while Lantern's channels
    // are on.
    property bool working: ["on", "starting", "restarting"].indexOf(SoundHub.state) >= 0
    property var quiet: ["0000", "0000", "0000", "0000", "0000", "0000", "0000", "0000", "0000"]
    // The channels on a Mix's or Mix Create's knobs, in order, and which of
    // them keep their knob on every page.
    property var deck: [0, 6, 1, 2, 3, 4, 5, 7, 8]
    property var deckLock: [false, false, false, false, false, false, false, false, false]
    readonly property int maxLocked: 3
    // Channels the person took away (never Main Out or Mic). Their settings
    // stay for when they're added again.
    property var gone: [false, false, false, false, false, false, false, false, false]
    // Channels that work like the others but aren't in the row.
    property var hidden: [false, false, false, false, false, false, false, false, false]
    onHiddenChanged: changed()
    // Those the person said it's fine to have something playing in.
    property var fine: [false, false, false, false, false, false, false, false, false]
    onFineChanged: changed()
    function show(i) { if (fine[i]) leaveHidden(i, false); if (hidden[i]) hidden = hidden.map((h, k) => h && k !== i) }
    function leaveHidden(i, on) { fine = fine.map((f, k) => k === i ? on : f) }
    readonly property var here: [0, 1, 2, 3, 4, 5, 6, 7, 8].filter((i) => !gone[i])
    // The knobs' list without them.
    readonly property var knobs: deck.filter((i) => !gone[i])
    onGoneChanged: { if (gone[selected]) selected = 0; changed() }
    function setGone(i, on) {
        if (i < 2 || gone[i] === on) return
        const g = gone.slice()
        g[i] = on
        gone = g
        show(i)
    }
    // The channels as the pages show them, Main Out first. Dragging one
    // changes only this; its number and settings stay.
    property var order: [0, 6, 1, 2, 3, 4, 5, 7, 8]
    readonly property var shown: order.filter((i) => !gone[i] && !hidden[i])
    onOrderChanged: changed()
    // Put a channel at a place among the ones that show (1 is the first after
    // Main Out). A Mix's knobs go along while they're in the same order.
    function placeChannel(i, at) {
        const from = shown.indexOf(i), to = Math.max(1, Math.min(shown.length - 1, at))
        if (from < 1 || from === to) return false
        const same = knobs.filter((c) => !hidden[c]).join() === shown.join()
        const row = shown.filter((c) => c !== i)
        row.splice(to, 0, i)
        order = row.concat(order.filter((c) => gone[c] || hidden[c]))
        if (same) deck = rowDeck.filter((c) => deck.indexOf(c) >= 0)
        return true
    }
    function nudge(i, by) { return placeChannel(i, shown.indexOf(i) + by) }

    // ---- A channel more, or fewer ----------------------------------------
    readonly property int spare: 9 - shown.length
    readonly property var factory: ["Main Out", "Mic", "Chat", "Music", "Browser", "Game", "System", "Extra 1", "Extra 2"] // not text
    // The ones there's a ready place for, by name (their old settings and
    // name come back with them).
    readonly property var waiting: ({ n: names, v: [2, 3, 4, 5, 6, 7, 8].filter((i) => hidden[i] || gone[i] && (i < 7 || chans.get(i).name !== factory[i])).map((i) => ({ i: i, name: chans.get(i).name })) }).v
    // Whether a channel holds something of the person's own.
    readonly property var firstLevels: [0.72, 0.82, 0.55, 0.66, 0.40, 0.55, 0.55, 0.55, 0.55]
    // (Lantern puts every channel at full when it starts looking after the
    // sound, so that isn't the person's own. What's saved comes back with its
    // parts in another order, so the extras are compared one by one.)
    function untouchedLevel(i) { const v = chans.get(i).you; return Math.abs(v - firstLevels[i]) <= 0.005 || v >= 0.995 }
    function plainExtras(i) { const p = plainFx().ch[i], f = fx.ch[i]; return !p || !f || Object.keys(p).every((k) => JSON.stringify(f[k]) === JSON.stringify(p[k])) }
    function touched(i) { return i > 1 && (!untouchedLevel(i) || chans.get(i).name !== factory[i] || inputOf(i) !== "" || !plainExtras(i)) }
    // Where a new one goes: a place nobody has used yet, if there is one.
    // Else a hidden one that nothing plays in or belongs to.
    // (One with a mute or a tick changed was meant for something, and what
    // plays in it may be private.)
    readonly property int portIn: { try { const p = JSON.parse(SoundHub.port_json).inChannel; return p > 1 ? p : -1 } catch (e) { return -1 } }
    readonly property bool portHere: { try { return JSON.parse(SoundHub.port_json).found === true } catch (e) { return false } }
    function plainWays(i) { const c = chans.get(i); return quiet[i] === "0000" && !c.youMuted && !c.streamMuted && routed(0, i) && routed(1, i) }
    function idle(i) { return hidden[i] && !touched(i) && plainWays(i) && portIn !== i && !liveApps.some((a) => a.channel === i) && !SoundHub.remembers(i) && Recording.pads_channel !== i && !(surround && surroundTo === i) }
    readonly property var places9: [7, 8, 4, 3, 2, 5, 6]
    readonly property int freshPlace: ({ n: names, f: fx, v: (places9.find((i) => gone[i] && !touched(i)) ?? places9.find((i) => idle(i)) ?? places9.find((i) => gone[i])) ?? -1 }).v
    // Make one. `slot` is a ready one's number, or -1 for a new one, which
    // starts plain in the place least likely to be missed. Gives its number,
    // or -1 when all nine are there.
    // `from`: the channels its apps play in now. What the stream doesn't hear
    // there stays private here, in every setup.
    function addChannel(name, slot, from) {
        const heard = (from || []).every((c) => routed(1, c) && !mutedIn(c, "stream") && !isQuiet(c, 1))
        const chat = (from || []).every((c) => routed(2, c) && !mutedIn(c, "stream") && !isQuiet(c, 2))
        const made = slot > 1 ? slot : freshPlace
        if (made < 0) return -1
        const fresh = made !== slot
        if (fresh) {
            // At full if the channel its apps come from is, or they'd get
            // much quieter by moving.
            const at = (side) => (from || []).length > 0 && from.every((c) => chans.get(c)[side] >= 0.995) ? 1 : 0.55
            const plain = { you: at("you"), stream: at("stream"), youMuted: false, streamMuted: false, linked: true, knob: 0, press: 0, colorSlot: made }
            for (const k in plain) chans.setProperty(made, k, plain[k])
            const q = quiet.slice(); q[made] = "0000"; quiet = q
            const f = JSON.parse(JSON.stringify(fx)); f.ch[made] = plainFx().ch[made]; fx = f
            for (let r = 0; r < routes.count; r++) setRouted(r, made, r < 2)
            if (inputOf(made) !== "") SoundHub.pick_input(made, "")
            SoundHub.forget_apps_of(made)
            pretendApps = pretendApps.map((a) => a.channel === made ? Object.assign({}, a, { channel: 6 }) : a)
        }
        if (!heard) setRouted(1, made, false)
        if (!chat) setRouted(2, made, false)
        rename(made, name)
        // Last in the row, on the screen and on the knobs.
        order = order.filter((c) => c !== made).concat([made])
        deck = deck.filter((c) => c !== made).concat([made])
        setGone(made, false)
        show(made)
        // At once, so an app can move there right after this.
        sender.stop()
        SoundHub.update_mixer(JSON.stringify(snapshot()))
        SoundHub.channel_added(made, fresh, (from || []).join())
        return made
    }
    // Back to what a new person has; the rest can be added again.
    readonly property var basics: [0, 6, 1, 5]
    readonly property bool more: shown.some((i) => basics.indexOf(i) < 0)
    // Would taking these channels away let others hear what they can't hear
    // now? Their apps go to System, or to the first one left (as
    // src/sound_graph.rs, stand_in). That channel, or -1. `back`: those that
    // return at the same time. Every setup counts, not only this one: asked
    // when the button is pressed.
    property bool leaksElsewhere: false
    function leaksInto(list, back) {
        const left = [2, 3, 4, 5, 6, 7, 8].filter((i) => (!gone[i] || (back || []).indexOf(i) >= 0) && list.indexOf(i) < 0)
        const to = left.indexOf(6) >= 0 ? 6 : left.find((i) => !hidden[i] || (back || []).indexOf(i) >= 0) ?? left[0] ?? -1
        if (to < 0) return -1
        const hears = (r, c) => routed(r, c) && !mutedIn(c, "stream") && !isQuiet(c, r)
        const now = list.some((c) => c > 1 && !gone[c] && [1, 2].some((r) => hears(r, to) && !hears(r, c)))
        leaksElsewhere = !now && SoundHub.leaks_elsewhere(list.join(), (back || []).join()) >= 0
        return now || leaksElsewhere ? to : -1
    }
    function keepBasics() { gone = gone.map((g, i) => basics.indexOf(i) < 0 && !hidden[i]) }

    // To a typed level a little at a time, so it never jumps at anybody.
    // (Here, so it goes on whichever page shows.)
    property var glides: ({})
    function glideTo(i, v) { const g = Object.assign({}, glides); g[i] = { goal: Math.max(0, Math.min(1, v)), was: chans.get(i).you }; glides = g }
    function stopGlide(i) { if (glides[i] === undefined) return; const g = Object.assign({}, glides); delete g[i]; glides = g }
    property Timer glider: Timer {
        interval: 40; repeat: true; running: Object.keys(mix.glides).length > 0
        onTriggered: Object.keys(mix.glides).forEach((k) => {
            const i = Number(k), g = mix.glides[k], at = mix.chans.get(i).you
            // Moved from somewhere else meanwhile: that wins.
            if (mix.gone[i] || Math.abs(at - g.was) > 0.001) { mix.stopGlide(i); return }
            const next = at < g.goal ? Math.min(g.goal, at + 0.02) : Math.max(g.goal, at - 0.02)
            mix.setLevel(i, "you", next)
            g.was = mix.chans.get(i).you
            if (next === g.goal) mix.stopGlide(i)
        })
    }

    // The channels apps and inputs can play into: [{i, name}]. Read again
    // when a name changes (`names` counts those).
    property int names: 0
    readonly property var places: ({ n: names, v: order.filter((i) => i > 1 && !gone[i]).map((i) => ({ i: i, name: chans.get(i).name })) }).v

    // Other inputs (a capture card, a second mic) played into channels.
    readonly property var inputs: { try { return JSON.parse(SoundHub.inputs_json) } catch (e) { return { list: [], picked: [] } } }
    function inputOf(i) { const p = inputs.picked.find((x) => x.channel === i); return p ? p.name : "" }
    // It may be loud, so it comes up in the person's ears a little at a time.
    function pickInput(i, name) {
        // (Half-way to another setup, it still comes up to what that has.)
        if (name !== "" && !mutedIn(i, "you") && fadeTo !== "") {
            const goal = JSON.stringify(fadeGoal()[0])
            chans.setProperty(i, "you", 0)
            goToSetup(goal, JSON.stringify(snapshot()), fadeDone)
        } else if (name !== "" && !mutedIn(i, "you")) {
            const g = Object.assign({}, goals), s = Object.assign({}, sets)
            if (g[i] === undefined) g[i] = chans.get(i).you
            s[i] = 0
            chans.setProperty(i, "you", 0)
            goals = g; sets = s
            glide.start()
            sender.stop()
            SoundHub.update_mixer(JSON.stringify(snapshot()))
        }
        return SoundHub.pick_input(i, name)
    }
    onQuietChanged: changed()
    onDeckChanged: changed()
    onDeckLockChanged: changed()

    function isQuiet(i, which) { return quiet[i].charAt(which) === "1" }
    function setQuiet(i, which, on) {
        var q = quiet.slice()
        q[i] = q[i].substring(0, which) + (on ? "1" : "0") + q[i].substring(which + 1)
        quiet = q
    }
    // Is the channel silent in Your mix, or in everything others hear?
    function mutedIn(i, which) {
        return isQuiet(i, 0) || chans.get(i)[which === "you" ? "youMuted" : "streamMuted"]
    }
    // A few words about a channel's extra mutes, or "".
    function quietText(i) {
        if (isQuiet(i, 0)) return qsTr("Muted everywhere")
        var out = []
        if (isQuiet(i, 1)) out.push(qsTr("Stream"))
        if (isQuiet(i, 2)) out.push(qsTr("Chat"))
        if (isQuiet(i, 3)) out.push(qsTr("Recordings"))
        return out.length ? out.join(", ") + qsTr(" muted") : ""
    }
    // A mute from the hardware (the numbers are src/mix_surface.rs's).
    function pressMute(i, what) {
        if (what === 0) {
            // Everywhere, and back to just how it was before. Muted by hand
            // in both mixes counts as muted everywhere, so this unmutes it.
            var c = chans.get(i)
            // (Main Out's Stream button covers only the Stream mix: it's
            // muted everywhere when voice chat and the recordings are too,
            // and they come back with the rest.)
            var both = c.youMuted && c.streamMuted && (i !== 0 || (isQuiet(0, 2) && isQuiet(0, 3)))
            if (i === 0 && (isQuiet(0, 0) || both)) { setQuiet(0, 2, false); setQuiet(0, 3, false) }
            if (!isQuiet(i, 0) && both) { if (i !== 1) chans.setProperty(i, "youMuted", false); chans.setProperty(i, "streamMuted", false) }
            else setQuiet(i, 0, !isQuiet(i, 0))
        }
        else if (what === 1) toggleMute(i, "stream")
        else if (what === 2) toggleMute(i, "you")
        else setOnly(i, what - 2)
    }
    // "Only" mutes: with everything others hear muted already, unmute that
    // part and keep the other parts muted.
    function setOnly(i, which) {
        if (mutedIn(i, "stream")) {
            splitAll(i)
            chans.setProperty(i, "streamMuted", false)
            for (var w = 1; w <= 3; w++) setQuiet(i, w, w !== which)
        }
        else setQuiet(i, which, !isQuiet(i, which))
    }
    // "Muted everywhere" as both mixes muted, before one of them changes.
    function splitAll(i) {
        if (!isQuiet(i, 0)) return
        setQuiet(i, 0, false)
        chans.setProperty(i, "youMuted", true)
        chans.setProperty(i, "streamMuted", true)
        // Main Out's "streamMuted" is only the Stream mix: voice chat and the
        // recordings stay muted by themselves.
        if (i === 0) { setQuiet(0, 2, true); setQuiet(0, 3, true) }
    }

    // The channels' extras (src/fx.rs holds the same names and limits):
    // each channel's EQ, noise gate and dipping while you talk, and the
    // Stream mix's limiter. Loudness in dB.
    readonly property var eqLabels: [qsTr("Bass"), qsTr("Low"), qsTr("Middle"), qsTr("Voice"), qsTr("Clear"), qsTr("Air")]
    readonly property real eqMin: -12
    readonly property real eqMax: 6
    // Our own starting points, by ear and common know-how.
    readonly property var eqPresets: [
        { name: qsTr("Flat"), eq: [0, 0, 0, 0, 0, 0] },
        { name: qsTr("More bass"), eq: [5, 2, 0, 0, 0, 0] },
        { name: qsTr("Clearer voices"), eq: [-6, -3, 0, 4, 2, 0] },
        { name: qsTr("Footsteps in games"), eq: [-5, -2, 0, 4, 5, 1] },
        { name: qsTr("Softer highs"), eq: [0, 0, 0, -2, -5, -6] },
        { name: qsTr("Late at night"), eq: [-9, -4, 0, 2, 0, -3] }
    ]
    function plainFx() {
        var ch = []
        for (var i = 0; i < 9; i++) ch.push({ clean: false, eq: [0, 0, 0, 0, 0, 0], gate: false, gateAt: -45, duck: false, duckBy: 12 })
        return { ch: ch, limit: false, limitAt: -6 }
    }
    property var fx: plainFx()
    // The surround output, and the channel it plays into (the same in every
    // setup).
    property bool surround: false
    property int surroundTo: 5
    onSurroundChanged: changed()
    onSurroundToChanged: changed()
    // Where it's heard: System or the first there is, once that one is gone
    // (as src/sound_graph.rs has it).
    readonly property int surroundAt: !gone[surroundTo] ? surroundTo : !gone[6] ? 6 : here.find((i) => i > 1 && !hidden[i]) ?? here.find((i) => i > 1) ?? 0
    function setSurround(i, on) { if (on) surroundTo = i; surround = on }
    onFxChanged: changed()
    // Change one of a channel's extras (i from 1), or the limiter's (i 0).
    function setFx(i, key, v) {
        var f = JSON.parse(JSON.stringify(fx))
        if (i === 0) f[key] = v; else f.ch[i][key] = v
        fx = f
    }
    function setBand(i, b, v) {
        var eq = fx.ch[i].eq.slice()
        eq[b] = Math.max(eqMin, Math.min(eqMax, Math.round(v * 2) / 2))
        setFx(i, "eq", eq)
    }
    // Which ready-made EQ a channel has, or -1 for its own.
    function eqPresetOf(i) { return eqPresets.findIndex((p) => p.eq.join() === fx.ch[i].eq.join()) }

    // How everything sounds where you listen: one choice for any headphones,
    // the same in every setup (its curves are SOUNDS in src/fx.rs).
    readonly property var sounds: [
        { id: "normal", name: qsTr("Normal"), about: qsTr("Just as it is. Pick another to change how everything sounds to you.") },
        { id: "bass", name: qsTr("More bass"), about: qsTr("Deeper music and bigger booms.") },
        { id: "voices", name: qsTr("Clearer voices"), about: qsTr("Easier to follow what people say.") },
        { id: "bright", name: qsTr("Brighter"), about: qsTr("More sparkle and small details.") },
        { id: "soft", name: qsTr("Softer"), about: qsTr("Takes the sharp edge off, for long evenings.") },
        { id: "less-boom", name: qsTr("Less boom"), about: qsTr("For headphones or rooms with too much bass.") }
    ]
    readonly property int soundAt: Math.max(0, sounds.findIndex((s) => s.id === SoundHub.hear_sound))
    readonly property string soundNote: soundAt === 0 ? sounds[0].about
        : qsTr("%1 Only you hear it, on whatever you listen on, while Lantern Audio is running.").arg(sounds[soundAt].about)
    // Sound devices from before it came: they need one restart.
    readonly property bool soundWaits: soundAt > 0 && SoundHub.hear_on && SoundHub.update_pending && SoundHub.state === "on"
    function pickSound(i) { SoundHub.set_hear(sounds[i].id, SoundHub.hear_strength, true) }
    function setSound(strength, on) { SoundHub.set_hear(SoundHub.hear_sound, strength, on) }
    // Headphones plugged into a Beacn device get that device's own EQ too:
    // never both without saying so.
    readonly property string beacnOut: ({ r: DeviceHub.revision, o: SoundHub.outputs_json, v: SoundHub.beacn_output(DeviceHub.current_serial()) }).v
    property bool pretendBeacnOut: false        // the self-test's
    readonly property bool deviceEq: ({ r: DeviceHub.revision, v: deviceEqNow() }).v
    function deviceEqNow() {
        const v = (k) => DeviceHub.has("headphones.eq." + k) ? DeviceHub.value("headphones.eq." + k) : 0
        const works = (on, by) => v(on) === 1 && Math.abs(v(by)) >= 0.5
        for (let b = 1; b <= 9; b++) if (["left", "right"].some((e) => works(e + ".band" + b + ".on", e + ".band" + b + ".gain"))) return true
        return ["bass", "mids", "treble"].some((k) => works(k + ".on", k + ".amount"))
    }
    readonly property bool twoEqs: soundAt > 0 && SoundHub.hear_on && deviceEq && (pretendBeacnOut || beacnOut !== "" && beacnOut === SoundHub.listen_on)
    // (Undo on Advanced's Headphones page brings it back.)
    function deviceEqOff() { DeviceHub.use_eq_preset("headphones", "Flat") }    // not text

    // Listen on the other device (each keeps its own volume).
    property int demoListen: 0         // demo mode's pretend pair
    function swapListening(demo) {
        if (demo) { demoListen = 1 - demoListen; return true }
        var level = SoundHub.swap_listening()
        if (level < 0) return false
        setOneLevel(0, "you", level)
        return true
    }

    // Your mix moved to another device by itself (one was plugged in or
    // unplugged) or by a pick, and that one has its own level.
    property Connections listenWatch: Connections {
        target: SoundHub
        function onListening_level(level) { mix.setOneLevel(0, "you", level) }
        function onStart_levels(you, stream) {
            JSON.parse(you).forEach((l, i) => mix.setOneLevel(i, "you", l))
            JSON.parse(stream).forEach((l, i) => mix.setOneLevel(i, "stream", l))
        }
    }

    // The knobs' list: add or take out a channel, move it, lock it.
    function onDeck(i) { return deck.indexOf(i) >= 0 }
    // Back to what the window shows: its channels, in its order.
    readonly property var rowDeck: shown.concat(order.filter((i) => shown.indexOf(i) < 0))
    readonly property bool deckAsRow: knobs.join() === rowDeck.filter((i) => !gone[i]).join() && lockedCount === 0
    function followRow() { deck = rowDeck; deckLock = deckLock.map(() => false) }
    function setOnDeck(i, on) {
        if (on === onDeck(i)) return
        deck = on ? deck.concat([i]) : deck.filter((c) => c !== i)
        if (!on && deckLock[i]) setDeckLock(i, false)
    }
    function moveOnDeck(i, by) {
        // Past any that are taken away.
        var next = knobs[knobs.indexOf(i) + by]
        if (knobs.indexOf(i) < 0 || next === undefined) return
        var at = deck.indexOf(i), to = deck.indexOf(next)
        var d = deck.slice()
        d.splice(at, 1)
        d.splice(to, 0, i)
        deck = d
    }
    readonly property int lockedCount: deckLock.filter((l, i) => l && !gone[i]).length
    function setDeckLock(i, on) {
        if (on && lockedCount >= maxLocked) return false
        var l = deckLock.slice()
        l[i] = on
        deckLock = l
        return true
    }

    // Mixes the channels can be sent to, and which channels go to each.
    // One letter per channel after Main Out: 1 = sent, 0 = not.
    property ListModel routes: ListModel {
        ListElement { name: qsTr("Your mix"); about: qsTr("What you hear"); on: "01111111" }
        ListElement { name: qsTr("Stream mix"); about: qsTr("What your audience hears"); on: "11111111" }
        ListElement { name: qsTr("Voice chat mic"); about: qsTr("What voice chat apps hear from you"); on: "10000000" }
        ListElement { name: qsTr("Recording 2"); about: qsTr("Extra track for recordings"); on: "11011100" }
        ListElement { name: qsTr("Recording 3"); about: qsTr("Extra track for recordings"); on: "00010000" }
    }

    // The same mixes in the words of who hears them, for the pages. (Apps
    // list them by the names above.)
    readonly property var whoNames: [qsTr("You"), qsTr("Your stream"), qsTr("Voice chat"), qsTr("Recording 2"), qsTr("Recording 3")]

    // Which mixes Lantern Link sends to the paired PC, one letter per mix
    // above: 1 = sent. The Stream mix by default.
    property string linkSends: "01000"
    function linkSent(r) { return linkSends.charAt(r) === "1" }
    function setLinkSent(r, on) { linkSends = linkSends.substring(0, r) + (on ? "1" : "0") + linkSends.substring(r + 1) }

    function clamp(v) { return Math.max(0, Math.min(1, v)) }

    // The Mic channel's fader for other people, and its mute there.
    readonly property real micOut: ({ n: names, v: chans.count > 1 ? chans.get(1).stream : 1 }).v
    readonly property bool micOutMuted: ({ n: names, q: quiet, v: chans.count > 1 && mutedIn(1, "stream") }).v
    // Every mic the computer has; Beacn's come first, `other` marks the rest.
    readonly property var mics: { try { return JSON.parse(SoundHub.mics_json || "[]") } catch (e) { return [] } }
    readonly property var otherMics: mics.filter((m) => m.other === true)
    readonly property bool otherPicked: SoundHub.other_mic !== ""
    // "None of these" has to mean none, so it's only offered where it does.
    readonly property bool canLetGo: otherPicked && !mics.some((m) => /beacn/i.test(m.name))
    // Whether the mixer's mic is the one of the device with this serial (its
    // level says nothing about any other).
    function micIsMine(serial) {
        if (mics.length - otherMics.length < 2 && !otherPicked && !SoundHub.mic_gone) return true
        return serial !== "" && SoundHub.mic_from !== "" && SoundHub.beacn_mic(serial) === SoundHub.mic_from
    }
    // The person picked a mic for the mixer ("" for none that isn't Beacn's).
    // One that isn't Beacn's is a device from then on, and the pages show it.
    function pickMic(name) {
        SoundHub.pick_mic(name)
        if (otherPicked && name === SoundHub.mic_from) DeviceHub.select("other:mic")
    }
    property Connections otherWatch: Connections {
        target: SoundHub
        function onOther_micChanged() { DeviceHub.other_mic_is(SoundHub.other_mic) }
    }
    property Connections voiceWatch: Connections {
        target: DeviceHub
        function onRevisionChanged() { SoundHub.set_voice(DeviceHub.other_voice()) }
    }
    // Whether this mic (a PipeWire node name) goes through the Mixer.
    function micThrough(node) { return SoundHub.state === "on" && node !== "" && node === SoundHub.mic_from }

    // Move one of a channel's two faders. When linked, the other one moves by
    // the same amount, as on the hardware.
    function setLevel(i, which, v) {
        var c = chans.get(i)
        v = clamp(v)
        var other = which === "you" ? "stream" : "you"
        if (c.linked) chans.setProperty(i, other, clamp(c[other] + v - c[which]))
        chans.setProperty(i, which, v)
    }
    // Move just one fader, whether or not the channel is linked (the
    // Listening volume: only how loud you hear, never the Stream mix).
    function setOneLevel(i, which, v) { chans.setProperty(i, which, clamp(v)) }
    function toggleMute(i, which) {
        // Muted everywhere: unmute just this one.
        splitAll(i)
        var k = which === "you" ? "youMuted" : "streamMuted"
        const muted = !chans.get(i)[k]
        chans.setProperty(i, k, muted)
    }
    // The button on the strip. Your own mic isn't sent to your headphones at
    // first (Routing's tick). Unmuting it here means you want to hear it. (A
    // knob or button on the device never adds it: on speakers it could howl.)
    function toggleHear(i) {
        toggleMute(i, "you")
        if (i === 1 && !chans.get(1).youMuted) setRouted(0, 1, true)
    }
    function setLinked(i, on) { chans.setProperty(i, "linked", on) }
    function rename(i, name) {
        // Cleaned exactly as SoundHub keeps it (invisible characters out,
        // emoji keep their joiners, half an emoji left by the length limit
        // dropped), so the page never shows a name that isn't kept.
        name = SoundHub.clean_channel_name(String(name).replace(/[\ud800-\udbff]$/, ""))
        if (name.length > 0) chans.setProperty(i, "name", name)
        return chans.get(i).name
    }
    // What the buttons under a channel's sliders do, and are doing now.
    function muteTip(name, which, muted, leftOut) {
        if (which === "you")
            return muted ? qsTr("What you hear. Muted now: click to hear %1.").arg(name)
                 : leftOut ? qsTr("What you hear. Your own voice isn't in it: switch it on for You under Who hears what.")
                 : qsTr("What you hear. Click to mute %1 in your headphones only.").arg(name)
        return muted ? qsTr("What your stream hears. Muted now: click to let it hear %1.").arg(name)
                     : qsTr("What your stream hears. Click to mute %1 for the stream only.").arg(name)
    }
    function linkTip(linked) { return linked ? qsTr("The two sliders move together. Click to move each by itself.") : qsTr("Each slider moves by itself. Click to move them together.") }
    // Your mix's ticks, for bindings that follow them.
    property string mineOn: routes.get(0).on
    property Connections mineWatch: Connections { target: mix.routes; function onDataChanged() { mix.mineOn = mix.routes.get(0).on } }

    function routed(r, ch) { return ch >= 1 && routes.get(r).on.charAt(ch - 1) === "1" }
    function setRouted(r, ch, on) {
        if (ch < 1) return
        var s = routes.get(r).on
        routes.setProperty(r, "on", s.substring(0, ch - 1) + (on ? "1" : "0") + s.substring(ch))
        // The mic in Your mix: the tick and the strip's headphones button
        // are one choice to people, so ticking it unmutes it there too.
        if (r === 0 && ch === 1 && on && chans.get(1).youMuted) chans.setProperty(1, "youMuted", false)
    }

    // What SoundHub keeps: the same keys as sound.json's "mixer".
    function snapshot() {
        var o = { names: [], you: [], stream: [], youMuted: [], streamMuted: [], routes: [], colors: [], linked: [], knob: [], press: [] }
        for (var i = 0; i < chans.count; i++) {
            var c = chans.get(i)
            o.names.push(c.name); o.you.push(c.you); o.stream.push(c.stream)
            o.youMuted.push(c.youMuted); o.streamMuted.push(c.streamMuted)
            o.colors.push(c.colorSlot); o.linked.push(c.linked); o.knob.push(c.knob); o.press.push(c.press)
        }
        for (var r = 0; r < routes.count; r++) o.routes.push(routes.get(r).on)
        o.quiet = quiet
        o.deck = deck
        o.deckLock = deckLock
        o.fx = fx
        o.surround = surround
        o.surroundTo = surroundTo
        o.gone = gone
        o.hidden = hidden
        o.fine = fine
        o.order = order
        // Not kept: tells SoundHub to take what gets louder in small steps.
        o.gentle = helped || Object.keys(goals).length > 0
        return o
    }
    // Put back what was saved. SoundHub has already checked every value.
    function load(text) {
        var o
        try { o = JSON.parse(text) } catch (e) { return }
        if (!o) return
        for (var i = 0; i < chans.count; i++) {
            if (o.names && typeof o.names[i] === "string") chans.setProperty(i, "name", o.names[i])
            if (o.you && typeof o.you[i] === "number") chans.setProperty(i, "you", o.you[i])
            if (o.stream && typeof o.stream[i] === "number") chans.setProperty(i, "stream", o.stream[i])
            if (o.youMuted && typeof o.youMuted[i] === "boolean") chans.setProperty(i, "youMuted", o.youMuted[i])
            if (o.streamMuted && typeof o.streamMuted[i] === "boolean") chans.setProperty(i, "streamMuted", o.streamMuted[i])
            if (o.colors && typeof o.colors[i] === "number") chans.setProperty(i, "colorSlot", o.colors[i])
            if (o.linked && typeof o.linked[i] === "boolean") chans.setProperty(i, "linked", o.linked[i])
            if (o.knob && typeof o.knob[i] === "number") chans.setProperty(i, "knob", o.knob[i])
            if (o.press && typeof o.press[i] === "number") chans.setProperty(i, "press", o.press[i])
        }
        if (Array.isArray(o.quiet) && o.quiet.length === 9) quiet = o.quiet
        if (Array.isArray(o.deck)) deck = o.deck
        if (Array.isArray(o.deckLock) && o.deckLock.length === 9) deckLock = o.deckLock
        if (o.fx && Array.isArray(o.fx.ch) && o.fx.ch.length === 9) fx = o.fx
        if (Array.isArray(o.gone) && o.gone.length === 9) gone = o.gone
        if (Array.isArray(o.hidden) && o.hidden.length === 9) hidden = o.hidden
        if (Array.isArray(o.fine) && o.fine.length === 9) fine = o.fine
        if (Array.isArray(o.order) && o.order.length === 9) order = o.order
        if (typeof o.surroundTo === "number" && o.surroundTo > 1 && o.surroundTo < 9) surroundTo = o.surroundTo
        if (typeof o.surround === "boolean") surround = o.surround
        for (var r = 0; r < routes.count; r++)
            if (o.routes && typeof o.routes[r] === "string") routes.setProperty(r, "on", o.routes[r])
    }

    // Another mixer setup: everything changes at once, except that whatever
    // gets louder in the person's own ears comes up a little at a time.
    property var goals: ({})
    property var sets: ({})
    // Something other than a hand on a fader is turning one up.
    property bool helped: false
    function showSetup(text) {
        if (text === "") return false
        endFade()
        glides = ({})
        const o = JSON.parse(text), up = {}, from = {}
        for (let i = 1; i < chans.count; i++) {
            const c = chans.get(i)
            const was = c.youMuted || isQuiet(i, 0) || !routed(0, i) ? 0 : c.you
            const on = !o.youMuted[i] && o.quiet[i].charAt(0) !== "1" && o.routes[0].charAt(i - 1) === "1"
            if (on && o.you[i] > was + 0.05) { up[i] = o.you[i]; o.you[i] = from[i] = was }
        }
        load(JSON.stringify(o))
        sets = from
        goals = up
        if (Object.keys(up).length > 0) glide.start()
        else glide.stop()
        sender.stop()
        // Gentle even when no fader moves: Main Out may be coming back.
        SoundHub.update_mixer(JSON.stringify(Object.assign(snapshot(), { gentle: true })))
        return true
    }
    property Timer glide: Timer {
        interval: 120; repeat: true
        onTriggered: {
            const left = Object.assign({}, mix.goals), sets = {}
            for (const i in left) {
                const now = mix.chans.get(Number(i)).you
                // Moved by hand meanwhile: that wins.
                if (Math.abs(now - mix.sets[i]) > 0.001) { delete left[i]; continue }
                const to = Math.min(left[i], now + 0.05)
                mix.chans.setProperty(Number(i), "you", to)
                sets[i] = mix.chans.get(Number(i)).you
                if (to >= left[i]) delete left[i]
            }
            mix.goals = left
            mix.sets = sets
            if (Object.keys(left).length === 0) stop()
        }
    }
    // "Crossfade when I switch mixer setups": the mixers still to show, one
    // a step (src/sound_graph.rs `crossfade` plans them), where it's going,
    // and a copy of the mixer as the last step left it, so anything changed
    // meanwhile (a fader, a mute, a tick; by hand, a knob, a shortcut key
    // or another program) wins.
    property var fadeSteps: []
    property string fadeTo: ""
    property var fadeShown: null
    // Steps down still to come in this plan, and taken so far in this
    // crossfade (planned again part-way, it doesn't start going down anew).
    property int fadeDown: 0
    property int fadeDone: 0
    function goToSetup(text, before, done) {
        if (text === "") return false
        if (!SoundHub.crossfade) return showSetup(text)
        let plan
        try { plan = JSON.parse(SoundHub.crossfade_steps(before, text, done || 0)) } catch (e) { plan = null }
        if (!plan || !plan.steps || plan.steps.length < 2) { endFade(); return showSetup(text) }
        goals = ({}); glides = ({}); glide.stop(); sender.stop()
        fadeTo = text; fadeShown = null; fadeSteps = plan.steps
        fadeDown = plan.down || 0; fadeDone = done || 0
        fader.interval = plan.every
        fadeStep()
        fader.start()
        return true
    }
    function endFade() { fader.stop(); fadeSteps = []; fadeTo = ""; fadeShown = null; fadeDown = 0; fadeDone = 0; stillOn() }
    // Copy into `goal` whatever is different now from `mark`: a fader to
    // where it was put, one letter of a tick or mute at a time. True if
    // anything was.
    function keepChanges(goal, now, mark) {
        let any = false
        const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)
        for (const k in now) {
            if (k === "gentle" || same(now[k], mark[k])) continue
            any = true
            const a = now[k], b = mark[k], g = goal[k]
            if (k === "fx" && a && b && g && typeof a === "object") {
                for (const f in a) {
                    if (same(a[f], b[f])) continue
                    if (Array.isArray(a[f]) && Array.isArray(b[f]) && Array.isArray(g[f]) && a[f].length === g[f].length)
                        for (let i = 0; i < a[f].length; i++) { if (!same(a[f][i], b[f][i])) g[f][i] = a[f][i] }
                    else g[f] = a[f]
                }
            } else if (k !== "deck" && Array.isArray(a) && Array.isArray(b) && Array.isArray(g) && a.length === b.length && a.length === g.length) {
                for (let i = 0; i < a.length; i++) {
                    if (same(a[i], b[i])) continue
                    if (typeof a[i] === "string" && typeof b[i] === "string" && typeof g[i] === "string" && a[i].length === b[i].length && a[i].length === g[i].length && k !== "names") {
                        let t = ""
                        for (let j = 0; j < a[i].length; j++) t += a[i].charAt(j) !== b[i].charAt(j) ? a[i].charAt(j) : g[i].charAt(j)
                        g[i] = t
                    } else g[i] = a[i]
                }
            } else goal[k] = a
        }
        return any
    }
    // Where the crossfade is going, with anything changed since the last
    // step kept as it was put. The second answer: something was.
    function fadeGoal() {
        const o = JSON.parse(fadeTo)
        const handled = fadeShown !== null && keepChanges(o, snapshot(), fadeShown)
        return [o, handled]
    }
    function fadeStep() {
        const [goal, handled] = fadeGoal()
        // Changed meanwhile: that wins at once and is kept. The rest still
        // glides there from where it is now (never jumping up, in any mix).
        if (handled) { goToSetup(JSON.stringify(goal), JSON.stringify(snapshot()), fadeDone); return }
        const m = fadeSteps[0]
        fadeSteps = fadeSteps.slice(1)
        if (fadeDown > 0) { fadeDown--; fadeDone++ }
        load(JSON.stringify(m))
        // (A copy: the mixer's own lists may be changed in place later.)
        fadeShown = JSON.parse(JSON.stringify(snapshot()))
        sender.stop()
        SoundHub.update_mixer(JSON.stringify(Object.assign(snapshot(), { gentle: true })))
        if (fadeSteps.length === 0) endFade()
    }
    property Timer fader: Timer { interval: 120; repeat: true; onTriggered: mix.fadeStep() }
    // The mixer to keep in a setup: one still coming up counts as there.
    function meant() {
        if (fadeTo !== "") return JSON.stringify(fadeGoal()[0])
        const o = snapshot()
        for (const i in goals) if (Math.abs(o.you[i] - sets[i]) <= 0.001) o.you[i] = goals[i]
        // A typed level on its way, with its stream fader if they're linked.
        for (const i in glides) {
            const by = glides[i].goal - o.you[i]
            if (Math.abs(o.you[i] - glides[i].was) > 0.001) continue
            o.you[i] = glides[i].goal
            if (chans.get(Number(i)).linked) o.stream[i] = clamp(o.stream[i] + by)
        }
        return JSON.stringify(o)
    }
    // Lantern Audio is closing: a fader still on its way up is saved where
    // it's going, not half-way. (The sound itself still gets there in steps.)
    function settle() {
        if (fadeTo !== "") {
            const goal = Object.assign(fadeGoal()[0], { gentle: true })
            endFade()
            SoundHub.update_mixer(JSON.stringify(goal))
            return JSON.stringify(goal)
        }
        if (Object.keys(goals).length === 0 && Object.keys(glides).length === 0 && !sender.running) return ""
        const text = meant()
        goals = ({}); glides = ({})
        glide.stop()
        sender.stop()
        SoundHub.update_mixer(text)
        return text
    }
    // (The crossfade starts from what's heard now, which may be on its way.)
    function switchSetup(name) { const now = JSON.stringify(snapshot()); return newSetup(SoundHub.switch_setup(name, meant()), now) }
    function deleteSetup() { const now = JSON.stringify(snapshot()); return newSetup(SoundHub.delete_setup(meant()), now) }
    // The setup picked last has the mic on for the stream or voice chat, and
    // the one before had it off: the page says so, until it's muted.
    property bool micCameOn: false
    // Whether the stream (1) or voice chat (2) hears the mic in a mixer. (Main
    // Out's Stream button is only for the stream.)
    function micOn(m, r) {
        return m.routes[r].charAt(0) === "1" && !m.streamMuted[1] && !(r === 1 && m.streamMuted[0])
            && [0, 1].every((i) => m.quiet[i].charAt(0) !== "1" && m.quiet[i].charAt(r) !== "1")
    }
    // (Not half-way through a crossfade, where the old setup's mutes last.)
    function stillOn() { if (micCameOn && fadeTo === "") { const m = snapshot(); if (![1, 2].some((r) => micOn(m, r))) micCameOn = false } }
    function newSetup(text, before) {
        const o = JSON.parse(before), to = text === "" ? o : JSON.parse(text)
        const done = goToSetup(text, before)
        micCameOn = DeviceHub.real_mic_mute !== 1 && [1, 2].some((r) => !micOn(o, r) && micOn(to, r))
        return done
    }
    function addSetup(name) { return SoundHub.add_setup(name, meant()) }

    // Send changes to SoundHub a few times a second while they keep coming,
    // so dragging a fader or turning a knob doesn't flood PipeWire but is
    // still heard as it moves.
    property bool ready: false
    property Timer sender: Timer { interval: 150; onTriggered: SoundHub.update_mixer(JSON.stringify(mix.snapshot())) }
    function changed() {
        stillOn()
        if (ready && !sender.running) sender.start()
    }
    property Connections chanWatch: Connections { target: mix.chans; function onDataChanged() { mix.names++; mix.changed() } }
    property Connections routeWatch: Connections { target: mix.routes; function onDataChanged() { mix.changed() } }
    // "Mute the mic" on a real Mic or Studio: the device has no mute of its
    // own, so SoundHub mutes the Beacn mic in PipeWire. It follows
    // DeviceHub.real_mic_mute, which covers every real Mic and Studio
    // plugged in whichever device the pages show (by hand, by a profile,
    // or when a device is read after being plugged in). -1 means none is
    // plugged in, and then SoundHub keeps the last saved choice.
    // Pretend devices only show it.
    function pushMicMute() {
        var m = DeviceHub.real_mic_mute
        if (m < 0) return
        if (m === 1) micCameOn = false
        SoundHub.set_mic_muted(m === 1)
    }
    property Connections muteWatch: Connections {
        target: DeviceHub
        function onReal_mic_muteChanged() { mix.pushMicMute() }
    }
    Component.onCompleted: { load(SoundHub.mixer_json); ready = true; sender.restart(); pushMicMute() }
}

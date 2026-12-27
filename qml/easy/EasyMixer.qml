// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// What the Simple view's Sound page shows and changes: the same channels as
// the Mixer page (MixState), called lanterns here, and the apps in them.
// It keeps nothing of its own, so the two views can't disagree.
import QtQuick
import LanternAudio

Item {
    id: m
    visible: false
    property bool demo: false

    // ---- Lanterns --------------------------------------------------------
    // The channels apps can play into, in the person's own order.
    readonly property var order: MixState.order.filter((i) => i > 1)
    readonly property var factory: MixState.factory
    // Counts changes of the mixer, for bindings that read it.
    property int seen: 0
    Connections { target: MixState.chans; function onDataChanged() { m.seen++ } }
    Connections { target: MixState.routes; function onDataChanged() { m.seen++ } }
    Connections { target: MixState; function onQuietChanged() { m.seen++ } function onGoneChanged() { m.seen++ } function onHiddenChanged() { m.seen++ } function onFineChanged() { m.seen++ } }

    // "System" says little to most people. The others keep the name they
    // have, which is also the one other programs show.
    function nameOf(i) {
        const n = MixState.chans.get(i).name
        if (n !== factory[i]) return n
        return i === 6 ? qsTr("Everything else") : n
    }
    // Kept as text first: the list of apps comes in anew several times a
    // second, and a new array each time would build every lantern again,
    // under the hand that is moving it.
    readonly property string lanternList: ({ n: seen, v: order.filter((i) => !MixState.gone[i] && !MixState.hidden[i]).join() }).v
    readonly property var lanterns: lanternList === "" ? [] : lanternList.split(",").map(Number)
    readonly property string placeList: ({ n: seen, v: JSON.stringify(order.filter((i) => !MixState.gone[i]).map((i) => ({ i: i, name: nameOf(i) }))) }).v
    readonly property var places: JSON.parse(placeList)

    // (Advanced can also mute a channel for the Stream mix alone.)
    function hears(i, who) { return MixState.routed(who === "you" ? 0 : 1, i) && !MixState.mutedIn(i, who) && (who === "you" || !MixState.isQuiet(i, 1)) }
    // Or only in voice chat or a recording (ticked so in Advanced).
    function elsewhere(i) { return [2, 3, 4].some((r) => MixState.routed(r, i) && !MixState.mutedIn(i, "stream") && !MixState.isQuiet(i, Math.min(r, 3))) }
    function look(i) {
        const c = MixState.chans.get(i), you = hears(i, "you"), stream = hears(i, "stream")
        return { name: nameOf(i), value: c.you, you: you, stream: stream, muted: !you && !stream && !elsewhere(i), alone: !c.linked }
    }
    function setVolume(i, v) { MixState.stopGlide(i); MixState.setLevel(i, "you", v) }
    function setHears(i, who, on) {
        if (hears(i, who) === on) return
        if (on) MixState.setRouted(who === "you" ? 0 : 1, i, true)
        if (on && who === "stream" && MixState.isQuiet(i, 1)) MixState.setQuiet(i, 1, false)
        if (MixState.mutedIn(i, who) === on) MixState.toggleMute(i, who)
    }
    // Main Out muted for the stream: then it hears nothing at all.
    readonly property bool streamSilent: ({ n: seen, v: MixState.mutedIn(0, "stream") || MixState.isQuiet(0, 1) }).v
    function wakeStream() { if (MixState.isQuiet(0, 1)) MixState.setQuiet(0, 1, false); if (MixState.mutedIn(0, "stream")) MixState.toggleMute(0, "stream") }
    // "Mute" is for everyone, and pressing it again puts back just what was
    // heard before.
    function flipMute(i) {
        if (hears(i, "you") || hears(i, "stream") || elsewhere(i)) { if (!MixState.isQuiet(i, 0)) MixState.setQuiet(i, 0, true); return }
        if (MixState.isQuiet(i, 0)) MixState.setQuiet(i, 0, false)
        if (!hears(i, "you") && !hears(i, "stream") && !elsewhere(i)) setHears(i, "you", true)
    }

    // ---- Apps ------------------------------------------------------------
    // One entry for each app: a browser that plays from three tabs is still
    // one app to people. [{key, name, channel, ids, levels, mutes, level, muted}];
    // level is its loudest one's, and it's muted when all of them are.
    readonly property var heardApps: {
        if (demo) return MixState.demoLive.map((a) => ({ key: a.name, name: a.name, channel: a.channel, ids: [a.id], levels: [a.level], mutes: [a.muted], level: a.level, muted: a.muted }))
        const out = []
        for (const a of MixState.liveApps) {
            const name = String(a.name), channel = a.channel >= 2 && a.channel <= 8 ? a.channel : 0
            const had = out.find((o) => o.name === name && o.channel === channel)
            if (had) { had.ids.push(a.id); had.levels.push(Number(a.level)); had.mutes.push(a.muted === true); had.level = Math.max(had.level, Number(a.level)); had.muted = had.muted && a.muted === true }
            else out.push({ key: name + "\n" + channel, name: name, channel: channel, ids: [a.id], levels: [a.level === undefined ? 1 : Number(a.level)], mutes: [a.muted === true], level: a.level === undefined ? 1 : Number(a.level), muted: a.muted === true })
        }
        return out
    }
    // While someone drags an app's slider their own value counts: the list
    // comes in anew several times a second, a little behind.
    property var held: ({})
    Timer { id: letGo; interval: 1500; onTriggered: m.held = ({}) }
    readonly property var apps: heardApps.map((a) => held[a.key] === undefined ? a : Object.assign({}, a, { level: held[a.key].at }))
    // Hidden channels something plays in, for the line that says so. As text
    // first, for the same reason as above: [{i, name, what}].
    readonly property string busyHidden: ({ n: seen, v: JSON.stringify(order.filter((i) => MixState.hidden[i] && !MixState.gone[i] && !MixState.fine[i]).map((i) => {
        return { i: i, name: nameOf(i), what: apps.filter((a) => a.channel === i).map((a) => a.name).concat(besides(i)).join(", ") }
    }).filter((h) => h.what !== "")) }).v
    // What plays in a channel besides apps: an input, the second port.
    function besides(i) {
        const input = MixState.inputOf(i), from = input === "" ? null : MixState.inputs.list.find((x) => x.name === input)
        return (from ? [from.label] : []).concat(MixState.portHere && MixState.portIn === i ? [qsTr("The PC on the second USB port")] : [])
    }
    readonly property var hiddenOnes: JSON.parse(busyHidden)
    readonly property var homeless: apps.filter((a) => a.channel === 0)
    // How loud an app is right now: its loudest sound's.
    function heard(app) { return app.ids.reduce((l, id) => Math.max(l, MixState.appLevel(id)), 0) }
    function appsIn(i) { return apps.filter((a) => a.channel === i) }
    function change(app, what) { MixState.changePretend(app.ids[0], what) }

    function setAppVolume(app, v) {
        const h = Object.assign({}, held)
        // Its sounds keep their differences: a quiet tab stays the quiet one.
        const from = held[app.key] || { levels: app.levels, top: Math.max(...app.levels) }
        h[app.key] = { at: v, levels: from.levels, top: from.top }
        held = h
        letGo.restart()
        if (demo) change(app, { level: v })
        else app.ids.forEach((id, k) => SoundHub.set_app_level(id, from.top > 0 && k < from.levels.length ? Math.min(1, from.levels[k] * v / from.top) : v))
    }
    // Which of an app's sounds were muted already when it was muted here:
    // those stay so. (Ones that started meanwhile come back: the sound
    // system starts them muted, as the app was.)
    property var kept: ({})
    function setAppMuted(app, on) {
        if (demo) { change(app, { muted: on }); return }
        const were = on ? [] : kept[app.name] || []
        if (on) kept[app.name] = app.ids.filter((id, k) => app.mutes[k])
        else delete kept[app.name]
        const all = app.ids.every((id) => were.indexOf(id) >= 0)
        app.ids.forEach((id) => { if (on || all || were.indexOf(id) < 0) SoundHub.set_app_mute(id, on) })
    }
    function moveApp(app, i) {
        if (i === app.channel) return
        if (demo) change(app, { channel: i })
        else app.ids.forEach((id) => SoundHub.move_app(id, i))
        MixState.show(i)
    }

    // ---- What you listen on ----------------------------------------------
    readonly property var outputs: {
        try { const a = JSON.parse(SoundHub.outputs_json); return Array.isArray(a) ? a : [] } catch (e) { return [] }
    }
    readonly property bool working: demo || SoundHub.state === "on"
    readonly property real allSound: ({ n: seen, v: MixState.chans.get(0).you }).v
    readonly property bool allMuted: ({ n: seen, v: MixState.mutedIn(0, "you") }).v
}

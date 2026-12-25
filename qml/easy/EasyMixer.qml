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
    // The channels apps can play into, in the order people look for them.
    // The two extra ones only show once they're in use.
    readonly property var order: [3, 4, 5, 2, 6, 7, 8]
    readonly property var factory: ({ 2: "Chat", 3: "Music", 4: "Browser", 5: "Game", 6: "System", 7: "Extra 1", 8: "Extra 2" }) // not text
    // Counts changes of the mixer, for bindings that read it.
    property int seen: 0
    Connections { target: MixState.chans; function onDataChanged() { m.seen++ } }
    Connections { target: MixState.routes; function onDataChanged() { m.seen++ } }
    Connections { target: MixState; function onQuietChanged() { m.seen++ } function onGoneChanged() { m.seen++ } }

    // A channel still called what it came with gets a plainer name; a name
    // someone gave it is theirs.
    function nameOf(i) {
        const n = MixState.chans.get(i).name
        if (n !== factory[i]) return n
        return i === 2 ? qsTr("Friends") : i === 5 ? qsTr("Games") : i === 6 ? qsTr("Everything else") : n
    }
    // Kept as text first: the list of apps comes in anew several times a
    // second, and a new array each time would build every lantern again,
    // under the hand that is moving it.
    readonly property string lanternList: ({ n: seen, v: order.filter((i) => !MixState.gone[i] && (i < 7 || MixState.inputOf(i) !== "" || (MixState.surround && MixState.surroundAt === i) || apps.some((a) => a.channel === i) || MixState.chans.get(i).name !== factory[i])).join() }).v
    readonly property var lanterns: lanternList === "" ? [] : lanternList.split(",").map(Number)
    readonly property string placeList: ({ n: seen, v: JSON.stringify(order.filter((i) => !MixState.gone[i]).map((i) => ({ i: i, name: nameOf(i) }))) }).v
    readonly property var places: JSON.parse(placeList)

    // (Advanced can also mute a channel for the Stream mix alone.)
    function hears(i, who) { return MixState.routed(who === "you" ? 0 : 1, i) && !MixState.mutedIn(i, who) && (who === "you" || !MixState.isQuiet(i, 1)) }
    function look(i) {
        const c = MixState.chans.get(i), you = hears(i, "you"), stream = hears(i, "stream")
        return { name: nameOf(i), value: c.you, you: you, stream: stream, muted: !you && !stream, alone: !c.linked }
    }
    function setVolume(i, v) { MixState.setLevel(i, "you", v) }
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
        if (hears(i, "you") || hears(i, "stream")) { if (!MixState.isQuiet(i, 0)) MixState.setQuiet(i, 0, true); return }
        if (MixState.isQuiet(i, 0)) MixState.setQuiet(i, 0, false)
        if (!hears(i, "you") && !hears(i, "stream")) setHears(i, "you", true)
    }

    // ---- Apps ------------------------------------------------------------
    // One entry for each app: a browser that plays from three tabs is still
    // one app to people. [{key, name, channel, ids, levels, mutes, level, muted}];
    // level is its loudest one's, and it's muted when all of them are.
    property var pretend: [
        { name: qsTr("Music player"), channel: 3, level: 1, muted: false }, { name: qsTr("Web browser"), channel: 4, level: 1, muted: false },
        { name: qsTr("Your game"), channel: 5, level: 1, muted: false }, { name: "Steam", channel: 5, level: 0.6, muted: false },
        { name: qsTr("Voice chat"), channel: 2, level: 1, muted: false }, { name: qsTr("Notifications"), channel: 6, level: 1, muted: false }]
    readonly property var heardApps: {
        if (demo) return pretend.map((a, k) => ({ key: a.name, name: a.name, channel: a.channel, ids: [k], levels: [a.level], mutes: [a.muted], level: a.level, muted: a.muted }))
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
    readonly property var homeless: apps.filter((a) => a.channel === 0)
    function appsIn(i) { return apps.filter((a) => a.channel === i) }
    function change(app, what) { pretend = pretend.map((p, k) => k === app.ids[0] ? Object.assign({}, p, what) : p) }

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
    // Which of an app's sounds were muted here: only those come back.
    property var hushed: ({})
    function setAppMuted(app, on) {
        if (demo) { change(app, { muted: on }); return }
        const mine = hushed[app.name] || []
        if (on) hushed[app.name] = app.ids.filter((id, k) => !app.mutes[k])
        else delete hushed[app.name]
        const some = !on && app.ids.some((id) => mine.indexOf(id) >= 0)
        app.ids.forEach((id) => { if (on || !some || mine.indexOf(id) >= 0) SoundHub.set_app_mute(id, on) })
    }
    function moveApp(app, i) {
        if (i === app.channel) return
        if (demo) change(app, { channel: i })
        else app.ids.forEach((id) => SoundHub.move_app(id, i))
    }

    // ---- What you listen on ----------------------------------------------
    readonly property var outputs: {
        try { const a = JSON.parse(SoundHub.outputs_json); return Array.isArray(a) ? a : [] } catch (e) { return [] }
    }
    readonly property bool working: demo || SoundHub.state === "on"
    readonly property real allSound: ({ n: seen, v: MixState.chans.get(0).you }).v
    readonly property bool allMuted: ({ n: seen, v: MixState.mutedIn(0, "you") }).v
}

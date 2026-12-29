// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Does what a shortcut key or another program on this PC asks for (see
// src/remote.rs for the short list, already checked there). Nothing to see;
// Main.qml has one, and it works with the window hidden in the tray.
import QtQuick
import LanternAudio

Item {
    id: bridge
    property bool demo: false
    property var devices: []
    // The window's Mix bridge: what a press sets off (a hold that just
    // finished, say) is acted on, never dropped.
    property var mixBridge: null
    property var micState: null        // the tray's EasyMicState
    signal showWindow()
    signal tell(string title, string text)   // as a message on the desktop
    visible: false

    // A channel by its name on the mixer (any capitals), or by number. The
    // name wins, so a channel someone named "2" is still that channel.
    function channel(which) {
        const want = String(which).toLowerCase()
        // "#0" is always the number, whatever the channels are called.
        if (/^#[0-9]$/.test(want)) return MixState.here.indexOf(Number(want[1])) >= 0 ? Number(want[1]) : -1
        for (const i of MixState.here) if (MixState.chans.get(i).name.toLowerCase() === want) return i
        const n = /^[0-9]$/.test(want) ? Number(want) : -1
        return MixState.here.indexOf(n) >= 0 ? n : -1
    }
    function noChannel(which) { return "no There's no channel called " + which + "." }

    // The ways a channel can be muted, as the numbers MixState.pressMute
    // and src/mix_surface.rs use; "chosen" is the channel's Button choice
    // (BUTTON_MUTES' order there).
    readonly property var ways: ({ "all": 0, "stream": 1, "you": 2, "stream-only": 3, "chat": 4, "recordings": 5 })
    readonly property var buttonWays: [1, 0, 2, 3, 4, 5]
    function wayOf(i, mix) {
        if (mix !== "chosen") return ways[mix]
        const w = buttonWays[MixState.chans.get(i).press]
        return w === undefined || (i === 0 && w > 2) ? 1 : w
    }
    function mutedWay(i, w) {
        // (Main Out's Stream button leaves voice chat and the recordings.)
        if (w === 0) return MixState.mutedIn(i, "you") && MixState.mutedIn(i, "stream") && (i !== 0 || MixState.isQuiet(0, 0) || (MixState.isQuiet(0, 2) && MixState.isQuiet(0, 3)))
        if (w === 1) return MixState.mutedIn(i, "stream")
        if (w === 2) return MixState.mutedIn(i, "you")
        return MixState.mutedIn(i, "stream") || MixState.isQuiet(i, w - 2)
    }
    // False when Main Out can't be muted that way (it has no parts).
    function mute(i, how, mix) {
        const w = wayOf(i, mix)
        if (i === 0 && w > 2) return false
        const heard = !MixState.mutedIn(i, "you")
        if (how === "toggle" || (how === "mute") !== mutedWay(i, w)) MixState.pressMute(i, w)
        // Back in the person's own ears with nobody at a fader: it comes up
        // a little at a time, as a profile's levels do.
        if (!heard && !MixState.mutedIn(i, "you")) gently()
        return true
    }
    // The mixer keeps a mute while Lantern's channels are off, but nobody
    // hears a difference then. For the mic that matters most.
    function channelsOff(i) {
        if (i === 1 && MixState.mutedIn(1, "stream") && DeviceHub.real_mic_mute === 0)
            tell(qsTr("Your mic can still be heard"), qsTr("It's muted in Lantern's mixer, but Lantern's channels aren't on right now. Use “Mute my mic” instead."))
        return " Kept in the mixer, but Lantern Audio's channels aren't on right now, so nothing sounds different yet." + (i === 1 ? " To mute the mic itself: lantern-audio do mic mute" : "")
    }
    function micStillMuted() {
        tell(qsTr("Your mic is still muted"), qsTr("“Mute my mic” is on, so nobody hears you."))
        return " Your mic itself is still muted. To unmute it: lantern-audio do mic unmute"
    }
    function gently() {
        MixState.sender.stop()
        SoundHub.update_mixer(JSON.stringify(Object.assign(MixState.snapshot(), { gentle: true })))
    }

    function status() {
        const chans = []
        for (const i of MixState.here) {
            const c = MixState.chans.get(i)
            chans.push({ number: i, name: c.name, you: Math.round(c.you * 100), stream: Math.round(c.stream * 100),
                         youMuted: MixState.mutedIn(i, "you"), streamMuted: MixState.mutedIn(i, "stream"),
                         onlyMuted: ["stream-only", "chat", "recordings"].filter((w, k) => MixState.isQuiet(i, k + 1)) })
        }
        const mic = DeviceHub.real_mic_mute
        const create = JSON.parse(DeviceHub.mixes_json || "[]").find((d) => d.kind === "mixcreate")
        const knobs = create ? (JSON.parse(MixDeck.state_json(create.id)).stream === true ? "stream" : "yours") : null
        return JSON.stringify({ channels: chans, profile: DeviceHub.active_profile, micMuted: mic < 0 ? null : mic === 1, mixCreateKnobs: knobs,
                               link: { sendMuted: LinkHub.live_send_muted, receiveMuted: LinkHub.live_receive_muted }, demo: bridge.demo })
    }

    // A key or a program can ask for a lot more volume at once, with nobody
    // watching a fader: louder in Your mix comes a little at a time, as a
    // profile's headphone volume does. Quieter is at once.
    property var rising: ({})
    function setYou(i, to) {
        const now = MixState.chans.get(i).you
        const goals = Object.assign({}, rising)
        delete goals[i]
        if (to > now) { goals[i] = to; wrote[i] = now }
        rising = goals
        if (to <= now) step(i, to)
        // One step at once, and the rest from the timer only: asking again
        // and again (a key held down, a script) never makes it faster.
        else if (!rise.running) { rise.start(); climb() }
    }
    function climb() {
        const goals = Object.assign({}, rising)
        for (const i in goals) {
            const now = MixState.chans.get(Number(i)).you
            // Moved by hand meanwhile: that wins.
            if (Math.abs(now - wrote[i]) > 0.001) { delete goals[i]; continue }
            step(Number(i), Math.min(goals[i], now + 0.05))
            if (now + 0.05 >= goals[i]) delete goals[i]
        }
        rising = goals
    }
    property var wrote: ({})
    onRisingChanged: MixState.helped = Object.keys(rising).length > 0
    function step(i, v) {
        // Main Out's own fader is how loud the person hears: it moves
        // alone, so a key for that never changes the stream.
        if (i === 0) MixState.setOneLevel(i, "you", v); else MixState.setLevel(i, "you", v)
        wrote[i] = MixState.chans.get(i).you
    }
    Timer {
        id: rise
        interval: 120; repeat: true
        // Stops a beat after the last step, so the next request waits too.
        onTriggered: if (Object.keys(bridge.rising).length === 0) stop(); else bridge.climb()
    }

    // The same way as the profile menu: headphones come up in steps and
    // phantom power asks first (DeviceHub sees to both). The one that's on
    // already is put on again too, as the menu does: after a wake that's
    // how the person gets back what a device forgot.
    // One that opens a muted mic says so on the desktop: the window's own
    // note isn't seen while it's closed or behind a game. Gives the answer
    // for whoever asked.
    function loadProfile(name, said) {
        const muted = DeviceHub.real_mic_mute === 1
        if (!DeviceHub.switch_profile(name)) return "no That profile couldn't be switched to right now."
        if (!muted || DeviceHub.real_mic_mute !== 0) return said
        tell(qsTr("Your mic is on now"), qsTr("It was muted, but the profile %1 has it on.").arg(name))
        return said + (said === "ok" ? " " : ". ") + "Your mic is on now. It was muted, but this profile has it on."
    }

    Timer { id: unbleep; interval: 1000; onTriggered: SoundHub.bleep(2, false) }
    // Gives "ok", "ok <text>" or "no <why>".
    function act(text) {
        let a
        try { a = JSON.parse(text) } catch (e) { return "no That request couldn't be read." }
        if (a.do === "show") { bridge.showWindow(); return "ok" }
        if (a.do === "status") return "ok " + status()
        if (a.do === "mic") {
            // As the window's button: a mute made on a Mix is undone too.
            // Muted for some only (viewers, say), it mutes for everyone, and
            // the next press goes back to just that.
            const m = bridge.micState, there = m !== null && m.there
            const clear = there && (!m.really || m.mostPut), off = there && (m.nobody || (m.chatOnly && m.viewersOnly))
            const now = DeviceHub.mute_mics(a.how === "toggle" ? (off ? 0 : -1) : a.how === "mute" ? 1 : 0)
            if (now === 0 && clear) m.clearMixer()
            if (now === 0 && there && m.shut) SoundHub.open_mic()
            if (now === 0 && there && m.muted) return "ok " + (m.nobody ? "Still muted in Lantern" : m.says)
            // The mute is made in PipeWire: while that doesn't answer, it's
            // remembered and done as soon as it does.
            if (now >= 0 && SoundHub.state === "missing" && bridge.devices.some((d) => !d.demo && (d.kind === "mic" || d.kind === "studio" || d.kind === "other")))
                return "no PipeWire isn't answering yet. The mic will be " + (now === 1 ? "muted" : "unmuted") + " as soon as it does."
            return now < 0 ? "no There's no mic for Lantern to mute right now." : now === 1 ? "ok Muted" : "ok Unmuted"
        }
        if (a.do === "bleep") {
            if (bridge.demo || !SoundHub.bleep(2, true)) return "no There's no live mic to bleep right now."
            unbleep.restart()
            return "ok"
        }
        if (a.do === "replay") {
            if (!Recording.replaying) return "no The instant replay is off. Turn it on on the Recording and sounds page."
            return Recording.save_replay(Qt.formatDateTime(new Date(), "yyyy-MM-dd HH-mm-ss")) ? "ok" : "no " + Recording.problem
        }
        if (a.do === "sound") {
            if (a.pad === 0) { Recording.stop_sounds(); return "ok" }
            if (bridge.demo || SoundHub.state !== "on") return "no Lantern Audio's sound devices aren't on."
            if (MixState.gone[Recording.pads_channel]) return "no The channel the sounds play in was removed. Pick another one on the Recording and sounds page."
            return Recording.press(a.pad - 1) ? "ok" : "no " + (Recording.problem || "There's nothing on that sound button yet.")
        }
        // Which mix every Mix Create's knobs turn (and its screen shows):
        // the same as its own mix button. A Mix has no such button.
        if (a.do === "view") {
            const press = (id, v) => { if (bridge.mixBridge) bridge.mixBridge.input(id, false, 0, v); else MixDeck.input(id, false, 0, v) }
            const creates = JSON.parse(DeviceHub.mixes_json || "[]").filter((d) => d.kind === "mixcreate")
            if (creates.length === 0) return "no There's no Mix Create plugged in."
            const now = creates.map((d) => JSON.parse(MixDeck.state_json(d.id)).stream === true)
            const stream = a.how === "toggle" ? !now[0] : a.how === "stream"
            creates.forEach((d, n) => { if (now[n] !== stream) { press(d.id, 1); press(d.id, 0) } })
            return "ok " + (stream ? "Stream mix" : "Your mix")
        }
        // Which four channels are on the knobs, on every Mix and Mix Create:
        // a page by its number, or the next one (0). All go to the page the
        // first one goes to.
        if (a.do === "page") {
            const mixes = JSON.parse(DeviceHub.mixes_json || "[]")
            if (mixes.length === 0) return "no There's no Mix or Mix Create plugged in."
            const now = MixDeck.show_page(mixes[0].id, a.page)
            for (const d of mixes.slice(1)) MixDeck.show_page(d.id, now || a.page)
            return now > 0 ? "ok Page " + now : a.page === 0 ? "no There's only one page: four channels or fewer are on the knobs." : "no There's no page " + a.page + " with channels on it."
        }
        // Lantern Link's mutes, for every paired PC (kept while Link is off).
        if (a.do === "link") {
            const m = LinkHub.live_mute(a.way, a.how)
            if (m < 0) return "no Lantern Audio doesn't know that."
            return "ok " + (m === 1 ? "Muted" : "Unmuted") + (LinkHub.live_running ? "" : " (Link with your PCs at home is off right now)")
        }
        if (a.do === "swap") return MixState.swapListening(bridge.demo) ? "ok" : "no There's no second listening device to swap to."
        if (a.do === "profile") {
            if (JSON.parse(DeviceHub.profiles_json || "[]").indexOf(a.name) < 0) return "no There's no profile called " + a.name + "."
            return loadProfile(a.name, "ok")
        }
        // By its place in the list of profiles, or the one after this one
        // (passing over "On device" ones kept from a device: going round
        // isn't picking one).
        if (a.do === "profileat" || a.do === "nextprofile") {
            const names = JSON.parse(DeviceHub.profiles_json || "[]")
            if (a.do === "profileat" && a.place > names.length)
                return "no There's no profile " + a.place + ": your list has " + names.length + "."
            const name = a.do === "profileat" ? names[a.place - 1] : DeviceHub.next_profile()
            if (name === "") return "no There's no other profile to go to."
            return loadProfile(name, "ok " + name)
        }
        const i = channel(a.channel)
        if (i < 0) return noChannel(a.channel)
        if (a.do === "mute") {
            if (!mute(i, a.how, a.mix)) return "no Main Out mutes everywhere, in Your mix or on the stream only."
            // "Unmute" everywhere goes back to how it was before, so a mute
            // made by hand in one mix stays. Say so.
            const off = (!bridge.demo && SoundHub.state !== "on" ? channelsOff(i) : "")
                // Its own mute is another one, and stays.
                + (i === 1 && a.how !== "mute" && DeviceHub.real_mic_mute === 1 && !bridge.demo ? micStillMuted() : "")
            if (a.how !== "unmute" || a.mix !== "all") return "ok" + off
            const you = MixState.mutedIn(i, "you"), stream = MixState.mutedIn(i, "stream")
            return (you ? "ok Still muted in Your mix. Add \"you\" to unmute it there." : stream ? "ok Still muted on the stream. Add \"stream\" to unmute it there." : "ok") + off
        }
        if (a.do === "volume") {
            const c = MixState.chans.get(i)
            // A second press while it's still rising adds to where it's going.
            const now = a.mix === "you" && rising[i] !== undefined ? rising[i] : c[a.mix]
            const to = MixState.clamp(Math.round(a.by ? now * 100 + a.value : a.value) / 100)
            // The stream's fader moves alone, linked or not: what the
            // stream hears must never make the person's own ears jump.
            if (a.mix === "you") setYou(i, to); else MixState.setOneLevel(i, "stream", to)
            return "ok " + Math.round(to * 100)
        }
        return "no Lantern Audio doesn't know that."
    }
}

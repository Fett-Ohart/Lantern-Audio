// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// What the Simple view says about the mic, in words.
import QtQuick
import LanternAudio

Item {
    id: m
    visible: false
    property var devices: []
    property bool demo: false
    // Lantern only looks after Beacn mics, and one the person picked. With none here it can't say that
    // nobody hears the person: another mic may be open.
    readonly property bool there: demo || mics.length > 0 || troubled.length > 0 || DeviceHub.real_mic_mute === 1
    readonly property bool mixes: there && (demo || MixState.working || SoundHub.state === "restart")
    property real level: -1
    readonly property var mics: devices.filter((d) => (d.kind === "mic" || d.kind === "studio" || d.kind === "other") && d.error === "")
    // Plugged in, but it can't be used (locked by the computer, say).
    readonly property var troubled: devices.filter((d) => (d.kind === "mic" || d.kind === "studio") && d.error !== "")
    // About every mic (the Sound page's line), or the one that's picked.
    property bool every: false
    // A Beacn mic has a mute of its own (its light shows it). Any other is
    // muted in the mixer.
    readonly property bool own: ({ r: DeviceHub.revision, id: DeviceHub.current_id, v: DeviceHub.has("mic.mute") }).v
    readonly property bool ownMuted: (every || !own) && DeviceHub.real_mic_mute >= 0 ? DeviceHub.real_mic_mute === 1
        : own && ({ r: DeviceHub.revision, v: DeviceHub.value("mic.mute") === 1 }).v
    property int seen: 0
    Connections { target: MixState.chans; function onDataChanged() { m.seen++ } }
    Connections { target: MixState.routes; function onDataChanged() { m.seen++ } }
    Connections { target: MixState; function onQuietChanged() { m.seen++ } }
    // Muted in the mixer for the stream, for voice chat, or for everyone. A
    // button on a Mix does the first by default, so it has to show here.
    // (put: set in the mixer, also while the channels are off and nobody
    // hears the mic through it.)
    readonly property bool streamPut: ({ n: seen, v: MixState.mutedIn(1, "stream") }).v
    readonly property bool chatPut: ({ n: seen, v: MixState.isQuiet(1, 2) }).v
    readonly property bool viewersPut: ({ n: seen, v: MixState.isQuiet(1, 1) }).v
    readonly property bool outPut: ({ n: seen, v: MixState.isQuiet(0, 0) || MixState.isQuiet(0, 2) }).v
    readonly property bool mostPut: streamPut || (chatPut && viewersPut)
    readonly property bool anyPut: streamPut || chatPut || viewersPut || outPut
    readonly property bool streamOff: mixes && streamPut
    readonly property bool chatOnly: mixes && chatPut
    readonly property bool viewersOnly: mixes && viewersPut
    // Muted or all the way down in the computer's own sound settings.
    readonly property bool shut: there && !demo && SoundHub.mic_shut && (every || ({ o: SoundHub.mic_from, m: MixState.mics, d: DeviceHub.current_id, v: MixState.micIsMine(DeviceHub.current_serial()) }).v)
    readonly property bool isOther: DeviceHub.current_kind === "other"
    // The mic itself is muted, for every program. The mixer's mutes only
    // reach the ones that hear it through Lantern.
    readonly property bool really: there && (ownMuted || shut)
    // Main Out muted for others takes the mic along.
    readonly property bool outOff: mixes && outPut
    readonly property bool recordingsOff: ({ n: seen, v: MixState.isQuiet(1, 3) }).v
    readonly property bool nobody: really || streamOff || (chatOnly && viewersOnly && recordingsOff)
    readonly property bool muted: nobody || chatOnly || viewersOnly
    readonly property bool hearing: ({ n: seen, v: MixState.routed(0, 1) && !MixState.mutedIn(1, "you") }).v
    readonly property bool listening: level >= 0 && !muted
    // Spoken into during the last seconds.
    property bool spoken: false
    onLevelChanged: if (level > 0.4) { spoken = true; quiet.restart() }
    Timer { id: quiet; interval: 12000; onTriggered: m.spoken = false }
    readonly property string says: muted ? (shut && !ownMuted ? qsTr("Muted in your computer's own sound settings, so nobody hears you.") : really ? qsTr("Muted. Nobody hears you.") : nobody ? qsTr("Muted in Lantern. Apps that use your mic itself still hear you.") : chatOnly && viewersOnly ? qsTr("Muted for your stream and for your friends in voice chat. Your recordings still hear you.") : chatOnly ? qsTr("Muted for your friends in voice chat. Apps that use your mic itself still hear you.") : qsTr("Muted for your stream."))
        : outOff ? qsTr("Main Out is muted, so your friends don't hear you through Lantern.")
        : level < 0 ? (mics.length === 0 ? (troubled.length > 0 ? qsTr("Plugged in, but Lantern can't use it yet") : !demo && MixState.otherMics.length > 0 ? qsTr("No mic picked yet") : qsTr("No mic plugged in")) : qsTr("Plugged in"))
        : spoken ? qsTr("Working, and it hears you") : qsTr("Say something to test it")

    // Heard again by everyone who's meant to hear it.
    function clearMixer() {
        for (let w = 0; w < 4; w++) if (MixState.isQuiet(1, w)) MixState.setQuiet(1, w, false)
        if (MixState.mutedIn(1, "stream")) MixState.toggleMute(1, "stream")
    }
    function setMuted(on) {
        // Muted for some only below its own mute: that one stays, and is said.
        if (!on && (!really || mostPut)) clearMixer()
        if (!on && shut) SoundHub.open_mic()
        if (!on && shut && !ownMuted) return
        if ((every || !own) && (DeviceHub.real_mic_mute >= 0 || troubled.length > 0)) DeviceHub.mute_mics(on ? 1 : 0)
        else if (own) { if (ownMuted !== on) DeviceHub.set_value("mic.mute", on ? 1 : 0) }
        else if (on && !MixState.isQuiet(1, 0)) MixState.setQuiet(1, 0, true)
    }
    function setHearing(on) {
        if (on === hearing) return
        if (on) MixState.setRouted(0, 1, true)
        if (MixState.mutedIn(1, "you") === on) MixState.toggleMute(1, "you")
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// What the Simple view says about the mic, in words.
import QtQuick
import LanternAudio

Item {
    id: m
    visible: false
    property var devices: []
    property real level: -1
    readonly property var mics: devices.filter((d) => (d.kind === "mic" || d.kind === "studio") && d.error === "")
    // A Beacn mic has a mute of its own (its light shows it). Any other is
    // muted in the mixer, for everyone.
    readonly property bool own: ({ r: DeviceHub.revision, id: DeviceHub.current_id, v: DeviceHub.has("mic.mute") }).v
    property int seen: 0
    Connections { target: MixState.chans; function onDataChanged() { m.seen++ } }
    Connections { target: MixState.routes; function onDataChanged() { m.seen++ } }
    Connections { target: MixState; function onQuietChanged() { m.seen++ } }
    readonly property bool mixerMuted: ({ n: seen, v: MixState.isQuiet(1, 0) }).v
    readonly property bool ownMuted: own && ({ r: DeviceHub.revision, v: DeviceHub.value("mic.mute") === 1 }).v
    readonly property bool muted: mixerMuted || ownMuted
    readonly property bool hearing: ({ n: seen, v: MixState.routed(0, 1) && !MixState.mutedIn(1, "you") }).v
    readonly property bool listening: level >= 0 && !muted
    // Spoken into during the last seconds.
    property bool spoken: false
    onLevelChanged: if (level > 0.4) { spoken = true; quiet.restart() }
    Timer { id: quiet; interval: 12000; onTriggered: m.spoken = false }
    readonly property string says: muted ? qsTr("Muted. Nobody hears you.")
        : level < 0 ? (mics.length === 0 ? qsTr("No Beacn mic plugged in") : qsTr("Plugged in"))
        : spoken ? qsTr("Working, and it hears you") : qsTr("Say something to test it")

    function setMuted(on) {
        if (!on && mixerMuted) MixState.setQuiet(1, 0, false)
        if (own) { if (ownMuted !== on) DeviceHub.set_value("mic.mute", on ? 1 : 0) }
        else if (on && !mixerMuted) MixState.setQuiet(1, 0, true)
    }
    function setHearing(on) {
        if (on === hearing) return
        if (on) MixState.setRouted(0, 1, true)
        if (MixState.mutedIn(1, "you") === on) MixState.toggleMute(1, "you")
    }
}

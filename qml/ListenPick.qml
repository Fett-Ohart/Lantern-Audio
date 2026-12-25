// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Where you hear Your mix: the list of real outputs, or a pretend pair in
// demo mode. The Mixer and Who hears what both show it.
import QtQuick
import LanternAudio

Drop {
    id: pick
    property bool demo: false
    readonly property var outputs: { try { const a = JSON.parse(SoundHub.outputs_json); return Array.isArray(a) ? a : [] } catch (e) { return [] } }
    // While the picked one is unplugged it's shown as such, first, and the
    // others can still be picked.
    readonly property bool gone: !demo && SoundHub.listen_gone
    // Nothing plays through Lantern while its channels are off or no device
    // is in use yet. Say so: showing the first in the list looked as if that
    // one had been picked.
    readonly property bool none: !demo && !gone && outputs.length > 0 && !outputs.some((o) => o.name === SoundHub.listen_on)
    readonly property bool extra: gone || none
    readonly property var labels: outputs.map((o) => o.label)
    size: 13; implicitHeight: 34
    Accessible.name: qsTr("You hear everything on")
    model: demo ? [qsTr("Desk headset"), qsTr("Speakers")] : none ? [qsTr("None yet")].concat(labels) : gone ? [qsTr("Not plugged in")].concat(labels) : labels.length > 0 ? labels : [qsTr("No device yet")]
    // Depends on the model too: a new list (a device came or went) puts the
    // box back to its first entry.
    function shownIndex() { return model === undefined ? -1 : demo ? MixState.demoListen : extra ? 0 : Math.max(0, outputs.findIndex((o) => o.name === SoundHub.listen_on)) }
    currentIndex: shownIndex()
    onActivated: (i) => {
        const k = extra ? i - 1 : i
        if (demo) MixState.demoListen = i
        else if (k >= 0 && k < outputs.length) SoundHub.pick_listening(outputs[k].name)
        // Picking changes the box itself, so tie it to what's in use again.
        currentIndex = Qt.binding(shownIndex)
    }
}

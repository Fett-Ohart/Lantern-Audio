// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A dropdown tied to a device setting that's a list of choices.
import QtQuick
import LanternAudio

Drop {
    id: kd
    property string key: ""
    property string alsoKey: ""        // gets the same value (one EQ for both ears)
    readonly property var spec: { DeviceHub.current_id; return JSON.parse(DeviceHub.spec(kd.key)) }
    readonly property int chosen: { DeviceHub.revision; return Math.round(DeviceHub.value(kd.key)) }
    objectName: "choice:" + key
    model: spec.options || []
    // Depends on the model too: a new list (another device picked) puts the
    // box back to the first entry, even when the value itself is the same.
    // (A bare read of the model would be dropped when the QML is compiled.)
    function shownIndex() { return kd.model !== undefined ? kd.chosen : -1 }
    currentIndex: shownIndex()
    textColor: t.text
    size: 12
    implicitHeight: 30
    enabled: { DeviceHub.revision; return DeviceHub.has(kd.key) }
    function choose(i) {
        var ok = DeviceHub.set_value(kd.key, i)
        if (ok && kd.alsoKey !== "") ok = DeviceHub.set_value(kd.alsoKey, i)
        return ok
    }
    // A pick the device refused leaves the value as it was, so show that
    // again rather than the pick.
    onActivated: (i) => { choose(i); kd.currentIndex = Qt.binding(kd.shownIndex) }
}

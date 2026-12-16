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
    currentIndex: chosen
    textColor: t.text
    size: 12
    implicitHeight: 30
    enabled: { DeviceHub.revision; return DeviceHub.has(kd.key) }
    function choose(i) {
        var ok = DeviceHub.set_value(kd.key, i)
        if (ok && kd.alsoKey !== "") ok = DeviceHub.set_value(kd.alsoKey, i)
        return ok
    }
    onActivated: (i) => choose(i)
}

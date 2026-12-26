// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A round knob tied to one device setting by its key. Drag up or right for
// more, down or left for less, from anywhere on it; scroll, press its minus
// and plus, or use the arrow keys. A click on its number (or Enter) opens a
// small box to type one or go back to Lantern's own value. Range, steps and
// units come from the device interface.
import QtQuick
import QtQuick.Controls
import LanternAudio

Item {
    id: k
    property string key: ""
    property string alsoKey: ""        // gets the same value (one EQ for both ears)
    property string label: ""          // empty: use the setting's own label
    property real size: 58
    property bool active: true         // false: shown dimmed (still works), e.g. gain on a cut filter
    readonly property var t: Theme.c
    // DeviceHub.revision (and current_id) carry no value of their own: they
    // only tell a binding to work itself out again. Never read one as a bare
    // statement ({ DeviceHub.revision; return ... }), as the comma form or
    // into an unused var: newer Qt (6.7 and later) compiles QML ahead of time
    // and drops such a read, and the binding then never updates. Put it in
    // the result instead: ({ r: DeviceHub.revision, v: ... }).v, or pass it
    // to a function as an argument, f(DeviceHub.revision).
    readonly property var spec: ({ id: DeviceHub.current_id, v: JSON.parse(DeviceHub.spec(k.key)) }).v
    readonly property real value: ({ r: DeviceHub.revision, v: DeviceHub.value(k.key) }).v
    readonly property real span: spec.max - spec.min
    readonly property real pos: span > 0 ? (value - spec.min) / span : 0
    readonly property bool enabledHere: ({ r: DeviceHub.revision, v: DeviceHub.has(k.key) }).v
    objectName: "knob:" + key
    // Wide enough for its title (Console's capitals are wider), up to a
    // limit so a row of knobs still fits; a longer title is cut short.
    width: Math.max(size + 10, 92, Math.min(Math.ceil(title.implicitWidth) + 4, 140)); height: size + 44
    opacity: enabledHere && active ? 1 : 0.4

    // Change the setting. The one place the knob writes, used by the mouse,
    // the wheel, the keys and the self-test.
    function setValue(v) {
        if (!enabledHere) return false
        var s = spec.step > 0 ? spec.step : span / 200
        v = Math.round((v - spec.min) / s) * s + spec.min
        v = Math.max(spec.min, Math.min(spec.max, v))
        var ok = DeviceHub.set_value(k.key, v)
        if (ok && k.alsoKey !== "") ok = DeviceHub.set_value(k.alsoKey, v)
        return ok
    }
    // A loudness goes up to its new place a little at a time.
    function goTo(v) {
        // (Both ears go up together the same way, with one EQ for both.)
        if (loudness && enabledHere && v > value) {
            DeviceHub.ease_back(k.key, v)
            if (k.alsoKey !== "") DeviceHub.ease_back(k.alsoKey, v)
        }
        else setValue(v)
    }
    function toDefault() { goTo(spec.default) }
    function nudge(steps) { setValue(value + steps * (spec.step > 0 ? spec.step : span / 100)) }

    function text(v) {
        var u = spec.unit || ""
        var d = spec.step >= 1 ? 0 : (spec.step >= 0.1 ? 1 : 2)
        if (u === "Hz" && v >= 1000) return (v / 1000).toFixed(v >= 10000 ? 0 : 1) + qsTr(" kHz")
        if (u === ":1") return v.toFixed(1) + ":1"
        if (k.key === "headphones.balance") return v === 0 ? qsTr("Centre") : (v < 0 ? "L " + (-v).toFixed(0) : "R " + v.toFixed(0))
        return v.toFixed(d) + (u ? " " + u : "")
    }

    Txt {
        id: title
        objectName: "knobtitle"
        anchors.horizontalCenter: parent.horizontalCenter
        text: k.label || k.spec.label || ""
        font.pixelSize: 11; color: k.t.dim
        width: parent.width; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
    }
    Canvas {
        id: dial
        y: 16; anchors.horizontalCenter: parent.horizontalCenter
        width: k.size; height: k.size
        property real p: k.pos
        property color accent: k.t.accent
        property color track: k.t.track
        property color cap: k.t.metal ? "#c9c5bc" : (k.t.light ? "#f4f6f9" : k.t.panel2)
        onPChanged: requestPaint()
        onAccentChanged: requestPaint()
        onTrackChanged: requestPaint()
        onCapChanged: requestPaint()
        onPaint: {
            var g = getContext("2d"); g.reset()
            var cx = width / 2, cy = height / 2, r = width / 2 - 4
            var a0 = Math.PI * 0.75, a1 = Math.PI * 2.25, a = a0 + (a1 - a0) * p
            g.lineCap = "round"; g.lineWidth = 4
            g.strokeStyle = track; g.beginPath(); g.arc(cx, cy, r, a0, a1); g.stroke()
            g.strokeStyle = accent; g.beginPath(); g.arc(cx, cy, r, a0, a); g.stroke()
            g.fillStyle = cap; g.beginPath(); g.arc(cx, cy, r - 8, 0, Math.PI * 2); g.fill()
            g.strokeStyle = accent; g.lineWidth = 2.5
            g.beginPath(); g.moveTo(cx + Math.cos(a) * (r - 18), cy + Math.sin(a) * (r - 18))
            g.lineTo(cx + Math.cos(a) * (r - 10), cy + Math.sin(a) * (r - 10)); g.stroke()
        }
        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.SizeAllCursor
            // Keep the drag: without this the page around grabs it and scrolls.
            preventStealing: true
            property real wheelRest: 0
            property real startX: 0
            property real startY: 0
            property real startV: 0
            property bool turning: false
            onPressed: (e) => { startX = e.x; startY = e.y; startV = k.value; turning = false; k.forceActiveFocus() }
            // Only how far the pointer moves counts, never where on the dial
            // it is. A click, or a hand that shakes a little, changes nothing.
            // (A double-click used to reset the dial, which looked like a
            // jump when someone let go and took hold again quickly.)
            onPositionChanged: (e) => {
                if (!pressed) return
                var far = (e.x - startX) + (startY - e.y)
                if (!turning) {
                    if (Math.abs(e.x - startX) < 4 && Math.abs(e.y - startY) < 4) return
                    turning = true; startX = e.x; startY = e.y
                    return
                }
                k.setValue(startV + far / 150 * k.span)
            }
            onWheel: (e) => { var n = Theme.wheelSteps(this, e); if (n !== 0) k.nudge(n) }
        }
    }
    // One step less or more. Held down, they keep going.
    component StepButton: Rectangle {
        id: sb
        property int by: 1
        objectName: by < 0 ? "knobless" : "knobmore"
        width: 20; height: 20; radius: 10; y: dial.y + dial.height - 9
        color: sbArea.containsMouse && k.enabledHere ? k.t.track : "transparent"
        border.color: k.t.border
        Rectangle { anchors.centerIn: parent; width: 8; height: 1.5; color: sbArea.containsMouse ? k.t.accent : k.t.dim }
        Rectangle { visible: sb.by > 0; anchors.centerIn: parent; width: 1.5; height: 8; color: sbArea.containsMouse ? k.t.accent : k.t.dim }
        MouseArea {
            id: sbArea
            anchors.fill: parent; anchors.margins: -2; hoverEnabled: true; preventStealing: true
            cursorShape: Qt.PointingHandCursor
            onPressed: { k.forceActiveFocus(); k.nudge(sb.by) }
        }
        Timer {
            interval: again ? 90 : 450; repeat: true; running: sbArea.pressed
            property bool again: false
            onRunningChanged: if (!running) again = false
            onTriggered: { again = true; k.nudge(sb.by) }
        }
        // The arrow keys on the knob do the same, so Tab doesn't stop here.
        Accessible.ignored: true
    }
    StepButton { by: -1; x: 0 }
    StepButton { by: 1; x: k.width - width }
    Txt {
        id: number
        objectName: "knobnumber"
        anchors.horizontalCenter: parent.horizontalCenter; anchors.top: dial.bottom; anchors.topMargin: 3
        text: k.enabledHere ? k.text(k.value) : "–"
        font.pixelSize: 12; font.weight: Font.DemiBold
        color: k.activeFocus || numberArea.containsMouse ? k.t.accent : k.t.text
        MouseArea {
            id: numberArea
            anchors.fill: parent; anchors.margins: -2; hoverEnabled: true
            enabled: k.enabledHere; cursorShape: Qt.PointingHandCursor
            onClicked: { k.forceActiveFocus(); k.openTyping() }
        }
    }

    // Read a typed number the way it's shown: "-28", "-28 dB", "2.5 kHz",
    // "4:1", a comma for a point. Not a number: nothing changes.
    function typed(str) {
        var m = /^\s*([+-\u2212]?\d+(?:[.,]\d+)?|[+-\u2212]?[.,]\d+)\s*(k(?:hz)?)?/i.exec(str)
        if (!m) return NaN
        var v = parseFloat(m[1].replace("\u2212", "-").replace(",", "."))
        return m[2] && spec.unit === "Hz" ? v * 1000 : v
    }
    // Use a typed number, kept inside the range. What makes headphones
    // louder comes up a little at a time.
    function typeValue(str) {
        var v = typed(str)
        if (isNaN(v) || !enabledHere) return false
        v = Math.max(spec.min, Math.min(spec.max, v))
        goTo(v)
        return true
    }
    // What the box starts with: the value as it is, where the knob shows a
    // frequency rounded ("2.5 kHz" for 2540 Hz).
    function exactText() {
        if (spec.unit === "Hz") return Math.round(value * 10) / 10 + " Hz"
        return text(value).replace(/^L /, "-").replace(/^R /, "")
    }
    readonly property bool typingOpen: typing.item !== null && typing.item.opened
    readonly property string typingText: typing.item !== null ? typing.item.typedText : ""
    function openTyping() { if (enabledHere) { typing.active = true; typing.item.open() } }
    // Made only when it's needed: a page has dozens of knobs.
    Loader {
        id: typing
        active: false
        sourceComponent: Popup {
            id: box
            objectName: "knobtyping"
            readonly property string typedText: field.text
            parent: k
            x: (k.width - width) / 2; y: number.y + number.height + 4
            padding: 12
            focus: true
            margins: 8
            onOpened: { field.text = field.before = k.exactText(); field.bad = false; field.selectAll(); field.forceActiveFocus() }
            onClosed: k.forceActiveFocus()
            background: Rectangle { color: k.t.popup; border.color: k.t.accent; radius: Math.min(k.t.radius, 10) }
            contentItem: Column {
                spacing: 8
                Txt { text: k.label || k.spec.label || ""; font.pixelSize: 12; font.weight: Font.DemiBold }
                Rectangle {
                    width: 150; height: 30; radius: Math.min(k.t.radius, 8); color: k.t.well; border.color: field.bad ? k.t.danger : k.t.border
                    TextInput {
                        id: field
                        objectName: "knobfield"
                        property bool bad: false
                        property string before: ""
                        anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 10
                        verticalAlignment: TextInput.AlignVCenter; clip: true; selectByMouse: true; maximumLength: 16
                        color: k.t.text; selectionColor: k.t.accent; selectedTextColor: k.t.onAccent
                        font.family: Theme.font; font.pixelSize: 14
                        Accessible.name: k.label || k.spec.label || k.key
                        onTextEdited: bad = false
                        // (Nothing typed: nothing changes.)
                        onAccepted: { if (text === before || k.typeValue(text)) box.close(); else bad = true }
                    }
                }
                Txt { text: qsTr("From %1 to %2. Press Enter.").arg(k.text(k.spec.min)).arg(k.text(k.spec.max)); font.pixelSize: 11; color: k.t.dim }
                PillButton { objectName: "knobdefault"; height: 30; text: qsTr("Lantern's own: %1").arg(k.text(k.spec.default)); onClicked: { k.toDefault(); box.close() } }
            }
        }
    }
    Keys.onUpPressed: nudge(1)
    Keys.onDownPressed: nudge(-1)
    Keys.onRightPressed: nudge(1)
    Keys.onLeftPressed: nudge(-1)
    Keys.onReturnPressed: openTyping()
    Keys.onEnterPressed: openTyping()
    // Wide ranges (20 Hz to 20 kHz) take forever one step at a time:
    // Page Up and Page Down jump a tenth of the way, Home and End to the ends.
    // A loudness (a level in dB, or how much bass and subwoofer to add)
    // never jumps up: one key rises a little at most, so a stray End can't
    // blast the headphones. Down is always fine.
    readonly property bool loudness: spec.unit === "dB" || /(^|\.)(bass|subwoofer)\.amount$|link_monitor_volume$/.test(key)
    readonly property real bigRise: loudness ? Math.min(span / 10, spec.unit === "dB" ? 3 : span / 10) : span / 10
    Keys.onPressed: (e) => {
        if (e.key === Qt.Key_PageUp) { setValue(value + bigRise); e.accepted = true }
        else if (e.key === Qt.Key_PageDown) { setValue(value - span / 10); e.accepted = true }
        else if (e.key === Qt.Key_Home) { setValue(spec.min); e.accepted = true }
        else if (e.key === Qt.Key_End) { setValue(loudness ? value + bigRise : spec.max); e.accepted = true }
    }
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: k.label || k.spec.label || k.key
    Accessible.description: k.enabledHere ? k.text(k.value) : qsTr("Not on this device")
    Accessible.onIncreaseAction: nudge(1)
    Accessible.onDecreaseAction: nudge(-1)
}

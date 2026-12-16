// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A vertical level meter: a smooth bar, or LED segments in the Console style.
// Only the lit part's height changes each frame, so it stays cheap at 60 fps.
import QtQuick
import LanternAudio

Item {
    id: m
    property real level: 0
    readonly property var t: Theme.c
    readonly property int leds: Math.max(1, Math.floor(height / 5))
    width: 4
    Rectangle { anchors.fill: parent; radius: 2; color: m.t.track; visible: !m.t.ledMeter }
    Item { // smooth bar
        visible: !m.t.ledMeter
        anchors.bottom: parent.bottom; width: parent.width; height: parent.height * Math.max(0, Math.min(1, m.level)); clip: true
        Rectangle {
            anchors.bottom: parent.bottom; width: m.width; height: m.height; radius: 2
            gradient: Gradient {
                GradientStop { position: 0; color: m.t.meterHi }
                GradientStop { position: 0.45; color: m.t.meterLo }
                GradientStop { position: 1; color: m.t.meterLo }
            }
        }
    }
    Column { // LED segments, unlit
        visible: m.t.ledMeter; anchors.bottom: parent.bottom; spacing: 2
        Repeater { model: m.t.ledMeter ? m.leds : 0; Rectangle { width: m.width; height: 3; color: "#2a2c2e" } }
    }
    Item { // LED segments, lit part
        visible: m.t.ledMeter
        anchors.bottom: parent.bottom; width: parent.width; height: m.leds * 5 * Math.max(0, Math.min(1, m.level)); clip: true
        Column {
            anchors.bottom: parent.bottom; spacing: 2
            Repeater {
                model: m.t.ledMeter ? m.leds : 0
                Rectangle { required property int index; readonly property real p: (m.leds - 1 - index) / m.leds
                    width: m.width; height: 3; color: p > 0.82 ? m.t.meterHi : (p > 0.65 ? "#ffd23a" : m.t.meterLo) }
            }
        }
    }
}

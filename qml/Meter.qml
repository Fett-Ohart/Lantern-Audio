// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// A vertical level meter. Only the lit part's height changes each frame, so
// it stays cheap at 60 fps.
import QtQuick
import LanternAudio

Item {
    id: m
    property real level: 0
    readonly property var t: Theme.c
    width: 4
    Rectangle { anchors.fill: parent; radius: 2; color: m.t.track }
    Item {
        anchors.bottom: parent.bottom; width: parent.width; height: parent.height * Math.max(0, Math.min(1, m.level)); clip: true
        Rectangle {
            anchors.bottom: parent.bottom; width: m.width; height: m.height; radius: 2
            gradient: Gradient {
                GradientStop { position: 0; color: m.t.meterHi }
                GradientStop { position: 0.2; color: m.t.meterLo }
                GradientStop { position: 1; color: m.t.meterLo }
            }
        }
    }
}

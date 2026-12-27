// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Across the top of every page while this PC shows video to another one, so
// it's never on without being seen.
import QtQuick
import LanternAudio

Rectangle {
    id: bar
    property var pcs: []
    readonly property var t: Theme.c
    readonly property var showing: pcs.filter((p) => p.video && p.video.out)
    readonly property string text: words(showing, false)
    // Without its name, for the tray.
    readonly property string plain: words(showing, true)
    visible: showing.length > 0
    height: visible ? 44 : 0
    color: Qt.alpha(t.danger, 0.16)
    function words(list, plain) {
        if (list.length === 0) return ""
        if (list.length > 1) return qsTr("Showing video to %1 PCs").arg(list.length)
        var p = list[0]
        var what = p.video.what === "camera" ? qsTr("your camera") : p.video.what === "window" ? qsTr("a window") : qsTr("your screen")
        if (!plain && p.video.words) what = p.video.words
        return (p.video.out === "opening" ? qsTr("Starting to show %1 to %2") : qsTr("Showing %1 to %2")).arg(what).arg(p.name)
    }
    function stopAll() { for (var i = 0, list = showing; i < list.length; i++) LinkHub.live_video_stop(list[i].id) }
    Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: Qt.alpha(bar.t.danger, 0.5) }
    Rectangle { id: dot; x: 24; width: 10; height: 10; radius: 5; color: bar.t.danger; anchors.verticalCenter: parent.verticalCenter }
    Txt {
        objectName: "showing:text"
        anchors.left: dot.right; anchors.leftMargin: 12; anchors.right: stop.left; anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter; elide: Text.ElideRight
        text: bar.text; font.weight: Font.DemiBold
    }
    PillButton { id: stop; objectName: "showing:stop"; anchors.right: parent.right; anchors.rightMargin: 18; anchors.verticalCenter: parent.verticalCenter; height: 30; text: bar.showing.length > 1 ? qsTr("Stop all") : qsTr("Stop showing"); onClicked: bar.stopAll() }
}

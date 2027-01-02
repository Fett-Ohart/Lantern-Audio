// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// "Check for updates" for Lantern Audio itself: what to say and what the
// button does. Both Settings pages show it in their own look.
import QtQuick
import LanternAudio

Item {
    id: news
    visible: false
    required property bool seen         // the page with it is showing
    property var s: JSON.parse(diagnostics.app_update(""))
    property string openedLink: ""      // the self-test reads this instead of a browser opening
    readonly property bool busy: s.step === "checking" || s.step === "installing"
    readonly property string says: {
        if (s.pawos) return qsTr("New versions of Lantern Audio come with PawOS Update, together with everything else for this PC.")
        switch (s.step) {
        case "checking": return qsTr("Looking…")
        case "newest": return qsTr("You have the newest version.")
        case "newer": return s.apt ? qsTr("Lantern Audio %1 is out. Your computer asks for your password, then only Lantern Audio is updated. Your settings stay.").arg(s.version)
                                   : qsTr("Lantern Audio %1 is out. The download page shows what's new and has the file for your computer.").arg(s.version)
        case "unknown": return qsTr("Couldn't check right now. Is the internet working? Try again in a moment.")
        case "installing": return qsTr("Updating to %1… You can keep using Lantern Audio.").arg(s.version)
        case "installed": return qsTr("Lantern Audio %1 is installed. Quit Lantern Audio and open it again to use it.").arg(s.version)
        case "notinstalled": return qsTr("%1 couldn't be installed right now. It can take an hour until your computer finds a new version. Try again later, or let your Update Manager bring it.").arg(s.version)
        }
        return s.apt ? qsTr("New versions also show up in your computer's Update Manager by themselves.") : qsTr("Lantern Audio only looks online when you press this, and sends nothing about you.")
    }
    readonly property string button: s.pawos ? qsTr("Open PawOS Update")
                                   : s.step === "newer" ? (s.apt ? qsTr("Update now") : qsTr("Open the download page"))
                                   : s.step === "installed" ? "" : qsTr("Check for updates")
    function press() {
        if (busy) return
        if (s.pawos) { diagnostics.app_update("open"); return }
        if (s.step === "newer" && !s.apt) {
            openedLink = "https://github.com/Fett-Ohart/Lantern-Audio/releases/latest"
            if (!diagnostics.selftest) Qt.openUrlExternally(openedLink)
        } else {
            s = JSON.parse(diagnostics.app_update(s.step === "newer" ? "install" : "check"))
        }
    }
    function look() { s = JSON.parse(diagnostics.app_update("")) }
    onSeenChanged: if (seen) look()
    Timer { interval: 300; repeat: true; running: news.busy; onTriggered: news.look() }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Lantern Audio main window. Layout and workflow follow the official app;
// every bit of art and wording is our own. Styles live in Theme.qml.
//
// The window works like most Windows apps: a tray icon, minimize and close
// hide the window to the tray (both can be changed in Settings), and the
// tray menu has a real Quit. By default it draws its own title bar (also a
// Setting), so our minimize button can reach the tray on Wayland too.
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window
import QtQml.Models
import Qt.labs.platform as Platform

import LanternAudio

ApplicationWindow {
    font.family: Theme.font
    // The font, shipped inside the app (assets/fonts), so it looks the same on every PC.
    Item {
        visible: false
        Repeater {
            model: ["assets/fonts/manrope/Manrope-Bold.ttf", "assets/fonts/manrope/Manrope-Medium.ttf", "assets/fonts/manrope/Manrope-Regular.ttf", "assets/fonts/manrope/Manrope-SemiBold.ttf"]
            Item { FontLoader { source: "qrc:/qt/qml/LanternAudio/" + modelData } }
        }
    }
    id: window
    width: 1464
    height: 840
    minimumWidth: 900
    minimumHeight: 560
    visible: false               // shown once settings are read; see startUp()
    title: qsTr("Lantern Audio") + (diagnostics.build_label() !== "" ? " (" + diagnostics.build_label() + ")" : "")
    // See-through, so our own title bar can draw a soft shadow round the
    // window. Everything inside is painted by `root`.
    color: "transparent"
    flags: ownBar ? (Qt.Window | Qt.FramelessWindowHint) : Qt.Window

    readonly property var t: Theme.c
    property int page: 0
    // ---- Simple and Advanced --------------------------------------------
    // Simple has four pages of its own (qml/easy), Advanced has them all.
    // Both show the same sound and settings, so changing over changes
    // nothing else. The choice is remembered.
    readonly property bool simple: !settings.advanced
    property int easyPage: 0
    readonly property int openPage: simple ? -1 : page     // -1: none of Advanced's
    // The page on the other side that's about the same thing comes along.
    function showView(advanced) {
        if (settings.advanced === advanced) return
        if (advanced) { if (easyTwin(page) !== easyPage) page = [0, 3, 7, 6][easyPage] }
        else easyPage = easyTwin(page)
        settings.advanced = advanced
        settings.save()
    }
    function easyTwin(n) { return n === 3 || n === 4 ? 1 : n === 7 ? 2 : n === 1 || n === 6 || n === 9 ? 3 : 0 }
    // A page of Advanced, from anywhere.
    function openAdvanced(n) { page = n; showView(true); page = n }
    onSimpleChanged: Qt.callLater(window.dropHiddenFocus)
    onEasyPageChanged: Qt.callLater(window.dropHiddenFocus)
    // A page hidden by a click mustn't keep keyboard focus: Space or the
    // arrows would change its settings out of sight.
    onPageChanged: Qt.callLater(window.dropHiddenFocus)
    function dropHiddenFocus() { if (window.activeFocusItem !== null && !window.activeFocusItem.visible) root.forceActiveFocus() }
    readonly property var devices: ({ r: DeviceHub.revision, v: DeviceHub.devices_json ? JSON.parse(DeviceHub.devices_json) : [] }).v

    AppSettings { id: settings }
    readonly property var saved: settings

    // ---- Live sound levels ----------------------------------------------
    // Real meters listen to Lantern's channels only while a page that shows
    // them is on screen, outside demo mode. Hidden to the tray or minimized,
    // nothing listens, so the mic isn't held open. Order: Main Out, Mic,
    // Chat..Extra 2, Stream.
    property var levels: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    // The mic's meter is really on the mic. Until it is, its level isn't
    // silence, it just isn't known.
    property bool micHeard: false
    readonly property bool metersHere: simple ? easyPage < 2 : page === 0 || page === 3 || (page === 4 && headphonesPage.listening)
    // After going to another page they keep listening for a few seconds, so
    // a look at another page and back doesn't stop the bars.
    onMetersHereChanged: if (!metersHere) metersLinger.restart()
    Timer { id: metersLinger; interval: 8000 }
    readonly property bool metering: !settings.demo && window.visible && window.drawn && (metersHere || metersLinger.running)
    // Whether the window can be seen (see lantern_window_exposed): what Qt
    // itself says isn't enough. On Wayland a minimized window still reads
    // as visible and not minimized; it only stops being drawn, once the
    // desktop stops asking for frames it's offered. And on X11 one of the
    // two answers can stay wrong after a window was put away and brought
    // back, which stopped the meters for good. Looked at twice a second;
    // while the meters run, a frame is offered each time, so silent meters
    // (nothing to redraw) still find out.
    property bool drawn: true
    property bool pretendNotDrawn: false     // self-test only
    Timer {
        interval: 500; repeat: true; running: window.visible
        onTriggered: {
            window.drawn = !window.pretendNotDrawn && diagnostics.window_exposed()
            if (window.metering) window.update()
        }
    }
    onVisibleChanged: if (visible) { drawn = !pretendNotDrawn; tourSeen = true }
    onMeteringChanged: {
        SoundHub.set_metering(metering)
        micHeard = false
        if (!metering) levels = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    }
    Timer {
        id: meterTick
        interval: 33; repeat: true; running: window.metering
        onTriggered: {
            var got
            try { got = JSON.parse(SoundHub.levels()) } catch (e) { got = [] }
            var out = []
            for (var i = 0; i < 10; i++) {
                var target = Number(got[i]) || 0
                target = Math.max(0, Math.min(1, target))
                var prev = window.levels[i] || 0
                // Jump up at once, fall back gently, like a real meter.
                out.push(target >= prev ? target : Math.max(target, prev - 0.025))
            }
            window.levels = out
            window.micHeard = got.length > 1 && Number(got[1]) >= 0
        }
    }
    // A Mix's or Mix Create's screen, lights, knobs and buttons.
    MixBridge { id: mixBridge; objectName: "mixbridge"; demo: settings.demo; windowMeters: window.metering; windowLevels: window.levels }
    Diagnostics { id: diagnostics }
    AppInstance {
        id: instance
        onShow_requested: window.showFromTray()
        // Another program on this PC, only while Settings allows it.
        onAsked: (act) => answer = settings.remote_control ? remote.act(act)
            : qsTr("no Turn on \"Let other programs on this PC control Lantern Audio\" in Settings first.")
    }
    RemoteBridge { id: remote; objectName: "remotebridge"; demo: settings.demo; devices: window.devices; mixBridge: mixBridge; onShowWindow: window.showFromTray() }
    Connections { target: ShortcutKeys; function onPressed(act) { remote.act(act) } }
    Connections {
        target: LinkHub
        function onLive_send_mutedChanged() { if (settings.link_send_muted !== LinkHub.live_send_muted) { settings.link_send_muted = LinkHub.live_send_muted; settings.save() } }
        function onLive_receive_mutedChanged() { if (settings.link_receive_muted !== LinkHub.live_receive_muted) { settings.link_receive_muted = LinkHub.live_receive_muted; settings.save() } }
    }
    // Sound from other PCs plays where this person listens: Your mix's
    // device with Lantern's channels on, the computer's own output without.
    // Straight to it, so it's never in a mix that goes back to that PC.
    function tellLinkWhere() {
        // (While the sound restarts, it stays as it was: never louder.)
        if (SoundHub.state === "restarting" || SoundHub.state === "starting") return
        let on = ""
        if (SoundHub.state === "on") on = SoundHub.listen_on
        else on = SoundHub.heard_output()
        if (on.startsWith("lantern_audio.")) on = ""
        const c = MixState.chans.count > 0 ? MixState.chans.get(0) : null
        // Main Out's level and mute count whenever Lantern's channels are in.
        const mixed = SoundHub.state !== "off" && c !== null
        LinkHub.live_hear_on(on, mixed ? c.you : 1, mixed ? c.youMuted === true : false)
    }
    Connections { target: MixState.chans; function onDataChanged() { window.tellLinkWhere() } }
    Connections {
        target: SoundHub
        function onRevisionChanged() { window.tellLinkWhere() }
        function onListen_onChanged() { window.tellLinkWhere() }
        function onStateChanged() { window.tellLinkWhere() }
    }
    Connections { target: LinkHub; function onLive_runningChanged() { window.tellLinkWhere() } }
    function setShortcutKeys(on) {
        settings.shortcut_keys = on
        settings.save()
        if (on) ShortcutKeys.turn_on(); else ShortcutKeys.turn_off()
    }

    Connections {
        target: Theme
        function onNameChanged() { if (settings.theme !== Theme.name) { settings.theme = Theme.name; settings.save() } }
    }

    // The name other PCs see. Saved first, so Link starts again with the new
    // one. The same name again changes nothing, so Link keeps running.
    function namePc(n) {
        const was = settings.link_pc_name
        settings.link_pc_name = n
        if (settings.link_pc_name === was) return
        settings.save(); LinkHub.live_restart()
    }

    function setDemo(on) {
        // Already on with every pretend device unplugged: start demo mode
        // afresh, which plugs the pretend devices back in.
        if (on && DeviceHub.demo) DeviceHub.set_demo_mode(false)
        settings.demo = on
        settings.save()
        DeviceHub.set_demo_mode(on)
    }

    // ---- Tray and window buttons -------------------------------------
    // Is there a tray to hide into? Desktops without one (GNOME without its
    // tray extension, for example) get normal minimize and close, so the
    // window can never vanish with no way back. The self-test can pretend
    // either way: -1 = ask the desktop, 0 = no tray, 1 = tray.
    property int trayTestMode: -1
    readonly property bool trayWorks: trayTestMode === -1 ? (trayKind === "own" ? ownTrayHost : (qtTray.object ? qtTray.object.available : false)) : trayTestMode === 1
    // The tray icon. Where the desktop has a tray service, the app draws its
    // own icon and the desktop draws its menu (cpp/tray.cpp sets these and
    // calls the functions below). Elsewhere Qt's tray is used.
    property string trayKind: diagnostics.tray_kind()
    property bool ownTrayHost: diagnostics.tray_host()
    readonly property string trayToggleText: (window.visible && window.visibility !== Window.Minimized) ? qsTr("Hide Lantern Audio") : Recording.recording ? qsTr("Show Lantern Audio (recording)") : Recording.replaying ? qsTr("Show Lantern Audio (replay is on)") : qsTr("Show Lantern Audio")
    readonly property bool trayDemoOn: settings.demo
    function trayToggleDemo() { window.setDemo(!settings.demo) }
    property bool quitting: false
    // The welcome tour waits for a window someone can see.
    property bool tourSeen: false
    property bool tourAgain: false           // asked for in Settings
    property bool wasMaximized: false
    property bool hiddenToTray: false
    // The tray went away while the window was hidden in it (the tray service
    // refused or timed out at login, or the desktop's tray left): there's no
    // icon to bring it back with, so bring the window back now.
    onTrayWorksChanged: if (!trayWorks && hiddenToTray) Qt.callLater(function () {
        if (!window.trayWorks && window.hiddenToTray) window.showFromTray()
    })

    // ---- Our own title bar (Settings > Window and tray) -----------------
    readonly property bool ownBar: settings.own_title_bar
    readonly property bool edgeToEdge: visibility === Window.Maximized || visibility === Window.FullScreen
    // A soft shadow round the window. Only on Wayland, where the desktop
    // always blends windows; on X11 the blending can be switched off (KDE
    // does it for games), which would turn the shadow into a black frame.
    readonly property int shadow: ownBar && !edgeToEdge && Qt.platform.pluginName.startsWith("wayland") ? 12 : 0
    readonly property int grip: 6       // how far in from the edge a resize can start
    function minimizeButton() { if (minimizeDecision() === "hide") hideToTray(); else window.showMinimized() }
    function maximizeButton() { if (visibility === Window.Maximized) window.showNormal(); else window.showMaximized() }

    // What the close button does right now: "hide" or "quit".
    function closeDecision() { return (settings.close_action === "tray" && trayWorks && !quitting) ? "hide" : "quit" }
    function minimizeDecision() { return (settings.minimize_action === "tray" && trayWorks) ? "hide" : "taskbar" }

    function hideToTray() {
        if (!trayWorks) return false
        hiddenToTray = true
        window.hide()
        return true
    }
    function showFromTray() {
        hiddenToTray = false
        if (wasMaximized) window.showMaximized(); else window.showNormal()
        window.raise()
        window.requestActivate()
    }
    function toggleFromTray() {
        if (window.visible && window.visibility !== Window.Minimized) hideToTray(); else showFromTray()
    }
    // Recordings get finished and a bleeped mic comes back, however Lantern
    // Audio ends (logging out and "kill" come by onAboutToQuit).
    // Light rings off too, if that was chosen (src/lights_out.rs).
    function letGo() { DeviceHub.lights_out_now(); MixState.settle(); SoundHub.finish(); Recording.finish() }
    Connections { target: Qt.application; function onAboutToQuit() { window.letGo() } }
    // Lantern Audio doesn't close while a firmware update runs: Beacn's app
    // is working out of sight, and stopping it halfway could leave the
    // device without working firmware. Says so instead (true = blocked).
    function blockedByUpdate() {
        if (!FirmwareUpdate.busy) return false
        if (hiddenToTray || !window.visible) showFromTray()
        closeBlocked.visible = true
        closeBlockedTimer.restart()
        return true
    }
    function quitApp() {
        if (blockedByUpdate()) return
        quitting = true
        letGo()
        settings.save()
        DeviceHub.save_profiles()
        Qt.quit()
    }

    // Profile changes are saved a moment after they're made.
    Timer { interval: 2000; running: true; repeat: true; onTriggered: DeviceHub.save_profiles() }

    onClosing: (close) => {
        if (closeDecision() === "hide") { close.accepted = false; hideToTray() }
        else if (blockedByUpdate()) close.accepted = false
        else { quitting = true; letGo() }
    }
    onVisibilityChanged: (v) => {
        if (v === Window.Maximized) wasMaximized = true
        else if (v === Window.Windowed) wasMaximized = false
        // Desktops on X11 tell the app when it's minimized. (On Wayland the
        // desktop keeps that to itself; use the tray icon or the hide button.)
        if (v === Window.Minimized && minimizeDecision() === "hide") hideToTray()
    }

    Instantiator {
        id: qtTray
        active: window.trayKind === "qt"
        delegate: Platform.SystemTrayIcon {
            visible: true
            icon.source: "qrc:/qt/qml/LanternAudio/assets/lantern-64.png"
            tooltip: qsTr("Lantern Audio")
            onActivated: (reason) => {
                if (reason === Platform.SystemTrayIcon.Trigger || reason === Platform.SystemTrayIcon.DoubleClick) window.toggleFromTray()
            }
            menu: Platform.Menu {
                Platform.MenuItem {
                    text: window.trayToggleText
                    onTriggered: window.toggleFromTray()
                }
                Platform.MenuItem {
                    text: qsTr("Demo mode")
                    checkable: true
                    checked: window.trayDemoOn
                    onTriggered: window.trayToggleDemo()
                }
                Platform.MenuSeparator {}
                Platform.MenuItem { text: qsTr("Quit Lantern Audio"); onTriggered: window.quitApp() }
            }
        }
    }

    function startUp() {
        if (Theme.order.indexOf(settings.theme) >= 0) Theme.name = settings.theme
        DeviceHub.set_lights_out(settings.lights_out)
        DeviceHub.set_demo_mode(settings.demo)
        DeviceHub.refresh()
        if (!diagnostics.selftest) instance.listen()
        if (!diagnostics.selftest && settings.shortcut_keys) ShortcutKeys.turn_on()
        // Link's mutes stay as they were left, even after a restart.
        if (settings.link_send_muted) LinkHub.live_mute("send", "mute")
        if (settings.link_receive_muted) LinkHub.live_mute("receive", "mute")
        // Started at login: wait in the tray (or minimized, with no tray).
        const quiet = !diagnostics.selftest && (settings.start_in_tray || settings.started_at_login)
        if (quiet && trayWorks) hiddenToTray = true
        else if (quiet && settings.started_at_login) window.showMinimized()
        else window.show()
    }
    Component.onCompleted: startUp()

    // ---- Keyboard focus stays in sight ----------------------------------
    // Tab (or arrows) can move focus to a control scrolled out of its page;
    // scroll each page (Flickable) round it just enough to show it whole.
    // Not after a click or tap: what was clicked is already in sight, and
    // the page shouldn't jump under the pointer.
    property real pointerAt: 0
    property Item lastShown: null
    onActiveFocusItemChanged: Qt.callLater(window.showFocus)
    function showFocus() {
        const it = window.activeFocusItem
        // Focus coming back (window active again, a popup closed) isn't a move.
        let inRoot = false
        for (let q = it; q; q = q.parent) if (q === root) { inRoot = true; break }
        if (!inRoot || it === lastShown) return
        lastShown = it
        if (pointer.active || Date.now() - pointerAt < 250) return
        const m = 8
        for (let child = it, p = it.parent; p; child = p, p = p.parent) {
            // A Flickable, and the focused item is inside what it scrolls.
            if (p.contentItem !== child || p.flickableDirection === undefined) continue
            const r = it.mapToItem(child, 0, 0)
            if (p.contentHeight > p.height) {
                let y = p.contentY
                if (r.y + it.height + m > y + p.height) y = r.y + it.height + m - p.height
                if (r.y - m < y) y = r.y - m
                y = Math.max(p.originY, Math.min(p.originY + p.contentHeight - p.height, y))
                if (y !== p.contentY) p.contentY = y
            }
            if (p.contentWidth > p.width) {
                let x = p.contentX
                if (r.x + it.width + m > x + p.width) x = r.x + it.width + m - p.width
                if (r.x - m < x) x = r.x - m
                x = Math.max(p.originX, Math.min(p.originX + p.contentWidth - p.width, x))
                if (x !== p.contentX) p.contentX = x
            }
        }
    }
    // A box about to hide (a note, a question) with keyboard focus in it
    // hands focus on to the next control, so it isn't lost.
    function focusPast(box) {
        const f = window.activeFocusItem
        const inside = (it) => { for (let q = it; q; q = q.parent) if (q === box) return true; return false }
        if (!f || !inside(f)) return
        let n = f
        for (let i = 0; i < 500; i++) {
            n = n.nextItemInFocusChain(true)
            if (!n || n === f) return
            if (!inside(n)) { n.forceActiveFocus(Qt.TabFocusReason); return }
        }
    }

    // Frame meter for testing (LANTERN_FPS_METER=1). Prints once a second:
    // frames per second and the slowest single frame in milliseconds.
    FrameAnimation {
        running: diagnostics.fps_meter
        property real elapsed: 0
        property int frames: 0
        property real worst: 0
        onTriggered: {
            frames += 1
            elapsed += frameTime
            worst = Math.max(worst, frameTime)
            if (elapsed >= 1.0) {
                console.info("LANTERN_FPS " + (frames / elapsed).toFixed(1)
                            + " worst_frame_ms " + (worst * 1000).toFixed(1)) // not text
                frames = 0; elapsed = 0; worst = 0
            }
        }
    }

    // Everything drawn in the window, background included, so a screenshot
    // of this item is a screenshot of the whole window.
    // The shadow: rings of faint black, darker towards the window.
    Repeater {
        model: window.shadow
        Rectangle {
            required property int index
            anchors.fill: parent
            anchors.margins: index
            radius: window.shadow - index + 4
            color: "transparent"
            border.width: 1
            border.color: Qt.rgba(0, 0, 0, 0.18 * Math.pow((index + 1) / window.shadow, 2.2))
        }
    }

    Item {
        id: root
        objectName: "root"
        anchors.fill: parent
        anchors.margins: window.shadow
        Rectangle {
            anchors.fill: parent
            gradient: Gradient { GradientStop { position: 0; color: window.t.bg } GradientStop { position: 1; color: window.t.bg2 } }
        }
        Rectangle { visible: window.simple; anchors.fill: parent; color: Look.c.bg }

        // The Simple view's pages, at the left.
        EasyRail {
            id: easyRail
            objectName: "easyrail"
            visible: window.simple
            height: parent.height; page: window.easyPage
            textSize: settings.text_size
            win: window; demo: settings.demo
            canHide: window.trayWorks && !window.ownBar
            onPicked: (n) => window.easyPage = n
            onRecordPicked: window.openAdvanced(8)
        }

        // Left rail (Advanced)
        Rectangle {
            id: rail
            visible: !window.simple
            width: 76; height: parent.height
            color: window.t.rail
            border.color: window.t.light ? window.t.border : "transparent"
            Rectangle { visible: window.t.glow; anchors.right: parent.right; width: 1; height: parent.height; color: window.t.border }
            Icon { name: "lantern"; color: window.t.accent; width: 26; height: 26; anchors.horizontalCenter: parent.horizontalCenter; y: 14 }
            // With our own title bar, the top of the rail moves the window too.
            Item {
                visible: window.ownBar
                width: parent.width; height: 50
                DragHandler { target: null; onActiveChanged: if (active) window.startSystemMove() }
                TapHandler { onDoubleTapped: window.maximizeButton() }
            }
            Column {
                id: navCol
                // The page buttons sit between the Lantern mark and the buttons at
                // the foot of the rail. In a short window they get a little smaller
                // and closer together, so Settings is never cut off or covered.
                readonly property int count: navRep.model.length
                readonly property real room: rail.height - y - railFoot.height - railFoot.anchors.bottomMargin - 10
                readonly property bool squeezed: room < count * 56 + (count - 1) * 10
                readonly property int itemSize: squeezed ? Math.max(36, Math.min(56, Math.floor((room - (count - 1) * 4) / count))) : 56
                anchors.horizontalCenter: parent.horizontalCenter; y: 56; spacing: squeezed ? 4 : 10
                Repeater {
                    id: navRep
                    // [icon, name, page number]. Link sits after Routing; its page
                    // number comes after Settings so older page numbers stay put.
                    model: [["mixer", qsTr("Mixer"), 0], ["device", qsTr("Devices"), 1], ["strip", qsTr("Channel"), 2], ["mic", qsTr("Mic"), 3], ["headphones", qsTr("Headphones"), 4], ["route", qsTr("Routing"), 5], ["record", qsTr("Recording and sounds"), 8], ["link", qsTr("Lantern Link"), 7], ["gear", qsTr("Settings"), 6], ["flask", qsTr("Experimental"), 9]]
                    Rectangle {
                        id: navItem
                        required property var modelData
                        required property int index
                        readonly property int pageNo: modelData[2]
                        readonly property bool on: pageNo === window.page
                        objectName: "nav:" + pageNo
                        width: 56; height: navCol.itemSize
                        radius: window.t.metal ? 6 : (window.t.glow ? Math.min(18, height / 2 - 4) : Math.min(window.t.radius + 6, 28, height / 2))
                        color: on ? window.t.navOn
                                  : (navArea.containsMouse ? Qt.alpha(window.t.text, 0.06) : "transparent")
                        border.color: on && window.t.metal ? window.t.accent : "transparent"
                        border.width: on && window.t.metal ? 1 : 0
                        Rectangle { visible: navItem.on && !window.t.metal; width: 3; height: 26; radius: 2; color: window.t.accent; anchors.verticalCenter: parent.verticalCenter; x: -10 }
                        // The page's name stands under its icon; a short window has
                        // room for the icon only, and the name shows on hover.
                        readonly property bool named: height >= 50
                        Icon { anchors.horizontalCenter: parent.horizontalCenter; y: navItem.named ? 7 : (navItem.height - height) / 2; name: navItem.modelData[0]; width: navItem.named ? 25 : Math.min(28, navItem.height - 16); height: width; lw: 1.8; color: navItem.on ? window.t.accent : window.t.dim }
                        Txt {
                            objectName: "navname"
                            visible: navItem.named
                            anchors.horizontalCenter: parent.horizontalCenter; y: navItem.height - height - 5
                            width: 74; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
                            // A longer word, or Console's capitals, get a little smaller rather than cut.
                            fontSizeMode: Text.HorizontalFit; minimumPixelSize: 8
                            font.pixelSize: 11; font.letterSpacing: 0; text: navItem.pageNo === 8 ? qsTr("Recording") : navItem.modelData[1]
                            color: navItem.on ? window.t.accent : window.t.dim
                        }
                        MouseArea { id: navArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: window.page = navItem.pageNo }
                        Tip { area: navArea; text: navItem.named ? "" : navItem.modelData[1]; x: navItem.width + 10; y: (navItem.height - height) / 2 }
                        // Tab reaches each page button, Space or Enter opens it. The
                        // ring shows only with keyboard focus (a click doesn't focus).
                        activeFocusOnTab: true
                        Accessible.role: Accessible.PageTab
                        Accessible.name: navItem.modelData[1]
                        Accessible.selected: navItem.on
                        Accessible.onPressAction: window.page = navItem.pageNo
                        Keys.onSpacePressed: window.page = navItem.pageNo
                        Keys.onReturnPressed: window.page = navItem.pageNo
                        Keys.onEnterPressed: window.page = navItem.pageNo
                        Rectangle {
                            visible: navItem.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: navItem.radius + 3
                            color: "transparent"; border.width: 1; border.color: window.t.accent
                        }
                    }
                }
            }
            Column {
                id: railFoot
                anchors.horizontalCenter: parent.horizontalCenter; anchors.bottom: parent.bottom; anchors.bottomMargin: 14; spacing: 12
                // Hide to the tray: the way to "minimize to tray" on desktops
                // that don't tell apps about their own minimize button.
                Rectangle {
                    id: hideButton
                    objectName: "hidebutton"
                    visible: window.trayWorks && !window.ownBar
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: 40; height: 40; radius: 12
                    color: hideArea.containsMouse ? Qt.alpha(window.t.text, 0.06) : "transparent"
                    Icon { anchors.centerIn: parent; name: "tray"; width: 22; height: 22; lw: 1.8; color: hideArea.containsMouse ? window.t.accent : window.t.faint }
                    MouseArea { id: hideArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: window.hideToTray() }
                    Tip { area: hideArea; text: qsTr("Hide to the tray") }
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Button
                    Accessible.name: qsTr("Hide to the tray")
                    Accessible.onPressAction: window.hideToTray()
                    Keys.onSpacePressed: window.hideToTray()
                    Keys.onReturnPressed: window.hideToTray()
                    Keys.onEnterPressed: window.hideToTray()
                    Rectangle {
                        visible: hideButton.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: hideButton.radius + 3
                        color: "transparent"; border.width: 1; border.color: window.t.accent
                    }
                }
                // Recording, or keeping a replay: shown on every page, and a
                // click goes to where it's turned off.
                Rectangle {
                    id: recBadge
                    objectName: "recbadge"
                    visible: Recording.recording || Recording.replaying
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: 66; height: 24; radius: 12
                    readonly property color tone: Recording.recording ? window.t.danger : window.t.accent
                    readonly property string what: Recording.recording ? qsTr("Recording") : qsTr("Instant replay is on")
                    color: Qt.alpha(tone, 0.2)
                    Rectangle { x: 8; anchors.verticalCenter: parent.verticalCenter; width: 8; height: 8; radius: 4; color: recBadge.tone }
                    Txt { x: 20; width: 42; anchors.verticalCenter: parent.verticalCenter; font.pixelSize: 11; color: recBadge.tone; elide: Text.ElideRight
                        text: Recording.recording ? Math.floor(Recording.seconds / 60) + ":" + String(Recording.seconds % 60).padStart(2, "0") : qsTr("Replay") }
                    MouseArea { id: recArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: window.page = 8 }
                    Tip { area: recArea; text: recBadge.what }
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Button
                    Accessible.name: what
                    Accessible.onPressAction: window.page = 8
                    Keys.onSpacePressed: window.page = 8
                    Keys.onReturnPressed: window.page = 8
                    Keys.onEnterPressed: window.page = 8
                    Rectangle { visible: recBadge.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: 15; color: "transparent"; border.width: 1; border.color: window.t.accent }
                }
                Rectangle {
                    objectName: "demobadge"
                    visible: settings.demo
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: 60; height: 22; radius: 11; color: Qt.alpha(window.t.accent2, 0.2)
                    Txt { anchors.centerIn: parent; text: qsTr("Demo"); font.pixelSize: 11; color: window.t.accent2 }
                }
            }
        }

        MicGone {
            objectName: "micgone"
            demo: settings.demo; z: 50
            anchors.horizontalCenter: parent.horizontalCenter; anchors.bottom: parent.bottom; anchors.bottomMargin: 20
        }

        // The top of the window: Simple or Advanced, and our own title bar.
        Item {
            id: topBar
            anchors.left: window.simple ? easyRail.right : rail.right; anchors.right: parent.right; anchors.top: parent.top
            height: viewPick.height + 14
        }
        TitleBar {
            id: titleBar
            objectName: "titlebar"
            visible: window.ownBar
            win: window
            anchors.fill: topBar
            onMinimizeClicked: window.minimizeButton()
            onMaximizeClicked: window.maximizeButton()
            onCloseClicked: window.close()
            // Beside the switch, if there's room.
            textLeft: viewPick.anchors.leftMargin + viewPick.width + 16
        }
        EasyPick {
            id: viewPick
            objectName: "viewpick"
            anchors.left: topBar.left; anchors.leftMargin: window.simple ? Look.px(28) : 24; y: 8
            says: qsTr("View")
            choices: [qsTr("Simple"), qsTr("Advanced")]
            current: window.simple ? 0 : 1
            onPicked: (i) => window.showView(i === 1)
        }

        Item {
            id: area
            objectName: "area"
            anchors.left: topBar.left; anchors.right: parent.right; anchors.top: topBar.bottom; anchors.bottom: parent.bottom
            MixerPage {
                anchors.fill: parent; visible: window.openPage === 0; demo: settings.demo; live: window.levels
                onOpenChannel: (i) => { MixState.selected = i; window.page = 2 }
                onOpenMic: { micPage.tab = 0; window.page = 3 }
            }
            DevicesPage {
                anchors.fill: parent; visible: window.openPage === 1
                devices: window.devices; scanning: DeviceHub.scanning; demo: settings.demo
                onRescan: DeviceHub.refresh()
                onTryDemo: window.setDemo(true)
                onMixInput: (id, turn, index, value) => mixBridge.input(id, turn, index, value)
            }
            ChannelPage { anchors.fill: parent; visible: window.openPage === 2; demo: settings.demo }
            MicPage { id: micPage; anchors.fill: parent; visible: window.openPage === 3; onScreen: visible && window.visible && window.drawn; devices: window.devices; micLevel: window.metering && window.micHeard ? window.levels[1] : -1; onTryDemo: window.setDemo(true) }
            HeadphonesPage { id: headphonesPage; onOpenChannel: { if (MixState.selected < 2) MixState.selected = 6; window.page = 2 } anchors.fill: parent; visible: window.openPage === 4; devices: window.devices; micLevel: window.metering && window.micHeard ? window.levels[1] : -1; onTryDemo: window.setDemo(true) }
            RoutingPage { anchors.fill: parent; visible: window.openPage === 5; demo: settings.demo }
            SettingsPage {
                id: settingsPage
                anchors.fill: parent; visible: window.openPage === 6
                devices: window.devices
                onShowTour: window.tourAgain = true
                shortcutKeys: settings.shortcut_keys
                onShortcutKeysPicked: (on) => window.setShortcutKeys(on)
                language: settings.language
                languages: JSON.parse(settings.languages_json)
                onLanguagePicked: (code) => { settings.language = code; settings.save() }
                remoteControl: settings.remote_control
                onRemoteControlPicked: (on) => { settings.remote_control = on; settings.save() }
                demo: settings.demo
                onDemoToggled: (on) => window.setDemo(on)
                closeAction: settings.close_action
                minimizeAction: settings.minimize_action
                startInTray: settings.start_in_tray
                startAtLogin: settings.start_at_login
                onStartAtLoginPicked: (on) => { loginError = settings.set_login_start(on) }
                trayWorks: window.trayWorks
                onCloseActionPicked: (a) => { settings.close_action = a; settings.save() }
                onMinimizeActionPicked: (a) => { settings.minimize_action = a; settings.save() }
                onStartInTrayPicked: (on) => { settings.start_in_tray = on; settings.save() }
                ownTitleBar: settings.own_title_bar
                onOwnTitleBarPicked: (on) => { settings.own_title_bar = on; settings.save() }
            }
            LinkPage {
                anchors.fill: parent; visible: window.openPage === 7
                demo: settings.demo
                lockSound: settings.link_lock_sound
                onTryDemo: window.setDemo(true)
                onLockSoundPicked: (on) => { settings.link_lock_sound = on; settings.save() }
                pcName: settings.link_pc_name
                onPcNamePicked: (n) => window.namePc(n)
            }

            RecordPage { objectName: "recordpage"; anchors.fill: parent; visible: window.openPage === 8; demo: settings.demo }
            ExperimentalPage {
                objectName: "experimentalpage"
                anchors.fill: parent; visible: window.openPage === 9
                demo: settings.demo
                lightsOut: settings.lights_out
                onLightsOutPicked: (on) => { settings.lights_out = on; settings.save(); DeviceHub.set_lights_out(on) }
                onOpenPage: (n) => { window.page = n }
            }

            // ---- The Simple view's pages (qml/easy) ----
            EasySound {
                objectName: "easysoundpage"
                anchors.fill: parent; visible: window.simple && window.easyPage === 0
                demo: settings.demo; devices: window.devices; live: window.levels; micHeard: window.metering && window.micHeard
                asList: settings.easy_list
                onListPicked: (on) => { settings.easy_list = on; settings.save() }
                onOpenMic: window.easyPage = 1
            }
            EasyMic {
                objectName: "easymicpage"
                anchors.fill: parent; visible: window.simple && window.easyPage === 1; onScreen: visible && window.visible && window.drawn
                demo: settings.demo; devices: window.devices; micLevel: window.metering && window.micHeard ? window.levels[1] : -1
                onTryDemo: window.setDemo(true)
                onLookAgain: DeviceHub.refresh()
            }
            EasyPcs {
                objectName: "easypcspage"
                anchors.fill: parent; visible: window.simple && window.easyPage === 2
                demo: settings.demo; pcName: settings.link_pc_name
                onPcNamePicked: (n) => window.namePc(n)
                onAdvanced: window.openAdvanced(7)
            }
            EasySettings {
                id: easySettings
                objectName: "easysettingspage"
                anchors.fill: parent; visible: window.simple && window.easyPage === 3
                demo: settings.demo; settings: window.saved; trayWorks: window.trayWorks
                onTextSizePicked: (size) => { settings.text_size = size; settings.save() }
                onLanguagePicked: (code) => { settings.language = code; settings.save() }
                onCloseActionPicked: (a) => { settings.close_action = a; settings.save() }
                onStartAtLoginPicked: (on) => { loginError = settings.set_login_start(on) }
                onDemoToggled: (on) => window.setDemo(on)
                onReportAsked: report = diagnostics.app_report(settingsPage.reportFacts())
                onShowTour: window.tourAgain = true
                onAdvanced: window.openAdvanced(6)
            }

            // Offers to look after the computer's sound, once.
            SoundOffer {
                id: soundOffer
                z: 6
                anchors.fill: parent
                property bool testing: false        // the self-test opens it
                visible: testing || (!settings.sound_asked && !settings.demo && !diagnostics.selftest && window.tourSeen
                                     && (stage !== "ask" || SoundHub.state === "off"))
                // Whoever has the channels on already isn't asked, also not
                // when they switch them off one day.
                readonly property bool settled: SoundHub.state === "on" && stage === "ask" && !testing && !settings.demo && !diagnostics.selftest
                onSettledChanged: if (settled && !settings.sound_asked) { settings.sound_asked = true; settings.save() }
                property bool startedLogin: false  // it wasn't on before the yes
                onYes: { startedLogin = !settings.start_at_login; settings.set_login_start(true) }
                onFinished: (on) => { if (!on && startedLogin) settings.set_login_start(false); startedLogin = false; window.focusPast(soundOffer); testing = false; settings.sound_asked = true; settings.save() }
            }

            // The look round the app, the first time its window opens.
            Welcome {
                id: tour
                objectName: "tour"
                z: 4
                visible: window.tourAgain || (!settings.welcome_done && window.tourSeen && !soundOffer.visible && !diagnostics.selftest)
                anchors.right: parent.right; anchors.bottom: parent.bottom; anchors.margins: 20
                width: Math.min(parent.width - 40, Look.px(400))
                simple: window.simple
                onTurnTo: (page, place) => { if (window.simple) { window.easyPage = page; return } window.page = page; if (place !== "") Qt.callLater(settingsPage.bring, place) }
                onFinished: { window.focusPast(tour); window.tourAgain = false; settings.welcome_done = true; settings.save() }
            }

            // A profile that uses phantom power asks before turning it on,
            // since some microphones can be harmed by it.
            Rectangle {
                id: phantomAsk
                objectName: "phantomask"
                visible: DeviceHub.phantom_question !== ""
                z: 5
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.bottom: parent.bottom; anchors.bottomMargin: 20
                width: Math.min(parent.width - 48, 460)
                height: askCol.height + 28
                radius: Math.min(window.t.radius, 12)
                color: window.t.bg; border.color: window.t.accent
                Column {
                    id: askCol
                    x: 18; y: 14; width: parent.width - 36; spacing: 8
                    Txt { width: parent.width; wrapMode: Text.WordWrap; font.weight: Font.DemiBold; font.pixelSize: 14
                        text: qsTr("Turn on phantom power (48 V)?") }
                    Txt { objectName: "phantomask:text"; width: parent.width; wrapMode: Text.WordWrap; color: window.t.dim; font.pixelSize: 12
                        text: qsTr("The profile “") + DeviceHub.phantom_question + qsTr("” uses it. Condenser mics need it, but some older ribbon mics can be harmed by it. If you're not sure which mic is plugged in, leave it off.") }
                    // Right-aligned, in reading order, so Tab goes left to right.
                    Row {
                        spacing: 8; x: parent.width - width
                        PillButton { objectName: "phantomask:off"; text: qsTr("Leave it off"); onClicked: { window.focusPast(phantomAsk); DeviceHub.answer_phantom(false) } }
                        PillButton { objectName: "phantomask:on"; text: qsTr("Turn it on"); primary: true; onClicked: { window.focusPast(phantomAsk); DeviceHub.answer_phantom(true) } }
                    }
                }
            }
            // A device came in with settings of its own: kept as a profile.
            DeviceKept {
                id: deviceKept
                z: 5
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.top: parent.top; anchors.topMargin: 20
                width: Math.min(parent.width - 48, 480)
                onLeaving: window.focusPast(deviceKept)
            }
            // A profile raising headphone volume does it a little at a time.
            Timer { interval: 120; repeat: true; running: DeviceHub.ramping; onTriggered: DeviceHub.step_ramp() }

            // Shown when closing or quitting is refused during a firmware
            // update.
            Rectangle {
                id: closeBlocked
                objectName: "closeblocked"
                visible: false
                z: 6
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.top: parent.top; anchors.topMargin: 20
                width: Math.min(parent.width - 48, 460)
                height: closeBlockedText.height + 28
                radius: Math.min(window.t.radius, 12)
                color: window.t.bg; border.color: window.t.danger
                Txt {
                    id: closeBlockedText
                    objectName: "closeblocked:text"
                    x: 18; y: 14; width: parent.width - 36; wrapMode: Text.WordWrap
                    text: FirmwareUpdate.can_cancel
                          ? qsTr("Lantern Audio stays open while it's updating firmware. Press Stop first if you want to close it.")
                          : qsTr("Lantern Audio stays open until the firmware update is done. Closing it now could leave your device without working firmware.")
                }
                Timer { id: closeBlockedTimer; interval: 9000; onTriggered: closeBlocked.visible = false }
                Connections {
                    target: FirmwareUpdate
                    function onBusyChanged() {
                        if (FirmwareUpdate.busy) return
                        closeBlocked.visible = false
                        DeviceHub.after_update()
                    }
                }
            }

            // A short note when a device didn't take a change. The setting
            // has already gone back to what the device holds.
            Rectangle {
                id: notice
                objectName: "devicenotice"
                visible: DeviceHub.notice !== ""
                anchors.horizontalCenter: parent.horizontalCenter
                // Above the phantom power question when that's showing too.
                anchors.bottom: parent.bottom; anchors.bottomMargin: phantomAsk.visible ? phantomAsk.height + 32 : 20
                width: Math.min(parent.width - 48, noticeText.implicitWidth + 64)
                height: noticeText.height + 24
                radius: Math.min(window.t.radius, 12)
                color: window.t.bg; border.color: window.t.danger
                Txt {
                    id: noticeText
                    x: 16; anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - 56; wrapMode: Text.WordWrap
                    text: DeviceHub.notice
                    // A new note gets its own full time on screen.
                    onTextChanged: if (noticeText.text !== "") noticeTimer.restart()
                }
                Txt {
                    id: noticeClose
                    objectName: "devicenotice:close"
                    anchors.right: parent.right; anchors.rightMargin: 14; anchors.verticalCenter: parent.verticalCenter
                    text: "\u00d7"; font.pixelSize: 18; color: window.t.dim
                    function hide() { window.focusPast(notice); DeviceHub.clear_notice() }
                    MouseArea { anchors.fill: parent; anchors.margins: -8; cursorShape: Qt.PointingHandCursor; onClicked: noticeClose.hide() }
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Button
                    Accessible.name: qsTr("Hide this note")
                    Accessible.onPressAction: noticeClose.hide()
                    Keys.onSpacePressed: noticeClose.hide()
                    Keys.onReturnPressed: noticeClose.hide()
                    Keys.onEnterPressed: noticeClose.hide()
                    Rectangle {
                        visible: noticeClose.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: 4
                        color: "transparent"; border.width: 1; border.color: window.t.accent
                    }
                }
                Timer {
                    id: noticeTimer
                    running: notice.visible; interval: 9000
                    onTriggered: noticeClose.hide()
                }
            }
        }
    }

    // A thin edge round the window when we draw our own title bar, so it
    // stands apart from what's behind it (the desktop draws none for us).
    Rectangle {
        visible: window.ownBar && !window.edgeToEdge
        anchors.fill: root
        color: "transparent"
        border.width: 1
        border.color: window.t.edge
    }

    // Resizing from the edges and corners, done by the desktop so it feels
    // native. Only with our own title bar; otherwise the desktop's frame does it.
    Item {
        id: grips
        objectName: "grips"
        visible: window.ownBar && !window.edgeToEdge
        anchors.fill: parent
        readonly property int g: window.shadow + window.grip
        component Grip: MouseArea {
            property int edges
            hoverEnabled: true
            onPressed: window.startSystemResize(edges)
        }
        Grip { edges: Qt.LeftEdge; cursorShape: Qt.SizeHorCursor; x: 0; y: grips.g; width: grips.g; height: parent.height - 2 * grips.g }
        Grip { edges: Qt.RightEdge; cursorShape: Qt.SizeHorCursor; x: parent.width - grips.g; y: grips.g; width: grips.g; height: parent.height - 2 * grips.g }
        Grip { edges: Qt.TopEdge; cursorShape: Qt.SizeVerCursor; x: grips.g; y: 0; width: parent.width - 2 * grips.g; height: window.shadow + 4 }
        Grip { edges: Qt.BottomEdge; cursorShape: Qt.SizeVerCursor; x: grips.g; y: parent.height - grips.g; width: parent.width - 2 * grips.g; height: grips.g }
        Grip { edges: Qt.TopEdge | Qt.LeftEdge; cursorShape: Qt.SizeFDiagCursor; x: 0; y: 0; width: grips.g + 6; height: window.shadow + 4 }
        Grip { edges: Qt.TopEdge | Qt.RightEdge; cursorShape: Qt.SizeBDiagCursor; x: parent.width - width; y: 0; width: grips.g + 6; height: window.shadow + 4 }
        Grip { edges: Qt.BottomEdge | Qt.LeftEdge; cursorShape: Qt.SizeBDiagCursor; x: 0; y: parent.height - height; width: grips.g + 6; height: grips.g + 6 }
        Grip { edges: Qt.BottomEdge | Qt.RightEdge; cursorShape: Qt.SizeFDiagCursor; x: parent.width - width; y: parent.height - height; width: grips.g + 6; height: grips.g + 6 }
    }

    // Sees every press and release without taking it (see showFocus). Last
    // and on top, so it sees a press even when a control below takes it.
    Item { anchors.fill: parent; PointHandler { id: pointer; acceptedButtons: Qt.AllButtons; onActiveChanged: window.pointerAt = Date.now() } }

    // The self-test drives the real window (`lantern-audio selftest`).
    Loader {
        active: diagnostics.selftest
        source: "SelfTest.qml"
        onLoaded: { item.win = window; item.root = root; item.settings = settings; item.diagnostics = diagnostics; item.start() }
    }
}

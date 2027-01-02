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
    // Simple has pages of its own (qml/easy), Advanced has them all.
    // Both show the same sound and settings, so changing over changes
    // nothing else. The choice is remembered.
    readonly property bool simple: !settings.advanced
    property int easyPage: 0
    // Simple has a page for a Mix or Mix Create, only while one is there.
    readonly property bool mixerHere: devices.some((d) => d.kind === "mix" || d.kind === "mixcreate")
    onMixerHereChanged: if (!mixerHere && easyPage === 4) easyPage = 0
    readonly property int openPage: simple ? -1 : page     // -1: none of Advanced's
    // The page on the other side that's about the same thing comes along.
    function showView(advanced) {
        if (settings.advanced === advanced) return
        if (advanced) { if (easyTwin(page) !== easyPage) page = [0, 3, 7, 6, 1][easyPage] }
        else easyPage = easyTwin(page)
        settings.advanced = advanced
        settings.save()
    }
    // (Devices with a mixer picked is about "My mixer".)
    function easyTwin(n) { return n === 1 && mixerHere && DeviceHub.current_kind.indexOf("mix") === 0 ? 4 : n === 3 || n === 4 ? 1 : n === 7 ? 2 : n === 1 || n === 6 || n === 9 ? 3 : 0 }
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
    // nothing listens for the window (a Mix's own meters go on, see MixBridge). Order: Main Out, Mic,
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
        if (!metering) { levels = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]; MixState.hearApps("{}", true) }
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
            MixState.hearApps(SoundHub.app_levels())
            window.micHeard = got.length > 1 && Number(got[1]) >= 0
        }
    }
    // A Mix's or Mix Create's screen, lights, knobs and buttons.
    MixBridge { id: mixBridge; objectName: "mixbridge"; demo: settings.demo; windowMeters: window.metering; windowLevels: window.levels }
    PcVolume { on: Qt.platform.os === "windows" && !settings.demo && !diagnostics.selftest }
    Diagnostics { id: diagnostics }
    AppInstance {
        id: instance
        onShow_requested: window.showFromTray()
        // Another program on this PC, only while Settings allows it.
        onAsked: (act) => answer = settings.remote_control ? remote.act(act)
            : qsTr("no Turn on \"Let other programs on this PC control Lantern Audio\" in Settings first.")
    }
    RemoteBridge { id: remote; objectName: "remotebridge"; micState: trayMic; demo: settings.demo; devices: window.devices; mixBridge: mixBridge; onShowWindow: window.showFromTray(); onTell: (title, text) => diagnostics.tell(title, text) }
    Connections {
        target: ShortcutKeys
        function onPressed(act) { remote.act(act) }
        function onOwn_jsonChanged() { if (settings.own_keys !== ShortcutKeys.own_json) { settings.own_keys = ShortcutKeys.own_json; settings.save() } }
    }
    Connections {
        target: LinkHub
        function onHome_wantedChanged() { if (settings.link_home_on !== LinkHub.home_wanted) { settings.link_home_on = LinkHub.home_wanted; settings.save() } }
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
    // Lantern Link's video: its windows and messages, whatever page is open.
    LinkFiles { id: linkFiles; objectName: "linkfiles"; onAsk: (title, text) => { diagnostics.ask(title, text); if (title !== "" && window.visible) window.alert(0) } pcs: linkVideo.pcs; inFront: window.visible && window.active; onLinkPage: window.openPage === 7 || window.simple && window.easyPage === 2; onTell: (title, text) => diagnostics.tell(title, text); onFolderPicked: (folder) => { settings.link_files_folder = folder; settings.save() } }
    LinkVideo { id: linkVideo; objectName: "linkvideo"; inFront: window.visible && window.active; onTell: (title, text) => diagnostics.tell(title, text) }
    // Files that wait for an answer: said on every page, an amber dot on the
    // tray icon, and a desktop message that stays (cpp/waiting_notice.cpp).
    readonly property string waitingText: linkFiles.waitingText
    readonly property bool trayWaiting: waitingText !== ""
    function openWaiting() {
        if (simple) easyPage = 2; else page = 7
        if (!window.visible || !window.active) showFromTray()
        Qt.callLater(showAsking)
    }
    // The question, into view, when several PCs make the page long.
    function showAsking() {
        const look = (it) => {
            if (!it || !it.visible) return null
            if (/^(easyfiles:in:title|files:.*:in:title)$/.test(it.objectName) && it.text !== "") return it
            for (let i = 0; i < it.children.length; i++) { const f = look(it.children[i]); if (f) return f }
            return null
        }
        const it = look(area)
        let p = it
        while (p && p.contentY === undefined) p = p.parent
        if (!p) return
        const y = it.mapToItem(p.contentItem, 0, 0).y
        if (y < p.contentY || y + 160 > p.contentY + p.height) p.contentY = Math.max(0, Math.min(y - 60, p.contentHeight - p.height))
    }
    readonly property bool trayShowing: linkBar.visible
    readonly property string trayStopText: trayShowing ? qsTr("Stop showing video") : ""
    function trayStopShowing() { linkBar.stopAll() }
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
        noShortcutKeys = false; shortcutKeysAsked = on
        if (on) { ShortcutKeys.own_json = settings.own_keys; ShortcutKeys.turn_on() } else ShortcutKeys.turn_off()
    }
    // Turned on by hand on a desktop that can't do it: the switch goes back
    // off, and the page says what to do instead. (At a start the desktop may
    // only be slow, so there it stays on.)
    property bool shortcutKeysAsked: false
    property bool noShortcutKeys: false
    function shortcutKeysAnswer(state) {
        if (state === "asking" || state === "off") return
        if (state === "missing" && shortcutKeysAsked) { setShortcutKeys(false); noShortcutKeys = true }
        shortcutKeysAsked = false
    }
    Connections { target: ShortcutKeys; function onStateChanged() { Qt.callLater(window.shortcutKeysAnswer, ShortcutKeys.state) } }

    Connections {
        target: Theme
        function onNameChanged() { if (settings.theme !== Theme.name) { settings.theme = Theme.name; settings.save() } }
    }

    // The name other PCs see. Saved first, so Link reads the new one.
    // Nothing under way ends for it.
    function namePc(n) {
        const was = settings.link_pc_name
        settings.link_pc_name = n
        if (settings.link_pc_name === was) return
        settings.save(); LinkHub.live_rename()
    }

    function setDemo(on) {
        // Already on with every pretend device unplugged: start demo mode
        // afresh, which plugs the pretend devices back in.
        if (on && DeviceHub.demo) DeviceHub.set_demo_mode(false)
        settings.demo = on
        settings.save()
        DeviceHub.set_demo_mode(on)
        if (!on) Qt.callLater(window.linkAgain)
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
    // The same mute as "Mute my mic" on the Sound page.
    EasyMicState { id: trayMic; every: true; demo: settings.demo; devices: window.devices }
    // (Also a mic that's there but can't be reached: its mute is ours.)
    readonly property bool trayMicThere: trayMic.there
    readonly property bool trayMicMuted: trayMicThere && trayMic.muted
    // Crossed out only when no program can hear the mic.
    readonly property bool trayMicOff: trayMicThere && trayMic.really
    readonly property string trayMicText: !trayMicThere ? "" : trayMic.muted ? qsTr("Unmute my mic") : qsTr("Mute my mic")
    readonly property string trayTip: trayShowing ? linkBar.plain : trayWaiting ? waitingText : trayMicMuted ? qsTr("Your mic: %1").arg(trayMic.says) : ""
    function trayMuteMic() { if (trayMicThere) trayMic.setMuted(!trayMic.muted) }
    // Muted by Lantern Audio, for friends or for everyone: that stays when it
    // closes, so closing asks (qml/easy/EasyMicClose.qml) and the next start
    // says so (qml/MicStillMuted.qml). Not for pretend gear.
    property bool pretendGear: settings.demo && DeviceHub.real_mic_mute < 0
    readonly property bool micOff: !pretendGear && trayMicThere && (trayMic.nobody || trayMic.chatOnly)
    // Whoever mutes it now knows: only a mute from before is said.
    property bool micWasOn: false
    property bool micStillMuted: false
    onMicOffChanged: micStillMuted = micOff && !micWasOn
    Timer { interval: 1500; running: !window.pretendGear && window.trayMicThere && !window.micOff && !window.micWasOn; onTriggered: window.micWasOn = true }
    // Lantern's own mics go away with the channels, and a mute made only
    // there would end unasked: the mic itself takes it over.
    readonly property bool channelsWanted: SoundHub.enabled
    onChannelsWantedChanged: {
        muteWhenBack = false
        if (channelsWanted || pretendGear || trayMic.really || !trayMic.anyPut) return
        if (!trayMicThere) { muteWhenBack = true; return }
        // At once, before the sound restarts; then the bar says it.
        if (DeviceHub.mute_mics(1) === 1) Qt.callLater(() => { window.micStillMuted = window.micOff })
    }
    // (With the mic unplugged: as soon as it's back.)
    property bool muteWhenBack: false
    onTrayMicThereChanged: if (trayMicThere && muteWhenBack) { muteWhenBack = false; if (DeviceHub.mute_mics(1) === 1) Qt.callLater(() => { window.micStillMuted = window.micOff }) }
    function micOnAgain() { if (trayMic.chatPut) trayMic.clearMixer(); trayMic.setMuted(false); MixState.settle() }
    // True: it asks first, and closes later or not at all.
    property bool micAnswered: false
    function micAsks() {
        if (!micOff || micAnswered || diagnostics.session_ending()) return false
        if (hiddenToTray || !window.visible || visibility === Window.Minimized) showFromTray()
        micClose.begin()
        return true
    }
    readonly property alias closingAsk: micClose
    EasyMicClose { id: micClose; really: trayMic.really; some: !trayMic.nobody; turnOn: window.micOnAgain; onGoOn: { window.micAnswered = true; window.quitApp(); window.micAnswered = window.quitting } }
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
    // Qt.exit, not Qt.quit: that may ask every window first, and one with
    // another PC's video says no to closing (it goes once watching ends).
    property var ending: () => Qt.exit(0)    // (the self-test only counts it)
    function endNow() { ending() }
    function quitApp() {
        if (blockedByUpdate() || micAsks()) return
        quitting = true
        letGo()
        settings.save()
        DeviceHub.save_profiles()
        endNow()
    }

    // Profile changes are saved a moment after they're made.
    Timer { interval: 2000; running: true; repeat: true; onTriggered: DeviceHub.save_profiles() }

    onClosing: (close) => {
        if (closeDecision() === "hide") { close.accepted = false; hideToTray() }
        else if (blockedByUpdate() || micAsks()) close.accepted = false
        else { quitting = true; letGo(); Qt.callLater(endNow) }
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
            id: qtIcon
            visible: true
            // PawOS takes a row that has no words yet for a line, and leaves
            // it one. So they all start as lines, and become rows once they
            // have their words; one that comes later never has none.
            property bool fresh: true
            Component.onCompleted: Qt.callLater(() => fresh = false)
            icon.source: window.trayShowing ? "qrc:/qt/qml/LanternAudio/assets/lantern-showing-64.png" : "qrc:/qt/qml/LanternAudio/assets/lantern-" + (window.trayMicOff ? "muted-" : "") + (window.trayWaiting ? "waiting-" : "") + "64.png"
            tooltip: window.trayTip !== "" ? qsTr("Lantern Audio") + ": " + window.trayTip : qsTr("Lantern Audio")
            // A double-click comes as a click and then a double-click, or only
            // as the second where the taskbar is older. Once is enough.
            property double clicked: 0
            onActivated: (reason) => {
                if (reason === Platform.SystemTrayIcon.Trigger) clicked = Date.now()
                else if (reason !== Platform.SystemTrayIcon.DoubleClick || Date.now() - clicked < 1500) return
                window.toggleFromTray()
            }
            menu: Platform.Menu {
                Platform.MenuItem {
                    separator: qtIcon.fresh
                    text: window.trayToggleText
                    onTriggered: window.toggleFromTray()
                }
                Platform.MenuItem { visible: window.trayMicText !== ""; text: window.trayMicText || " "; onTriggered: window.trayMuteMic() }
                Platform.MenuItem { visible: window.trayStopText !== ""; text: window.trayStopText || " "; onTriggered: window.trayStopShowing() }
                Platform.MenuItem {
                    separator: qtIcon.fresh
                    text: qsTr("Demo mode")
                    checkable: true
                    checked: window.trayDemoOn
                    onTriggered: window.trayToggleDemo()
                }
                Platform.MenuSeparator {}
                Platform.MenuItem { separator: qtIcon.fresh; text: qsTr("Quit Lantern Audio"); onTriggered: window.quitApp() }
            }
        }
    }

    // The port was taken (the Lantern Link app is open, say): tried again until
    // it's free, as that app does.
    Timer { interval: 5000; repeat: true; running: LinkHub.home_wanted && !LinkHub.live_running && LinkHub.live_port_taken && !settings.demo; onTriggered: window.linkAgain() }
    function linkAgain() { if (LinkHub.home_wanted && !settings.demo && !diagnostics.selftest) LinkHub.live_start() }
    function startUp() {
        LinkHub.live_keep_video_card(settings.link_video_card)
        if (!LinkHub.live_files_folder(settings.link_files_folder)) LinkHub.live_files_folder("")
        if (Theme.order.indexOf(settings.theme) >= 0) Theme.name = settings.theme
        DeviceHub.set_lights_out(settings.lights_out)
        DeviceHub.set_demo_mode(settings.demo)
        DeviceHub.refresh()
        if (!diagnostics.selftest) instance.listen()
        ShortcutKeys.own_json = settings.own_keys
        if (!diagnostics.selftest && settings.shortcut_keys) ShortcutKeys.turn_on()
        // Link's mutes stay as they were left, even after a restart.
        if (settings.link_send_muted) LinkHub.live_mute("send", "mute")
        if (settings.link_receive_muted) LinkHub.live_mute("receive", "mute")
        // Link is on again if the person had it on. (Showing a screen never
        // starts by itself, and neither does a PC in another home.)
        LinkHub.home_wanted = settings.link_home_on
        linkAgain()
        // Never bigger than the screen has room for (a laptop at 150%), or the
        // close button would be out of reach. (The self-test's pretend screen
        // is smaller than any real one.)
        const roomX = Screen.desktopAvailableWidth, roomY = Screen.desktopAvailableHeight
        if (!diagnostics.selftest && roomX > 0 && roomY > 0 && (width > roomX || height > roomY)) {
            width = Math.max(minimumWidth, Math.min(width, roomX - 24))
            height = Math.max(minimumHeight, Math.min(height, roomY - 24))
            x = Screen.virtualX + Math.max(0, (roomX - width) / 2)
            y = Screen.virtualY + Math.max(0, (roomY - height) / 2)
        }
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
            color: window.t.bg
        }
        Rectangle { visible: window.simple; anchors.fill: parent; color: Look.c.bg }

        // The Simple view's pages, at the left.
        EasyRail {
            id: easyRail
            objectName: "easyrail"
            visible: window.simple
            height: parent.height; page: window.easyPage
            textSize: settings.text_size
            win: window; demo: settings.demo; waits: window.trayWaiting; mixer: window.mixerHere
            canHide: window.trayWorks && !window.ownBar
            onPicked: (n) => window.easyPage = n
            onRecordPicked: window.openAdvanced(8)
        }

        // The Advanced view's.
        AdvancedRail {
            id: rail
            objectName: "rail"
            visible: !window.simple
            height: parent.height; page: window.page
            wide: root.width >= 1400; waits: window.trayWaiting
            win: window; demo: settings.demo
            canHide: window.trayWorks && !window.ownBar
            onPicked: (n) => window.page = n
        }

        MicGone {
            id: micGoneBar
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

        // While this PC shows video to another one, on every page.
        LinkShowingBar { id: linkBar; objectName: "showing"; anchors.left: topBar.left; anchors.right: parent.right; anchors.top: topBar.bottom; pcs: linkVideo.pcs }

        LinkWaitingBar { id: waitingBar; objectName: "waiting"; visible: window.trayWaiting && !linkFiles.onLinkPage; anchors.left: topBar.left; anchors.right: parent.right; anchors.top: linkBar.bottom; text: window.waitingText; onOpen: window.openWaiting() }

        // Still muted from an earlier time: on every page of Advanced, and on
        // the first one of Simple.
        MicStillMuted {
            id: stillMuted
            objectName: "stillmuted"
            shown: window.micStillMuted && (!window.simple || window.easyPage === 0)
            really: trayMic.really; some: !trayMic.nobody
            anchors.left: topBar.left; anchors.right: parent.right; anchors.top: waitingBar.bottom
            onTurnOn: window.micOnAgain()
        }

        Item {
            id: area
            objectName: "area"
            anchors.left: topBar.left; anchors.right: parent.right; anchors.top: stillMuted.bottom; anchors.bottom: parent.bottom
            MixerPage {
                anchors.fill: parent; visible: window.openPage === 0; demo: settings.demo; live: window.levels
                onOpenChannel: (i) => { MixState.selected = i; window.page = 2 }
                onOpenMic: { micPage.tab = 0; window.page = 3 }
            }
            DevicesPage {
                anchors.fill: parent; visible: window.openPage === 1
                devices: window.devices; scanning: DeviceHub.scanning; demo: settings.demo
                onRescan: DeviceHub.refresh()
                onOpenPage: (n) => { window.page = n }
                onTryDemo: window.setDemo(true)
                onMixInput: (id, turn, index, value) => mixBridge.input(id, turn, index, value)
            }
            ChannelPage { anchors.fill: parent; visible: window.openPage === 2; demo: settings.demo }
            MicPage { id: micPage; onOpenDevices: window.page = 1; anchors.fill: parent; visible: window.openPage === 3; onScreen: visible && window.visible && window.drawn; devices: window.devices; micLevel: window.metering && window.micHeard ? window.levels[1] : -1; onTryDemo: window.setDemo(true) }
            HeadphonesPage { id: headphonesPage; onOpenDevices: window.page = 1; demo: settings.demo; onOpenChannel: { if (MixState.selected < 2) MixState.selected = 6; window.page = 2 } anchors.fill: parent; visible: window.openPage === 4; devices: window.devices; micLevel: window.metering && window.micHeard ? window.levels[1] : -1; onTryDemo: window.setDemo(true) }
            WhoHearsPage {
                objectName: "whohears"
                anchors.fill: parent; visible: window.openPage === 5; demo: settings.demo
                asBoxes: settings.who_boxes
                onViewPicked: (boxes) => { settings.who_boxes = boxes; settings.save() }
            }
            SettingsPage {
                id: settingsPage
                anchors.fill: parent; visible: window.openPage === 6
                devices: window.devices
                onShowTour: window.tourAgain = true
                shortcutKeys: settings.shortcut_keys
                noShortcutKeys: window.noShortcutKeys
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
                lightsOut: settings.lights_out
                onOpenLight: { micPage.tab = 1; window.page = 3 }
                onLightsOutPicked: (on) => { settings.lights_out = on; settings.save(); DeviceHub.set_lights_out(on) }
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
                onVideoCardPicked: (on) => { LinkHub.live_set_video_card(on); settings.link_video_card = on; settings.save() }
                pcName: settings.link_pc_name
                onPcNamePicked: (n) => window.namePc(n)
            }

            RecordPage { objectName: "recordpage"; anchors.fill: parent; visible: window.openPage === 8; demo: settings.demo }
            ExperimentalPage {
                objectName: "experimentalpage"
                anchors.fill: parent; visible: window.openPage === 9
                demo: settings.demo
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
                onMoreLight: { window.showView(true); micPage.tab = 1; window.page = 3 }
            }
            EasyPcs {
                objectName: "easypcspage"
                anchors.fill: parent; visible: window.simple && window.easyPage === 2
                demo: settings.demo; pcName: settings.link_pc_name
                onPcNamePicked: (n) => window.namePc(n)
                onAdvanced: window.openAdvanced(7)
            }
            EasyMyMixer {
                objectName: "easymixerpage"
                anchors.fill: parent; visible: window.simple && window.easyPage === 4
                devices: window.devices
                onAdvanced: window.openAdvanced(1)
                onLookAgain: DeviceHub.refresh()
            }
            EasySettings {
                id: easySettings
                objectName: "easysettingspage"
                anchors.fill: parent; visible: window.simple && window.easyPage === 3
                demo: settings.demo; settings: window.saved; trayWorks: window.trayWorks; noShortcutKeys: window.noShortcutKeys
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
                readonly property int under: micGoneBar.visible ? micGoneBar.height + 32 : 20
                objectName: "phantomask"
                visible: DeviceHub.phantom_question !== ""
                z: 5
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.bottom: parent.bottom; anchors.bottomMargin: under
                width: Math.min(parent.width - 48, 460)
                height: askCol.height + 28
                radius: 12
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
                radius: 12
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
                anchors.bottom: parent.bottom; anchors.bottomMargin: phantomAsk.visible ? phantomAsk.height + phantomAsk.under + 12 : phantomAsk.under
                width: Math.min(parent.width - 48, noticeText.implicitWidth + 64)
                height: noticeText.height + 24
                radius: 12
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

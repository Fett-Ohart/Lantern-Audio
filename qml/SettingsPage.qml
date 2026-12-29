// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Settings: art style, what the window's buttons do, which title bar, and
// demo mode. All saved for next time. The credit for the icons and font is
// at the bottom.
import QtQuick
import LanternAudio

Flickable {
    id: page
    Diagnostics { id: diagnostics }
    property bool demo: false
    signal demoToggled(bool on)
    property string closeAction: "tray"
    property string minimizeAction: "tray"
    property bool startInTray: false
    property bool trayWorks: true
    signal closeActionPicked(string action)
    signal minimizeActionPicked(string action)
    signal startInTrayPicked(bool on)
    property bool startAtLogin: false
    property bool lightsOut: false
    signal lightsOutPicked(bool on)
    signal openLight()
    property string loginError: ""
    signal startAtLoginPicked(bool on)
    property bool ownTitleBar: true
    signal ownTitleBarPicked(bool on)
    property var devices: []
    signal showTour()
    property bool shortcutKeys: false
    // The desktop was asked just now and can't.
    property bool noShortcutKeys: false
    signal shortcutKeysPicked(bool on)
    property string language: ""
    property var languages: []
    signal languagePicked(string code)
    property bool remoteControl: false
    signal remoteControlPicked(bool on)
    // Scroll to a part of the page (the welcome tour uses it).
    function bring(place) {
        const it = place === "sound" ? soundPart : null
        if (it !== null) contentY = Math.max(0, Math.min(contentHeight - height, it.parent.y + it.y + col.y - 12))
    }
    // What a bug report may say: no names, serial numbers or folders
    // (src/app_report.rs picks from this and checks it again).
    function reportFacts() {
        var link = {}
        try { link = JSON.parse(LinkHub.live_json || "{}") } catch (e) {}
        var rate = JSON.parse(SoundHub.port_json || "{}").rateChoice || "auto"
        return JSON.stringify({
            display: Qt.platform.pluginName, demo: page.demo,
            sound: SoundHub.enabled, soundState: SoundHub.state, rate: rate, soundProblem: SoundHub.problem,
            link: LinkHub.live_running && link.on === true,
            // Numbers only, never which PC.
            linkPcs: (link.pcs || []).filter((p) => p.saved).map((p) => ({ video: (p.video ? p.video.report : "") + (p.files ? p.files.report : ""), way: p.way, here: p.here, mix: p.mix, sent: p.sent, received: p.received, lost: p.lost, late: p.late,
                dry: p.dry, delay: p.delayMs, delayMax: p.delayMax, wait: p.waitMs, stopped: p.tooLoud === true })), linkProblem: LinkHub.live_error,
            access: UsbAccess.installed, deviceProblem: DeviceHub.last_error,
            devices: page.devices.map((d) => ({ model: d.model, firmware: d.firmware, demo: d.demo === true, problem: d.error }))
        })
    }
    readonly property bool wayland: Qt.platform.pluginName.startsWith("wayland")
    readonly property var t: Theme.c
    contentHeight: col.height + 40; clip: true

    Column {
        id: col
        x: 24; y: 14; width: page.width - 48
        Txt { text: qsTr("Settings"); font.pixelSize: 26; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
        Item { width: 1; height: 24 }
        Cells {
            width: parent.width
            Card {
                title: qsTr("Look"); span: 4
                Txt { text: qsTr("Pick a style. Everything stays in the same place; only the colors change."); color: page.t.dim }
                Flow {
                    width: parent.width; spacing: 14
                    Repeater {
                        model: Theme.order
                        Rectangle {
                            id: card
                            required property var modelData
                            readonly property var s: Theme.styles[modelData]
                            readonly property bool chosen: Theme.name === modelData
                            width: { const n = parent.width >= 1000 ? 5 : 3; return Math.floor((parent.width - (n - 1) * 14) / n) }
                            height: 174; radius: 14
                            color: page.t.panel2
                            border.width: chosen ? 2 : 1
                            border.color: chosen ? page.t.accent : (cardArea.containsMouse ? page.t.dim : page.t.border)
                            // a tiny preview drawn in that style's own colours
                            Rectangle {
                                x: 12; y: 12; width: parent.width - 24; height: 92; radius: 10; clip: true
                                color: card.s.bg
                                Rectangle { width: 22; height: parent.height; color: card.s.rail }
                                Row {
                                    x: 32; y: 10; spacing: 6
                                    Repeater {
                                        model: 5
                                        Rectangle {
                                            required property int index
                                            width: Math.floor((card.width - 24 - 32 - 10 - 4 * 6) / 5); height: 72; radius: 6; color: card.s.panel
                                            border.color: card.s.border
                                            Rectangle { x: parent.width / 2 - 2; y: 8; width: 4; height: 56; radius: 2; color: card.s.track }
                                            Rectangle { x: parent.width / 2 - 2; y: 64 - height; width: 4; height: 20 + index * 7; radius: 2; color: card.s.chan[index] }
                                            Rectangle { x: parent.width / 2 - 8; y: 64 - (20 + index * 7) - 3; width: 16; height: 6; radius: 5; color: card.s.cap }
                                        }
                                    }
                                }
                            }
                            Column {
                                x: 14; y: 112; spacing: 2
                                Row { spacing: 8
                                    Txt { text: card.s.label; font.pixelSize: 15; font.weight: Font.DemiBold }
                                    Txt { visible: card.modelData === Theme.order[0]; text: qsTr("default"); font.pixelSize: 12; color: page.t.faint; anchors.baseline: parent.children[0].baseline } }
                                Txt { text: card.s.about; font.pixelSize: 12; color: page.t.dim; width: card.width - 28; wrapMode: Text.WordWrap; maximumLineCount: 2; elide: Text.ElideRight }
                            }
                            Rectangle {
                                visible: card.chosen; width: 22; height: 22; radius: 11; color: page.t.accent
                                anchors.right: parent.right; anchors.top: parent.top; anchors.margins: 6
                                Icon { anchors.centerIn: parent; width: 14; height: 14; lw: 2.6; name: "on"; color: page.t.onAccent }
                            }
                            MouseArea { id: cardArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Theme.name = card.modelData }
                            objectName: "stylecard:" + card.modelData
                            activeFocusOnTab: true
                            Accessible.role: Accessible.RadioButton
                            Accessible.name: card.s.label + qsTr(" style")
                            Accessible.description: card.s.about
                            Accessible.checkable: true
                            Accessible.checked: card.chosen
                            Accessible.onPressAction: Theme.name = card.modelData
                            Keys.onSpacePressed: Theme.name = card.modelData
                            Keys.onReturnPressed: Theme.name = card.modelData
                            Keys.onEnterPressed: Theme.name = card.modelData
                            Rectangle {
                                objectName: "focusring"
                                visible: card.activeFocus; anchors.fill: parent; anchors.margins: -4; radius: card.radius + 4
                                color: "transparent"; border.width: 1; border.color: page.t.accent
                            }
                        }
                    }
                }
                // Only once there's more than English to pick.
                Row {
                    objectName: "languagerow"
                    visible: page.languages.length > 1; spacing: 16
                    property string first: ""
                    Component.onCompleted: first = page.language
                    Txt { text: qsTr("Language"); height: 30; verticalAlignment: Text.AlignVCenter }
                    Drop {
                        objectName: "language"
                        width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                        model: [qsTr("My computer's language")].concat(page.languages.map((l) => l.name))
                        currentIndex: page.languages.findIndex((l) => l.code === page.language) + 1
                        onActivated: (i) => page.languagePicked(i === 0 ? "" : page.languages[i - 1].code)
                    }
                    Txt {
                        visible: page.language !== parent.first; height: 30; verticalAlignment: Text.AlignVCenter; font.pixelSize: 12; color: page.t.dim
                        text: qsTr("Quit Lantern Audio and open it again to change.")
                    }
                }
            }
            Card {
                title: qsTr("Shortcut keys"); span: 2
                Row {
                    spacing: 10
                    Toggle {
                        objectName: "shortcutkeys"
                        label: qsTr("Use shortcut keys in any window")
                        checked: page.shortcutKeys
                        onToggled: (on) => page.shortcutKeysPicked(on)
                    }
                    Info {
                        name: "shortcutkeys"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Mute your mic or a mixer channel, change your listening volume, switch profiles and more while a game or another app is in front. You pick the keys, here or in your desktop's own window. Lantern Audio is only told when one of these is pressed, and never sees anything else you type.")
                    }
                }
                ShortcutList { objectName: "shortcutkeyslist"; width: parent.width; cant: page.noShortcutKeys }
                Row {
                    spacing: 10
                    Toggle {
                        objectName: "remotecontrol"
                        label: qsTr("Let other programs on this PC control Lantern Audio")
                        checked: page.remoteControl
                        onToggled: (on) => page.remoteControlPicked(on)
                    }
                    Info {
                        name: "remotecontrol"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("For button boxes, macro keys and scripts. They can mute, change volumes, swap your listening device and switch profiles. Only programs you run on this PC can ask, never another PC. They can't turn on phantom power, touch firmware or pair anything. The command lantern-audio do lists it all.")
                    }
                }
            }
            Card {
                title: qsTr("Opening and closing"); span: 2
                Txt { width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim
                    text: qsTr("Lantern Audio keeps an icon in the tray, so your devices keep working with the window out of the way. Use Quit in the tray icon's menu to close it for good.") }
                Grid {
                    columns: 2; columnSpacing: 16; rowSpacing: 10
                    Txt { text: qsTr("When I close the window"); height: 30; verticalAlignment: Text.AlignVCenter }
                    Drop {
                        objectName: "closeaction"
                        width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                        model: [qsTr("Keep running in the tray"), qsTr("Quit Lantern Audio")]
                        currentIndex: page.closeAction === "quit" ? 1 : 0
                        onActivated: (i) => page.closeActionPicked(i === 1 ? "quit" : "tray")
                    }
                    Txt { text: qsTr("When I minimize the window"); height: 30; verticalAlignment: Text.AlignVCenter }
                    Drop {
                        objectName: "minimizeaction"
                        width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                        model: [qsTr("Hide it in the tray"), qsTr("Keep it on the taskbar")]
                        currentIndex: page.minimizeAction === "taskbar" ? 1 : 0
                        onActivated: (i) => page.minimizeActionPicked(i === 1 ? "taskbar" : "tray")
                    }
                    Txt { text: qsTr("When Lantern Audio starts"); height: 30; verticalAlignment: Text.AlignVCenter }
                    Drop {
                        objectName: "startaction"
                        width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                        model: [qsTr("Open the window"), qsTr("Start hidden in the tray")]
                        currentIndex: page.startInTray ? 1 : 0
                        onActivated: (i) => page.startInTrayPicked(i === 1)
                    }
                    Txt { text: qsTr("When I log in"); height: 30; verticalAlignment: Text.AlignVCenter }
                    Drop {
                        id: loginBox
                        objectName: "loginaction"
                        width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                        model: [qsTr("Don't start Lantern Audio"), qsTr("Start it in the tray")]
                        currentIndex: page.startAtLogin ? 1 : 0
                        // If it couldn't be changed, show what's really set again.
                        onActivated: (i) => { page.startAtLoginPicked(i === 1); loginBox.currentIndex = Qt.binding(() => page.startAtLogin ? 1 : 0) }
                    }
                    Txt { text: qsTr("Title bar"); height: 30; verticalAlignment: Text.AlignVCenter }
                    Drop {
                        objectName: "titlebaraction"
                        width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                        model: [qsTr("Lantern Audio's own"), qsTr("My desktop's")]
                        currentIndex: page.ownTitleBar ? 0 : 1
                        onActivated: (i) => page.ownTitleBarPicked(i === 0)
                    }
                }
                Txt {
                    objectName: "loginnote"
                    width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
                    color: page.loginError !== "" ? page.t.danger : page.t.faint
                    text: page.loginError !== "" ? page.loginError
                        : qsTr("Starting at login keeps your profile on your devices whenever they're plugged in, with the window out of the way.")
                }
                Txt {
                    visible: !page.trayWorks
                    width: parent.width; wrapMode: Text.WordWrap; color: page.t.danger; font.pixelSize: 12
                    text: qsTr("Your desktop isn't showing tray icons right now, so for now closing the window quits and minimizing uses the taskbar.")
                }
                Txt {
                    visible: page.trayWorks && page.wayland && page.minimizeAction === "tray" && !page.ownTitleBar
                    width: parent.width; wrapMode: Text.WordWrap; color: page.t.faint; font.pixelSize: 12
                    text: qsTr("With your desktop's title bar on Wayland, its minimize button uses the taskbar, because the desktop doesn't tell apps when it's pressed. To hide to the tray, click the tray icon or the tray button at the bottom left, or switch back to Lantern Audio's own title bar.")
                }
            }
            Card {
                id: soundPart; title: qsTr("Sound"); span: 2
                Txt { width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim
                    text: qsTr("Lantern Audio can add its channels to your computer's sound settings, so any app can play into System, Game and the ones you add, and its mixes show up as microphones for voice chat and recording. It adds its own small files to your sound settings folders and changes nothing else. Turning it off removes them.") }
                Toggle {
                    objectName: "soundswitch"
                    label: qsTr("Add Lantern Audio's channels to my sound settings")
                    checked: SoundHub.enabled
                    onToggled: (on) => SoundHub.set_enabled_by_user(on)
                }
                Row {
                    visible: SoundHub.enabled && SoundHub.state === "on"; spacing: 10
                    PillButton { objectName: "testsound"; text: qsTr("Play a test sound"); onClicked: SoundHub.test_sound(6) }
                    PillButton { objectName: "putback"; text: qsTr("Put my sound back"); onClicked: { SoundHub.put_back(); if (page.startAtLogin) page.startAtLoginPicked(false) } }
                    Info { name: "putback"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Takes Lantern Audio's channels away and gives your sound back to the output it had before. Your sound stops for a second or two. Your mixer settings stay, for if you switch the channels on again. Lantern Audio also stops starting with your computer; you can switch that on again on this page. Removing the installed package does this by itself. If you use the AppImage, press this before you delete it.") }
                }
                Rectangle {
                    objectName: "soundrestart"
                    visible: SoundHub.state === "restart" || SoundHub.state === "restarting" || SoundHub.rename_pending || SoundHub.update_pending
                    width: parent.width; height: restartCol.height + 24; radius: 10
                    color: page.t.panel2; border.color: page.t.accent
                    Column {
                        id: restartCol
                        x: 14; y: 12; width: parent.width - 28; spacing: 10
                        Txt { width: parent.width; wrapMode: Text.WordWrap
                            text: SoundHub.state === "restarting" ? qsTr("Restarting your computer's sound…")
                                : SoundHub.update_pending && SoundHub.state === "on" ? qsTr("Lantern Audio updated its sound devices. Restart your computer's sound to start using the update.")
                                : SoundHub.rename_pending && SoundHub.state === "on" ? qsTr("Your channel changes show in your sound settings after a quick restart of your computer's sound. Sound stops for a second or two. Or wait, and they show next time you log in.")
                                : SoundHub.enabled ? qsTr("Your computer's sound needs a quick restart to add the channels. Sound stops for a second or two. Or wait, and they appear next time you log in.")
                                : qsTr("Your computer's sound needs a quick restart to remove the channels. Sound stops for a second or two. Or wait, and they go next time you log in.") }
                        PillButton { objectName: "soundrestart:now"; visible: SoundHub.state !== "restarting"; primary: true; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
                    }
                }
                Toggle {
                    objectName: "defaultoutputs"
                    enabled: !MixState.gone[6]; opacity: enabled ? 1 : 0.4
                    visible: SoundHub.enabled
                    label: qsTr("Use Lantern Audio's System channel as my default output")
                    checked: SoundHub.default_outputs
                    onToggled: (on) => SoundHub.set_default_outputs_by_user(on)
                }
                Row {
                    visible: SoundHub.enabled; spacing: 10
                    Toggle {
                        objectName: "defaultmic"
                        label: qsTr("Use Lantern Audio's Voice chat mic as my default microphone")
                        checked: SoundHub.default_mic
                        onToggled: (on) => SoundHub.set_default_mic_by_user(on)
                    }
                    Info {
                        name: "defaultmic"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Voice chat apps that don't let you pick a microphone then hear your Voice chat mix: your mic, and anything else you tick for it under Who hears what. It stays that way after you close Lantern Audio, and keeps working. Turning this off puts back the microphone you had before.")
                    }
                }
                Txt {
                    visible: SoundHub.enabled
                    width: parent.width; wrapMode: Text.WordWrap; color: page.t.faint; font.pixelSize: 12
                    text: SoundHub.default_outputs && !page.startAtLogin
                        ? qsTr("Apps that don't pick an output now play through the System channel. Tip: set \"When I log in\" above to start Lantern Audio, so your mixer is always running when your sound goes through it.")
                        : qsTr("Apps that don't pick an output play through the System channel, so you can control them on the mixer. Turning this off puts back the output you had before.")
                }
                Row {
                    visible: SoundHub.enabled; spacing: 10
                    Toggle {
                        objectName: "sortapps"
                        label: qsTr("Sort new apps into channels for me")
                        checked: SoundHub.sort_apps
                        onToggled: (on) => SoundHub.set_sort_apps_by_user(on)
                    }
                    Info {
                        name: "sortapps"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Voice chat apps go to Chat, music players to Music, browsers to Browser and Windows games to Game, the first time each one plays sound. Only into channels you have: add Chat, Music or Browser on the Mixer first. Apps you move yourself stay where you put them, and a channel you renamed is left alone. Lantern goes by the app's name, so it won't know every app.")
                    }
                }
                Row {
                    spacing: 16
                    Txt { text: qsTr("Sample rate"); height: 30; verticalAlignment: Text.AlignVCenter }
                    Drop {
                        objectName: "samplerate"
                        readonly property var codes: ["auto", "48000", "96000"]
                        readonly property string choice: ({ r: SoundHub.revision, v: JSON.parse(SoundHub.port_json || "{}").rateChoice || "auto" }).v
                        width: 280; implicitHeight: 30; size: 12; textColor: page.t.text
                        model: [qsTr("Automatic"), qsTr("48 kHz"), qsTr("96 kHz")]
                        currentIndex: Math.max(0, codes.indexOf(choice))
                        onActivated: (i) => SoundHub.set_rate_choice(codes[i])
                    }
                    Info {
                        name: "samplerate"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Automatic runs your computer's sound at 96 kHz while a Beacn Studio's second port is plugged in, because its sound stops at other rates. Otherwise your computer picks, usually 48 kHz. It changes at once, with no restart.")
                    }
                }
                Txt {
                    objectName: "soundproblem"
                    visible: SoundHub.problem !== ""
                    width: parent.width; wrapMode: Text.WordWrap; color: page.t.danger; font.pixelSize: 12
                    text: SoundHub.problem
                }
            }
            Card {
                title: qsTr("Mixer setups"); span: 2
                SetupPanel { objectName: "setups"; width: Math.min(parent.width, 420) }
            }
            // Light rings off at closing (src/lights_out.rs).
            Card {
                title: qsTr("Light ring"); span: 2
                Row {
                    spacing: 8
                    width: parent.width
                    Toggle {
                        objectName: "lightsout"
                        anchors.verticalCenter: parent.verticalCenter
                        label: qsTr("Turn it off when Lantern Audio closes")
                        checked: page.lightsOut
                        onToggled: (on) => page.lightsOutPicked(on)
                    }
                    Info {
                        name: "lightsout"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("For a Beacn Mic or Studio. When you quit Lantern Audio or log out, their light rings go dark. Your profile keeps their brightness, so the lights come back when Lantern Audio starts again.")
                    }
                }
                PillButton { objectName: "settings:light"; text: qsTr("Pick the light's color"); onClicked: page.openLight() }
            }
            Card {
                title: "Lantern Audio " + diagnostics.version(); span: 2
                AppNews { id: news; objectName: "appnews"; seen: page.visible }
                Txt { objectName: "appnews:says"; width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim; text: news.says }
                PillButton { objectName: "appnews:press"; visible: news.button !== ""; enabled: !news.busy; text: news.button; onClicked: news.press() }
            }
            Card {
                title: qsTr("Something not right?"); span: 2
                Txt { width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim
                    text: qsTr("Something not working? Make a report, copy it, and paste it on the bug page. It lists your versions, your gear and which switches are on. Nothing is sent by itself, and you see all of it first.") }
                Row {
                    spacing: 10
                    PillButton {
                        objectName: "makereport"; text: helpReport.report === "" ? qsTr("Make a bug report") : qsTr("Make it again")
                        onClicked: helpReport.report = diagnostics.app_report(page.reportFacts())
                    }
                    PillButton { objectName: "showtour"; text: qsTr("Show me around again"); onClicked: page.showTour() }
                }
                ReportBox { id: helpReport; objectName: "appreport"; visible: report !== ""; width: Math.min(parent.width, 640) }
                Txt {
                    visible: helpReport.visible
                    width: Math.min(parent.width, 640); wrapMode: Text.WordWrap; color: page.t.dim; font.pixelSize: 12
                    text: qsTr("The bug page is on GitHub, where anyone can read what you write. You need a free GitHub account to post. Say what you did, what you expected and what happened instead.")
                }
                PillButton {
                    objectName: "openbugpage"; visible: helpReport.visible; text: qsTr("Open the bug page")
                    onClicked: Qt.openUrlExternally("https://github.com/Fett-Ohart/Lantern-Audio/issues/new/choose")
                }
            }
            Card {
                title: qsTr("Beacn gear access"); span: 2
                Txt {
                    objectName: "accesssettings"
                    width: parent.width; wrapMode: Text.WordWrap; color: page.t.dim
                    text: UsbAccess.installed === "package"
                        ? qsTr("Your Lantern Audio package lets this app use your Beacn gear. Removing the package removes that too.")
                        : UsbAccess.installed === "app"
                        ? qsTr("You allowed Lantern Audio to use your Beacn gear, with one small rule file. Removing it locks your Beacn gear again until you allow it.")
                        : qsTr("Lantern Audio hasn't added anything. On many systems your Beacn gear works as it is; if it can't be opened, the Devices page offers a button to allow it.")
                }
                PillButton {
                    objectName: "accessremove"
                    // Looked at again whenever Settings shows (the rule can be
                    // removed outside the app).
                    Connections {
                        target: page
                        function onVisibleChanged() { if (page.visible && !UsbAccess.asking) UsbAccess.check() }
                    }
                    visible: UsbAccess.installed === "app"
                    enabled: !UsbAccess.asking
                    text: UsbAccess.asking ? qsTr("Waiting for your password…") : qsTr("Remove the rule")
                    onClicked: UsbAccess.remove()
                }
                Txt {
                    objectName: "accesssettingsnote"
                    visible: text !== "" && !UsbAccess.asking
                    width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12
                    color: UsbAccess.outcome === "done" || UsbAccess.outcome === "cancelled" ? page.t.dim : page.t.danger
                    text: UsbAccess.note
                }
            }
            Card {
                title: qsTr("Demo mode"); span: 2
                Row {
                    id: demoRow
                    width: parent.width; spacing: 14
                    Rectangle {
                        id: sw; objectName: "demoswitch"; width: 46; height: 26; radius: 13
                        color: page.demo ? page.t.accent : page.t.track; border.color: page.t.border
                        Rectangle { width: 20; height: 20; radius: 10; y: 3; x: page.demo ? 23 : 3; color: page.demo ? page.t.onAccent : page.t.cap
                            Behavior on x { NumberAnimation { duration: 120 } } }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: page.demoToggled(!page.demo) }
                        activeFocusOnTab: true
                        Accessible.role: Accessible.CheckBox
                        Accessible.name: qsTr("Demo mode")
                        Accessible.checkable: true
                        Accessible.checked: page.demo
                        Accessible.onPressAction: page.demoToggled(!page.demo)
                        Accessible.onToggleAction: page.demoToggled(!page.demo)
                        Keys.onSpacePressed: page.demoToggled(!page.demo)
                        Keys.onReturnPressed: page.demoToggled(!page.demo)
                        Keys.onEnterPressed: page.demoToggled(!page.demo)
                        Rectangle {
                            objectName: "focusring"
                            visible: sw.activeFocus; anchors.fill: parent; anchors.margins: -3; radius: sw.radius + 3
                            color: "transparent"; border.width: 1; border.color: page.t.accent
                        }
                    }
                    Txt { anchors.verticalCenter: sw.verticalCenter; width: demoRow.width - 70; wrapMode: Text.WordWrap; color: page.t.dim
                        text: qsTr("Shows pretend devices and moving meters, so you can try every screen without hardware. Changes to pretend devices go nowhere; real devices still work as usual. The mixer is your own: what you change there stays.") }
                }
            }
        }
        Item { width: 1; height: 18 }
        // Dash stands in the page's own corner, right of the last words and a little under them.
        Item {
            width: parent.width; height: Math.max(last.height, dash.height - 16)
            Column {
                id: last
                width: Math.min(parent.width, dash.x - 24)
                Txt { width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.faint
                    text: qsTr("Lantern Audio is an independent app. It isn't made by or affiliated with Beacn.") }
                Txt { objectName: "credits"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.faint
                    text: qsTr("Icons: Solar icons by 480 Design, CC BY 4.0 (creativecommons.org/licenses/by/4.0), turned into drawing paths for this app. Font: Manrope by The Manrope Project Authors, SIL Open Font License 1.1. Surround sound: the SADIE II Database, University of York, Apache License 2.0. Noise removal: nnnoiseless, from Xiph's RNNoise, BSD-3-Clause.") }
            }
            WavingDash { id: dash; objectName: "settingsdash"; x: page.width - 24 - 18 - width; y: parent.height + 16 - height; flick: page; ground: page.t.bg; ink: page.t.text; light: page.t.light }
        }
    }
}

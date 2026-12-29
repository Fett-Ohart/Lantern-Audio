// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Settings in the Simple view: the look, how large the words are, opening
// and closing, the computer's sound, and what to do when something isn't
// right. The same settings as in Advanced, which has the rest of them.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    property var settings: null        // the app's settings (app_settings.rs)
    property bool trayWorks: true
    property string report: ""
    signal textSizePicked(string size)
    signal languagePicked(string code)
    signal closeActionPicked(string action)
    property string loginError: ""
    property bool noShortcutKeys: false  // the desktop was asked just now and has no way
    signal startAtLoginPicked(bool on)
    signal demoToggled(bool on)
    signal reportAsked()
    signal showTour()
    signal advanced()
    AppNews { id: news; objectName: "easynews"; seen: page.visible }

    readonly property real edge: Look.px(28)
    readonly property real inner: width - 2 * edge
    readonly property bool roomy: inner >= Look.px(840)
    contentWidth: width; contentHeight: col.height + 2 * edge
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    // A question and its list beside it, or under it when it's narrow.
    component Ask: Flow {
        id: ask
        property string text: ""
        property alias list: box
        property var choices: []
        property int now: 0
        signal picked(int i)
        readonly property bool wide: width >= Look.px(420)
        width: parent ? parent.width : 0; spacing: Look.px(6)
        EasyText { width: ask.wide ? ask.width - box.width - ask.spacing : ask.width; height: ask.wide ? box.height : implicitHeight; verticalAlignment: Text.AlignVCenter; wrapMode: Text.WordWrap; text: ask.text }
        EasyDrop {
            id: box
            width: Math.min(ask.width, Look.px(230)); model: ask.choices; currentIndex: ask.now; Accessible.name: ask.text
            // What's really set, also when it couldn't be changed.
            onActivated: (i) => { ask.picked(i); currentIndex = Qt.binding(() => ask.now) }
        }
    }

    Column {
        id: col
        x: page.edge; y: Look.px(12); width: page.inner; spacing: Look.px(16)
        EasyText { text: qsTr("Settings"); size: 26; font.weight: Font.ExtraBold; Accessible.role: Accessible.Heading; Accessible.name: text }

        EasyCard {
            width: parent.width; title: qsTr("Look")
            Grid {
                id: looks
                width: parent.width; spacing: Look.px(12)
                columns: Math.max(1, Math.min(Theme.order.length, Math.floor((width + spacing) / (Look.px(130) + spacing))))
                Repeater {
                    model: Theme.order
                    Rectangle {
                        id: one
                        required property string modelData
                        readonly property var s: Look.styles[modelData]
                        readonly property bool on: Theme.name === modelData
                        readonly property string label: Theme.styles[modelData].label
                        objectName: "easylook:" + modelData
                        width: (looks.width - (looks.columns - 1) * looks.spacing) / looks.columns; height: Look.px(104); radius: Look.px(14)
                        color: Look.c.up; border.width: on ? 2 : 1; border.color: on ? Look.c.accent : pointer.containsMouse ? Look.c.dim : Look.c.line
                        function go() { Theme.name = modelData }
                        activeFocusOnTab: true
                        Accessible.role: Accessible.RadioButton
                        Accessible.name: label
                        Accessible.checkable: true
                        Accessible.checked: on
                        Accessible.onPressAction: go()
                        Keys.onSpacePressed: go()
                        Keys.onReturnPressed: go()
                        Keys.onEnterPressed: go()
                        Rectangle {
                            x: Look.px(9); y: Look.px(9); width: parent.width - 2 * x; height: Look.px(56); radius: Look.px(8); color: one.s.bg
                            Rectangle { x: Look.px(10); y: Look.px(16); width: parent.width * 0.6; height: Look.px(7); radius: height / 2; color: one.s.accent }
                            Rectangle { x: Look.px(10); y: Look.px(31); width: parent.width * 0.4; height: Look.px(7); radius: height / 2; color: one.s.stream }
                        }
                        EasyText { width: parent.width; horizontalAlignment: Text.AlignHCenter; y: Look.px(73); text: one.label; size: 14; font.weight: one.on ? Font.Bold : Font.DemiBold }
                        MouseArea { id: pointer; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: one.go() }
                        EasyRing { on: one.activeFocus }
                    }
                }
            }
            Flow {
                width: parent.width; spacing: Look.px(16)
                EasyText { height: Look.px(44); verticalAlignment: Text.AlignVCenter; text: qsTr("Text size"); font.weight: Font.DemiBold }
                EasyPick {
                    objectName: "easytext"; says: qsTr("Text size")
                    readonly property var codes: ["normal", "large", "largest"]
                    choices: [qsTr("Normal"), qsTr("Large"), qsTr("Largest")]
                    current: page.settings ? Math.max(0, codes.indexOf(page.settings.text_size)) : 0
                    onPicked: (i) => page.textSizePicked(codes[i])
                }
            }
            // Only once there's more than English to pick.
            Ask {
                id: tongue
                readonly property var all: page.settings ? JSON.parse(page.settings.languages_json) : []
                property string first: ""
                Component.onCompleted: first = page.settings ? page.settings.language : ""
                visible: all.length > 1
                text: qsTr("Language"); list.objectName: "easylanguage"
                choices: [qsTr("My computer's language")].concat(all.map((l) => l.name))
                now: page.settings ? all.findIndex((l) => l.code === page.settings.language) + 1 : 0
                onPicked: (i) => page.languagePicked(i === 0 ? "" : all[i - 1].code)
            }
            EasyText { visible: tongue.visible && page.settings.language !== tongue.first; width: parent.width; wrapMode: Text.WordWrap; size: 14; color: Look.c.dim; text: qsTr("Quit Lantern Audio and open it again to change.") }
        }

        EasyCard {
            objectName: "easykeys"
            width: parent.width; title: qsTr("Shortcut keys")
            EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: qsTr("Pick a key that works while a game or another app is in front. Press the button, then the key.") }
            ShortcutList { simple: true; width: parent.width; cant: page.noShortcutKeys }
        }

        Flow {
            width: parent.width; spacing: Look.px(16)
            EasyCard {
                width: page.roomy ? (parent.width - parent.spacing) / 2 : parent.width; title: qsTr("Opening and closing")
                Ask {
                    text: qsTr("When I close the window"); list.objectName: "easyclose"
                    choices: [qsTr("Keep running"), qsTr("Quit Lantern")]
                    now: page.settings && page.settings.close_action === "quit" ? 1 : 0
                    onPicked: (i) => page.closeActionPicked(i === 1 ? "quit" : "tray")
                }
                Ask {
                    text: qsTr("When my computer starts"); list.objectName: "easylogin"
                    choices: [qsTr("Don't start Lantern"), qsTr("Start Lantern too")]
                    now: page.settings && page.settings.start_at_login ? 1 : 0
                    onPicked: (i) => page.startAtLoginPicked(i === 1)
                }
                EasyText { width: parent.width; wrapMode: Text.WordWrap; size: 14; color: page.loginError !== "" ? Look.c.bad : Look.c.dim
                    text: page.loginError !== "" ? page.loginError
                        : !page.trayWorks ? qsTr("Your desktop isn't showing tray icons right now, so for now closing the window quits.")
                        : qsTr("While it keeps running, you'll find Lantern in the tray, beside the clock.") }
            }
            EasyCard {
                width: page.roomy ? (parent.width - parent.spacing) / 2 : parent.width; title: qsTr("Sound")
                EasySwitch { objectName: "easysound:on"; width: parent.width; text: qsTr("Lantern looks after this computer's sound"); checked: SoundHub.enabled; enabled: SoundHub.state !== "restarting" && SoundHub.state !== "missing"
                    onToggled: (v) => SoundHub.set_enabled_by_user(v) }
                Column {
                    objectName: "easysound:restart"
                    visible: SoundHub.state === "restart" || SoundHub.state === "restarting" || SoundHub.name_waits || SoundHub.channel_waits || SoundHub.update_pending
                    width: parent.width; spacing: Look.px(8)
                    EasyText { width: parent.width; wrapMode: Text.WordWrap; strong: true; text: SoundHub.state === "restarting" ? qsTr("Restarting your computer's sound…")
                        : SoundHub.state === "on" && !SoundHub.channel_waits && !SoundHub.update_pending ? qsTr("Your lanterns already work. Other programs show their new names after a quick restart of the sound, or the next time you log in.")
                        : qsTr("One step left: your computer's sound needs a quick restart. Everything goes quiet for a second or two.") }
                    EasyButton { objectName: "easysound:restart:now"; visible: SoundHub.state !== "restarting"; kind: "main"; text: qsTr("Restart sound now"); onClicked: SoundHub.restart_sound() }
                }
                EasySwitch { objectName: "easysound:out"; visible: SoundHub.enabled; width: parent.width; enabled: !MixState.gone[6]; text: qsTr("New apps play through Lantern by themselves"); checked: SoundHub.default_outputs; onToggled: (v) => SoundHub.set_default_outputs_by_user(v) }
                EasySwitch { objectName: "easysound:sort"; visible: SoundHub.enabled; width: parent.width; text: qsTr("New apps go to the lantern they fit, like games to Game"); checked: SoundHub.sort_apps; onToggled: (v) => SoundHub.set_sort_apps_by_user(v) }
                EasySwitch { objectName: "easysound:mic"; visible: SoundHub.enabled; width: parent.width; text: qsTr("Apps use the mic from Lantern by themselves"); checked: SoundHub.default_mic; onToggled: (v) => SoundHub.set_default_mic_by_user(v) }
                EasyText { visible: SoundHub.problem !== ""; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.bad; text: SoundHub.problem }
            }
        }

        EasyCard {
            width: parent.width; title: "Lantern Audio " + diagnostics.version()
            EasyText { objectName: "easynews:says"; width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: news.says }
            EasyButton { objectName: "easynews:press"; visible: news.button !== ""; enabled: !news.busy; text: news.button; onClicked: news.press() }
        }
        EasyCard {
            width: parent.width; title: qsTr("Something not right?")
            EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim
                text: SoundHub.enabled ? qsTr("“Put my sound back” makes your computer's sound the way it was before Lantern. Everything goes quiet for a second or two. Lantern also stops starting with your computer. You can turn that on again above.") : qsTr("Lantern hasn't changed anything about your computer's sound.") }
            Flow {
                width: parent.width; spacing: Look.px(10)
                EasyButton { objectName: "easyputback"; visible: SoundHub.enabled; kind: "bad"; text: qsTr("Put my sound back"); onClicked: { SoundHub.put_back(); if (page.settings && page.settings.start_at_login) page.startAtLoginPicked(false) } }
                EasyButton { objectName: "easyreport"; text: qsTr("Report a problem"); onClicked: page.reportAsked() }
                EasyButton { objectName: "easytour"; text: qsTr("Show me around"); onClicked: page.showTour() }
            }
            Column {
                visible: page.report !== ""; width: parent.width; spacing: Look.px(10)
                EasyText { width: parent.width; wrapMode: Text.WordWrap; text: qsTr("Copy this, open the bug page and paste it there, with what you did and what happened. Nothing is sent by itself. The page is on GitHub, where anyone can read it, and you need a free account there.") }
                ReportBox { objectName: "easyreportbox"; width: parent.width; report: page.report }
                EasyButton { text: qsTr("Open the bug page"); onClicked: Qt.openUrlExternally("https://github.com/Fett-Ohart/Lantern-Audio/issues/new/choose") }
            }
        }

        EasyCard {
            width: parent.width
            EasySwitch { objectName: "easydemo"; width: parent.width; text: qsTr("Just try it out, with pretend sound and gear"); checked: page.demo; onToggled: (v) => page.demoToggled(v) }
            EasyText { width: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: qsTr("The gear and apps are pretend then. The lanterns are your own: what you change on them stays.") }
            Flow {
                width: parent.width; spacing: Look.px(12)
                EasyFit { height: Math.max(Look.px(40), implicitHeight); verticalAlignment: Text.AlignVCenter; most: parent.width; wrapMode: Text.WordWrap; color: Look.c.dim; text: qsTr("Looking for the title bar or another setting?") }
                EasyButton { objectName: "easysettings:more"; text: qsTr("Open it in Advanced"); onClicked: page.advanced() }
            }
        }
        // Dash stands in the page's own corner, right of the last words and a little under them.
        Item {
            width: parent.width; height: Math.max(last.height, dash.height - Look.px(30))
            EasyText { id: last; width: Math.min(parent.width, dash.x - Look.px(24)); wrapMode: Text.WordWrap; size: 13; color: Look.c.dim; text: qsTr("Lantern Audio is an independent app. It isn't made by or affiliated with Beacn.") }
            WavingDash { id: dash; objectName: "easydash"; height: Look.px(132); x: page.width - page.edge - Look.px(18) - width; y: parent.height + Look.px(30) - height; flick: page; ground: Look.c.bg; ink: Look.c.text; light: Theme.c.light }
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Recording page: each channel into a file of its own, the instant
// replay, and the sound buttons with the bleep. The work is in
// src/record_hub.rs and src/recorder.rs. Nothing records until the person
// turns it on here, and the left rail shows it on every page.
import QtQuick
import QtQuick.Controls.Basic
import LanternAudio

Flickable {
    id: page
    property bool demo: false
    readonly property var t: Theme.c
    readonly property bool ready: !demo && SoundHub.state === "on"
    contentWidth: Math.max(width, 824); contentHeight: Math.max(height, col.y + col.height + 24)
    clip: true; boundsBehavior: Flickable.StopAtBounds
    ScrollBar.horizontal: ScrollBar { policy: page.contentWidth > page.width ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }
    ScrollBar.vertical: ScrollBar { policy: page.contentHeight > page.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff }

    function clock(s) { return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0") }
    function when() { return Qt.formatDateTime(new Date(), qsTr("yyyy-MM-dd HH-mm-ss")) }

    // What can be recorded: [{id, name}], as `Recording.picks` counts them.
    readonly property var things: ({ n: MixState.names, v: [0].concat(MixState.here.filter((i) => i > 0)).concat([9]).map((i) => ({
        id: i, name: i === 0 ? qsTr("Your mix") : i === 9 ? qsTr("Stream mix") : MixState.chans.get(i).name })) }).v
    readonly property var picked: things.filter((x) => Recording.picks.charAt(x.id) === "1" && (x.id !== 1 || SoundHub.mic_from !== ""))

    // Channels muted on the stream or for recordings are silent in their files too, whether
    // this page is showing or not.
    function mutes(bleep) {
        if (streamMuted()) return 0x3fe
        if (MixState.isQuiet(0, 3)) return 0x1fe
        let m = SoundHub.bleeping && bleep !== false ? 2 : 0
        for (let i = 1; i < 9; i++) if (MixState.mutedIn(i, "stream") || MixState.isQuiet(i, 1) || MixState.isQuiet(i, 3)) m |= 1 << i
        return m
    }
    // Everything others hear, muted on Main Out.
    function streamMuted() { return MixState.mutedIn(0, "stream") || MixState.isQuiet(0, 1) }
    // The picked channels that stay silent, in words.
    readonly property string silent: { MixState.names; MixState.quiet; const m = quietNow; return picked.filter((x) => x.id > 0 && x.id < 9 && (m >> x.id) & 1).map((x) => x.name).join(", ") }
    property int quietNow: 0
    // (Also between asking for the replay and its first news, so a mute
    // pressed then reaches it.)
    property bool keeping: false
    function sendMutes() { allMuted = streamMuted(); quietNow = mutes(false); if (Recording.recording || Recording.replaying || keeping) Recording.set_mutes(mutes()) }
    property bool allMuted: false
    Component.onCompleted: sendMutes()
    Connections { target: MixState.chans; function onDataChanged() { page.sendMutes() } }
    Connections { target: MixState; function onQuietChanged() { page.sendMutes() } }
    Connections { target: SoundHub; function onBleepingChanged() { page.sendMutes() } }
    Connections { target: Recording; function onRecordingChanged() { page.sendMutes() } function onReplayingChanged() { page.sendMutes() } }

    // (No name for a moment, while the sound system restarts, isn't a pick.)
    Connections { target: SoundHub; function onMic_heardChanged() { if (Recording.recording && SoundHub.mic_heard !== "") Recording.use_mic(SoundHub.mic_heard) } }

    function start() {
        Recording.start(JSON.stringify(picked), SoundHub.mic_heard, when(), mutes())
    }

    Txt { x: 24; y: 14; text: qsTr("Recording and sounds"); font.pixelSize: 26; font.weight: Font.Bold; Accessible.role: Accessible.Heading; Accessible.name: text }
    Txt { x: 24; y: 50; font.pixelSize: 14; text: qsTr("Nothing here records until you turn it on, and recordings stay on this computer."); color: page.t.dim }

    Column {
        id: col
        x: 24; y: 88; width: page.contentWidth - 48; spacing: 14
        Txt {
            objectName: "record:off"
            visible: !page.ready; width: parent.width; wrapMode: Text.WordWrap; color: page.t.accent
            text: page.demo ? qsTr("This page needs real sound, so it's off in demo mode.") : qsTr("Turn on Lantern Audio's sound devices in Settings to use this page.")
        }
        Txt { objectName: "record:problem"; visible: text !== ""; width: parent.width; wrapMode: Text.WordWrap; color: page.t.danger; text: Recording.problem }

        // ---- Each channel in its own file -------------------------------
        Panel {
            width: parent.width; height: recCol.height + 36
            Column {
                id: recCol
                x: 20; y: 18; width: parent.width - 40; spacing: 14
                Row {
                    spacing: 8
                    Txt { text: qsTr("Record channels"); font.pixelSize: 16; font.weight: Font.Bold; anchors.verticalCenter: parent.verticalCenter }
                    Info { name: "record"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Makes a separate sound file for each thing you pick, all starting together, so you can edit them apart. Channels are recorded at full volume, whatever their faders say, but one that's muted on the stream or for recordings is silent in its file too, and so is your mic while you bleep it. Each file takes about 700 MB an hour. If other people's voices are in it, let them know you're recording.") }
                }
                Flow {
                    width: parent.width; spacing: 18
                    enabled: page.ready && !Recording.recording; opacity: enabled ? 1 : 0.5
                    Repeater {
                        model: page.things
                        Toggle {
                            required property var modelData
                            objectName: "recordpick:" + modelData.id
                            label: modelData.name
                            readonly property bool there: modelData.id !== 1 || SoundHub.mic_from !== ""
                            enabled: there; opacity: there ? 1 : 0.5
                            checked: there && Recording.picks.charAt(modelData.id) === "1"
                            onToggled: (on) => Recording.pick(modelData.id, on)
                        }
                    }
                }
                Txt {
                    objectName: "record:note"
                    visible: text !== ""; width: parent.width; wrapMode: Text.WordWrap; color: page.t.accent
                    text: !page.ready ? "" : page.allMuted ? qsTr("The stream is muted on Main Out, so everything except Your mix is silent in the files and the replay.")
                        : SoundHub.mic_from === "" ? qsTr("There's no mic in the mixer, so it can't be recorded right now.")
                        : page.silent !== "" ? qsTr("Muted on the stream or for recordings, so silent in the files: ") + page.silent : ""
                }
                Row {
                    spacing: 14
                    PillButton {
                        objectName: "record:go"
                        enabled: Recording.recording || (page.ready && page.picked.length > 0)
                        danger: Recording.recording; primary: !Recording.recording
                        text: Recording.recording ? qsTr("Stop recording") : qsTr("Start recording")
                        onClicked: if (Recording.recording) Recording.stop(); else page.start()
                    }
                    Rectangle { visible: Recording.recording; width: 12; height: 12; radius: 6; color: page.t.danger; anchors.verticalCenter: parent.verticalCenter }
                    Txt { objectName: "record:time"; visible: Recording.recording; anchors.verticalCenter: parent.verticalCenter; font.weight: Font.DemiBold; text: qsTr("Recording %1").arg(page.clock(Recording.seconds)) }
                }
            }
        }

        // ---- The last seconds, kept until saved --------------------------
        Panel {
            width: parent.width; height: repCol.height + 36
            Column {
                id: repCol
                x: 20; y: 18; width: parent.width - 40; spacing: 14
                Row {
                    spacing: 8
                    Txt { text: qsTr("Instant replay"); font.pixelSize: 16; font.weight: Font.Bold; anchors.verticalCenter: parent.verticalCenter }
                    Info { name: "replay"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("While it's on, Lantern Audio remembers the last bit of sound, and Save keeps it as a file. Until you save, it's only in this computer's memory, and turning it off forgets it. It's always off when Lantern Audio starts.") }
                }
                Row {
                    spacing: 14; enabled: page.ready || Recording.replaying; opacity: enabled ? 1 : 0.5
                    Toggle {
                        id: repOn
                        objectName: "replay:on"; anchors.verticalCenter: parent.verticalCenter
                        label: qsTr("Keep the last"); checked: Recording.replaying
                        onToggled: (on) => page.keep(on)
                    }
                    Drop { id: repLong; objectName: "replay:long"; width: 130; model: page.lengths.map((x) => x[1]); currentIndex: 1; anchors.verticalCenter: parent.verticalCenter; onActivated: page.keep(Recording.replaying) }
                    Txt { text: qsTr("of"); color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
                    Drop { id: repOf; objectName: "replay:of"; width: 150; model: [qsTr("Stream mix"), qsTr("Your mix")]; anchors.verticalCenter: parent.verticalCenter; onActivated: page.keep(Recording.replaying) }
                    PillButton {
                        objectName: "replay:save"; enabled: Recording.replaying && Recording.held > 0
                        text: Recording.replaying && Recording.held > 0 ? qsTr("Save the last %1").arg(page.clock(Recording.held)) : qsTr("Save")
                        onClicked: Recording.save_replay(page.when())
                    }
                }
                Row {
                    spacing: 14
                    Txt { y: 9; text: qsTr("Or save it with a key, in any window"); color: page.t.dim }
                    KeyPick { action: "replay"; what: qsTr("Save the instant replay"); }
                }
            }
        }
        Row {
            objectName: "record:where"
            visible: Recording.folder !== ""; spacing: 14
            Txt { anchors.verticalCenter: parent.verticalCenter; width: Math.min(implicitWidth, 800); elide: Text.ElideMiddle; color: page.t.dim; text: (Recording.recording ? qsTr("Saving in %1") : qsTr("Saved in %1")).arg(Recording.folder) }
            PillButton { objectName: "record:open"; height: 30; text: qsTr("Open the folder"); onClicked: if (!diagnostics.selftest) Qt.openUrlExternally(Recording.folder_url) }
        }
        Row {
            objectName: "replay:where"
            visible: Recording.replay_folder !== ""; spacing: 14
            Txt { anchors.verticalCenter: parent.verticalCenter; width: Math.min(implicitWidth, 800); elide: Text.ElideMiddle; color: page.t.dim; text: qsTr("Replay saved in %1").arg(Recording.replay_folder) }
            PillButton { objectName: "replay:open"; height: 30; text: qsTr("Open the folder"); onClicked: if (!diagnostics.selftest) Qt.openUrlExternally(Recording.replay_url) }
        }

        // ---- Sound buttons and the bleep ---------------------------------
        Panel {
            width: parent.width; height: padCol.height + 36
            Column {
                id: padCol
                x: 20; y: 18; width: parent.width - 40; spacing: 14
                Column {
                    width: parent.width; spacing: 4
                    Row {
                        spacing: 8
                        Txt { text: qsTr("Sound buttons"); font.pixelSize: 16; font.weight: Font.Bold; anchors.verticalCenter: parent.verticalCenter }
                        Info { name: "pads"; anchors.verticalCenter: parent.verticalCenter
                            text: qsTr("Pick or drop a short sound file on a button, then press it to play. The sound goes into the channel you choose, so that channel's faders, mutes and routing decide who hears it. The first four can have shortcut keys, in Settings.") }
                        Rectangle {
                            objectName: "exp:pads"
                            width: padTag.width + 16; height: 22; radius: 11; color: Qt.alpha(page.t.accent2, 0.18); anchors.verticalCenter: parent.verticalCenter
                            Txt { id: padTag; anchors.centerIn: parent; text: qsTr("Experimental"); font.pixelSize: 12; color: page.t.accent2 }
                        }
                    }
                    // On its own line, so it wraps in a narrow window.
                    Txt { objectName: "expnote:pads"; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 12; color: page.t.dim; text: qsTr("Only tried on a test sound system so far, so give it a listen before you go live.") }
                }
                Row {
                    spacing: 10
                    Txt { text: qsTr("They play in"); color: page.t.dim; anchors.verticalCenter: parent.verticalCenter }
                    Drop {
                        id: padsIn
                        objectName: "pads:channel"; width: 180
                        // The one they played in may have been taken away (a new
                        // mixer has only a few): System, else the first there is.
                        readonly property bool lost: page.visible && !MixState.places.some((p) => p.i === Recording.pads_channel)
                        onLostChanged: Qt.callLater(padsIn.settle)
                        Component.onCompleted: settle()
                        function settle() { if (lost && MixState.places.length > 0) Recording.play_in((MixState.places.find((p) => p.i === 6) || MixState.places[0]).i) }
                        model: MixState.places.map((p) => p.name)
                        currentIndex: MixState.places.findIndex((p) => p.i === Recording.pads_channel)
                        onActivated: (i) => Recording.play_in(MixState.places[i].i)
                    }
                    PillButton { objectName: "pads:stop"; height: 28; text: qsTr("Stop all"); enabled: Recording.playing.indexOf("1") >= 0; onClicked: Recording.stop_sounds() }
                }
                Grid {
                    columns: 4; spacing: 12
                    Repeater {
                        model: 8
                        SoundPad {
                            required property int modelData
                            index: modelData
                            objectName: "pad:" + modelData
                            it: page.pads[modelData] || it
                            enabled: empty || (page.ready && MixState.here.indexOf(Recording.pads_channel) >= 0)
                            playing: Recording.playing.charAt(modelData) === "1"
                            chosen: page.changing === modelData
                            onPressed: { if (empty) page.pickFor(modelData); else Recording.press(modelData) }
                            onChange: page.changing = chosen ? -1 : modelData
                            onDropped: (f) => Recording.use_sound(modelData, f)
                        }
                    }
                }
                Row {
                    objectName: "pads:change"
                    visible: page.changing >= 0 && page.pads[page.changing] !== undefined && page.pads[page.changing].name !== ""
                    spacing: 14
                    TextField {
                        id: padName
                        objectName: "pads:name"
                        width: 180; height: 32; maximumLength: 24; anchors.verticalCenter: parent.verticalCenter
                        // The button the name is typed for, as on the Channels
                        // page: another one picked never gets it, and it isn't
                        // lost. The text is set here, not bound, so typing
                        // can't break it.
                        property int editing: -1
                        property bool loading: false
                        function show() { loading = true; text = page.changing >= 0 && page.pads[page.changing] ? page.pads[page.changing].name : ""; loading = false; editing = -1 }
                        function commit() {
                            const i = editing
                            editing = -1
                            if (i >= 0) Recording.name_sound(i, text)
                            show()
                        }
                        Component.onCompleted: show()
                        onTextChanged: if (!loading) editing = page.changing
                        Connections {
                            target: page
                            function onChangingChanged() { padName.commit() }
                            function onPadsChanged() { if (padName.editing < 0) padName.show() }
                        }
                        font.pixelSize: 13; font.family: Theme.font; color: page.t.text; selectByMouse: true
                        background: Rectangle { radius: 8; color: page.t.panel2; border.color: padName.activeFocus ? page.t.accent : page.t.border }
                        onEditingFinished: commit()
                    }
                    FxSlider {
                        objectName: "pads:db"; anchors.verticalCenter: parent.verticalCenter
                        label: qsTr("Volume"); labelWidth: 70; from: -40; to: 0; rest: -12
                        value: page.changing >= 0 && page.pads[page.changing] ? page.pads[page.changing].db : -12
                        onMoved: (v) => Recording.set_sound_db(page.changing, v)
                    }
                    PillButton { objectName: "pads:other"; height: 30; anchors.verticalCenter: parent.verticalCenter; text: qsTr("Pick another sound"); onClicked: page.pickFor(page.changing) }
                    PillButton { objectName: "pads:clear"; height: 30; anchors.verticalCenter: parent.verticalCenter; text: qsTr("Take it off"); onClicked: { const i = page.changing; padName.editing = -1; page.changing = -1; Recording.clear_sound(i) } }
                }
                Row {
                    spacing: 10
                    PillButton {
                        id: bleep
                        objectName: "bleep"
                        enabled: page.ready
                        danger: SoundHub.bleeping
                        text: qsTr("Hold to bleep")
                        // Held with the mouse, or a second at a time from the keyboard.
                        onClicked: if (!held.pressed) { SoundHub.bleep(1, true); tap.restart() }
                        MouseArea {
                            id: held
                            objectName: "bleep:hold"
                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                            onPressed: { if (SoundHub.bleep(0, true)) most.restart() }
                            onReleased: page.unbleep()
                            onCanceled: page.unbleep()
                        }
                    }
                    Info { name: "bleep"; anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Covers your mic with a beep for everyone else for as long as you hold it, ten seconds at most. It takes a moment to start, so press it just before the word. It works for apps that use a mic from Lantern; one that uses the Beacn mic itself still hears the word.") }
                    Txt { objectName: "bleep:note"; anchors.verticalCenter: parent.verticalCenter; font.pixelSize: 12; color: page.t.dim; text: qsTr("Only the others hear the beep, you don't.") }
                }
            }
        }
    }
    Timer { id: tap; interval: 1000; onTriggered: SoundHub.bleep(1, false) }
    Timer { id: most; interval: 10000; onTriggered: page.unbleep() }
    function unbleep() { most.stop(); SoundHub.bleep(0, false) }
    onVisibleChanged: if (!visible) { changing = -1; tap.stop(); SoundHub.bleep(1, false); unbleep() }
    Timer { interval: 250; repeat: true; running: Recording.playing.indexOf("1") >= 0; onTriggered: Recording.look() }

    property int changing: -1
    readonly property var pads: { try { return JSON.parse(Recording.pads_json) } catch (e) { return [] } }
    readonly property var lengths: [[30, qsTr("30 seconds")], [60, qsTr("minute")], [120, qsTr("2 minutes")], [300, qsTr("5 minutes")]]
    function keep(on) { keeping = on; Recording.keep_replay(on ? (repOf.currentIndex === 0 ? "stream" : "you") : "", lengths[repLong.currentIndex][0], mutes()) }
    function pickFor(i) { Recording.pick_sound(i) }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The self-test's part for the Simple view (LANTERN_SELFTEST_VIEW=simple
// lantern-audio selftest): a real pointer and real keys on every page of it,
// and changing over to Advanced and back. qml/SelfTest.qml runs the steps.
import QtQuick
import LanternAudio

Item {
    id: t
    property var st                    // the self-test
    readonly property var win: st.win
    readonly property var d: st.diagnostics
    property string had: ""
    property real was: 0
    property string code: ""
    property string lockedMic: ""
    property int listWas: 0
    property string back: ""

    function find(n) { return st.find(n) }
    function ok(name, is, more) { st.check("Simple: " + name, is, more) }
    function near(a, b, by) { return Math.abs(a - b) < (by || 0.011) }
    function ch(i, k) { return MixState.chans.get(i)[k] }
    function mixNow() { return JSON.stringify(MixState.snapshot()) }
    property var mixKept: ({})         // the knobs before "My mixer" is tried
    // The page that's showing, and a control brought into sight on it.
    function pageNow() { return find(["easysoundpage", "easymicpage", "easypcspage", "easysettingspage", "easymixerpage"][win.easyPage]) }
    function show(it) {
        const f = pageNow()
        for (let q = it; q; q = q.parent) if (q === f.contentItem) {
            const y = it.mapToItem(f.contentItem, 0, 0).y
            if (y < f.contentY || y + it.height > f.contentY + f.height) f.contentY = Math.max(0, Math.min(f.contentHeight - f.height, y + it.height - f.height + 20))
            return
        }
    }
    function drag(it, x1, y1, x2, y2) { show(it); const a = it.mapToItem(null, x1, y1), b = it.mapToItem(null, x2, y2); d.drag(a.x, a.y, b.x, b.y, 8) }
    // What has just appeared gets its place only with the next frame in newer
    // versions of Qt (seen with 6.12), so rows and columns are laid out first.
    function click(it) { for (let p = it.parent; p; p = p.parent) if (typeof p.forceLayout === "function") p.forceLayout()
        show(it); const a = it.mapToItem(null, it.width / 2, it.height / 2); d.drag(a.x, a.y, a.x, a.y, 1) }
    // Words that are cut off, and controls outside the page.
    function wrong() {
        const f = pageNow(), out = []
        function look(it, f) {
            if (!it.visible) return
            if (it.truncated === true && it.text !== undefined) out.push("cut: " + it.text)
            if (it.activeFocusOnTab === true && it.width > 0) { const x = it.mapToItem(f, 0, 0).x; if (x < -1 || x + it.width > f.width + 1) out.push("outside: " + (it.Accessible.name || it.objectName)) }
            for (let i = 0; i < it.children.length; i++) look(it.children[i], f)
        }
        look(f, f); look(find("easyrail"), find("easyrail"))
        return out
    }

    function add() {
        const s = (f) => st.step("Simple", f), wait = () => { st.wait(); st.wait(); st.wait() }
        // ---- Every page in every style, and with large words -------------
        for (const how of [["lantern", "normal", 1464, 840], ["midnight", "normal", 900, 560], ["ember", "large", 1280, 720], ["daylight", "largest", 1280, 720], ["console", "largest", 900, 560], ["lantern", "largest", 900, 560]])
            for (let p = 0; p < 5; p++) {
                s(() => { Theme.name = how[0]; win.saved.text_size = how[1]; win.width = how[2]; win.height = how[3]; win.easyPage = p; win.saved.easy_list = how[0] === "ember" })
                wait()
                s(() => { const w = wrong(); ok(how.join(" ") + " page " + p + ": every word whole, everything inside", w.length === 0, w.join(" | ")); pageNow().contentY = 0 })
                st.shot("easy-" + how[0] + "-" + how[1] + "-" + how[2] + "-" + ["sound", "mic", "pcs", "settings", "mixer"][p])
            }
        s(() => { Theme.name = "lantern"; win.saved.text_size = "normal"; win.saved.easy_list = false; win.width = 1464; win.height = 840; win.easyPage = 0 })
        wait()
        // ---- Fewer lanterns, and one more ---------------------------------
        const inBox = (n) => st.findIn(find("easysoundpage").adding.contentItem, n), inOwn = (n) => st.findIn(find("easysoundpage").ownPanel.contentItem, n)
        s(() => {
            click(find("easyadd:fewer")); inBox("easyadd:basics").clicked()
            ok("back to the basic lanterns", MixState.shown.join() === "0,6,1,5", MixState.shown); had = MixState.shown.join()
        })
        // ---- Something plays in one that isn't in the row -------------------
        for (const how of [["daylight", "largest", 900, 560], ["lantern", "normal", 1464, 840]]) {
            s(() => { Theme.name = how[0]; win.saved.text_size = how[1]; win.width = how[2]; win.height = how[3]
                MixState.gone = MixState.gone.map((g, i) => g && i !== 3); MixState.hidden = MixState.hidden.map((h, i) => i === 3) })
            wait()
            s(() => { const c = find("easy:hidden:3"), w = wrong()
                ok(how.join(" ") + ": a hidden channel in use is said", c !== null && c.visible && MixState.shown.join() === had, c); ok("in whole words", w.length === 0, w.join(" | ")); if (c) show(c) })
            st.shot("easy-hidden-" + how[0])
        }
        s(() => {
            const c = find("easy:hidden:3"), was = MixState.pretendApps
            st.findIn(c, "easy:hidden:move").activated(1)
            ok("its app can be moved from there, and the line goes", MixState.pretendApps.find((a) => a.id === 1).channel === 6 && !find("easy:hidden:3"), JSON.stringify(MixState.demoLive))
            MixState.pretendApps = was
        })
        wait()
        s(() => { st.findIn(find("easy:hidden:3"), "easy:hidden:show").clicked(); ok("or the channel shown", MixState.shown.indexOf(3) > 0 && !MixState.hidden[3] && !find("easy:hidden:3"), MixState.shown)
            MixState.hidden = MixState.hidden.map((h, i) => i === 3) })
        wait()
        s(() => { st.findIn(find("easy:hidden:3"), "easy:hidden:leave").clicked(); ok("or left there, which is kept", MixState.snapshot().fine[3] && MixState.hidden[3] && !find("easy:hidden:3"))
            const g = MixState.gone, h = MixState.hidden
            MixState.gone = MixState.gone.map(() => false); MixState.hidden = MixState.hidden.map((x, i) => MixState.basics.indexOf(i) < 0)
            ok("with everything hidden, a new one takes a place nobody uses", MixState.freshPlace === 7, MixState.freshPlace)
            MixState.setRouted(1, 7, false); ok("nor one kept from the stream", MixState.freshPlace !== 7, MixState.freshPlace); MixState.setRouted(1, 7, true)
            MixState.rename(7, "Mine"); ok("never one of the person's own", MixState.freshPlace === (Recording.pads_channel === 8 ? 4 : 8), MixState.freshPlace); MixState.rename(7, "Extra 1")
            MixState.gone = g; MixState.hidden = h
            ok("and it's offered by name", MixState.waiting.some((r) => r.i === 3) && MixState.here.indexOf(3) > 0)
            MixState.show(3); MixState.gone = MixState.gone.map((g, i) => g || i === 3); ok("back to the basic ones", MixState.shown.join() === had, MixState.shown) })
        wait()
        for (const how of [["lantern", "normal", 1464, 840], ["daylight", "largest", 900, 560]]) {
            s(() => { Theme.name = how[0]; win.saved.text_size = how[1]; win.width = how[2]; win.height = how[3] })
            wait()
            s(() => { const w = wrong(); ok(how.join(" ") + ", few lanterns: every word whole", w.length === 0, w.join(" | ")); click(find("easyadd:open")) })
            wait()
            s(() => { const b = find("easysoundpage").adding; ok("the Add window fits", b.visible && b.y >= 0 && b.y + b.height <= win.height && inBox("easyadd:name").activeFocus, b.y + " " + b.height); for (const c of "Pods") d.key(Qt.Key_A + c.toUpperCase().charCodeAt(0) - 65) })
            st.shot("easy-add-" + how[0], true)
            s(() => { ok("a name can be typed", inBox("easyadd:name").text.length === 4, inBox("easyadd:name").text); d.key(Qt.Key_Escape); ok("Escape changes nothing", MixState.shown.join() === had && !find("easysoundpage").adding.visible) })
        }
        s(() => { Theme.name = "lantern"; win.saved.text_size = "normal"; win.width = 1464; win.height = 840 })
        wait()
        s(() => {
            const page = find("easysoundpage"), m = page.mixer
            click(find("easyadd:open")); inBox("easyadd:ready:4").clicked()
            ok("Browser ticks the browser that plays", inBox("easyadd:go").enabled && m.apps.filter((a) => page.adding.picked[a.key]).map((a) => a.name).join() === "Web browser", JSON.stringify(page.adding.picked) + JSON.stringify(m.apps.map((a) => a.name)))
            inBox("easyadd:go").clicked()
            ok("a lantern more, with its app", MixState.shown.join() === "0,6,1,5,4" && m.apps.find((a) => a.name === "Web browser").channel === 4, MixState.shown)
        })
        wait()
        s(() => {
            const add = find("easysoundpage").adding; MixState.setGone(6, true)
            click(find("easyadd:open")); inBox("easyadd:name").text = "everything ELSE"
            ok("System is called the same here", add.back && add.back.i === 6 && inBox("easyadd:ready:6").text === "Everything else", inBox("easyadd:ready:6").text)
            inBox("easyadd:ready:6").clicked(); inBox("easyadd:go").clicked()
            ok("and comes back with its own name", !MixState.gone[6] && ch(6, "name") === "System", ch(6, "name")); MixState.order = [0, 6].concat(MixState.order.filter((c) => c !== 0 && c !== 6))
        })
        wait()
        s(() => {
            // One that was taken away comes back as it was, also when its
            // name is typed; a new one never lands on it.
            const page = find("easysoundpage"), add = page.adding, row = MixState.order.slice(), knobs = MixState.deck.slice()
            let i = MixState.addChannel("Discord", -1); MixState.chans.setProperty(i, "you", 0.3); MixState.setGone(i, true)
            const j = MixState.addChannel("Podcasts", -1); ok("a new lantern takes an unused place", j !== i && MixState.chans.get(i).name === "Discord", i + " " + j + " " + JSON.stringify(MixState.chans.get(8)) + JSON.stringify(MixState.fx.ch[8]) + MixState.inputOf(8))
            click(find("easyadd:open")); inBox("easyadd:name").text = "discord"; ok("a name used before is known", add.back && add.back.i === i && add.forgets < 0)
            inBox("easyadd:go").clicked(); ok("and has its settings", !MixState.gone[i] && near(MixState.chans.get(i).you, 0.3))
            // The stream didn't hear the app before, so not in a new one.
            const app = page.mixer.apps.find((a) => a.channel === 6); page.mixer.setHears(6, "stream", false)
            click(find("easyadd:open")); inBox("easyadd:name").text = "Calls"; if (app) add.pick(app); inBox("easyadd:go").clicked()
            const k = MixState.order[MixState.order.length - 1]; ok("a private app stays private in a new lantern", app && MixState.chans.get(k).name === "Calls" && !page.mixer.hears(k, "stream"), k)
            page.mixer.setHears(6, "stream", true); if (app) page.mixer.moveApp(page.mixer.apps.find((a) => a.name === app.name), 6)
            for (const c of [i, j, k]) { MixState.rename(c, MixState.factory[c]); MixState.chans.setProperty(c, "you", MixState.firstLevels[c]); MixState.setRouted(1, c, true); MixState.setGone(c, true) }
            MixState.order = row; MixState.deck = knobs
        })
        wait()
        s(() => {
            const page = find("easysoundpage"), n = find("easyname:4"), c = find("easycard:6")
            show(n); const a = n.mapToItem(null, n.width / 2, n.height / 2), z = c.mapToItem(null, 60, 60); d.drag(a.x, a.y, z.x, z.y, 10)
            ok("a lantern can be dragged to another place", MixState.shown.join() === "0,4,6,1,5" && page.pulled === -1 && !page.ownPanel.visible, MixState.shown)
        })
        wait()
        s(() => { click(find("easyname:4")); ok("its name opens its own panel", find("easysoundpage").ownPanel.visible) })
        wait()
        st.shot("easy-own-panel", true)
        s(() => {
            const own = find("easysoundpage").ownPanel
            inOwn("easychan:name").text = "Films"
            inOwn("easychan:later").clicked(); ok("a name typed before moving is kept", ch(4, "name") === "Films", ch(4, "name")); ok("moved with a button", MixState.shown.indexOf(4) > MixState.shown.indexOf(6), MixState.shown)
        })
        wait()
        s(() => {
            const own = find("easysoundpage").ownPanel
            ok("its panel is open again there", own.visible && own.chan === 4 && inOwn("easychan:later").activeFocus, own.visible + " " + own.chan)
            inOwn("easychan:name").text = "Web"; own.close(); ok("and renamed", ch(4, "name") === "Web", ch(4, "name")); MixState.rename(4, "Browser")
        })
        wait()
        s(() => { click(find("easyname:4")) })
        wait()
        s(() => {
            // An app put on a hidden one brings it back; hidden ones come
            // last for the apps of one that goes.
            const m = find("easysoundpage").mixer, app = () => m.apps.find((a) => a.name === "Web browser")
            const gone = MixState.gone.slice(), hid = MixState.hidden.slice()
            MixState.gone = gone.map(() => false); MixState.hidden = hid.map((h, i) => i === 2); MixState.leaveHidden(2, true)
            MixState.setRouted(1, 3, false); MixState.setGone(6, true)
            ok("apps of one that goes play where it shows", MixState.leaksInto([3]) === 4, MixState.leaksInto([3])); MixState.setRouted(1, 3, true); MixState.setGone(6, false)
            m.moveApp(app(), 2); ok("an app's new lantern shows", !MixState.hidden[2] && !MixState.fine[2]); m.moveApp(app(), 4)
            MixState.hidden = hid; MixState.gone = gone
        })
        wait()
        s(() => { if (!find("easysoundpage").ownPanel.visible) click(find("easyname:4")) })
        wait()
        s(() => {
            // Its app would be on the stream then: asked first.
            const m = find("easysoundpage").mixer
            m.setHears(4, "stream", false); inOwn("easychan:remove").clicked()
            ok("a private lantern asks before it goes", !MixState.gone[4] && inOwn("easychan:leak").visible && !inOwn("easychan:remove").visible && MixState.leaksInto([4]) === 6)
            inOwn("easychan:stay").clicked(); ok("and can stay", !MixState.gone[4] && !inOwn("easychan:leak").visible)
            m.setHears(6, "stream", false); ok("no question when the others aren't heard either", MixState.leaksInto([4]) < 0); m.setHears(6, "stream", true)
            m.setHears(4, "stream", true)
            const gone = MixState.gone.slice(); MixState.setRouted(1, 4, false); MixState.setGone(5, true); MixState.setGone(6, true)
            ok("coming back counts too", MixState.leaksInto([4], MixState.basics) === 6, MixState.leaksInto([4], MixState.basics)); MixState.gone = gone; MixState.setRouted(1, 4, true)
            inOwn("easychan:remove").clicked()
            ok("taken away, its app goes to System", MixState.gone[4] && find("easysoundpage").mixer.apps.find((a) => a.name === "Web browser").channel === 6)
            MixState.gone = MixState.gone.map(() => false); MixState.order = [0, 6, 1, 2, 3, 4, 5, 7, 8]
        })
        wait(); wait()
        // ---- What plays on a lantern, from its own panel -------------------
        const own = () => find("easysoundpage").ownPanel, live = (n) => find("easysoundpage").mixer.apps.find((a) => a.name === n).channel
        for (const how of [["daylight", "largest", 900, 560], ["lantern", "normal", 1464, 840]]) {
            s(() => { Theme.name = how[0]; win.saved.text_size = how[1]; win.width = how[2]; win.height = how[3] })
            wait()
            s(() => { show(find("easyname:5")); find("easyname:5").forceActiveFocus(); d.key(Qt.Key_Menu) })
            wait()
            s(() => {
                const b = own(), y = b.contentItem.mapToItem(null, 0, 0).y
                ok(how.join(" ") + ": the menu key opens a lantern's panel, inside the window", b.visible && b.chan === 5 && y >= 0 && y + b.contentItem.height <= win.height, y + " " + b.contentItem.height)
                ok("it lists what plays there", !!inOwn("easychan:out:Your game") && !!inOwn("easychan:add:Music player") && !inOwn("easychan:add:Your game"))
            })
            st.shot("easy-own-" + how[0], true)
            s(() => { inOwn("easychan:add:Music player").forceActiveFocus(Qt.TabFocusReason); d.key(Qt.Key_Space) })
            wait()
            s(() => { ok("an app can be added with the keyboard", live("Music player") === 5 && own().visible && !!inOwn("easychan:out:Music player"), live("Music player"))
                inOwn("easychan:out:Music player").clicked() })
            wait()
            s(() => { ok("and taken out again", live("Music player") === 6 && !!inOwn("easychan:add:Music player"), live("Music player"))
                own().close(); MixState.pretendApps = MixState.pretendApps.map((a) => a.id === 1 ? Object.assign({}, a, { channel: 3 }) : a) })
            wait()
        }
        // ---- A number typed on a lantern -----------------------------------
        const lan = () => find("easylantern:5"), typeOn = () => lan().typing, yours = () => MixState.chans.get(5).you
        s(() => { const l = lan(), y = l.handleAt; MixState.setLevel(5, "you", 0.5); show(l); drag(l, l.width / 2, l.handleAt, l.width / 2, l.handleAt) })
        wait()
        s(() => { ok("a click on the bar lets you type", typeOn().visible && Math.abs(yours() - 0.5) < 1e-6, yours()); d.key(Qt.Key_9); d.key(Qt.Key_Escape); ok("Escape leaves it as it was", !typeOn().visible && !lan().gliding && Math.abs(yours() - 0.5) < 1e-6) })
        s(() => { lan().forceActiveFocus(); d.key(Qt.Key_Return); ok("Enter does too", typeOn().visible); d.key(Qt.Key_8); d.key(Qt.Key_0); d.key(Qt.Key_Return); ok("it starts where it was", yours() < 0.55 && lan().gliding && !typeOn().visible, yours()) })
        st.wait()
        s(() => ok("and goes up a little at a time", yours() > 0.5 && yours() < 0.8, yours()))
        st.waitFor("to the number", () => Math.abs(yours() - 0.8) < 1e-3 && !lan().gliding, () => yours())
        // It goes on when the lanterns are made anew.
        s(() => { lan().glideTo(0.3); find("easyview").picked(1) })
        st.waitFor("also in the list", () => Math.abs(yours() - 0.3) < 1e-3 && MixState.glides[5] === undefined, () => yours())
        s(() => find("easyview").picked(0))
        wait()
        s(() => { lan().glideTo(0.1); MixState.setLevel(5, "you", 0.7) })
        wait()
        s(() => ok("a hand on it wins", Math.abs(yours() - 0.7) < 1e-3 && !lan().gliding, yours()))
        s(() => { lan().type(); typeOn().contentItem.text = "400"; d.key(Qt.Key_Return) })
        st.waitFor("never over full", () => yours() === 1 && !lan().gliding, () => yours())
        s(() => { const l = lan(), y = l.handleAt; drag(l, l.width / 2, y, l.width / 2, y + l.tall / 2); ok("the bar still drags", Math.abs(yours() - 0.5) < 0.03 && !typeOn().visible, yours()); MixState.setLevel(5, "you", 0.55) })
        // ---- The light's color, and the mic check ---------------------------
        s(() => { win.easyPage = 1 })
        wait()
        s(() => {
            const V = (k) => DeviceHub.value(k), c = V("light.color1")
            click(find("mymic:light")); { const l = find("easylight"), y = l.mapToItem(pageNow(), 0, 0).y; ok("Light color leads to it", y >= -1 && y < pageNow().height - 200 && win.activeFocusItem.objectName.indexOf("easylight:") === 0, y) }
            click(find("easylight:light.color1:4")); ok("the light's color changes", V("light.color1") === 0xffb547 && c !== 0xffb547, V("light.color1"))
            find("easylight:light.color1:3").forceActiveFocus(); d.key(Qt.Key_Space); ok("with a key too", V("light.color1") === 0x4dffb5)
            const b = V("light.brightness"); find("easylight:bright").forceActiveFocus(); d.key(Qt.Key_Left); ok("and its brightness", V("light.brightness") < b, b + " " + V("light.brightness"))
            { const m = V("light.mute_color"), k = V("light.mute_mode"); DeviceHub.set_value("light.mute_mode", 1); ok("the color when muted is offered", st.shown(find("easylight:light.mute_color:3"))); click(find("easylight:light.mute_color:3")); ok("and can be picked", V("light.mute_color") === 0x4dffb5, V("light.mute_color"))
                find("easylight:muted").activated(2); ok("or the light goes off", V("light.mute_mode") === 2 && !st.shown(find("easylight:light.mute_color:3"))); DeviceHub.set_value("light.mute_mode", k); DeviceHub.set_value("light.mute_color", m) }
            click(find("easylight:more")); ok("more about it is in Advanced, on the right tab", !win.simple && win.page === 3 && st.pageItem(3).tab === 1)
            win.page = 6; find("settings:light").clicked(); ok("Settings leads there too", win.page === 3 && st.pageItem(3).tab === 1)
            st.pageItem(3).tab = 0; win.showView(false)
        })
        wait()
        const chk = () => find("easymicpage").checking, inChk = (n) => st.findIn(chk().contentItem, n)
        s(() => {
            const a = chk(), many = (v, n) => Array(n).fill((v + 60) / 60)
            const now = { "gate.on": 0, "gate.threshold": -45, "suppressor.on": 1, "suppressor.amount": 100, "mic.output_gain": 1, "mic.gain": 16, "compressor.on": 1, "compressor.makeup": 5 }
            const room = { "gate.threshold": { min: -90, max: 0, step: 1 }, "suppressor.amount": { min: 0, max: 100, step: 1 }, "mic.output_gain": { min: 0, max: 12, step: 0.5 }, "mic.gain": { min: 3, max: 20, step: 1 } }
            const say = (q, k, v) => a.advise({ quiet: many(q, 100), type: many(k, 100), talk: many(v, 130).concat(many(v - 14, 60)) }, now, room), to = (r, k) => { const c = r.changes.find((x) => x.key === k); return c ? c.to : null }
            let r = say(-50, -40, -20)
            ok("check: quiet voice gets louder", to(r, "mic.output_gain") === 9 && to(r, "mic.gain") === null, JSON.stringify(r))
            // Between the keyboard and the soft words, both without the 6 dB
            // the mic adds after its gate.
            ok("check: the gate goes above the keyboard, under the words", to(r, "gate.threshold") === -43 && to(r, "gate.on") === 1 && r.hard, to(r, "gate.threshold") + " " + r.hard)
            ok("check: noise removal by how much room there is", to(r, "suppressor.amount") === 75, to(r, "suppressor.amount"))
            r = say(-50, -48, -12); ok("check: a good level is left alone", to(r, "mic.output_gain") === null && !r.hard && to(r, "gate.threshold") === -50, JSON.stringify(r))
            r = say(-50, -48, -38); ok("check: very quiet takes the mic's own gain too, a little", to(r, "mic.output_gain") === 12 && to(r, "mic.gain") === 20, JSON.stringify(r))
            r = say(-50, -48, -2); ok("check: too loud gets quieter", to(r, "mic.output_gain") === 0 && to(r, "mic.gain") === 8, JSON.stringify(r))
            r = say(-60, -60, -12); ok("check: a silent room needs nothing", r.changes.length === 0 && r.trouble === "", JSON.stringify(r))
            ok("check: no voice, no advice", say(-30, -30, -28).trouble === "voice" && a.advise({ quiet: [], type: [], talk: [] }, now, room).trouble === "voice")
            code = JSON.stringify(DeviceHub.settings_json())
            click(find("check:open")); ok("the mic check opens", a.visible && a.step === "ready"); a.pace = 4
        })
        wait()
        st.shot("easy-check-start", true)
        s(() => {
            const a = chk(); a.heard_ = false; a.other = true; a.start()
            ok("a mic nobody hears isn't checked", a.step === "problem" && a.trouble.indexOf("Let them hear this one") > 0 && DeviceHub.value("gate.on") === 1, a.step + a.trouble)
            a.heard_ = true; a.other = false; a.begin()
        })
        s(() => { inChk("check:next").clicked(); ok("it listens without the gate", chk().step === "quiet" && DeviceHub.value("gate.on") === 0 && DeviceHub.value("suppressor.on") === 0) })
        st.waitFor("Simple: then typing", () => chk().step === "type", () => chk().step + chk().trouble)
        st.shot("easy-check-typing", true)
        st.waitFor("Simple: the talking is heard with the old settings", () => chk().step === "talk" && JSON.stringify(DeviceHub.settings_json()) === code, () => chk().step + chk().trouble)
        st.waitFor("Simple: then it says what it would change", () => chk().step === "advice", () => chk().step + chk().trouble, 140)
        s(() => { ok("and nothing is changed yet", JSON.stringify(DeviceHub.settings_json()) === code && chk().plan.changes.length > 0, JSON.stringify(chk().plan)) })
        wait()
        st.shot("easy-check-advice", true)
        s(() => { inChk("check:next").clicked(); ok("trying it puts them on", chk().step === "again" && chk().plan.changes.every((c) => near(DeviceHub.value(c.key), c.to, 0.6))) })
        st.waitFor("Simple: before and after", () => chk().step === "compare" && MicTest.takes === 2, () => chk().step + chk().trouble + MicTest.takes, 140)
        st.shot("easy-check-compare", true)
        s(() => {
            inChk("check:before").clicked(); ok("before plays", MicTest.state === "playing" && MicTest.playing === 1, MicTest.problem); inChk("check:after").clicked(); ok("after plays", MicTest.playing === 0)
            inChk("check:no").clicked(); for (let z = 0; z < 80; z++) DeviceHub.step_ramp()
            ok("Undo puts every setting back", !chk().visible && JSON.stringify(DeviceHub.settings_json()) === code && MicTest.takes === 0)
            chk().begin(); inChk("check:next").clicked(); d.key(Qt.Key_Escape); for (let z = 0; z < 80; z++) DeviceHub.step_ramp()
            ok("Escape in the middle does too", !chk().visible && JSON.stringify(DeviceHub.settings_json()) === code)
            chk().begin(); chk().plan = { changes: [{ key: "mic.output_gain", what: "louder", from: 1, to: 5 }], hard: false, trouble: "" }; was = DeviceHub.value("mic.output_gain"); chk().change("mic.output_gain", 5); chk().keep(); ok("Keep keeps it", near(DeviceHub.value("mic.output_gain"), 5))
            DeviceHub.set_value("mic.output_gain", was); win.easyPage = 0
        })
        wait()
        // ---- Moving bars on the apps --------------------------------------
        s(() => {
            const m = find("easysoundpage").mixer, app = m.apps.find((a) => a.name === "Steam")
            ok("an app that plays has a moving bar", m.heard(app) > 0.02, m.heard(app)); was = m.heard(app)
        })
        wait(); wait()
        s(() => { const m = find("easysoundpage").mixer; ok("and it moves", m.heard(m.apps.find((a) => a.name === "Steam")) !== was) })
        // ---- Simple and Advanced -----------------------------------------
        s(() => {
            const v = find("viewpick"), mix = mixNow()
            ok("opens first", win.simple && st.shown(find("easysoundpage")) && !st.shown(st.pageItem(0)) && !st.shown(find("nav:0")))
            click(find("viewpick:1"))
            ok("Advanced shows the mixer", !win.simple && win.page === 0 && st.shown(st.pageItem(0)) && st.shown(find("nav:0")) && !st.shown(find("easysoundpage")) && !st.shown(find("easyrail")))
            ok("the choice is saved", JSON.parse(d.saved_settings()).advanced === true)
            win.page = 3; click(find("viewpick:0"))
            ok("the mic page comes along", win.simple && win.easyPage === 1)
            for (const pair of [[7, 2], [6, 3], [0, 0]]) { win.showView(true); win.page = pair[0]; win.showView(false); ok("Advanced page " + pair[0] + " comes back as " + pair[1], win.easyPage === pair[1], win.easyPage) }
            win.showView(true); win.page = 5; win.showView(false); win.showView(true); ok("going there and back keeps the page", win.page === 5, win.page); win.showView(false)
            ok("the sound stays exactly as it was", mixNow() === mix)
            ok("and Simple is saved", JSON.parse(d.saved_settings()).advanced === false)
            for (let i = 0; i < 4; i++) { click(find("easynav:" + i)); ok("page " + i + " by its name", win.easyPage === i) }
            win.easyPage = 0
        })
        wait()
        // ---- Sound -------------------------------------------------------
        s(() => {
            const page = find("easysoundpage"), m = page.mixer, l = find("easylantern:3")
            const v0 = ch(3, "you"), s0 = ch(3, "stream")
            drag(l, l.width / 2, l.handleAt + 5, l.width / 2, l.handleAt + 31)
            ok("a lantern follows the pointer", near(ch(3, "you"), v0 - 0.2, 0.02), ch(3, "you") + " from " + v0)
            ok("its stream side follows", near(ch(3, "stream"), s0 - 0.2, 0.02), ch(3, "stream"))
            let v = ch(3, "you"); drag(l, l.width / 2, l.handleAt + 8, l.width / 2, l.handleAt + 8)
            ok("a click on the handle doesn't move it", near(ch(3, "you"), v, 1e-6))
            l.forceActiveFocus(); d.key(Qt.Key_Up); ok("arrow up", near(ch(3, "you"), v + 0.02, 1e-3), ch(3, "you"))
            v = ch(3, "you"); const y0 = page.contentY, w = l.mapToItem(null, l.width / 2, l.height / 2); d.wheel(w.x, w.y, -120)
            ok("the wheel turns it down, and the page stays", near(ch(3, "you"), v - 0.02, 1e-3) && page.contentY === y0)
            const other = find("easylantern:5"), o = other.mapToItem(null, other.width / 2, other.height / 2), v5 = ch(5, "you")
            ok("on a page that scrolls, the wheel over another lantern isn't for it", Look.wheelIsFor(l) && Look.wheelIsFor(other) === (page.contentHeight <= page.height + 1))
            if (!Look.wheelIsFor(other)) { d.wheel(o.x, o.y, -120); ok("so its loudness stays", near(ch(5, "you"), v5, 1e-6)); page.cancelFlick(); page.contentY = y0 }
            click(find("easywho:3:stream")); ok("Stream off", !m.hears(3, "stream") && m.hears(3, "you"))
            const mix = mixNow()
            click(find("easymute:3")); ok("Mute", m.look(3).muted && find("easymute:3").text === "Muted")
            click(find("easymute:3")); ok("and back exactly", mixNow() === mix)
            click(find("easywho:3:you")); ok("nobody left reads Muted", m.look(3).muted)
            click(find("easymute:3")); ok("Muted brings it back to you", m.hears(3, "you") && !m.hears(3, "stream"))
            click(find("easywho:3:stream")); ok("both hear it again", m.hears(3, "you") && m.hears(3, "stream"))
            MixState.setRouted(1, 3, false); ok("a box unticked in Advanced shows", !m.look(3).stream); click(find("easywho:3:stream")); ok("and the button ticks it", MixState.routed(1, 3))
            ok("lanterns have their own names", m.nameOf(2) === "Chat" && m.nameOf(5) === "Game" && m.nameOf(6) === "Everything else")
            MixState.rename(2, "Buddies"); ok("own names stay", m.nameOf(2) === "Buddies")
            click(find("easyapp:Steam")); ok("an app opens its panel", page.openKey === "Steam", page.openKey)
            const at = () => m.apps.find((a) => a.name === "Steam")
            const to = "easyapp:to:3", inPanel = (n) => st.findIn(page.appPanel.contentItem, n); ok("where it can go is there", inPanel(to) !== null); inPanel(to).clicked(); ok("and it moves, and the panel closes", at().channel === 3 && page.openKey === "", at().channel); m.moveApp(at(), 5); click(find("easyapp:Steam"))
            v = at().level; const game = ch(5, "you"); d.key(Qt.Key_Right); ok("its own volume, not the lantern's", near(at().level, v + 0.02, 1e-3) && ch(5, "you") === game, at().level)
            d.key(Qt.Key_Escape)
        })
        wait(); wait()
        s(() => {
            const page = find("easysoundpage"), m = page.mixer, b = find("easyapp:Steam"), c = find("easycard:3")
            ok("Escape closes it, back on the app", page.openKey === "" && b.activeFocus)
            show(b); const a = b.mapToItem(null, 30, 10), z = c.mapToItem(null, 60, 60); d.drag(a.x, a.y, z.x, z.y, 10)
            ok("an app can be dragged to another lantern", m.apps.find((x) => x.name === "Steam").channel === 3 && page.dragged === null && page.openKey === "")
            const all = find("easy:all"), str = ch(0, "stream"); drag(all, all.width * ch(0, "you"), 15, all.width * 0.3, 15)
            ok("All sound is only yours", near(ch(0, "you"), 0.3, 0.03) && ch(0, "stream") === str, ch(0, "you"))
            click(find("easymic:hear")); ok("Hear myself", MixState.routed(0, 1) && !MixState.mutedIn(1, "you")); click(find("easymic:hear")); ok("and off", MixState.mutedIn(1, "you") && !MixState.mutedIn(1, "stream"))
            click(find("easymic:mute")); ok("the mic says it's muted", find("easymic:says").text.indexOf("Muted") === 0); click(find("easymic:mute")); ok("and back", find("easymic:says").text.indexOf("Muted") < 0)
            const says = find("easymic:says"), mute = find("easymic:mute")
            MixState.pressMute(1, 1); ok("a Mix's Stream button on the mic shows", says.text.indexOf("Muted in Lantern.") === 0 && !win.trayMicOff && win.trayMicMuted, says.text); click(mute); ok("and one press brings it back", !MixState.mutedIn(1, "stream") && says.text.indexOf("Muted") < 0, says.text)
            MixState.setQuiet(1, 2, true); ok("muted in voice chat shows", says.text.indexOf("friends") > 0, says.text); click(mute); ok("and is undone", !MixState.isQuiet(1, 2))
            const key = () => st.findIn(win.contentItem, "remotebridge").act(JSON.stringify({ do: "mic", how: "toggle" }))
            MixState.pressMute(1, 1); key(); ok("the key undoes a Mix's mute", says.text.indexOf("Muted") < 0, says.text)
            MixState.setQuiet(1, 1, true); key(); ok("muted for viewers only, the key mutes for everyone", win.trayMicOff, says.text)
            click(mute); ok("the button goes back to just that too", !win.trayMicOff && MixState.isQuiet(1, 1), says.text); key()
            key(); ok("and back to just that", !win.trayMicOff && MixState.isQuiet(1, 1), says.text); MixState.setQuiet(1, 1, false)
            const tm = st.findIn(win.contentItem, "remotebridge").micState
            MixState.pressMute(1, 1); DeviceHub.mute_mics(1); ok("both mutes", tm.really && tm.mostPut, says.text); key(); ok("one press of the key ends both", !win.trayMicMuted && !tm.anyPut, says.text)
            MixState.setQuiet(1, 1, true); MixState.setQuiet(1, 2, true); ok("recordings still hear it, and that's said", !tm.nobody && says.text.indexOf("recordings") > 0, says.text); click(mute); ok("one press ends that too", !tm.anyPut, says.text)
            click(mute); ok("its own mute is for everyone", says.text === "Muted. Nobody hears you." && win.trayMicOff, says.text); click(mute)
            MixState.setQuiet(0, 2, true); ok("Main Out muted for friends is said", says.text.indexOf("Main Out is muted") === 0, says.text); MixState.setQuiet(0, 2, false)
            click(find("easy:allmute")); all.forceActiveFocus(); const loud = ch(0, "you"); d.key(Qt.Key_Left); ok("turning muted sound down doesn't unmute it", m.allMuted && ch(0, "you") < loud); click(find("easy:allmute")); ok("its button does", !m.allMuted)
            MixState.toggleMute(0, "stream"); ok("a muted stream is said", st.shown(find("easy:nostream"))); m.wakeStream(); ok("and woken", !MixState.mutedIn(0, "stream") && !st.shown(find("easy:nostream")))
            MixState.setQuiet(3, 1, true); ok("muted for the stream alone", !m.hears(3, "stream")); m.setHears(3, "stream", true); ok("and back", m.hears(3, "stream"))
            find("easynav:0").forceActiveFocus(); const names = []
            for (let i = 0; i < 60; i++) { d.key(Qt.Key_Tab); const f = win.activeFocusItem; names.push(f && f.Accessible ? f.Accessible.name : "") }
            ok("everything Tab reaches has a name", names.every((n) => n), names.join(" | ")); ok("Tab reaches the view switch", names.some((n) => n.indexOf("Advanced") >= 0), names.join(" | "))
            click(find("easyview:1")); ok("the list is saved", win.saved.easy_list && JSON.parse(d.saved_settings()).easy_list === true)
        })
        wait()
        s(() => {
            const m = find("easysoundpage").mixer, v = ch(4, "you"); find("easyrow:4:volume").forceActiveFocus(); d.key(Qt.Key_Left); ok("the list moves the same sound", near(ch(4, "you"), v - 0.02, 1e-3))
            click(find("easyrow:4:mute")); ok("the list mutes", m.look(4).muted); click(find("easyrow:4:mute"))
            // Heard only in voice chat: not muted, and Mute mutes it there.
            const on = [0, 1, 2, 3, 4].map((r) => MixState.routed(r, 4)); on.forEach((x, r) => MixState.setRouted(r, 4, r === 2))
            ok("only in voice chat isn't muted", !m.look(4).muted && !m.look(4).you && !m.look(4).stream)
            m.flipMute(4); ok("and can be muted", m.look(4).muted && MixState.mutedIn(4, "stream")); m.flipMute(4)
            ok("and back, for voice chat only", !m.look(4).muted && !m.look(4).you); on.forEach((x, r) => MixState.setRouted(r, 4, x))
            find("easyrow:4").pressName(); const own = find("easysoundpage").ownPanel, was0 = MixState.shown.indexOf(4)
            inOwn(was0 > 1 ? "easychan:earlier" : "easychan:later").clicked(); t.listWas = was0; ok("moved in the list", MixState.shown.indexOf(4) !== was0, MixState.shown)
        })
        wait()
        s(() => {
            const own = find("easysoundpage").ownPanel
            ok("its panel is open again in the list", own.visible && own.chan === 4, own.visible + " " + own.chan)
            inOwn(t.listWas > 1 ? "easychan:later" : "easychan:earlier").clicked(); ok("and moved back", MixState.shown.indexOf(4) === t.listWas); own.close()
        })
        wait()
        s(() => {
            const m = find("easysoundpage").mixer
            const a = find("easyrow:Steam:volume"); a.forceActiveFocus(); d.key(Qt.Key_Left); ok("an app keeps the keyboard while it changes", win.activeFocusItem === a)
            const box = find("easyrow:Steam:place"), on = () => m.apps.find((x) => x.name === "Steam").channel, was = on(), to = m.places.findIndex((q) => q.i !== was)
            box.openedFor = "another app"; box.activated(to); ok("another app in the row by then isn't moved", on() === was && box.currentIndex === m.places.findIndex((q) => q.i === was), on())
            box.activated(to); ok("the list moves an app", on() === m.places[to].i, on()); m.moveApp(m.apps.find((x) => x.name === "Steam"), was)
            win.saved.easy_list = false; win.easyPage = 1
        })
        wait()
        // ---- My mic: every complaint, on a Mic and on a Studio -----------
        s(() => fixes(DeviceHub.current_kind))
        s(() => { const x = win.devices.find((q) => q.kind === "studio" && q.error === ""); ok("a pretend Studio is there", !!x); if (x) DeviceHub.select(x.id) })
        wait()
        s(() => fixes("studio"))
        s(() => { t.back = DeviceHub.current_id; ok("a mic that isn't Beacn's can be plugged in", DeviceHub.select(DeviceHub.demo_plug("other")) && DeviceHub.current_kind === "other", DeviceHub.current_kind) })
        wait()
        s(() => {
            ok("it has no lights to set", !st.shown(find("mymic:light")) && !find("easylight").visible)
            fixes("other")
        })
        s(() => { DeviceHub.demo_unplug(DeviceHub.current_id); DeviceHub.select(t.back) })
        s(() => {
            const p = find("easymicpage"); p.start(1); win.showView(true); DeviceHub.set_value("gate.threshold", -40); win.showView(false); win.easyPage = 1
            ok("a change made in Advanced isn't undone here", !p.dirty)
        })
        // ---- My mixer ----------------------------------------------------
        s(() => { win.easyPage = 1; ok("a mixer has its own page", st.shown(find("easynav:4"))); click(find("easynav:4")) })
        wait()
        s(() => {
            const p = find("easymixerpage"), kept = MixState.deck.slice(), first = MixState.knobs[0], second = MixState.knobs[1]
            ok("it shows the mixer, not the mic", win.easyPage === 4 && p.picked !== null && DeviceHub.current_kind.indexOf("mix") === 0, DeviceHub.current_kind)
            ok("with a live copy of its screen", find("easymix:part:0").source.toString() !== "" && find("easymix:part:0").width === 200 && find("easymix:part:4").width === 800)
            mixKept = { deck: kept, first: first, second: second }
            click(find("easymix:up:" + second)); ok("a knob's lantern moves", MixState.knobs[0] === second && MixState.knobs[1] === first, MixState.knobs)
        })
        wait()
        s(() => { click(find("easymix:down:" + mixKept.second)); ok("and back", MixState.knobs[0] === mixKept.first, MixState.knobs) })
        wait()
        s(() => { click(find("easymix:on:" + mixKept.second)); ok("one comes off the knobs", MixState.knobs.indexOf(mixKept.second) < 0, MixState.knobs) })
        wait()
        s(() => { const on = find("easymix:on:" + mixKept.second); show(on); click(on); ok("and on again, as the last", MixState.knobs[MixState.knobs.length - 1] === mixKept.second, MixState.knobs) })
        wait()
        s(() => {
            const bright = DeviceHub.value("display.brightness")
            MixState.deck = mixKept.deck
            const b = find("easymix:display.brightness"); show(b); const y = b.height / 2; drag(b, b.width * 0.8, y, b.width * 0.3, y); ok("how bright its screen is", DeviceHub.value("display.brightness") < 60 && Math.abs(b.value - 0.3) < 0.06, DeviceHub.value("display.brightness"))
            DeviceHub.set_value("display.brightness", bright)
            const dim = find("easymix:display.dim_after"), was = dim.currentIndex; dim.activated(0); ok("when it dims", DeviceHub.value("display.dim_after") === 0 && dim.currentIndex === 0); dim.activated(was)
            const bars = find("easymix:meters"), had = bars.checked; click(bars); ok("its moving bars can go", bars.checked !== had && (DeviceHub.value("display.meters") > 0.5) === bars.checked); click(bars); ok("and come back", bars.checked === had)
            click(find("easymix:more")); ok("the rest is on Devices, with the mixer picked", !win.simple && win.page === 1 && DeviceHub.current_kind.indexOf("mix") === 0); win.showView(false); ok("and back to it", win.easyPage === 4)
            win.easyPage = 1
        })
        wait()
        s(() => ok("My mic is about the mic again", DeviceHub.current_kind.indexOf("mix") < 0, DeviceHub.current_kind))
        // ---- Settings ----------------------------------------------------
        s(() => { win.easyPage = 3; const f = find("easydash").flick; f.contentY = f.contentHeight - f.height })
        st.waitFor("Simple: Dash waves at the end of Settings", () => find("easydash").seen && find("easydash").turn < -5)
        s(() => { find("easydash").flick.contentY = 0; ok("and rests out of view", find("easydash").turn === 0) })
        s(() => {
            click(find("easylook:ember")); ok("a look can be picked and is saved", Theme.name === "ember" && JSON.parse(d.saved_settings()).theme === "ember"); click(find("easylook:lantern"))
            click(find("easytext:2")); ok("the largest words", Look.size === 1.3 && JSON.parse(d.saved_settings()).text_size === "largest", Look.size); click(find("easytext:0")); ok("and normal again", Look.size === 1)
            find("easyclose").activated(1); ok("closing quits, the same as in Advanced", win.saved.close_action === "quit" && find("closeaction").currentIndex === 1); find("easyclose").activated(0)
            find("easylogin").activated(1); ok("starts with the computer", win.saved.start_at_login === true && find("easylogin").currentIndex === 1); find("easylogin").activated(0); ok("and not", win.saved.start_at_login === false)
            click(find("easyreport")); ok("a report can be made", st.shown(find("easyreportbox")) && find("easyreportbox").report.indexOf("Lantern Audio") === 0)
            click(find("easysettings:more")); ok("the rest is in Advanced", !win.simple && win.page === 6); win.showView(false)
            // Two keys being set one after the other: ours stay let go.
            const picks = ["louder", "quieter"].map((k) => find("keycatch:" + k)).filter((k) => k).map((k) => k.parent); let held = true
            ok("two keys can be set here", picks.length === 2, picks.length)
            for (const k of picks) { k.how = "own"; k.listen = (on) => held = on }
            if (picks.length === 2) { picks[0].begin(); picks[1].begin(); ok("only the last one waits, and used keys do nothing", !picks[0].catching && picks[1].catching && !held, held); picks[1].end(); ok("and then they work again", held) }
            for (const k of picks) k.how = "off"
            ok("a PC in another home says which switch", find("easypcspage").says({ saved: true, state: "away", way: "both", inAnotherHome: true }).indexOf("another home") > 0)
            click(find("easytour"))
        })
        wait()
        // ---- The look around ---------------------------------------------
        s(() => {
            const tour = find("tour"), seen = []
            ok("the tour opens in Simple", st.shown(tour) && tour.simple && win.easyPage === 0)
            while (!find("tour:next").last) { find("tour:next").clicked(); seen.push(win.easyPage) }
            ok("and stays there", JSON.stringify(seen) === "[0,1,2,0]" && win.simple, JSON.stringify(seen))
        })
        st.shot("easy-tour")
        s(() => { find("tour:next").clicked(); ok("the tour ends", !st.shown(find("tour"))); win.easyPage = 2 })
        // ---- Other PCs: the pretend one, then two real copies ------------
        wait()
        s(() => {
            const p = find("easypcspage")
            click(find("easypc:play")); ok("its sound can be switched off", p.demoPc.way === "send" && !st.shown(find("easypc:volume"))); click(find("easypc:send")); ok("both off", p.demoPc.way === "off"); click(find("easypc:send")); click(find("easypc:play")); ok("and on", p.demoPc.way === "both")
            click(find("easyvideo:watch")); ok("pretend video is watched", p.demoPc.video.watching && st.shown(find("easyvideo:unwatch"))); click(find("easyvideo:unwatch"))
            click(find("easyvideo:window")); ok("a window to show is picked first", st.shown(find("easyvideo:thing")) && p.demoPc.video.out === ""); click(find("easyvideo:start")); ok("and shown", st.shown(find("easyvideo:stop"))); click(find("easyvideo:stop")); ok("until Stop", st.shown(find("easyvideo:screen")))
            ok("nothing real started", !LinkHub.live_running)
            win.setDemo(false)
        })
        wait()
        s(() => {
            ok("it starts switched off, and says how", !LinkHub.live_running && st.shown(find("easypcs:how")) && !find("easypcs:on").checked)
            click(find("easypcs:turnon")); ok("one press starts it", LinkHub.live_running, LinkHub.live_error)
            ok("a pretend second PC starts", LinkHub.live_test_partner(true))
        })
        const other = "easypc:Streaming PC (pretend)"
        st.waitFor("Simple: the other PC is found", () => { LinkHub.live_refresh(); return st.shown(find(other)) && st.shown(find("easypc:link")) }, () => LinkHub.live_json)
        s(() => { code = LinkHub.live_test_partner_asks() })
        st.waitFor("Simple: its code is asked for", () => { LinkHub.live_refresh(); return st.shown(find("easypc:typed")) }, () => LinkHub.live_json)
        s(() => { find("easypc:typed").text = code === "314159" ? "271828" : "314159"; click(find("easypc:go")) })
        st.waitFor("Simple: a wrong code says so, with a new one a press away", () => { LinkHub.live_refresh(); return st.shown(find("easypcs:newcode")) }, () => LinkHub.live_json)
        s(() => { code = LinkHub.live_test_partner_asks() })
        st.waitFor("Simple: the next code is asked for", () => { LinkHub.live_refresh(); return st.shown(find("easypc:typed")) }, () => LinkHub.live_json)
        s(() => { find("easypc:typed").forceActiveFocus(); find("easypc:typed").text = code; LinkHub.live_refresh(); ok("a typed code stays while the list refreshes", find("easypc:typed").text === code); d.key(Qt.Key_Return) })
        st.waitFor("Simple: they're linked", () => { LinkHub.live_refresh(); return find("easypc:says") !== null && find("easypc:says").text === "Connected" }, () => LinkHub.live_json)
        s(() => {
            const pc = () => JSON.parse(LinkHub.live_json).pcs[0]
            ok("it starts with sending", find("easypc:send").checked && !find("easypc:play").checked && pc().way === "send", pc().way)
            click(find("easypc:play")); LinkHub.live_refresh(); ok("Play its sound here", pc().way === "both" && pc().hear === true, LinkHub.live_json)
            find("easypc:volume").forceActiveFocus(); const v = pc().level; d.key(Qt.Key_Left); LinkHub.live_refresh(); ok("its own volume", near(pc().level, v - 0.02, 1e-3), pc().level)
            find("easypc:mix").activated(1); LinkHub.live_refresh(); ok("what it gets", pc().mix === "you", pc().mix)
            LinkHub.live_set_hear(pc().id, false, 1); LinkHub.live_refresh(); ok("only for OBS, picked in Advanced, is said", !find("easypc:play").checked && st.shown(find("easypc:nohere")))
            click(find("easypc:play")); LinkHub.live_refresh(); ok("and one press plays it here", pc().hear === true && pc().way === "both")
            LinkHub.live_mute("send", "mute"); ok("a mute is said", st.shown(find("easypcs:muted"))); click(find("easypcs:unmute")); ok("and taken away", !LinkHub.live_send_muted && !st.shown(find("easypcs:muted")))
        })
        st.shot("easy-linked")
        // Video, both ways.
        st.waitFor("Simple: it can be shown something", () => { LinkHub.live_refresh(); return st.shown(find("easyvideo:screen")) }, () => LinkHub.live_json)
        s(() => { ok("nothing is shown yet", !st.shown(find("easyvideo:showing")) && !st.shown(find("showing"))); find("easyvideo:screen").forceActiveFocus(); d.key(Qt.Key_Space) })
        st.waitFor("Simple: what can be shown is listed", () => st.shown(find("easyvideo:thing")) && find("easyvideo:start").enabled && find("easyvideo:never").activeFocus, () => LinkHub.live_video_things())
        st.shot("easy-video-setup")
        s(() => { find("easyvideo:start").forceActiveFocus(); d.key(Qt.Key_Space); ok("Start showing starts it", pc().video.out !== "" && !st.shown(find("easyvideo:setup")), LinkHub.live_json) })
        st.waitFor("Simple: it waits for Watch there", () => { LinkHub.live_refresh(); return pc().video.out === "waiting" && find("easyvideo:state").text.indexOf("press Watch") > 0 && find("easyvideo:stop").activeFocus }, () => find("easyvideo:state").text)
        s(() => { ok("the bar on every page says it", st.shown(find("showing"))); win.easyPage = 0; ok("here too", st.shown(find("showing"))); win.easyPage = 2; LinkHub.live_test_partner_watch(true) })
        st.waitFor("Simple: pictures go there", () => { LinkHub.live_refresh(); return pc().video.out === "on" && find("easyvideo:state").text === "They can see your screen" }, () => LinkHub.live_json, 100)
        st.shot("easy-video-on")
        s(() => { click(find("easyvideo:stop")); LinkHub.live_refresh(); ok("Stop showing ends it", pc().video.out === "" && !st.shown(find("showing")), LinkHub.live_json); ok("the other PC shows its window", LinkHub.live_test_partner_video("window") === "") })
        st.waitFor("Simple: that is said here", () => { LinkHub.live_refresh(); return st.shown(find("easyvideo:watch")) && find("easyvideo:offer").text === "It's showing a window" }, () => LinkHub.live_json)
        s(() => click(find("easyvideo:watch")))
        st.waitFor("Simple: Watch opens a window with the picture", () => { LinkHub.live_refresh(); const w = st.videoWindow(); return w !== null && w.pictureW > 0 && st.shown(find("easyvideo:unwatch")) }, () => LinkHub.live_json, 100)
        s(() => { click(find("easyvideo:unwatch")); LinkHub.live_test_partner_video("") })
        st.waitFor("Simple: and it ends", () => { LinkHub.live_refresh(); return st.videoWindow() === null && !st.shown(find("easyvideo:offer")) }, () => LinkHub.live_json)
        // Files, both ways.
        st.waitFor("Simple: files can be sent, or dropped on its card", () => { const a = st.findIn(find(other), "easyfiles:droparea"); return st.shown(find("easyfiles:send")) && a !== null && a.enabled && a.width === find(other).width },
            () => st.shown(find("easyfiles:send")) + " " + st.findIn(find(other), "easyfiles:droparea") + " " + LinkHub.live_json)
        s(() => { ok("a file comes", LinkHub.live_test_partner_sends("Holiday plans.txt") === "") })
        st.waitFor("Simple: files from it are asked about", () => { LinkHub.live_refresh(); return st.shown(find("easyfiles:in:yes")) && st.shown(find("easyfiles:in:elsewhere")) && st.shown(find("easyfiles:where")) }, () => LinkHub.live_json)
        st.shot("easy-files-ask")
        s(() => { ok("a waiting file marks Other PCs", st.shown(find("easynav:waits")) && win.trayWaiting && win.trayTip === win.waitingText && !st.shown(find("waiting"))); win.easyPage = 0 })
        wait()
        s(() => ok("every other page says it", st.shown(find("waiting")) && find("waiting:text").text.indexOf("Holiday plans.txt") > 0, find("waiting:text").text))
        st.shot("easy-files-waiting")
        s(() => { win.showView(true); win.page = 3 })
        wait()
        s(() => { ok("Advanced too", st.shown(find("waiting")) && st.shown(find("nav:waits"))); find("waiting:open").clicked(); ok("Answer goes there", win.page === 7); win.showView(false); win.easyPage = 3 })
        wait()
        s(() => { find("waiting:open").clicked(); ok("in Simple too", win.easyPage === 2) })
        st.pause(500)
        s(() => { find("easyfiles:in:yes").forceActiveFocus(); d.key(Qt.Key_Space) })
        st.waitFor("Simple: Save saves them", () => { LinkHub.live_refresh(); return pc().files.into && pc().files.into.state === "done" && find("easyfiles:in:yes").text === "Show in folder" }, () => LinkHub.live_json)
        s(() => { const way = () => pc().way, was = way(); click(find("easypc:send")); ok("a quick second click after Save does nothing", way() === was && st.shown(st.findIn(find(other), "easyfiles:settling:in"))) })
        st.pause(1000)
        s(() => { click(find("easyfiles:in:no")); LinkHub.live_refresh(); ok("OK puts it away", !st.shown(find("easyfiles:in:title")), LinkHub.live_json); ok("a file goes there", LinkHub.live_files_send(pc().id, JSON.stringify([LinkHub.live_test_file()])) === "") })
        st.waitFor("Simple: it waits for Save there", () => { LinkHub.live_refresh(); return st.shown(find("easyfiles:out:title")) && !st.shown(find("easyfiles:send")) }, () => LinkHub.live_json)
        st.shot("easy-files-out")
        st.pause(1000)
        s(() => { click(find("easypc:unlink")); ok("unlinking asks first", st.shown(find("easypc:unlink:yes")) && JSON.parse(LinkHub.live_json).pcs[0].saved === true) })
        wait()
        s(() => { click(find("easypc:unlink:yes")); LinkHub.live_refresh(); ok("and then unlinks", JSON.parse(LinkHub.live_json).pcs.every((p) => !p.saved), LinkHub.live_json); LinkHub.live_test_partner(false); click(find("easypcs:on")); ok("Link goes off", !LinkHub.live_running); win.easyPage = 0 })
        // ---- A mic the computer keeps locked -----------------------------
        s(() => { lockedMic = DeviceHub.sim_plug("mic:noperm"); DeviceHub.refresh(); win.easyPage = 1 })
        st.waitFor("Simple: a locked mic says why, with the button that allows it", () => st.shown(find("mymic:trouble")) && st.shown(find("mymic:access")) && !st.shown(find("mymic:none")), () => JSON.stringify(win.devices))
        st.shot("easy-locked-mic")
        s(() => { win.easyPage = 0; ok("the Sound page points there", st.shown(find("easymic:trouble"))); DeviceHub.sim_unplug(lockedMic) })
        // ---- How everything sounds ---------------------------------------
        s(() => {
            const d = find("easy:sound")
            ok("how it sounds starts as Normal, with nothing else to set", d.displayText === "Normal" && !st.shown(find("easy:soundmuch")) && !st.shown(find("easy:soundon")))
            click(d); ok("its list opens", d.popup.visible); d.popup.close()
            d.currentIndex = 1; d.activated(1)
        })
        wait()
        s(() => {
            ok("More bass is picked, on, with how much", SoundHub.hear_sound === "bass" && SoundHub.hear_on && st.shown(find("easy:soundmuch")) && find("easy:sound").displayText === "More bass")
            const m = find("easy:soundmuch"); drag(m, m.width * 0.6, m.height / 2, m.width - 2, m.height / 2)
            ok("how much of it follows the slider", SoundHub.hear_strength > 0.95, SoundHub.hear_strength)
            click(find("easy:soundon")); ok("switched off to compare, and the choice stays", !SoundHub.hear_on && SoundHub.hear_sound === "bass" && st.shown(find("easy:soundmuch")))
            click(find("easy:soundon")); ok("and on again", SoundHub.hear_on && find("easy:soundon").checked)
            ok("no word of a second EQ on other headphones", !st.shown(find("easy:onlythis")))
            MixState.pretendBeacnOut = true
        })
        wait()
        st.shot("easy-how-it-sounds")
        s(() => {
            const own = MixState.deviceEq
            ok("in the Beacn's own socket, its EQ is said when it's on", st.shown(find("easy:onlythis")) === own, own)
            if (own) { click(find("easy:onlythis")); ok("one press leaves only this one", !MixState.deviceEq && !st.shown(find("easy:onlythis"))); DeviceHub.undo_eq("headphones"); ok("and it can be undone", MixState.deviceEq) }
            MixState.pretendBeacnOut = false
            win.saved.advanced = true; win.page = 4
        })
        wait()
        s(() => {
            ok("the same choice in Advanced", find("hear:sound").displayText === "More bass" && st.shown(find("hear:strength")) && find("hear:on").checked)
            find("hear:sound").activated(2); ok("picked there, it is the same one", SoundHub.hear_sound === "voices")
            win.saved.advanced = false; win.easyPage = 0; MixState.pickSound(0)
            ok("back to Normal", SoundHub.hear_sound === "normal" && !st.shown(find("easy:soundmuch"))); SoundHub.set_hear("normal", 0.6, true)
        })
        // ---- The first start, on the pretend sound system ----------------
        st.waitFor("Simple: the channels are off, and the page says so", () => SoundHub.state === "off" && st.shown(find("easy:off")) && !st.shown(find("easy:test")), () => SoundHub.state)
        s(() => { had = SoundHub.default_output(); win.saved.text_size = "largest"; win.width = 900; win.height = 560; find("soundoffer").testing = true })
        wait()
        s(() => { const c = find("soundoffer:card"); ok("the first question fits the smallest window in the largest words", c.y >= 0 && c.y + c.height <= c.parent.height, c.y + " " + c.height + " " + c.parent.height); win.saved.text_size = "normal"; win.width = 1464; win.height = 840 })
        wait()
        st.shot("easy-first-start")
        s(() => { ok("the question comes first", st.shown(find("soundoffer:yes")) && !SoundHub.enabled); find("soundoffer:yes").clicked() })
        st.waitFor("Simple: yes sets it all up", () => SoundHub.state === "on" && st.shown(find("soundoffer:heard")), () => SoundHub.state)
        s(() => { find("soundoffer:heard").clicked(); 
            // (A fresh start; here the levels have been moved by now.)
            const kept = JSON.stringify(MixState.snapshot()), ones = JSON.stringify(Array(9).fill(1)); SoundHub.start_levels(ones, ones)
            ok("others hear every channel at its full level from the start", [0, 1, 2, 3, 4, 5, 6, 7, 8].every((i) => MixState.chans.get(i).stream === 1 && MixState.chans.get(i).you === 1), MixState.chans.get(6).stream); MixState.load(kept)
            ok("the lanterns are lit", !st.shown(find("soundoffer")) && !st.shown(find("easy:off")) && st.shown(find("easy:test")))
            ok("no update waits", !st.shown(find("easy:updated"))); SoundHub.update_pending = true; ok("after an update, the restart is offered here", st.shown(find("easy:updaterestart"))); SoundHub.update_pending = false; win.easyPage = 3 })
        wait()
        s(() => { ok("Settings says so too", find("easysound:on").checked && find("easysound:out").checked && st.shown(find("easyputback")))
            { const b = find("easysound:sort"), was = SoundHub.sort_apps; click(b); ok("sorting new apps is a switch here", st.shown(b) && SoundHub.sort_apps !== was && b.checked !== was); click(b); ok("and back", SoundHub.sort_apps === was) }
            // A mute made on a Mix goes to the mic itself when the channels go.
            win.setDemo(true); win.pretendGear = false; MixState.pressMute(1, 1); ok("muted in Lantern only", win.micOff && !win.trayMicOff, find("easymic:says").text); click(find("easyputback")) })
        st.waitFor("Simple: one press puts the sound back", () => SoundHub.state === "off" && !SoundHub.enabled && SoundHub.default_output() === had, () => SoundHub.state + " " + SoundHub.default_output())
        // The mixer's mutes reach nobody while the channels are off.
        s(() => {
            win.easyPage = 0; ok("the mute outlives the channels, and is said", win.trayMicOff && win.micStillMuted && st.shown(find("stillmuted:on")), find("easymic:says").text)
            click(find("stillmuted:on")); ok("and one press ends it", !win.trayMicMuted && !MixState.mutedIn(1, "stream")); win.pretendGear = Qt.binding(() => win.saved.demo && DeviceHub.real_mic_mute < 0); win.setDemo(false)
            const demo = win.saved.demo; win.saved.demo = false; MixState.setQuiet(1, 0, true)
            ok("with the channels off, a mute in the mixer isn't called muted", !win.trayMicMuted && find("easymic:says").text.indexOf("Muted") < 0, find("easymic:says").text)
            MixState.setQuiet(1, 0, false); win.saved.demo = demo
        })
        // ---- The mic's level only counts on the pages that show it --------
        s(() => { win.easyPage = 0; ok("meters on Sound", win.metersHere); win.easyPage = 1; ok("meters on My mic", win.metersHere); win.easyPage = 3; ok("none on Settings", !win.metersHere) })
        // ---- Closing with a muted mic, and the next start -----------------
        const ask = () => win.closingAsk, inAsk = (n) => st.findIn(ask().contentItem, n); let ended = 0, wasDemo = true
        s(() => {
            wasDemo = win.saved.demo; win.setDemo(true); win.easyPage = 0; win.ending = () => ended++; win.trayTestMode = 1
        })
        wait()
        s(() => {
            ok("a pretend mic is on", win.trayMicThere && !win.trayMicMuted); win.trayMuteMic()
            ok("pretend gear never asks", win.trayMicMuted && !win.micOff && !win.micAsks() && !ask().visible)
            win.pretendGear = false; ok("still muted from before is said", win.micStillMuted && st.shown(find("stillmuted:on")) && find("stillmuted:text").text.indexOf("Nobody") > 0)
        })
        st.shot("easy-still-muted")
        s(() => {
            const area = find("area"), bar = find("stillmuted"); ok("above the page, not over it", area.y >= bar.y + bar.height && bar.height > 30, area.y)
            win.easyPage = 1; ok("only on Simple's first page", !st.shown(bar)); win.showView(true); ok("and on every page of Advanced", st.shown(bar)); win.page = 6; ok("Settings too", st.shown(bar)); win.showView(false); win.easyPage = 0
            click(find("stillmuted:on")); ok("one press turns it on", !win.micOff && !win.trayMicMuted && !st.shown(bar))
        })
        st.pause(1700)
        s(() => {
            ok("not muted, it doesn't ask", !win.micAsks()); win.trayMuteMic(); ok("whoever mutes it now isn't told", win.micOff && !win.micStillMuted)
            win.saved.close_action = "quit"; win.close()
            ok("the X asks first", win.visible && ask().visible && ask().step === "ask" && ended === 0 && !win.quitting)
        })
        wait()
        st.shot("easy-close-muted", true)
        s(() => { ok("its first button has the keyboard", inAsk("micclose:on").activeFocus); d.key(Qt.Key_Escape); ok("Escape stays open and changes nothing", !ask().visible && win.micOff && ended === 0); win.saved.close_action = "tray"; win.close(); ok("into the tray it doesn't ask", win.hiddenToTray && !ask().visible) })
        wait()
        s(() => { win.quitApp(); ok("the tray's Quit brings the window up and asks", win.visible && !win.hiddenToTray && ask().visible && ended === 0); ask().isOn = () => false; ask().patience = 600; inAsk("micclose:on").clicked(); ok("it waits for the mic", ask().step === "turning" && ended === 0) })
        st.waitFor("Simple: a mic that doesn't turn on is said", () => ask().step === "failed" && ended === 0, () => ask().step)
        s(() => { inAsk("micclose:no").clicked(); ok("and Lantern stays", !ask().visible && ended === 0 && !win.quitting)
            // The button on a Mix mutes it in the mixer.
            win.micOnAgain(); MixState.pressMute(1, 1); ok("muted with a Mix's button counts too", win.micOff, find("easymic:says").text); win.quitApp(); ok("and it asks", ask().visible && ask().step === "ask")
            let looks = 0; ask().isOn = () => { looks++; return looks > 2 && !win.micOff && SoundHub.mic_open_now() }; ask().patience = 6000; inAsk("micclose:on").clicked() })
        st.waitFor("Simple: once the mic is on, it closes", () => ended === 1 && win.quitting && !win.micOff, () => ended + " " + ask().step + " " + SoundHub.mic_open_now())
        s(() => {
            win.quitting = false; win.micAnswered = false; win.trayMuteMic(); win.quitApp(); inAsk("micclose:muted").clicked()
            ok("or it closes and stays muted", ended === 2 && win.quitting && win.micOff)
            win.quitting = false; win.micAnswered = false; win.trayMuteMic(); ok("and on again", !win.micOff)
            win.ending = () => Qt.exit(0); win.pretendGear = Qt.binding(() => win.saved.demo && DeviceHub.real_mic_mute < 0); win.setDemo(wasDemo); win.trayTestMode = -1
        })
    }

    function fixes(kind) {
        const mc = find("easymicpage"), V = (k) => DeviceHub.value(k), now = () => JSON.stringify(DeviceHub.settings_json())
        ok(kind + " ready", mc.ready, DeviceHub.current_id)
        for (let i = 0; i < mc.fixes.length; i++) {
            const f = mc.fixes[i], all = now(), n = kind + ", " + f.code + ": "
            click(find("fix:" + f.code)); ok(n + "picking it changes nothing", mc.current === i && mc.possible && now() === all)
            const to = mc.at > 0.5 ? 0.25 : 0.75; mc.move(to); ok(n + "the slider moves it", near(mc.at, to, 0.03) && mc.dirty, mc.at)
            if (f.on !== "") { mc.move(f.offAt); ok(n + "off at its end", V(mc.real(f.on)) === 0 && mc.at === f.offAt, mc.at); mc.move(0.5); ok(n + "on again", V(mc.real(f.on)) === 1) }
            find("fix:slider").forceActiveFocus(); const p = mc.at; d.key(Qt.Key_Right); ok(n + "one key moves it", mc.at > p, p + " " + mc.at)
            mc.undo(); for (let z = 0; z < 80; z++) DeviceHub.step_ramp()
            ok(n + "Undo puts it all back", !mc.dirty && now() === all)
        }
        { const v = find("fix:volume"), was = MixState.micOut, had = MicTest.takes; ok(kind + ": with no recording there's one slider", had > 0 || !st.shown(v)); MicTest.takes = 1; ok(kind + ": the mic's volume for others is here", st.shown(v) && Math.abs(v.value - was) < 1e-6); v.moved(0.5); ok(kind + ": and it is the Mixer's", Math.abs(MixState.chans.get(1).stream - 0.5) < 1e-6); v.moved(was); MicTest.takes = had }
        mc.start(1); mc.move(0.4); click(find("fix:keep")); ok(kind + ": Keep it", mc.kept.keyboard === true && !mc.dirty)
    }
}

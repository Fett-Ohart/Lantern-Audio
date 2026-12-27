// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The Simple view's colours, sizes and drawings, one set for each style in
// Theme.qml. Simple has flat surfaces and words in ordinary letters in every
// style, so it keeps its own colours beside Theme.c.
pragma Singleton
import QtQuick

QtObject {
    id: look
    readonly property var styles: ({
        lantern: { bg: "#141b26", side: "#0f151e", panel: "#1d2735", up: "#2a384c", line: "#3a4a61", text: "#f1f4f8", dim: "#afbbcb", accent: "#ffcb57", onAccent: "#1f1703", stream: "#8fb8ff", onStream: "#0b1730", bad: "#ff9a8b", well: "#0c1119", cap: "#ffffff" },
        midnight: { bg: "#0f1430", side: "#0a0d22", panel: "#1a2146", up: "#283160", line: "#3d4880", text: "#eef0ff", dim: "#b0b6de", accent: "#4fe0ff", onAccent: "#04212a", stream: "#ff8fdc", onStream: "#33071f", bad: "#ff9a8b", well: "#080b1c", cap: "#ffffff" },
        ember: { bg: "#1a1211", side: "#130d0c", panel: "#281b18", up: "#3a2822", line: "#543b32", text: "#f8ede6", dim: "#cdb3a6", accent: "#ff9d61", onAccent: "#241003", stream: "#83cdc4", onStream: "#062420", bad: "#ff8f8f", well: "#0f0908", cap: "#fff3ea" },
        daylight: { bg: "#e4eaf2", side: "#d8e0eb", panel: "#fbfcfe", up: "#e9eef6", line: "#bcc8d8", text: "#172233", dim: "#4b596d", accent: "#1f56c4", onAccent: "#ffffff", stream: "#0a6f6a", onStream: "#ffffff", bad: "#b3261e", well: "#cfd8e5", cap: "#ffffff" },
        console: { bg: "#17191b", side: "#101213", panel: "#26292c", up: "#363a3e", line: "#4c5257", text: "#f0f1ee", dim: "#b9bdb8", accent: "#8be36b", onAccent: "#0c1c06", stream: "#7cc8ee", onStream: "#04202e", bad: "#ff9a90", well: "#0b0c0d", cap: "#e9e7e1" }
    })
    // Which one: the style picked in Settings (EasyRail.qml passes it on, as
    // this file can't use the other singletons without a circle).
    property string name: "lantern"
    readonly property var c: styles[name] || styles.lantern
    // How large the words are: 1 is normal. Everything in Simple grows along.
    property real size: 1
    function px(n) { return Math.round(n * size) }
    // Our own line drawings, on a 24 by 24 grid.
    readonly property var paths: ({
        "lantern": "M8.5 5a3.5 3 0 0 1 7 0M7.5 6h9M8 6.500L6.500 19h11L16 6.500M6 20.500h12",
        "flame": "M12 10c2.2 2.7 2.2 4.8 0 6.5-2.2-1.700-2.2-3.8 0-6.500z",
        "sound": "M4 9v6h4l5 4V5L8 9H4zM17 9c1.5 1.8 1.5 4.2 0 6M19.5 6.5c3 3.3 3 7.7 0 11",
        "mic": "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21",
        "ear": "M4 15v-3a8 8 0 0 1 16 0v3M4 14h3v6H5a1 1 0 0 1-1-1zM20 14h-3v6h2a1 1 0 0 0 1-1z",
        "stream": "M3 5h18v11H3zM8 20h8M10.5 8l4 2.5-4 2.5z",
        "rec": "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z",
        "pcs": "M2.5 5h11v8h-11zM6 17h4M8 13v4M16 9h5.5v10H16zM18 16h1.5",
        "gear": "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1",
        "plus": "M12 5v14M5 12h14",
        "grip": "M8.5 6h1M14.5 6h1M8.5 12h1M14.5 12h1M8.5 18h1M14.5 18h1",
        "dots": "M4.500 12h1M11.500 12h1M18.500 12h1",
        "down": "M6 9.5l6 6 6-6",
        "mute": "M4 9v6h4l5 4V5L8 9H4zM17 9.5l5 5M22 9.5l-5 5",
        "play": "M8 5l11 7-11 7z",
        "check": "M5 12.5l4.5 4.5L19 7.5",
        "x": "M6 6l12 12M18 6L6 18",
        "chat": "M4 5h16v11H11l-5 4v-4H4z",
        "mixer": "M6 4v7M6 15v5M12 4v3M12 11v9M18 4v9M18 17v3M4 13h4M10 9h4M16 15h4",
        "route": "M4 6h5c5 0 5 12 10 12h1M17 15l3 3-3 3M4 18h4c1.500 0 2.500-1 3.300-2.400M13 8.500C14 7 15 6 17 6h3",
        "usb": "M9 3h6v5H9zM7 8h10v8a5 5 0 0 1-10 0z",
        "strip": "M4 5h16v14H4zM9 5v14M12.500 9h4M12.500 13h4",
        "flask": "M9.500 3h5M10.500 3v6L5 18.500A1.700 1.700 0 0 0 6.500 21h11a1.700 1.700 0 0 0 1.500-2.500L13.500 9V3M8 15h8"
    })

    // On a page that scrolls, the wheel scrolls it, so nothing gets louder or
    // quieter on the way down. Once you've used a slider, the wheel moves that
    // one while you point at it. Where nothing scrolls, it always does.
    function wheelIsFor(slider) {
        if (slider.activeFocus) return true
        for (let p = slider.parent; p; p = p.parent)
            if (p.flickableDirection !== undefined && p.interactive && p.contentHeight > p.height + 1) return false
        return true
    }
}

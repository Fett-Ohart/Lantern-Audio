#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
"""End-to-end check of the tray icon, the way KDE Plasma sees it.

Plasma (and most Linux desktops with a tray) shows tray icons through the
StatusNotifierItem protocol on D-Bus. This script stands in for Plasma's tray:
it registers as the tray host on a private D-Bus session, starts Lantern
Audio, and then checks, over the same protocol Plasma uses, that:

  1. the app puts an icon in the tray, with a title and a picture;
  2. clicking the icon hides the window and clicking again shows it;
  3. the tray menu has Show/Hide, Demo mode and Quit;
  4. opening Lantern Audio a second time brings up the running copy's
     window instead of starting another copy;
  5. the Demo mode entry ticks and unticks;
  6. if the tray asks the app to show its menu itself (Plasma does this when
     it can't read the menu), the app shows its window instead of popping up
     a menu, which fails on Wayland ("Failed to create grabbing popup");
  7. if the tray restarts (Plasma restarting), the icon comes back;
  8. Quit in the tray menu really quits.

It runs twice: once with the app's own tray icon (cpp/tray.cpp, used on
desktops with a tray service, KDE included) and once with Qt's tray, the
fallback for other desktops.

Run it with:  dbus-run-session -- xvfb-run -a python3 tests/tray_check.py PATH_TO_BINARY
(`cargo test` does this for you when those tools and the python3 dbus-next
package are installed, and skips it otherwise.)

Prints "TRAY ok ..." / "TRAY FAIL ..." lines and exits non-zero on failure.
"""
import asyncio
import os
import subprocess
import sys
import tempfile

from dbus_next import BusType, PropertyAccess, Variant
from dbus_next.aio import MessageBus
from dbus_next.service import ServiceInterface, dbus_property, method, signal

failures = 0


PREFIX = ""


def check(name, ok, detail=""):
    global failures
    name = PREFIX + name
    if ok:
        print(f"TRAY ok   {name}", flush=True)
    else:
        failures += 1
        print(f"TRAY FAIL {name}" + (f"  ({detail})" if detail else ""), flush=True)
    return ok


class Watcher(ServiceInterface):
    """The tray host's side of the protocol: apps register their icons here."""

    def __init__(self):
        super().__init__("org.kde.StatusNotifierWatcher")
        self.items = []
        self.registered = asyncio.Event()

    @method()
    def RegisterStatusNotifierItem(self, service: "s"):
        self.items.append(service)
        self.StatusNotifierItemRegistered(service)
        self.registered.set()

    @method()
    def RegisterStatusNotifierHost(self, service: "s"):
        pass

    @dbus_property(access=PropertyAccess.READ)
    def RegisteredStatusNotifierItems(self) -> "as":
        return self.items

    @dbus_property(access=PropertyAccess.READ)
    def IsStatusNotifierHostRegistered(self) -> "b":
        return True

    @dbus_property(access=PropertyAccess.READ)
    def ProtocolVersion(self) -> "i":
        return 0

    @signal()
    def StatusNotifierItemRegistered(self, service) -> "s":
        return service

    @signal()
    def StatusNotifierItemUnregistered(self, service) -> "s":
        return service

    @signal()
    def StatusNotifierHostRegistered(self):
        pass


def labels(layout):
    """Menu entries as {label: id} from a dbusmenu GetLayout reply."""
    out = {}
    _id, _props, children = layout
    for child in children:
        cid, props, _ = child.value
        if "label" in props:
            out[props["label"].value.replace("&", "")] = cid
    return out


async def wait_for(cond, seconds=5.0):
    for _ in range(int(seconds / 0.1)):
        r = await cond()
        if r:
            return r
        await asyncio.sleep(0.1)
    return await cond()


async def main(binary, own):
    bus = await MessageBus(bus_type=BusType.SESSION).connect()
    watcher = Watcher()
    bus.export("/StatusNotifierWatcher", watcher)
    await bus.request_name("org.kde.StatusNotifierWatcher")
    try:
        await run(bus, watcher, binary, own)
    finally:
        bus.disconnect()


async def run(bus, watcher, binary, own):

    home = tempfile.mkdtemp(prefix="lantern-tray-")
    env = dict(os.environ)
    env.update({
        "XDG_CONFIG_HOME": home,
        "LANTERN_INSTANCE_SOCKET": os.path.join(home, "instance.sock"),
        "LANTERN_NO_SCAN": "1",
        "QT_QPA_PLATFORM": "xcb",
    })
    if not own:
        env["LANTERN_QT_TRAY"] = "1"
    app = subprocess.Popen([binary, "demo"], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        try:
            await asyncio.wait_for(watcher.registered.wait(), 20)
        except asyncio.TimeoutError:
            check("app puts an icon in the tray", False, "it never registered")
            return
        service = watcher.items[0]
        check("app puts an icon in the tray", True)

        node = await bus.introspect(service, "/StatusNotifierItem")
        item = bus.get_proxy_object(service, "/StatusNotifierItem", node).get_interface("org.kde.StatusNotifierItem")
        title = await item.get_title()
        check("tray icon is titled Lantern Audio", title == "Lantern Audio", title)
        pixmaps = await item.get_icon_pixmap()
        check("tray icon has a picture", len(pixmaps) > 0 and pixmaps[0][0] > 0, f"{len(pixmaps)} sizes")
        tip = await item.get_tool_tip()
        check("tray icon has a tooltip", "Lantern Audio" in str(tip), str(tip))
        item_id = await item.get_id()
        if own:
            check("it's the app's own tray icon", item_id == "lantern-audio", item_id)
            check("the desktop draws the menu (not the app)", not await item.get_item_is_menu())

        menu_path = await item.get_menu()
        mnode = await bus.introspect(service, menu_path)
        menu = bus.get_proxy_object(service, menu_path, mnode).get_interface("com.canonical.dbusmenu")

        async def entries():
            _rev, layout = await menu.call_get_layout(0, -1, [])
            return labels(layout)

        first = await entries()
        check("tray menu has Hide, Demo mode and Quit",
              {"Hide Lantern Audio", "Demo mode", "Quit Lantern Audio"} <= set(first), str(list(first)))

        await item.call_activate(0, 0)
        got = await wait_for(lambda: _has(entries, "Show Lantern Audio"))
        check("clicking the tray icon hides the window", got, str(list((await entries()))))
        await item.call_activate(0, 0)
        got = await wait_for(lambda: _has(entries, "Hide Lantern Audio"))
        check("clicking it again shows the window", got)

        # Hide it again, then open the app a second time.
        await item.call_activate(0, 0)
        await wait_for(lambda: _has(entries, "Show Lantern Audio"))
        second = subprocess.run([binary], env=env, capture_output=True, text=True, timeout=20)
        check("opening the app again doesn't start a second copy",
              second.returncode == 0 and "already running" in second.stdout, second.stdout + second.stderr)
        got = await wait_for(lambda: _has(entries, "Hide Lantern Audio"))
        check("...it brings up the running copy's window instead", got)
        check("only one icon in the tray", len(watcher.items) == 1, str(watcher.items))

        async def demo_state():
            _rev, layout = await menu.call_get_layout(0, -1, [])
            for child in layout[2]:
                cid, props, _ = child.value
                if props.get("label") and props["label"].value == "Demo mode":
                    return props["toggle-state"].value if "toggle-state" in props else None
            return None

        mic = await entries()
        check("the tray menu can mute the mic", "Mute my mic" in mic, str(mic))
        plain = await item.get_icon_pixmap()
        await menu.call_event(mic.get("Mute my mic", 0), "clicked", Variant("i", 0), 0)
        async def muted():
            return "Unmute my mic" in await entries() and await item.get_icon_pixmap() != plain
        check("muted: the menu and the icon say so", await wait_for(muted))
        await menu.call_event(mic.get("Mute my mic", 0), "clicked", Variant("i", 0), 0)
        async def heard():
            return "Mute my mic" in await entries() and await item.get_icon_pixmap() == plain
        check("and back", await wait_for(heard))
        demo_id = (await entries())["Demo mode"]
        before = await demo_state()
        await menu.call_event(demo_id, "clicked", Variant("i", 0), 0)
        after = await wait_for(lambda: _changed(demo_state, before))
        check("Demo mode in the tray menu ticks and unticks", before == 1 and after == 0, f"{before} -> {after}")
        await menu.call_event(demo_id, "clicked", Variant("i", 0), 0)
        await wait_for(lambda: _changed(demo_state, 0))

        if own:
            # Plasma's fallback when it can't read the menu over D-Bus.
            await item.call_activate(0, 0)
            await wait_for(lambda: _has(entries, "Show Lantern Audio"))
            await item.call_context_menu(10, 10)
            got = await wait_for(lambda: _has(entries, "Hide Lantern Audio"))
            check("if the tray asks the app for its menu, the window comes up instead", got)

            # Plasma restarting: the tray service goes away and comes back.
            before_count = len(watcher.items)
            await bus.release_name("org.kde.StatusNotifierWatcher")
            await asyncio.sleep(0.5)
            watcher.registered.clear()
            await bus.request_name("org.kde.StatusNotifierWatcher")
            try:
                await asyncio.wait_for(watcher.registered.wait(), 10)
                check("the icon comes back when the tray restarts", len(watcher.items) == before_count + 1)
            except asyncio.TimeoutError:
                check("the icon comes back when the tray restarts", False, "it never registered again")
            watcher.items[:] = watcher.items[:1]

        quit_id = (await entries())["Quit Lantern Audio"]
        await menu.call_event(quit_id, "clicked", Variant("i", 0), 0)
        try:
            code = app.wait(timeout=10)
            check("Quit in the tray menu quits the app", code == 0, f"exit code {code}")
        except subprocess.TimeoutExpired:
            check("Quit in the tray menu quits the app", False, "still running after 10 s")
    finally:
        if app.poll() is None:
            app.kill()
        out = app.communicate()[0] if app.stdout else ""
        bad = [line for line in out.splitlines() if ".qml:" in line]
        check("no QML warnings while running", not bad, "; ".join(bad[:5]))
        popup = [line for line in out.splitlines() if "popup" in line.lower() or "transientParent" in line]
        check("no menu popup warnings", not popup, "; ".join(popup[:3]))


async def _has(entries, label):
    return label in await entries()


async def _changed(get, old):
    v = await get()
    return v if v != old else None


if __name__ == "__main__":
    PREFIX = "own tray: "
    asyncio.run(main(sys.argv[1], True))
    PREFIX = "Qt tray:  "
    asyncio.run(main(sys.argv[1], False))
    print("TRAY PASSED" if failures == 0 else f"TRAY FAILED {failures}", flush=True)
    sys.exit(1 if failures else 0)

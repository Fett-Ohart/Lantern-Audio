#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
"""What a desktop message from Lantern Audio says, as the desktop gets it.

Desktops read some HTML in a message's text, and none in its title. So the
text arrives escaped (a name from another PC can't make a link of it), and the
title as it is, or people would read &quot; around a file's name.

This stands in for the desktop on a private D-Bus session, and the self-test's
"ending" part sends one message (qml/SelfTest.qml, endingSteps).

Run it with:  dbus-run-session -- python3 tests/message_check.py PATH_TO_BINARY
(`cargo test` does this for you, and skips it without the tools.)
"""
import asyncio
import os
import sys

from dbus_next import BusType
from dbus_next.aio import MessageBus
from dbus_next.service import ServiceInterface, method, signal

TITLE = 'Stream PC wants to send you "a photo & more.jpg"'
TEXT = 'In &quot;Tom &amp; &lt;b&gt;Jerry&lt;/b&gt;&quot;.'


class Desktop(ServiceInterface):
    def __init__(self):
        super().__init__("org.freedesktop.Notifications")
        self.got = []
        self.asked = []
        self.closed = []

    @method()
    def Notify(self, app: "s", replaces: "u", icon: "s", title: "s", text: "s", actions: "as", hints: "a{sv}", timeout: "i") -> "u":
        if "urgency" in hints:
            self.asked.append((title, text, hints["urgency"].value, timeout, list(actions), replaces))
            if len(self.asked) == 1:
                asyncio.get_running_loop().call_later(0.3, lambda: (self.ActionInvoked(8, "default"), self.ActionInvoked(7, "default")))
            return 7
        self.got.append((title, text))
        return 1

    @method()
    def CloseNotification(self, number: "u"):
        self.closed.append(number)

    @signal()
    def ActionInvoked(self, number, what) -> "us":
        return [number, what]


async def main(binary):
    bus = await MessageBus(bus_type=BusType.SESSION).connect()
    desktop = Desktop()
    bus.export("/org/freedesktop/Notifications", desktop)
    await bus.request_name("org.freedesktop.Notifications")
    env = dict(os.environ, LANTERN_SELFTEST_VIEW="ending-quit", LANTERN_MESSAGE_CHECK="1", QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    app = await asyncio.create_subprocess_exec(binary, "selftest", env=env, stdout=asyncio.subprocess.PIPE)
    said = (await asyncio.wait_for(app.communicate(), 60))[0].decode(errors="replace")
    print(desktop.got)
    ok = (TITLE, TEXT) in desktop.got
    # A question stays until it's answered, and pressing it opens the page
    # with the question. (Lantern opens in Simple.)
    print(desktop.asked, desktop.closed, [l for l in said.splitlines() if "SELFTEST PAGE" in l])
    ok = ok and desktop.asked[0] == ('Stream PC wants to send you "b.jpg"', "Yes or &lt;i&gt;no&lt;/i&gt;?", 2, 0, ["default", "Open"], 0)
    ok = ok and ("SELFTEST PAGE simple 2" in said or "SELFTEST PAGE 7" in said)
    print("MESSAGE PASSED" if ok else "MESSAGE FAILED")
    return 0 if ok else 1


sys.exit(asyncio.run(main(sys.argv[1])))

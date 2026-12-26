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
from dbus_next.service import ServiceInterface, method

TITLE = 'Stream PC wants to send you "a photo & more.jpg"'
TEXT = 'In &quot;Tom &amp; &lt;b&gt;Jerry&lt;/b&gt;&quot;.'


class Desktop(ServiceInterface):
    def __init__(self):
        super().__init__("org.freedesktop.Notifications")
        self.got = []

    @method()
    def Notify(self, app: "s", replaces: "u", icon: "s", title: "s", text: "s", actions: "as", hints: "a{sv}", timeout: "i") -> "u":
        self.got.append((title, text))
        return 1


async def main(binary):
    bus = await MessageBus(bus_type=BusType.SESSION).connect()
    desktop = Desktop()
    bus.export("/org/freedesktop/Notifications", desktop)
    await bus.request_name("org.freedesktop.Notifications")
    env = dict(os.environ, LANTERN_SELFTEST_VIEW="ending-quit", LANTERN_MESSAGE_CHECK="1", QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    app = await asyncio.create_subprocess_exec(binary, "selftest", env=env)
    await asyncio.wait_for(app.wait(), 60)
    print(desktop.got)
    ok = (TITLE, TEXT) in desktop.got
    print("MESSAGE PASSED" if ok else "MESSAGE FAILED")
    return 0 if ok else 1


sys.exit(asyncio.run(main(sys.argv[1])))

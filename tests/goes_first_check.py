# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
# Pretend services for tests/goes_first_check.sh: a desktop portal that always
# refuses to let sound threads go first, and rtkit, which does it.
import asyncio, logging, os, sys

from dbus_next import DBusError, PropertyAccess
from dbus_next.aio import MessageBus
from dbus_next.service import ServiceInterface, dbus_property, method

logging.disable(logging.CRITICAL)


def service(name, refuses):
    class Service(ServiceInterface):
        def __init__(self):
            super().__init__(name)

        def _do(self, thread, level):
            if refuses:
                raise DBusError("org.freedesktop.portal.Error.Failed", "refused")
            if level > 0:
                os.sched_setscheduler(thread, os.SCHED_RR | 0x40000000, os.sched_param(level))
            else:
                os.setpriority(os.PRIO_PROCESS, thread, level)

        @method()
        def MakeThreadRealtimeWithPID(self, process: "t", thread: "t", level: "u"):
            self._do(thread, level)

        @method()
        def MakeThreadHighPriorityWithPID(self, process: "t", thread: "t", level: "i"):
            self._do(thread, level)

        @method()
        def MakeThreadRealtime(self, thread: "t", level: "u"):
            self._do(thread, level)

        @method()
        def MakeThreadHighPriority(self, thread: "t", level: "i"):
            self._do(thread, level)

        @dbus_property(access=PropertyAccess.READ)
        def MaxRealtimePriority(self) -> "i":
            return 20

        @dbus_property(access=PropertyAccess.READ)
        def MinNiceLevel(self) -> "i":
            return -15

        @dbus_property(access=PropertyAccess.READ)
        def RTTimeUSecMax(self) -> "x":
            return 200000

        @dbus_property(access=PropertyAccess.READ)
        def version(self) -> "u":
            return 1

    return Service()


async def main():
    system = await MessageBus(bus_address=os.environ["DBUS_SYSTEM_BUS_ADDRESS"]).connect()
    system.export("/org/freedesktop/RealtimeKit1", service("org.freedesktop.RealtimeKit1", False))
    await system.request_name("org.freedesktop.RealtimeKit1")
    session = await MessageBus(bus_address=os.environ["DBUS_SESSION_BUS_ADDRESS"]).connect()
    session.export("/org/freedesktop/portal/desktop", service("org.freedesktop.portal.Realtime", True))
    await session.request_name("org.freedesktop.portal.Desktop")
    open(sys.argv[1], "w").close()
    await asyncio.Event().wait()


asyncio.run(main())

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Hears logind say the computer is going to sleep or has just woken up
// (org.freedesktop.login1.Manager's PrepareForSleep signal on the system
// bus), so Lantern Audio can put the person's settings back at once. It only
// listens: nothing is asked of logind and nothing is offered on the bus.
// Without a system bus, src/wake.rs still notices a wake from the clocks.
#pragma once
#include <QtCore/QObject>
#include <QtDBus/QDBusMessage>

class SleepWatch : public QObject {
    Q_OBJECT
public:
    using SaidFn = void (*)(int going);
    SleepWatch(SaidFn said, QObject* parent);

private Q_SLOTS:
    // Qt 6.4 drops D-Bus slots with typed arguments; take the message.
    void prepare(const QDBusMessage& message);

private:
    SaidFn m_said;
};

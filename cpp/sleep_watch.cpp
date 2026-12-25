// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// See sleep_watch.h. Written from logind's public D-Bus documentation.
#include "sleep_watch.h"
#include <QtCore/QCoreApplication>
#include <QtDBus/QDBusConnection>

SleepWatch::SleepWatch(SaidFn said, QObject* parent)
    : QObject(parent)
    , m_said(said)
{
}

void SleepWatch::prepare(const QDBusMessage& message)
{
    const QVariantList args = message.arguments();
    // One boolean: true just before sleeping, false just after waking.
    if (args.size() != 1 || args.at(0).userType() != QMetaType::Bool)
        return;
    if (m_said)
        m_said(args.at(0).toBool() ? 1 : 0);
}

extern "C" {

// Start listening, on the main thread once the app object exists. False
// when there's no system bus or no logind to hear from.
bool lantern_sleep_watch_start(SleepWatch::SaidFn said)
{
    static SleepWatch* watch = nullptr;
    if (watch || !qApp)
        return watch != nullptr;
    QDBusConnection bus = QDBusConnection::systemBus();
    if (!bus.isConnected())
        return false;
    watch = new SleepWatch(said, qApp);
    const bool ok = bus.connect(QStringLiteral("org.freedesktop.login1"), QStringLiteral("/org/freedesktop/login1"),
        QStringLiteral("org.freedesktop.login1.Manager"), QStringLiteral("PrepareForSleep"), watch,
        SLOT(prepare(QDBusMessage)));
    if (!ok) {
        delete watch;
        watch = nullptr;
    }
    return ok;
}

}

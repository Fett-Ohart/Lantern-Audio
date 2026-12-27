// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// See shortcuts.h. Written from the portal's public documentation. Every
// call is made without waiting, so a slow desktop never freezes the window.
#include "shortcuts.h"
#include <QtCore/QCoreApplication>
#include <QtCore/QJsonArray>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QRandomGenerator>
#include <QtDBus/QDBusArgument>
#include <QtDBus/QDBusConnection>
#include <QtDBus/QDBusMetaType>
#include <QtDBus/QDBusPendingCallWatcher>
#include <QtDBus/QDBusPendingReply>
#include <QtDBus/QDBusServiceWatcher>
#include <QtDBus/QDBusVariant>

// One shortcut: its id and what's known about it. a(sa{sv}) on the bus.
struct PortalKey {
    QString id;
    QVariantMap about;
};
using PortalKeys = QList<PortalKey>;
Q_DECLARE_METATYPE(PortalKey)
Q_DECLARE_METATYPE(PortalKeys)

QDBusArgument& operator<<(QDBusArgument& a, const PortalKey& k)
{
    a.beginStructure();
    a << k.id << k.about;
    a.endStructure();
    return a;
}
const QDBusArgument& operator>>(const QDBusArgument& a, PortalKey& k)
{
    a.beginStructure();
    a >> k.id >> k.about;
    a.endStructure();
    return a;
}

namespace {
const QString kService = QStringLiteral("org.freedesktop.portal.Desktop");
const QString kPath = QStringLiteral("/org/freedesktop/portal/desktop");
const QString kKeys = QStringLiteral("org.freedesktop.portal.GlobalShortcuts");
const QString kRequest = QStringLiteral("org.freedesktop.portal.Request");
const QString kSession = QStringLiteral("org.freedesktop.portal.Session");

using StateFn = void (*)(const char* state, const char* keys_json);
using PressedFn = void (*)(const char* id);
StateFn g_state = nullptr;
PressedFn g_pressed = nullptr;
bool g_suggest_pages = false;
PortalKeys g_keys; // what's offered, in order
ShortcutPortal* g_portal = nullptr;

void tell(const char* state, const PortalKeys& keys = {})
{
    if (!g_state)
        return;
    QJsonArray list;
    for (const PortalKey& k : keys)
        list.append(QJsonObject{ { QStringLiteral("id"), k.id }, { QStringLiteral("keys"), k.about.value(QStringLiteral("trigger_description")).toString().left(80) } });
    g_state(state, QJsonDocument(list).toJson(QJsonDocument::Compact).constData());
}

PortalKeys keys_in(const QVariant& v)
{
    PortalKeys out;
    // Only read it when it has the shape it should: reading the wrong one
    // would leave the reader in the middle of the message.
    if (v.canConvert<QDBusArgument>()) {
        const auto arg = v.value<QDBusArgument>();
        if (arg.currentSignature() == QLatin1String("a(sa{sv})"))
            arg >> out;
    }
    return out;
}

QString token() { return QStringLiteral("lantern%1").arg(QRandomGenerator::system()->generate64(), 0, 16); }
} // namespace

ShortcutPortal::ShortcutPortal(QObject* parent)
    : QObject(parent)
{
    qDBusRegisterMetaType<PortalKey>();
    qDBusRegisterMetaType<PortalKeys>();
    QDBusConnection bus = QDBusConnection::sessionBus();
    bus.connect(kService, kPath, kKeys, QStringLiteral("Activated"), this, SLOT(activated(QDBusMessage)));
    bus.connect(kService, kPath, kKeys, QStringLiteral("ShortcutsChanged"), this, SLOT(changed(QDBusMessage)));
    // The portal restarting (an update, or the desktop starting later than
    // us at login): set the keys up again.
    auto* w = new QDBusServiceWatcher(kService, bus, QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(w, &QDBusServiceWatcher::serviceOwnerChanged, this, &ShortcutPortal::portalChanged);
}

void ShortcutPortal::ask(const QString& method, const QVariantList& args)
{
    QDBusMessage m = QDBusMessage::createMethodCall(kService, kPath, kKeys, method);
    m.setArguments(args);
    // The person may take minutes to pick keys, but the call itself only
    // answers with the request's path, at once.
    auto* w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(m, 20000), this);
    const int now = m_try;
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, now](QDBusPendingCallWatcher* w) {
        w->deleteLater();
        if (now == m_try && w->isError())
            fail("missing");
    });
}

// Wait for the answer to the next request. Its path is known beforehand, so
// an answer can't slip by between asking and listening.
QString ShortcutPortal::expect(const char* slot)
{
    forget();
    QDBusConnection bus = QDBusConnection::sessionBus();
    const QString t = token();
    const QString me = bus.baseService().mid(1).replace(QLatin1Char('.'), QLatin1Char('_'));
    m_request = QStringLiteral("/org/freedesktop/portal/desktop/request/%1/%2").arg(me, t);
    m_slot = slot;
    bus.connect(kService, m_request, kRequest, QStringLiteral("Response"), this, slot);
    return t;
}

void ShortcutPortal::forget()
{
    if (m_slot)
        QDBusConnection::sessionBus().disconnect(kService, m_request, kRequest, QStringLiteral("Response"), this, m_slot);
    m_slot = nullptr;
    m_request.clear();
}

void ShortcutPortal::start()
{
    if (m_wanted)
        stop();
    m_wanted = true;
    m_try++;
    tell("asking");
    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected()) {
        fail("missing");
        return;
    }
    // Newer desktops want to be told which app this is (without it, an app
    // that isn't sandboxed may be turned down). Older ones don't know the
    // question, which is fine too.
    QDBusMessage who = QDBusMessage::createMethodCall(kService, kPath, QStringLiteral("org.freedesktop.host.portal.Registry"), QStringLiteral("Register"));
    who << QStringLiteral("io.github.fett_ohart.LanternAudio") << QVariantMap();
    bus.asyncCall(who, 5000);

    QDBusMessage v = QDBusMessage::createMethodCall(kService, kPath, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
    v << kKeys << QStringLiteral("version");
    auto* w = new QDBusPendingCallWatcher(bus.asyncCall(v, 10000), this);
    const int now = m_try;
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, now](QDBusPendingCallWatcher* w) {
        w->deleteLater();
        if (now != m_try)
            return;
        QDBusPendingReply<QDBusVariant> r = *w;
        m_version = r.isError() ? 0 : r.value().variant().toUInt();
        if (m_version == 0)
            fail("missing");
        else
            createSession();
    });
}

void ShortcutPortal::createSession()
{
    const QString t = expect(SLOT(created(uint, QVariantMap)));
    ask(QStringLiteral("CreateSession"), { QVariantMap{ { QStringLiteral("handle_token"), t }, { QStringLiteral("session_handle_token"), token() } } });
}

void ShortcutPortal::created(uint code, const QVariantMap& results)
{
    forget();
    if (!m_wanted)
        return;
    const QVariant h = results.value(QStringLiteral("session_handle"));
    m_session = h.canConvert<QDBusObjectPath>() && h.userType() != QMetaType::QString ? h.value<QDBusObjectPath>().path() : h.toString();
    if (code != 0 || !m_session.startsWith(QLatin1String("/org/freedesktop/portal/desktop/session/"))) {
        m_session.clear();
        fail("missing");
        return;
    }
    QDBusConnection::sessionBus().connect(kService, m_session, kSession, QStringLiteral("Closed"), this, SLOT(closed(QDBusMessage)));
    bind();
}

void ShortcutPortal::bind()
{
    const QString t = expect(SLOT(bound(uint, QVariantMap)));
    ask(QStringLiteral("BindShortcuts"),
        { QVariant::fromValue(QDBusObjectPath(m_session)), QVariant::fromValue(g_keys), QString(), QVariantMap{ { QStringLiteral("handle_token"), t } } });
}

void ShortcutPortal::bound(uint code, const QVariantMap& results)
{
    forget();
    if (!m_wanted)
        return;
    if (code != 0) {
        // The person closed the desktop's question.
        fail("refused");
        return;
    }
    tell("on", keys_in(results.value(QStringLiteral("shortcuts"))));
}

// Takes the whole message: with the arguments spelled out, Qt 6.4 quietly
// drops the call when nothing has used D-Bus's own types yet.
void ShortcutPortal::activated(const QDBusMessage& message)
{
    const auto args = message.arguments();
    if (!m_wanted || m_session.isEmpty() || !g_pressed || !message.signature().startsWith(QLatin1String("os")))
        return;
    if (args[0].value<QDBusObjectPath>().path() != m_session)
        return;
    const QString id = args[1].toString();
    for (const PortalKey& k : std::as_const(g_keys))
        if (k.id == id)
            g_pressed(id.toUtf8().constData());
}

void ShortcutPortal::changed(const QDBusMessage& message)
{
    const auto args = message.arguments();
    if (!m_wanted || m_session.isEmpty() || message.signature() != QLatin1String("oa(sa{sv})") || args[0].value<QDBusObjectPath>().path() != m_session)
        return;
    tell("on", keys_in(args[1]));
}

void ShortcutPortal::closed(const QDBusMessage& message)
{
    if (message.path() != m_session)
        return;
    m_session.clear();
    if (m_wanted)
        fail("missing");
}

void ShortcutPortal::portalChanged(const QString&, const QString&, const QString& after)
{
    if (!m_wanted)
        return;
    m_session.clear();
    forget();
    if (after.isEmpty())
        tell("missing");
    else
        start();
}

// Changing the keys later: newer desktops open their own page for it.
bool ShortcutPortal::configure()
{
    if (m_session.isEmpty() || m_version < 2)
        return false;
    QDBusMessage m = QDBusMessage::createMethodCall(kService, kPath, kKeys, QStringLiteral("ConfigureShortcuts"));
    m << QVariant::fromValue(QDBusObjectPath(m_session)) << QString() << QVariantMap();
    QDBusConnection::sessionBus().asyncCall(m, 20000);
    return true;
}

void ShortcutPortal::stop()
{
    m_wanted = false;
    m_try++;
    forget();
    if (!m_session.isEmpty()) {
        QDBusConnection bus = QDBusConnection::sessionBus();
        bus.disconnect(kService, m_session, kSession, QStringLiteral("Closed"), this, SLOT(closed(QDBusMessage)));
        bus.asyncCall(QDBusMessage::createMethodCall(kService, m_session, kSession, QStringLiteral("Close")), 5000);
        m_session.clear();
    }
}

void ShortcutPortal::fail(const char* state)
{
    const bool said = m_wanted;
    stop();
    // Still wanted: a portal that comes (back) later is tried again.
    m_wanted = qstrcmp(state, "missing") == 0;
    if (said)
        tell(state);
}

extern "C" {

// Suggest Ctrl+Alt+1, 2 and 3 for a Mix's pages from the next start on.
void lantern_keys_suggest_pages() { g_suggest_pages = true; }

// The shortcuts to offer: `count` ids and descriptions. The callbacks run on
// the main thread.
void lantern_keys_start(const char* const* ids, const char* const* about, int count, StateFn state, PressedFn pressed)
{
    g_state = state;
    g_pressed = pressed;
    g_keys.clear();
    for (int i = 0; i < count; i++)
        g_keys.append({ QString::fromUtf8(ids[i]), { { QStringLiteral("description"), QString::fromUtf8(about[i]) } } });
    // Only a suggestion, when it was asked for: some desktops take it at once.
    for (PortalKey& k : g_keys)
        if (g_suggest_pages && k.id.size() == 5 && k.id.startsWith(QLatin1String("page")))
            k.about.insert(QStringLiteral("preferred_trigger"), QStringLiteral("CTRL+ALT+") + k.id.back());
    if (!g_portal)
        g_portal = new ShortcutPortal(qApp);
    g_portal->start();
}
void lantern_keys_stop()
{
    if (g_portal)
        g_portal->stop();
}
bool lantern_keys_configure() { return g_portal && g_portal->configure(); }

}

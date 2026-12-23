// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Plays the desktop's global-shortcuts portal for tests/shortcut_keys_check.sh.
//   pretend_portal ok|refuse|without
// Reads lines from standard input: "press <id>", "stranger <id>" (a press
// for someone else's session), "closed", "quit". Prints what it was asked.
#include <QtCore/QCoreApplication>
#include <QtCore/QSocketNotifier>
#include <QtCore/QTimer>
#include <QtDBus/QtDBus>
#include <cstdio>
#include <iostream>
#include <string>

struct Key { QString id; QVariantMap about; };
Q_DECLARE_METATYPE(Key)
QDBusArgument& operator<<(QDBusArgument& a, const Key& k) { a.beginStructure(); a << k.id << k.about; a.endStructure(); return a; }
const QDBusArgument& operator>>(const QDBusArgument& a, Key& k) { a.beginStructure(); a >> k.id >> k.about; a.endStructure(); return a; }

static const QString kPath = QStringLiteral("/org/freedesktop/portal/desktop");
static const QString kKeys = QStringLiteral("org.freedesktop.portal.GlobalShortcuts");
static void say(const QString& s) { std::printf("%s\n", qPrintable(s)); std::fflush(stdout); }

class Portal : public QDBusVirtualObject {
public:
    QString mode, session;
    QString introspect(const QString&) const override { return {}; }
    void respond(const QString& request, uint code, const QVariantMap& results)
    {
        // As a real portal does: the answer comes after the call returns.
        QTimer::singleShot(30, this, [=] {
            QDBusMessage s = QDBusMessage::createSignal(request, QStringLiteral("org.freedesktop.portal.Request"), QStringLiteral("Response"));
            s << code << results;
            QDBusConnection::sessionBus().send(s);
        });
    }
    static QString request(const QDBusMessage& m, const QVariantMap& o)
    {
        return kPath + QStringLiteral("/request/") + m.service().mid(1).replace('.', '_') + '/' + o.value(QStringLiteral("handle_token")).toString();
    }
    bool handleMessage(const QDBusMessage& m, const QDBusConnection& bus) override
    {
        const auto a = m.arguments();
        if (m.member() == "Register") { say("register " + a[0].toString()); bus.send(m.createReply()); return true; }
        if (m.member() == "Get" && a[0].toString() == kKeys && mode != "without") { bus.send(m.createReply(QVariant::fromValue(QDBusVariant(2u)))); return true; }
        if (m.member() == "CreateSession") {
            const auto o = qdbus_cast<QVariantMap>(a[0]);
            const QString r = request(m, o);
            session = QString(r).replace(QLatin1String("/request/"), QLatin1String("/session/"));
            session = session.left(session.lastIndexOf('/') + 1) + o.value(QStringLiteral("session_handle_token")).toString();
            say("session");
            bus.send(m.createReply(QVariant::fromValue(QDBusObjectPath(r))));
            respond(r, 0, { { QStringLiteral("session_handle"), session } });
            return true;
        }
        if (m.member() == "BindShortcuts") {
            auto keys = qdbus_cast<QList<Key>>(a[1]);
            say(QStringLiteral("bind %1 %2 %3").arg(keys.size()).arg(m.signature(), a[0].value<QDBusObjectPath>().path() == session ? "mine" : "other"));
            const QString r = request(m, qdbus_cast<QVariantMap>(a[3]));
            bus.send(m.createReply(QVariant::fromValue(QDBusObjectPath(r))));
            keys.resize(2); // the person gave keys to the first two only
            for (int i = 0; i < keys.size(); i++) keys[i].about.insert(QStringLiteral("trigger_description"), QStringLiteral("Meta+F%1").arg(i + 1));
            if (mode == "refuse") respond(r, 1, {});
            else respond(r, 0, { { QStringLiteral("shortcuts"), QVariant::fromValue(keys) } });
            return true;
        }
        if (m.member() == "ConfigureShortcuts" || (m.member() == "Close" && m.path() == session)) { say(m.member().toLower()); bus.send(m.createReply()); return true; }
        return false;
    }
    void press(const QString& id, const QString& s)
    {
        QDBusMessage m = QDBusMessage::createSignal(kPath, kKeys, QStringLiteral("Activated"));
        m << QVariant::fromValue(QDBusObjectPath(s)) << id << qulonglong(1) << QVariantMap();
        QDBusConnection::sessionBus().send(m);
    }
};

int main(int argc, char** argv)
{
    QCoreApplication app(argc, argv);
    qDBusRegisterMetaType<Key>();
    qDBusRegisterMetaType<QList<Key>>();
    Portal p;
    p.mode = argc > 1 ? argv[1] : "ok";
    auto bus = QDBusConnection::sessionBus();
    if (!bus.registerVirtualObject(kPath, &p, QDBusConnection::SubPath) || !bus.registerService(QStringLiteral("org.freedesktop.portal.Desktop"))) return 1;
    say("ready");
    QSocketNotifier in(0, QSocketNotifier::Read);
    QObject::connect(&in, &QSocketNotifier::activated, [&] {
        char buf[200];
        if (!std::fgets(buf, sizeof buf, stdin)) { app.quit(); return; }
        const QStringList w = QString::fromUtf8(buf).trimmed().split(' ');
        if (w[0] == "press") p.press(w[1], p.session);
        else if (w[0] == "stranger") p.press(w[1], kPath + "/session/1_99/other");
        else if (w[0] == "closed") {
            QDBusMessage m = QDBusMessage::createSignal(p.session, QStringLiteral("org.freedesktop.portal.Session"), QStringLiteral("Closed"));
            m << QVariantMap();
            bus.send(m);
        } else app.quit();
    });
    std::setvbuf(stdin, nullptr, _IONBF, 0);
    return app.exec();
}

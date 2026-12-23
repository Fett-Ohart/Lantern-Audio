// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Shortcut keys that work while another window is in front, through the
// desktop's own "global shortcuts" portal (org.freedesktop.portal
// .GlobalShortcuts). The desktop asks the person which keys to use, keeps
// them, and only tells us "this shortcut was pressed": Lantern Audio never
// sees any other key.
#pragma once
#include <QtCore/QObject>
#include <QtCore/QVariantMap>
#include <QtDBus/QDBusMessage>
#include <QtDBus/QDBusObjectPath>

class ShortcutPortal : public QObject {
    Q_OBJECT
public:
    explicit ShortcutPortal(QObject* parent = nullptr);
    void start();
    void stop();
    bool configure();

private Q_SLOTS:
    void created(uint code, const QVariantMap& results);
    void bound(uint code, const QVariantMap& results);
    void activated(const QDBusMessage& message);
    void changed(const QDBusMessage& message);
    void closed(const QDBusMessage& message);
    void portalChanged(const QString& name, const QString& before, const QString& after);

private:
    void createSession();
    void bind();
    void fail(const char* state);
    QString expect(const char* slot);
    void forget();
    void ask(const QString& method, const QVariantList& args);

    QString m_session;
    QString m_request;
    const char* m_slot = nullptr;
    bool m_wanted = false;
    uint m_version = 0;
    int m_try = 0;
};

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The app object Lantern Audio runs on.
//
// It is a QApplication (Qt Widgets), not just a QGuiApplication. KDE Plasma's
// tray support builds its tray menu out of Qt Widgets (a QMenu), and Qt stops
// the whole app at start-up if Widgets wasn't set up first ("Cannot create a
// QWidget without QApplication"). The project owner hit exactly that on Dec 15 2026.
// Nothing else in the app uses Widgets; the window is all QML.
#include <QtWidgets/QApplication>
#include <QtWidgets/QMenu>
#include <QtCore/QString>

namespace {
// QApplication keeps a reference to argc and argv for its whole life.
int g_argc = 1;
char g_name[] = "lantern-audio";
char* g_argv[] = { g_name, nullptr };
}

extern "C" {

void* lantern_app_new(const char* name_utf8)
{
    auto* app = new QApplication(g_argc, g_argv);
    app->setApplicationName(QString::fromUtf8(name_utf8));
    return app;
}

int lantern_app_exec(void* app)
{
    return static_cast<QApplication*>(app)->exec();
}

// True when the running app can build Widgets menus, the way KDE's tray
// support does. Used by the self-test.
bool lantern_app_can_make_widget_menu()
{
    if (!qobject_cast<QApplication*>(QCoreApplication::instance()))
        return false;
    QMenu menu;
    menu.addAction(QStringLiteral("Test"));
    return menu.actions().size() == 1;
}

}

// ---- Self-test helpers: real mouse input --------------------------------
// The self-test sends these through the window just like a real mouse, so
// it catches problems such as the page scrolling instead of a knob turning.
#include <QtGui/QGuiApplication>
#include <QtGui/QWindow>
#include <QtGui/QMouseEvent>
#include <QtGui/QWheelEvent>

namespace {
QWindow* main_window()
{
    for (QWindow* w : QGuiApplication::topLevelWindows())
        if (w->isVisible() && w->inherits("QQuickWindow"))
            return w;
    return nullptr;
}
ulong g_stamp = 1000;
void send_mouse(QWindow* w, QEvent::Type type, QPointF p, Qt::MouseButton button, Qt::MouseButtons buttons)
{
    QMouseEvent e(type, p, p, w->mapToGlobal(p), button, buttons, Qt::NoModifier);
    e.setTimestamp(g_stamp += 16);
    QGuiApplication::sendEvent(w, &e);
}
}

extern "C" {

// Press at (x1, y1), move to (x2, y2) in `steps` moves, release.
// Window coordinates. False if there's no window.
bool lantern_test_drag(double x1, double y1, double x2, double y2, int steps)
{
    QWindow* w = main_window();
    if (!w || steps < 1) return false;
    send_mouse(w, QEvent::MouseButtonPress, QPointF(x1, y1), Qt::LeftButton, Qt::LeftButton);
    for (int i = 1; i <= steps; ++i) {
        QPointF p(x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps);
        send_mouse(w, QEvent::MouseMove, p, Qt::NoButton, Qt::LeftButton);
    }
    send_mouse(w, QEvent::MouseButtonRelease, QPointF(x2, y2), Qt::LeftButton, Qt::NoButton);
    return true;
}

// One mouse-wheel notch (dy = 120 is one notch up) at (x, y).
bool lantern_test_wheel(double x, double y, int dy)
{
    QWindow* w = main_window();
    if (!w) return false;
    QPointF p(x, y);
    QWheelEvent e(p, w->mapToGlobal(p), QPoint(), QPoint(0, dy), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
    e.setTimestamp(g_stamp += 16);
    QGuiApplication::sendEvent(w, &e);
    return true;
}

}

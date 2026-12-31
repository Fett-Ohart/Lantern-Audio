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
#include <QtGui/QIcon>
#include <QtCore/QString>
#include <QtCore/QSocketNotifier>
#include <QtCore/QDeadlineTimer>
#include <QtGui/QSessionManager>
#include <csignal>
#ifdef _WIN32
#include <QtQuick/QQuickWindow>
#else
#include <fcntl.h>
#include <unistd.h>
#endif

extern "C" bool lantern_firmware_writing(); // src/fw_update.rs

namespace {
// QApplication keeps a reference to argc and argv for its whole life.
int g_argc = 1;
char g_name[] = "lantern-audio";
char* g_argv[] = { g_name, nullptr };

// Some desktops (on X11) close a program's windows when the person logs out,
// and say so just before. Only for a minute: someone can still call it off.
QDeadlineTimer g_session_ending(0);

// Logging out, shutting down or Ctrl+C asks a program to stop with a
// signal. Stopping on the spot could cut off a picture on its way to a Mix's
// screen, which locks the device up until it's unplugged, so the signal ends
// the app the same way Quit does. Only write() is safe inside a handler, so
// it just wakes the window's own loop.
#ifndef _WIN32
int g_stop_pipe[2] = { -1, -1 };

void on_stop_signal(int)
{
    // A second signal stops the app at once, in case it hangs, but not
    // while firmware is being written.
    static volatile sig_atomic_t before = 0;
    if (!lantern_firmware_writing()) {
        if (before)
            _exit(1);
        before = 1;
    }
    const char byte = 1;
    [[maybe_unused]] const auto n = write(g_stop_pipe[1], &byte, 1);
}

void stop_cleanly_on_signals(QObject* app)
{
    if (pipe2(g_stop_pipe, O_CLOEXEC | O_NONBLOCK) != 0)
        return;
    auto* wake = new QSocketNotifier(g_stop_pipe[0], QSocketNotifier::Read, app);
    // exit(), not quit(): quit() asks the window first, and it may choose to
    // hide in the tray instead.
    QObject::connect(wake, &QSocketNotifier::activated, app, [wake] {
        char byte;
        while (read(g_stop_pipe[0], &byte, 1) > 0) { }
        // Never in the middle of writing firmware: Lantern is what looks
        // after that. Quit and closing the window are refused then too.
        if (lantern_firmware_writing())
            return;
        wake->setEnabled(false);
        QCoreApplication::exit(0);
    });
    struct sigaction act = {};
    act.sa_handler = on_stop_signal;
    act.sa_flags = SA_RESTART;
    sigemptyset(&act.sa_mask);
    for (const int sig : { SIGTERM, SIGINT, SIGHUP }) {
        // Leave a signal that was already being ignored alone (nohup).
        struct sigaction old = {};
        if (sigaction(sig, nullptr, &old) == 0 && old.sa_handler != SIG_IGN)
            sigaction(sig, &act, nullptr);
    }
}
#else
// (On PawOS the desktop tells the window itself; see commitDataRequest.)
void stop_cleanly_on_signals(QObject*) {}
#endif
}

extern "C" {
// The Qt this copy runs on, for a bug report.
const char *lantern_qt_version() { return qVersion(); }


void* lantern_app_new(const char* name_utf8)
{
    auto* app = new QApplication(g_argc, g_argv);
#ifdef _WIN32
    // Drawn as wide as TextMetrics measures it. The other way letters are a
    // little wider there, and buttons as wide as their words cut them off.
    QQuickWindow::setTextRenderType(QQuickWindow::NativeTextRendering);
#endif
    // The window decides when Lantern ends (Main.qml). By itself Qt would end
    // it when a video window is closed while the main one is in the tray.
    app->setQuitOnLastWindowClosed(false);
    app->setApplicationName(QString::fromUtf8(name_utf8));
    // The desktop file's name: Wayland desktops use it as the app id, to
    // find the app's icon and group its window (packaging/linux).
    QGuiApplication::setDesktopFileName(QStringLiteral("io.github.fett_ohart.LanternAudio"));
    // The window's own icon, for desktops (and the AppImage) where no
    // installed desktop file gives one.
    app->setWindowIcon(QIcon(QStringLiteral(":/qt/qml/LanternAudio/assets/lantern-256.png")));
    stop_cleanly_on_signals(app);
    QObject::connect(app, &QGuiApplication::commitDataRequest, app, [] { g_session_ending.setRemainingTime(60000); }, Qt::DirectConnection);
    return app;
}

bool lantern_session_ending() { return !g_session_ending.hasExpired(); }

int lantern_app_exec(void* app)
{
    return static_cast<QApplication*>(app)->exec();
}

// True once the window was made. If its QML failed to load (a missing Qt
// part, say), there is none, and the app must stop rather than run on
// with no window (it would also hold the one-copy socket, so later
// launches would quietly quit).
bool lantern_app_has_window()
{
    return !QGuiApplication::topLevelWindows().isEmpty();
}

// Wayland: a second copy opened from the app menu passes on the desktop's
// permission to raise a window. Qt reads it when the window asks to be
// raised, the same way as for the tray icon.
void lantern_set_activation_token(const char *token)
{
    if (token && *token)
        qputenv("XDG_ACTIVATION_TOKEN", QByteArray(token));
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
#include <QtGui/QKeyEvent>
#include <QtGui/QImage>
#include <QtQuick/QQuickWindow>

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

// Whether the desktop is drawing the app's window right now. On Wayland a
// minimized window still reads as visible and not minimized (the desktop
// doesn't say), but it stops being exposed once the desktop stops asking
// for frames, so this is how the app tells it's out of sight there. On X11
// a minimized window says so in both ways, and one of the two alone isn't
// believed: either can be left behind when a window comes back.
bool lantern_window_exposed()
{
    QWindow* w = main_window();
    if (!w) return false;
    const bool minimized = w->windowStates() & Qt::WindowMinimized;
    if (QGuiApplication::platformName().startsWith(QLatin1String("wayland"))) return w->isExposed() && !minimized;
    return w->isExposed() || !minimized;
}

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

// Save a picture of the whole window, open popups included (self-test only).
bool lantern_test_grab(const char* path_utf8)
{
    auto* w = qobject_cast<QQuickWindow*>(main_window());
    if (!w || !path_utf8) return false;
    return w->grabWindow().save(QString::fromUtf8(path_utf8));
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

// Press and release one key (a Qt::Key value) in the window, sent to
// whatever has keyboard focus there.
bool lantern_test_key(int key)
{
    QWindow* w = main_window();
    if (!w) return false;
    // Printable keys carry their letter, or text boxes would ignore them.
    const QString text = key >= 0x20 && key < 0x7f ? QString(QChar(key)).toLower() : QString();
    QKeyEvent down(QEvent::KeyPress, key, Qt::NoModifier, text);
    QGuiApplication::sendEvent(w, &down);
    QKeyEvent up(QEvent::KeyRelease, key, Qt::NoModifier);
    QGuiApplication::sendEvent(w, &up);
    return true;
}

}

// ---- Choosing a file for profile backups ---------------------------------
// The desktop's own file window (on KDE through its own dialog or the
// desktop portal), so it looks and works like every other app's.
#include <QtWidgets/QFileDialog>
#include <QtWidgets/QMessageBox>
#include <QtCore/QDir>
#include <QtCore/QFileInfo>
#include <QtCore/QStandardPaths>
#include <QtCore/QByteArray>
#include <QtCore/QPointer>
#include <QtCore/QUrl>
#include <QtGui/QGuiApplication>
#include <QtGui/QWindow>
#include <cstring>
#include <cstdlib>

extern "C" {

// Ask where to save (save = true) or which file to open. Returns a path the
// caller frees with lantern_free_text, or null when the person cancels.
char* lantern_pick_file(bool save, const char* title_utf8, const char* suggested_name_utf8)
{
    const QString title = QString::fromUtf8(title_utf8);
    const QString filter = QStringLiteral("Lantern Audio profile backups (*.json);;All files (*)");
    QString path;
    if (save) {
        const QString start = QDir::home().filePath(QString::fromUtf8(suggested_name_utf8));
        // The window itself adds ".json" to a name typed with no dot at all,
        // so its "Replace the file?" question covers the name that's used.
        QFileDialog dialog(nullptr, title, start, filter);
        dialog.setAcceptMode(QFileDialog::AcceptSave);
        dialog.setFileMode(QFileDialog::AnyFile);
        dialog.setDefaultSuffix(QStringLiteral("json"));
        if (dialog.exec() == QDialog::Accepted && !dialog.selectedFiles().isEmpty())
            path = dialog.selectedFiles().constFirst();
        // A name with a dot ("Profiles 16.12.2026") counts as having an
        // ending, so the window leaves it, and some desktop file windows
        // never add one: add it here, and ask before replacing a file the
        // window didn't ask about.
        if (!path.isEmpty() && !path.endsWith(QStringLiteral(".json"), Qt::CaseInsensitive)) {
            path += QStringLiteral(".json");
            if (QFileInfo::exists(path)
                && QMessageBox::question(nullptr, title,
                       QStringLiteral("%1 already exists. Replace it?").arg(QFileInfo(path).fileName()))
                    != QMessageBox::Yes)
                path.clear();
        }
    } else if (QByteArray(suggested_name_utf8) == "pkg") {
        // Beacn's installer for the firmware updater, usually in Downloads.
        const QString downloads = QStandardPaths::writableLocation(QStandardPaths::DownloadLocation);
        path = QFileDialog::getOpenFileName(nullptr, title, QFileInfo(downloads).isDir() ? downloads : QDir::homePath(),
            QStringLiteral("Mac installers (*.pkg);;All files (*)"));
    } else if (QByteArray(suggested_name_utf8) == "sound") {
        // A sound for one of the sound buttons, usually in Music.
        const QString music = QStandardPaths::writableLocation(QStandardPaths::MusicLocation);
        path = QFileDialog::getOpenFileName(nullptr, title, QFileInfo(music).isDir() ? music : QDir::homePath(),
            QStringLiteral("Sounds (*.wav *.flac *.ogg *.oga *.opus *.mp3 *.aiff);;All files (*)"));
    } else {
        path = QFileDialog::getOpenFileName(nullptr, title, QDir::homePath(), filter);
    }
    if (path.isEmpty())
        return nullptr;
    const QByteArray bytes = path.toUtf8();
    char* out = static_cast<char*>(std::malloc(bytes.size() + 1));
    if (!out)
        return nullptr;
    std::memcpy(out, bytes.constData(), bytes.size() + 1);
    return out;
}

// Ask for a folder (firmware backups). Starts in the person's Documents
// folder when there is one. Returns a path the caller frees with
// lantern_free_text, or null when the person cancels.
char* lantern_pick_folder(const char* title_utf8)
{
    const QString title = QString::fromUtf8(title_utf8);
    const QString docs = QDir::home().filePath(QStringLiteral("Documents"));
    const QString start = QFileInfo(docs).isDir() ? docs : QDir::homePath();
    const QString path = QFileDialog::getExistingDirectory(nullptr, title, start, QFileDialog::ShowDirsOnly);
    if (path.isEmpty())
        return nullptr;
    const QByteArray bytes = path.toUtf8();
    char* out = static_cast<char*>(std::malloc(bytes.size() + 1));
    if (!out)
        return nullptr;
    std::memcpy(out, bytes.constData(), bytes.size() + 1);
    return out;
}

// src/link_hub.rs: what was picked, one address on each line.
void lantern_link_files_picked(const char* what, const char* list);

// Files for Lantern Link, or one folder to save them in. Unlike the windows
// above it answers later, through lantern_link_files_picked, so sound bars
// and progress go on meanwhile; closing it answers nothing. The same as in
// the Lantern Link app.
void lantern_link_pick_files(const char* what_utf8, const char* title_utf8, bool folder)
{
    static QPointer<QFileDialog> open;
    static QUrl last_place[2];
    QUrl& last = last_place[folder ? 1 : 0];
    if (open) {
        open->raise();
        open->activateWindow();
        return;
    }
    auto* d = new QFileDialog(nullptr, QString::fromUtf8(title_utf8));
    open = d;
    d->setAttribute(Qt::WA_DeleteOnClose);
    d->setFileMode(folder ? QFileDialog::Directory : QFileDialog::ExistingFiles);
    if (folder)
        d->setOption(QFileDialog::ShowDirsOnly);
    // Only what's on this PC, not a phone or a server in the file manager.
    d->setSupportedSchemes({ QStringLiteral("file") });
    d->setDirectoryUrl(last.isValid() ? last : QUrl::fromLocalFile(QDir::homePath()));
    const QByteArray what(what_utf8);
    // (Its own signals for picked files differ: Qt 6.4's own window only
    // tells of paths, a desktop's only of addresses.)
    QObject::connect(d, &QDialog::accepted, d, [what, d, folder, &last] {
        last = d->directoryUrl();
        QByteArray list;
        QList<QUrl> urls = d->selectedUrls();
        // Qt's own window can also name the folder it is in, beside what was
        // picked there.
        if (urls.size() > 1)
            urls.removeAll(d->directoryUrl());
        if (folder)
            urls = urls.mid(urls.size() - 1);
        for (const QUrl& u : urls)
            list += u.toEncoded() + '\n';
        lantern_link_files_picked(what.constData(), list.constData());
    });
    if (QWindow* w = QGuiApplication::focusWindow()) {
        d->winId(); // makes its window, so it can belong to ours
        if (d->windowHandle())
            d->windowHandle()->setTransientParent(w);
    }
    d->setWindowModality(Qt::ApplicationModal);
    d->open();
}

void lantern_free_text(char* text)
{
    std::free(text);
}

}

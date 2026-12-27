// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Lantern Audio's own tray icon, spoken straight to the desktop over D-Bus.
//
// Why not Qt's tray (Qt.labs.platform SystemTrayIcon)? On KDE Plasma, Qt
// hands the tray to KDE's platform plugin, which builds a real Qt Widgets
// menu inside our app. When the tray ever asks the app to show that menu
// itself (Plasma does this if it can't read the menu over D-Bus), the menu
// pops up with no parent window. On Wayland that fails and prints
// "Failed to create grabbing popup ... has a transientParent set" (the project owner saw
// this on Dec 15 2026), and earlier the same plugin crashed us at start-up.
//
// Here we speak the two standard protocols ourselves, using only Qt's public
// D-Bus API:
//   * org.kde.StatusNotifierItem  the icon, its title, tooltip and clicks
//   * com.canonical.dbusmenu      the menu, which the desktop draws itself
// So no menu is ever drawn inside our app, on any desktop, and the same code
// runs on every PC and in our tests (tests/tray_check.py plays Plasma).
//
// Where no desktop tray service answers (GNOME without its tray extension,
// or no session bus) the window falls back to Qt's own tray, as before.
//
// The window is QML. We call its functions by name (toggleFromTray,
// showFromTray, quitApp, trayToggleDemo) and read its properties
// (trayToggleText, trayDemoOn), and set ownTrayHost when the tray is there.
#include <QtCore/QCoreApplication>
#include <QtCore/QMetaMethod>
#include <QtCore/QMetaObject>
#include <QtCore/QMetaProperty>
#include <QtCore/QPointer>
#include <QtCore/QTimer>
#include <QtCore/QVariant>
#include <QtDBus/QDBusArgument>
#include <QtDBus/QDBusConnection>
#include <QtDBus/QDBusConnectionInterface>
#include <QtDBus/QDBusMessage>
#include <QtDBus/QDBusMetaType>
#include <QtDBus/QDBusObjectPath>
#include <QtDBus/QDBusServiceWatcher>
#include <QtDBus/QDBusVariant>
#include <QtDBus/QDBusVirtualObject>
#include <QtGui/QGuiApplication>
#include <QtGui/QImage>
#include <QtGui/QWindow>

// ---- D-Bus types --------------------------------------------------------

struct SniPixmap {
    int width = 0;
    int height = 0;
    QByteArray argb; // ARGB32, network byte order
};
using SniPixmaps = QList<SniPixmap>;

struct SniToolTip {
    QString iconName;
    SniPixmaps pixmaps;
    QString title;
    QString text;
};

struct MenuLayout {
    int id = 0;
    QVariantMap props;
    QList<MenuLayout> children;
};

struct MenuItemProps {
    int id = 0;
    QVariantMap props;
};
using MenuItemPropsList = QList<MenuItemProps>;

Q_DECLARE_METATYPE(SniPixmap)
Q_DECLARE_METATYPE(SniToolTip)
Q_DECLARE_METATYPE(MenuLayout)
Q_DECLARE_METATYPE(MenuItemProps)

QDBusArgument& operator<<(QDBusArgument& a, const SniPixmap& p)
{
    a.beginStructure();
    a << p.width << p.height << p.argb;
    a.endStructure();
    return a;
}
const QDBusArgument& operator>>(const QDBusArgument& a, SniPixmap& p)
{
    a.beginStructure();
    a >> p.width >> p.height >> p.argb;
    a.endStructure();
    return a;
}
QDBusArgument& operator<<(QDBusArgument& a, const SniToolTip& t)
{
    a.beginStructure();
    a << t.iconName << t.pixmaps << t.title << t.text;
    a.endStructure();
    return a;
}
const QDBusArgument& operator>>(const QDBusArgument& a, SniToolTip& t)
{
    a.beginStructure();
    a >> t.iconName >> t.pixmaps >> t.title >> t.text;
    a.endStructure();
    return a;
}
QDBusArgument& operator<<(QDBusArgument& a, const MenuLayout& m)
{
    a.beginStructure();
    a << m.id << m.props;
    a.beginArray(QMetaType::fromType<QDBusVariant>());
    for (const MenuLayout& c : m.children)
        a << QDBusVariant(QVariant::fromValue(c));
    a.endArray();
    a.endStructure();
    return a;
}
const QDBusArgument& operator>>(const QDBusArgument& a, MenuLayout& m)
{
    // Only needed so Qt accepts the type; we never read layouts.
    a.beginStructure();
    a >> m.id >> m.props;
    a.beginArray();
    while (!a.atEnd()) {
        QDBusVariant v;
        a >> v;
    }
    a.endArray();
    a.endStructure();
    return a;
}
QDBusArgument& operator<<(QDBusArgument& a, const MenuItemProps& m)
{
    a.beginStructure();
    a << m.id << m.props;
    a.endStructure();
    return a;
}
const QDBusArgument& operator>>(const QDBusArgument& a, MenuItemProps& m)
{
    a.beginStructure();
    a >> m.id >> m.props;
    a.endStructure();
    return a;
}

namespace {

const QString kWatcherService = QStringLiteral("org.kde.StatusNotifierWatcher");
const QString kItemPath = QStringLiteral("/StatusNotifierItem");
const QString kMenuPath = QStringLiteral("/MenuBar");
const QString kItemIface = QStringLiteral("org.kde.StatusNotifierItem");
const QString kMenuIface = QStringLiteral("com.canonical.dbusmenu");
const QString kPropsIface = QStringLiteral("org.freedesktop.DBus.Properties");

enum MenuId { RootId = 0, ToggleId = 1, DemoId = 2, SeparatorId = 3, QuitId = 4, MicId = 5, ShowingId = 6 };

QPointer<QObject> g_window; // the QML ApplicationWindow
QString g_kind = QStringLiteral("qt"); // "own" or "qt"
bool g_host = false; // a tray service is there right now
uint g_revision = 1;

QWindow* find_window()
{
    for (QWindow* w : QGuiApplication::topLevelWindows())
        if (w->property("trayKind").isValid())
            return w;
    return nullptr;
}

QString window_text(const char* prop, const QString& fallback)
{
    if (!g_window)
        return fallback;
    QString s = g_window->property(prop).toString();
    return s.isEmpty() ? fallback : s;
}

void call_window(const char* fn)
{
    if (g_window)
        QMetaObject::invokeMethod(g_window, fn, Qt::QueuedConnection);
}

bool window_is(const char *what) { return g_window && g_window->property(what).toBool(); }

void set_host(bool on)
{
    g_host = on;
    if (g_window)
        g_window->setProperty("ownTrayHost", on);
}

// The lantern, or the grey one with a line through it while the mic is muted
// ("muted-"), or with a red dot while Lantern Link shows video ("showing-"),
// or an amber one while files wait for an answer ("waiting-").
SniPixmaps icon_pixmaps(const char *kind)
{
    SniPixmaps out;
    for (const char* size : { "32", "64" }) {
        QImage img(QStringLiteral(":/qt/qml/LanternAudio/assets/lantern-%1%2.png").arg(QLatin1String(kind), QLatin1String(size)));
        if (img.isNull())
            continue;
        img = img.convertToFormat(QImage::Format_ARGB32);
        SniPixmap p;
        p.width = img.width();
        p.height = img.height();
        p.argb.resize(qsizetype(p.width) * p.height * 4);
        uchar* d = reinterpret_cast<uchar*>(p.argb.data());
        for (int y = 0; y < img.height(); ++y) {
            const QRgb* row = reinterpret_cast<const QRgb*>(img.constScanLine(y));
            for (int x = 0; x < img.width(); ++x) {
                QRgb c = row[x];
                *d++ = uchar(qAlpha(c));
                *d++ = uchar(qRed(c));
                *d++ = uchar(qGreen(c));
                *d++ = uchar(qBlue(c));
            }
        }
        out << p;
    }
    return out;
}

void send_signal(const QString& path, const QString& iface, const QString& name, const QVariantList& args = {})
{
    QDBusMessage m = QDBusMessage::createSignal(path, iface, name);
    m.setArguments(args);
    QDBusConnection::sessionBus().send(m);
}

void menu_changed()
{
    ++g_revision;
    send_signal(kMenuPath, kMenuIface, QStringLiteral("LayoutUpdated"), { QVariant::fromValue(g_revision), QVariant::fromValue(int(RootId)) });
}

// ---- The tray icon ------------------------------------------------------

class TrayItem : public QDBusVirtualObject {
public:
    QString introspect(const QString&) const override
    {
        return QStringLiteral(
            "<interface name=\"org.kde.StatusNotifierItem\">"
            "<property name=\"Category\" type=\"s\" access=\"read\"/>"
            "<property name=\"Id\" type=\"s\" access=\"read\"/>"
            "<property name=\"Title\" type=\"s\" access=\"read\"/>"
            "<property name=\"Status\" type=\"s\" access=\"read\"/>"
            "<property name=\"WindowId\" type=\"i\" access=\"read\"/>"
            "<property name=\"IconName\" type=\"s\" access=\"read\"/>"
            "<property name=\"IconThemePath\" type=\"s\" access=\"read\"/>"
            "<property name=\"IconPixmap\" type=\"a(iiay)\" access=\"read\"/>"
            "<property name=\"OverlayIconName\" type=\"s\" access=\"read\"/>"
            "<property name=\"OverlayIconPixmap\" type=\"a(iiay)\" access=\"read\"/>"
            "<property name=\"AttentionIconName\" type=\"s\" access=\"read\"/>"
            "<property name=\"AttentionIconPixmap\" type=\"a(iiay)\" access=\"read\"/>"
            "<property name=\"AttentionMovieName\" type=\"s\" access=\"read\"/>"
            "<property name=\"ToolTip\" type=\"(sa(iiay)ss)\" access=\"read\"/>"
            "<property name=\"ItemIsMenu\" type=\"b\" access=\"read\"/>"
            "<property name=\"Menu\" type=\"o\" access=\"read\"/>"
            "<method name=\"ContextMenu\"><arg name=\"x\" type=\"i\" direction=\"in\"/><arg name=\"y\" type=\"i\" direction=\"in\"/></method>"
            "<method name=\"Activate\"><arg name=\"x\" type=\"i\" direction=\"in\"/><arg name=\"y\" type=\"i\" direction=\"in\"/></method>"
            "<method name=\"SecondaryActivate\"><arg name=\"x\" type=\"i\" direction=\"in\"/><arg name=\"y\" type=\"i\" direction=\"in\"/></method>"
            "<method name=\"Scroll\"><arg name=\"delta\" type=\"i\" direction=\"in\"/><arg name=\"orientation\" type=\"s\" direction=\"in\"/></method>"
            "<method name=\"ProvideXdgActivationToken\"><arg name=\"token\" type=\"s\" direction=\"in\"/></method>"
            "<signal name=\"NewTitle\"/><signal name=\"NewIcon\"/><signal name=\"NewAttentionIcon\"/>"
            "<signal name=\"NewOverlayIcon\"/><signal name=\"NewToolTip\"/><signal name=\"NewMenu\"/>"
            "<signal name=\"NewStatus\"><arg name=\"status\" type=\"s\"/></signal>"
            "</interface>");
    }

    QVariantMap properties() const
    {
        SniToolTip tip;
        tip.title = QStringLiteral("Lantern Audio");
        // (Desktops may read this as HTML, and a PC's name can be in it.)
        tip.text = window_text("trayTip", QString()).toHtmlEscaped();
        return {
            { QStringLiteral("Category"), QStringLiteral("ApplicationStatus") },
            { QStringLiteral("Id"), QStringLiteral("lantern-audio") },
            { QStringLiteral("Title"), QStringLiteral("Lantern Audio") },
            { QStringLiteral("Status"), QStringLiteral("Active") },
            { QStringLiteral("WindowId"), 0 },
            { QStringLiteral("IconName"), QString() },
            { QStringLiteral("IconThemePath"), QString() },
            { QStringLiteral("IconPixmap"), QVariant::fromValue(window_is("trayShowing") ? m_showing : window_is("trayWaiting") ? (window_is("trayMicOff") ? m_mutedWaiting : m_waiting) : window_is("trayMicOff") ? m_muted : m_pixmaps) },
            { QStringLiteral("OverlayIconName"), QString() },
            { QStringLiteral("OverlayIconPixmap"), QVariant::fromValue(SniPixmaps()) },
            { QStringLiteral("AttentionIconName"), QString() },
            { QStringLiteral("AttentionIconPixmap"), QVariant::fromValue(SniPixmaps()) },
            { QStringLiteral("AttentionMovieName"), QString() },
            { QStringLiteral("ToolTip"), QVariant::fromValue(tip) },
            { QStringLiteral("ItemIsMenu"), false },
            { QStringLiteral("Menu"), QVariant::fromValue(QDBusObjectPath(kMenuPath)) },
        };
    }

    bool handleMessage(const QDBusMessage& msg, const QDBusConnection& conn) override
    {
        const QString m = msg.member();
        const QVariantList a = msg.arguments();
        if (msg.interface() == kPropsIface)
            return handle_props(msg, conn, properties(), kItemIface);
        if (m == QLatin1String("Activate")) {
            call_window("toggleFromTray");
        } else if (m == QLatin1String("ContextMenu")) {
            // A tray that can't draw our menu itself asks us to show it.
            // A menu popped up from the tray can't work on Wayland, so bring
            // the window up instead; everything in the menu is in there too.
            call_window("showFromTray");
        } else if (m == QLatin1String("SecondaryActivate") || m == QLatin1String("Scroll")) {
            // Middle click and scrolling on the icon: nothing yet.
        } else if (m == QLatin1String("ProvideXdgActivationToken")) {
            // Wayland: the desktop's permission to raise our window on the
            // next click. Qt reads it when the window asks to be raised.
            if (!a.isEmpty())
                qputenv("XDG_ACTIVATION_TOKEN", a.at(0).toString().toUtf8());
        } else {
            return false;
        }
        conn.send(msg.createReply());
        return true;
    }

    static bool handle_props(const QDBusMessage& msg, const QDBusConnection& conn, const QVariantMap& props, const QString& iface)
    {
        const QVariantList a = msg.arguments();
        if (msg.member() == QLatin1String("GetAll")) {
            conn.send(msg.createReply(QVariant::fromValue(props)));
            return true;
        }
        if (msg.member() == QLatin1String("Get") && a.size() == 2) {
            const QString name = a.at(1).toString();
            if (a.at(0).toString() != iface || !props.contains(name)) {
                conn.send(msg.createErrorReply(QDBusError::UnknownProperty, QStringLiteral("No such property: ") + name));
                return true;
            }
            conn.send(msg.createReply(QVariant::fromValue(QDBusVariant(props.value(name)))));
            return true;
        }
        if (msg.member() == QLatin1String("Set")) {
            conn.send(msg.createErrorReply(QDBusError::PropertyReadOnly, QStringLiteral("Read-only")));
            return true;
        }
        return false;
    }

    SniPixmaps m_pixmaps = icon_pixmaps(""), m_muted = icon_pixmaps("muted-"), m_showing = icon_pixmaps("showing-"), m_waiting = icon_pixmaps("waiting-"), m_mutedWaiting = icon_pixmaps("muted-waiting-");
};

// ---- The tray menu (drawn by the desktop) --------------------------------

class TrayMenu : public QDBusVirtualObject {
public:
    QString introspect(const QString&) const override
    {
        return QStringLiteral(
            "<interface name=\"com.canonical.dbusmenu\">"
            "<property name=\"Version\" type=\"u\" access=\"read\"/>"
            "<property name=\"TextDirection\" type=\"s\" access=\"read\"/>"
            "<property name=\"Status\" type=\"s\" access=\"read\"/>"
            "<property name=\"IconThemePath\" type=\"as\" access=\"read\"/>"
            "<method name=\"GetLayout\"><arg name=\"parentId\" type=\"i\" direction=\"in\"/><arg name=\"recursionDepth\" type=\"i\" direction=\"in\"/>"
            "<arg name=\"propertyNames\" type=\"as\" direction=\"in\"/><arg name=\"revision\" type=\"u\" direction=\"out\"/>"
            "<arg name=\"layout\" type=\"(ia{sv}av)\" direction=\"out\"/></method>"
            "<method name=\"GetGroupProperties\"><arg name=\"ids\" type=\"ai\" direction=\"in\"/><arg name=\"propertyNames\" type=\"as\" direction=\"in\"/>"
            "<arg name=\"properties\" type=\"a(ia{sv})\" direction=\"out\"/></method>"
            "<method name=\"GetProperty\"><arg name=\"id\" type=\"i\" direction=\"in\"/><arg name=\"name\" type=\"s\" direction=\"in\"/>"
            "<arg name=\"value\" type=\"v\" direction=\"out\"/></method>"
            "<method name=\"Event\"><arg name=\"id\" type=\"i\" direction=\"in\"/><arg name=\"eventId\" type=\"s\" direction=\"in\"/>"
            "<arg name=\"data\" type=\"v\" direction=\"in\"/><arg name=\"timestamp\" type=\"u\" direction=\"in\"/></method>"
            "<method name=\"EventGroup\"><arg name=\"events\" type=\"a(isvu)\" direction=\"in\"/><arg name=\"idErrors\" type=\"ai\" direction=\"out\"/></method>"
            "<method name=\"AboutToShow\"><arg name=\"id\" type=\"i\" direction=\"in\"/><arg name=\"needUpdate\" type=\"b\" direction=\"out\"/></method>"
            "<method name=\"AboutToShowGroup\"><arg name=\"ids\" type=\"ai\" direction=\"in\"/><arg name=\"updatesNeeded\" type=\"ai\" direction=\"out\"/>"
            "<arg name=\"idErrors\" type=\"ai\" direction=\"out\"/></method>"
            "<signal name=\"ItemsPropertiesUpdated\"><arg name=\"updatedProps\" type=\"a(ia{sv})\"/><arg name=\"removedProps\" type=\"a(ias)\"/></signal>"
            "<signal name=\"LayoutUpdated\"><arg name=\"revision\" type=\"u\"/><arg name=\"parent\" type=\"i\"/></signal>"
            "<signal name=\"ItemActivationRequested\"><arg name=\"id\" type=\"i\"/><arg name=\"timestamp\" type=\"u\"/></signal>"
            "</interface>");
    }

    static QVariantMap item_props(int id)
    {
        switch (id) {
        case RootId:
            return { { QStringLiteral("children-display"), QStringLiteral("submenu") } };
        case ToggleId:
            return { { QStringLiteral("label"), window_text("trayToggleText", QStringLiteral("Show Lantern Audio")) } };
        case MicId:
            // (No Beacn mic, nothing to mute here.)
            return { { QStringLiteral("label"), window_text("trayMicText", QStringLiteral("Mute my mic")) },
                     { QStringLiteral("visible"), g_window && !g_window->property("trayMicText").toString().isEmpty() } };
        case ShowingId:
            return { { QStringLiteral("label"), window_text("trayStopText", QStringLiteral("Stop showing video")) },
                     { QStringLiteral("visible"), window_is("trayShowing") } };
        case DemoId: {
            const bool on = g_window && g_window->property("trayDemoOn").toBool();
            return { { QStringLiteral("label"), QStringLiteral("Demo mode") },
                     { QStringLiteral("toggle-type"), QStringLiteral("checkmark") },
                     { QStringLiteral("toggle-state"), on ? 1 : 0 } };
        }
        case SeparatorId:
            return { { QStringLiteral("type"), QStringLiteral("separator") } };
        case QuitId:
            return { { QStringLiteral("label"), QStringLiteral("Quit Lantern Audio") } };
        }
        return {};
    }

    static MenuLayout layout(int id)
    {
        MenuLayout m;
        m.id = id;
        m.props = item_props(id);
        if (id == RootId)
            for (int c : { ToggleId, MicId, ShowingId, DemoId, SeparatorId, QuitId })
                m.children << layout(c);
        return m;
    }

    static bool known(int id) { return id >= RootId && id <= ShowingId; }

    static bool click(int id)
    {
        if (id == ToggleId)
            call_window("toggleFromTray");
        else if (id == MicId)
            call_window("trayMuteMic");
        else if (id == ShowingId)
            call_window("trayStopShowing");
        else if (id == DemoId)
            call_window("trayToggleDemo");
        else if (id == QuitId)
            call_window("quitApp");
        else
            return known(id);
        return true;
    }

    bool handleMessage(const QDBusMessage& msg, const QDBusConnection& conn) override
    {
        const QString m = msg.member();
        const QVariantList a = msg.arguments();
        if (msg.interface() == kPropsIface) {
            const QVariantMap props {
                { QStringLiteral("Version"), uint(3) },
                { QStringLiteral("TextDirection"), QStringLiteral("ltr") },
                { QStringLiteral("Status"), QStringLiteral("normal") },
                { QStringLiteral("IconThemePath"), QStringList() },
            };
            return TrayItem::handle_props(msg, conn, props, kMenuIface);
        }
        if (m == QLatin1String("GetLayout")) {
            const int parent = a.value(0).toInt();
            if (!known(parent)) {
                conn.send(msg.createErrorReply(QDBusError::InvalidArgs, QStringLiteral("No such menu entry")));
                return true;
            }
            conn.send(msg.createReply({ QVariant::fromValue(g_revision), QVariant::fromValue(layout(parent)) }));
            return true;
        }
        if (m == QLatin1String("GetGroupProperties")) {
            MenuItemPropsList out;
            const QList<int> ids = qdbus_cast<QList<int>>(a.value(0));
            const QList<int> all { RootId, ToggleId, MicId, ShowingId, DemoId, SeparatorId, QuitId };
            for (int id : ids.isEmpty() ? all : ids)
                if (known(id))
                    out << MenuItemProps { id, item_props(id) };
            conn.send(msg.createReply(QVariant::fromValue(out)));
            return true;
        }
        if (m == QLatin1String("GetProperty")) {
            const QVariant v = item_props(a.value(0).toInt()).value(a.value(1).toString());
            if (!v.isValid())
                conn.send(msg.createErrorReply(QDBusError::InvalidArgs, QStringLiteral("No such property")));
            else
                conn.send(msg.createReply(QVariant::fromValue(QDBusVariant(v))));
            return true;
        }
        if (m == QLatin1String("Event")) {
            if (a.value(1).toString() == QLatin1String("clicked"))
                click(a.value(0).toInt());
            conn.send(msg.createReply());
            return true;
        }
        if (m == QLatin1String("EventGroup")) {
            QList<int> errors;
            const QDBusArgument arg = a.value(0).value<QDBusArgument>();
            arg.beginArray();
            while (!arg.atEnd()) {
                int id = 0;
                QString event;
                QDBusVariant data;
                uint ts = 0;
                arg.beginStructure();
                arg >> id >> event >> data >> ts;
                arg.endStructure();
                if (!known(id))
                    errors << id;
                else if (event == QLatin1String("clicked"))
                    click(id);
            }
            arg.endArray();
            conn.send(msg.createReply(QVariant::fromValue(errors)));
            return true;
        }
        if (m == QLatin1String("AboutToShow")) {
            // Labels follow the window (Show/Hide, demo tick), so always
            // tell the desktop to fetch them fresh.
            conn.send(msg.createReply(QVariant(true)));
            return true;
        }
        if (m == QLatin1String("AboutToShowGroup")) {
            const QList<int> ids = qdbus_cast<QList<int>>(a.value(0));
            QList<int> need, errors;
            for (int id : ids)
                (known(id) ? need : errors) << id;
            conn.send(msg.createReply({ QVariant::fromValue(need), QVariant::fromValue(errors) }));
            return true;
        }
        return false;
    }
};

TrayItem* g_item = nullptr;
TrayMenu* g_menu = nullptr;
QString g_service;

bool g_registered = false; // the tray service took our icon
QTimer* g_recheck = nullptr;

// Whether something is there to draw tray icons. The tray service can stay
// while the tray itself (Plasma's panel, for example) has gone or isn't up
// yet. Taken as there when the service doesn't say.
bool host_there()
{
    QDBusMessage call = QDBusMessage::createMethodCall(kWatcherService, QStringLiteral("/StatusNotifierWatcher"),
        kPropsIface, QStringLiteral("Get"));
    call.setArguments({ kWatcherService, QStringLiteral("IsStatusNotifierHostRegistered") });
    QDBusMessage reply = QDBusConnection::sessionBus().call(call, QDBus::Block, 1000);
    if (reply.type() != QDBusMessage::ReplyMessage || reply.arguments().isEmpty())
        return true;
    const QVariant v = qvariant_cast<QDBusVariant>(reply.arguments().constFirst()).variant();
    return v.typeId() == QMetaType::Bool ? v.toBool() : true;
}

// Look again whether the tray is there. A tray that left gets a few seconds
// to come back first (Plasma restarting), so a hidden window isn't popped up
// for nothing; with no tray, the window comes back (see Main.qml).
void recheck_host()
{
    if (g_registered)
        set_host(host_there());
}

void recheck_later(int ms)
{
    if (!g_recheck) {
        g_recheck = new QTimer(qApp);
        g_recheck->setSingleShot(true);
        QObject::connect(g_recheck, &QTimer::timeout, qApp, [] { recheck_host(); });
    }
    g_recheck->start(ms);
}

void register_with_watcher()
{
    QDBusMessage call = QDBusMessage::createMethodCall(kWatcherService, QStringLiteral("/StatusNotifierWatcher"),
        kWatcherService, QStringLiteral("RegisterStatusNotifierItem"));
    call.setArguments({ g_service });
    QDBusMessage reply = QDBusConnection::sessionBus().call(call, QDBus::Block, 3000);
    g_registered = reply.type() == QDBusMessage::ReplyMessage;
    if (!g_registered)
        set_host(false); // refused or timed out: no icon
    else if (host_there())
        set_host(true);
    else
        recheck_later(10000); // the tray may still be starting (at login)
}

bool on_kde()
{
    const QByteArray d = qgetenv("XDG_CURRENT_DESKTOP").toUpper();
    return d.contains("KDE");
}

} // namespace

extern "C" {

// Called once the app object exists and before the window is made. Picks our
// own tray when the desktop has a tray service (or is KDE, whose service may
// still be starting at login). Returns true for our own tray.
bool lantern_tray_prepare()
{
    if (qEnvironmentVariableIsSet("LANTERN_QT_TRAY"))
        return false; // for testing the fallback
    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected() || !bus.interface())
        return false;
    const bool watcher = bus.interface()->isServiceRegistered(kWatcherService);
    if (!watcher && !on_kde())
        return false;

    qDBusRegisterMetaType<SniPixmap>();
    qDBusRegisterMetaType<SniPixmaps>();
    qDBusRegisterMetaType<SniToolTip>();
    qDBusRegisterMetaType<MenuLayout>();
    qDBusRegisterMetaType<MenuItemProps>();
    qDBusRegisterMetaType<MenuItemPropsList>();
    qDBusRegisterMetaType<QList<int>>();

    g_item = new TrayItem;
    g_menu = new TrayMenu;
    if (!bus.registerVirtualObject(kItemPath, g_item) || !bus.registerVirtualObject(kMenuPath, g_menu))
        return false;
    g_service = QStringLiteral("org.kde.StatusNotifierItem-%1-1").arg(QCoreApplication::applicationPid());
    if (!bus.registerService(g_service))
        return false;
    g_kind = QStringLiteral("own");
    g_host = watcher;

    // Plasma restarting, or starting after us at login: register again.
    auto* w = new QDBusServiceWatcher(kWatcherService, bus, QDBusServiceWatcher::WatchForOwnerChange, qApp);
    QObject::connect(w, &QDBusServiceWatcher::serviceOwnerChanged, qApp, [](const QString&, const QString&, const QString& owner) {
        if (owner.isEmpty()) {
            g_registered = false;
            set_host(false);
        } else {
            register_with_watcher();
        }
    });
    // The tray itself coming and going while the service stays. (Signals go
    // to a timer's start(), which needs no slot of our own.)
    auto* found = new QTimer(qApp);
    found->setSingleShot(true);
    found->setInterval(0);
    QObject::connect(found, &QTimer::timeout, qApp, [] { recheck_host(); });
    bus.connect(kWatcherService, QStringLiteral("/StatusNotifierWatcher"), kWatcherService,
        QStringLiteral("StatusNotifierHostRegistered"), found, SLOT(start()));
    auto* lost = new QTimer(qApp);
    lost->setSingleShot(true);
    lost->setInterval(3000);
    QObject::connect(lost, &QTimer::timeout, qApp, [] { recheck_host(); });
    bus.connect(kWatcherService, QStringLiteral("/StatusNotifierWatcher"), kWatcherService,
        QStringLiteral("StatusNotifierHostUnregistered"), lost, SLOT(start()));
    return true;
}

// A small message from the desktop, for when the window isn't in front.
// Nothing waits for an answer; a desktop without messages shows none.
void lantern_tell(const char *title_utf8, const char *text_utf8)
{
    QDBusMessage m = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.Notifications"), QStringLiteral("/org/freedesktop/Notifications"),
        QStringLiteral("org.freedesktop.Notifications"), QStringLiteral("Notify"));
    // Names come from other PCs, and desktops read some HTML in the text.
    // The title is plain text everywhere, so it goes as it is.
    m.setArguments({ QStringLiteral("Lantern Audio"), 0u, QStringLiteral("lantern-audio"), QString::fromUtf8(title_utf8),
        QString::fromUtf8(text_utf8).toHtmlEscaped(), QStringList(), QVariantMap { { QStringLiteral("desktop-entry"), QGuiApplication::desktopFileName() } }, -1 });
    QDBusConnection::sessionBus().call(m, QDBus::NoBlock);
}

// "own" or "qt", for the window to read while it's being made.
const char* lantern_tray_kind() { return g_kind == QLatin1String("own") ? "own" : "qt"; }
bool lantern_tray_host() { return g_host; }

// Called once the window exists: hook it up and put the icon in the tray.
void lantern_tray_attach()
{
    if (g_kind != QLatin1String("own"))
        return;
    QWindow* win = find_window();
    g_window = win;
    if (win) {
        QObject::connect(win, &QWindow::visibleChanged, qApp, [] { menu_changed(); });
        // The mic muted or not, there or not: the words and the icon follow.
        // (The window's own signals only reach a real slot: a timer's.)
        auto* mic = new QTimer(win);
        mic->setSingleShot(true);
        mic->setInterval(0);
        QObject::connect(mic, &QTimer::timeout, qApp, [] {
            menu_changed();
            send_signal(kItemPath, kItemIface, QStringLiteral("NewIcon"));
            send_signal(kItemPath, kItemIface, QStringLiteral("NewToolTip"));
        });
        const QMetaMethod start = mic->metaObject()->method(mic->metaObject()->indexOfSlot("start()"));
        const QMetaObject* about = win->metaObject();
        for (const char* p : { "trayMicOff", "trayMicMuted", "trayMicText", "trayShowing", "trayWaiting", "trayTip" }) {
            const int at = about->indexOfProperty(p);
            if (at >= 0 && about->property(at).hasNotifySignal())
                QObject::connect(win, about->property(at).notifySignal(), mic, start);
        }
    }
    if (QDBusConnection::sessionBus().interface()->isServiceRegistered(kWatcherService)) {
        register_with_watcher();
    } else {
        g_registered = false;
        set_host(false);
    }
}

}

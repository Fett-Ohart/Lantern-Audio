// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Shortcut keys on an X11 desktop whose portal has none to offer (Linux
// Mint's Cinnamon, MATE, Xfce). The X server is asked for just the keys the
// person picked, so it sends us those and never anything else they type.
// XCB is there already, as Qt draws with it: its few functions are looked up
// while running, so nothing more is needed to build or install.
#ifndef _WIN32
#include <QtCore/QAbstractNativeEventFilter>
#include <QtCore/QCoreApplication>
#include <QtCore/QLibrary>
#include <QtCore/QList>
#include <QtGui/QGuiApplication>
#include <QtGui/QKeySequence>
#include <cstdint>
#include <cstdlib>
#include <cstring>

namespace {
struct Cookie { unsigned int sequence; };
struct Screens { const uint32_t* data; int rem; int index; }; // a screen starts with its root window
using Setup = const void* (*)(xcb_connection_t*);
using Roots = Screens (*)(const void*);
using Grab = Cookie (*)(xcb_connection_t*, uint8_t owner, uint32_t window, uint16_t mods, uint8_t key, uint8_t pointer, uint8_t keyboard);
using Ungrab = Cookie (*)(xcb_connection_t*, uint8_t key, uint32_t window, uint16_t mods);
using Check = void* (*)(xcb_connection_t*, Cookie);
using Flush = int (*)(xcb_connection_t*);

// X's names for the held keys. Caps Lock and Num Lock don't count, so a key
// is asked for with each mix of those two.
constexpr uint16_t kShift = 1, kCaps = 2, kCtrl = 4, kAlt = 8, kNum = 16, kSuper = 64;
constexpr uint16_t kHeld = kShift | kCtrl | kAlt | kSuper;
constexpr uint16_t kLocks[] = { 0, kCaps, kNum, kCaps | kNum };

struct Key { QByteArray id; uint8_t code; uint16_t mods; };
using PressedFn = void (*)(const char* id);

template <typename T> T read(const char* at) { T v; std::memcpy(&v, at, sizeof v); return v; }

class OwnKeys : public QAbstractNativeEventFilter {
public:
    bool ready()
    {
        if (m_root != 0)
            return true;
        auto* x = qApp ? qApp->nativeInterface<QNativeInterface::QX11Application>() : nullptr;
        m_bus = x ? x->connection() : nullptr;
        if (!m_bus)
            return false;
        QLibrary xcb(QStringLiteral("xcb"), 1);
        const auto setup = reinterpret_cast<Setup>(xcb.resolve("xcb_get_setup"));
        const auto roots = reinterpret_cast<Roots>(xcb.resolve("xcb_setup_roots_iterator"));
        m_grab = reinterpret_cast<Grab>(xcb.resolve("xcb_grab_key_checked"));
        m_ungrab = reinterpret_cast<Ungrab>(xcb.resolve("xcb_ungrab_key"));
        m_check = reinterpret_cast<Check>(xcb.resolve("xcb_request_check"));
        m_flush = reinterpret_cast<Flush>(xcb.resolve("xcb_flush"));
        if (!setup || !roots || !m_grab || !m_ungrab || !m_check || !m_flush)
            return false;
        const Screens s = roots(setup(m_bus));
        if (s.rem < 1 || !s.data)
            return false;
        m_root = *s.data;
        qApp->installNativeEventFilter(this);
        return true;
    }

    // Listen for one more. False when another program has that key.
    bool add(const Key& k)
    {
        Cookie asked[4];
        for (int i = 0; i < 4; i++)
            asked[i] = m_grab(m_bus, 1, m_root, k.mods | kLocks[i], k.code, 1, 1);
        bool ok = true;
        for (const Cookie& c : asked) {
            if (void* e = m_check(m_bus, c)) {
                std::free(e);
                ok = false;
            }
        }
        if (ok)
            m_keys.append(k);
        else
            drop(k);
        return ok;
    }

    void clear()
    {
        for (const Key& k : std::as_const(m_keys))
            drop(k);
        m_keys.clear();
    }

    bool nativeEventFilter(const QByteArray& type, void* message, qintptr*) override
    {
        if (m_keys.isEmpty() || type != "xcb_generic_event_t")
            return false;
        // A key press (2) or release (3): which key, when, where, what's held.
        const char* e = static_cast<const char*>(message);
        const uint8_t kind = uint8_t(e[0]) & 0x7f;
        if (kind != 2 && kind != 3)
            return false;
        const uint8_t code = uint8_t(e[1]);
        const auto time = read<uint32_t>(e + 4), window = read<uint32_t>(e + 12);
        const uint16_t mods = read<uint16_t>(e + 28) & kHeld;
        if (window != m_root)
            return false;
        if (kind == 3) {
            m_up = time;
            m_last = code;
            return true;
        }
        // A key held down lets go and presses again by itself, at the same
        // moment: that's still one press.
        if (code == m_last && time - m_up < 3)
            return true;
        m_last = 0;
        for (const Key& k : std::as_const(m_keys)) {
            if (k.code == code && k.mods == mods && pressed) {
                pressed(QByteArray(k.id).constData());
                break;
            }
        }
        return true;
    }

    PressedFn pressed = nullptr;

private:
    void drop(const Key& k)
    {
        for (const uint16_t l : kLocks)
            m_ungrab(m_bus, k.code, m_root, k.mods | l);
        m_flush(m_bus);
    }

    xcb_connection_t* m_bus = nullptr;
    uint32_t m_root = 0;
    uint32_t m_up = 0;
    uint8_t m_last = 0;
    QList<Key> m_keys;
    Grab m_grab = nullptr;
    Ungrab m_ungrab = nullptr;
    Check m_check = nullptr;
    Flush m_flush = nullptr;
};

OwnKeys& own()
{
    static auto* k = new OwnKeys; // as long as the app
    return *k;
}
} // namespace

extern "C" {

bool lantern_own_keys_possible() { return own().ready(); }

void lantern_own_keys_clear()
{
    if (own().ready())
        own().clear();
}

// `held` is Qt's keyboard modifiers.
bool lantern_own_keys_add(const char* id, int code, unsigned held, void (*pressed)(const char*))
{
    if (!own().ready() || code < 8 || code > 255)
        return false;
    uint16_t mods = 0;
    if (held & Qt::ShiftModifier) mods |= kShift;
    if (held & Qt::ControlModifier) mods |= kCtrl;
    if (held & Qt::AltModifier) mods |= kAlt;
    if (held & Qt::MetaModifier) mods |= kSuper;
    own().pressed = pressed;
    return own().add({ QByteArray(id), uint8_t(code), mods });
}

#else
#include <QtCore/QAbstractNativeEventFilter>
#include <QtCore/QCoreApplication>
#include <QtCore/QList>
#include <QtGui/QKeySequence>
#include <cstring>
#include <windows.h>

// PawOS: the system is asked for just the picked keys here too.
namespace {
using PressedFn = void (*)(const char* id);

class OwnKeys : public QAbstractNativeEventFilter {
public:
    void clear()
    {
        for (int i = 0; i < m_ids.size(); i++)
            UnregisterHotKey(nullptr, i + 1);
        m_ids.clear();
    }

    // False when another program has that key.
    bool add(const char* id, int code, UINT mods)
    {
        if (!m_listens) {
            qApp->installNativeEventFilter(this);
            m_listens = true;
        }
        // (Numbered as on X11: src/shortcut_keys.rs, key_code.)
        const UINT scan = code >= 136 ? 0xE000u | UINT(code - 136) : UINT(code - 8);
        const UINT key = MapVirtualKeyW(scan, MAPVK_VSC_TO_VK_EX);
        if (!key || !RegisterHotKey(nullptr, int(m_ids.size()) + 1, mods | MOD_NOREPEAT, key))
            return false;
        m_ids.append(QByteArray(id));
        return true;
    }

    bool nativeEventFilter(const QByteArray&, void* message, qintptr*) override
    {
        const auto* m = static_cast<const MSG*>(message);
        if (!m || m->message != WM_HOTKEY || m->hwnd || m->wParam < 1 || m->wParam > WPARAM(m_ids.size()))
            return false;
        if (pressed)
            pressed(QByteArray(m_ids.at(int(m->wParam) - 1)).constData());
        return true;
    }

    PressedFn pressed = nullptr;

private:
    QList<QByteArray> m_ids;
    bool m_listens = false;
};

OwnKeys& own()
{
    static auto* k = new OwnKeys; // as long as the app
    return *k;
}
} // namespace

extern "C" {

bool lantern_own_keys_possible() { return qApp != nullptr; }
void lantern_own_keys_clear() { own().clear(); }

// `code` is Windows' number for the key, `held` Qt's keyboard modifiers.
bool lantern_own_keys_add(const char* id, int code, unsigned held, void (*pressed)(const char*))
{
    if (!qApp || code < 1 || code > 254)
        return false;
    UINT mods = 0;
    if (held & Qt::ShiftModifier) mods |= MOD_SHIFT;
    if (held & Qt::ControlModifier) mods |= MOD_CONTROL;
    if (held & Qt::AltModifier) mods |= MOD_ALT;
    if (held & Qt::MetaModifier) mods |= MOD_WIN;
    own().pressed = pressed;
    return own().add(id, code, mods);
}

#endif

// What the key is called, like "Ctrl+Shift+F9". Gives how long it is.
int lantern_own_keys_name(int key, unsigned held, char* out, int room)
{
    const unsigned mods = held & (Qt::ShiftModifier | Qt::ControlModifier | Qt::AltModifier | Qt::MetaModifier);
    const QByteArray name = QKeySequence(int(mods) | key).toString(QKeySequence::NativeText).toUtf8();
    if (name.size() > room)
        return 0;
    std::memcpy(out, name.constData(), size_t(name.size()));
    return int(name.size());
}

}

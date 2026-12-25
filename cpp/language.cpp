// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// The app's words in other languages, through Qt's own translations
// (src/lang.rs picks the language).
#include <QtCore/QCoreApplication>
#include <QtCore/QTranslator>
#include <cstring>

extern "C" {

// Use this translation file (.qm) from now on. Called once, before the
// window is made.
bool lantern_language_load(const char* path)
{
    auto* t = new QTranslator(qApp);
    if (t->load(QString::fromUtf8(path)) && QCoreApplication::installTranslator(t))
        return true;
    delete t;
    return false;
}

// One of the texts in the Rust code, in the language picked; the same text
// when there's no translation. Writes at most `room` bytes and gives back
// the length, or 0 when it doesn't fit.
size_t lantern_translate(const char* text, char* out, size_t room)
{
    const QByteArray t = QCoreApplication::translate("Lantern", text).toUtf8();
    if (size_t(t.size()) > room)
        return 0;
    std::memcpy(out, t.constData(), size_t(t.size()));
    return size_t(t.size());
}

}

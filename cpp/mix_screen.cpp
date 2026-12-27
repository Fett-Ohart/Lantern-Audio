// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// Draws what a Beacn Mix's or Mix Create's screen shows. Our own design, in
// the same colours and font as the app's style. src/mix_surface.rs says what
// goes on it; this file only draws one part at a time.
//
// The parts of the 800 by 480 screen: four columns (one per knob, 200 by
// 416), a strip along the bottom (800 by 64), and a small level meter inside
// each column, sent on its own so moving levels stay cheap.
#include <QtCore/QHash>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QMutex>
#include <QtGui/QFontMetricsF>
#include <QtGui/QImage>
#include <QtGui/QPainter>
#include <QtGui/QPainterPath>
#include <QtQml/QQmlEngine>
#include <QtQuick/QQuickImageProvider>
#include <cstdlib>
#include <cstring>

namespace {

struct Palette {
    QColor bg, panel, border, text, dim, faint, accent, accent2, mute, track, onAccent, meterLo, meterHi;
    QString font;
    double radius;
};

QColor colour(const QJsonObject& o, const char* key, const char* fallback)
{
    QColor c(o.value(QLatin1String(key)).toString());
    return c.isValid() ? c : QColor(QLatin1String(fallback));
}

Palette palette(const QJsonObject& o)
{
    Palette p;
    p.bg = colour(o, "bg", "#0b1024");
    p.panel = colour(o, "panel", "#12ffffff");
    p.border = colour(o, "border", "#22ffffff");
    p.text = colour(o, "text", "#eef0ff");
    p.dim = colour(o, "dim", "#a6acd6");
    p.faint = colour(o, "faint", "#9196b8");
    p.accent = colour(o, "accent", "#3fe0ff");
    p.accent2 = colour(o, "accent2", "#ff5fd2");
    p.mute = colour(o, "mute", "#ff4f7b");
    p.track = colour(o, "track", "#55000000");
    p.onAccent = colour(o, "onAccent", "#0b1024");
    p.meterLo = colour(o, "meterLo", "#3fe0ff");
    p.meterHi = colour(o, "meterHi", "#ff5fd2");
    p.font = o.value(QLatin1String("font")).toString(QStringLiteral("Manrope"));
    p.radius = qBound(0.0, o.value(QLatin1String("radius")).toDouble(16), 24.0);
    // The screen itself isn't see-through.
    p.bg.setAlpha(255);
    return p;
}

QFont font(const Palette& p, int px, int weight)
{
    QFont f(p.font);
    f.setPixelSize(px);
    f.setWeight(QFont::Weight(weight));
    return f;
}

// Text on one line, shortened with "…" when it doesn't fit.
void line(QPainter& g, const QFont& f, const QColor& c, const QRectF& r, int align, const QString& text)
{
    g.setFont(f);
    g.setPen(c);
    g.drawText(r, align | Qt::AlignVCenter | Qt::TextSingleLine, QFontMetricsF(f).elidedText(text, Qt::ElideRight, r.width()));
}

void pill(QPainter& g, const QRectF& r, const QColor& fill, const QColor& edge)
{
    g.setPen(edge.isValid() ? QPen(edge, 1.5) : QPen(Qt::NoPen));
    g.setBrush(fill.isValid() ? QBrush(fill) : QBrush(Qt::NoBrush));
    g.drawRoundedRect(r, r.height() / 2, r.height() / 2);
}

// Black or white, whichever reads better on `c`.
QColor ink(const QColor& c)
{
    return 0.299 * c.redF() + 0.587 * c.greenF() + 0.114 * c.blueF() > 0.55 ? QColor(0x10, 0x12, 0x18) : QColor(Qt::white);
}

const QRectF kMeter(16, 250, 168, 16);

void drawColumn(QPainter& g, const QJsonObject& o, const Palette& p)
{
    const QRectF card(6, 8, 188, 402);
    g.setPen(QPen(p.border, 1));
    g.setBrush(p.panel);
    g.drawRoundedRect(card, p.radius, p.radius);
    if (o.value(QLatin1String("empty")).toBool()) {
        line(g, font(p, 15, QFont::Medium), p.faint, card, Qt::AlignHCenter, QStringLiteral("No channel"));
        return;
    }
    const QColor c = colour(o, "color", "#3fe0ff");
    const bool off = o.value(QLatin1String("off")).toBool();
    const int pct = qBound(0, o.value(QLatin1String("pct")).toInt(), 100);

    // The channel's colour band and name.
    g.setPen(Qt::NoPen);
    g.setBrush(c);
    g.drawRoundedRect(QRectF(22, 20, 156, 6), 3, 3);
    const bool lock = o.value(QLatin1String("lock")).toBool();
    line(g, font(p, 21, QFont::DemiBold), p.text, QRectF(lock ? 34 : 16, 32, lock ? 132 : 168, 32), Qt::AlignHCenter, o.value(QLatin1String("name")).toString());
    if (lock) {
        // A small padlock: this knob stays on every page.
        g.setBrush(p.dim);
        g.drawRoundedRect(QRectF(168, 46, 13, 10), 2, 2);
        g.setBrush(Qt::NoBrush);
        g.setPen(QPen(p.dim, 2));
        g.drawArc(QRectF(170.5, 39, 8, 13), 0, 180 * 16);
    }

    // The level as a ring, open at the bottom.
    const QRectF ring(38, 82, 124, 124);
    QPen pen(p.track, 14);
    pen.setCapStyle(Qt::RoundCap);
    g.setBrush(Qt::NoBrush);
    g.setPen(pen);
    g.drawArc(ring, 225 * 16, -270 * 16);
    if (pct > 0) {
        pen.setColor(off ? p.faint : c);
        g.setPen(pen);
        g.drawArc(ring, 225 * 16, -270 * 16 * pct / 100);
    }
    line(g, font(p, 38, QFont::Bold), off ? p.dim : p.text, QRectF(40, 116, 120, 46), Qt::AlignHCenter, QString::number(pct));
    line(g, font(p, 15, QFont::Medium), p.dim, QRectF(40, 158, 120, 20), Qt::AlignHCenter, QStringLiteral("%"));

    // The other mix, when it's set apart from the one being turned.
    const QString other = o.value(QLatin1String("other")).toString();
    if (!other.isEmpty())
        line(g, font(p, 16, QFont::Medium), p.dim, QRectF(14, 220, 172, 22), Qt::AlignHCenter, other);

    if (o.value(QLatin1String("meter")).toBool()) {
        g.setPen(Qt::NoPen);
        g.setBrush(p.track);
        g.drawRoundedRect(kMeter.adjusted(0, 3, 0, -3), 3, 3);
    }

    // Where it's muted.
    const QString muted = o.value(QLatin1String("muted")).toString();
    if (!muted.isEmpty()) {
        const bool strong = o.value(QLatin1String("strong")).toBool();
        const QRectF r(16, 284, 168, 36);
        pill(g, r, strong ? p.mute : QColor(), strong ? QColor() : p.dim);
        line(g, font(p, 16, QFont::DemiBold), strong ? ink(p.mute) : p.dim, r.adjusted(10, 0, -10, 0), Qt::AlignHCenter, muted);
    }

    // What the button under this knob does (Mix Create only).
    const QString button = o.value(QLatin1String("button")).toString();
    if (!button.isEmpty()) {
        const bool on = o.value(QLatin1String("buttonOn")).toBool();
        line(g, font(p, 15, QFont::DemiBold), on ? p.mute : p.dim, QRectF(14, 344, 172, 24), Qt::AlignHCenter, button);
        g.setPen(Qt::NoPen);
        g.setBrush(on ? p.mute : c);
        g.drawRoundedRect(QRectF(70, 376, 60, 8), 4, 4);
    }
}

void drawFoot(QPainter& g, const QJsonObject& o, const Palette& p)
{
    const QString note = o.value(QLatin1String("note")).toString();
    const QString left = o.value(QLatin1String("left")).toString();
    const QString right = o.value(QLatin1String("right")).toString();
    const int pages = qBound(1, o.value(QLatin1String("pages")).toInt(1), 9);
    const int page = o.value(QLatin1String("page")).toInt();
    // The page just turned to, for a moment.
    const QString say = o.value(QLatin1String("say")).toString();
    if (!say.isEmpty()) {
        const QFont f = font(p, 22, QFont::Bold);
        const double w = qMin(760.0, QFontMetricsF(f).horizontalAdvance(say) + 60);
        pill(g, QRectF(400 - w / 2, 10, w, 44), p.accent, QColor());
        line(g, f, ink(p.accent), QRectF(420 - w / 2, 10, w - 40, 44), Qt::AlignHCenter, say);
        return;
    }
    if (!note.isEmpty()) {
        line(g, font(p, 18, QFont::DemiBold), p.accent2, QRectF(20, 10, 760, 44), Qt::AlignHCenter, note);
        return;
    }
    line(g, font(p, 18, QFont::Medium), p.dim, QRectF(20, 10, 300, 44), Qt::AlignLeft, left);
    if (pages > 1) {
        const double start = 400 - (pages - 1) * 11.0;
        g.setPen(Qt::NoPen);
        for (int i = 0; i < pages; ++i) {
            QColor other = p.dim;
            other.setAlphaF(0.45f);
            g.setBrush(i == page ? p.accent : other);
            g.drawEllipse(QPointF(start + i * 22, 32), i == page ? 7 : 5, i == page ? 7 : 5);
        }
    }
    if (!right.isEmpty()) {
        const bool stream = o.value(QLatin1String("stream")).toBool();
        const QColor c = stream ? p.accent2 : p.accent;
        const QFont f = font(p, 17, QFont::DemiBold);
        const double w = qMin(300.0, QFontMetricsF(f).horizontalAdvance(right) + 36);
        const QRectF r(780 - w, 14, w, 36);
        pill(g, r, stream ? c : QColor(), c);
        line(g, f, stream ? ink(c) : c, r.adjusted(14, 0, -14, 0), Qt::AlignHCenter, right);
    }
}

void drawMeter(QPainter& g, const QJsonObject& o, const Palette& p)
{
    // Blocks, so a level only needs sending when it reaches the next one.
    const int of = qMax(1, o.value(QLatin1String("of")).toInt(24));
    const int lit = qBound(0, o.value(QLatin1String("lit")).toInt(), of);
    g.setPen(Qt::NoPen);
    g.fillRect(QRectF(0, 0, 200, 200), p.bg);
    g.fillRect(QRectF(0, 0, 200, 200), p.panel);
    const double w = kMeter.width() / of;
    for (int i = 0; i < of; ++i) {
        g.setBrush(i >= lit ? p.track : i > of * 5 / 6 ? p.meterHi : p.meterLo);
        g.drawRect(QRectF(i * w, 3, w - 2, 10));
    }
}

QImage draw(const QJsonObject& o)
{
    const QString kind = o.value(QLatin1String("kind")).toString();
    const Palette p = palette(o.value(QLatin1String("pal")).toObject());
    const QSize size = kind == QLatin1String("column") ? QSize(200, 416) : kind == QLatin1String("foot") ? QSize(800, 64) : kind == QLatin1String("meter") ? kMeter.size().toSize() : QSize();
    if (size.isEmpty())
        return {};
    QImage img(size, QImage::Format_RGB32);
    img.fill(p.bg);
    QPainter g(&img);
    g.setRenderHints(QPainter::Antialiasing | QPainter::TextAntialiasing);
    if (kind == QLatin1String("column"))
        drawColumn(g, o, p);
    else if (kind == QLatin1String("foot"))
        drawFoot(g, o, p);
    else
        drawMeter(g, o, p);
    g.end();
    return img;
}

// The picture's spots as red, green and blue bytes, row by row, copied into
// memory the caller frees. src/mix_jpeg.rs packs them for the device.
bool copy_out(const QImage& img, unsigned char** out, int* w, int* h)
{
    const QImage rgb = img.convertToFormat(QImage::Format_RGB888);
    if (rgb.isNull())
        return false;
    const size_t row = size_t(rgb.width()) * 3;
    *out = static_cast<unsigned char*>(std::malloc(row * size_t(rgb.height())));
    if (!*out)
        return false;
    for (int y = 0; y < rgb.height(); ++y)
        std::memcpy(*out + row * size_t(y), rgb.constScanLine(y), row);
    *w = rgb.width();
    *h = rgb.height();
    return true;
}

QMutex g_lock;
QHash<QString, QImage>& kept()
{
    static QHash<QString, QImage> k;
    return k;
}

class MixPictures : public QQuickImageProvider {
public:
    MixPictures() : QQuickImageProvider(QQuickImageProvider::Image) {}
    QImage requestImage(const QString& id, QSize* size, const QSize&) override
    {
        // "device/part?change" (the change number only makes it load again).
        QMutexLocker hold(&g_lock);
        QImage img = kept().value(id.section(QLatin1Char('?'), 0, 0));
        if (img.isNull()) {
            img = QImage(1, 1, QImage::Format_ARGB32);
            img.fill(Qt::transparent);
        }
        if (size)
            *size = img.size();
        return img;
    }
};

}

extern "C" {

bool lantern_mix_draw(const char* keep_as, const char* json, unsigned char** out, int* w, int* h)
{
    const QJsonDocument doc = QJsonDocument::fromJson(QByteArray(json));
    if (!doc.isObject())
        return false;
    const QImage img = draw(doc.object());
    if (!copy_out(img, out, w, h))
        return false;
    if (keep_as && *keep_as) {
        QMutexLocker hold(&g_lock);
        kept().insert(QString::fromUtf8(keep_as), img);
    }
    return true;
}

void lantern_mix_free(unsigned char* p) { std::free(p); }

void lantern_mix_forget(const char* prefix)
{
    const QString start = QString::fromUtf8(prefix);
    QMutexLocker hold(&g_lock);
    for (auto it = kept().begin(); it != kept().end();)
        it = it.key().startsWith(start) ? kept().erase(it) : std::next(it);
}

void lantern_mix_add_pictures(void* engine)
{
    // The engine owns the provider.
    static_cast<QQmlEngine*>(engine)->addImageProvider(QStringLiteral("mixscreen"), new MixPictures);
}

}

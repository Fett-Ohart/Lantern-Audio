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
#include <QtCore/QJsonArray>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QMutex>
#include <QtGui/QFontMetricsF>
#include <QtGui/QImage>
#include <QtGui/QPainter>
#include <QtGui/QPainterPath>
#include <QtQml/QQmlEngine>
#include <QtQuick/QQuickImageProvider>
#include <cmath>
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

// ---- The greeting (src/mix_greeting.rs) --------------------------------
// A small flame flickers, our lantern (assets/lantern.svg, without its tile)
// drops in beside it, gulps it down, lights up and hops to the middle. Drawn
// on the two middle columns, 400 by 416, from the time alone.

QColor faded(QColor c, double a)
{
    c.setAlphaF(float(c.alphaF() * qBound(0.0, a, 1.0)));
    return c;
}

// 0 before `from`, 1 after `to`, and evenly or softly in between.
double part(double t, double from, double to) { return qBound(0.0, (t - from) / (to - from), 1.0); }
double soft(double x) { return x * x * (3 - 2 * x); }
double mix(double a, double b, double x) { return a + (b - a) * x; }

void glowAt(QPainter& g, const QPointF& c, double r, const QColor& tint, double strength)
{
    if (strength <= 0)
        return;
    QRadialGradient light(c, r);
    light.setColorAt(0, faded(tint, 0.75 * strength));
    light.setColorAt(0.35, faded(tint, 0.36 * strength));
    light.setColorAt(0.7, faded(tint, 0.10 * strength));
    light.setColorAt(1, faded(tint, 0));
    g.setPen(Qt::NoPen);
    g.setBrush(light);
    g.drawEllipse(c, r, r);
}

// The icon's flame, standing on (0, 0), 13 high at scale 1. `lean` bends its tip.
void drawFlame(QPainter& g, const Palette& p, double lean)
{
    QPainterPath flame(QPointF(lean, -13));
    flame.cubicTo(4 + lean * 0.4, -8, 4, -4, 0, 0);
    flame.cubicTo(-4, -4, -4 + lean * 0.4, -8, lean, -13);
    g.setPen(Qt::NoPen);
    g.setBrush(p.accent2);
    g.drawPath(flame);
    QPainterPath heart(QPointF(lean * 0.6, -9));
    heart.cubicTo(2 + lean * 0.3, -6, 2, -4, 0, -2);
    heart.cubicTo(-2, -4, -2 + lean * 0.3, -6, lean * 0.6, -9);
    g.setBrush(QColor(0xff, 0xe3, 0xf6));
    g.drawPath(heart);
}

void drawScene(QPainter& g, const Palette& p, double t)
{
    constexpr double kFloor = 322, kSize = 5; // the icon's measures times this
    const double flicker = std::sin(t * 0.021) * 0.6 + std::sin(t * 0.047) * 0.4;

    // The lantern: where it stands, how squashed and how tilted it is.
    double x = 284, up = 0, tall = 1, tilt = 0;
    if (t < 760) {
        const double fall = part(t, 500, 760);
        up = 360 * (1 - fall * fall);
        tall = 1 + 0.14 * fall;
    } else if (t < 1140) {
        // Plop: flat at once, then it wobbles out.
        const double w = t - 760;
        tall = 1 - 0.36 * std::exp(-w / 130) * std::cos(w * 0.021);
        tilt = 5 * std::exp(-w / 180) * std::sin(w * 0.021);
    }
    const double back = soft(part(t, 1120, 1240)), over = soft(part(t, 1240, 1370)), upright = soft(part(t, 1450, 1580));
    tilt += (8 * back - 30 * over) * (1 - upright);
    const double lid = soft(part(t, 1140, 1260)) * (1 - soft(part(t, 1440, 1490)));
    // The gulp goes down, and it lights up.
    if (t >= 1450 && t < 1800)
        tall = 1 - 0.20 * std::sin(part(t, 1450, 1620) * M_PI) + 0.09 * std::sin(part(t, 1600, 1800) * M_PI);
    const double hop = part(t, 1580, 1800);
    x = mix(x, 200, soft(hop));
    up += 34 * std::sin(hop * M_PI);
    if (t >= 1800)
        tall = 1 - 0.10 * std::exp(-(t - 1800) / 70) * std::cos((t - 1800) * 0.03);
    double lit = soft(part(t, 1540, 1840));
    if (t > 1840)
        lit = 0.95 + 0.05 * flicker;

    QTransform body;
    body.translate(x, kFloor - up);
    body.scale(kSize / std::sqrt(tall), kSize * tall);
    // Tilting, it stands on the edge of its foot on that side.
    const double edge = tilt < 0 ? -13 : 13;
    body.translate(edge, 0);
    body.rotate(tilt);
    body.translate(-edge, 0);
    // From here on in the icon's measures, standing on (0, 0).
    const QPointF wick(0, -9), inside = body.map(wick), mouth = body.map(QPointF(-5, -36));

    glowAt(g, body.map(QPointF(0, -15)), 100 + 62 * lit, p.accent, lit);

    // The flame, free until it's gulped. It ducks when the lantern lands.
    const double swallow = part(t, 1330, 1470);
    const double grown = soft(part(t, 0, 200));
    if (swallow < 1) {
        const double duck = t > 740 ? 0.45 * std::exp(-std::pow((t - 800) / 90, 2)) : 0;
        const QPointF start(142, kFloor);
        // Up in a curve to the open lid, then down inside.
        const double a = part(swallow, 0, 0.7), b = part(swallow, 0.7, 1);
        const QPointF bend(143, mouth.y() - 30);
        QPointF at = start * ((1 - a) * (1 - a)) + bend * (2 * a * (1 - a)) + mouth * (a * a);
        at = at * (1 - b) + inside * b;
        const double size = kSize * grown * mix(1, 0.8, swallow);
        const double high = (1 + 0.07 * flicker) * (1 - duck) * (1 + 0.35 * std::sin(swallow * M_PI));
        glowAt(g, at - QPointF(0, 30), 95, p.accent2, grown * (0.42 + 0.06 * flicker) * (1 - swallow));
        g.save();
        g.translate(at);
        g.scale(size * (2 - high), size * high);
        // Uneasy about what's coming down, and then about what's looking.
        drawFlame(g, p, 1.3 * flicker - 2.2 * part(t, 700, 800) * (1 - part(t, 1240, 1330)) + 3 * part(t, 1240, 1330));
        g.restore();
    }
    if (t < 500)
        return;

    g.save();
    g.setTransform(body, true);
    // Solid, so its pieces don't show through each other.
    const double seen = 0.60 + 0.40 * lit;
    const QColor frame = QColor::fromRgbF(float(mix(p.bg.redF(), p.text.redF(), seen)), float(mix(p.bg.greenF(), p.text.greenF(), seen)), float(mix(p.bg.blueF(), p.text.blueF(), seen)));
    // The lid with its handle, hinged on the side away from the flame.
    g.save();
    g.translate(10, -27);
    g.rotate(58 * lid);
    g.translate(-10, 27);
    QPen handle(frame, 3);
    handle.setCapStyle(Qt::RoundCap);
    g.setPen(handle);
    g.setBrush(Qt::NoBrush);
    g.drawArc(QRectF(-8, -40, 16, 14), 0, 180 * 16);
    g.setPen(Qt::NoPen);
    g.setBrush(frame);
    g.drawRoundedRect(QRectF(-10, -32, 20, 5), 2, 2);
    g.restore();
    // The glass, open at the top, and the flame once it's in there.
    QPainterPath glass;
    glass.moveTo(-9, -27);
    glass.lineTo(-12, -5);
    glass.lineTo(12, -5);
    glass.lineTo(9, -27);
    QPen rim(frame, 2.5);
    rim.setJoinStyle(Qt::RoundJoin);
    rim.setCapStyle(Qt::RoundCap);
    g.setPen(rim);
    g.setBrush(faded(p.accent, 0.06 + 0.20 * lit));
    g.drawPath(glass);
    if (swallow >= 1) {
        const double size = mix(0.8, 1, lit), high = 1 + 0.06 * flicker;
        g.save();
        g.translate(wick);
        g.scale(size * (2 - high), size * high);
        drawFlame(g, p, 0.7 * flicker);
        g.restore();
    }
    g.setPen(Qt::NoPen);
    g.setBrush(frame);
    g.drawRoundedRect(QRectF(-13, -5, 26, 5), 2, 2);
    g.restore();
}

// `img` see-through by `much` (0 to 1) on the background.
QImage through(const QImage& img, double much, const Palette& p)
{
    QImage all(img.size(), QImage::Format_RGB32);
    all.fill(p.bg);
    QPainter g(&all);
    g.setOpacity(much);
    g.drawImage(0, 0, img);
    return all;
}

QImage draw(const QJsonObject& o);

QImage drawGreeting(const QJsonObject& o, const Palette& p, double mixer)
{
    QImage scene(400, 416, QImage::Format_RGB32);
    scene.fill(p.bg);
    {
        QPainter g(&scene);
        g.setRenderHint(QPainter::Antialiasing);
        drawScene(g, p, qBound(0, o.value(QLatin1String("at")).toInt(), 10000));
    }
    const QJsonArray under = o.value(QLatin1String("under")).toArray();
    if (mixer > 0 && under.size() == 2) {
        QPainter g(&scene);
        g.setOpacity(mixer);
        g.drawImage(0, 0, draw(under.at(0).toObject()));
        g.drawImage(200, 0, draw(under.at(1).toObject()));
    }
    return scene;
}

QImage draw(const QJsonObject& o)
{
    const QString kind = o.value(QLatin1String("kind")).toString();
    const Palette p = palette(o.value(QLatin1String("pal")).toObject());
    // During the greeting: how far the mixer has come through.
    const double mixer = qBound(0, o.value(QLatin1String("mixer")).toInt(), 100) / 100.0;
    if (kind == QLatin1String("greeting"))
        return drawGreeting(o, p, mixer);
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
    if (o.contains(QLatin1String("mixer")))
        return through(img, mixer, p);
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

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//
// Sound levels for the meters (stage 6), read straight from PipeWire.
//
// One small capture stream per meter listens to a channel (a sink's monitor)
// or a mic, mixed down to one channel, and keeps the loudest sample since
// the meters last looked. The streams are passive, so they never keep a
// device awake, and they never move to another device if theirs goes away
// (a meter showing the wrong sound would be worse than a still one). Where
// the session manager joins one to another node anyway, its sound doesn't
// count, and it's opened again until it's on its own (see pw_watch.h).
//
// PipeWire is opened at run time (dlopen), not linked, so Lantern Audio
// still starts on a computer without PipeWire; the meters just stay still.
// Only PipeWire's headers are needed to build this file. If they aren't
// installed, build.rs leaves LANTERN_HAVE_PIPEWIRE undefined and the
// functions below do nothing.

#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

extern "C" {
void *lantern_meters_new(void);
int lantern_meters_set(void *handle, std::size_t count, const char *const *names, const unsigned char *capture_sink);
void lantern_meters_read(void *handle, float *out, std::size_t count);
void lantern_meters_free(void *handle);
}

#if defined(_WIN32)
// PawOS: src/paw_streams.rs has these.
#elif !defined(LANTERN_HAVE_PIPEWIRE)

void *lantern_meters_new(void) { return nullptr; }
int lantern_meters_set(void *, std::size_t, const char *const *, const unsigned char *) { return -1; }
void lantern_meters_read(void *, float *out, std::size_t count) {
    for (std::size_t i = 0; i < count; i++) out[i] = 0.0f;
}
void lantern_meters_free(void *) {}

#else

#include <chrono>

#include "pw_api.h"
#include "pw_watch.h"

namespace {

using lantern_pw::Api;
using lantern_pw::api;

struct Slot {
    std::string name;
    bool sink = false;
    // A mic something else keeps awake: listen as an app does.
    bool awake = false;
    pw_stream *stream = nullptr;
    // The loudest sample since the last read, as raw float bits.
    std::atomic<std::uint32_t> peak{0};
    // Set by PipeWire's thread when the stream stopped (its device went).
    std::atomic<bool> dead{false};
    lantern_pw::Watch watch;
    // When it was last opened, and how often since it was last on its node.
    // Each time it's given longer (3, 6, then 12 seconds), so meters never
    // crowd a sound system that's still starting.
    std::chrono::steady_clock::time_point began{};
    int tries = 0;
    std::chrono::seconds patience() const { return lantern_pw::kPatience * (tries < 2 ? 1 : tries < 3 ? 2 : 4); }
    // When sound last came in from its node (steady clock, in ms).
    std::atomic<std::int64_t> fed{0};
};

std::int64_t now_ms() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

struct Meters {
    pw_thread_loop *loop = nullptr;
    std::vector<Slot *> slots;
};

void keep_peak(Slot *s, float v) {
    std::uint32_t bits;
    std::memcpy(&bits, &v, sizeof bits);
    std::uint32_t old = s->peak.load(std::memory_order_relaxed);
    // Positive floats order the same way as their bits.
    while (bits > old && !s->peak.compare_exchange_weak(old, bits, std::memory_order_relaxed)) {
    }
}

void on_process(void *data) {
    Slot *s = static_cast<Slot *>(data);
    Api &a = api();
    pw_buffer *b = a.dequeue(s->stream);
    if (!b) return;
    spa_buffer *buf = b->buffer;
    if (s->watch.keep() && buf->n_datas > 0 && buf->datas[0].data && buf->datas[0].chunk) {
        const spa_chunk *c = buf->datas[0].chunk;
        std::uint32_t max = buf->datas[0].maxsize;
        std::uint32_t off = c->offset < max ? c->offset : max;
        std::uint32_t size = c->size <= max - off ? c->size : max - off;
        const float *f = reinterpret_cast<const float *>(static_cast<const std::uint8_t *>(buf->datas[0].data) + off);
        float peak = 0.0f;
        for (std::uint32_t i = 0; i < size / sizeof(float); i++) {
            float v = std::fabs(f[i]);
            if (std::isfinite(v) && v > peak) peak = v;
        }
        s->fed.store(now_ms());
        if (peak > 0.0f) keep_peak(s, peak > 4.0f ? 4.0f : peak);
    }
    a.queue(s->stream, b);
}

void on_state(void *data, pw_stream_state, pw_stream_state state, const char *) {
    Slot *s = static_cast<Slot *>(data);
    s->watch.state(state);
    if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED) s->dead.store(true);
}

const pw_stream_events &events() {
    static pw_stream_events e = [] {
        pw_stream_events x{};
        x.version = PW_VERSION_STREAM_EVENTS;
        x.state_changed = on_state;
        x.process = on_process;
        return x;
    }();
    return e;
}

// Called with the loop locked.
void stop_slot(Slot *s) {
    s->watch.stop();
    if (s->stream) api().stream_destroy(s->stream);
    s->stream = nullptr;
    s->peak.store(0);
    s->fed.store(0);
    s->dead.store(false);
}

// Called with the loop locked.
void start_slot(Meters *m, Slot *s) {
    Api &a = api();
    if (s->name.empty()) return;
    s->began = std::chrono::steady_clock::now();
    s->tries++;
    pw_properties *props = a.props_new(
        PW_KEY_MEDIA_TYPE, "Audio",
        PW_KEY_MEDIA_CATEGORY, "Monitor",
        PW_KEY_STREAM_MONITOR, "true",
        PW_KEY_NODE_PASSIVE, s->awake ? "false" : "true",
        PW_KEY_NODE_DONT_RECONNECT, "true",
        // A meter whose node is missing shows nothing rather than the
        // default output's sound (WirePlumber 0.5 falls back otherwise).
        "node.dont-fallback", "true",
        PW_KEY_TARGET_OBJECT, s->name.c_str(),
        PW_KEY_STREAM_CAPTURE_SINK, s->sink ? "true" : "false",
        PW_KEY_STREAM_DONT_REMIX, lantern_pw::dont_remix(s->name.c_str()),
        PW_KEY_APP_NAME, "Lantern Audio meters",
        PW_KEY_NODE_NAME, "lantern_audio.meter",
        PW_KEY_NODE_DESCRIPTION, "Lantern Audio meter",
        PW_KEY_NODE_LATENCY, "1024/48000",
        nullptr);
    if (!props) return;
    s->stream = a.stream_new(a.get_loop(m->loop), "lantern-audio-meter", props, &events(), s);
    if (!s->stream) return;
    std::uint8_t mem[1024];
    spa_pod_builder b = SPA_POD_BUILDER_INIT(mem, sizeof mem);
    spa_audio_info_raw info{};
    info.format = SPA_AUDIO_FORMAT_F32;
    info.channels = 1;
    const spa_pod *params[1] = {spa_format_audio_raw_build(&b, SPA_PARAM_EnumFormat, &info)};
    // RT_PROCESS: PipeWire's sound thread reads the meter itself, so no call
    // is queued on the meters' shared loop. A queued call could run after
    // its stream was freed (PipeWire before 1.5.85), and the meters' many
    // sound threads would all write to that one loop's queue, which only
    // one thread may. on_process uses only atomics.
    auto flags = static_cast<pw_stream_flags>(PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_RT_PROCESS);
    if (a.stream_connect(s->stream, PW_DIRECTION_INPUT, PW_ID_ANY, flags, params, 1) < 0 || !s->watch.start(s->stream, s->name.c_str())) stop_slot(s);
}

// Whether a meter's stream is over: it stopped, its node went away, or it
// has been kept off its node for too long. Called with the loop locked.
bool over(const Slot *s) { return s->dead.load() || s->watch.gone() || s->watch.waited(s->patience()); }

// Not opened again more often than it's given to find its node, so one that
// ends at once isn't opened over and over.
bool too_soon(const Slot *s) { return std::chrono::steady_clock::now() - s->began < s->patience(); }

} // namespace

void *lantern_meters_new(void) {
    Api &a = api();
    if (!a.ok) return nullptr;
    Meters *m = new Meters;
    m->loop = a.loop_new("lantern-meters", nullptr);
    if (!m->loop || a.loop_start(m->loop) < 0) {
        if (m->loop) a.loop_destroy(m->loop);
        delete m;
        return nullptr;
    }
    return m;
}

// Point the meters at these nodes (empty name: no meter). A meter whose
// node is the same and still running keeps going; the rest start again.
int lantern_meters_set(void *handle, std::size_t count, const char *const *names, const unsigned char *capture_sink) {
    Meters *m = static_cast<Meters *>(handle);
    if (!m || count > 64) return -1;
    Api &a = api();
    a.lock(m->loop);
    while (m->slots.size() > count) {
        stop_slot(m->slots.back());
        delete m->slots.back();
        m->slots.pop_back();
    }
    while (m->slots.size() < count) m->slots.push_back(new Slot);
    for (std::size_t i = 0; i < count; i++) {
        Slot *s = m->slots[i];
        std::string name = names[i] ? names[i] : "";
        bool sink = capture_sink[i] == 1;
        bool awake = capture_sink[i] == 2;
        bool running = s->stream && !over(s);
        bool same = name == s->name && sink == s->sink && awake == s->awake;
        if (same && (running || too_soon(s))) continue;
        stop_slot(s);
        if (!same) s->tries = 0;
        s->name = name;
        s->sink = sink;
        s->awake = awake;
        start_slot(m, s);
    }
    a.unlock(m->loop);
    return 0;
}

// The loudest sample each meter heard since the last read (0 to 4), or -1
// for one with no node, one that isn't on its node (yet), and a mic that
// gives no sound at all because it's asleep: none of that is silence. One
// that has waited too long is opened again here.
void lantern_meters_read(void *handle, float *out, std::size_t count) {
    Meters *m = static_cast<Meters *>(handle);
    bool all = true;
    for (std::size_t i = 0; i < count; i++) {
        float v = -1.0f;
        if (m && i < m->slots.size() && !m->slots[i]->name.empty()) {
            Slot *s = m->slots[i];
            std::uint32_t bits = s->peak.exchange(0, std::memory_order_relaxed);
            std::memcpy(&v, &bits, sizeof v);
            if (!s->watch.linked()) {
                v = -1.0f;
                all = false;
            } else {
                s->tries = 0;
                if (!s->sink && now_ms() - s->fed.load() > 500) v = -1.0f;
            }
        }
        out[i] = v;
    }
    if (!m || all) return;
    Api &a = api();
    a.lock(m->loop);
    for (Slot *s : m->slots) {
        // (One that couldn't be opened at all waits for the next set.)
        if (!s->stream || !over(s)) continue;
        if (too_soon(s)) continue;
        stop_slot(s);
        start_slot(m, s);
        // One at a time: opening takes a moment, and the window waits.
        break;
    }
    a.unlock(m->loop);
}

void lantern_meters_free(void *handle) {
    Meters *m = static_cast<Meters *>(handle);
    if (!m) return;
    Api &a = api();
    a.lock(m->loop);
    for (Slot *s : m->slots) stop_slot(s);
    a.unlock(m->loop);
    a.loop_stop(m->loop);
    for (Slot *s : m->slots) delete s;
    a.loop_destroy(m->loop);
    delete m;
}

#endif

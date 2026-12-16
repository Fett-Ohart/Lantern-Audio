// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//
// Sound levels for the meters (stage 6), read straight from PipeWire.
//
// One small capture stream per meter listens to a channel (a sink's monitor)
// or a mic, mixed down to one channel, and keeps the loudest sample since
// the meters last looked. The streams are passive, so they never keep a
// device awake, and they never move to another device if theirs goes away
// (a meter showing the wrong sound would be worse than a still one).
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

#ifndef LANTERN_HAVE_PIPEWIRE

void *lantern_meters_new(void) { return nullptr; }
int lantern_meters_set(void *, std::size_t, const char *const *, const unsigned char *) { return -1; }
void lantern_meters_read(void *, float *out, std::size_t count) {
    for (std::size_t i = 0; i < count; i++) out[i] = 0.0f;
}
void lantern_meters_free(void *) {}

#else

#include <dlfcn.h>
#include <pipewire/pipewire.h>
#include <spa/param/audio/format-utils.h>

namespace {

// The few PipeWire functions we use, looked up once.
struct Api {
    bool ok = false;
    void *lib = nullptr;
    decltype(&pw_init) init = nullptr;
    decltype(&pw_thread_loop_new) loop_new = nullptr;
    decltype(&pw_thread_loop_start) loop_start = nullptr;
    decltype(&pw_thread_loop_stop) loop_stop = nullptr;
    decltype(&pw_thread_loop_destroy) loop_destroy = nullptr;
    decltype(&pw_thread_loop_lock) lock = nullptr;
    decltype(&pw_thread_loop_unlock) unlock = nullptr;
    decltype(&pw_thread_loop_get_loop) get_loop = nullptr;
    decltype(&pw_properties_new) props_new = nullptr;
    decltype(&pw_stream_new_simple) stream_new = nullptr;
    decltype(&pw_stream_connect) stream_connect = nullptr;
    decltype(&pw_stream_destroy) stream_destroy = nullptr;
    decltype(&pw_stream_dequeue_buffer) dequeue = nullptr;
    decltype(&pw_stream_queue_buffer) queue = nullptr;
};

Api &api() {
    static Api a = [] {
        Api x;
        x.lib = dlopen("libpipewire-0.3.so.0", RTLD_NOW | RTLD_LOCAL);
        if (!x.lib) return x;
#define LANTERN_SYM(field, name) x.field = reinterpret_cast<decltype(x.field)>(dlsym(x.lib, #name)); if (!x.field) return x;
        LANTERN_SYM(init, pw_init)
        LANTERN_SYM(loop_new, pw_thread_loop_new)
        LANTERN_SYM(loop_start, pw_thread_loop_start)
        LANTERN_SYM(loop_stop, pw_thread_loop_stop)
        LANTERN_SYM(loop_destroy, pw_thread_loop_destroy)
        LANTERN_SYM(lock, pw_thread_loop_lock)
        LANTERN_SYM(unlock, pw_thread_loop_unlock)
        LANTERN_SYM(get_loop, pw_thread_loop_get_loop)
        LANTERN_SYM(props_new, pw_properties_new)
        LANTERN_SYM(stream_new, pw_stream_new_simple)
        LANTERN_SYM(stream_connect, pw_stream_connect)
        LANTERN_SYM(stream_destroy, pw_stream_destroy)
        LANTERN_SYM(dequeue, pw_stream_dequeue_buffer)
        LANTERN_SYM(queue, pw_stream_queue_buffer)
#undef LANTERN_SYM
        x.init(nullptr, nullptr);
        x.ok = true;
        return x;
    }();
    return a;
}

struct Slot {
    std::string name;
    bool sink = false;
    pw_stream *stream = nullptr;
    // The loudest sample since the last read, as raw float bits.
    std::atomic<std::uint32_t> peak{0};
    // Set by PipeWire's thread when the stream stopped (its device went).
    std::atomic<bool> dead{false};
};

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
    if (buf->n_datas > 0 && buf->datas[0].data && buf->datas[0].chunk) {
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
        if (peak > 0.0f) keep_peak(s, peak > 4.0f ? 4.0f : peak);
    }
    a.queue(s->stream, b);
}

void on_state(void *data, pw_stream_state, pw_stream_state state, const char *) {
    Slot *s = static_cast<Slot *>(data);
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
    if (s->stream) api().stream_destroy(s->stream);
    s->stream = nullptr;
    s->peak.store(0);
    s->dead.store(false);
}

// Called with the loop locked.
void start_slot(Meters *m, Slot *s) {
    Api &a = api();
    if (s->name.empty()) return;
    pw_properties *props = a.props_new(
        PW_KEY_MEDIA_TYPE, "Audio",
        PW_KEY_MEDIA_CATEGORY, "Monitor",
        PW_KEY_STREAM_MONITOR, "true",
        PW_KEY_NODE_PASSIVE, "true",
        PW_KEY_NODE_DONT_RECONNECT, "true",
        PW_KEY_TARGET_OBJECT, s->name.c_str(),
        PW_KEY_STREAM_CAPTURE_SINK, s->sink ? "true" : "false",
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
    auto flags = static_cast<pw_stream_flags>(PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS);
    if (a.stream_connect(s->stream, PW_DIRECTION_INPUT, PW_ID_ANY, flags, params, 1) < 0) stop_slot(s);
}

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
        bool sink = capture_sink[i] != 0;
        bool running = s->stream && !s->dead.load();
        if (running && name == s->name && sink == s->sink) continue;
        stop_slot(s);
        s->name = name;
        s->sink = sink;
        start_slot(m, s);
    }
    a.unlock(m->loop);
    return 0;
}

// The loudest sample each meter heard since the last read (0 to 4).
void lantern_meters_read(void *handle, float *out, std::size_t count) {
    Meters *m = static_cast<Meters *>(handle);
    for (std::size_t i = 0; i < count; i++) {
        float v = 0.0f;
        if (m && i < m->slots.size()) {
            std::uint32_t bits = m->slots[i]->peak.exchange(0, std::memory_order_relaxed);
            std::memcpy(&v, &bits, sizeof v);
        }
        out[i] = v;
    }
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

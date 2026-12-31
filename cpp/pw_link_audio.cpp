// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//
// Sound in and out for Lantern Link (stage 7), through PipeWire.
//
// - A capture reads one of Lantern's mixes (a sink's monitor) as 16-bit
//   stereo at 48 kHz, so it can be cut into Link's 5 ms blocks.
// - A Link source is a new microphone-like device on this PC ("Lantern
//   Link: ..."), which plays the sound another PC sends, so OBS or a voice
//   app can record it.
//
// Both keep a short store of samples (at most half a second; older sound is
// dropped and counted). Nothing here touches the network: Lantern Link
// decides what is sent and to whom.
//
// A capture takes sound only from the node it was opened for, whatever the
// session manager joins it to (see pw_watch.h), and it ends if it isn't fed
// by that node, and by it alone, within a few seconds, so whoever opened it
// opens it again.
//
// Like the meters, PipeWire is opened at run time; without its headers at
// build time the functions below do nothing.

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

extern "C" {
void *lantern_link_capture_new(const char *target, int capture_sink, const char *node_name, const char *description);
std::size_t lantern_link_capture_take(void *handle, std::int16_t *out, std::size_t samples);
int lantern_link_capture_alive(void *handle);
std::uint64_t lantern_link_capture_dropped(void *handle);
void lantern_link_capture_free(void *handle);

void *lantern_link_source_new(const char *node_name, const char *description);
std::uint32_t lantern_sound_piece(int least);
void lantern_link_source_push(void *handle, const std::int16_t *samples, std::size_t count);
std::size_t lantern_link_source_queued(void *handle);
int lantern_link_source_alive(void *handle);
void lantern_link_source_free(void *handle);
}

#if defined(_WIN32)
// PawOS: src/paw_streams.rs has these.
#elif !defined(LANTERN_HAVE_PIPEWIRE)

std::uint32_t lantern_sound_piece(int) { return 0; }
void *lantern_link_capture_new(const char *, int, const char *, const char *) { return nullptr; }
std::size_t lantern_link_capture_take(void *, std::int16_t *, std::size_t) { return 0; }
int lantern_link_capture_alive(void *) { return 0; }
std::uint64_t lantern_link_capture_dropped(void *) { return 0; }
void lantern_link_capture_free(void *) {}
void *lantern_link_source_new(const char *, const char *) { return nullptr; }
void lantern_link_source_push(void *, const std::int16_t *, std::size_t) {}
std::size_t lantern_link_source_queued(void *) { return 0; }
int lantern_link_source_alive(void *) { return 0; }
void lantern_link_source_free(void *) {}

#else

#include <atomic>

#include "pw_api.h"
#include "pw_watch.h"

namespace {

using lantern_pw::api;

constexpr std::uint32_t kRate = 48000;
constexpr std::uint32_t kChannels = 2;
// Half a second of stereo samples.
constexpr std::size_t kMax = kRate * kChannels / 2;
// How much sound a Link source keeps waiting beyond what PipeWire asks
// for: about 40 ms, enough to ride out late network blocks.
constexpr std::size_t kSourceSlack = kRate * kChannels / 25;

// A first-in, first-out store of samples. The mutex is fine here: our
// streams don't ask for a real-time thread, so the PipeWire side runs on
// our own loop thread.
struct Store {
    std::mutex m;
    std::vector<std::int16_t> buf = std::vector<std::int16_t>(kMax);
    std::size_t head = 0; // oldest sample
    std::size_t len = 0;
    std::uint64_t dropped = 0;

    void put(const std::int16_t *s, std::size_t n) {
        std::lock_guard<std::mutex> g(m);
        for (std::size_t i = 0; i < n; i++) {
            if (len == kMax) {
                // Full: drop the oldest sample so the newest sound wins.
                head = (head + 1) % kMax;
                len--;
                dropped++;
            }
            buf[(head + len) % kMax] = s[i];
            len++;
        }
    }
    // Take exactly n samples, or nothing if fewer are there.
    bool take(std::int16_t *out, std::size_t n) {
        std::lock_guard<std::mutex> g(m);
        if (n == 0 || len < n) return false;
        for (std::size_t i = 0; i < n; i++) out[i] = buf[(head + i) % kMax];
        head = (head + n) % kMax;
        len -= n;
        return true;
    }
    // Take up to n samples; returns how many.
    std::size_t take_some(std::int16_t *out, std::size_t n) {
        std::lock_guard<std::mutex> g(m);
        std::size_t k = n < len ? n : len;
        for (std::size_t i = 0; i < k; i++) out[i] = buf[(head + i) % kMax];
        head = (head + k) % kMax;
        len -= k;
        return k;
    }
    std::size_t size() {
        std::lock_guard<std::mutex> g(m);
        return len;
    }
    // Drop the oldest samples until at most n are left (counted as dropped),
    // so sound that piled up while nothing listened doesn't stay as a delay.
    void keep_at_most(std::size_t n) {
        std::lock_guard<std::mutex> g(m);
        if (len <= n) return;
        std::size_t extra = len - n;
        head = (head + extra) % kMax;
        len = n;
        dropped += extra;
    }
};

struct Stream {
    pw_thread_loop *loop = nullptr;
    pw_stream *stream = nullptr;
    Store store;
    std::atomic<bool> dead{false};
    // Captures only: where the sound comes from (see pw_watch.h).
    bool watching = false;
    lantern_pw::Watch watch;
    // Link sources only: a silent mic of their own, just above them (see
    // lantern_link_source_new). It's made on the stream's own connection,
    // so PipeWire takes it away with the stream, even if Lantern crashes.
    pw_proxy *stand_in = nullptr;
    spa_hook stand_in_hook{};
};

const spa_pod *s16_stereo(spa_pod_builder *b) {
    spa_audio_info_raw info{};
    info.format = SPA_AUDIO_FORMAT_S16;
    info.rate = kRate;
    info.channels = kChannels;
    info.position[0] = SPA_AUDIO_CHANNEL_FL;
    info.position[1] = SPA_AUDIO_CHANNEL_FR;
    return spa_format_audio_raw_build(b, SPA_PARAM_EnumFormat, &info);
}

void on_state(void *data, pw_stream_state, pw_stream_state state, const char *) {
    Stream *s = static_cast<Stream *>(data);
    s->watch.state(state);
    if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED) s->dead.store(true);
}

void capture_process(void *data) {
    Stream *s = static_cast<Stream *>(data);
    pw_buffer *b = api().dequeue(s->stream);
    if (!b) return;
    spa_buffer *buf = b->buffer;
    // Sound from anywhere but the node it's for is kept out.
    if (s->watch.keep() && buf->n_datas > 0 && buf->datas[0].data && buf->datas[0].chunk) {
        const spa_chunk *c = buf->datas[0].chunk;
        std::uint32_t max = buf->datas[0].maxsize;
        std::uint32_t off = c->offset < max ? c->offset : max;
        std::uint32_t size = c->size <= max - off ? c->size : max - off;
        const auto *p = reinterpret_cast<const std::int16_t *>(static_cast<const std::uint8_t *>(buf->datas[0].data) + off);
        // Whole frames only.
        std::size_t n = (size / (sizeof(std::int16_t) * kChannels)) * kChannels;
        s->store.put(p, n);
        lantern_pw::saw_piece(static_cast<std::uint32_t>(n / kChannels));
    }
    api().queue(s->stream, b);
}

void source_process(void *data) {
    Stream *s = static_cast<Stream *>(data);
    pw_buffer *b = api().dequeue(s->stream);
    if (!b) return;
    spa_buffer *buf = b->buffer;
    if (buf->n_datas > 0 && buf->datas[0].data) {
        std::uint32_t stride = sizeof(std::int16_t) * kChannels;
        std::uint32_t frames = buf->datas[0].maxsize / stride;
        if (b->requested > 0 && b->requested < frames) frames = static_cast<std::uint32_t>(b->requested);
        auto *out = static_cast<std::int16_t *>(buf->datas[0].data);
        std::size_t want = static_cast<std::size_t>(frames) * kChannels;
        // Sound pushed while nothing listened would otherwise stay as a
        // lasting delay of up to half a second.
        s->store.keep_at_most(want + kSourceSlack);
        std::size_t got = s->store.take_some(out, want);
        // Silence where sound hasn't arrived yet.
        if (got < want) std::memset(out + got, 0, (want - got) * sizeof(std::int16_t));
        buf->datas[0].chunk->offset = 0;
        buf->datas[0].chunk->stride = static_cast<std::int32_t>(stride);
        buf->datas[0].chunk->size = frames * stride;
    }
    api().queue(s->stream, b);
}

const pw_stream_events &capture_events() {
    static pw_stream_events e = [] {
        pw_stream_events x{};
        x.version = PW_VERSION_STREAM_EVENTS;
        x.state_changed = on_state;
        x.process = capture_process;
        return x;
    }();
    return e;
}

const pw_stream_events &source_events() {
    static pw_stream_events e = [] {
        pw_stream_events x{};
        x.version = PW_VERSION_STREAM_EVENTS;
        x.state_changed = on_state;
        x.process = source_process;
        return x;
    }();
    return e;
}

void free_stream(Stream *s) {
    if (!s) return;
    auto &a = api();
    if (s->loop) {
        a.lock(s->loop);
        s->watch.stop();
        if (s->stand_in) {
            spa_hook_remove(&s->stand_in_hook);
            a.proxy_destroy(s->stand_in);
        }
        s->stand_in = nullptr;
        // Disconnected first, and freed only once the loop has stopped: a
        // call PipeWire queued for the stream just before (its "process")
        // still runs then, and must find the stream there. PipeWire before
        // 1.5.85 frees a stream without clearing those calls.
        if (s->stream) a.stream_disconnect(s->stream);
        a.unlock(s->loop);
        a.loop_stop(s->loop);
        if (s->stream) a.stream_destroy(s->stream);
        s->stream = nullptr;
        a.loop_destroy(s->loop);
    }
    // The mic's last half second may be in it: zeroed before it's freed.
    {
        std::lock_guard<std::mutex> g(s->store.m);
        explicit_bzero(s->store.buf.data(), s->store.buf.size() * sizeof(std::int16_t));
        s->store.len = 0;
    }
    delete s;
}

// Start a stream on its own loop thread, or give back nullptr.
// The stand-in failed, or someone took it away: the Link source could be
// the default by itself again, so it ends (and Link opens it again).
void stand_in_lost(void *data) { static_cast<Stream *>(data)->dead.store(true); }
void stand_in_error(void *data, int, int, const char *) { stand_in_lost(data); }

const pw_proxy_events &stand_in_events() {
    static pw_proxy_events e = [] {
        pw_proxy_events x{};
        x.version = PW_VERSION_PROXY_EVENTS;
        x.removed = stand_in_lost;
        x.error = stand_in_error;
        return x;
    }();
    return e;
}

// A silent mic just above a Link source (see lantern_link_source_new), on
// the stream's own connection. Call with the loop locked, right after the
// stream connects, so PipeWire hears of both together.
bool make_stand_in(Stream *s, const char *node_name) {
    auto &a = api();
    const std::string name = std::string(node_name) + ".none";
    const spa_dict_item items[] = {
        {"factory.name", "support.null-audio-sink"},
        {PW_KEY_NODE_NAME, name.c_str()},
        {PW_KEY_NODE_DESCRIPTION, "No mic (Lantern Link)"},
        {PW_KEY_MEDIA_CLASS, "Audio/Source/Virtual"},
        {PW_KEY_NODE_VIRTUAL, "true"},
        {PW_KEY_PRIORITY_SESSION, "-1"},
        {"audio.position", "[ FL FR ]"},
    };
    const spa_dict dict = SPA_DICT_INIT_ARRAY(items);
    pw_core *core = a.stream_core(s->stream);
    if (!core) return false;
    s->stand_in = static_cast<pw_proxy *>(pw_core_create_object(core, "adapter", PW_TYPE_INTERFACE_Node, PW_VERSION_NODE, &dict, 0));
    if (!s->stand_in) return false;
    a.proxy_listen(s->stand_in, &s->stand_in_hook, &stand_in_events(), s);
    return true;
}

Stream *open_stream(pw_properties *props, const pw_stream_events &events, pw_direction dir, pw_stream_flags flags, const char *target = nullptr, const char *stand_in = nullptr) {
    auto &a = api();
    if (!props) return nullptr;
    Stream *s = new Stream;
    s->watching = target != nullptr;
    s->loop = a.loop_new("lantern-link-sound", nullptr);
    if (!s->loop || a.loop_start(s->loop) < 0) {
        // (props leaks here; only when PipeWire itself fails to start.)
        if (s->loop) a.loop_destroy(s->loop);
        s->loop = nullptr;
        delete s;
        return nullptr;
    }
    a.lock(s->loop);
    s->stream = a.stream_new(a.get_loop(s->loop), "lantern-link", props, &events, s);
    bool ok = s->stream != nullptr;
    if (ok) {
        std::uint8_t mem[1024];
        spa_pod_builder b = SPA_POD_BUILDER_INIT(mem, sizeof mem);
        const spa_pod *params[1] = {s16_stereo(&b)};
        ok = a.stream_connect(s->stream, dir, PW_ID_ANY, flags, params, 1) >= 0;
    }
    // Still locked: PipeWire hears of the stream and its stand-in together.
    if (ok && stand_in) ok = make_stand_in(s, stand_in);
    if (ok && s->watching) ok = s->watch.start(s->stream, target);
    a.unlock(s->loop);
    if (!ok) {
        free_stream(s);
        return nullptr;
    }
    return s;
}

} // namespace

void *lantern_link_capture_new(const char *target, int capture_sink, const char *node_name, const char *description) {
    auto &a = api();
    if (!a.ok || !target || !*target || !node_name || !*node_name || !description) return nullptr;
    pw_properties *props = a.props_new(
        PW_KEY_MEDIA_TYPE, "Audio",
        PW_KEY_MEDIA_CATEGORY, "Capture",
        PW_KEY_MEDIA_ROLE, "Production",
        PW_KEY_NODE_DONT_RECONNECT, "true",
        // Never fall back to another device (WirePlumber 0.5 would pick the
        // default output's sound when the mix is missing): Link must only
        // ever send the mix that was chosen.
        "node.dont-fallback", "true",
        PW_KEY_TARGET_OBJECT, target,
        PW_KEY_STREAM_CAPTURE_SINK, capture_sink ? "true" : "false",
        PW_KEY_STREAM_DONT_REMIX, lantern_pw::dont_remix(target),
        PW_KEY_APP_NAME, "Lantern Audio",
        // What the computer's sound settings show it as.
        PW_KEY_NODE_NAME, node_name,
        PW_KEY_NODE_DESCRIPTION, description,
        PW_KEY_MEDIA_NAME, description,
        // (Less than the usual 1024 makes the whole sound system, all of
        // Lantern's devices too, work in tiny pieces: a slower PC can't keep
        // up and everything crackles.)
        PW_KEY_NODE_LATENCY, "1024/48000",
        nullptr);
    auto flags = static_cast<pw_stream_flags>(PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS);
    return open_stream(props, capture_events(), PW_DIRECTION_INPUT, flags, target);
}

std::uint32_t lantern_sound_piece(int least) { return least ? lantern_pw::piece_least.load() : lantern_pw::piece_now.load(); }

std::size_t lantern_link_capture_take(void *handle, std::int16_t *out, std::size_t samples) {
    Stream *s = static_cast<Stream *>(handle);
    if (!s || !out) return 0;
    return s->store.take(out, samples) ? samples : 0;
}

int lantern_link_capture_alive(void *handle) {
    Stream *s = static_cast<Stream *>(handle);
    if (!s || s->dead.load() || s->watch.gone()) return 0;
    if (s->watch.linked() || !s->loop) return 1;
    // Not linked where it should be for too long (or never): it's over, and
    // whoever opened it opens it again.
    auto &a = api();
    a.lock(s->loop);
    bool waited = s->watch.waited();
    a.unlock(s->loop);
    if (waited) s->dead.store(true);
    return waited ? 0 : 1;
}

std::uint64_t lantern_link_capture_dropped(void *handle) {
    Stream *s = static_cast<Stream *>(handle);
    if (!s) return 0;
    std::lock_guard<std::mutex> g(s->store.m);
    return s->store.dropped;
}

void lantern_link_capture_free(void *handle) { free_stream(static_cast<Stream *>(handle)); }

// A Link source is a mic that plays what another PC sends. It must never
// become this PC's default mic by itself (then every app that uses the
// default mic would hear the other PC): only when the person picks it. The
// session manager makes the device with the highest priority.session the
// default, and with no other mic about, that's whichever is left. So the
// source comes last (-2), and a silent mic of its own comes just above it
// (-1), below every real mic and Lantern Audio's own no-mic (5). A mic the
// person picks as the default still wins, the Link source included.
void *lantern_link_source_new(const char *node_name, const char *description) {
    auto &a = api();
    if (!a.ok || !node_name || !*node_name) return nullptr;
    pw_properties *props = a.props_new(
        PW_KEY_MEDIA_TYPE, "Audio",
        PW_KEY_MEDIA_CLASS, "Audio/Source",
        PW_KEY_APP_NAME, "Lantern Audio",
        PW_KEY_NODE_NAME, node_name,
        PW_KEY_NODE_DESCRIPTION, description && *description ? description : "Lantern Link",
        // (Less than the usual 1024 makes the whole sound system, all of
        // Lantern's devices too, work in tiny pieces: a slower PC can't keep
        // up and everything crackles.)
        PW_KEY_NODE_LATENCY, "1024/48000",
        PW_KEY_PRIORITY_SESSION, "-2",
        nullptr);
    auto flags = static_cast<pw_stream_flags>(PW_STREAM_FLAG_MAP_BUFFERS);
    // Without its stand-in it isn't opened at all.
    return open_stream(props, source_events(), PW_DIRECTION_OUTPUT, flags, nullptr, node_name);
}

void lantern_link_source_push(void *handle, const std::int16_t *samples, std::size_t count) {
    Stream *s = static_cast<Stream *>(handle);
    if (!s || !samples) return;
    s->store.put(samples, count - count % kChannels);
}

std::size_t lantern_link_source_queued(void *handle) {
    Stream *s = static_cast<Stream *>(handle);
    return s ? s->store.size() : 0;
}

int lantern_link_source_alive(void *handle) {
    Stream *s = static_cast<Stream *>(handle);
    return s && !s->dead.load() ? 1 : 0;
}

void lantern_link_source_free(void *handle) { free_stream(static_cast<Stream *>(handle)); }

#endif

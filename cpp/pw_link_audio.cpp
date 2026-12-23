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
// A capture takes sound only from the node it was opened for. Asking the
// session manager for that isn't enough: WirePlumber 0.4 ignores
// node.dont-fallback, and when the node isn't ready to link to yet it joins
// the capture to the default device instead (or Lantern Audio's guard parks
// it on the silent no-mic), and with node.dont-reconnect it then stays there.
// So, like the player, a capture looks for itself: it keeps no sound while
// anything but that node feeds it (with no link at all it only gets
// silence), and it ends if it isn't fed by that node, and by it alone,
// within a few seconds, so whoever opened it opens it again.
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
void lantern_link_source_push(void *handle, const std::int16_t *samples, std::size_t count);
std::size_t lantern_link_source_queued(void *handle);
int lantern_link_source_alive(void *handle);
void lantern_link_source_free(void *handle);
}

#ifndef LANTERN_HAVE_PIPEWIRE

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
#include <chrono>
#include <cstdlib>
#include <map>

#include "pw_api.h"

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

// How long a capture may go without being linked where it should be, before
// it ends (and is opened again by whoever opened it).
constexpr auto kPatience = std::chrono::seconds(3);
// After a wrong link goes (and at the start), sound waits this long more:
// a buffer filled through that link can still be on its way.
constexpr auto kSettle = std::chrono::milliseconds(100);

// Which nodes and links there are, as PipeWire tells it, and so whether a
// capture takes its sound from the one node it's for.
struct Links {
    std::string target;
    std::map<std::uint32_t, std::string> nodes;
    std::map<std::uint32_t, std::pair<std::uint32_t, std::uint32_t>> links; // from, to

    bool there() const {
        for (auto &n : nodes) if (n.second == target) return true;
        return false;
    }
    // Fed by some other node (or one not known yet).
    bool wrong(std::uint32_t me) const {
        for (auto &l : links) {
            if (l.second.second != me) continue;
            auto from = nodes.find(l.second.first);
            if (from == nodes.end() || from->second != target) return true;
        }
        return false;
    }
    // Fed by the target, and by nothing else.
    bool right(std::uint32_t me) const {
        if (wrong(me)) return false;
        for (auto &l : links)
            if (l.second.second == me) return true;
        return false;
    }
};

struct Stream {
    pw_thread_loop *loop = nullptr;
    pw_stream *stream = nullptr;
    Store store;
    std::atomic<bool> dead{false};
    // Captures only: sound is kept only while nothing but the target feeds
    // it (`open`: every link PipeWire has told of so far comes from the
    // target; while it has no link at all, what comes is silence), not until
    // PipeWire has told of the links there already were, and not until the
    // target has fed it once. `linked`: fed
    // by the target, so it isn't left waiting.
    bool watch = false;
    std::atomic<bool> open{false};
    std::atomic<bool> linked{false};
    // The rest of these belong to the loop (hold its lock elsewhere).
    pw_registry *registry = nullptr;
    spa_hook listener{};
    pw_core *core = nullptr;
    spa_hook core_listener{};
    int sync_seq = -1;
    bool synced = false;
    std::chrono::steady_clock::time_point clean_from = std::chrono::steady_clock::now();
    Links seen;
    bool was_linked = false;
    std::chrono::steady_clock::time_point closed_at = std::chrono::steady_clock::now();
};

// Look again at where a capture (node `me`) takes its sound from.
void look_as(Stream *s, std::uint32_t me) {
    bool known = me != PW_ID_ANY;
    bool right = known && s->seen.right(me);
    if (!right && s->linked.load()) s->closed_at = std::chrono::steady_clock::now();
    s->linked.store(right);
    // Not before it has been on its own node once: silence from before that
    // isn't a recording of it.
    bool clean = s->synced && known && !s->seen.wrong(me) && (right || s->was_linked);
    if (clean && !s->open.load()) s->clean_from = std::chrono::steady_clock::now() + kSettle;
    s->open.store(clean);
    s->was_linked = s->was_linked || right;
    // The node was there and went away (unplugged, or PipeWire restarted).
    if (s->was_linked && !s->seen.there()) s->dead.store(true);
}

void look(Stream *s) { look_as(s, s->stream ? api().stream_node(s->stream) : PW_ID_ANY); }

void on_global(void *data, std::uint32_t id, std::uint32_t, const char *type, std::uint32_t, const spa_dict *props) {
    Stream *s = static_cast<Stream *>(data);
    if (!type || !props) return;
    auto number = [&](const char *key) {
        const char *v = spa_dict_lookup(props, key);
        return v ? static_cast<std::uint32_t>(std::strtoul(v, nullptr, 10)) : PW_ID_ANY;
    };
    if (std::strcmp(type, PW_TYPE_INTERFACE_Node) == 0) {
        const char *name = spa_dict_lookup(props, PW_KEY_NODE_NAME);
        s->seen.nodes[id] = name ? name : "";
    } else if (std::strcmp(type, PW_TYPE_INTERFACE_Link) == 0) {
        s->seen.links[id] = {number(PW_KEY_LINK_OUTPUT_NODE), number(PW_KEY_LINK_INPUT_NODE)};
    } else {
        return;
    }
    look(s);
}

void on_global_remove(void *data, std::uint32_t id) {
    Stream *s = static_cast<Stream *>(data);
    if (s->seen.nodes.erase(id) + s->seen.links.erase(id) > 0) look(s);
}

// PipeWire has told of everything there was when the capture began.
void on_done(void *data, std::uint32_t id, int seq) {
    Stream *s = static_cast<Stream *>(data);
    if (id != PW_ID_CORE || seq != s->sync_seq || s->synced) return;
    s->synced = true;
    look(s);
}

const pw_core_events &core_events() {
    static pw_core_events e = [] {
        pw_core_events x{};
        x.version = PW_VERSION_CORE_EVENTS;
        x.done = on_done;
        return x;
    }();
    return e;
}

const pw_registry_events &registry_events() {
    static pw_registry_events e = [] {
        pw_registry_events x{};
        x.version = PW_VERSION_REGISTRY_EVENTS;
        x.global = on_global;
        x.global_remove = on_global_remove;
        return x;
    }();
    return e;
}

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
    if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED) {
        s->open.store(false);
        s->linked.store(false);
        s->dead.store(true);
        return;
    }
    if (s->watch) look(s);
}

void capture_process(void *data) {
    Stream *s = static_cast<Stream *>(data);
    pw_buffer *b = api().dequeue(s->stream);
    if (!b) return;
    spa_buffer *buf = b->buffer;
    // Sound from anywhere but the node it's for is kept out: none until
    // PipeWire has told of the links there were, none while another node
    // feeds it, and none for a moment after one did.
    if (s->open.load() && std::chrono::steady_clock::now() >= s->clean_from && buf->n_datas > 0 && buf->datas[0].data && buf->datas[0].chunk) {
        const spa_chunk *c = buf->datas[0].chunk;
        std::uint32_t max = buf->datas[0].maxsize;
        std::uint32_t off = c->offset < max ? c->offset : max;
        std::uint32_t size = c->size <= max - off ? c->size : max - off;
        const auto *p = reinterpret_cast<const std::int16_t *>(static_cast<const std::uint8_t *>(buf->datas[0].data) + off);
        // Whole frames only.
        std::size_t n = (size / (sizeof(std::int16_t) * kChannels)) * kChannels;
        s->store.put(p, n);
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
        if (s->core) {
            spa_hook_remove(&s->core_listener);
            s->core = nullptr;
        }
        if (s->registry) {
            spa_hook_remove(&s->listener);
            a.proxy_destroy(reinterpret_cast<pw_proxy *>(s->registry));
            s->registry = nullptr;
        }
        if (s->stream) a.stream_destroy(s->stream);
        s->stream = nullptr;
        a.unlock(s->loop);
        a.loop_stop(s->loop);
        a.loop_destroy(s->loop);
    }
    delete s;
}

// Start a stream on its own loop thread, or give back nullptr.
Stream *open_stream(pw_properties *props, const pw_stream_events &events, pw_direction dir, pw_stream_flags flags, const char *target = nullptr) {
    auto &a = api();
    if (!props) return nullptr;
    Stream *s = new Stream;
    if (target) {
        s->watch = true;
        s->seen.target = target;
    }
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
    if (ok && s->watch) {
        // Without this view of the links no sound would ever be kept.
        pw_core *core = a.stream_core(s->stream);
        s->registry = core ? pw_core_get_registry(core, PW_VERSION_REGISTRY, 0) : nullptr;
        ok = s->registry != nullptr;
        if (ok) {
            pw_registry_add_listener(s->registry, &s->listener, &registry_events(), s);
            // Sound waits until the links that are there already are known.
            s->core = core;
            pw_core_add_listener(core, &s->core_listener, &core_events(), s);
            s->sync_seq = pw_core_sync(core, PW_ID_CORE, 0);
        }
    }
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
        PW_KEY_APP_NAME, "Lantern Audio",
        // What the computer's sound settings show it as.
        PW_KEY_NODE_NAME, node_name,
        PW_KEY_NODE_DESCRIPTION, description,
        PW_KEY_MEDIA_NAME, description,
        PW_KEY_NODE_LATENCY, "240/48000",
        nullptr);
    auto flags = static_cast<pw_stream_flags>(PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS);
    return open_stream(props, capture_events(), PW_DIRECTION_INPUT, flags, target);
}

std::size_t lantern_link_capture_take(void *handle, std::int16_t *out, std::size_t samples) {
    Stream *s = static_cast<Stream *>(handle);
    if (!s || !out) return 0;
    return s->store.take(out, samples) ? samples : 0;
}

int lantern_link_capture_alive(void *handle) {
    Stream *s = static_cast<Stream *>(handle);
    if (!s || s->dead.load()) return 0;
    if (s->linked.load() || !s->loop) return 1;
    // Not linked where it should be for too long (or never): it's over, and
    // whoever opened it opens it again.
    auto &a = api();
    a.lock(s->loop);
    bool waited = !s->linked.load() && std::chrono::steady_clock::now() - s->closed_at > kPatience;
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

void *lantern_link_source_new(const char *node_name, const char *description) {
    auto &a = api();
    if (!a.ok || !node_name || !*node_name) return nullptr;
    pw_properties *props = a.props_new(
        PW_KEY_MEDIA_TYPE, "Audio",
        PW_KEY_MEDIA_CLASS, "Audio/Source",
        PW_KEY_APP_NAME, "Lantern Audio",
        PW_KEY_NODE_NAME, node_name,
        PW_KEY_NODE_DESCRIPTION, description && *description ? description : "Lantern Link",
        PW_KEY_NODE_LATENCY, "240/48000",
        nullptr);
    auto flags = static_cast<pw_stream_flags>(PW_STREAM_FLAG_MAP_BUFFERS);
    return open_stream(props, source_events(), PW_DIRECTION_OUTPUT, flags);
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

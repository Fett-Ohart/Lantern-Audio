// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//
// The sound streams behind a channel's extras (EQ, gate, ducking, limiter),
// for the helper program in src/fx_engine.rs. The maths is in src/dsp.rs.
//
// - A lane reads one of Lantern's own sinks, hands each piece of sound to
//   the maths, and plays the result into another of Lantern's own sinks.
//   Both ends run at the sound system's own rate, in the same beat, so a
//   lane adds one beat of delay at most.
//   The surround output's lane reads eight channels; the maths leaves two at
//   the start of the piece it's given.
//   The mic's lane reads a mic instead, ends with it, and is itself the mic
//   that the finished voice comes out of.
// - An ear only listens (to the mic, for "is someone talking?"). Nothing it
//   hears is kept or played.
//
// The sound work runs on PipeWire's real-time thread: no locks and no
// memory is asked for there. Like the meters, PipeWire is opened at run
// time; without its headers at build time the functions do nothing.

#include <cstddef>
#include <cstdint>

extern "C" {
using lantern_fx_run = void (*)(void *ctx, float *samples, std::size_t frames, std::uint32_t rate);
void *lantern_fx_new();
void lantern_fx_free(void *fx);
void *lantern_fx_lane(void *fx, const char *id, const char *from, const char *to, std::uint32_t channels, int from_sink, lantern_fx_run run, void *ctx);
void *lantern_fx_ear(void *fx, const char *from, lantern_fx_run hear, void *ctx);
int lantern_fx_alive(void *piece);
void lantern_fx_drop(void *fx, void *piece);
// For the unit tests: the store between a lane's two ends.
void *lantern_fx_store_new();
void lantern_fx_store_put(void *s, const float *in, std::size_t frames);
std::size_t lantern_fx_store_take(void *s, float *out, std::size_t frames);
void lantern_fx_store_free(void *s);
}

#include <atomic>
#include <cstring>
#include <string>
#include <vector>

namespace {
constexpr std::uint32_t kChannels = 2;
constexpr std::uint32_t kSurround = 8;
// More than two of PipeWire's longest beats.
constexpr std::size_t kFrames = 1 << 15;

// What a lane's reading end leaves for its playing end. One thread puts and
// one takes; both are PipeWire's sound thread.
struct Ring {
    std::vector<float> buf = std::vector<float>(kFrames * kChannels);
    std::atomic<std::size_t> in{0}, out{0}; // frames ever put and taken

    std::size_t waiting() const { return in.load(std::memory_order_acquire) - out.load(std::memory_order_acquire); }

    void put(const float *s, std::size_t frames) {
        std::size_t at = in.load(std::memory_order_relaxed);
        std::size_t room = kFrames - (at - out.load(std::memory_order_acquire));
        if (frames > room) frames = room; // nobody's taking it
        for (std::size_t i = 0; i < frames; i++) {
            std::size_t p = ((at + i) & (kFrames - 1)) * kChannels;
            buf[p] = s[i * 2];
            buf[p + 1] = s[i * 2 + 1];
        }
        in.store(at + frames, std::memory_order_release);
    }
    // Fills all of `to`, with silence for what isn't there. Sound that
    // piled up past one more beat is let go, so it can't stay as a delay.
    std::size_t take(float *to, std::size_t frames) {
        std::size_t at = out.load(std::memory_order_relaxed);
        std::size_t have = in.load(std::memory_order_acquire) - at;
        if (have > frames * 2) {
            at += have - frames;
            have = frames;
        }
        std::size_t n = have < frames ? have : frames;
        for (std::size_t i = 0; i < n; i++) {
            std::size_t p = ((at + i) & (kFrames - 1)) * kChannels;
            to[i * 2] = buf[p];
            to[i * 2 + 1] = buf[p + 1];
        }
        std::memset(to + n * kChannels, 0, (frames - n) * kChannels * sizeof(float));
        out.store(at + n, std::memory_order_release);
        return n;
    }
};
} // namespace

void *lantern_fx_store_new() { return new Ring; }
void lantern_fx_store_put(void *s, const float *in, std::size_t frames) { static_cast<Ring *>(s)->put(in, frames); }
std::size_t lantern_fx_store_take(void *s, float *out, std::size_t frames) { return static_cast<Ring *>(s)->take(out, frames); }
void lantern_fx_store_free(void *s) { delete static_cast<Ring *>(s); }

#if defined(_WIN32)
// PawOS: src/paw_streams.rs has these.
#elif !defined(LANTERN_HAVE_PIPEWIRE)

void *lantern_fx_new() { return nullptr; }
void lantern_fx_free(void *) {}
void *lantern_fx_lane(void *, const char *, const char *, const char *, std::uint32_t, int, lantern_fx_run, void *) { return nullptr; }
void *lantern_fx_ear(void *, const char *, lantern_fx_run, void *) { return nullptr; }
int lantern_fx_alive(void *) { return 0; }
void lantern_fx_drop(void *, void *) {}

#else

#include "pw_api.h"

namespace {
using lantern_pw::api;

struct Fx {
    pw_thread_loop *loop = nullptr;
};

struct Piece {
    pw_stream *reads = nullptr;
    pw_stream *plays = nullptr;
    lantern_fx_run run = nullptr;
    void *ctx = nullptr;
    std::uint32_t channels = kChannels; // of the reading end
    std::atomic<std::uint32_t> rate{48000};
    std::atomic<bool> dead{false};
    std::vector<float> work;
    Ring ring;
};

void on_state(void *data, pw_stream_state, pw_stream_state state, const char *) {
    if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED) static_cast<Piece *>(data)->dead.store(true);
}

void on_param(void *data, std::uint32_t id, const spa_pod *param) {
    if (!param || id != SPA_PARAM_Format) return;
    spa_audio_info_raw info{};
    if (spa_format_audio_raw_parse(param, &info) >= 0 && info.rate > 0) static_cast<Piece *>(data)->rate.store(info.rate);
}

void read_process(void *data) {
    auto *p = static_cast<Piece *>(data);
    pw_buffer *b = api().dequeue(p->reads);
    if (!b) return;
    spa_buffer *buf = b->buffer;
    if (buf->n_datas > 0 && buf->datas[0].data && buf->datas[0].chunk) {
        const spa_chunk *c = buf->datas[0].chunk;
        std::uint32_t max = buf->datas[0].maxsize;
        std::uint32_t off = c->offset < max ? c->offset : max;
        std::uint32_t size = c->size <= max - off ? c->size : max - off;
        std::size_t frames = size / (sizeof(float) * p->channels);
        if (frames > kFrames) frames = kFrames;
        std::memcpy(p->work.data(), static_cast<const std::uint8_t *>(buf->datas[0].data) + off, frames * sizeof(float) * p->channels);
        p->run(p->ctx, p->work.data(), frames, p->rate.load(std::memory_order_relaxed));
        if (p->plays) p->ring.put(p->work.data(), frames);
    }
    api().queue(p->reads, b);
}

void play_process(void *data) {
    auto *p = static_cast<Piece *>(data);
    pw_buffer *b = api().dequeue(p->plays);
    if (!b) return;
    spa_buffer *buf = b->buffer;
    if (buf->n_datas > 0 && buf->datas[0].data && buf->datas[0].chunk) {
        std::uint32_t stride = sizeof(float) * kChannels;
        std::uint32_t frames = buf->datas[0].maxsize / stride;
        if (b->requested > 0 && b->requested < frames) frames = static_cast<std::uint32_t>(b->requested);
        p->ring.take(static_cast<float *>(buf->datas[0].data), frames);
        buf->datas[0].chunk->offset = 0;
        buf->datas[0].chunk->stride = static_cast<std::int32_t>(stride);
        buf->datas[0].chunk->size = frames * stride;
    }
    api().queue(p->plays, b);
}

const pw_stream_events &events(bool reads) {
    static pw_stream_events r = [] {
        pw_stream_events x{};
        x.version = PW_VERSION_STREAM_EVENTS;
        x.state_changed = on_state;
        x.param_changed = on_param;
        x.process = read_process;
        return x;
    }();
    static pw_stream_events w = [] {
        pw_stream_events x{};
        x.version = PW_VERSION_STREAM_EVENTS;
        x.state_changed = on_state;
        x.process = play_process;
        return x;
    }();
    return reads ? r : w;
}

// One end of a piece. Hold the loop's lock.
pw_stream *open_end(Fx *fx, Piece *p, const std::string &group, const std::string &name, const char *what, const char *target, bool reads, bool sink, bool wakes = false) {
    bool mic = !target;
    auto &a = api();
    pw_properties *props = a.props_new(
        PW_KEY_MEDIA_TYPE, "Audio",
        PW_KEY_MEDIA_CATEGORY, reads ? "Capture" : "Playback",
        PW_KEY_MEDIA_ROLE, "Production",
        PW_KEY_APP_NAME, "Lantern Audio",
        PW_KEY_NODE_NAME, name.c_str(),
        PW_KEY_NODE_DESCRIPTION, what,
        // Never anywhere but where it's told (WirePlumber 0.5), and with no
        // volume or place remembered from before.
        "node.dont-fallback", "true",
        "state.restore-props", "false",
        "state.restore-target", "false",
        // Both ends in the same beat, and never linked to each other.
        "node.group", group.c_str(),
        "node.link-group", group.c_str(),
        // Reading doesn't keep the sound system awake by itself. Only the
        // limiter's sink is woken (`wakes`): nothing plays into it until the
        // Stream mix moves over, and waking up then would leave a gap.
        PW_KEY_NODE_PASSIVE, reads && !wakes ? "true" : "false",
        PW_KEY_STREAM_CAPTURE_SINK, reads && sink ? "true" : "false",
        // What listens to a mic ends with it, rather than hear another one.
        PW_KEY_NODE_DONT_RECONNECT, sink ? "false" : "true",
        nullptr);
    if (!props) return nullptr;
    if (target) a.props_set(props, PW_KEY_TARGET_OBJECT, target);
    // (Internal: only Lantern's own routes look for it, so it isn't in the
    // desktop's list of mics and never becomes the default one.)
    if (mic) a.props_set(props, PW_KEY_MEDIA_CLASS, "Audio/Source/Internal");
    pw_stream *s = a.stream_new(a.get_loop(fx->loop), name.c_str(), props, &events(reads), p);
    if (!s) return nullptr;
    std::uint8_t mem[1024];
    spa_pod_builder b = SPA_POD_BUILDER_INIT(mem, sizeof mem);
    spa_audio_info_raw info{};
    info.format = SPA_AUDIO_FORMAT_F32;
    // No rate: the sound system's own, whatever it is.
    std::uint32_t channels = reads ? p->channels : kChannels;
    info.channels = channels;
    if (channels == kSurround) {
        // The order src/surround.rs has them in.
        const std::uint32_t places[kSurround] = {SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR, SPA_AUDIO_CHANNEL_FC, SPA_AUDIO_CHANNEL_LFE,
                                                 SPA_AUDIO_CHANNEL_RL, SPA_AUDIO_CHANNEL_RR, SPA_AUDIO_CHANNEL_SL, SPA_AUDIO_CHANNEL_SR};
        for (std::uint32_t i = 0; i < kSurround; i++) info.position[i] = places[i];
    } else if (channels == 2) {
        info.position[0] = SPA_AUDIO_CHANNEL_FL;
        info.position[1] = SPA_AUDIO_CHANNEL_FR;
    } else {
        info.position[0] = SPA_AUDIO_CHANNEL_MONO;
    }
    const spa_pod *params[1] = {spa_format_audio_raw_build(&b, SPA_PARAM_EnumFormat, &info)};
    auto flags = static_cast<pw_stream_flags>((mic ? 0 : PW_STREAM_FLAG_AUTOCONNECT) | PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_RT_PROCESS);
    if (a.stream_connect(s, reads ? PW_DIRECTION_INPUT : PW_DIRECTION_OUTPUT, PW_ID_ANY, flags, params, 1) < 0) {
        a.stream_destroy(s);
        return nullptr;
    }
    return s;
}

// Hold the loop's lock. PipeWire waits for its sound thread to let go of a
// stream before it's gone, so nothing uses the piece after this.
void close_ends(Piece *p) {
    if (p->plays) api().stream_destroy(p->plays);
    if (p->reads) api().stream_destroy(p->reads);
    p->plays = p->reads = nullptr;
}
} // namespace

void *lantern_fx_new() {
    auto &a = api();
    if (!a.ok) return nullptr;
    auto *fx = new Fx;
    fx->loop = a.loop_new("lantern-extras", nullptr);
    if (!fx->loop || a.loop_start(fx->loop) < 0) {
        if (fx->loop) a.loop_destroy(fx->loop);
        delete fx;
        return nullptr;
    }
    return fx;
}

// Every piece must have been dropped first.
void lantern_fx_free(void *handle) {
    auto *fx = static_cast<Fx *>(handle);
    if (!fx) return;
    api().loop_stop(fx->loop);
    api().loop_destroy(fx->loop);
    delete fx;
}

void *lantern_fx_lane(void *handle, const char *id, const char *from, const char *to, std::uint32_t channels, int from_sink, lantern_fx_run run, void *ctx) {
    auto *fx = static_cast<Fx *>(handle);
    if (!fx || !id || !from || !to || !run || (channels != kChannels && channels != kSurround)) return nullptr;
    auto &a = api();
    auto *p = new Piece;
    p->run = run;
    p->ctx = ctx;
    p->channels = channels;
    p->work.resize(kFrames * channels);
    std::string group = std::string("lantern_audio.fxrun.") + id;
    a.lock(fx->loop);
    // The playing end first: the reading end hands its sound to it.
    p->plays = from_sink ? open_end(fx, p, group, group + ".out", "Channel extras (Lantern Audio)", to, false, true) : open_end(fx, p, group, to, "Your voice (Lantern Audio)", nullptr, false, true);
    if (p->plays) p->reads = open_end(fx, p, group, group + ".in", "Channel extras (Lantern Audio)", from, true, from_sink != 0, std::strcmp(id, "stream") == 0);
    bool ok = p->plays && p->reads;
    if (!ok) close_ends(p);
    a.unlock(fx->loop);
    if (!ok) {
        delete p;
        return nullptr;
    }
    return p;
}

void *lantern_fx_ear(void *handle, const char *from, lantern_fx_run hear, void *ctx) {
    auto *fx = static_cast<Fx *>(handle);
    if (!fx || !from || !hear) return nullptr;
    auto &a = api();
    auto *p = new Piece;
    p->run = hear;
    p->ctx = ctx;
    p->channels = 1;
    p->work.resize(kFrames);
    a.lock(fx->loop);
    p->reads = open_end(fx, p, "lantern_audio.fxrun.ear", "lantern_audio.fxrun.ear.in", "Hears when you talk (Lantern Audio)", from, true, false);
    a.unlock(fx->loop);
    if (!p->reads) {
        delete p;
        return nullptr;
    }
    return p;
}

int lantern_fx_alive(void *piece) {
    auto *p = static_cast<Piece *>(piece);
    return p && !p->dead.load() ? 1 : 0;
}

void lantern_fx_drop(void *handle, void *piece) {
    auto *fx = static_cast<Fx *>(handle);
    auto *p = static_cast<Piece *>(piece);
    if (!fx || !p) return;
    api().lock(fx->loop);
    close_ends(p);
    api().unlock(fx->loop);
    delete p;
}

#endif

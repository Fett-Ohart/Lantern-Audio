// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//
// Plays a short sound the app made itself (a soft beep for the ear tuning
// test) or recorded for the person (the mic test) on one output, through
// PipeWire.
//
// The stream goes to the output it was opened for and nowhere else: if that
// output is unplugged, the stream ends rather than play on another one. A
// new sound, or stopping, fades the old one out over a few milliseconds, so
// there's never a click.
//
// Like the meters, PipeWire is opened at run time; without its headers at
// build time the functions below do nothing.

#include <cstddef>
#include <cstdint>

extern "C" {
void *lantern_player_new(const char *target, const char *description);
void lantern_player_play(void *handle, const float *samples, std::size_t frames, int loop);
void lantern_player_stop(void *handle);
int lantern_player_busy(void *handle);
int lantern_player_alive(void *handle);
void lantern_player_free(void *handle);
// For the unit tests: a player with no output, and the sound it would send.
void *lantern_player_offline();
void lantern_player_render(void *handle, float *out, std::size_t frames);
}

#ifndef LANTERN_HAVE_PIPEWIRE

void *lantern_player_new(const char *, const char *) { return nullptr; }
void lantern_player_play(void *, const float *, std::size_t, int) {}
void lantern_player_stop(void *) {}
int lantern_player_busy(void *) { return 0; }
int lantern_player_alive(void *) { return 0; }
void lantern_player_free(void *) {}
void *lantern_player_offline() { return nullptr; }
void lantern_player_render(void *, float *, std::size_t) {}

#else

#include <atomic>
#include <cmath>
#include <cstring>
#include <mutex>
#include <vector>

#include "pw_api.h"

namespace {
using lantern_pw::api;

constexpr std::uint32_t kRate = 48000;
constexpr std::uint32_t kChannels = 2;
// Fading out takes 10 ms.
constexpr float kFadeStep = 1.0f / (kRate / 100);
// A minute at most; nothing the app plays is longer.
constexpr std::size_t kMostFrames = std::size_t(kRate) * 60;

struct Player {
    pw_thread_loop *loop = nullptr;
    pw_stream *stream = nullptr;
    std::atomic<bool> dead{false};
    std::mutex m;
    // What plays now, and what waits for it to fade out.
    std::vector<float> now, next;
    bool now_loops = false, next_loops = false;
    bool leaving = false; // `now` is fading out
    std::size_t at = 0;
    float gain = 1.0f;

    bool playing() const { return !now.empty() || !next.empty(); }

    void fill(float *out, std::uint32_t frames) {
        std::lock_guard<std::mutex> g(m);
        for (std::uint32_t i = 0; i < frames; i++) {
            if (now.empty() && !next.empty()) {
                now.swap(next);
                now_loops = next_loops;
                at = 0;
                gain = 1.0f;
                leaving = false;
            }
            if (now.empty()) {
                out[i * 2] = out[i * 2 + 1] = 0.0f;
                continue;
            }
            out[i * 2] = now[at * 2] * gain;
            out[i * 2 + 1] = now[at * 2 + 1] * gain;
            at++;
            if (leaving) gain -= kFadeStep;
            bool over = at * 2 >= now.size();
            if (over && now_loops) at = 0;
            if ((over && !now_loops) || (leaving && gain <= 0.0f)) now.clear();
        }
    }
};

void on_state(void *data, pw_stream_state, pw_stream_state state, const char *) {
    if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED) static_cast<Player *>(data)->dead.store(true);
}

void process(void *data) {
    auto *p = static_cast<Player *>(data);
    pw_buffer *b = api().dequeue(p->stream);
    if (!b) return;
    spa_buffer *buf = b->buffer;
    if (buf->n_datas > 0 && buf->datas[0].data) {
        std::uint32_t stride = sizeof(float) * kChannels;
        std::uint32_t frames = buf->datas[0].maxsize / stride;
        if (b->requested > 0 && b->requested < frames) frames = static_cast<std::uint32_t>(b->requested);
        p->fill(static_cast<float *>(buf->datas[0].data), frames);
        buf->datas[0].chunk->offset = 0;
        buf->datas[0].chunk->stride = static_cast<std::int32_t>(stride);
        buf->datas[0].chunk->size = frames * stride;
    }
    api().queue(p->stream, b);
}

const pw_stream_events &events() {
    static pw_stream_events e = [] {
        pw_stream_events x{};
        x.version = PW_VERSION_STREAM_EVENTS;
        x.state_changed = on_state;
        x.process = process;
        return x;
    }();
    return e;
}

void free_player(Player *p) {
    if (!p) return;
    auto &a = api();
    if (p->loop) {
        a.lock(p->loop);
        if (p->stream) a.stream_destroy(p->stream);
        p->stream = nullptr;
        a.unlock(p->loop);
        a.loop_stop(p->loop);
        a.loop_destroy(p->loop);
    }
    delete p;
}

} // namespace

void *lantern_player_new(const char *target, const char *description) {
    auto &a = api();
    if (!a.ok || !target || !*target) return nullptr;
    auto *p = new Player;
    p->loop = a.loop_new("lantern-player", nullptr);
    if (!p->loop || a.loop_start(p->loop) < 0) {
        if (p->loop) a.loop_destroy(p->loop);
        p->loop = nullptr;
        delete p;
        return nullptr;
    }
    a.lock(p->loop);
    pw_properties *props = a.props_new(
        PW_KEY_MEDIA_TYPE, "Audio",
        PW_KEY_MEDIA_CATEGORY, "Playback",
        PW_KEY_MEDIA_ROLE, "Test",
        PW_KEY_NODE_DONT_RECONNECT, "true",
        "node.dont-fallback", "true",
        // The desktop keeps a volume per app; one left over from another
        // time would spoil what the test measures.
        "state.restore-props", "false",
        PW_KEY_TARGET_OBJECT, target,
        PW_KEY_APP_NAME, "Lantern Audio",
        PW_KEY_NODE_NAME, "lantern_audio.player",
        PW_KEY_NODE_DESCRIPTION, description && *description ? description : "Lantern Audio",
        nullptr);
    bool ok = props != nullptr;
    if (ok) {
        p->stream = a.stream_new(a.get_loop(p->loop), "lantern-player", props, &events(), p);
        ok = p->stream != nullptr;
    }
    if (ok) {
        std::uint8_t mem[1024];
        spa_pod_builder b = SPA_POD_BUILDER_INIT(mem, sizeof mem);
        spa_audio_info_raw info{};
        info.format = SPA_AUDIO_FORMAT_F32;
        info.rate = kRate;
        info.channels = kChannels;
        info.position[0] = SPA_AUDIO_CHANNEL_FL;
        info.position[1] = SPA_AUDIO_CHANNEL_FR;
        const spa_pod *params[1] = {spa_format_audio_raw_build(&b, SPA_PARAM_EnumFormat, &info)};
        auto flags = static_cast<pw_stream_flags>(PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS);
        ok = a.stream_connect(p->stream, PW_DIRECTION_OUTPUT, PW_ID_ANY, flags, params, 1) >= 0;
    }
    a.unlock(p->loop);
    if (!ok) {
        free_player(p);
        return nullptr;
    }
    return p;
}

void lantern_player_play(void *handle, const float *samples, std::size_t frames, int loop) {
    auto *p = static_cast<Player *>(handle);
    if (!p || !samples || frames == 0) return;
    if (frames > kMostFrames) frames = kMostFrames;
    std::vector<float> fresh(samples, samples + frames * kChannels);
    // Never past full scale, whatever it's given.
    for (float &x : fresh) x = std::isfinite(x) ? (x > 1.0f ? 1.0f : x < -1.0f ? -1.0f : x) : 0.0f;
    std::lock_guard<std::mutex> g(p->m);
    p->next.swap(fresh);
    p->next_loops = loop != 0;
    p->leaving = !p->now.empty();
}

void lantern_player_stop(void *handle) {
    auto *p = static_cast<Player *>(handle);
    if (!p) return;
    std::lock_guard<std::mutex> g(p->m);
    p->next.clear();
    p->leaving = !p->now.empty();
}

int lantern_player_busy(void *handle) {
    auto *p = static_cast<Player *>(handle);
    if (!p) return 0;
    std::lock_guard<std::mutex> g(p->m);
    return p->playing() ? 1 : 0;
}

int lantern_player_alive(void *handle) {
    auto *p = static_cast<Player *>(handle);
    return p && !p->dead.load() ? 1 : 0;
}

void lantern_player_free(void *handle) { free_player(static_cast<Player *>(handle)); }

void *lantern_player_offline() { return new Player; }

void lantern_player_render(void *handle, float *out, std::size_t frames) {
    auto *p = static_cast<Player *>(handle);
    if (p && out) p->fill(out, static_cast<std::uint32_t>(frames));
}

#endif

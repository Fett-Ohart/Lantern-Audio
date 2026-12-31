// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//
// Plays a short sound the app made itself (a soft beep for the ear tuning
// test) or recorded for the person (the mic test) on one output, through
// PipeWire.
//
// The stream goes to the output it was opened for and nowhere else. Asking
// PipeWire's session manager for that isn't enough: WirePlumber 0.4 sends a
// stream whose output is missing to the default one, or Lantern Audio's own
// guard parks it on a silent node. So the player looks for itself: it sends
// silence until it sees its stream linked to that output and to nothing
// else, and it ends when the output goes away or no such link comes. A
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
// How loud from now on, 0 to 1. While something plays it glides there.
void lantern_player_volume(void *handle, float volume);
int lantern_player_busy(void *handle);
int lantern_player_alive(void *handle);
void lantern_player_feed(void *handle, const float *samples, std::size_t frames);
int lantern_player_ready(void *handle);
void lantern_player_free(void *handle);
// Where the stream is now, in words, for the check on a real PipeWire. It
// has device names in it, so it never goes in the log.
void lantern_player_where(void *handle, char *out, std::size_t size);
// For the unit tests: a player with no output, and the sound it would send.
void *lantern_player_offline();
void lantern_player_render(void *handle, float *out, std::size_t frames);
int lantern_player_tell(void *handle, char what, std::uint32_t id, std::uint32_t from, std::uint32_t to, const char *name);
}

#if defined(_WIN32)
// PawOS: src/paw_streams.rs has these.
#elif !defined(LANTERN_HAVE_PIPEWIRE)

void *lantern_player_new(const char *, const char *) { return nullptr; }
void lantern_player_play(void *, const float *, std::size_t, int) {}
void lantern_player_stop(void *) {}
void lantern_player_volume(void *, float) {}
int lantern_player_busy(void *) { return 0; }
int lantern_player_alive(void *) { return 0; }
void lantern_player_feed(void *, const float *, std::size_t) {}
int lantern_player_ready(void *) { return 0; }
void lantern_player_free(void *) {}
void lantern_player_where(void *, char *out, std::size_t size) { if (out && size) *out = 0; }
void *lantern_player_offline() { return nullptr; }
void lantern_player_render(void *, float *, std::size_t) {}
int lantern_player_tell(void *, char, std::uint32_t, std::uint32_t, std::uint32_t, const char *) { return 0; }

#else

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <mutex>
#include <string>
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
// How long the stream may go without its output before it ends.
constexpr auto kPatience = std::chrono::seconds(3);

// Which nodes and links there are, as PipeWire tells it, and so whether a
// stream plays into the one output it's for.
struct Links {
    std::string target;
    std::map<std::uint32_t, std::string> nodes;
    struct Link { std::uint32_t from, to, port; };
    std::map<std::uint32_t, Link> links;
    // Left and right outputs, and the node each is on.
    std::map<std::uint32_t, std::uint32_t> sides;

    bool there() const {
        for (auto &n : nodes) if (n.second == target) return true;
        return false;
    }
    // Linked to the target, both sides of it, and to nothing else.
    bool right(std::uint32_t me) const {
        bool any = false;
        for (auto &l : links) {
            if (l.second.from != me) continue;
            auto to = nodes.find(l.second.to);
            if (to == nodes.end() || to->second != target) return false;
            any = true;
        }
        // A side with no link of its own would play to nobody. (A stream to
        // a one-channel output has no left and right.)
        for (auto &s : sides) {
            if (s.second != me) continue;
            bool linked = false;
            for (auto &l : links) linked = linked || l.second.port == s.first;
            if (!linked) return false;
        }
        return any;
    }
};

struct Player {
    pw_thread_loop *loop = nullptr;
    pw_stream *stream = nullptr;
    std::atomic<bool> dead{false};
    // Sound is let out only while the stream is linked where it should be.
    std::atomic<bool> open{false};
    // The rest of these belong to the loop (hold its lock elsewhere).
    pw_registry *registry = nullptr;
    spa_hook listener{};
    Links seen;
    bool was_open = false;
    int state = PW_STREAM_STATE_UNCONNECTED;
    std::chrono::steady_clock::time_point closed_at = std::chrono::steady_clock::now();
    std::mutex m;
    // What plays now, and what waits for it to fade out.
    std::vector<float> now, next;
    bool now_loops = false, next_loops = false;
    bool leaving = false; // `now` is fading out
    std::size_t at = 0;
    float gain = 1.0f;
    // How loud it plays, and where that is going.
    float volume = 1.0f, volume_goal = 1.0f;
    // Sound that keeps coming (from another PC), once `feed` was used.
    bool fed = false, flowing = false;
    std::deque<float> feed;
    float last[2] = {0.0f, 0.0f};
    float feed_gain = 0.0f;
    // More waits after the sound ran dry; and the least that waited lately.
    std::size_t extra = 0;
    std::size_t least = SIZE_MAX;
    int looks = 0, nudge = 0;

    // Play what keeps coming. A little waits at all times, so sound that
    // comes in bursts over Wi-Fi plays evenly; and the two PCs' clocks never
    // run quite alike, so now and then one step is left out or played twice
    // to stay near that amount.
    void flow(float *out, std::uint32_t frames) {
        const std::size_t aim = std::max<std::size_t>(kRate * 35 / 1000, frames + kRate / 100) + extra;
        const std::size_t low = frames + kRate / 200;
        std::size_t have = feed.size() / kChannels;
        if (have > aim * 4) {
            feed.erase(feed.begin(), feed.begin() + static_cast<std::ptrdiff_t>((have - aim) * kChannels));
            have = aim;
            feed_gain = 0.0f;
        }
        if (!flowing && have >= aim) { flowing = true; feed_gain = 0.0f; }
        least = std::min(least, have);
        if (++looks >= 25) {
            nudge = least < low ? -1 : least > low + kRate / 50 ? 1 : 0;
            least = SIZE_MAX;
            looks = 0;
        }
        for (std::uint32_t i = 0; i < frames; i++) {
            if (flowing && feed.size() < kChannels) {
                flowing = false;
                extra = std::min<std::size_t>(extra + kRate / 50, kRate / 10);
            }
            if (!flowing) {
                // Ran dry: down to silence softly, without a click.
                for (std::uint32_t c = 0; c < kChannels; c++) out[i * kChannels + c] = last[c] *= 0.98f;
                continue;
            }
            if (feed_gain < 1.0f) feed_gain = std::min(1.0f, feed_gain + kFadeStep);
            for (std::uint32_t c = 0; c < kChannels; c++) out[i * kChannels + c] = last[c] = feed[c] * feed_gain;
            if (nudge < 0 && i % 480 == 120) continue;
            feed.erase(feed.begin(), feed.begin() + kChannels);
            if (nudge > 0 && i % 480 == 120 && feed.size() >= kChannels) feed.erase(feed.begin(), feed.begin() + kChannels);
        }
    }

    bool playing() const { return !now.empty() || !next.empty(); }

    void fill(float *out, std::uint32_t frames) {
        std::lock_guard<std::mutex> g(m);
        // What there is to play waits until the way is right.
        if (!open.load()) {
            std::memset(out, 0, sizeof(float) * kChannels * frames);
            // What was stopped is over: nobody hears it fade.
            if (leaving) {
                now.clear();
                leaving = false;
            }
            // (What comes meanwhile is old by the time the way is right.)
            feed.clear();
            flowing = false;
            return;
        }
        if (fed) return flow(out, frames);
        for (std::uint32_t i = 0; i < frames; i++) {
            if (now.empty() && !next.empty()) {
                now.swap(next);
                now_loops = next_loops;
                at = 0;
                gain = 1.0f;
                leaving = false;
            }
            if (now.empty()) {
                volume = volume_goal;
                out[i * 2] = out[i * 2 + 1] = 0.0f;
                continue;
            }
            volume += std::clamp(volume_goal - volume, -kFadeStep, kFadeStep);
            out[i * 2] = now[at * 2] * gain * volume;
            out[i * 2 + 1] = now[at * 2 + 1] * gain * volume;
            at++;
            if (leaving) gain -= kFadeStep;
            bool over = at * 2 >= now.size();
            if (over && now_loops) at = 0;
            if ((over && !now_loops) || (leaving && gain <= 0.0f)) now.clear();
        }
    }
};

// Look again at where the stream (node `me`) goes, after anything changed.
void look_as(Player *p, std::uint32_t me) {
    bool right = me != PW_ID_ANY && p->seen.right(me);
    if (!right && p->open.load()) p->closed_at = std::chrono::steady_clock::now();
    p->open.store(right);
    p->was_open = p->was_open || right;
    // The output was there and went away (unplugged): that's the end.
    if (p->was_open && !p->seen.there()) p->dead.store(true);
}

void look(Player *p) { look_as(p, p->stream ? api().stream_node(p->stream) : PW_ID_ANY); }

void on_state(void *data, pw_stream_state, pw_stream_state state, const char *) {
    auto *p = static_cast<Player *>(data);
    p->state = state;
    if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED) {
        p->open.store(false);
        p->dead.store(true);
        return;
    }
    look(p);
}

void on_global(void *data, std::uint32_t id, std::uint32_t, const char *type, std::uint32_t, const spa_dict *props) {
    auto *p = static_cast<Player *>(data);
    if (!type || !props) return;
    auto number = [&](const char *key) {
        const char *v = spa_dict_lookup(props, key);
        return v ? static_cast<std::uint32_t>(std::strtoul(v, nullptr, 10)) : PW_ID_ANY;
    };
    if (std::strcmp(type, PW_TYPE_INTERFACE_Node) == 0) {
        const char *name = spa_dict_lookup(props, PW_KEY_NODE_NAME);
        p->seen.nodes[id] = name ? name : "";
    } else if (std::strcmp(type, PW_TYPE_INTERFACE_Link) == 0) {
        p->seen.links[id] = {number(PW_KEY_LINK_OUTPUT_NODE), number(PW_KEY_LINK_INPUT_NODE), number(PW_KEY_LINK_OUTPUT_PORT)};
    } else if (std::strcmp(type, PW_TYPE_INTERFACE_Port) == 0) {
        const char *way = spa_dict_lookup(props, PW_KEY_PORT_DIRECTION);
        const char *side = spa_dict_lookup(props, PW_KEY_AUDIO_CHANNEL);
        if (!way || !side || std::strcmp(way, "out") != 0 || (std::strcmp(side, "FL") != 0 && std::strcmp(side, "FR") != 0)) return;
        p->seen.sides[id] = number(PW_KEY_NODE_ID);
    } else {
        return;
    }
    look(p);
}

void on_global_remove(void *data, std::uint32_t id) {
    auto *p = static_cast<Player *>(data);
    if (p->seen.nodes.erase(id) + p->seen.links.erase(id) + p->seen.sides.erase(id) > 0) look(p);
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

// Zero a buffer's whole memory before it's given back or reused: a
// recording of the person's voice must not linger in freed memory. (Never
// on the sound thread: it's done where sound is handed over or stopped.)
void wipe(std::vector<float> &v) {
    if (v.capacity() > 0) explicit_bzero(v.data(), v.capacity() * sizeof(float));
    v.clear();
}

void free_player(Player *p) {
    if (!p) return;
    auto &a = api();
    if (p->loop) {
        a.lock(p->loop);
        if (p->registry) {
            spa_hook_remove(&p->listener);
            a.proxy_destroy(reinterpret_cast<pw_proxy *>(p->registry));
            p->registry = nullptr;
        }
        // Disconnected first, freed once the loop has stopped (see
        // free_stream in pw_link_audio.cpp: a queued call must find it).
        if (p->stream) a.stream_disconnect(p->stream);
        a.unlock(p->loop);
        a.loop_stop(p->loop);
        if (p->stream) a.stream_destroy(p->stream);
        p->stream = nullptr;
        a.loop_destroy(p->loop);
    }
    wipe(p->now);
    wipe(p->next);
    delete p;
}

} // namespace

void *lantern_player_new(const char *target, const char *description) {
    auto &a = api();
    if (!a.ok || !target || !*target) return nullptr;
    auto *p = new Player;
    p->seen.target = target;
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
    if (ok) {
        // Without this view of the links nothing would ever be let out.
        pw_core *core = a.stream_core(p->stream);
        p->registry = core ? pw_core_get_registry(core, PW_VERSION_REGISTRY, 0) : nullptr;
        ok = p->registry != nullptr;
        if (ok) pw_registry_add_listener(p->registry, &p->listener, &registry_events(), p);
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
    {
        std::lock_guard<std::mutex> g(p->m);
        p->next.swap(fresh);
        p->next_loops = loop != 0;
        p->leaving = !p->now.empty();
    }
    // (What was waiting before.)
    wipe(fresh);
}

void lantern_player_volume(void *handle, float volume) {
    auto *p = static_cast<Player *>(handle);
    if (!p || !std::isfinite(volume)) return;
    std::lock_guard<std::mutex> g(p->m);
    p->volume_goal = std::clamp(volume, 0.0f, 1.0f);
}

void lantern_player_feed(void *handle, const float *samples, std::size_t frames) {
    auto *p = static_cast<Player *>(handle);
    if (!p || !samples) return;
    std::lock_guard<std::mutex> g(p->m);
    p->fed = true;
    // Half a second at most.
    if (p->feed.size() > kRate) p->feed.clear();
    for (std::size_t i = 0; i < frames * kChannels; i++) {
        float x = samples[i];
        p->feed.push_back(std::isfinite(x) ? std::clamp(x, -1.0f, 1.0f) : 0.0f);
    }
}

void lantern_player_stop(void *handle) {
    auto *p = static_cast<Player *>(handle);
    if (!p) return;
    std::lock_guard<std::mutex> g(p->m);
    wipe(p->next);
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
    if (!p || p->dead.load()) return 0;
    if (p->open.load() || !p->loop) return 1;
    auto &a = api();
    a.lock(p->loop);
    bool waited = !p->open.load() && std::chrono::steady_clock::now() - p->closed_at > kPatience;
    a.unlock(p->loop);
    if (waited) p->dead.store(true);
    return waited ? 0 : 1;
}

int lantern_player_ready(void *handle) {
    auto *p = static_cast<Player *>(handle);
    return p && !p->dead.load() && p->open.load() ? 1 : 0;
}

void lantern_player_where(void *handle, char *out, std::size_t size) {
    auto *p = static_cast<Player *>(handle);
    if (!out || !size) return;
    *out = 0;
    if (!p || !p->loop) return;
    auto &a = api();
    a.lock(p->loop);
    std::uint32_t me = p->stream ? a.stream_node(p->stream) : PW_ID_ANY;
    std::string to;
    for (auto &l : p->seen.links) {
        if (l.second.from != me) continue;
        auto n = p->seen.nodes.find(l.second.to);
        to += (to.empty() ? "" : ", ") + (n == p->seen.nodes.end() ? "an unknown node" : n->second);
    }
    const char *state = p->state == PW_STREAM_STATE_ERROR ? "error" : p->state == PW_STREAM_STATE_CONNECTING ? "connecting"
        : p->state == PW_STREAM_STATE_PAUSED ? "paused" : p->state == PW_STREAM_STATE_STREAMING ? "streaming" : "unconnected";
    std::snprintf(out, size, "stream %s, for %s (%s), linked to [%s], sound let out: %s, ended: %s", state, p->seen.target.c_str(),
                  p->seen.there() ? "there" : "not there", to.c_str(), p->open.load() ? "yes" : "no", p->dead.load() ? "yes" : "no");
    a.unlock(p->loop);
}

void lantern_player_free(void *handle) { free_player(static_cast<Player *>(handle)); }

void *lantern_player_offline() {
    auto *p = new Player;
    p->open.store(true);
    return p;
}

// Tell an offline player about a node ("n"), a link ("l", with the port it's
// from as its name), a left or right output ("p", `from` a node) or something
// gone ("r"), then say whether sound is let out (1), and whether it ended (2).
int lantern_player_tell(void *handle, char what, std::uint32_t id, std::uint32_t from, std::uint32_t to, const char *name) {
    auto *p = static_cast<Player *>(handle);
    if (what == 'n') p->seen.nodes[id] = name;
    if (what == 'l') p->seen.links[id] = {from, to, name && *name ? static_cast<std::uint32_t>(std::strtoul(name, nullptr, 10)) : PW_ID_ANY};
    if (what == 'p') p->seen.sides[id] = from;
    if (what == 'r') { p->seen.nodes.erase(id); p->seen.links.erase(id); p->seen.sides.erase(id); }
    if (what == 't') p->seen.target = name;
    look_as(p, 7);
    return (p->open.load() ? 1 : 0) | (p->dead.load() ? 2 : 0);
}

void lantern_player_render(void *handle, float *out, std::size_t frames) {
    auto *p = static_cast<Player *>(handle);
    if (p && out) p->fill(out, static_cast<std::uint32_t>(frames));
}

#endif

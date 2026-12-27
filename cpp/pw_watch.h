// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//
// Keeps a listening stream honest: sound counts only while the stream is
// fed by the one node it was opened for.
//
// Asking the session manager for that isn't enough: WirePlumber 0.4 ignores
// node.dont-fallback, and when the node isn't ready to link to yet it joins
// the stream to the default device instead (or Lantern Audio's guard parks
// it on the silent no-mic), and with node.dont-reconnect it then stays
// there. So the stream looks at its own links, as PipeWire tells of them.
// Used by the captures (pw_link_audio.cpp) and the meters (pw_meters.cpp).
//
// Include only when LANTERN_HAVE_PIPEWIRE is defined.
#pragma once

#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>
#include <utility>

#include "pw_api.h"

namespace lantern_pw {

// How long a stream may go without being linked where it should be, before
// it's over (and is opened again by whoever opened it).
constexpr auto kPatience = std::chrono::seconds(3);
// After a wrong link goes (and at the start), sound waits this long more:
// a buffer filled through that link can still be on its way.
constexpr auto kSettle = std::chrono::milliseconds(100);

// Which nodes and links there are, as PipeWire tells it, and so whether a
// stream takes its sound from the one node it's for.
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

class Watch {
    using Clock = std::chrono::steady_clock;

public:
    // Begin, once the stream is connected. False if its links can't be seen,
    // and then no sound would ever count. Call with the loop locked.
    bool start(pw_stream *stream, const char *target) {
        stop();
        pw_core *core = api().stream_core(stream);
        registry_ = core ? pw_core_get_registry(core, PW_VERSION_REGISTRY, 0) : nullptr;
        if (!registry_) return false;
        stream_ = stream;
        seen_.target = target;
        closed_at_ = Clock::now();
        pw_registry_add_listener(registry_, &listener_, &registry_events(), this);
        // Sound waits until the links that are there already are known.
        core_ = core;
        pw_core_add_listener(core, &core_listener_, &core_events(), this);
        sync_seq_ = pw_core_sync(core, PW_ID_CORE, 0);
        return true;
    }

    // Stop, and forget everything. Call with the loop locked, before the
    // stream is destroyed.
    void stop() {
        if (core_) {
            spa_hook_remove(&core_listener_);
            core_ = nullptr;
        }
        if (registry_) {
            spa_hook_remove(&listener_);
            api().proxy_destroy(reinterpret_cast<pw_proxy *>(registry_));
            registry_ = nullptr;
        }
        stream_ = nullptr;
        seen_ = Links{};
        sync_seq_ = -1;
        synced_ = was_linked_ = false;
        open_.store(false);
        linked_.store(false);
        gone_.store(false);
    }

    // The stream's own state changed (on the loop).
    void state(pw_stream_state state) {
        if (!stream_) return;
        if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED) {
            open_.store(false);
            linked_.store(false);
            return;
        }
        look();
    }

    // Whether sound that comes in now counts (on the loop): none until
    // PipeWire has told of the links there were, none until the target has
    // fed the stream once, none while another node feeds it, and none for a
    // moment after one did. (With no link at all, after that, what comes is
    // silence, and it counts.)
    // (Also from PipeWire's own sound thread, so only atomics here.)
    bool keep() const { return open_.load() && Clock::now().time_since_epoch().count() >= clean_from_.load(); }

    // Fed by the target and nothing else right now.
    bool linked() const { return linked_.load(); }

    // The target was there and went away.
    bool gone() const { return gone_.load(); }

    // Not linked where it should be for too long, or never. Call with the
    // loop locked.
    bool waited(std::chrono::seconds patience = kPatience) const { return !linked_.load() && Clock::now() - closed_at_ > patience; }

private:
    // Look again at where the stream takes its sound from.
    void look() {
        std::uint32_t me = stream_ ? api().stream_node(stream_) : PW_ID_ANY;
        bool known = me != PW_ID_ANY;
        bool right = known && seen_.right(me);
        if (!right && linked_.load()) closed_at_ = Clock::now();
        linked_.store(right);
        // Not before it has been on its own node once: silence from before
        // that isn't the node's.
        bool clean = synced_ && known && !seen_.wrong(me) && (right || was_linked_);
        if (clean && !open_.load()) clean_from_.store((Clock::now() + kSettle).time_since_epoch().count());
        open_.store(clean);
        was_linked_ = was_linked_ || right;
        // The node was there and went away (unplugged, or PipeWire restarted).
        if (was_linked_ && !seen_.there()) gone_.store(true);
    }

    static void on_global(void *data, std::uint32_t id, std::uint32_t, const char *type, std::uint32_t, const spa_dict *props) {
        Watch *w = static_cast<Watch *>(data);
        if (!type || !props) return;
        auto number = [&](const char *key) {
            const char *v = spa_dict_lookup(props, key);
            return v ? static_cast<std::uint32_t>(std::strtoul(v, nullptr, 10)) : PW_ID_ANY;
        };
        if (std::strcmp(type, PW_TYPE_INTERFACE_Node) == 0) {
            // (A target that's only a number is a node's serial: apps can
            // share a name.)
            const std::string &t = w->seen_.target;
            bool serial = !t.empty() && t.find_first_not_of("0123456789") == std::string::npos;
            const char *name = spa_dict_lookup(props, serial ? PW_KEY_OBJECT_SERIAL : PW_KEY_NODE_NAME);
            w->seen_.nodes[id] = name ? name : "";
        } else if (std::strcmp(type, PW_TYPE_INTERFACE_Link) == 0) {
            w->seen_.links[id] = {number(PW_KEY_LINK_OUTPUT_NODE), number(PW_KEY_LINK_INPUT_NODE)};
        } else {
            return;
        }
        w->look();
    }

    static void on_global_remove(void *data, std::uint32_t id) {
        Watch *w = static_cast<Watch *>(data);
        if (w->seen_.nodes.erase(id) + w->seen_.links.erase(id) > 0) w->look();
    }

    // PipeWire has told of everything there was when the stream began.
    static void on_done(void *data, std::uint32_t id, int seq) {
        Watch *w = static_cast<Watch *>(data);
        if (id != PW_ID_CORE || seq != w->sync_seq_ || w->synced_) return;
        w->synced_ = true;
        w->look();
    }

    static const pw_core_events &core_events() {
        static pw_core_events e = [] {
            pw_core_events x{};
            x.version = PW_VERSION_CORE_EVENTS;
            x.done = on_done;
            return x;
        }();
        return e;
    }

    static const pw_registry_events &registry_events() {
        static pw_registry_events e = [] {
            pw_registry_events x{};
            x.version = PW_VERSION_REGISTRY_EVENTS;
            x.global = on_global;
            x.global_remove = on_global_remove;
            return x;
        }();
        return e;
    }

    std::atomic<bool> open_{false};
    std::atomic<bool> linked_{false};
    std::atomic<bool> gone_{false};
    // The rest belong to the loop (hold its lock elsewhere).
    pw_stream *stream_ = nullptr;
    pw_registry *registry_ = nullptr;
    spa_hook listener_{};
    pw_core *core_ = nullptr;
    spa_hook core_listener_{};
    int sync_seq_ = -1;
    bool synced_ = false;
    bool was_linked_ = false;
    std::atomic<Clock::rep> clean_from_{Clock::now().time_since_epoch().count()};
    Clock::time_point closed_at_ = Clock::now();
    Links seen_;
};

} // namespace lantern_pw

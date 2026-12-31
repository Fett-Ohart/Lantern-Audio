// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//
// Hears from PipeWire at once when an app starts or stops playing, or a
// sound device comes or goes, so the mixer needn't wait for its next look.
// It only listens: what changed is read the usual way (src/sound_notice.rs).
extern "C" {
void *lantern_notice_new(void (*tell)(void *), void *who);
int lantern_notice_alive(void *handle);
void lantern_notice_free(void *handle);
}

#ifdef LANTERN_HAVE_PIPEWIRE

#include "pw_api.h"

#include <atomic>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <set>

namespace {

using lantern_pw::api;

struct Notice {
    pw_thread_loop *loop = nullptr;
    pw_context *context = nullptr;
    pw_core *core = nullptr;
    pw_registry *registry = nullptr;
    spa_hook core_listener{};
    spa_hook listener{};
    // The nodes that matter (other programs' sound, and real devices), and
    // the links from them.
    std::set<std::uint32_t> nodes, links;
    std::atomic<bool> lost{false};
    void (*tell)(void *) = nullptr;
    void *who = nullptr;
};

bool matters(const spa_dict *props) {
    const char *kind = spa_dict_lookup(props, PW_KEY_MEDIA_CLASS);
    const char *name = spa_dict_lookup(props, PW_KEY_NODE_NAME);
    if (name && std::strncmp(name, "lantern_audio.", 14) == 0) return false;
    return kind && (std::strcmp(kind, "Stream/Output/Audio") == 0 || std::strncmp(kind, "Audio/", 6) == 0);
}

void on_global(void *data, std::uint32_t id, std::uint32_t, const char *type, std::uint32_t, const spa_dict *props) {
    auto *w = static_cast<Notice *>(data);
    if (!type || !props) return;
    if (std::strcmp(type, PW_TYPE_INTERFACE_Node) == 0 && matters(props)) {
        w->nodes.insert(id);
    } else if (std::strcmp(type, PW_TYPE_INTERFACE_Link) == 0) {
        const char *from = spa_dict_lookup(props, PW_KEY_LINK_OUTPUT_NODE);
        if (!from || w->nodes.count(static_cast<std::uint32_t>(std::strtoul(from, nullptr, 10))) == 0) return;
        w->links.insert(id);
    } else {
        return;
    }
    w->tell(w->who);
}

void on_global_remove(void *data, std::uint32_t id) {
    auto *w = static_cast<Notice *>(data);
    if (w->nodes.erase(id) + w->links.erase(id) > 0) w->tell(w->who);
}

void on_error(void *data, std::uint32_t id, int, int res, const char *) {
    // The sound system went away (a restart, say).
    if (id == PW_ID_CORE && res == -EPIPE) static_cast<Notice *>(data)->lost.store(true);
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

const pw_core_events &core_events() {
    static pw_core_events e = [] {
        pw_core_events x{};
        x.version = PW_VERSION_CORE_EVENTS;
        x.error = on_error;
        return x;
    }();
    return e;
}

} // namespace

void lantern_notice_free(void *handle) {
    auto *w = static_cast<Notice *>(handle);
    if (!w) return;
    auto &a = api();
    // Once the loop has stopped nothing calls `tell` any more.
    a.loop_stop(w->loop);
    if (w->registry) {
        spa_hook_remove(&w->listener);
        a.proxy_destroy(reinterpret_cast<pw_proxy *>(w->registry));
    }
    if (w->core) {
        spa_hook_remove(&w->core_listener);
        a.core_disconnect(w->core);
    }
    if (w->context) a.context_destroy(w->context);
    a.loop_destroy(w->loop);
    delete w;
}

// `tell` is called on PipeWire's own thread: it must be quick, and never
// call back in here.
void *lantern_notice_new(void (*tell)(void *), void *who) {
    auto &a = api();
    if (!a.ok || !tell) return nullptr;
    auto *w = new Notice;
    w->tell = tell;
    w->who = who;
    w->loop = a.loop_new("lantern-notice", nullptr);
    if (!w->loop) {
        delete w;
        return nullptr;
    }
    // (Nothing runs in the loop yet, so no lock is needed here.)
    w->context = a.context_new(a.get_loop(w->loop), nullptr, 0);
    w->core = w->context ? a.context_connect(w->context, nullptr, 0) : nullptr;
    if (w->core) {
        pw_core_add_listener(w->core, &w->core_listener, &core_events(), w);
        w->registry = pw_core_get_registry(w->core, PW_VERSION_REGISTRY, 0);
    }
    if (w->registry) pw_registry_add_listener(w->registry, &w->listener, &registry_events(), w);
    if (!w->registry || a.loop_start(w->loop) < 0) {
        lantern_notice_free(w);
        return nullptr;
    }
    return w;
}

int lantern_notice_alive(void *handle) {
    auto *w = static_cast<Notice *>(handle);
    return w && !w->lost.load();
}

#elif !defined(_WIN32) // (PawOS: src/paw_streams.rs has these.)

void *lantern_notice_new(void (*)(void *), void *) { return nullptr; }
int lantern_notice_alive(void *) { return 0; }
void lantern_notice_free(void *) {}

#endif

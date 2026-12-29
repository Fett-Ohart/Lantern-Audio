// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Lantern Audio's channels and mixes as PipeWire devices (stage 5).
//!
//! Everything is one config file in the person's own PipeWire folder,
//! `~/.config/pipewire/pipewire.conf.d/50-lantern-audio.conf`. PipeWire
//! reads it at start, so the channels show up in KDE's (or any desktop's)
//! sound settings and keep working even when Lantern Audio isn't running.
//! No password is needed, and removing the file takes everything away.
//!
//! - Each channel that apps play into (Chat, Music, Game ...) is a sound
//!   output of its own (a PipeWire "null sink").
//! - The Mic channel is the Beacn mic (or another mic) itself.
//! - "Your mix" is what you hear. It's sent on to your listening device
//!   (headphones or speakers), which must be a real device: never a Lantern
//!   channel, which would feed itself.
//! - The other mixes (Stream mix, Voice chat mic, Recording 2 and 3) show up
//!   as microphones, so OBS or a voice chat app can pick them.
//! - Each tick in the routing grid is a "loopback" from a channel into a mix.
//!
//! Node names come from fixed short names here, never from what the person
//! types; their names for the channels only go in the descriptions, quoted.
//!
//! WirePlumber 0.4 (Ubuntu 24.04, Mint 22, Debian 12) ignores
//! `node.dont-fallback`, so two more files go in the person's WirePlumber
//! folder with it: a small script that keeps Lantern Audio's routes off
//! other devices ([`GUARD_SCRIPT`]), and the line that loads it. WirePlumber
//! 0.5 and later don't read that folder's `.lua` files.

use std::path::{Path, PathBuf};

/// Channels in mixer order after Main Out, with their fixed short names.
/// The first is the mic.
pub const CHANNELS: [&str; 8] = ["mic", "chat", "music", "browser", "game", "system", "extra1", "extra2"];
/// Mixes in the routing grid's order. The first is "Your mix".
pub const MIXES: [&str; 5] = ["you", "stream", "voicechat", "rec2", "rec3"];
/// Every node Lantern Audio makes starts with this.
pub const PREFIX: &str = "lantern_audio.";
pub const FILE_NAME: &str = "50-lantern-audio.conf";

/// What the config file describes.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The person's names for the channels, in `CHANNELS` order.
    pub channel_names: Vec<String>,
    /// Which channels go to each mix, in `MIXES` order, one bool per channel.
    pub sends: Vec<Vec<bool>>,
    /// The mic to use for the Mic channel (a PipeWire node name).
    pub mic: Option<String>,
    /// Where "Your mix" is played (a PipeWire node name).
    pub listen_on: Option<String>,
    /// The Beacn Studio's second port (Link 1 each way), and other inputs
    /// played into channels.
    pub port: PortRoutes,
    /// Channels the person took away, in `CHANNELS` order (never the mic):
    /// they're made out of sight, for when one is added again. Empty means none are.
    pub gone: Vec<bool>,
    /// The surround output is wanted, and plays into this channel (a place in
    /// `CHANNELS`).
    pub surround: Option<usize>,
}

/// How many other inputs (a capture card, a second mic) can be channels.
pub const INPUTS: usize = 2;

/// The Beacn Studio's second USB port ("Link"): which mix goes out of it to
/// the second computer, and which channel the second computer's sound plays
/// into. Experimental until a real Studio has been tried.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PortRoutes {
    /// Which mix goes out (a place in `MIXES`), if any.
    pub out_mix: Option<usize>,
    /// The Studio's Link 1 output (a PipeWire node name), when it's there.
    pub out_to: Option<String>,
    /// The Studio's Link 1 input (a PipeWire node name), when it's there.
    pub in_from: Option<String>,
    /// Which channel the second computer's sound plays into (a place in
    /// `CHANNELS`, never the mic), if any.
    pub in_channel: Option<usize>,
    /// Other inputs played into channels: the input (a PipeWire node name),
    /// when it's there, and the channel.
    pub inputs: [Option<(String, usize)>; INPUTS],
}

impl PortRoutes {
    /// Where the mix going out is taken from, and where it goes: a real
    /// Studio output, or Lantern Audio's silent node.
    pub fn out_ends(&self) -> (String, String) {
        match (self.out_mix.filter(|m| *m < MIXES.len()), self.out_to.as_deref().filter(|n| usable_node_name(n))) {
            (Some(m), Some(to)) => (mix_node(m), to.to_string()),
            // Not from the node it goes to: its sound would go round.
            _ => (no_output_node(), off_node()),
        }
    }
    /// Where the second computer's sound comes from and which channel it
    /// goes into: never the mic channel, never one of Lantern Audio's own
    /// nodes as the source.
    pub fn in_ends(&self) -> (String, String) {
        into_channel(self.in_from.as_deref(), self.in_channel)
    }
    /// The same for another input.
    pub fn input_ends(&self, i: usize) -> (String, String) {
        let one = self.inputs[i].as_ref();
        into_channel(one.map(|(n, _)| n.as_str()), one.map(|(_, c)| *c))
    }
    /// Every one of these loopbacks: its name, what it's called, where its
    /// sound comes from (true: a mix, false: an input) and where it goes.
    pub fn all(&self) -> Vec<(String, String, bool, (String, String))> {
        let mut v = vec![
            (port_out_name(), "A mix to the Studio's second port (Lantern Audio)".to_string(), true, self.out_ends()),
            (port_in_name(), "The Studio's second port to a channel (Lantern Audio)".to_string(), false, self.in_ends()),
        ];
        v.extend((0..INPUTS).map(|i| (input_name(i), format!("Input {} to a channel (Lantern Audio)", i + 1), false, self.input_ends(i))));
        v
    }
}

fn into_channel(from: Option<&str>, channel: Option<usize>) -> (String, String) {
    match (from.filter(|n| usable_node_name(n)), channel.filter(|c| (1..CHANNELS.len()).contains(c))) {
        (Some(from), Some(c)) => (from.to_string(), channel_node(c)),
        _ => (no_mic_node(), off_node()),
    }
}

/// The loopback that plays another input into a channel.
pub fn input_name(i: usize) -> String {
    format!("{PREFIX}input{}", i + 1)
}
/// The loopback that sends a mix out of the Studio's second port.
pub fn port_out_name() -> String {
    format!("{PREFIX}portout")
}
/// The loopback that plays the Studio's second port into a channel.
pub fn port_in_name() -> String {
    format!("{PREFIX}portin")
}

impl Layout {
    /// Built from the mixer's routing strings (one '1' or '0' per channel).
    pub fn from_routes(channel_names: &[String], routes: &[String], mic: Option<String>, listen_on: Option<String>) -> Self {
        let sends = (0..MIXES.len())
            .map(|m| {
                let r = routes.get(m).map(String::as_str).unwrap_or("");
                (0..CHANNELS.len()).map(|c| r.as_bytes().get(c) == Some(&b'1')).collect()
            })
            .collect();
        Self { channel_names: channel_names.to_vec(), sends, mic, listen_on, port: PortRoutes::default(), gone: Vec::new(), surround: None }
    }
}

/// Plain mix names, as the routing grid shows them.
const MIX_NAMES: [&str; 5] = ["Your mix", "Stream mix", "Voice chat mic", "Recording 2", "Recording 3"];
const DEFAULT_CHANNEL_NAMES: [&str; 8] = ["Mic", "Chat", "Music", "Browser", "Game", "System", "Extra 1", "Extra 2"];

pub fn channel_node(i: usize) -> String {
    format!("{PREFIX}channel.{}", CHANNELS[i])
}
pub fn mix_node(m: usize) -> String {
    format!("{PREFIX}mix.{}", MIXES[m])
}
/// The mic that apps like OBS or a voice chat app pick for a mix (not Your mix).
pub fn mix_mic_node(m: usize) -> String {
    format!("{PREFIX}mic.{}", MIXES[m])
}

/// The output that takes 7.1 sound, for games: heard in a channel, as if from
/// speakers all around (src/surround.rs). Only there while it's turned on.
pub fn surround_node() -> String {
    format!("{PREFIX}surround")
}
/// The loopback that takes it into its channel. Without the extras' helper
/// PipeWire itself mixes the eight channels down to two on the way.
pub fn surround_route() -> String {
    format!("{PREFIX}route.surround")
}

/// Where an unticked route's sound goes: nowhere anyone listens.
pub fn off_node() -> String {
    format!("{PREFIX}off")
}
/// What the mic routes listen to when no Beacn mic is plugged in: silence,
/// so they never pick up some other mic by mistake. (On WirePlumber 0.4 the
/// guard script parks them here when the mic goes away.)
///
/// It's also the desktop's default mic when there's no real one: it shows
/// up in mic lists as "No mic (Lantern Audio)", with a low priority so any
/// real mic wins. Without it, WirePlumber would pick one of the mix mics
/// (say the Stream mix) as the default mic, and an app that records the
/// default mic would get the stream's sound.
pub fn no_mic_node() -> String {
    format!("{PREFIX}nomic")
}
/// The desktop's default output when there's no real one: silence. It shows
/// up in output lists as "No output (Lantern Audio)", with a low priority so
/// any real output wins. Without it, WirePlumber would pick one of the
/// channels (say Chat), and every app's sound would go into the mixes that
/// channel is ticked for: the stream or a voice chat. (WirePlumber makes a
/// silent "Dummy Output" of its own when there are no outputs at all, but
/// the channels count as outputs.)
pub fn no_output_node() -> String {
    format!("{PREFIX}nooutput")
}
/// The priority of the no-mic and no-output nodes, for WirePlumber's pick
/// of the default: above the channels and mix mics (which have none), below
/// any real device (ALSA's and Bluetooth's are in the hundreds or more).
const STAND_IN_PRIORITY: &str = "priority.session = 5";

/// What a channel that isn't in use is called.
const SPARE_NAME: &str = "Unused channel (Lantern Audio)";
/// Mixes are sinks that only Lantern Audio uses. "Internal" keeps them out of
/// the desktop's list of outputs (it only lists plain "Audio/Sink").
pub const MIX_CLASS: &str = "Audio/Sink/Internal";

/// A quoted string for PipeWire's config format. Control characters become
/// spaces, zero-width and text-direction characters are left out, quotes
/// and backslashes are escaped, and it's cut to 64 letters.
pub fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    // The same cleaning as channel names (emoji keep their joiners and flag
    // tags), so the name PipeWire shows matches the mixer's and the
    // "restart to show new names" note goes away.
    let kept = crate::app_settings::drop_invisible(s);
    let cut: String = kept.chars().take(64).collect();
    for c in crate::app_settings::drop_invisible(&cut).chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A node's name, quoted whole: cut short, it would be another node's, or
/// none's.
fn quoted_node(name: &str) -> String {
    format!("\"{}\"", name.replace(|c: char| !(c.is_ascii_alphanumeric() || "._:-".contains(c)), ""))
}

/// A node name from PipeWire itself (for the mic and the listening device).
/// Only plain names are used, and never one of Lantern Audio's own.
pub fn usable_node_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.len() <= 200
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c))
        && !name.starts_with(PREFIX)
}

fn channel_name(l: &Layout, i: usize) -> String {
    let n = l.channel_names.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or(DEFAULT_CHANNEL_NAMES[i]);
    format!("{n} (Lantern Audio)")
}

/// A null sink. `extra` are more `key = value` lines (fixed text, never
/// what the person types).
fn null_sink(node: &str, description: &str, class: &str, extra: &[&str]) -> String {
    null_sink_with(node, description, class, STEREO, extra)
}

const STEREO: &str = "FL FR";
/// The order src/surround.rs has them in.
const SURROUND: &str = "FL FR FC LFE RL RR SL SR";

fn null_sink_with(node: &str, description: &str, class: &str, places: &str, extra: &[&str]) -> String {
    let extra: String = extra.iter().map(|l| format!("      {l}\n")).collect();
    format!(
        "  {{ factory = adapter\n    args = {{\n      factory.name = support.null-audio-sink\n      node.name = {}\n      node.description = {}\n      media.class = {class}\n      audio.position = [ {places} ]\n      monitor.channel-volumes = true\n      node.virtual = true\n      object.linger = true\n{extra}    }}\n  }}\n",
        quoted(node),
        quoted(description)
    )
}

/// A loopback: `from` (a sink's sound, or a mic) into `to`.
///
/// Lantern Audio moves these while it runs (ticking a route, picking a
/// listening device), so they must not be "dont-reconnect": WirePlumber
/// won't move those, and removes them when their device goes away.
/// "dont-fallback" keeps one from falling back to the default device when
/// its own goes away, which could otherwise feed Your mix into a Lantern
/// channel or pick up another mic. WirePlumber 0.5 and later do that
/// themselves; WirePlumber 0.4 ignores it, so the guard script
/// ([`GUARD_SCRIPT`]) parks such a route on Lantern Audio's own silent node
/// instead, whether the app is running or not.
///
/// WirePlumber keeps each stream's volume and mute, keyed on its
/// `application.id` if it has one, else its `media.name`. The loopback's
/// `media.name` is the description, which has the channel's name in it, so
/// a renamed channel would come back at full volume and unmuted. Each side
/// gets its node name as `application.id`, which never changes.
fn loopback(name: &str, description: &str, from: &str, from_is_sink: bool, to: &str) -> String {
    let (input, output) = (format!("{name}.in"), format!("{name}.out"));
    format!(
        "  {{ name = libpipewire-module-loopback\n    args = {{\n      node.description = {}\n      capture.props = {{\n        node.name = {}\n        target.object = {}\n        stream.capture.sink = {from_is_sink}\n        node.passive = true\n        node.dont-fallback = true\n        audio.position = [ FL FR ]\n        application.id = {}\n      }}\n      playback.props = {{\n        node.name = {}\n        target.object = {}\n        node.dont-fallback = true\n        audio.position = [ FL FR ]\n        application.id = {}\n      }}\n    }}\n  }}\n",
        quoted(description),
        quoted_node(&input),
        quoted_node(from),
        quoted_node(&input),
        quoted_node(&output),
        quoted_node(to),
        quoted_node(&output),
    )
}

/// A mix's sound offered as a mic.
fn mix_mic(m: usize, name: &str) -> String {
    format!(
        "  {{ name = libpipewire-module-loopback\n    args = {{\n      node.description = {}\n      capture.props = {{\n        node.name = {}\n        target.object = {}\n        stream.capture.sink = true\n        node.passive = true\n        node.dont-fallback = true\n        audio.position = [ FL FR ]\n      }}\n      playback.props = {{\n        node.name = {}\n        node.description = {}\n        media.class = Audio/Source\n        node.virtual = true\n        audio.position = [ FL FR ]\n      }}\n    }}\n  }}\n",
        quoted(&format!("{name} (Lantern Audio)")),
        quoted(&format!("{}.in", mix_mic_node(m))),
        quoted(&mix_node(m)),
        quoted(&mix_mic_node(m)),
        quoted(&format!("{name} (Lantern Audio)")),
    )
}

/// The whole config file.
pub fn render(l: &Layout) -> String {
    let mic = l.mic.as_deref().filter(|n| usable_node_name(n));
    let listen = l.listen_on.as_deref().filter(|n| usable_node_name(n));
    let mut objects = String::new();
    let gone = |i: usize| i > 0 && l.gone.get(i).copied().unwrap_or(false);
    // One that was taken away is still made, out of sight of the desktop and
    // silent: so it's there at once when it's added again, with no restart.
    for i in 1..CHANNELS.len() {
        if gone(i) {
            objects += &null_sink(&channel_node(i), SPARE_NAME, MIX_CLASS, &[]);
        } else {
            objects += &null_sink(&channel_node(i), &channel_name(l, i), "Audio/Sink", &[]);
        }
    }
    for (m, name) in MIX_NAMES.iter().enumerate() {
        objects += &null_sink(&mix_node(m), &format!("{name} (Lantern Audio mix)"), MIX_CLASS, &[]);
    }
    // Where a channel's sound comes out after its extras (EQ and so on), and
    // where the Stream mix's goes in for its limiter, and where Your mix comes
    // out with the sound picked for listening. Only used while
    // Lantern Audio is running and has some on (src/fx.rs).
    let surround = l.surround.filter(|c| (1..CHANNELS.len()).contains(c) && !gone(*c));
    if surround.is_some() {
        objects += &null_sink_with(&surround_node(), "Surround (Lantern Audio)", "Audio/Sink", SURROUND, &[]);
    }
    for id in crate::fx::all_ids().filter(|id| *id != crate::fx::SURROUND || surround.is_some()) {
        objects += &null_sink(&crate::fx::sink(id), "Channel extras (Lantern Audio)", MIX_CLASS, &[]);
    }
    objects += &null_sink(&off_node(), "Unticked routes (Lantern Audio)", MIX_CLASS, &[]);
    // Silent stand-ins for the desktop's default mic and output when there's
    // no real one (WirePlumber picks only plain and virtual sources and plain
    // sinks, by priority).
    objects += &null_sink(&no_mic_node(), "No mic (Lantern Audio)", "Audio/Source/Virtual", &[STAND_IN_PRIORITY]);
    objects += &null_sink(&no_output_node(), "No output (Lantern Audio)", "Audio/Sink", &[STAND_IN_PRIORITY]);
    // Every channel has a route into every mix, so ticking one on the
    // Routing page only moves its sound (no restart). Unticked ones go to
    // the "off" sink, which nothing listens to.
    let mut modules = String::new();
    for (m, mix_name) in MIX_NAMES.iter().enumerate() {
        for (i, ch) in CHANNELS.iter().enumerate() {
            let on = !gone(i) && l.sends.get(m).and_then(|s| s.get(i)).copied().unwrap_or(false);
            let to = if on { mix_node(m) } else { off_node() };
            let route = format!("{PREFIX}route.{ch}.{}", MIXES[m]);
            let desc = format!("{} to {mix_name}", channel_name(l, i));
            if i == 0 {
                let from = mic.map(String::from).unwrap_or_else(no_mic_node);
                modules += &loopback(&route, &desc, &from, false, &to);
            } else {
                modules += &loopback(&route, &desc, &channel_node(i), true, &to);
            }
        }
    }
    // Every mix but Your mix shows up as a mic for other apps to record.
    for (m, name) in MIX_NAMES.iter().enumerate().skip(1) {
        modules += &mix_mic(m, name);
    }
    if let Some(c) = surround {
        modules += &loopback(&surround_route(), "Surround to its channel (Lantern Audio)", &surround_node(), true, &channel_node(c));
    }
    // Your mix to the listening device (or nowhere until there is one; the
    // app moves it while it runs).
    let dev = listen.map(String::from).unwrap_or_else(off_node);
    modules += &loopback(&format!("{PREFIX}listen"), "Your mix to your listening device (Lantern Audio)", &mix_node(0), true, &dev);
    // The Studio's second port, both ways, and other inputs (parked on
    // silent nodes until the device and a choice are there; the app moves
    // them while it runs).
    for (name, desc, mix, (from, to)) in l.port.all() {
        modules += &loopback(&name, &desc, &from, mix, &to);
    }
    format!(
        "# Written by Lantern Audio. It makes Lantern Audio's channels and mixes\n\
         # show up as sound devices. To take them away, turn\n\
         # \"Add Lantern Audio's channels to my sound settings\" off in\n\
         # Lantern Audio's Settings: that removes this file and the small\n\
         # WirePlumber files that go with it.\n\
         # Changes made here by hand are replaced the next time Lantern Audio saves.\n\
         context.objects = [\n{objects}]\n\
         context.modules = [\n{}{modules}]\n",
        goes_first("rt.prio = 88")
    )
}

/// PipeWire's sound threads go before everything else, or a busy PC makes the
/// sound stutter. It asks the desktop's portal for that first, and when the
/// portal says no it doesn't ask the system's own service, rtkit, any more.
/// Some portals always say no (1.20 with PipeWire 1.0, as on Linux Mint 22),
/// but aren't running yet when the sound system starts at log-in: so sound
/// lost its place with every restart of it. This asks rtkit straight away.
/// PipeWire's own try comes before it, and counts where this one can't.
fn goes_first(more: &str) -> String {
    format!("  {{ name = libpipewire-module-rt args = {{ nice.level = -11 {more} rtportal.enabled = false }} flags = [ ifexists nofail ] }}\n")
}

/// The same for pipewire-pulse, which plays most apps' sound: its own small
/// file, in `pipewire-pulse.conf.d` next to `pipewire.conf.d`.
fn pulse_file(path: &Path) -> Option<PathBuf> {
    wp_dir(path)?;
    Some(path.parent()?.parent()?.join("pipewire-pulse.conf.d").join(FILE_NAME))
}

fn pulse_text() -> String {
    format!("# Written by Lantern Audio with its sound devices, and removed with them.\n# It lets the sound go before other work, also after a restart of it.\ncontext.modules = [\n{}]\n", goes_first(""))
}

/// The helper's own PipeWire settings (see [`goes_first`]): PipeWire's plain
/// ones for a program, and that.
pub fn helper_text() -> String {
    format!(
        "context.properties = {{ log.level = 0 }}\n\
         context.spa-libs = {{\n  audio.convert.* = audioconvert/libspa-audioconvert\n  support.* = support/libspa-support\n}}\n\
         context.modules = [\n{}\
         {{ name = libpipewire-module-protocol-native }}\n\
         {{ name = libpipewire-module-client-node }}\n\
         {{ name = libpipewire-module-client-device }}\n\
         {{ name = libpipewire-module-adapter }}\n\
         {{ name = libpipewire-module-metadata }}\n\
         {{ name = libpipewire-module-session-manager }}\n]\n",
        goes_first("")
    )
}

/// `~/.config/pipewire/pipewire.conf.d/50-lantern-audio.conf`.
pub fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()).map(|h| h.join(".config")))?;
    Some(base.join("pipewire").join("pipewire.conf.d").join(FILE_NAME))
}

/// The WirePlumber 0.4 line that loads [`GUARD_SCRIPT`], in
/// `~/.config/wireplumber/policy.lua.d/`. It puts the script first in the
/// list WirePlumber loads, so the script hears that a device went away
/// before WirePlumber's policy looks for a new target.
pub const GUARD_LOADER: &str = r##"-- Written by Lantern Audio, and removed when its sound devices are turned
-- off (or delete it, with ../scripts/lantern-audio-guard.lua). It loads
-- that script first of all, so the script hears that a device went away
-- before WirePlumber's policy does.
local others = components or {}
components = { { "lantern-audio-guard.lua", type = "script/lua", optional = true } }
for _, v in ipairs(others) do
  table.insert(components, v)
end
for k, v in pairs(others) do
  if type(k) ~= "number" then components[k] = v end
end
"##;

/// The WirePlumber 0.4 script, in `~/.config/wireplumber/scripts/`: when the
/// mic or listening device of a route goes away, the route is parked on
/// `lantern_audio.nomic` or `lantern_audio.off` (never the default device),
/// and moved back when the device returns.
pub const GUARD_SCRIPT: &str = r##"-- Written by Lantern Audio, and removed when its sound devices are turned
-- off. WirePlumber 0.4 ignores node.dont-fallback, so when the mic or the
-- listening device of one of Lantern Audio's routes went away, the route
-- was moved to the default device: another mic, or one of Lantern Audio's
-- own channels. This parks such a route on Lantern Audio's own silent node
-- instead, and moves it back when its device returns. Only lantern_audio.*
-- streams that set node.dont-fallback are touched. (WirePlumber 0.5 and
-- later don't read this folder; they keep to node.dont-fallback.)
--
-- 60-lantern-audio.lua loads this before WirePlumber's policy, so it hears
-- that a node went away first, and the route is parked before the policy
-- looks for a new target.

local PREFIX = "lantern_audio."
local SAFE_IN = "lantern_audio.nomic"
local SAFE_OUT = "lantern_audio.off"
-- Parked routes, by node id: the target each goes back to.
local parked = {}
-- Where each of them is meanwhile, by node id.
local parked_on = {}
-- Routes waiting to go back, by node id.
local returning = {}
-- Nodes that went away, by name and serial, until they come back.
local gone_nodes = {}

-- Globals, so the managers live as long as the script.
nodes_om = ObjectManager { Interest { type = "node" } }
linkables_om = ObjectManager {
  Interest {
    type = "SiLinkable",
    Constraint { "item.factory.name", "c", "si-audio-adapter", "si-node" },
    Constraint { "active-features", "!", 0, type = "gobject" },
  }
}
metadata_om = ObjectManager {
  Interest { type = "metadata", Constraint { "metadata.name", "=", "default" } }
}

local function guarded (p)
  local name = p["node.name"] or ""
  local class = p["media.class"] or ""
  local flag = p["node.dont-fallback"]
  return name:sub(1, #PREFIX) == PREFIX and class:sub(1, 7) == "Stream/"
      and (flag == "true" or flag == "1")
end

-- Your mix never goes silent because its headset went away: it plays on
-- another real output until that one is back, as the computer's sound does
-- without Lantern Audio. The likeliest one to be heard is the one with the
-- highest priority; a screen comes last.
local LISTEN = PREFIX .. "listen.out"
local function other_output ()
  local best, most
  for si in linkables_om:iterate { Constraint { "media.class", "=", "Audio/Sink" } } do
    local q = si.properties
    local name = q["node.name"] or ""
    local lower = name:lower()
    -- (A Beacn Studio's second port goes to another computer.)
    local port = lower:find("beacn") and lower:find("__line")
    if name:sub(1, #PREFIX) ~= PREFIX and not gone_nodes[name] and not port then
      local score = tonumber(q["priority.session"]) or 0
      if lower:find("hdmi") or lower:find("displayport") or lower:find("iec958") then
        score = score - 100000
      end
      if not most or score > most then
        best, most = name, score
      end
    end
  end
  return best
end

-- As loud as it may be on an output it only stands on meanwhile: half of
-- the fader (its cube). What was right for speakers could hurt in a headset.
local MEANWHILE = 0.5 * 0.5 * 0.5
-- How loud Your mix was, by node id, for when its own device is back.
local before = {}
-- The same in a file: WirePlumber remembers the lowered volume, so after a
-- restart or a login on the stand-in it still has to come up again.
local memory = State("lantern-audio")
-- It belongs to one device (kept_on): another one never gets it.
local kept, kept_on = nil, nil
for k, v in pairs(memory:load() or {}) do
  local at, x = tonumber((k:gsub("^loud%.", ""))), tonumber(v)
  if k == "loud.on" then
    kept_on = v
  elseif at and x then
    kept = kept or {}
    kept[at] = x
  end
end
if not kept_on then
  kept = nil
end

local function keep (volumes, on)
  kept, kept_on = volumes, volumes and on
  local t = { ["loud.on"] = kept_on }
  for i, x in ipairs(volumes or {}) do
    t["loud." .. i] = tostring(x)
  end
  memory:save(t)
end

local function set_loud (id, volumes)
  local node = nodes_om:lookup { Constraint { "bound-id", "=", id, type = "gobject" } }
  if not node or #volumes == 0 then
    return
  end
  local v = { "Spa:Float" }
  for _, x in ipairs(volumes) do
    table.insert(v, x)
  end
  node:set_params("Props", Pod.Object {
    "Spa:Pod:Object:Param:Props", "Props", channelVolumes = Pod.Array(v) })
end

local function hold_down (id, own)
  local node = nodes_om:lookup { Constraint { "bound-id", "=", id, type = "gobject" } }
  if not node or before[id] then
    return
  end
  for p in node:iterate_params("Props") do
    local pod = p:parse()
    local now = pod and pod.properties and pod.properties.channelVolumes
    if type(now) == "table" then
      local was, less = {}, {}
      for _, x in ipairs(now) do
        if type(x) == "number" then
          table.insert(was, x)
          table.insert(less, math.min(x, MEANWHILE))
        end
      end
      if #was > 0 then
        before[id] = kept_on == own and kept or was
        keep(before[id], own)
        set_loud(id, less)
        return
      end
    end
  end
end

local function safe_for (p)
  if p["node.name"] == LISTEN then
    return other_output() or SAFE_OUT
  end
  if (p["media.class"] or ""):find("Input") then
    return SAFE_IN
  end
  return SAFE_OUT
end

-- A target is a node name or an object.serial.
local function find (om, target, kind)
  return om:lookup { Constraint { "node.name", "=", target, type = kind } }
      or (tonumber(target) and
          om:lookup { Constraint { "object.serial", "=", target, type = kind } })
end

-- Ready to link to: WirePlumber has its item.
local function linkable (target)
  return not gone_nodes[target] and find(linkables_om, target) ~= nil
end

-- Not there at all (a node that is still starting up doesn't count).
local function missing (target)
  return gone_nodes[target]
      or (find(linkables_om, target) == nil and find(nodes_om, target, "pw") == nil)
end

-- Where the route should go: the target it was parked from, else the one
-- the app or a sound settings page picked, else the one in the config file.
local function wanted (m, p)
  local id = tonumber(p["node.id"])
  local want = parked[id] or m:find(id, "target.object") or p["target.object"]
  if want == "-1" or want == SAFE_IN or want == SAFE_OUT then
    return nil
  end
  return want
end

local function park (m, si, want)
  local id = tonumber(si.properties["node.id"])
  local to = safe_for(si.properties)
  parked[id] = want
  parked_on[id] = to
  Log.info(si, "lantern-audio: " .. want .. " is gone, parking on " .. to)
  if si.properties["node.name"] == LISTEN and to ~= SAFE_OUT then
    hold_down(id, want)
  end
  m:set(id, "target.object", "Spa:String", to)
end

-- Back on its own device: as loud as before, once the sound has moved over.
local function loud_again (id, want)
  local was = before[id] or kept
  if not was or kept_on ~= want then
    return
  end
  before[id] = was
  Core.timeout_add(500, function ()
    -- (Still its own device: another one may have been picked meanwhile.)
    local m = metadata_om:lookup()
    local si = linkables_om:lookup { Constraint { "node.id", "=", tostring(id) } }
    local there = m and si and wanted(m, si.properties) == want
    if before[id] == was and not parked[id] and linkable(want) and there then
      set_loud(id, was)
      before[id] = nil
      keep(nil)
    end
    return false
  end)
end

local function check (si)
  local m = metadata_om:lookup()
  local p = si.properties
  if not m or not guarded(p) then
    return
  end
  local id = tonumber(p["node.id"])
  local want = id and wanted(m, p)
  if not want then
    return
  end
  if parked[id] and not linkable(want) and (missing(parked_on[id])
      or (p["node.name"] == LISTEN and parked_on[id] == SAFE_OUT and other_output())) then
    -- Where it was put meanwhile went away too, or there was nowhere to
    -- hear it and now there is.
    park(m, si, want)
  elseif parked[id] then
    if linkable(want) and not returning[id] then
      -- Wait one round trip, so the policy has the target's item too.
      returning[id] = true
      Core.sync(function ()
        returning[id] = nil
        local m = metadata_om:lookup()
        if m and parked[id] == want and linkable(want) then
          parked[id] = nil
          m:set(id, "target.object", "Spa:String", want)
          loud_again(id, want)
        end
      end)
    end
  elseif missing(want) then
    park(m, si, want)
  elseif kept and kept_on == want and not before[id] and p["node.name"] == LISTEN and linkable(want) then
    loud_again(id, want)
  end
end

local function streams ()
  return linkables_om:iterate { Constraint { "node.name", "#", PREFIX .. "*" } }
end

-- Check the routes that go to (or were parked from) the node with these
-- properties.
local function check_for (p)
  local m = metadata_om:lookup()
  if not m then
    return
  end
  local name, serial = p["node.name"], p["object.serial"]
  for si in streams() do
    local sp = si.properties
    if guarded(sp) then
      local want = wanted(m, sp)
      local at = parked_on[tonumber(sp["node.id"])]
      if want and (want == name or want == serial or (at and at == name)) then
        check(si)
      end
    end
  end
end

local function check_all ()
  for si in streams() do
    check(si)
  end
end

-- After logging in, the outputs come one by one, and Your mix may have been
-- parked in silence before the first was there. Looked at once they've all
-- had a moment, so it isn't the first one that happens to come.
local looking = false
local function look_again ()
  if looking then
    return
  end
  looking = true
  Core.timeout_add(1500, function ()
    looking = false
    for si in streams() do
      if si.properties["node.name"] == LISTEN and parked_on[tonumber(si.properties["node.id"])] == SAFE_OUT then
        check(si)
      end
    end
    return false
  end)
end

local function mark (p, value)
  for _, key in ipairs { p["node.name"], p["object.serial"] } do
    gone_nodes[key] = value
  end
end

nodes_om:connect("object-added", function (_, node)
  mark(node.properties, nil)
end)

nodes_om:connect("object-removed", function (_, node)
  local p = node.properties
  mark(p, true)
  check_for(p)
end)

linkables_om:connect("object-added", function (_, si)
  local p = si.properties
  mark(p, nil)
  if guarded(p) then
    check(si)
  else
    check_for(p)
    look_again()
  end
end)

linkables_om:connect("object-removed", function (_, si)
  local p = si.properties
  local id = tonumber(p["node.id"])
  if guarded(p) and id then
    parked[id] = nil
    returning[id] = nil
    before[id] = nil
  else
    check_for(p)
  end
end)

metadata_om:connect("object-added", function (_, m)
  m:connect("changed", function (_, subject, key, _, value)
    if key ~= "target.object" then
      return
    end
    if not parked[subject] then
      -- Another device was picked just after it came back to its own: how
      -- loud that one was isn't for this one.
      if before[subject] and value ~= kept_on then
        before[subject] = nil
        keep(nil)
      end
      return
    end
    -- Someone else (the app, or a sound settings page) picked a target:
    -- that choice stands, and is checked like any other.
    local si = linkables_om:lookup { Constraint { "node.id", "=", tostring(subject) } }
    if si and value ~= parked_on[subject] then
      parked[subject] = nil
      -- (Whoever picked it says how loud, too.)
      if before[subject] and value ~= kept_on then
        keep(nil)
      end
      before[subject] = nil
      check(si)
    end
  end)
  check_all()
end)

nodes_om:activate()
linkables_om:activate()
metadata_om:activate()
"##;

/// A Beacn Mic gives Linux four channels: your finished voice on the first
/// two, the voice from before its noise removal (with the room, the keyboard
/// and so on in it) on the third, and a quieter copy on the fourth. Linux
/// takes that for surround sound and mixes the "rear" two into the front
/// ones for every program that records in stereo or mono, so the noise the
/// Mic took out comes back in. This names the last two for what they are,
/// extra channels, which are never mixed in; a program that wants them can
/// still pick them. WirePlumber 0.4 reads the first file, 0.5 the second.
pub const MIC_RULE: &str = r##"-- Written by Lantern Audio, and removed when its sound devices are turned
-- off (or delete it). A Beacn mic's third and fourth channels aren't rear
-- speakers, so they mustn't be mixed into your voice.
if alsa_monitor and alsa_monitor.rules then
  table.insert(alsa_monitor.rules, {
    matches = {
      { { "node.name", "matches", "alsa_input.*BEACN*surround-40*" } },
      { { "node.name", "matches", "alsa_input.*Beacn*surround-40*" } },
    },
    apply_properties = { ["audio.position"] = "[ FL FR AUX0 AUX1 ]" },
  })
end
"##;
pub const MIC_RULE_05: &str = r##"# Written by Lantern Audio, and removed when its sound devices are turned
# off (or delete it). A Beacn mic's third and fourth channels aren't rear
# speakers, so they mustn't be mixed into your voice.
monitor.alsa.rules = [
  { matches = [
      { node.name = "~alsa_input.*BEACN.*surround-40.*" }
      { node.name = "~alsa_input.*Beacn.*surround-40.*" }
    ]
    actions = { update-props = { audio.position = "[ FL FR AUX0 AUX1 ]" } } }
]
"##;

/// The WirePlumber files that go with a device file in
/// `<config>/pipewire/pipewire.conf.d/`, under `<config>/wireplumber/`, in
/// the order they're written: the guard's script and its loader, then the
/// Beacn mic's rule for both kinds of WirePlumber.
const WP_FILES: [(&str, &str, &str); 4] = [
    ("scripts", "lantern-audio-guard.lua", GUARD_SCRIPT),
    ("policy.lua.d", "60-lantern-audio.lua", GUARD_LOADER),
    ("main.lua.d", "60-lantern-audio-mic.lua", MIC_RULE),
    ("wireplumber.conf.d", "60-lantern-audio-mic.conf", MIC_RULE_05),
];

/// `<config>/wireplumber/` for that device file. None for a device file kept
/// anywhere else.
pub fn wp_dir(path: &Path) -> Option<PathBuf> {
    let conf_d = path.parent()?;
    let pipewire = conf_d.parent()?;
    if conf_d.file_name()? != "pipewire.conf.d" || pipewire.file_name()? != "pipewire" {
        return None;
    }
    Some(pipewire.parent()?.join("wireplumber"))
}

/// Write one file if it changed (through a temporary file, so a half
/// written one is never read). True when it changed.
pub(crate) fn write_if_changed(path: &Path, text: &str) -> std::io::Result<bool> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    // This user's only: the device names in it hold serial numbers.
    crate::profiles::write_new(path, text.as_bytes(), Some(0o600))?;
    Ok(true)
}

fn remove_if_there(path: &Path) -> std::io::Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// What [`write_at`] changed on disk (PipeWire and WirePlumber need a
/// restart to pick up a change).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wrote {
    /// The device file.
    pub device: bool,
    /// The WirePlumber 0.4 guard's files.
    pub guard: bool,
}

/// Lantern Audio's note, in `<config>/wireplumber/`, of the folders it made
/// there for the guard (one per line, "." for that folder itself), so
/// turning sound devices off takes away only folders it made, and only
/// once they're empty. WirePlumber reads no such file.
const MADE_NOTE: &str = ".lantern-audio-folders";

/// The folders the guard's files go in, as the note names them, deepest
/// first.
const GUARD_DIRS: [&str; 5] = ["policy.lua.d", "main.lua.d", "wireplumber.conf.d", "scripts", "."];

fn guard_dir(wp: &Path, name: &str) -> PathBuf {
    if name == "." { wp.to_path_buf() } else { wp.join(name) }
}

/// Write the guard's files under `wp` (`<config>/wireplumber/`),
/// noting any folder made for them. True when a file changed.
fn write_guard(wp: &Path) -> std::io::Result<bool> {
    let mut made = Vec::new();
    let mut failed = None;
    for name in GUARD_DIRS.iter().rev() {
        let dir = guard_dir(wp, name);
        if dir.is_dir() {
            continue;
        }
        match std::fs::create_dir(&dir) {
            Ok(()) => made.push(*name),
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    if !made.is_empty() {
        let note = wp.join(MADE_NOTE);
        let mut text = std::fs::read_to_string(&note).unwrap_or_default();
        for name in made {
            if !text.lines().any(|l| l == name) {
                text.push_str(name);
                text.push('\n');
            }
        }
        if let Err(e) = std::fs::write(&note, text) {
            log::warn!("couldn't write {}: {e}", note.display());
        }
    }
    if let Some(e) = failed {
        return Err(e);
    }
    let mut changed = false;
    for (dir, name, text) in WP_FILES {
        changed |= write_if_changed(&wp.join(dir).join(name), text)?;
    }
    Ok(changed)
}

/// Take the guard's files away, and the folders made for them if nothing
/// else is in them. Trouble here is only logged: the device file is what
/// matters, and the guard does nothing without it.
fn remove_guard(wp: &Path) {
    for (dir, name, _) in WP_FILES {
        let f = wp.join(dir).join(name);
        if let Err(e) = remove_if_there(&f) {
            log::warn!("couldn't remove {}: {e}", f.display());
        }
    }
    let note = wp.join(MADE_NOTE);
    let Ok(made) = std::fs::read_to_string(&note) else { return };
    if let Err(e) = remove_if_there(&note) {
        log::warn!("couldn't remove {}: {e}", note.display());
        return;
    }
    for name in GUARD_DIRS {
        if made.lines().any(|l| l == name) {
            // Fails, and is left, if something else is in it.
            let _ = std::fs::remove_dir(guard_dir(wp, name));
        }
    }
}

/// Write the file (and the WirePlumber 0.4 guard next to it) where it
/// changed. The device file comes first: a guard that can't be written is
/// logged, and doesn't stop the devices.
pub fn write_at(path: &Path, l: &Layout) -> std::io::Result<Wrote> {
    let device = write_if_changed(path, &render(l))?;
    let mut guard = false;
    if let Some(wp) = wp_dir(path) {
        match write_guard(&wp) {
            Ok(changed) => guard = changed,
            Err(e) => log::warn!("couldn't write Lantern Audio's WirePlumber files in {}: {e}", wp.display()),
        }
    }
    if let Some(pulse) = pulse_file(path) {
        match pulse.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| write_if_changed(&pulse, &pulse_text())) {
            // (Its text only changes together with the device file's.)
            Ok(_) => {}
            Err(e) => log::warn!("couldn't write {}: {e}", pulse.display()),
        }
    }
    Ok(Wrote { device, guard })
}

/// Take the file (and the guard) away. True if there was a file.
pub fn remove_at(path: &Path) -> std::io::Result<bool> {
    let was = remove_if_there(path)?;
    if let Some(wp) = wp_dir(path) {
        remove_guard(&wp);
    }
    if let Some(pulse) = pulse_file(path)
        && let Err(e) = remove_if_there(&pulse)
    {
        log::warn!("couldn't remove {}: {e}", pulse.display());
    }
    crate::sound_room::remove(path);
    Ok(was)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        let names: Vec<String> = DEFAULT_CHANNEL_NAMES.iter().map(|s| s.to_string()).collect();
        let routes: Vec<String> = ["01111111", "11111111", "10000000", "11011100", "00010000"].iter().map(|s| s.to_string()).collect();
        Layout::from_routes(&names, &routes, Some("alsa_input.usb-Beacn_Mic-00.mono-fallback".into()), Some("alsa_output.pci-0000_00_1f.3.analog-stereo".into()))
    }

    fn count(s: &str, what: &str) -> usize {
        s.matches(what).count()
    }

    /// The surround output is only there while it's wanted, takes 7.1, and
    /// plays into one channel that's there.
    #[test]
    fn the_surround_output_is_there_only_while_its_on() {
        let mut l = layout();
        let ours = |t: &str| [surround_node(), surround_route(), crate::fx::sink(crate::fx::SURROUND)].map(|n| t.contains(&n));
        assert_eq!(ours(&render(&l)), [false; 3]);
        l.surround = Some(4);
        let t = render(&l);
        assert_eq!(ours(&t), [true; 3]);
        assert_eq!(t.matches("audio.position = [ FL FR FC LFE RL RR SL SR ]").count(), 1);
        // Never into the mic's place, or a channel that isn't there.
        for c in [0, CHANNELS.len()] {
            l.surround = Some(c);
            assert_eq!(ours(&render(&l)), [false; 3]);
        }
        l.surround = Some(4);
        l.gone = vec![false; 8];
        l.gone[4] = true;
        assert_eq!(ours(&render(&l)), [false; 3]);
    }

    #[test]
    fn a_long_device_name_is_never_cut_short() {
        let long = format!("alsa_output.usb-{}-00.analog-stereo", "Some_Very_Long_Headphone_Name_".repeat(4));
        let conf = render(&Layout::from_routes(&[], &[], None, Some(long.clone())));
        assert!(conf.contains(&format!("target.object = \"{long}\"")), "{conf}");
    }

    #[test]
    fn the_studios_second_port_is_parked_until_picked() {
        let mut l = Layout::from_routes(&[], &[], None, None);
        let conf = render(&l);
        assert!(conf.contains("node.name = \"lantern_audio.portout.out\"\n        target.object = \"lantern_audio.off\""), "{conf}");
        assert!(conf.contains("node.name = \"lantern_audio.portin.in\"\n        target.object = \"lantern_audio.nomic\""));
        l.port = PortRoutes { out_mix: Some(2), out_to: Some("alsa_output.beacn.Link__Line4__sink".into()), in_from: Some("alsa_input.beacn.Link__Line8__source".into()), in_channel: Some(3), ..PortRoutes::default() };
        let conf = render(&l);
        assert!(conf.contains("node.name = \"lantern_audio.portout.in\"\n        target.object = \"lantern_audio.mix.voicechat\""), "{conf}");
        assert!(conf.contains("target.object = \"alsa_output.beacn.Link__Line4__sink\""));
        assert!(conf.contains("node.name = \"lantern_audio.portin.out\"\n        target.object = \"lantern_audio.channel.browser\""));
        // Never the mic channel, a channel or mix that isn't there, one of
        // our own nodes, or a name that could break the file.
        for bad in [
            PortRoutes { out_mix: Some(9), in_channel: Some(0), ..l.port.clone() },
            PortRoutes { out_to: Some("lantern_audio.channel.chat".into()), in_from: Some("lantern_audio.mix.you".into()), ..l.port.clone() },
            PortRoutes { out_to: Some("x\" } ] context.exec = [ \"rm".into()), in_from: Some("".into()), in_channel: Some(8), ..l.port.clone() },
        ] {
            assert_eq!(bad.out_ends(), (no_output_node(), off_node()), "{bad:?}");
            assert_eq!(bad.in_ends(), (no_mic_node(), off_node()), "{bad:?}");
        }
    }

    #[test]
    fn a_channel_taken_away_waits_out_of_sight() {
        let mut l = layout();
        l.gone = vec![true, false, true, false, false, false, true, true];
        let t = render(&l);
        for (i, ch) in CHANNELS.iter().enumerate().skip(1) {
            let at = t.find(&format!("node.name = \"{}\"\n", channel_node(i))).expect(ch);
            let node = &t[at..at + t[at..].find("}\n").unwrap()];
            assert_eq!(node.contains("media.class = Audio/Sink\n"), !l.gone[i], "{ch}");
            assert_eq!(node.contains(SPARE_NAME), l.gone[i], "{ch}");
            // Its ways are there too, and lead nowhere.
            for m in MIXES {
                let way = &t[t.find(&format!("node.name = \"lantern_audio.route.{ch}.{m}.out\"")).expect(ch)..];
                let to = way.split("target.object = ").nth(1).unwrap().lines().next().unwrap();
                assert!(!l.gone[i] || to == format!("\"{}\"", off_node()), "{ch} {m}: {to}");
            }
        }
        assert!(t.contains("lantern_audio.route.mic.stream.in"), "the mic is always there");
        assert_eq!(count(&t, "libpipewire-module-loopback"), 8 * 5 + 4 + 1 + 2 + INPUTS);
    }

    #[test]
    fn other_inputs_play_into_channels() {
        let mut l = layout();
        assert!(render(&l).contains("node.name = \"lantern_audio.input2.in\"\n        target.object = \"lantern_audio.nomic\""));
        l.port.inputs = [Some(("alsa_input.usb-Capture_Card-00.analog-stereo".into(), 6)), Some(("lantern_audio.mic.stream".into(), 7))];
        let t = render(&l);
        assert!(t.contains("node.name = \"lantern_audio.input1.in\"\n        target.object = \"alsa_input.usb-Capture_Card-00.analog-stereo\"\n        stream.capture.sink = false"), "{t}");
        assert!(t.contains("node.name = \"lantern_audio.input1.out\"\n        target.object = \"lantern_audio.channel.extra1\""));
        assert!(t.contains("node.name = \"lantern_audio.input2.out\"\n        target.object = \"lantern_audio.off\""), "never one of our own");
    }

    #[test]
    fn every_channel_and_mix_is_a_device() {
        let t = render(&layout());
        for i in 1..CHANNELS.len() {
            assert!(t.contains(&format!("node.name = \"{}\"", channel_node(i))));
        }
        assert!(!t.contains("lantern_audio.channel.mic\""), "the mic channel is the mic itself");
        assert_eq!(count(&t, "factory.name = support.null-audio-sink"), 7 + 5 + 3 + 10, "with the extras' ten");
        assert_eq!(count(&t, "media.class = Audio/Sink\n"), 7 + 1, "the channels and the no-output stand-in are outputs");
        assert_eq!(count(&t, "media.class = Audio/Sink/Internal"), 6 + 10, "mixes and the off sink stay out of the output list");
        assert_eq!(count(&t, "media.class = Audio/Source/Internal"), 0);
        assert_eq!(count(&t, "media.class = Audio/Source/Virtual"), 1, "the no-mic stand-in");
        assert_eq!(count(&t, "media.class = Audio/Source\n"), 4, "four mixes show up as mics");
        assert!(!t.contains("lantern_audio.mic.you"), "Your mix is heard, not recorded");
        assert!(t.contains("node.description = \"Game (Lantern Audio)\""));
        // Deleting the file by hand would leave the WirePlumber files: the
        // header points to the switch instead.
        assert!(t.contains("to my sound settings\" off") && !t.contains("delete this file"));
        assert!(t.contains("node.name = \"lantern_audio.mic.stream\"\n        node.description = \"Stream mix (Lantern Audio)\""));
    }

    #[test]
    fn every_route_is_there_and_unticked_ones_go_nowhere() {
        let l = layout();
        let t = render(&l);
        // Every channel into every mix, one mic per mix but Your mix, Your
        // mix to the listening device, and the Studio's second port both ways.
        assert_eq!(count(&t, "libpipewire-module-loopback"), 8 * 5 + 4 + 1 + 2 + INPUTS);
        assert!(t.contains("node.name = \"lantern_audio.route.game.stream.in\""));
        assert!(t.contains("node.name = \"lantern_audio.route.game.stream.out\"\n        target.object = \"lantern_audio.mix.stream\""));
        assert!(t.contains("node.name = \"lantern_audio.route.mic.you.out\"\n        target.object = \"lantern_audio.off\""), "the mic isn't in Your mix by default");
        let ticks: usize = l.sends.iter().map(|s| s.iter().filter(|b| **b).count()).sum();
        // Plus the parked second port: where the mix going out and its sound
        // play (taking the mix from "off" too would send sound round); and
        // the other inputs.
        assert_eq!(count(&t, "target.object = \"lantern_audio.off\""), 8 * 5 - ticks + 2 + INPUTS);
        assert!(t.contains("target.object = \"alsa_input.usb-Beacn_Mic-00.mono-fallback\"\n        stream.capture.sink = false"));
    }

    #[test]
    fn your_mix_only_goes_to_a_real_device() {
        let mut l = layout();
        let off = "node.name = \"lantern_audio.listen.out\"\n        target.object = \"lantern_audio.off\"";
        l.listen_on = Some("lantern_audio.channel.game".into());
        assert!(render(&l).contains(off), "a Lantern channel would feed itself");
        l.listen_on = None;
        assert!(render(&l).contains(off));
        l.listen_on = Some("evil\" } ] context.exec = [ \"rm".into());
        let t = render(&l);
        assert!(!t.contains("context.exec") && t.contains(off));
    }

    #[test]
    fn no_mic_means_the_mic_routes_hear_silence() {
        let mut l = layout();
        let silent = "node.name = \"lantern_audio.route.mic.stream.in\"\n        target.object = \"lantern_audio.nomic\"";
        l.mic = None;
        assert!(render(&l).contains(silent));
        l.mic = Some("bad name with spaces".into());
        assert!(render(&l).contains(silent));
    }

    /// With no real mic (or output), WirePlumber picks the highest priority
    /// of what's left as the desktop's default. That must be a silent
    /// stand-in, never a mix mic (an app recording the default mic would
    /// get the stream) or a channel (every app's sound would go into the
    /// mixes); and any real device must still win.
    #[test]
    fn the_default_mic_and_output_fall_back_to_silence() {
        let t = render(&layout());
        let mic = "node.name = \"lantern_audio.nomic\"\n      node.description = \"No mic (Lantern Audio)\"\n      media.class = Audio/Source/Virtual\n";
        let out = "node.name = \"lantern_audio.nooutput\"\n      node.description = \"No output (Lantern Audio)\"\n      media.class = Audio/Sink\n";
        for (what, start) in [("mic", mic), ("output", out)] {
            let at = t.find(start).unwrap_or_else(|| panic!("the no-{what} stand-in is there"));
            let node = &t[at..at + t[at..].find("}").unwrap()];
            assert!(node.contains("\n      priority.session = 5\n"), "the no-{what} stand-in has a low priority: {node}");
        }
        // Only the stand-ins have a priority: the channels and mix mics have
        // none (0), so the stand-ins win over them.
        assert_eq!(count(&t, "priority.session"), 2);
        let five: u32 = STAND_IN_PRIORITY.rsplit(' ').next().unwrap().parse().unwrap();
        assert!(five > 0 && five < 100, "above nothing, below any real device");
        // Nothing of ours plays into the no-output stand-in.
        assert!(!t.contains(&format!(".out\"\n        target.object = \"{}\"", no_output_node())));
        assert!(!usable_node_name(&no_output_node()), "never a listening device");
    }

    /// WirePlumber keeps a route's volume and mute under its application.id
    /// (else under its media.name, which has the channel's name in it), so
    /// renaming a channel must not change it.
    #[test]
    fn a_rename_keeps_each_routes_saved_volume() {
        let mut l = layout();
        let before = render(&l);
        l.channel_names[4] = "Racing".into();
        let after = render(&l);
        assert_ne!(before, after);
        let ids = |t: &str| t.lines().filter(|x| x.trim_start().starts_with("application.id")).map(String::from).collect::<Vec<_>>();
        assert_eq!(ids(&before), ids(&after));
        // Both sides of every route, of the listening loopback, of the two
        // second-port loopbacks and of the other inputs'.
        assert_eq!(ids(&before).len(), 2 * (8 * 5 + 1 + 2 + INPUTS));
        assert!(after.contains("audio.position = [ FL FR ]\n        application.id = \"lantern_audio.route.game.stream.in\"\n"));
        assert!(after.contains("audio.position = [ FL FR ]\n        application.id = \"lantern_audio.route.game.stream.out\"\n"));
        assert!(after.contains("application.id = \"lantern_audio.listen.out\"\n"));
        // Each is its own node's name.
        for block in after.split("libpipewire-module-loopback").skip(1) {
            for side in block.split(".props = {").skip(1) {
                let field = |k: &str| side.lines().find_map(|x| x.trim().strip_prefix(k).map(String::from));
                if let Some(id) = field("application.id = ") {
                    assert_eq!(Some(id), field("node.name = "));
                }
            }
        }
    }

    #[test]
    fn invisible_characters_never_reach_a_description() {
        assert_eq!(quoted("Ch\u{202E}at\u{200B}"), "\"Chat\"");
    }

    /// Emoji that need a joiner or flag tags keep them in the device file,
    /// exactly as the mixer keeps the name, so the shown name matches and
    /// the "restart to show new names" note doesn't stay up for ever.
    #[test]
    fn emoji_names_reach_the_device_file_as_the_mixer_keeps_them() {
        for raw in ["\u{1F469}\u{200D}\u{1F4BB} Code", "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F} Footy"] {
            let kept = crate::sound_graph::clean_name(raw).unwrap();
            let shown = format!("{kept} (Lantern Audio)");
            assert_eq!(quoted(&shown), format!("\"{shown}\""), "{raw:?}");
        }
    }

    #[test]
    fn names_people_type_are_quoted_safely() {
        let mut l = layout();
        l.channel_names[4] = "Games \"best\" \\ }\n] context.exec = [".into();
        let t = render(&l);
        assert!(t.contains("node.description = \"Games \\\"best\\\" \\\\ } ] context.exec = [ (Lantern Audio)\""));
        // The only line that starts a context section is ours.
        assert_eq!(t.lines().filter(|l| l.starts_with("context.")).count(), 2);
        assert!(quoted(&"x".repeat(200)).len() <= 66);
    }

    #[test]
    fn plain_node_names_only() {
        assert!(usable_node_name("alsa_output.usb-Beacn_Studio_0123-00.analog-stereo"));
        assert!(usable_node_name("bluez_output.AA_BB_CC_DD_EE_FF.1"));
        assert!(!usable_node_name(""));
        assert!(!usable_node_name("a b"));
        assert!(!usable_node_name("a\"b"));
        assert!(!usable_node_name("lantern_audio.mix.you"));
    }

    #[test]
    fn writing_only_when_it_changed_and_removing() {
        let dir = std::env::temp_dir().join(format!("lantern-pwconf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("pipewire.conf.d").join(FILE_NAME);
        assert_eq!(write_at(&p, &layout()).unwrap(), Wrote { device: true, guard: false }, "no guard outside pipewire/pipewire.conf.d");
        assert_eq!(write_at(&p, &layout()).unwrap(), Wrote::default(), "same layout, no change");
        let mut l = layout();
        l.sends[0][4] = false;
        assert!(write_at(&p, &l).unwrap().device);
        assert!(!p.with_extension("conf.tmp").exists());
        assert!(remove_at(&p).unwrap());
        assert!(!remove_at(&p).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_wireplumber_04_guard_comes_and_goes_with_the_file() {
        let dir = std::env::temp_dir().join(format!("lantern-pwguard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("pipewire").join("pipewire.conf.d").join(FILE_NAME);
        assert_eq!(wp_dir(&p).unwrap(), dir.join("wireplumber"));
        let loader = dir.join("wireplumber/policy.lua.d/60-lantern-audio.lua");
        let script = dir.join("wireplumber/scripts/lantern-audio-guard.lua");
        let mic = [dir.join("wireplumber/main.lua.d/60-lantern-audio-mic.lua"), dir.join("wireplumber/wireplumber.conf.d/60-lantern-audio-mic.conf")];
        assert_eq!(write_at(&p, &layout()).unwrap(), Wrote { device: true, guard: true });
        assert_eq!(std::fs::read_to_string(&loader).unwrap(), GUARD_LOADER);
        assert_eq!(std::fs::read_to_string(&script).unwrap(), GUARD_SCRIPT);
        assert_eq!(std::fs::read_to_string(&mic[0]).unwrap(), MIC_RULE);
        assert_eq!(std::fs::read_to_string(&mic[1]).unwrap(), MIC_RULE_05);
        let pulse = dir.join("pipewire/pipewire-pulse.conf.d").join(FILE_NAME);
        assert_eq!(std::fs::read_to_string(&pulse).unwrap(), pulse_text());
        assert_eq!(write_at(&p, &layout()).unwrap(), Wrote::default(), "nothing changed");
        // A guard deleted by hand comes back, and counts as a change of
        // the guard alone (an older Lantern Audio wrote no guard).
        std::fs::remove_file(&script).unwrap();
        assert_eq!(write_at(&p, &layout()).unwrap(), Wrote { device: false, guard: true });
        assert!(script.exists());
        assert!(remove_at(&p).unwrap());
        assert!(!p.exists() && !pulse.exists() && !loader.exists() && !script.exists() && !mic.iter().any(|m| m.exists()));
        // The folders it made go too, as nothing else is in them.
        assert!(!dir.join("wireplumber").exists());
        assert!(!remove_at(&p).unwrap());
        // A device file kept anywhere else gets no guard.
        assert!(wp_dir(&dir.join("x").join(FILE_NAME)).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_the_person_made_or_filled_are_left_alone() {
        let dir = std::env::temp_dir().join(format!("lantern-pwfolders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("pipewire").join("pipewire.conf.d").join(FILE_NAME);
        let wp = dir.join("wireplumber");
        // Their own (empty) scripts folder, and their own file in main.lua.d.
        std::fs::create_dir_all(wp.join("scripts")).unwrap();
        std::fs::create_dir_all(wp.join("main.lua.d")).unwrap();
        std::fs::write(wp.join("main.lua.d").join("50-mine.lua"), "-- mine").unwrap();
        assert!(write_at(&p, &layout()).unwrap().guard);
        assert_eq!(std::fs::read_to_string(wp.join(MADE_NOTE)).unwrap(), "wireplumber.conf.d\npolicy.lua.d\n");
        // Writing again notes nothing new.
        std::fs::remove_file(wp.join("scripts").join("lantern-audio-guard.lua")).unwrap();
        assert!(write_at(&p, &layout()).unwrap().guard);
        assert_eq!(std::fs::read_to_string(wp.join(MADE_NOTE)).unwrap(), "wireplumber.conf.d\npolicy.lua.d\n");
        assert!(remove_at(&p).unwrap());
        assert!(wp.join("scripts").is_dir(), "their empty folder stays");
        assert!(!wp.join("policy.lua.d").exists() && !wp.join("wireplumber.conf.d").exists(), "the empty folder Lantern Audio made goes");
        assert!(wp.join("main.lua.d").join("50-mine.lua").exists());
        assert!(!wp.join(MADE_NOTE).exists());
        // A folder Lantern Audio made, with something of theirs in it, stays.
        assert!(write_at(&p, &layout()).unwrap().guard);
        std::fs::write(wp.join("policy.lua.d").join("70-mine.lua"), "-- mine").unwrap();
        assert!(remove_at(&p).unwrap());
        assert!(wp.join("policy.lua.d").join("70-mine.lua").exists());
        assert!(!wp.join("policy.lua.d").join("60-lantern-audio.lua").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unwritable_wireplumber_folder_still_lets_the_devices_on() {
        let dir = std::env::temp_dir().join(format!("lantern-pwlocked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("pipewire").join("pipewire.conf.d").join(FILE_NAME);
        let wp = dir.join("wireplumber");
        let on_and_off = |why: &str| {
            assert_eq!(write_at(&p, &layout()).unwrap(), Wrote { device: true, guard: false }, "{why}");
            assert!(p.exists(), "the device file is written ({why})");
            assert!(remove_at(&p).unwrap(), "and taken away again ({why})");
            assert!(!p.exists());
        };
        // Its scripts folder can't be made (a file is in the way: this
        // works even for root).
        std::fs::create_dir_all(&wp).unwrap();
        std::fs::write(wp.join("scripts"), "").unwrap();
        on_and_off("scripts can't be made");
        assert!(!wp.join("policy.lua.d").exists() && !wp.join(MADE_NOTE).exists());
        // The folder is read-only (root can write to it anyway).
        std::fs::remove_file(wp.join("scripts")).unwrap();
        let locked = |mode| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&wp, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        locked(0o555);
        if std::fs::create_dir(wp.join("probe")).is_err() {
            on_and_off("read-only folder");
        }
        locked(0o755);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_guard_only_touches_lantern_routes_and_parks_on_lantern_nodes() {
        // The loader puts the script first, and WirePlumber still starts
        // if the script is gone.
        assert!(GUARD_LOADER.contains(r#"components = { { "lantern-audio-guard.lua", type = "script/lua", optional = true } }"#));
        assert!(GUARD_SCRIPT.contains(&format!("local PREFIX = \"{PREFIX}\"")));
        assert!(GUARD_SCRIPT.contains(&format!("local SAFE_IN = \"{}\"", no_mic_node())));
        assert!(GUARD_SCRIPT.contains(&format!("local SAFE_OUT = \"{}\"", off_node())));
        // It keeps to the routes that ask for it, as the routes here do.
        assert!(render(&layout()).contains("node.dont-fallback = true"));
        assert!(GUARD_SCRIPT.contains(r#"p["node.dont-fallback"]"#));
    }

    /// Used by tests/pipewire_check.sh: writes the usual layout where
    /// LANTERN_PW_SAMPLE says, for a real (private) PipeWire to load.
    #[test]
    #[ignore]
    fn write_sample_for_pipewire() {
        // (For tests/goes_first_check.sh.)
        if let Some(dir) = std::env::var_os("LANTERN_PW_GOES_FIRST").map(PathBuf::from) {
            std::fs::write(dir.join("helper.conf"), helper_text()).unwrap();
            std::fs::write(dir.join("pulse.conf"), pulse_text()).unwrap();
        }
        let path = std::env::var_os("LANTERN_PW_SAMPLE").expect("LANTERN_PW_SAMPLE");
        let mut l = layout();
        l.mic = Some("pretend_mic".into());
        l.listen_on = Some("pretend_headphones".into());
        l.surround = Some(4);
        l.port = PortRoutes {
            out_mix: Some(1),
            out_to: Some("pretend_studio_link_out".into()),
            in_from: Some("pretend_studio_link_in".into()),
            in_channel: Some(7),
            inputs: [Some(("pretend_capture_card".into(), 6)), None],
        };
        write_at(Path::new(&path), &l).unwrap();
    }
}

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
        Self { channel_names: channel_names.to_vec(), sends, mic, listen_on }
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

/// Where an unticked route's sound goes: nowhere anyone listens.
pub fn off_node() -> String {
    format!("{PREFIX}off")
}
/// What the mic routes listen to when no Beacn mic is plugged in: silence,
/// so they never pick up some other mic by mistake.
pub fn no_mic_node() -> String {
    format!("{PREFIX}nomic")
}

/// Mixes are sinks that only Lantern Audio uses. "Internal" keeps them out of
/// the desktop's list of outputs (it only lists plain "Audio/Sink").
const MIX_CLASS: &str = "Audio/Sink/Internal";

/// A quoted string for PipeWire's config format. Control characters become
/// spaces, quotes and backslashes are escaped, and it's cut to 64 letters.
pub fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars().take(64) {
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

/// A node name from PipeWire itself (for the mic and the listening device).
/// Only plain names are used, and never one of Lantern Audio's own.
pub fn usable_node_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c))
        && !name.starts_with(PREFIX)
}

fn channel_name(l: &Layout, i: usize) -> String {
    let n = l.channel_names.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or(DEFAULT_CHANNEL_NAMES[i]);
    format!("{n} (Lantern Audio)")
}

fn null_sink(node: &str, description: &str, class: &str) -> String {
    format!(
        "  {{ factory = adapter\n    args = {{\n      factory.name = support.null-audio-sink\n      node.name = {}\n      node.description = {}\n      media.class = {class}\n      audio.position = [ FL FR ]\n      monitor.channel-volumes = true\n      node.virtual = true\n      object.linger = true\n    }}\n  }}\n",
        quoted(node),
        quoted(description)
    )
}

/// A loopback: `from` (a sink's sound, or a mic) into `to`.
///
/// Lantern Audio moves these while it runs (ticking a route, picking a
/// listening device), so they must not be "dont-reconnect": WirePlumber
/// won't move those, and removes them when their device goes away.
/// "dont-fallback" (WirePlumber 0.5 and later) keeps one from falling back
/// to the default device when its own goes away, which could otherwise
/// feed Your mix into a Lantern channel or pick up another mic. Older
/// WirePlumber ignores it, and the app puts things right while it runs.
fn loopback(name: &str, description: &str, from: &str, from_is_sink: bool, to: &str) -> String {
    format!(
        "  {{ name = libpipewire-module-loopback\n    args = {{\n      node.description = {}\n      capture.props = {{\n        node.name = {}\n        target.object = {}\n        stream.capture.sink = {from_is_sink}\n        node.passive = true\n        node.dont-fallback = true\n        audio.position = [ FL FR ]\n      }}\n      playback.props = {{\n        node.name = {}\n        target.object = {}\n        node.dont-fallback = true\n        audio.position = [ FL FR ]\n      }}\n    }}\n  }}\n",
        quoted(description),
        quoted(&format!("{name}.in")),
        quoted(from),
        quoted(&format!("{name}.out")),
        quoted(to),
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
    for i in 1..CHANNELS.len() {
        objects += &null_sink(&channel_node(i), &channel_name(l, i), "Audio/Sink");
    }
    for (m, name) in MIX_NAMES.iter().enumerate() {
        objects += &null_sink(&mix_node(m), &format!("{name} (Lantern Audio mix)"), MIX_CLASS);
    }
    objects += &null_sink(&off_node(), "Unticked routes (Lantern Audio)", MIX_CLASS);
    objects += &null_sink(&no_mic_node(), "No mic (Lantern Audio)", "Audio/Source/Internal");
    // Every channel has a route into every mix, so ticking one on the
    // Routing page only moves its sound (no restart). Unticked ones go to
    // the "off" sink, which nothing listens to.
    let mut modules = String::new();
    for (m, mix_name) in MIX_NAMES.iter().enumerate() {
        for (i, ch) in CHANNELS.iter().enumerate() {
            let on = l.sends.get(m).and_then(|s| s.get(i)).copied().unwrap_or(false);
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
    // Your mix to the listening device (or nowhere until there is one; the
    // app moves it while it runs).
    let dev = listen.map(String::from).unwrap_or_else(off_node);
    modules += &loopback(&format!("{PREFIX}listen"), "Your mix to your listening device (Lantern Audio)", &mix_node(0), true, &dev);
    format!(
        "# Written by Lantern Audio. It makes Lantern Audio's channels and mixes\n\
         # show up as sound devices. To take them away, turn \"Sound devices\" off in\n\
         # Lantern Audio's Settings, or delete this file and log out and back in.\n\
         # Changes made here by hand are replaced the next time Lantern Audio saves.\n\
         context.objects = [\n{objects}]\n\
         context.modules = [\n{modules}]\n"
    )
}

/// `~/.config/pipewire/pipewire.conf.d/50-lantern-audio.conf`.
pub fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("pipewire").join("pipewire.conf.d").join(FILE_NAME))
}

/// Write the file if it changed. True when it changed (PipeWire then needs
/// a restart to pick it up).
pub fn write_at(path: &Path, l: &Layout) -> std::io::Result<bool> {
    let text = render(l);
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = path.with_extension("conf.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(true)
}

/// Take the file away. True if there was one.
pub fn remove_at(path: &Path) -> std::io::Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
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

    #[test]
    fn every_channel_and_mix_is_a_device() {
        let t = render(&layout());
        for i in 1..CHANNELS.len() {
            assert!(t.contains(&format!("node.name = \"{}\"", channel_node(i))));
        }
        assert!(!t.contains("lantern_audio.channel.mic\""), "the mic channel is the mic itself");
        assert_eq!(count(&t, "factory.name = support.null-audio-sink"), 7 + 5 + 2);
        assert_eq!(count(&t, "media.class = Audio/Sink\n"), 7, "only the channels are outputs");
        assert_eq!(count(&t, "media.class = Audio/Sink/Internal"), 6, "mixes and the off sink stay out of the output list");
        assert_eq!(count(&t, "media.class = Audio/Source/Internal"), 1, "the no-mic stand-in isn't a mic anyone can pick");
        assert_eq!(count(&t, "media.class = Audio/Source\n"), 4, "four mixes show up as mics");
        assert!(!t.contains("lantern_audio.mic.you"), "Your mix is heard, not recorded");
        assert!(t.contains("node.description = \"Game (Lantern Audio)\""));
        assert!(t.contains("node.name = \"lantern_audio.mic.stream\"\n        node.description = \"Stream mix (Lantern Audio)\""));
    }

    #[test]
    fn every_route_is_there_and_unticked_ones_go_nowhere() {
        let l = layout();
        let t = render(&l);
        // Every channel into every mix, one mic per mix but Your mix, and Your mix to the listening device.
        assert_eq!(count(&t, "libpipewire-module-loopback"), 8 * 5 + 4 + 1);
        assert!(t.contains("node.name = \"lantern_audio.route.game.stream.in\""));
        assert!(t.contains("node.name = \"lantern_audio.route.game.stream.out\"\n        target.object = \"lantern_audio.mix.stream\""));
        assert!(t.contains("node.name = \"lantern_audio.route.mic.you.out\"\n        target.object = \"lantern_audio.off\""), "the mic isn't in Your mix by default");
        let ticks: usize = l.sends.iter().map(|s| s.iter().filter(|b| **b).count()).sum();
        assert_eq!(count(&t, "target.object = \"lantern_audio.off\""), 8 * 5 - ticks);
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
        assert!(write_at(&p, &layout()).unwrap());
        assert!(!write_at(&p, &layout()).unwrap(), "same layout, no change");
        let mut l = layout();
        l.sends[0][4] = false;
        assert!(write_at(&p, &l).unwrap());
        assert!(!p.with_extension("conf.tmp").exists());
        assert!(remove_at(&p).unwrap());
        assert!(!remove_at(&p).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Used by tests/pipewire_check.sh: writes the usual layout where
    /// LANTERN_PW_SAMPLE says, for a real (private) PipeWire to load.
    #[test]
    #[ignore]
    fn write_sample_for_pipewire() {
        let path = std::env::var_os("LANTERN_PW_SAMPLE").expect("LANTERN_PW_SAMPLE");
        let mut l = layout();
        l.mic = Some("pretend_mic".into());
        l.listen_on = Some("pretend_headphones".into());
        write_at(Path::new(&path), &l).unwrap();
    }
}

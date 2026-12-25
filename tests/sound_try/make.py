#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
"""Make a small program from Lantern Audio's own sound code, without the
window (so without Qt), for try.sh. Usage: make.py <new folder>"""
import subprocess
import sys
from pathlib import Path

src = Path(__file__).resolve().parents[2] / "src"
out = Path(sys.argv[1])
(out / "src").mkdir(parents=True)
hub = (src / "sound_hub.rs").read_text()


def part(first, last):
    """From the line starting with `first` through the next one that is `last`."""
    at = hub.index("\n" + first) + 1
    return hub[at : hub.index("\n" + last + "\n", at) + len(last) + 2]


for f in ["sound_graph.rs", "sound_room.rs", "pw_config.rs"]:
    (out / "src" / f).write_text((src / f).read_text())
(out / "src/app_settings.rs").write_text(
    """// Names aren't cleaned here: the try uses Lantern's own.
pub fn drop_invisible(s: &str) -> String { s.to_string() }
pub fn settings_path() -> Option<std::path::PathBuf> { None }
"""
)
(out / "src/main.rs").write_text(
    """#![allow(dead_code, unused_imports)]
mod app_settings;
mod pw_config;
mod sound_graph;
mod sound_room;
use sound_graph::{self as sg, Change, Graph, Mixer, Tools};
use std::sync::mpsc;
use std::time::{Duration, Instant};

"""
    + part("/// What the background thread is asked to do.", "}")
    + part("/// What the background thread tells the window.", "}")
    + "".join(l + "\n" for l in hub.splitlines() if l.startswith(("const SETTLE", "const RESTART_FAILED", "const NO_ROOM")))
    + part("fn selftest()", "}")
    + part("/// How long PipeWire may stay", "impl Rescue {")
    + part("impl Rescue {", "}").removeprefix("impl Rescue {\n")
    + part("/// The background thread: runs the tools", "}")
    + """
struct Say;
impl log::Log for Say {
    fn enabled(&self, m: &log::Metadata) -> bool { m.level() <= log::Level::Warn }
    fn log(&self, r: &log::Record) { if self.enabled(r.metadata()) { println!("  log: {}", r.args()) } }
    fn flush(&self) {}
}

fn main() {
    log::set_logger(&Say).unwrap();
    log::set_max_level(log::LevelFilter::Warn);
    let what = std::env::args().nth(1).unwrap_or_default();
    let secs = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(30);
    let file = pw_config::config_path().unwrap();
    let mut real = sg::Real;
    match what.as_str() {
        // As the switch in Settings does.
        "check" | "add" => {
            let room = sound_room::make(&file);
            println!("room: {room}");
            if what == "add" && room {
                let g = sg::parse(&real.dump().unwrap());
                let mic = g.beacn_mic().map(|n| n.name.clone());
                pw_config::write_at(&file, &Mixer::default().layout(mic, sg::listening_device(&g, None))).unwrap();
                real.restart().unwrap();
                std::thread::sleep(Duration::from_secs(8));
                println!("channels there: {}", sg::parse(&real.dump().unwrap()).has_lantern());
            }
        }
        // As the open window does.
        "watch" | "restart" => {
            let (jobs, rx) = mpsc::channel();
            let (tx, reports) = mpsc::channel();
            std::thread::spawn(move || worker(Box::new(sg::Real), rx, move |r| drop(tx.send(r))));
            if what == "restart" {
                jobs.send(Job::Restart).unwrap();
            }
            let (start, mut last) = (Instant::now(), String::new());
            while start.elapsed() < Duration::from_secs(secs) {
                let Ok(r) = reports.recv_timeout(Duration::from_secs(1)) else { continue };
                let mut now = match &r.graph {
                    None => "no answer from the sound system".to_string(),
                    Some(g) if g.has_lantern() => "sound with the channels".into(),
                    Some(_) => "sound without the channels".into(),
                };
                if r.undone { now += ", LANTERN TOOK THEM AWAY" }
                if let Some(p) = r.problem { now += &format!(", says: {p}") }
                if now != last { println!("{:6.1} s: {now}", start.elapsed().as_secs_f32()) }
                last = now;
            }
        }
        _ => panic!("check, add, watch or restart"),
    }
}
"""
)
(out / "Cargo.toml").write_text(
    '[package]\nname = "sound-try"\nversion = "0.0.0"\nedition = "2024"\n\n'
    '[dependencies]\nlog = "0.4"\nserde_json = "1"\n\n[workspace]\n'
)
subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=out, check=True)
print(out / "target/release/sound-try")

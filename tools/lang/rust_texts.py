#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
"""Collect the texts in the Rust code that reach the window (src/lang.rs
translates them on their way), as a file Qt's lupdate can read. Texts with a
{} in them hold something only a run knows, so they stay in English for now.

    tools/lang/rust_texts.py <file to write>
"""
import json
import re
import sys
from pathlib import Path

from mark_text import ROOT, is_text

# Files whose texts people read in the window. The rest speak to a terminal,
# a log or a test.
FILES = """src/app_instance.rs src/autostart.rs src/beacn_model.rs src/before_update.rs src/device_api.rs src/device_hub.rs
src/device_names.rs src/ear_test_hub.rs src/ear_tuning.rs src/eq_presets.rs src/start_points.rs src/firmware_backup.rs src/firmware_hub.rs
src/firmware_restore.rs src/firmware_switch.rs src/firmware_update.rs src/fw_update.rs src/hub.rs src/link_hub.rs src/link_files.rs
src/link_live.rs src/link_net.rs src/link_router.rs src/mic_test_hub.rs src/profiles.rs src/schema.rs src/second_port.rs
src/shortcut_keys.rs src/sound_graph.rs src/sound_hub.rs src/usb_access.rs src/usb_backend.rs""".split()
STRING = re.compile(r'r(#*)".*?"\1|"((?:\\.|[^"\\])*)"|\'(?:\\.|[^\'\\])\'|//[^\n]*', re.S)
LOGS = re.compile(r"(?:log::\w+!|e?println!|panic!|assert\w*!|expect|unreachable!|bail!|anyhow!)\s*\((?:[^()\"]|\([^()]*\))*$")


def texts(source: str):
    source = re.split(r"\n#\[cfg\(test\)\]\n(?:pub(?:\(crate\))? )?mod ", source)[0]
    for m in STRING.finditer(source):
        if m[2] is None:
            continue
        # A line that carries on after a backslash.
        s = re.sub(r"\\\n\s*", "", m[2])
        s = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda u: chr(int(u[1], 16)), s)
        s = s.replace('\\"', '"').replace("\\'", "'")
        if "{" in s or "\\" in s or "\n" in s or not (is_text(s) or s == "None") or LOGS.search(source[max(0, m.start() - 200) : m.start()]):
            continue
        yield s


def main():
    seen = []
    for f in FILES:
        for s in texts((ROOT / f).read_text()):
            if s not in seen:
                seen.append(s)
    out = "// Made by tools/lang/rust_texts.py. Not part of the app.\n"
    out += "".join(f'qsTranslate("Lantern", {json.dumps(s, ensure_ascii=False)})\n' for s in seen)
    Path(sys.argv[1]).write_text(out)
    print(f"{len(seen)} texts from the Rust code")


if __name__ == "__main__":
    main()

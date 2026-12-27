#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
# Runs the app in a made-up language, where every word that can be translated
# is in brackets and a third longer. Lists words that aren't (still English)
# and words that no longer fit. Needs xvfb and lupdate/lrelease.
#   tools/lang/check.sh <lantern-audio program> [folder for screenshots]
set -eu
here=$(cd "$(dirname "$0")/../.." && pwd)
app=$(realpath "$1"); shots=${2:-}
qt=${QT_BIN:-/usr/lib/qt6/bin}
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
cd "$here"
python3 tools/lang/rust_texts.py "$work/rust_texts.js" > /dev/null
"$qt/lupdate" -silent -locations none $(ls qml/*.qml qml/style/*.qml qml/easy/*.qml | grep -v SelfTest) "$work/rust_texts.js" -source-language en -target-language de -ts "$work/pretend.ts"
python3 - "$work/pretend.ts" <<'P'
import sys, xml.etree.ElementTree as E
t = E.parse(sys.argv[1])
for m in t.iter("message"):
    s = m.find("source").text or ""
    tr = m.find("translation")
    tr.attrib.pop("type", None)
    core = s.strip()
    pad = "~" * (len(core) // 3)
    tr.text = s.replace(core, "\u27e6" + core + pad + "\u27e7", 1) if core else s
t.write(sys.argv[1], encoding="utf-8", xml_declaration=True)
P
"$qt/lrelease" -silent "$work/pretend.ts" -qm "$work/pretend.qm"
LANTERN_LANG_FILE="$work/pretend.qm" xvfb-run -a -s "-screen 0 1600x1000x24" "$app" selftest $shots 2>/dev/null | grep -E '^LANG|FAIL|PASSED'

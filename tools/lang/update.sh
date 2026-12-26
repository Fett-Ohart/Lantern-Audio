#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
# Bring the translation files up to date with the app's words, and make the
# files the app loads. Needs Qt's lupdate and lrelease (Ubuntu:
# qt6-l10n-tools) and Python 3.
#   tools/lang/update.sh          every language in lang/
#   tools/lang/update.sh de       also start German
set -eu
here=$(cd "$(dirname "$0")/../.." && pwd)
qt=${QT_BIN:-/usr/lib/qt6/bin}
cd "$here"
# New words in the window get their mark first.
python3 tools/lang/mark_text.py
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
python3 tools/lang/rust_texts.py "$work/rust_texts.js"
mkdir -p lang assets/lang
[ $# = 0 ] || [ -f "lang/$1.ts" ] || new="lang/$1.ts"
for ts in lang/*.ts ${new:-}; do
    [ "$ts" = 'lang/*.ts' ] && continue
    code=$(basename "$ts" .ts)
    "$qt/lupdate" -silent -no-obsolete -locations none $(ls qml/*.qml qml/style/*.qml qml/easy/*.qml | grep -v SelfTest) "$work/rust_texts.js" -source-language en -target-language "$code" -ts "$ts"
    [ "$code" = en ] && continue
    "$qt/lrelease" -silent "$ts" -qm "assets/lang/$code.qm"
    echo "$code: $(grep -c '<translation type="unfinished"' "$ts" || true) of $(grep -c '<message' "$ts") left to translate"
done

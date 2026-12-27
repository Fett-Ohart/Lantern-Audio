#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
"""Mark the window's words for translation.

    tools/lang/mark_text.py            mark new words in qml/ with qsTr()
    tools/lang/mark_text.py --check    only list words not marked yet (exit 1)

Safe to run again and again: words already marked are left alone. It marks
text people read and leaves names, ids, keys and comparisons as they are. A
line with "// not text" at its end is always left alone.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# RemoteBridge.qml answers other programs, not people.
SKIP = {"SelfTest.qml", "EasyChecks.qml", "Look.qml", "IconPaths.qml", "RemoteBridge.qml"}
# What comes right before or after a word that is a name, not text.
BEFORE = re.compile(
    r"""(?:[=!]==?\s*|\bcase\s+|\bimport\s+|\b(?:indexOf|startsWith|endsWith|includes|find|findIn|replace|split|join|warn|info|log|test|invokeMethod|act|join)\(\s*(?:[\w.]+\s*,\s*)?
        |\b(?:objectName|source|key|onKey|name|icon|group|family|kind|code|prefix|which|place|id|URL|url|font|format|shot)\s*:\s*|[\w\])]\[\s*|qsTr\(\s*|qsTranslate\((?:"[^"]*",\s*)?)$""",
    re.X,
)
AFTER = re.compile(r"""^\s*(?::(?!:)|[=!]==?|\)\s*[=!]==)""")
HELP_NAME = re.compile(r'Accessible\.name\s*:\s*$')


def is_text(s: str) -> bool:
    """Words for a person: a sentence, or a label starting with a capital."""
    plain = re.sub(r"\\u\{?[0-9a-fA-F]+\}?|\\.", "", s)
    if not re.search(r"[A-Za-z]{2}", plain) or re.match(r"^(#|https?:|qrc:|[\w-]+[/_][\w/-]+$)", plain):
        return False
    # Capitals only, or a date's shape ("MMM d, ").
    if re.fullmatch(r"[A-Z0-9_+.-]+", plain) or re.fullmatch(r"[MdyhHsap ,.:]+", plain):
        return False
    if " " in plain.strip() or plain != plain.strip():
        # Not code or a list of numbers.
        return bool(re.search(r"[A-Za-z]{2,}", plain)) and not re.match(r"^[a-z]+(\.[a-z]+)+", plain)
    return bool(re.match(r"^[A-Z][a-z]+[.,:!?…]*$|^[A-Z][a-z]+(-[a-z]+)+$|^[A-Z]\w+…$", plain))


def pieces(text: str):
    """(start, end, literal) of every double-quoted string outside comments."""
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            i = text.find("\n", i)
            if i < 0:
                return
        elif text.startswith("/*", i):
            i = text.find("*/", i) + 2
        elif c == "/" and re.search(r"[(,=:\[!&|?{};]\s*$", text[max(0, i - 20):i]) and (m := re.match(r"/(?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\\\n\[])+/", text[i:])):
            i += m.end()  # a regular expression
        elif c == "'":
            i = re.compile(r"'(?:\\.|[^'\\\n])*'").match(text, i).end()
        elif c == '"':
            e = re.compile(r'"(?:\\.|[^"\\\n])*"').match(text, i).end()
            yield i, e, text[i + 1 : e - 1]
            i = e
        else:
            i += 1


def marked(text: str):
    out, last, found = [], 0, []
    for a, b, s in pieces(text):
        if a < last or not is_text(s):
            continue
        start = text.rfind("\n", 0, a) + 1
        end = text.find("\n", b)
        line = text[start : end if end >= 0 else len(text)]
        before = text[max(start, a - 80) : a]
        if "ListElement" in line or line.rstrip().endswith("// not text"):
            continue
        # "name:" is an id, but a reader's "Accessible.name:" is text.
        if BEFORE.search(before) and not HELP_NAME.search(before):
            continue
        # "x: ..." is a key, unless it's the middle of "a ? b : c".
        after = text[b : b + 12]
        if AFTER.match(after) and not (re.match(r"^\s*:", after) and "?" in text[max(0, a - 400) : a].split("{")[-1]):
            continue
        out += [text[last:a], "qsTr(", text[a:b], ")"]
        last = b
        found.append((text.count("\n", 0, a) + 1, s))
    out.append(text[last:])
    return "".join(out), found


def main():
    check = "--check" in sys.argv
    left = 0
    for f in sorted((ROOT / "qml").rglob("*.qml")):
        if f.name in SKIP:
            continue
        text = f.read_text()
        new, found = marked(text)
        left += len(found)
        for line, s in found if check or "-v" in sys.argv else []:
            print(f"{f.relative_to(ROOT)}:{line}: {s}")
        if new != text and not check:
            f.write_text(new)
    print(f"{left} {'not marked yet' if check else 'marked'}")
    return 1 if check and left else 0


if __name__ == "__main__":
    sys.exit(main())

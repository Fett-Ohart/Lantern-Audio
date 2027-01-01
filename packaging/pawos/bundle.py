#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Puts Lantern Audio for PawOS and the parts of Qt it uses into one folder.

bundle.py <lantern-audio.exe> <Qt's mingw_64 folder> <new folder>
"""
import pathlib
import shutil
import subprocess
import sys

exe, qt, out = map(pathlib.Path, sys.argv[1:4])
if out.exists():
    sys.exit(f"{out} is there already")

# What the pages import (qml/*.qml), and what those import themselves.
QML = [
    "QtQml", "QtQuick/Window", "QtQuick/Controls", "QtQuick/Templates", "QtQuick/Layouts",
    "QtQuick/Effects", "QtQuick/Shapes", "Qt/labs/platform",
]
SKIP = {"designer", "FluentWinUI3", "Fusion", "Imagine", "Material", "Universal", "Windows", "XmlListModel", "WorkerScript"}
PLUGINS = [
    "platforms/qwindows.dll", "imageformats/qsvg.dll", "imageformats/qjpeg.dll", "iconengines/qsvgicon.dll",
    "tls/qschannelbackend.dll", "styles",
]


def needs(f):
    """The libraries a program names."""
    text = subprocess.run(["x86_64-w64-mingw32-objdump", "-p", f], capture_output=True, text=True, check=True).stdout
    return [l.split(":", 1)[1].strip() for l in text.splitlines() if "DLL Name:" in l]


out.mkdir(parents=True)
shutil.copy2(exe, out / "lantern-audio.exe")
for d in QML:
    shutil.copytree(qt / "qml" / d, out / "qml" / d, ignore=lambda _, names: [n for n in names if n in SKIP or n.endswith((".qmltypes", ".a", ".debug"))], dirs_exist_ok=True)
for f in (qt / "qml/QtQuick").iterdir():
    if f.is_file() and f.suffix != ".qmltypes":
        shutil.copy2(f, out / "qml/QtQuick" / f.name)
for p in PLUGINS:
    if (qt / "plugins" / p).is_dir():
        shutil.copytree(qt / "plugins" / p, out / "plugins" / p)
    else:
        (out / "plugins" / p).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(qt / "plugins" / p, out / "plugins" / p)
(out / "qt.conf").write_text("[Paths]\nPrefix = .\nPlugins = plugins\nQmlImports = qml\n")

# Every library any of those needs, as long as Qt brings it. The rest is the system's.
todo = [*out.rglob("*.dll"), *out.rglob("*.exe")]
seen = set()
while todo:
    for name in needs(todo.pop()):
        if name.lower() in seen:
            continue
        seen.add(name.lower())
        src = qt / "bin" / name
        if src.exists():
            shutil.copy2(src, out / name)
            todo.append(out / name)

# The compiler's own libraries: the ones it built the program with, not the
# older ones Qt brings.
for f in out.glob("lib*.dll"):
    own = subprocess.run(["x86_64-w64-mingw32-g++-posix", f"-print-file-name={f.name}"], capture_output=True, text=True, check=True).stdout.strip()
    if "/" in own:
        shutil.copy2(own, f)

# Names for debugging are half of some of these files.
for f in [out / "lantern-audio.exe", *out.glob("lib*.dll")]:
    subprocess.run(["x86_64-w64-mingw32-strip", f], check=True)

here = pathlib.Path(__file__).resolve().parents[1] / "licenses"
subprocess.run(["sh", here / "install.sh", out / "legal"], check=True)
# (Qt's libraries, and the compiler's own beside them.)
shutil.copy2(here / "LGPL-3.0.txt", out / "legal/licenses/Qt-LGPL-3.0.txt")
commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=here, capture_output=True, text=True).stdout.strip()
(out / "legal/SOURCE.txt").write_text(f"""Lantern Audio is free software under the GNU General Public License, version 3 or later (LICENSE).

Its source code, and how this program was made from it (packaging/pawos):
https://github.com/Fett-Ohart/Lantern-Audio/tree/{commit or "main"}

Qt 6.8.3 is used unchanged, under the LGPL 3 (licenses/Qt-LGPL-3.0.txt), as separate files you may replace:
https://download.qt.io/archive/qt/6.8/6.8.3/
""".replace("\n", "\r\n"), newline="")
print(f"{sum(f.stat().st_size for f in out.rglob('*') if f.is_file()) / 1e6:.0f} MB in {out}")

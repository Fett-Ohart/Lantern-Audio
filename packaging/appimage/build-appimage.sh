#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Build Lantern Audio as an AppImage: one file that runs on SteamOS and most
# other desktops, with Qt bundled inside, so it doesn't depend on the
# system's Qt version. It uses linuxdeploy and its Qt plugin, which this
# script does NOT download: get them yourself from the linuxdeploy project
# and pass their paths, so you decide which versions you trust.
#
#   LINUXDEPLOY=/path/linuxdeploy-x86_64.AppImage \
#   LINUXDEPLOY_PLUGIN_QT=/path/linuxdeploy-plugin-qt-x86_64.AppImage \
#   sh packaging/appimage/build-appimage.sh [output folder]
#
# glibc is not bundled (AppImages never do), so build on the oldest system
# you want to support: built on Ubuntu 24.04 it needs glibc 2.39 or newer
# (SteamOS 3.6+, Linux Mint 22+, Ubuntu 24.04+, Fedora 40+).
#
# Checked Dec 16 2026 with the linuxdeploy and linuxdeploy-plugin-qt
# "continuous" releases: the AppImage passed the full self-test on X11
# with only its bundled Qt.
set -eu
here=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-$here/target/packages}
target=${CARGO_TARGET_DIR:-$here/target}
: "${LINUXDEPLOY:?Set LINUXDEPLOY to the linuxdeploy AppImage}"
: "${LINUXDEPLOY_PLUGIN_QT:?Set LINUXDEPLOY_PLUGIN_QT to the linuxdeploy Qt plugin AppImage}"
id=io.github.fett_ohart.LanternAudio
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -n 1)

cargo build --release --locked -p lantern-audio --manifest-path "$here/Cargo.toml"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/AppDir
install -Dm755 "$target/release/lantern-audio" "$app/usr/bin/lantern-audio"
install -Dm644 "$here/packaging/linux/$id.desktop" "$app/usr/share/applications/$id.desktop"
install -Dm644 "$here/packaging/linux/$id.metainfo.xml" "$app/usr/share/metainfo/$id.appdata.xml"
install -Dm644 "$here/assets/lantern-256.png" "$app/usr/share/icons/hicolor/256x256/apps/$id.png"
# The rule ships inside too, for reference; the app's allow button writes
# its own copy, since an AppImage can't install system files.
install -Dm644 "$here/packaging/udev/70-lantern-audio-beacn.rules" "$app/usr/share/lantern-audio/70-lantern-audio-beacn.rules"
install -Dm644 "$here/THIRD_PARTY_NOTICES.md" "$app/usr/share/doc/lantern-audio/THIRD_PARTY_NOTICES.md"
install -Dm644 "$here/LICENSE" "$app/usr/share/doc/lantern-audio/LICENSE"

# The plugin bundles the Qt libraries, the QML modules the window imports
# (found by reading qml/), and the X11 and Wayland platform plugins.
export QML_SOURCES_PATHS="$here/qml"
export EXTRA_PLATFORM_PLUGINS="libqwayland-egl.so;libqwayland-generic.so"
export LDAI_OUTPUT="$out/Lantern_Audio-$version-x86_64.AppImage"
mkdir -p "$out"
plugindir=$work/plugins
mkdir -p "$plugindir"
ln -s "$LINUXDEPLOY_PLUGIN_QT" "$plugindir/linuxdeploy-plugin-qt"
APPIMAGE_EXTRACT_AND_RUN=1 PATH="$plugindir:$PATH" "$LINUXDEPLOY" --appdir "$app" \
    --desktop-file "$app/usr/share/applications/$id.desktop" \
    --icon-file "$app/usr/share/icons/hicolor/256x256/apps/$id.png" \
    --plugin qt --output appimage
echo "Built $LDAI_OUTPUT"

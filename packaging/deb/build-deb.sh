#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Build a .deb for Debian, Ubuntu, Linux Mint and friends, using only the
# system's own tools (cargo, dpkg-deb, dpkg-shlibdeps). The package uses the
# system's Qt 6 (6.4 or newer) and PipeWire, and installs the udev rule, so
# Beacn gear works without the in-app allow button.
#
#   sh packaging/deb/build-deb.sh [output folder]
#
# Built on Ubuntu 24.04 it suits Ubuntu 24.04, Linux Mint 22 and newer,
# and Debian 13. Build it on the oldest system you want to support.
set -eu
here=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-$here/target/packages}
target=${CARGO_TARGET_DIR:-$here/target}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -n 1)
arch=$(dpkg --print-architecture)
id=io.github.fett_ohart.LanternAudio

# Without PipeWire's development files the build still works but leaves
# the meters and Lantern Link sound out, so a package would ship without them.
pkg-config --exists libpipewire-0.3 || { echo "build: install libpipewire-0.3-dev first (meters and Lantern Link sound need it)" >&2; exit 1; }
# Without VA-API's the app would never use a graphics card to pack video.
pkg-config --exists 'libva >= 1.20' || { echo "build: install libva-dev first (2.20 or newer)" >&2; exit 1; }
cargo build --release --locked -p lantern-audio --manifest-path "$here/Cargo.toml"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/lantern-audio
install -Dm755 "$target/release/lantern-audio" "$root/usr/bin/lantern-audio"
strip --strip-unneeded "$root/usr/bin/lantern-audio" 2>/dev/null || true
install -Dm644 "$here/packaging/linux/$id.desktop" "$root/usr/share/applications/$id.desktop"
install -Dm644 "$here/packaging/linux/$id.metainfo.xml" "$root/usr/share/metainfo/$id.metainfo.xml"
for s in 32 64 256; do
    install -Dm644 "$here/assets/lantern-$s.png" "$root/usr/share/icons/hicolor/${s}x$s/apps/$id.png"
done
install -Dm644 "$here/assets/lantern.svg" "$root/usr/share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 "$here/packaging/udev/70-lantern-audio-beacn.rules" "$root/usr/lib/udev/rules.d/70-lantern-audio-beacn.rules"
# Our license, the notices and every license text of what's copied in.
sh "$here/packaging/licenses/install.sh" "$root/usr/share/doc/lantern-audio"
cat > "$root/usr/share/doc/lantern-audio/copyright" <<COPY
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Lantern Audio
Source: https://github.com/Fett-Ohart/Lantern-Audio

Files: *
Copyright: 2026 Lantern Audio contributors (see AUTHORS)
License: GPL-3.0-or-later
 See /usr/share/common-licenses/GPL-3. Libraries copied into the program
 keep their own licenses; see THIRD_PARTY_NOTICES.md, with their license
 texts in the licenses folder next to it.
COPY

# Libraries the program links to, worked out by the system's own tool.
mkdir -p "$work/debian"
printf 'Source: lantern-audio\n' > "$work/debian/control"
if ! deps=$(cd "$work" && dpkg-shlibdeps -O -e"$root/usr/bin/lantern-audio"); then
    echo "build-deb: dpkg-shlibdeps couldn't work out the libraries the program needs (see above)." >&2
    exit 1
fi
shlibs=$(printf '%s\n' "$deps" | sed -n 's/^shlibs:Depends=//p')
if [ -z "$shlibs" ]; then
    echo "build-deb: dpkg-shlibdeps found no libraries for the program, so the package would install without them." >&2
    exit 1
fi
# QML modules the window uses, which the linker can't see.
qml="qml6-module-qtqml, qml6-module-qtqml-models, qml6-module-qtquick, qml6-module-qtquick-controls, qml6-module-qtquick-templates, qml6-module-qtquick-window, qml6-module-qtqml-workerscript, qml6-module-qt-labs-platform, qt6-qpa-plugins"

mkdir -p "$root/DEBIAN"
size=$(du -sk "$root/usr" | cut -f1)
cat > "$root/DEBIAN/control" <<CTRL
Package: lantern-audio
Version: $version
Architecture: $arch
Maintainer: Joshua C <107557387+Fett-Ohart@users.noreply.github.com>
Installed-Size: $size
Depends: $shlibs, $qml, curl
Recommends: pipewire, pipewire-bin, wireplumber, qt6-wayland, xdg-desktop-portal, pkexec | policykit-1
Suggests: libva-drm2
Section: sound
Priority: optional
Homepage: https://github.com/Fett-Ohart/Lantern-Audio
Description: Unofficial Linux app for Beacn audio gear
 Lantern Audio is a free, unofficial native Linux app for Beacn Mic,
 Studio, Mix and Mix Create: a mixer with your mix and a stream mix, mic
 and headphone settings, lighting, profiles, and Lantern Link for sending
 sound, video and files between your own PCs. It is not made by or affiliated with Beacn.
CTRL
cat > "$root/DEBIAN/postinst" <<'POST'
#!/bin/sh
set -e
if [ "$1" = configure ] && command -v udevadm >/dev/null 2>&1; then
    udevadm control --reload-rules || true
    udevadm trigger --subsystem-match=usb --attr-match=idVendor=33ae || true
fi
POST
cat > "$root/DEBIAN/postrm" <<'POST'
#!/bin/sh
set -e
if [ "$1" = remove ] && command -v udevadm >/dev/null 2>&1; then
    udevadm control --reload-rules || true
fi
POST
# Only when it's really removed, not for an update: everyone's sound goes
# back to how it was first, while the program that knows how is still here.
cat > "$root/DEBIAN/prerm" <<'POST'
#!/bin/sh
set -e
if [ "$1" = remove ] && [ -x /usr/bin/lantern-audio ]; then
    /usr/bin/lantern-audio put-back everyone || true
fi
POST
# Its updates come through the computer's own Update Manager.
sh "$here/packaging/apt/apt-source.sh" add >> "$root/DEBIAN/postinst"
sh "$here/packaging/apt/apt-source.sh" remove >> "$root/DEBIAN/postrm"
chmod 755 "$root/DEBIAN/postinst" "$root/DEBIAN/postrm" "$root/DEBIAN/prerm"

# So dpkg can tell whether an installed file was damaged.
(cd "$root" && find . -type f -not -path './DEBIAN/*' -printf '%P\0' | sort -z | xargs -0 md5sum > DEBIAN/md5sums)

mkdir -p "$out"
dpkg-deb --root-owner-group --build "$root" "$out/lantern-audio_${version}_$arch.deb"
echo "Built $out/lantern-audio_${version}_$arch.deb"

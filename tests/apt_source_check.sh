#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
#
# Lantern's own package source from start to finish: a throwaway key, a
# signed source on this computer, and small stand-in packages with the same
# install scripts as the real ones. The first install adds the source, apt
# finds the next version in it, a changed package is refused, deleting the
# source sticks, and removing the last program takes the source away.
# Installs packages, so it needs root and only runs in a container
# (LANTERN_THROWAWAY=1 says that this is one).
set -eu
[ "$(id -u)" = 0 ] && [ "${LANTERN_THROWAWAY:-}" = 1 ] || { echo "APT SOURCE skipped: only as root in a throwaway container (LANTERN_THROWAWAY=1)"; exit 0; }
for t in gpg dpkg-scanpackages apt-get python3; do command -v "$t" >/dev/null || { echo "APT SOURCE skipped: $t isn't installed"; exit 0; }; done
for p in lantern-audio lantern-link; do if dpkg-query -W -f "\${db:Status-Status}" "$p" 2>/dev/null | grep -qx installed; then echo "APT SOURCE skipped: $p is installed here"; exit 0; fi; done
here=$(cd "$(dirname "$0")/.." && pwd)
w=$(mktemp -d)
chmod 755 "$w"
src=/etc/apt/sources.list.d/lantern.sources
server=
trap '[ -z "$server" ] || kill $server; dpkg --purge lantern-audio lantern-link >/dev/null 2>&1 || true; rm -rf "$w"' EXIT
fail () { echo "APT SOURCE FAILED: $1"; exit 1; }
cp -r "$here/packaging/apt" "$w/apt-tools"
rm -f "$w/apt-tools/lantern.asc"
sh "$w/apt-tools/make-key.sh" "$w/key" >/dev/null
[ "$(stat -c %a "$w/key/lantern-private.asc")" = 600 ] || fail "the private key can be read by others"
if sh "$w/apt-tools/make-key.sh" "$w/key" >/dev/null 2>&1; then fail "a second key replaced the first"; fi
[ -z "$(sh "$w/apt-tools/apt-source.sh" add)" ] || fail "the source is mentioned without a key"
cp "$w/key/lantern.asc" "$w/apt-tools/"
# A stand-in package: name, version, folder.
deb () {
    r=$w/r; rm -rf "$r"; mkdir -p "$r/DEBIAN" "$r/usr/share/lantern-stand-in" "$3"
    echo "$2" > "$r/usr/share/lantern-stand-in/$1"
    printf 'Package: %s\nVersion: %s\nArchitecture: amd64\nMaintainer: Nobody <nobody@example.org>\nDescription: stand-in\n' "$1" "$2" > "$r/DEBIAN/control"
    { printf '#!/bin/sh\nset -e\n'; sh "$w/apt-tools/apt-source.sh" add; } > "$r/DEBIAN/postinst"
    { printf '#!/bin/sh\nset -e\n'; sh "$w/apt-tools/apt-source.sh" remove; } > "$r/DEBIAN/postrm"
    chmod 755 "$r/DEBIAN/postinst" "$r/DEBIAN/postrm"
    dpkg-deb --root-owner-group -b "$r" "$3/$1_$2_amd64.deb" >/dev/null
}
deb lantern-audio 1.0.0 "$w/old"; deb lantern-link 1.0.0 "$w/old"
deb lantern-audio 1.0.1 "$w/new"; deb lantern-link 1.0.0 "$w/new"
GNUPGHOME=$w/gpg; export GNUPGHOME; mkdir -m 700 "$GNUPGHOME"
gpg --batch --quiet --import "$w/key/lantern-private.asc"
sh "$w/apt-tools/build-source.sh" "$w/new" "$w/www/apt" >/dev/null
gpgconf --kill gpg-agent || true
(cd "$w/www" && exec python3 -m http.server 8931 --bind 127.0.0.1 >/dev/null 2>&1) & server=$!
sleep 1
# Only this source, and from this computer.
update () {
    mkdir -p "$w/parts" "$w/lists/partial"
    sed 's#https://fett-ohart.github.io/Lantern-Audio/apt#http://127.0.0.1:8931/apt#' "$src" > "$w/parts/lantern.sources"
    apt "update" 2>&1
}
apt () { apt-get -o Dir::Etc::sourcelist=/dev/null -o Dir::Etc::sourceparts="$w/parts" -o Dir::State::lists="$w/lists" -o Acquire::http::Proxy=DIRECT -o APT::Sandbox::User=root -y "$@"; }
dpkg -i "$w/old/lantern-audio_1.0.0_amd64.deb" "$w/old/lantern-link_1.0.0_amd64.deb" >/dev/null
[ -f "$src" ] || fail "installing didn't add the source"
out=$(update) || fail "apt can't read the source: $out"
echo "$out" | grep -qE '^(W|E):' && fail "apt isn't happy with the source: $out"
apt install --only-upgrade lantern-audio >/dev/null 2>&1 || fail "the update didn't install"
[ "$(cat /usr/share/lantern-stand-in/lantern-audio)" = 1.0.1 ] || fail "the update wasn't offered"
# Somebody else's package or list isn't taken.
echo "# changed" >> "$w/www/apt/dists/stable/InRelease"
sed -i 's/^Origin: Lantern/Origin: Lentern/' "$w/www/apt/dists/stable/InRelease" "$w/www/apt/dists/stable/Release"
rm -rf "$w/lists"
update | grep -qiE 'not signed|invalid|BADSIG|error' || fail "a changed source was accepted"
# Deleted by hand: an update leaves it out.
rm "$src"
dpkg -i "$w/new/lantern-audio_1.0.1_amd64.deb" >/dev/null
[ ! -e "$src" ] || fail "an update brought back a source somebody had deleted"
dpkg --purge lantern-audio >/dev/null
dpkg -i "$w/new/lantern-audio_1.0.1_amd64.deb" >/dev/null
[ -f "$src" ] || fail "a new install didn't add the source"
dpkg -r lantern-audio >/dev/null
[ -f "$src" ] || fail "removing one program took the other one's source"
dpkg -r lantern-link >/dev/null
[ ! -e "$src" ] || fail "removing the last program left the source"
dpkg -i "$w/new/lantern-audio_1.0.1_amd64.deb" >/dev/null
[ -f "$src" ] || fail "installing it again after a removal didn't bring the source back"
rm "$src"; dpkg -r lantern-audio >/dev/null
dpkg -i "$w/new/lantern-audio_1.0.1_amd64.deb" >/dev/null
[ ! -e "$src" ] || fail "a source somebody had deleted came back after a removal"
echo "APT SOURCE PASSED"

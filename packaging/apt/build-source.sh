#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
# Make a signed package source out of a folder of .deb files.
#
#   sh packaging/apt/build-source.sh <folder with .deb files> <output folder>
#
# Signs with the only secret key in GNUPGHOME. Needs dpkg-dev, gpg and gzip.
set -eu
debs=$1
out=$2
suite=stable
rm -rf "$out/dists" "$out/pool"
mkdir -p "$out/pool" "$out/dists/$suite/main/binary-amd64"
cp "$debs"/*.deb "$out/pool/"
cd "$out"
dpkg-scanpackages --multiversion --arch amd64 pool > "dists/$suite/main/binary-amd64/Packages"
grep -q '^Package: ' "dists/$suite/main/binary-amd64/Packages" || { echo "build-source: no packages in $debs" >&2; exit 1; }
gzip -9nk "dists/$suite/main/binary-amd64/Packages"
cd "dists/$suite"
{
    echo "Origin: Lantern"
    echo "Label: Lantern"
    echo "Suite: $suite"
    echo "Codename: $suite"
    echo "Architectures: amd64"
    echo "Components: main"
    echo "Description: Lantern Audio and Lantern Link"
    echo "Date: $(LC_ALL=C date -Ru)"
    echo "SHA256:"
    for f in main/binary-amd64/Packages main/binary-amd64/Packages.gz; do
        echo " $(sha256sum "$f" | cut -d' ' -f1) $(stat -c %s "$f") $f"
    done
} > Release
gpg --batch --yes --clearsign --digest-algo SHA512 -o InRelease Release
gpg --batch --yes --armor --detach-sign --digest-algo SHA512 -o Release.gpg Release
echo "Built the package source in $out:"
grep -E '^(Package|Version): ' main/binary-amd64/Packages

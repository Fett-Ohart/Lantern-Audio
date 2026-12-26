#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Put Lantern Audio's license and notice files in one folder, for packages:
#
#   sh packaging/licenses/install.sh <folder>
#
# The folder gets Lantern Audio's own license (GPL-3.0-or-later), the
# notices, and the license texts of everything copied into the program:
# beacn-lib, CXX-Qt, CXX, snow, spake2, libvpx, dav1d, flate2, nnnoiseless, the
# SADIE II ear data, the Manrope font, the Solar icons, and every Rust library
# (rust-crates.txt, made by gather.py). Nothing is
# downloaded, so it works in offline package builds.
set -eu
here=$(cd "$(dirname "$0")/../.." && pwd)
dest=${1:?Give the folder to put the license files in}

put() { install -Dm644 "$here/$1" "$dest/$2"; }

put LICENSE LICENSE
put THIRD_PARTY_NOTICES.md THIRD_PARTY_NOTICES.md
put AUTHORS AUTHORS
put crates/beacn-lib/LICENSE licenses/beacn-lib/LICENSE
for f in "$here"/crates/cxx-qt/LICENSES/*; do
    put "crates/cxx-qt/LICENSES/$(basename "$f")" "licenses/cxx-qt/$(basename "$f")"
done
put crates/cxx/cxx/LICENSE-MIT licenses/cxx/LICENSE-MIT
put crates/cxx/cxx/LICENSE-APACHE licenses/cxx/LICENSE-APACHE
put crates/snow/LICENSE-MIT licenses/snow/LICENSE-MIT
put crates/snow/LICENSE-APACHE licenses/snow/LICENSE-APACHE
put crates/spake2/LICENSE-MIT licenses/spake2/LICENSE-MIT
put crates/spake2/LICENSE-APACHE licenses/spake2/LICENSE-APACHE
put crates/libvpx/LICENSE licenses/libvpx/LICENSE
put crates/libvpx/PATENTS licenses/libvpx/PATENTS
put crates/dav1d/COPYING licenses/dav1d/COPYING
put crates/nnnoiseless/COPYING licenses/nnnoiseless/COPYING
put assets/surround/LICENSE-APACHE licenses/sadie-ii/LICENSE-APACHE
put assets/surround/UPSTREAM.md licenses/sadie-ii/README.md
put crates/flate2/LICENSE-MIT licenses/flate2/LICENSE-MIT
put crates/flate2/LICENSE-APACHE licenses/flate2/LICENSE-APACHE
put assets/fonts/manrope/OFL.txt licenses/manrope-font/OFL.txt
put assets/vendor/solar/LICENSE licenses/solar-icons/LICENSE
put packaging/licenses/rust-crates.txt licenses/rust-crates.txt

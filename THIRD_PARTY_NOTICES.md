# Third-party notices

Lantern Audio itself is free software under the GNU General Public License,
version 3 or (at your option) any later version (GPL-3.0-or-later). The full
text is in `LICENSE`. The parts below come from other people under their own
licenses, which stay with them. Every one of them may be combined with a
GPL-3.0-or-later program (checked 2026-12-15):

| Part | License | Fits GPL-3.0-or-later? |
|---|---|---|
| beacn-lib (`crates/beacn-lib`) | MIT | Yes |
| CXX-Qt and CXX (`crates/cxx-qt`, `crates/cxx`) | MIT OR Apache-2.0 | Yes (either one) |
| Solar icons (`assets/vendor/solar`, `qml/style/IconPaths.qml`) | CC BY 4.0 | Yes, with the credit line kept |
| Manrope font (`assets/fonts/manrope`) | SIL OFL 1.1 | Yes (the font keeps its own license) |
| Qt 6 (system library, not in this repo; bundled only in the AppImage) | LGPL-3.0 | Yes |
| snow and spake2 (`crates/snow`, `crates/spake2`), Lantern Link's lock | MIT OR Apache-2.0 | Yes (either one) |
| libvpx (`crates/libvpx`), Lantern Link's video | BSD-3-Clause, with a patent grant | Yes (its notice is kept) |
| dav1d (`crates/dav1d`), Lantern Link's video | BSD-2-Clause | Yes (its notice is kept) |
| VA-API (libva; not in this repo, opened if the PC has it) | MIT | Yes |
| sha2 (`crates/sha2`), checksums for firmware backups (and used by the lock) | MIT OR Apache-2.0 | Yes (either one) |
| nnnoiseless (`crates/nnnoiseless`), background noise removal | BSD-3-Clause | Yes (its notice is kept) |
| SADIE II ear data (`assets/surround`), surround sound for headphones | Apache-2.0 | Yes (version 3) |
| flate2 (`crates/flate2`), unpacks files for the firmware updater | MIT OR Apache-2.0 | Yes (either one) |
| Every Rust library below | MIT, Apache-2.0, Unlicense, Zlib, Unicode-3.0, BSD-3-Clause | Yes (Apache-2.0 fits GPL version 3, not version 2; BSD-3-Clause keeps its notice) |

Our own changes to a copied library stay under that library's license, so
`crates/beacn-lib` stays MIT and `crates/cxx-qt` and `crates/cxx` stay
MIT OR Apache-2.0.

Lantern Audio includes beacn-lib (crates/beacn-lib), MIT license,
Copyright 2025-2026 Craig McLure. Its full license text is in
crates/beacn-lib/LICENSE and must ship with every build of Lantern Audio.

It also includes CXX-Qt (crates/cxx-qt), MIT OR Apache-2.0, Copyright
Klarälvdalens Datakonsult AB (KDAB), with both license texts in
crates/cxx-qt/LICENSES, and CXX (crates/cxx), MIT OR Apache-2.0, David Tolnay,
with license files in each crate.

Lantern Audio uses Qt 6 (LGPL-3.0, The Qt Company) as a shared library. Qt
isn't part of this repo. The .deb, Arch and Fedora packages use the system's
own Qt, which people can update or replace on their own system, as the LGPL
asks. The AppImage bundles Qt's shared libraries (and the other system
libraries it needs) inside it. It ships the LGPL-3.0 and GPL-3.0 texts, says
which Qt version it holds and where its source is
(https://download.qt.io/archive/qt/), and explains how to replace the bundled
Qt libraries with your own, in `usr/share/doc/lantern-audio/licenses/qt`.
On Debian and Ubuntu build systems, linuxdeploy also copies the copyright
file of every bundled system library's package to `usr/share/doc/<package>`.

## Icons and fonts shipped inside the app

These are copied into the repo (see `assets/vendor/*/UPSTREAM.md` and
`assets/fonts/UPSTREAM.md`) and built into the app. Their license texts sit
next to them and must ship with every build.

- Solar icons by 480 Design (`assets/vendor/solar`), Creative Commons
  Attribution 4.0 (CC BY 4.0). We turned them into drawing paths
  (`qml/style/IconPaths.qml`); we didn't change their shapes. The credit line
  "Solar icons by 480 Design, CC BY 4.0" with a link to the license is shown
  at the bottom of the app's Settings page, and must stay there.
- Manrope font (`assets/fonts/manrope`), SIL Open Font License 1.1, Copyright
  2018 The Manrope Project Authors. Cut from a variable font to static
  weights, which the OFL allows.

## SHA-256 checksums (sha2)

Firmware backups are saved with a SHA-256 checksum, made by sha2 0.10.9
from the RustCrypto hashes project, copied into `crates/sha2` with its
licenses (MIT OR Apache-2.0, Copyright (c) 2006-2009 Graydon Hoare,
2009-2013 Mozilla Foundation, 2016 Artyom Pavlov; see
crates/sha2/LICENSE-MIT and crates/sha2/LICENSE-APACHE, and
crates/sha2/UPSTREAM.md). The lock's libraries use the same copy.

## Background noise removal (nnnoiseless)

"Remove background noise" on a channel uses nnnoiseless 0.5.2 by Joe Neeman,
a Rust version of Xiph's RNNoise with its trained model, copied into
`crates/nnnoiseless` (BSD-3-Clause, Copyright Joe Neeman, Mozilla,
Jean-Marc Valin, Xiph.Org Foundation and Mark Borgerding). The license text
is in crates/nnnoiseless/COPYING and must ship with every build; what we
changed is in crates/nnnoiseless/UPSTREAM.md.

## Surround sound for headphones (SADIE II)

`assets/surround/sadie-ii-d1.f32` is a small part of the SADIE II Database by
the AudioLab, Department of Electronic Engineering, University of York:
measurements of how sound from 7 directions reaches the two ears of a dummy
head. Copyright 2018, University of York, licensed under the Apache License,
Version 2.0 (assets/surround/LICENSE-APACHE, which must ship with every
build). Cal Armstrong, Lewis Thresh and Gavin Kearney,
https://doi.org/10.5281/zenodo.12092466. We took 7 of its 8802 directions and
turned them all down by the same amount; see assets/surround/UPSTREAM.md.

## Unpacking (flate2)

The experimental firmware updater unpacks gzip and zlib data with flate2
1.1.11 from the Rust project, copied into `crates/flate2` with its licenses
(MIT OR Apache-2.0, Copyright (c) 2014-2026 Alex Crichton; see
crates/flate2/LICENSE-MIT, crates/flate2/LICENSE-APACHE and
crates/flate2/UPSTREAM.md). The small libraries it uses (miniz_oxide,
adler2, simd-adler32 and crc32fast) are in the table below.

## Lantern Link's lock (snow and spake2)

Lantern Link locks the pairing and the sound with two well-known libraries,
copied into the repo with their licenses (see each folder's `UPSTREAM.md`).
We don't write our own cryptography.

- snow (`crates/snow`), the Noise Protocol Framework, MIT OR Apache-2.0,
  Copyright (c) 2021 Jake McGinty and the snow contributors. License texts:
  crates/snow/LICENSE-MIT and crates/snow/LICENSE-APACHE.
- spake2 (`crates/spake2`), from the RustCrypto PAKEs project, MIT OR
  Apache-2.0, Copyright (c) 2017-2023 Brian Warner. License texts:
  crates/spake2/LICENSE-MIT and crates/spake2/LICENSE-APACHE.

The libraries they use are in the table below. curve25519-dalek and subtle
are BSD-3-Clause: their copyright notice and license must ship with every
build, like the others.

## Lantern Link's video (libvpx and dav1d)

Lantern Link packs and unpacks video with a copy of libvpx 1.17.0
(`crates/libvpx`, VP9 only), Copyright (c) 2010 The WebM Project authors,
BSD-3-Clause, with Google's patent grant. Texts: crates/libvpx/LICENSE and
crates/libvpx/PATENTS. What was left out is in crates/libvpx/UPSTREAM.md.

It unpacks AV1 video with a copy of dav1d 1.5.5 (`crates/dav1d`), Copyright
(c) 2018-2025, VideoLAN and dav1d authors, BSD-2-Clause. Text:
crates/dav1d/COPYING. What was left out is in crates/dav1d/UPSTREAM.md.
The notices and licenses must ship with every build.

To pack AV1 on a graphics card it uses VA-API's library (libva, MIT) if the
PC has it. That one isn't copied in: it's opened while the app runs.

## The Lantern Link test app

The test app (`crates/lantern-link-tester`, program `lantern-link-tester`)
uses Lantern Link (our own code) and the lock above, with the libraries
they use. The Windows build is made with the MinGW-w64 toolchain, which adds
its small start-up and runtime pieces to the program: the MinGW-w64 runtime
(permissive licenses, mostly ZPL and MIT-style) and GCC's runtime library
(GPL with the GCC Runtime Library Exception, which allows this). The Linux
build is one self-contained file made with musl (MIT license), so it runs on
older and newer Linux alike. All of these fit GPL-3.0-or-later. On Windows
it uses only Windows' own system files.

## Every library in a Linux build

Checked on 2026-12-15 with `cargo metadata` for x86_64 Linux, and again on
2026-12-16 when Lantern Link's lock was added and on 2026-12-23 for flate2. All of them are permissive
(MIT, Apache-2.0, Unlicense, Zlib, Unicode-3.0 or BSD-3-Clause). None is GPL or
any other copyleft license. When we hand out built copies, the license text
of each library must ship with them. They are gathered in
`packaging/licenses/rust-crates.txt` (made by `packaging/licenses/gather.py`;
a test checks that every library below is in it), and every package installs
that file, the texts above and this file with Lantern Audio's own license
(`packaging/licenses/install.sh`).

| Library | Version | License | Source |
|---|---|---|---|
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | https://github.com/oyvindln/adler2 |
| aho-corasick | 1.1.5 | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick |
| anstream | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| aead | 0.6.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| anstyle | 1.0.15 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anstyle-parse | 1.0.1 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anstyle-query | 1.1.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| anyhow | 1.0.105 | MIT OR Apache-2.0 | https://github.com/dtolnay/anyhow |
| async-io | 2.6.0 | Apache-2.0 OR MIT | https://github.com/smol-rs/async-io |
| async-lock | 3.5.0 | Apache-2.0 OR MIT | https://github.com/smol-rs/async-lock |
| async-trait | 0.1.92 | MIT OR Apache-2.0 | https://github.com/dtolnay/async-trait |
| autocfg | 1.5.2 | Apache-2.0 OR MIT | https://github.com/cuviper/autocfg |
| beacn-lib | 0.4.6 | MIT | https://github.com/beacn-on-linux/beacn-lib (our copy: crates/beacn-lib) |
| bitflags | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags |
| blake2 | 0.11.0 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| block-buffer | 0.10.4 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| block-buffer | 0.12.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| byteorder | 1.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/byteorder |
| cc | 1.14.0 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if |
| cfg_aliases | 0.2.2 | MIT | https://github.com/katharostech/cfg_aliases |
| chacha20 | 0.10.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/stream-ciphers |
| chacha20poly1305 | 0.11.0 | Apache-2.0 OR MIT | https://github.com/RustCrypto/AEADs |
| cipher | 0.5.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| clang-format | 0.3.0 | MIT OR Apache-2.0 | https://github.com/KDAB/clang-format-rs/ |
| cmov | 0.5.4 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| codespan-reporting | 0.11.1 | Apache-2.0 | https://github.com/brendanzab/codespan |
| codespan-reporting | 0.13.1 | Apache-2.0 | https://github.com/brendanzab/codespan |
| colorchoice | 1.0.6 | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| concurrent-queue | 2.5.0 | Apache-2.0 OR MIT | https://github.com/smol-rs/concurrent-queue |
| convert_case | 0.6.0 | MIT | https://github.com/rutrum/convert-case |
| cpufeatures | 0.2.17 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| cpufeatures | 0.3.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| crc32fast | 1.5.6 | MIT OR Apache-2.0 | https://github.com/srijs/rust-crc32fast |
| crossbeam-deque | 0.8.8 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| crossbeam-epoch | 0.9.21 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| crossbeam-utils | 0.8.23 | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| crypto-common | 0.1.7 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| crypto-common | 0.2.2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| ctrlc | 3.5.4 | MIT OR Apache-2.0 | https://github.com/Detegr/rust-ctrlc.git |
| ctutils | 0.4.9 | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| curve25519-dalek | 4.1.3 | BSD-3-Clause | https://github.com/dalek-cryptography/curve25519-dalek/tree/main/curve25519-dalek |
| curve25519-dalek | 5.1.0 | BSD-3-Clause | https://github.com/dalek-cryptography/curve25519-dalek/tree/main/curve25519-dalek |
| curve25519-dalek-derive | 0.1.1 | MIT/Apache-2.0 | https://github.com/dalek-cryptography/curve25519-dalek |
| cxx | 1.0.206 | MIT OR Apache-2.0 | https://github.com/dtolnay/cxx |
| cxx-gen | 0.7.206 | MIT OR Apache-2.0 | https://github.com/dtolnay/cxx |
| cxx-qt | 0.10.0 | MIT OR Apache-2.0 | https://github.com/KDAB/cxx-qt/ |
| cxx-qt-build | 0.10.0 | MIT OR Apache-2.0 | https://github.com/KDAB/cxx-qt/ |
| cxx-qt-gen | 0.10.0 | MIT OR Apache-2.0 | https://github.com/KDAB/cxx-qt/ |
| cxx-qt-lib | 0.10.0 | MIT OR Apache-2.0 | https://github.com/KDAB/cxx-qt/ |
| cxx-qt-macro | 0.10.0 | MIT OR Apache-2.0 | https://github.com/KDAB/cxx-qt/ |
| cxxbridge-flags | 1.0.206 | MIT OR Apache-2.0 | https://github.com/dtolnay/cxx |
| cxxbridge-macro | 1.0.206 | MIT OR Apache-2.0 | https://github.com/dtolnay/cxx |
| digest | 0.10.7 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| digest | 0.11.3 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| either | 1.19.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/either |
| enum-map | 3.1.0 | MIT OR Apache-2.0 | https://codeberg.org/sugar700/enum-map |
| enum-map-derive | 1.0.1 | MIT OR Apache-2.0 | https://codeberg.org/sugar700/enum-map |
| env_filter | 2.1.0 | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| env_logger | 0.11.13 | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| equivalent | 1.0.3 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent |
| errno | 0.3.15 | MIT OR Apache-2.0 | https://github.com/lambda-fairy/rust-errno |
| event-listener | 5.4.2 | Apache-2.0 OR MIT | https://github.com/smol-rs/event-listener |
| event-listener-strategy | 0.5.4 | Apache-2.0 OR MIT | https://github.com/smol-rs/event-listener-strategy |
| fastrand | 2.5.0 | Apache-2.0 OR MIT | https://github.com/smol-rs/fastrand |
| find-msvc-tools | 0.1.18 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| flate2 | 1.1.11 | MIT OR Apache-2.0 | https://github.com/rust-lang/flate2-rs (our copy: crates/flate2) |
| flume | 0.12.0 | Apache-2.0/MIT | https://github.com/zesterer/flume |
| foldhash | 0.2.0 | Zlib | https://github.com/orlp/foldhash |
| futures-core | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| futures-io | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| futures-lite | 2.7.0 | Apache-2.0 OR MIT | https://github.com/smol-rs/futures-lite |
| futures-sink | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| generic-array | 0.14.7 | MIT | https://github.com/fizyk20/generic-array.git |
| getrandom | 0.2.17 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| getrandom | 0.4.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| heck | 0.5.0 | MIT OR Apache-2.0 | https://github.com/withoutboats/heck |
| hkdf | 0.12.4 | MIT OR Apache-2.0 | https://github.com/RustCrypto/KDFs/ |
| hmac | 0.12.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/MACs |
| hybrid-array | 0.4.16 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hybrid-array |
| indexmap | 2.15.0 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap |
| indoc | 2.0.8 | MIT OR Apache-2.0 | https://github.com/dtolnay/indoc |
| inout | 0.2.6 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| is_terminal_polyfill | 1.70.2 | MIT OR Apache-2.0 | https://github.com/polyfill-rs/is_terminal_polyfill |
| itoa | 1.0.19 | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa |
| jiff | 1.1.1 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| jiff-core | 1.1.1 | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| jobserver | 0.1.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/jobserver-rs |
| jpeg-decoder | 0.3.2 | MIT OR Apache-2.0 | https://github.com/image-rs/jpeg-decoder |
| libc | 0.2.191 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc |
| link-cplusplus | 1.0.12 | MIT OR Apache-2.0 | https://github.com/dtolnay/link-cplusplus |
| linux-raw-sys | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys |
| lock_api | 0.4.14 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| log | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log |
| memchr | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 | https://github.com/Frommi/miniz_oxide |
| nix | 0.32.0 | MIT | https://github.com/nix-rust/nix |
| nusb | 0.2.7 | Apache-2.0 OR MIT | https://github.com/kevinmehall/nusb |
| nnnoiseless | 0.5.2 | BSD-3-Clause | https://github.com/jneem/nnnoiseless (our copy: crates/nnnoiseless) |
| once_cell | 1.21.4 | MIT OR Apache-2.0 | https://github.com/matklad/once_cell |
| oneshot | 0.2.1 | MIT OR Apache-2.0 | https://github.com/faern/oneshot |
| parking | 2.2.1 | Apache-2.0 OR MIT | https://github.com/smol-rs/parking |
| paste | 1.0.15 | MIT OR Apache-2.0 | https://github.com/dtolnay/paste |
| pin-project-lite | 0.2.19 | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite |
| polling | 3.12.0 | Apache-2.0 OR MIT | https://github.com/smol-rs/polling |
| poly1305 | 0.9.1 | Apache-2.0 OR MIT | https://github.com/RustCrypto/universal-hashes |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| qt-build-utils | 0.10.0 | MIT OR Apache-2.0 | https://github.com/KDAB/cxx-qt/ |
| quote | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| rand_core | 0.6.4 | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| rayon | 1.12.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon |
| rayon-core | 1.13.0 | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon |
| regex | 1.13.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| regex-syntax | 0.8.12 | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| rustc_version | 0.4.1 | MIT OR Apache-2.0 | https://github.com/djc/rustc-version-rs |
| rustix | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix |
| rustversion | 1.0.23 | MIT OR Apache-2.0 | https://github.com/dtolnay/rustversion |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard |
| semver | 1.0.28 | MIT OR Apache-2.0 | https://github.com/dtolnay/semver |
| serde | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_core | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| sha2 | 0.10.9 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| shlex | 2.0.1 | MIT OR Apache-2.0 | https://github.com/comex/rust-shlex |
| simd-adler32 | 0.3.10 | MIT | https://github.com/mcountryman/simd-adler32 |
| slab | 0.4.12 | MIT | https://github.com/tokio-rs/slab |
| spin | 0.9.9 | MIT | https://github.com/mvdnes/spin-rs.git |
| static_assertions | 1.1.0 | MIT OR Apache-2.0 | https://github.com/nvzqz/static-assertions-rs |
| strum | 0.28.0 | MIT | https://github.com/Peternator7/strum |
| strum_macros | 0.28.0 | MIT | https://github.com/Peternator7/strum |
| subtle | 2.6.1 | BSD-3-Clause | https://github.com/dalek-cryptography/subtle |
| syn | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| syn | 3.0.10 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| termcolor | 1.4.1 | Unlicense OR MIT | https://github.com/BurntSushi/termcolor |
| thiserror | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| thiserror-impl | 1.0.69 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| thiserror-impl | 2.0.21 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| typenum | 1.20.1 | MIT OR Apache-2.0 | https://github.com/paholg/typenum |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| unicode-segmentation | 1.14.0 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-segmentation |
| unicode-width | 0.1.14 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-width |
| unicode-width | 0.2.3 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-width |
| universal-hash | 0.6.1 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| utf8parse | 0.2.2 | Apache-2.0 OR MIT | https://github.com/alacritty/vte |
| version_check | 0.9.5 | MIT/Apache-2.0 | https://github.com/SergioBenitez/version_check |
| web-time | 1.1.0 | MIT OR Apache-2.0 | https://github.com/daxpedda/web-time |
| which | 8.0.7 | MIT | https://github.com/harryfei/which-rs.git |
| zmij | 1.0.23 | MIT | https://github.com/dtolnay/zmij |

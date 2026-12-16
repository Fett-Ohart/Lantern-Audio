# Our copy of flate2

Copied from the flate2 1.1.11 release on crates.io, built from
https://github.com/rust-lang/flate2-rs (commit in .cargo_vcs_info.json).
License: MIT OR Apache-2.0 (Copyright Alex Crichton and the flate2
contributors). LICENSE-MIT and LICENSE-APACHE are kept here.

Lantern Audio uses it in the firmware updater to unpack Beacn's installer
(gzip and zlib parts), through `[patch.crates-io]` in the top Cargo.toml.

The libraries flate2 itself uses (miniz_oxide, crc32fast and their own
dependencies) come from crates.io and are pinned in our Cargo.lock.

We can change anything in this folder. List our changes below so we can
compare with upstream when pulling in their newer fixes.

## Our changes

None yet.

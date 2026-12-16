# Our copy of sha2

Copied from the sha2 0.10.9 release on crates.io, built from
https://github.com/RustCrypto/hashes (folder `sha2`) at commit
82c36a428f8d6f05f3bfccdedb243e9d1f85359d. License: MIT OR Apache-2.0
(Copyright the RustCrypto developers). LICENSE-MIT and LICENSE-APACHE are
kept here.

Lantern Audio uses it for the SHA-256 checksum saved with every firmware
backup, so a backup can be checked before anything uses it. snow and
spake2 (Lantern Link's lock) already used this same version; they now use
this copy too, through `[patch.crates-io]` in the top Cargo.toml. We don't
write our own cryptography.

The libraries sha2 itself uses (digest, cpufeatures, cfg-if) come from
crates.io and are pinned in our Cargo.lock.

We can change anything in this folder. List our changes below so we can
compare with upstream when pulling in their newer fixes.

## Our changes

- None yet. (The crates.io packaging files `.cargo_vcs_info.json` and
  `.cargo-ok` were left out.)

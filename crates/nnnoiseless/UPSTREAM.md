# Our copy of nnnoiseless

Copied from the nnnoiseless 0.5.2 release on crates.io (SHA-256
805d5964d1e7a0006a7fdced7dae75084d66d18b35f1dfe81bd76929b1f8da0c, the one
crates.io lists), built from https://github.com/jneem/nnnoiseless at commit
924a2dd143ccad7bce9e5bda061b60ca32911a67. License: BSD-3-Clause (Copyright
Joe Neeman, Mozilla, Jean-Marc Valin, Xiph.Org Foundation and Mark
Borgerding). The full text is in COPYING and must ship with every build.

It's a Rust version of Xiph's RNNoise: it takes steady noise (fans, hiss,
keyboards) out of a voice. The small trained model is in `src/weights.rnn`.
Lantern Audio uses it for "Remove background noise" on a channel
(`src/clean.rs`), in the helper program only.

We can change anything in this folder. List our changes below so we can
compare with upstream when pulling in their newer fixes.

## Our changes

- Left out the command-line program, the C interface, the training scripts,
  the examples and the `dasp` interface (`capi.rs`, `nnnoiseless.rs`,
  `training.rs`, `signal.rs`, `train/`, `examples/`, `benches/`, `tests/`).
- No outside libraries: `src/fft.rs` (ours) does the one Fourier transform
  size there is, in place of easyfft, and the standard library's `OnceLock`
  takes the place of once_cell.
- `DenoiseState::clear` forgets what was heard without asking for memory, and
  the tables are made when a state is, not at the first sound.
- `Biquad::filter` rounds numbers under 1e-15 to 0: after a sound ended it
  went on giving ever smaller ones, which made every frame of the silence
  after it some twenty times as slow on common processors.
- `src/steady.rs` (ours) also turns down even noise, like hiss. The trained
  model alone took one stretch of the same hiss away and left the next
  nearly whole. It keeps, in each band, the lower of the two gains.
- Upstream's tests need sound files that aren't in the release; there are five
  small ones of our own in `src/lib.rs`, and one in `src/fft.rs`.

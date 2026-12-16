# Our copy of beacn-lib

Copied from https://github.com/beacn-on-linux/beacn-lib at commit
a4262153b6f2a8a61c84fbc2b004af2963fe2e6c (version 0.4.6), MIT license,
Copyright 2025-2026 Craig McLure. The original LICENSE file is kept here.

We can change anything in this folder. List our changes below so we can
compare with upstream when pulling in their newer fixes.

## Our changes

- Cargo.toml: added `license = "MIT"` so license tools read it. The LICENSE file already said MIT; nothing else changed.
- src/audio/common.rs (December 15, 2026): replies from the device now go through `decode_reply`, which turns a decoder panic (an unknown key or value, for example from newer firmware) into an error instead of closing the app. Stopgap until the decoders return errors themselves. Not yet tested on hardware.
- src/audio/common.rs (December 15, 2026): the Studio linked-app reply is length-checked before slicing, so a reply shorter than it claims, or longer than the 1024-byte read the code assumes, gives an error instead of a crash. Not yet tested on hardware.
- src/guard.rs and src/transfer.rs (December 15, 2026): every packet sent to a device goes through `guard::check` first. It's an allow-list by packet shape: opening, reading and Mix keepalive packets always pass; setting changes pass only after the app switches to `WriteMode::Settings` (off by default); Mix screen-picture chunks and every packet shape we don't know, firmware commands included, are refused before they leave the computer. Tested with every command byte in 4- and 8-byte packets, near-miss shapes and 200,000 random packets. Not yet tested on hardware. Upstream would likely want this as an opt-in feature rather than on by default.
- src/usb.rs, src/sim.rs, src/setup.rs, src/transfer.rs, src/manager.rs and the files that name USB types (December 16, 2026): a thin layer between the library and nusb, so the same library code can run against simulated devices. `sim::install()` puts a simulated USB bus in place of real USB for the whole program; while it is installed, real USB is never listed, opened or watched. Simulated devices answer the opening handshake like the real models (serial and firmware version) and can be told to fail like real ones do (no permission, busy, silent, short or unreadable answers, a stall, unplugged mid-open). Every packet they receive is recorded, so tests check that only opening and reading packets are ever sent. The real-USB path is unchanged apart from going through the new types. Upstream would likely want this behind a feature flag. Not yet tested on hardware.

## Bug review (December 15, 2026)

Upstream beacn-lib had no open issues; our copy matched upstream HEAD.
Beacn Utility (the other Linux app on this library) had 3 open issues:
#24 headset volume resets, #18 Mic settings not saved, #23 Flatpak socket.
#23 is Flatpak-only and doesn't affect us. #24 and #18 couldn't be read
yet (GitHub rate limits); check whether their cause is in the library
once we have the hardware.

Fix later: rewrite the message decoders (about 50 panic sites under
src/audio/messages and src/types.rs) to return errors; confirm the
Studio suppression offsets (TODO in src/audio/data/mod.rs) on hardware.

## Sending fixes back upstream

Each fix passes the release-bug-check first, and is run many times
against made-up device replies, including the odd replies that caused
the crash. Then it is shown to the project owner. Only on the project owner's yes does it go to the
original project, as a pull request from a separate public fork that
holds only their project, never Lantern Audio.

The pull request note is friendly and casual. It says exactly how the fix
was tested (made-up device replies, how many), and that we'll use and
test it on real hardware in Lantern Audio. It never claims a simulated
hardware or real-device test that didn't happen: this workspace can't
pretend to be a USB device. Nothing is posted upstream without the project owner's yes.

Test so far (December 15, 2026): `cargo test --lib decode_reply` in this
folder fed 506,880 made-up replies (every message type 0x00-0x20, every
key byte, five odd values, four device types, three firmware versions)
through `decode_reply`; none crashed. This checks only that odd replies
don't close the app, not that normal replies decode correctly.

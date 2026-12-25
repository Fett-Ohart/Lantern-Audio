# Where Lantern Audio stands

Written December 25, 2026. A short note for picking the work back up. The
[README](README.md) has the full picture.

**Nothing here has been tried on real Beacn gear yet.** "Works" below means it
passes its tests on simulated devices and a test sound system.

## Which branch is what

| Branch | What it is |
| --- | --- |
| `main` | The public code. Doesn't have the newest work yet. |
| `next-build` | **Start here.** Everything joined together, with five rounds of bug checks. Only the newest notes in `docs/` are on `main` alone. |
| `mic-test-6` | `main` as of December 24 plus sound safety fixes and the pairing fix. The build for the first test with a real Mic. All its fixes are in `next-build` too. |
| `temp-usb-test-kit` | A kit for the firmware updater's USB tests. Kept to look at later, not to be merged. |

`mic-test-4` is already merged into `main`. It, `downloads-temp` and
`release-setup` are leftovers that can be deleted.

## What works

On `main`:

- Finding devices, reading and changing Mic and Studio settings, profiles and
  backups
- The mixer, routing, sound devices and meters through PipeWire
- Mix and Mix Create knobs, buttons, screens and lights
- The Studio's second USB port and the 48/96 kHz setting
- Mic extras: ear tuning, hearing warnings, profile snapshots, "Hear yourself"
- Firmware backup
- Lantern Link sound. One-way sound has also worked between two real PCs.

Only on `next-build`:

- An EQ and noise gate for each channel, music that dips while you talk, a
  stream limiter, and mixer setups
- Noise removal and surround sound for headphones
- Adding and removing channels, recording, instant replay and sound buttons
- Recovering after sleep, and 37 shortcut keys
- The experimental firmware updater won't start without a fresh, checked backup

Last full test of `next-build` (6812fe8): the code tests, the window self-test
(1,208 checks), the shortcut keys and the pretend internet test passed. One
PipeWire check failed in that run, then passed when run again by itself. The
same thing happened once before, so it may be a flaky test.

## What's broken or not finished

In `main` and the v0.1.0-early download, fixed on `next-build`:

- **The mic mute switch does nothing if the app can't reach the Mic over USB.**
  Your voice stays live. Mute the Mic channel on the Mixer page instead.
- **A bug report's log can show your PC's user name.** Look through it before
  you post it.
- **Pairing in Lantern Link is weaker than it should be.** Until a new download
  is out, only pair PCs on a home network where you trust everyone.
- The sound can come back too suddenly after a device is plugged back in. Keep
  headphones off your ears for that.
- If the device you listen on is unplugged, the sound can play on another output
  for a few seconds.

`mic-test-6` has the fixes for all of these except the mute switch.

Still open everywhere:

- The firmware updater has never run on a real device. Don't use it on gear you
  need. Read [docs/BEFORE-THE-FIRST-UPDATE.md](docs/BEFORE-THE-FIRST-UPDATE.md)
  first.
- Putting a firmware backup back has only been tried on simulated devices.
- Not built, because they need real gear to work out: the Studio's knob hold,
  Mic sleep, the Mix Create's monitor knob, and Beacn Headset support.
- A muted word's bleep can run on for a moment in chat and recordings.
- No Flathub package or SteamOS Gaming Mode helper. `next-build` is ready for
  translations, but none are written yet.

## What's next

1. Test `mic-test-6` with a real Mic, headphones off and volume low at first.
2. Test the knobs, buttons and screen on a real Mix.
3. Check `next-build` live on a sound system again, then test it on real gear.
4. Merge `next-build` into `main` and put out a new download, so the fixes
   above reach everyone. `README.md` changed on both, so join that by hand.
5. Find someone with a Studio and someone with a Mix Create to test.

## How to build it

On Ubuntu 24.04 or Linux Mint 22, with Rust 1.88 or newer from
[rustup.rs](https://rustup.rs):

```
sudo apt install build-essential pkg-config lld libpipewire-0.3-dev \
  qt6-base-dev qt6-base-dev-tools qmake6 qt6-declarative-dev \
  qt6-wayland qt6-wayland-dev libgl-dev libegl-dev libxkbcommon-dev \
  qml6-module-qtqml qml6-module-qtqml-models qml6-module-qtquick \
  qml6-module-qtquick-controls qml6-module-qtquick-templates \
  qml6-module-qtquick-window qml6-module-qtqml-workerscript \
  qml6-module-qt-labs-platform qt6-qpa-plugins

git clone https://github.com/Fett-Ohart/Lantern-Audio
cd Lantern-Audio
git switch next-build        # leave this line out to build main
cargo build --release
./target/release/lantern-audio demo
```

`demo` fills the app with pretend devices. Leave it off to use real gear. Every
Rust library is already in this repo. For Fedora and Arch, see
[the README](README.md#running-it). For the .deb and AppImage, see
[packaging/README.md](packaging/README.md).

To test: `cargo test`, and `sh tests/pipewire_check.sh` for the sound.
Pushing to the branch `release` makes a draft download on GitHub, so only do
that for a real release.

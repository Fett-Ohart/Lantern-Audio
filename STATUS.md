# Where Lantern Audio stands

Written December 28, 2026, for 1.0.2. A short note for picking the work back up. The
[README](README.md) has the full picture.

**The Beacn Mic and the Beacn Mix are the only devices tried for real so far**
(December 25 and 26, 2026, one Mic and one Mix on one Linux Mint PC, Mic
firmware 1.2.0.177 and 1.3.2.199, Mix firmware 1.2.0.83 and 1.2.1.84, with the
`mic-test-6`, 0.9 and 1.0 test builds). Everything not listed under "On
a real Mic" or "On a real Mix" below passes its tests on simulated devices and a test sound
system only.

## Which branch is what

| Branch | What it is |
| --- | --- |
| `main` | **Start here.** Everything joined together. |
| `release` | A push here makes the draft of a download. |
| `helper-1-files` | The parts and the source of the updater's helper, which is the release `helper-1`. |
| `temp-usb-test-kit` | A kit for the firmware updater's USB tests. Kept to look at later, not to be merged. |

All others are leftovers that can be deleted: `next-build`, `mic-test-4` and the
`claude/` branches are merged, the fixes of `mic-test-6` are in `main` too,
`downloads-temp` holds the published 0.1.0 and `release-setup` first tries of the
release build.

## What works

On a real Mic:

- Reading every setting, on both firmware versions, and changing 90 of them
- Putting a whole setup back, and keeping it through unplugging
- The light ring's rainbow and voice styles
- Two setups compared blind by one person, with the loudness matched
- "Hear yourself", "Start again" with Undo, and "Keep my mic's level"
- The channels, moving apps between them (29 checks), mixer setups, recording
  and the instant replay, on one Linux Mint PC
- Lantern Link both ways at once with a Windows laptop, 15 to 28 ms

On PawOS (December 31, 2026, in a virtual PC, in no release): it installs, opens,
makes its channels in PawOS's own sound engine and plays through them. See
[packaging/pawos](packaging/pawos/README.md). Not tried there: Beacn gear, a real
PC, and Lantern Link. Surround sound into a channel is mixed down to stereo.

Any other mic or headset (in main, not in a release yet): picked by hand, it
becomes a device of its own (kind "other") whose settings the app keeps, and
the extras' helper does its voice work (src/voice.rs) and gives the finished
voice out as `lantern_audio.fx.mic`, which the mixer's mic routes listen to.
Checked with a pretend headset on a real PipeWire (tests/pipewire_check.sh),
not yet with a real one.

On a real Mix:

- The screen with four channels, their levels, mutes and meters
- Turning and pressing the knobs, seen in the window at once, and the other way
  round

On simulated devices:

- Finding devices, reading and changing Mic and Studio settings, profiles and
  backups
- The mixer, who hears what, sound devices and meters through PipeWire
- Mix Create knobs, buttons, screen and lights
- The Studio's second USB port and the 48/96 kHz setting
- Mic extras: ear tuning, hearing warnings, profile snapshots
- Sound from another PC played where you listen, a guard against sudden very
  loud sound, live delay and level bars, and "Off" ending one PC's connection
- Lantern Link's video, both ways, with made-up pictures: a screen, a window or
  a camera, the red bar and the tray's red dot, and a window for what another
  PC shows. The solo Lantern Link app showed real screens between two PCs with
  the same video parts, on December 26, 2026. Packing video on a real graphics
  card hasn't been tried.
- Lantern Link's files, both ways between two copies on one PC, with the names
  hidden while a screen is shown. Two real PCs haven't tried it yet.
- The first-start question, and putting everything back, in the app and when a
  package is removed
- Each app's own loudness and mute
- Listening on when the headphones are unplugged
- An EQ and noise gate for each channel, music that dips while you talk, a
  stream limiter, and mixer setups
- Noise removal and surround sound for headphones
- Adding and removing channels, recording, instant replay and sound buttons
- Recovering after sleep, and 41 shortcut keys
- A faint Dash who waves in the corner at the end of Settings, in both views
  (`qml/WavingDash.qml`, just for fun; not in a release yet)
- The Simple view (`qml/easy`): lanterns or a list, "My mic", Other PCs, Settings
  and text size, beside every page as it was in Advanced
- Knobs that go by how far you drag, with minus and plus buttons and typing
- A live graph of your voice, and an EQ that names where a voice sounds boomy,
  nasal or clear
- "Keep the lights on"
- Every device's settings saved before a firmware update and put back after it
- Sound that comes back by itself: Lantern Audio gives the sound system the room
  its channels need, and takes them away if it still can't start with them
- Channels that follow a change in about half a second, also with a lot going on
  (tried here with 200 quick moves of one program between two channels)
- A note on the mixer when the channels aren't switched on, with a button

## What's broken or not finished

In the v0.1.1-early download, fixed since 1.0 (v0.1.0-early has these too, and
in that one switching the channels on can stop all sound: update it):

- With a lot going on in the sound system, moving a program to a channel can
  take up to half a minute.
- **The mic mute switch does nothing if the app can't reach the Mic over USB.**
  Your voice stays live. Mute the Mic channel on the Mixer page instead.
- **A bug report's log can show your PC's user name.** Look through it before
  you post it.
- **Pairing in Lantern Link is weaker than it should be.** With that version,
  only pair PCs on a home network where you trust everyone.
- The sound can come back too suddenly after a device is plugged back in. Keep
  headphones off your ears for that.
- If the device you listen on is unplugged, the sound can play on another output
  for a few seconds.

Still open everywhere:

- The Mic has no standard firmware (DFU) part while it runs, so a firmware
  backup of it isn't possible. The backup page is left out since 0.9; its code
  is still here.
- The firmware updater (src/fw_seamless.rs) recognized every window of Beacn's
  app on a real Mix and updated it from 1.2.0.83 to 1.2.1.84 on December 26,
  2026: 410 pieces in 3.5 seconds, no error, back by itself. Not tried on a
  Mic, Studio or Mix Create. Its helper is the release `helper-1`
  (`HELPER_KIT` in src/fw_update.rs), and how to make it is in that release's
  source file.
- Not built, because they need real gear to work out: the Studio's knob hold,
  Mic sleep, the Mix Create's monitor knob, and Beacn Headset support.
- A muted word's bleep can run on for a moment in chat and recordings.
- Lantern's own package source (packaging/apt) is new and has only been tried
  with a throwaway key. No SteamOS Gaming Mode helper. It's ready for
  translations, but none are written yet.

## What's next

1. Try 1.0.2 on the real Mic: "Hear yourself" at the Mic slider's volume, the
   light when muted, unplugging while in use, and sleep.
2. A longer try of a real Mix: sleep, unplugging in use, holding a knob.
3. A firmware update of a real Mic, Studio or Mix Create through Lantern.
4. Sending files between two real PCs, and video on a real graphics card.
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

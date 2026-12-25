<p align="center">
  <img src="docs/images/banner.png" alt="Lantern Audio: unofficial native Linux app for Beacn audio gear" width="100%">
</p>

# Lantern Audio

A free, native Linux app for Beacn audio gear: the **Beacn Mic**, **Beacn
Studio**, **Beacn Mix** and **Beacn Mix Create**. It is built with Qt 6 and
Rust, made for KDE Plasma and other Linux desktops on Wayland or X11 (SteamOS
desktop mode included), and its layout follows the official app so it feels
familiar.

> **If you use the 0.1.0 download:** please don't switch on "Add Lantern
> Audio's channels" in it yet: on many PCs it stops the sound. A fixed
> version is coming. If it already happened, this brings the sound back: in
> Lantern Audio's Settings switch "Add Lantern Audio's channels" off, then
> restart the computer. If Lantern Audio doesn't open, delete this one file
> in your home folder and restart:
> `.config/pipewire/pipewire.conf.d/50-lantern-audio.conf` (Ctrl+H in the
> file manager shows folders that start with a dot).

It comes with **Lantern Link**, our own product for sending sound privately
between your PCs, built right into the app with nothing extra to install on
Linux.

> **Unofficial.** Lantern Audio is an independent project. It is not made by,
> approved by or affiliated with Beacn. "Beacn" is only used to say which
> hardware it works with. No code, artwork, icons, sounds or text from
> Beacn's own apps are in this project, and the screenshots below are of
> Lantern Audio itself.

> **Early version.** The **Beacn Mic is tested on real hardware**: finding
> it, reading all its settings, changing them, and the Mic keeping them.
> **Everything else is tested with simulated devices** so far: the Studio, Mix
> and Mix Create, and firmware backups. They're made to work as well as we can
> check without the real thing, and every screen works in demo mode too.
> Lantern Link has already worked between two real Linux PCs
> (see below). Lantern Audio doesn't update firmware; it can only back it up
> and (very experimental) put your own backup back. See
> [Known issues](#known-issues) for what's still open, and
> [How to help](#how-to-help) if you'd like to pitch in.

## Handy extras

- **Two of the same device:** each keeps its own settings and says which one
  it is. If Lantern Audio met them the wrong way round, one press swaps them.
- **Shortcut keys:** mute the mic or any mixer channel, change your listening
  volume, swap listening devices, load a profile, switch a Mix Create's knobs
  between Your mix and the Stream mix, or mute what Lantern Link sends or
  plays, from any app. Off until you turn them on in Settings; your desktop
  asks first and lets you pick the keys.
- **For scripts and button boxes:** turn on "Let other programs on this PC
  control Lantern Audio" in Settings, then `lantern-audio do mic toggle`.
  `lantern-audio do help` lists the rest. It works only for you, on this PC,
  and never over the network.
- **Sorting apps into channels** by what they are, if you turn it on. Moving
  one yourself always wins.
- **Keep my mic's level**, for when other apps keep turning it down, and a
  guide that says whether your voice is loud enough.
- **Extras for each channel** (Channel page): a six-band equaliser, a noise
  gate, taking background noise out of a friend's voice, and turning a
  channel down while you talk. The Stream mix can have a limiter, so it never
  gets louder than you set.
- **Surround sound for headphones:** an output for games with 5.1 or 7.1
  sound, turned into two ears so you hear where things are. Off until you
  turn it on for a channel and restart your computer's sound (there's a
  button). Then pick "Surround (Lantern Audio)" for the game, in the game itself
  or in your computer's sound settings.
- **Mixer setups:** keep the whole mixer under a name, like one for streaming
  and one for just you, and switch in one pick. What gets louder in your ears
  comes up in small steps.
- **Your own channels and inputs:** take channels off the mixer and bring them
  back, and play a capture card or a second mic into one.
- **Recording and sounds:** each channel into its own sound file, an instant
  replay of the last seconds, eight sound buttons, and a bleep to cover a
  word. Nothing records until you turn it on, it shows on every page while
  it's on, and recordings stay on your computer.
- **A bug report you can read first:** it's only ever copied by you, never
  sent, and leaves out serial numbers, addresses and names.

These extras are tested with simulated devices, not on real Beacn gear yet.

**Picking this up or building it?** [STATUS.md](STATUS.md) says what works,
what's broken, what's next and how to build it.

## Lantern Link

Lantern Link is its own product: a private, locked way to send sound between
your PCs, for example from the PC with your Beacn gear to a streaming PC, and
back the other way too. It's made for Lantern Audio and comes built into it.
It's also designed to work on its own for other uses: the standalone
Lantern Link app is being built in its own repo,
[Lantern-Link](https://github.com/Fett-Ohart/Lantern-Link) (no download yet).

- **Built in:** it's part of Lantern Audio, on its own page. There is no
  separate program to install on Linux.
- **Pair once with a code:** PCs on your home network find each other by
  themselves. Pair them once with a six-digit code, and after that they find
  each other again on their own.
- **A PC in another home:** turn on "Link with a PC in another home" and type
  the other home's internet address (or they type yours). While that's on,
  Lantern Audio asks your router to let Lantern Link in (UPnP), and says so
  if you need to open port 47801 (UDP) by hand. It links with Lantern Audio
  or the Lantern Link app there. While it's off, nothing from the internet is
  read, and PCs you paired over the internet stay saved for next time.
- **Your pick for each PC:** send to it, receive from it, both, or off, and
  which mix to send (Stream mix, Your mix or Voice chat mic; sending a mix
  needs Lantern's sound devices turned on in Settings). Sound you receive
  shows up as its own sound device, so OBS or your voice chat app can use it
  like a mic.
- **Locked:** pairing uses SPAKE2, so the code itself never goes over the
  network, and Noise to swap and pin the two PCs' keys. The sound is
  encrypted too, unless you turn that off for your home network. Over the
  internet it's always encrypted. Only PCs you paired with can send or
  receive, and addresses stay hidden on screen until you press Show. Other
  PCs see this one as "Lantern PC", or a name you pick, never your
  computer's own name.
- **Never falls back to unlocked:** if the lock can't start, Link stops and
  offers a bug report that leaves out addresses, keys, codes and PC names.

**Tested for real:** on Dec 16 2026, Lantern Audio on a SteamOS desktop sent
locked test sound over Wi-Fi to a Linux Mint laptop for 4.6 minutes. All
21,312 sound blocks arrived exactly as sent, none were lost, the delay was
43 ms on average, and it sounded smooth. Finding each other and two-way
sound between two copies of Lantern Audio are tested on one PC so far; the
next step is trying them between two real PCs.

**Windows:** a small Lantern Link test app for Windows receives test sound.
It has been tested under Wine only so far, and should work on real Windows;
that will be checked at the end.

For Lantern Audio users, Lantern Link takes the place of Beacn's Link. It's
built from scratch with our own original code, and it's unofficial and not
made by or affiliated with Beacn. It connects Lantern apps to each other.
Details are in [docs/LINK.md](docs/LINK.md). Lantern Link's shared core lives
in its own repo, [Lantern-Link](https://github.com/Fett-Ohart/Lantern-Link);
Lantern Audio keeps a copy of it (see
[crates/LANTERN-LINK-UPSTREAM.md](crates/LANTERN-LINK-UPSTREAM.md)).

## Screenshots

<p align="center">
  <img src="docs/images/screenshots/mixer.png" alt="The Mixer page with nine channels, your mix and stream mix, and the routing grid" width="100%">
</p>

| Mic | Routing |
| --- | --- |
| <img src="docs/images/screenshots/mic.png" alt="Mic page with equaliser, noise gate, compressor and de-esser"> | <img src="docs/images/screenshots/routing.png" alt="Routing page: which channels go to which mix"> |
| **Lantern Link** | **Devices** |
| <img src="docs/images/screenshots/link-home.png" alt="Lantern Link page with a paired streaming PC, set to send the Voice chat mic and play its sound back"> | <img src="docs/images/screenshots/devices.png" alt="Devices page with pretend Mic, Studio and Mix Create"> |
| **Headphones** | **Mic lighting** |
| <img src="docs/images/screenshots/headphones.png" alt="Headphones page with volume, headphone EQ and sound settings"> | <img src="docs/images/screenshots/mic-lighting.png" alt="Mic lighting page with colours and light styles for the Mic"> |

Four looks to pick from in Settings: Midnight (the default), Ember, Daylight
and Console.

<p align="center">
  <img src="docs/images/screenshots/four-looks.png" alt="The Mixer page in the Midnight, Ember, Daylight and Console looks" width="100%">
</p>

All screenshots are taken in demo mode by `lantern-audio selftest`.

## What it does today

- **Mixer:** channels for your mic, chat, music, browser, game, system sounds
  and two extras, with your mix, the stream mix and a routing grid.
- **Mic:** voice settings (equaliser with ready-made starting points, noise
  gate, compressor, de-esser and more) and lighting. "Hear yourself"
  (experimental) records up to 10 seconds of your mic and plays it back on
  your computer's sound, or on the output you pick; the recording stays in memory, is never saved or
  sent, and is wiped when you leave the page. "Start again" (experimental)
  sets the whole voice part in one press, with an undo. "Keep the lights on"
  keeps listening to your mic so its lights don't go off; it's off until you
  turn it on, and nothing it hears is kept.
- **Headphones:** volume, hearing your own mic, balance and a headphone EQ
  with ready-made starting points. "Tuned to your ears" (experimental) is a
  listening test with quiet beeps that adjusts the EQ to how well each ear
  hears; its results stay on your computer. A note shows when a boost gets
  big, and the two ears are kept close to each other in loudness.
- **Routing:** tick a box to send a channel to a mix.
- **Plain help:** settings most people won't know, like the noise gate or
  "Lock the sound", have a small (?) beside them. Point at it, click or tap
  it, or reach it with Tab to read a short explanation.
- **Lantern Link:** send sound to your other PCs and back, as described
  above. It also has a demo with pretend PCs, and a test with the Lantern
  Link test app on a PC somewhere else.
- **Devices:** connected gear shows up by itself when you plug it in, with
  its serial number and firmware version, and you can give it a name. Each
  Mic and Studio's settings are read from it and shown on the Mic and
  Headphones pages, and changes you make are sent to it, each one checked against the device's safe range first. If
  a device doesn't take a change, its old value is put back with a note.
  If a device can't be opened or read, it says why in plain words. So far
  this is tested on simulated devices only.
- **Beacn Mix and Mix Create** (experimental): the device's own screen shows
  Lantern Audio's mixer, four channels at a time, with their names, levels,
  mutes and meters. Turn a knob for the level, press it to mute, and hold it
  for half a second to swap between two listening devices, which each keep
  their own volume. On a Mix Create the buttons under the knobs mute too, the
  mix button picks which mix the knobs turn, the half-moon buttons show the
  next four channels, and the lights follow the channels' colours. The
  Devices page picks which channels are on the knobs, in what order, and
  which stay put on every page. It works while the window is hidden in the
  tray. This has **only been tested on simulated devices**: if a real one's
  screen freezes, close Lantern Audio, unplug the device, plug it back in,
  and please send a bug report. Other apps for it can't use it while Lantern
  Audio is open.
- **Firmware backup** (read-only, on the Devices page): save a copy of a
  device's firmware in a folder you pick, with a checksum and a small info
  file (model, version, date, never your serial number). Lantern Audio reads
  it twice and keeps it only if both reads match, and "Check a backup" tells
  you whether a saved copy is still intact. It never writes to the device and
  never uploads anything. To read it, Lantern Audio switches the device into
  its USB firmware mode for a moment (its sound stops), reads, and switches
  it back, with a Stop button and each step said on screen. Reading from real
  Beacn gear is **experimental**: it hasn't been tested on real devices yet.
  It only sends read requests and the standard USB requests to switch modes
  (never anything that writes), and only to a device whose USB details say it
  can give its firmware back. If a device doesn't come back by itself, unplug
  it, wait a few seconds and plug it back in. If it can't read, it says why
  and changes nothing. Please send what happens through the bug report button.
- **Put a backup back** (very experimental, on the Devices page): writes a
  backup made by Lantern Audio back onto the same model, for example to undo
  an update. It only takes a Lantern Audio backup that still matches its
  checksum and info file, for the same model; it asks before writing; it
  saves what's on the device first; and after writing it reads the device
  back and checks it matches the backup byte for byte. If writing stops part
  way, the device waits in its firmware mode and "Try again" finishes it.
  This has **only been tested on simulated devices**, with made-up firmware.
  On real Beacn gear the button is greyed out until you turn it on through
  three warnings, and it switches off again when Lantern Audio closes. If it
  goes wrong on real gear, your device could stop working.
- **Profiles:** your devices' settings are kept in profiles you can name,
  switch between, back up to one file and restore. When a device is plugged
  back in, it gets the active profile's settings again. A profile can keep
  snapshots, moments to go back to. Profiles also keep
  the mic's mute (the Mic and Studio have no mute of their own to set, so
  Lantern Audio mutes the mic in your computer's sound instead), headphone
  volume and 48V phantom power, with two safeguards: a
  profile that makes your headphones louder raises them a little at a time,
  and one that would turn phantom power on asks first, because some older
  ribbon mics can be harmed by it.
- **Sound devices** (off until you turn them on in Settings): Lantern's
  channels show up as outputs in your desktop's sound settings, and its
  mixes as microphones for voice chat and recording. Routing ticks, faders
  and mutes on the mixer move the real sound straight away, apps can be
  sent into a channel from the mixer's Apps tab, and the System channel can
  be your default output. It's one small file in your home folder, made for
  PipeWire, which most Linux desktops use; turning it off removes the file.
  So far this is tested with a pretend PipeWire and a real PipeWire with
  pretend devices.
- **Meters** show the real sound in each channel, the mic, Your mix and the
  Stream mix, and the Mic page's light ring preview follows your voice. They
  only listen while the Mixer or Mic page is on screen, or while a Mix or Mix
  Create shows them on its own screen (then without the mic, and you can turn
  that off on the Devices page). They only measure how loud the sound is, and
  keep or send nothing. Your desktop may show its "microphone in use" sign while
  they're on screen.
- **Tray icon** like on Windows: closing or minimizing hides the window to the
  tray, and Quit is in the tray menu. Both can be changed in Settings, and
  Lantern Audio can start in the tray when you log in (off unless you turn it
  on), so your settings are put back whenever a device is plugged in.
- **Demo mode** (off unless you turn it on in Settings, or start with
  `lantern-audio demo`) fills every screen with pretend devices and moving
  meters, so you can try everything without any hardware.

## Plans

Real-device support is being built in stages, each one tested on simulated
devices for all four models:

1. **Finding your gear:** plug and unplug, model, serial number and firmware
   version, with a block that keeps anything from ever touching firmware.
2. **Reading settings** from each device (done; Mix settings are kept by
   the app, since the Mix keeps few of its own).
3. **Changing settings**, with safe limits on every value (done for the Mic
   and Studio), and the Mix and Mix Create's knobs, buttons, screen and lights
   (done on simulated ones).
4. **Saving and restoring** profiles, backup to one file, and start at login
   in the tray to keep your settings applied after a reboot or replug (done).
5. **Sound through PipeWire:** Lantern's channels show up as ordinary sound
   devices in your desktop's sound settings, even when the app is closed
   (done).
6. **Meters** from the real sound (done).
7. **Lantern Link with real sound** and proper encrypted pairing (mostly
   done: the lock, finding PCs at home, two-way sound, a clearer test screen
   and a real home test; still to come: trying two-way sound between two
   real PCs).
8. **Packages** that set up device access for you, so nobody needs a
   terminal (mostly done: a .deb and a one-file AppImage with Qt inside both
   build and check out, Arch and Fedora files are written, and when your
   gear is locked the app offers one button, "Allow Lantern Audio to use
   your Beacn gear", that asks for your password and adds the rule; still
   to come: Flathub). See
   [packaging/README.md](packaging/README.md).

Also planned: an optional mic mute hotkey (off by default), a privacy-safe
bug report button for the whole app (Lantern Link has one already), SteamOS Gaming Mode support, two of the
same device at once, Flathub updates and translations.

The app doesn't update firmware, and Beacn's firmware files are never shipped
here. Backups are yours: Lantern Audio never uploads or shares them.

## Known issues

- **Only partly checked on real Beacn gear.** On a real Mic (firmware
  1.2.0.177 and 1.3.2.199) reading, changing and keeping the settings works,
  and so do two of the light styles. The Studio, Mix
  and Mix Create have been tested as simulated devices only.
  Still to check on real gear: everything about the Mix and Mix Create's
  knobs, buttons, screen and lights, the headphone "fx" and "Deep bass" settings,
  the headphone EQ on firmware 1.3.0.0, the listening test, "Hear yourself",
  and whether your desktop shows its
  "microphone in use" sign while the meters are on screen.
- **The first time you turn on a channel extra or the stream limiter**, and
  when Lantern Audio opens or closes after that, that channel's sound can drop
  out for up to about a third of a second. Turning extras on and off after
  that doesn't move the sound.
- **"Remove background noise"** plays that channel 20 ms later (that stays
  until Lantern Audio opens again, even once it's off), and it's only for
  voices: it takes music and game sounds for noise.
- **Surround sound** uses ears measured on a dummy head, so how well you can
  tell front from back differs from person to person. Plain stereo sound
  gains nothing from it and can come out a little quieter, so keep it for
  games with 5.1 or 7.1.
- **"Also plays an input"** may not offer a virtual mic made by another app.
- **Two-way Link between two real PCs isn't tried yet.** It's tested between
  two copies of Lantern Audio on one PC, and one-way sound has worked between
  two real PCs.
- **"Your mix" sent over Link is taken before the Main Out fader and mute,**
  so turning down or muting Main Out doesn't change what the other PC hears.
  This is on purpose for now, but it may surprise you.
- **The AppImage needs a system from 2024 or newer** (glibc 2.39+), so it
  won't start on older systems such as Linux Mint 21.
- **Windows:** there is only the small Lantern Link test app, which receives
  test sound and has been tried under Wine only. The Windows app that sends
  sound isn't started yet.
- Bug checks keep running in rounds, and anything new they find shows up
  here.

## Installing

There is an **early test build**, not a finished release:
[Lantern Audio 0.1.0 (early test build)](https://github.com/Fett-Ohart/Lantern-Audio/releases/tag/v0.1.0-early).
Nothing has been checked on real Beacn gear yet (see
[Known issues](#known-issues)).

- .deb: [lantern-audio_0.1.0_amd64.deb](https://github.com/Fett-Ohart/Lantern-Audio/releases/download/v0.1.0-early/lantern-audio_0.1.0_amd64.deb)
- AppImage: [Lantern_Audio-0.1.0-x86_64.AppImage](https://github.com/Fett-Ohart/Lantern-Audio/releases/download/v0.1.0-early/Lantern_Audio-0.1.0-x86_64.AppImage)
- Checksums: [SHA256SUMS.txt](https://github.com/Fett-Ohart/Lantern-Audio/releases/download/v0.1.0-early/SHA256SUMS.txt)

**The .deb** (Ubuntu 24.04, Linux Mint 22, Debian 13 or newer): double-click
the file. Your software centre opens; press Install and type your password.
It sets up access to your Beacn gear for you.

**The AppImage** (SteamOS and most other desktops): download the file, then
right-click it and choose Properties. Under Permissions, tick "Allow
executing file as program" (in KDE and on SteamOS it's called "Is
executable"). Close the window and double-click the file to start Lantern
Audio. The AppImage needs glibc 2.39 or newer: SteamOS 3.6+, Linux Mint 22+,
Ubuntu 24.04+ or Fedora 40+.

## Running it

The scripts in [packaging/](packaging/README.md) build a .deb and an
AppImage yourself. To build it from source:

```
cargo build --release
./target/release/lantern-audio
```

You need Rust 1.88 or newer, a C++ compiler, and Qt 6 with QML:

- Debian and Ubuntu: `qt6-base-dev qt6-declarative-dev`,
  `qml6-module-qtqml`, `qml6-module-qtqml-models`,
  `qml6-module-qtqml-workerscript`, the `qml6-module-qtquick*` packages,
  `qml6-module-qt-labs-platform` and `qt6-qpa-plugins`
- Fedora: `qt6-qtbase-devel qt6-qtdeclarative-devel`
- Arch: `qt6-base qt6-declarative`

The meters also need PipeWire's development files when building
(`libpipewire-0.3-dev` on Debian and Ubuntu, `pipewire-devel` on Fedora,
`pipewire` on Arch). Without them it still builds and runs, with still
meters. The app opens PipeWire when it runs, so it also starts on a computer
without it.

If a device is found but can't be opened, see `packaging/udev/README.md`.

Command-line tools for testing:

- `lantern-audio list` shows connected devices with model, serial and firmware
- `lantern-audio settings` reads every current setting on a Mic or Studio
- `lantern-audio watch` shows plug and unplug events and Mix dial input
- `lantern-audio demo` opens the window in demo mode
- `lantern-audio selftest` opens the window with pretend devices, clicks
  through every page by itself and reports any problems (the automatic tests
  run it off screen)
- `lantern-link-tester` (in `crates/lantern-link-tester`) is the Lantern Link
  test app; see [docs/LINK-TEST.md](docs/LINK-TEST.md)
- `lantern-audio version` shows which version you have

## Reporting a bug

Please open an issue on this repository and pick **Bug report**. The form asks
for:

- what you did, what you expected and what happened instead;
- your Linux distribution and desktop (for example KDE Plasma on Wayland);
- which Beacn devices you have, if any, and whether demo mode was on;
- the version (`lantern-audio version`) and, if the app crashed, the text it
  printed when started from a terminal.

Please don't attach anything from Beacn's own apps, such as screenshots of
the official app or its files.

If you think you've found a security or privacy problem, please don't post
the details publicly. Open an issue that only says you found one, and we'll
find a private way to talk.

## How to help

Help is welcome, and you don't need Beacn gear for most of it.

- **Try it and report bugs:** demo mode (`lantern-audio demo`) shows every
  screen with pretend devices. If something looks wrong, reads badly or
  doesn't work, open a [bug report](https://github.com/Fett-Ohart/Lantern-Audio/issues/new/choose).
- **Own Beacn gear?** Real-device checks are the biggest gap. Tell us which
  device and firmware you have and what worked or didn't, especially the
  items under [Known issues](#known-issues).
- **Try Lantern Link between two PCs** and tell us how it went (the delay,
  any drop-outs, and your Linux and network setup, without addresses).
- **Code:** pick an open issue or one of the known issues above. Before you
  send a pull request, please run the tests below and
  `cargo clippy --all-targets` and make sure they pass.

A few ground rules:

- Everything here is GPL-3.0-or-later, and anything you send is under the
  same licence.
- No code, artwork, icons, sounds, text or screenshots from Beacn's own apps,
  and nothing taken apart from them.
- Outside libraries are kept inside this repo (vendored), so builds don't
  download code. Please add new ones the same way and list their licences in
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- Use made-up names, addresses and codes in tests, examples and bug reports.

## Tests

`cargo test` runs:

- unit tests for the device interface, the setting list, the pretend
  devices, saved settings, profiles and their backups, the login entry, the
  single-copy check and Lantern Link (the lock, pairing, wrong codes,
  strangers kept out, lost, swapped and doubled sound blocks, delay, clock
  matching, the adaptive buffer with a pretend stalling Wi-Fi, finding PCs at
  home, the four ways and three mixes, and pairing again by itself after a
  restart);
- two separate copies of the app pairing and sending sound to each other;
- `lantern-audio selftest`, which opens the real window off screen and clicks
  through every page in every look (about 600 checks, with a pretend
  PipeWire for the sound devices and a pretend second PC for Lantern Link);
- `tests/tray_check.py`, which talks to the tray icon the same way KDE does
  (needs `dbus-run-session`, `xvfb-run` and the Python `dbus-next` package;
  skipped with a note if they're missing).

One more check is run by hand, with `sh tests/pipewire_check.sh`. It starts
a private PipeWire with pretend sound cards, loads Lantern's sound devices
and checks what the desktop sees, that routing, faders, apps and the default
output change live, and that the meters hear a test tone in the right
channel (needs `pipewire`, `wireplumber`, `pipewire-pulse` and `pactl`; it
never touches your own sound).

## License

Copyright (C) 2026 Lantern Audio contributors (listed in `AUTHORS`).

Lantern Audio is free software: you can share and change it under the terms
of the GNU General Public License, version 3 or (at your option) any later
version. See `LICENSE`.

Some parts come from other projects and keep their own licenses, all of which
fit with the GPL. They are listed in `THIRD_PARTY_NOTICES.md`:

- [beacn-lib](https://github.com/beacn-on-linux/beacn-lib) by Craig McLure
  (MIT), the device protocol, in `crates/beacn-lib`
- [CXX-Qt](https://github.com/KDAB/cxx-qt) by KDAB and
  [CXX](https://github.com/dtolnay/cxx) by David Tolnay (MIT OR Apache-2.0),
  in `crates/cxx-qt` and `crates/cxx`
- [snow](https://github.com/mcginty/snow) (Noise) and
  [spake2](https://github.com/RustCrypto/PAKEs) (MIT OR Apache-2.0), Lantern
  Link's lock, in `crates/snow` and `crates/spake2`
- Solar icons by 480 Design (CC BY 4.0); the credit line is at the bottom of
  the Settings page
- Manrope font (SIL Open Font License 1.1)
- Qt 6 (LGPL-3.0) comes from your Linux distribution and is not copied into
  this repo or the .deb, Arch and Fedora packages; the AppImage includes it,
  with the LGPL-3.0 text, where to get Qt's source, and how to swap in your
  own Qt (see `usr/share/doc/lantern-audio/licenses/qt` inside it)

Every package ships these license texts in its documentation folder
(`/usr/share/doc/lantern-audio`, or `/usr/share/licenses/lantern-audio` on
Arch), including every Rust library's in `licenses/rust-crates.txt`.

Outside libraries that do real work for the app are copied into `crates/`
with their license and an `UPSTREAM.md` saying where they came from and what
we changed, so we can fix and update them ourselves. The surround sound's ear data in
`assets/surround` is from the University of York's SADIE II Database
(Apache-2.0).

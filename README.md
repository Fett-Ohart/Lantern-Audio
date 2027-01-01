<p align="center">
  <img src="docs/images/banner.png" alt="Lantern Audio: unofficial native Linux app for Beacn audio gear" width="100%">
</p>

# Lantern Audio

A free, native Linux app for Beacn audio gear: the **Beacn Mic**, **Beacn
Studio**, **Beacn Mix** and **Beacn Mix Create**. It is built with Qt 6 and
Rust, made for KDE Plasma and other Linux desktops on Wayland or X11 (SteamOS
desktop mode included). It works with [any other mic or headset](#any-mic-or-headset)
too. It opens in a simple view for anyone who just wants
to turn things up and down, with everything else one press away.

> **Still on the 0.1.0 download?** Please update to
> [0.1.1](https://github.com/Fett-Ohart/Lantern-Audio/releases/tag/v0.1.1-early).
> In 0.1.0, switching on "Add Lantern Audio's channels" stops the sound on
> many PCs. If that happened to you, the 0.1.1 page says how to get your sound
> back.

**New in 1.0:**

- **A whole new look.** Slide a lantern to make a sound louder or quieter.
  Every page from before is one press away under "Advanced", except firmware
  backup.
- **Help with your mic in plain words**, and a 30-second check that suggests
  settings you can keep or undo.
- **Video and files between your PCs**, next to the sound.
- **The Beacn Mix is confirmed on a real one**, after the Beacn Mic.
- **Update your Beacn device's firmware from Linux.** Done for real on a Beacn
  Mix (see [Firmware updates](#firmware-updates)).

<p align="center">
  <img src="docs/images/screenshots/simple-sound.png" alt="The Simple view: a lantern for every kind of sound, with the apps playing under it" width="85%">
</p>

It comes with **Lantern Link**, our own product for sending sound, video and
files privately between your PCs, built right into the app with nothing extra to
install on Linux.

> **Unofficial.** Lantern Audio is an independent project. It is not made by,
> approved by or affiliated with Beacn. "Beacn" is only used to say which
> hardware it works with. No code, artwork, icons, sounds or text from
> Beacn's own apps are in this project, and the screenshots below are of
> Lantern Audio itself.

> **Tried on the real thing:** Beacn Mic and Beacn Mix.
> **Only simulated so far:** Beacn Studio and Mix Create. They should work.
> If something doesn't, [open an issue](https://github.com/Fett-Ohart/Lantern-Audio/issues)
> or [write to us](https://runepaw.games/contact/) and we'll fix it.
> **Not tried yet:** the new Beacn Headset. Lantern doesn't know its special
> settings. It should still play, and work as [any other mic](#any-mic-or-headset)
> does, but we haven't tried that.
> Got $1,000 lying around? We'll happily buy the rest and test them ourselves.

Every screen works in demo mode too, without any gear. See [Known issues](#known-issues) for what's still
open, and [How to help](#how-to-help) if you'd like to pitch in.

## Any mic or headset

You don't need Beacn gear to use Lantern Audio. Every headset, speaker or
sound card your computer plays to works with the mixer, and from 1.1 on any
microphone your computer has can be your mic: a wireless headset's, a USB mic,
a webcam's.

- **Pick it once** under "My mic" (or on the Mic or Devices page). Lantern
  doesn't listen to any mic before you pick it, and never swaps to another by
  itself when yours is unplugged.
- **The same help and the same settings:** "Check my mic for me", background
  noise removal, noise gate, a nine-band equalizer, compressor, softer S
  sounds, warmth and sparkle, profiles, mute keys, and hearing it back.
- **Your computer does the work** on your voice, where a Beacn Mic or Studio
  does it inside. So it only happens while Lantern Audio is running; without
  it your voice comes through plain. If you hear yourself live, it's a tiny
  bit late.
- **If your mic is muted in the computer's own sound settings,** Lantern says
  so and can turn it on.
- **What it can't do:** a headset's own lights, buttons, battery and special
  modes. Those need each maker's own way of talking to it, so we'd add them
  only for gear we can try.

## Handy extras

- **Two of the same device:** each keeps its own settings and says which one
  it is. If Lantern Audio met them the wrong way round, one press swaps them.
- **Shortcut keys:** mute the mic or any mixer channel, change your listening
  volume, swap listening devices, load a profile, switch a Mix Create's knobs
  between Your mix and the Stream mix, turn the page on a Mix or Mix Create, mute what Lantern Link sends or plays,
  or save the instant replay, from any app. Press "Set a key" in
  Settings (or beside "Mute my mic"), then the key. Desktops that look after
  such keys themselves ask you in a window of their own; on others with X11,
  such as Linux Mint, Lantern Audio listens for just the keys you picked.
- **For scripts and button boxes:** turn on "Let other programs on this PC
  control Lantern Audio" in Settings, then `lantern-audio do mic toggle`.
  `lantern-audio do help` lists the rest. It works only for you, on this PC,
  and never over the network.
- **Mute from the tray:** right-click Lantern's icon for "Mute my mic". The
  icon is crossed out while your mic is muted. A muted mic stays muted when
  Lantern closes, so closing it asks first whether to turn the mic back on
  (not when you log out), and the next start tells you if it's still muted.
- **A mixer that starts small:** Main Out, System, Mic and Game. Add a
  channel when you want one (a name, then the apps or the input for it), up to
  nine in all, drag them into any order, and take them away again.
  Lantern asks first if a channel's apps would then be heard by your stream or
  voice chat. After an update only these four show too;
  your other channels keep working, and Lantern says so when something plays
  in one that isn't shown.
- **See which app is making the sound:** every app in the list has a bar that
  moves with it, next to its own loudness and mute. Your computer remembers
  those for the app; the channel's fader comes on top.
- **"Check my mic for me":** be quiet, type, talk. In about 30 seconds Lantern
  says what it would change and why, you hear before and after, and nothing
  stays unless you keep it.
- **Sorting new apps into channels** by what they are: Windows games to Game, and
  voice chat, music and browsers to Chat, Music and Browser once you add those.
  On from the start if you're new; if you come from an older version, turn it on
  in Settings. Moving one yourself always wins, and Lantern doesn't know every
  app: many games made for Linux you still move once yourself.
- **Keep my mic's level**, for when other apps keep turning it down, and a
  guide that says whether your voice is loud enough.
- **How everything sounds to you,** with one choice for any headphones or
  speakers: Normal, More bass, Clearer voices, Brighter, Softer or Less boom.
  A slider sets how much of it, and a switch lets you compare. Only you hear
  it (streams, voice chat and recordings stay as they are), it never makes
  things louder, and it works while Lantern Audio is running. If your Beacn
  device's own headphone EQ is on as well, Lantern says so.
- **Extras for each channel** (Channels page): a six-band equalizer, a noise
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
- **Other inputs:** play a capture card or a second mic into a channel.
- **Recording and sounds:** each channel into its own sound file, an instant
  replay of the last 30 seconds to 5 minutes, eight sound buttons, and a bleep to cover a
  word. Nothing records until you turn it on, it shows on every page while
  it's on, and recordings stay on your computer.
- **A bug report you can read first:** it's only ever copied by you, never
  sent, and leaves out serial numbers, addresses and names.

Of these extras, "Keep my mic's level", mixer setups, recording and the instant
replay have been tried on a real PC with a real Beacn Mic. The others are mostly
tested with simulated devices and a test sound system.

**Picking this up or building it?** [STATUS.md](STATUS.md) says what works,
what's broken, what's next and how to build it.

## Lantern Link

Lantern Link is its own product: a private, locked way to send sound, video and files between
your PCs, for example from the PC with your Beacn gear to a streaming PC, and
back the other way too. It's made for Lantern Audio and comes built into it.
It's also designed to work on its own for other uses: the standalone
Lantern Link app has its own page,
[Lantern-Link](https://github.com/Fett-Ohart/Lantern-Link).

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
  needs Lantern's sound devices turned on in Settings). "Off" ends the
  connection to that one PC, and it stays paired for next time.
- **Heard where you listen:** sound from another PC plays on the device you
  listen on, with its own volume and mute, and is never sent back to the PC
  it came from. It also shows up as its own sound device, so OBS or your
  voice chat app can use it like a mic.
- **Careful with your ears:** if what arrives is suddenly much louder than
  before, it comes up over a second or so instead of all at once, and Lantern
  Link stops playing it if it stays far too loud. One press plays it again.
- **Video too:** show a screen, one window or a camera to a paired PC. Nothing
  is sent until you press Start showing and someone there presses Watch. A red
  bar and a red dot on the tray icon show the whole time it's on, and video is
  always locked. What another PC shows opens in a window of its own, and OBS
  can use it like a camera. How it works and what it promises is in
  [docs/VIDEO.md](docs/VIDEO.md).
- **Files as well:** press Send files, or drop them on a paired PC's card, any
  size, straight to that PC and always locked. Nothing is saved until someone
  there presses Save. They go into "Lantern Link" in Downloads or a folder you
  pick (on the Other PCs page, in Advanced), sound and video go first, and names stay hidden while the PC that gets
  them shows its screen. See [docs/FILES.md](docs/FILES.md).
- **See how it's doing:** the delay right now and moving bars for each PC.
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
43 ms on average, and it sounded smooth. On Dec 25 2026 a Linux Mint PC with
Lantern Audio and a Windows laptop with the Lantern Link app found each other,
paired, and sent music over Wi-Fi. That try also showed what needed repair,
and those repairs are in this version, tested on one PC so far.
On Dec 26 2026 the standalone Lantern Link app showed screens between that
Linux PC and that Windows laptop, both ways, up to 1080p at 60 pictures a
second, and also over the internet. Lantern Audio uses the same video parts.
Not tried yet: packing video on a real graphics card.

**Windows:** the standalone Lantern Link app for Windows is on
[its own page](https://github.com/Fett-Ohart/Lantern-Link/releases).

For Lantern Audio users, Lantern Link takes the place of Beacn's Link. It's
built from scratch with our own original code, and it's unofficial and not
made by or affiliated with Beacn. It connects Lantern apps to each other.
Details are in [docs/LINK.md](docs/LINK.md). Lantern Link's shared core lives
in its own repo, [Lantern-Link](https://github.com/Fett-Ohart/Lantern-Link);
Lantern Audio keeps a copy of it (see
[crates/LANTERN-LINK-UPSTREAM.md](crates/LANTERN-LINK-UPSTREAM.md)).

## Screenshots

| My mic (Simple) | Mic (Advanced) |
| --- | --- |
| <img src="docs/images/screenshots/simple-mic.png" alt="Simple's mic page: pick what bothers you, such as a loud keyboard, move one slider, listen to yourself"> | <img src="docs/images/screenshots/mic.png" alt="Advanced's Mic page, with every part named for what it does"> |
| **Mixer** | **Who hears what** |
| <img src="docs/images/screenshots/mixer.png" alt="The Mixer page with four channels to start with, a place to add more, and every playing app with a moving bar"> | <img src="docs/images/screenshots/who-hears-what.png" alt="A map with lines from every channel to who hears it"> |
| **Channels** | **Devices** |
| <img src="docs/images/screenshots/channels.png" alt="The Channels page with one channel's name, color, loudness and apps"> | <img src="docs/images/screenshots/devices.png" alt="The Devices page with a pretend Mic, Studio and Mix Create"> |
| **Headphones** | **Mic lighting** |
| <img src="docs/images/screenshots/headphones.png" alt="The Headphones page with loudness, ear tuning and an equalizer"> | <img src="docs/images/screenshots/mic-lighting.png" alt="Mic lighting page with colors and light styles for the Mic"> |

Five looks to pick from in Settings: Lantern (the default for new people),
Midnight, Ember, Daylight and Console. If you picked one before, you keep it.

<p align="center">
  <img src="docs/images/screenshots/five-looks.png" alt="One window in five looks from left to right: Lantern, Midnight, Ember, Daylight and Console" width="100%">
</p>

All screenshots are taken in demo mode, with pretend apps and gear.

## What it does today

- **Simple and Advanced:** Lantern opens in Simple, with a few pages in plain
  words. Every kind of sound is a lantern you slide up or down (or a line in
  a list), with buttons for who hears it and the apps playing in it. "My mic"
  starts from what bothers you, such as "My P's and B's pop", and brings up
  the one slider that helps, so you set it by ear and can undo it. "Other
  PCs" links your PCs, and Settings has the looks and three text sizes.
  Advanced, at the top of the window, has every page listed below. Both work
  on the same sound and the same settings, so changing over changes nothing
  else, and Lantern remembers which one you like.
- **Mixer:** starts with Main Out, System, Mic and Game, and grows to nine
  channels as you add them, with your mix, the stream mix, the apps playing now
  and ticks for who hears each channel.
- **Mic:** voice settings and lighting. Every part says what it's for, with
  its usual name under it: "Static and hum" (noise removal), "Keyboard
  between words" (noise gate), "Even out loud and quiet" (compressor),
  "Sharp S sounds" (de-esser) and more, and an equalizer with ready-made
  starting points. "Hear yourself"
  records up to 10 seconds of your mic and plays it back on
  your computer's sound, or on the output you pick, as loud as the Mixer's Mic
  slider sends it to other people; the recording stays in memory, is never saved or
  sent, and is wiped when you leave the page. "Start again"
  sets the whole voice part in one press, with an undo. "Keep the lights on"
  keeps listening to your mic so its lights don't go off; it's off until you
  turn it on, and nothing it hears is kept.
- **Headphones:** volume, hearing your own mic, balance and the device's
  own headphone EQ (for headphones plugged into it) with ready-made starting
  points. "Tuned to your ears" (experimental) is a
  listening test with quiet beeps that adjusts the EQ to how well each ear
  hears; its results stay on your computer. A note shows when a boost gets
  big, and the two ears are kept close to each other in loudness.
- **Who hears what:** a map with a line from every channel to who hears it:
  you, your stream, your voice chat, a recording. Press a channel, then
  press who should hear it, or switch to plain tick boxes.
- **Plain help:** settings most people won't know, like the noise gate or
  "Lock the sound", have a small (?) beside them. Point at it, click or tap
  it, or reach it with Tab to read a short explanation.
- **Lantern Link:** send sound, video and files to your other PCs and back, as described
  above. It also has a demo with pretend PCs, and a test with the Lantern
  Link test app on a PC somewhere else.
- **Devices:** connected gear shows up by itself when you plug it in, with
  its serial number and firmware version, and you can give it a name. Each
  Mic and Studio's settings are read from it and shown on the Mic and
  Headphones pages, and changes you make are sent to it, each one checked against the device's safe range first. If
  a device doesn't take a change, its old value is put back with a note.
  If a device can't be opened or read, it says why in plain words. This is
  tested on a real Mic, and on a simulated Studio.
- **Beacn Mix and Mix Create** (the Mix Create is experimental): the device's own screen shows
  Lantern Audio's mixer, four channels at a time, with their names, levels,
  mutes and meters. Turn a knob for the level, press it to mute, and hold it
  for half a second to swap between two listening devices, which each keep
  their own volume. On a Mix Create the buttons under the knobs mute too, the
  mix button picks which mix the knobs turn, the half-moon buttons show the
  next four channels, and the lights follow the channels' colors. The
  Devices page picks which channels are on the knobs, in what order, and
  which stay put on every page; "Same as the Mixer page" puts them back in
  that page's order. On a Mix, which has no buttons for it, more than four
  channels make pages too: keys such as Ctrl+Alt+1, 2 and 3 turn them from any
  program, in the top row or on the number pad (set them beside the channel
  list on the Devices page or in Simple's "My mixer"), and the screen says for
  a moment which page it is.
  It works while the window is hidden in the
  tray. When Lantern Audio starts or the device is plugged in, a little lantern
  drops onto the screen, gulps down a flame, lights up and fades into the
  mixer; pressing or turning a knob skips it (drawn by Lantern Audio
  itself; the device's own start-up picture and firmware are left alone). It
  can be switched off on the Devices page. The Mix is **tried on a real one**, the Mix Create only on a
  simulated one. If a screen freezes, close Lantern Audio, unplug the device, plug it back in,
  and please send a bug report. Other apps for it can't use it while Lantern
  Audio is open.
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
- **Sound devices:** the first time it opens, Lantern Audio asks whether it
  should look after your computer's sound. Say yes and it sets everything up,
  plays three notes to check, and puts it all back if you heard nothing. Say
  "Not now" and nothing changes; it's in Settings for later. Lantern's
  channels show up as outputs in your desktop's sound settings, and its
  mixes as microphones for voice chat and recording. The ticks under Who hears
  what, faders and mutes on the mixer move the real sound straight away, apps can be
  sent into a channel from the mixer's list of apps, and the System channel can
  be your default output. It's a few small files in your home folder, made
  for PipeWire, which most Linux desktops use; turning it off removes them.
  It keeps working while Lantern Audio is closed, and removing the .deb, Arch
  or Fedora package puts your sound back as it was, for everyone with a normal
  account on the computer. If the headphones you listen on are unplugged, the
  sound moves to the next device, quieter at first, instead of going silent.
  (On systems with WirePlumber 0.5 or newer, such as recent Fedora and Arch,
  only while Lantern Audio is open.)
- **Meters** show the real sound in each channel, the mic, Your mix and the
  Stream mix, and the Mic page's light ring preview follows your voice. They
  only listen while a page that shows them is on screen (Sound and My mic in
  Simple; Mixer, Mic and the listening test in Advanced) and for a few seconds
  after, or while a Mix or Mix Create shows them on its own screen. For the
  mic's bar there Lantern listens to the mic all the time, so your desktop may
  show it as in use; you can turn that off on the Devices page or on "My
  mixer". They only measure how loud the sound is, and
  keep or send nothing. Your desktop may show its "microphone in use" sign while
  they're on screen.
- **Tray icon** like on Windows: closing or minimizing hides the window to the
  tray, and Quit is in the tray menu. Both can be changed in Settings, and
  Lantern Audio can start in the tray when you log in (off unless you turn it
  on, or say yes to the first question about sound), so your settings are put back whenever a device is plugged in.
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
   (done; the Mix on a real one, the Mix Create on a simulated one).
4. **Saving and restoring** profiles, backup to one file, and start at login
   in the tray to keep your settings applied after a reboot or replug (done).
5. **Sound through PipeWire:** Lantern's channels show up as ordinary sound
   devices in your desktop's sound settings, even when the app is closed
   (done).
6. **Meters** from the real sound (done).
7. **Lantern Link with real sound** and proper encrypted pairing (done: the lock, finding PCs at home, two-way sound, a clearer test screen,
   a real home test, and two-way sound between a Linux PC and a Windows laptop,
   video and files).
8. **Packages** that set up device access for you, so nobody needs a
   terminal (done: a .deb and a one-file AppImage with Qt inside both
   build and check out, Arch and Fedora files are written, and when your
   gear is locked the app offers one button, "Allow Lantern Audio to use
   your Beacn gear", that asks for your password and adds the rule. From
   1.0 on, the .deb is made to get its updates through your system's own
   updater, see [packaging/apt](packaging/apt/README.md)). See
   [packaging/README.md](packaging/README.md).

Also planned: SteamOS Gaming Mode support and translations.

## Firmware updates

On the Devices page each device says "Up to date" or has an "Update firmware"
button, going by a list of Beacn's versions that comes with Lantern Audio.
"Update firmware" updates a device with Beacn's own app.
Lantern Audio downloads that app from Beacn, runs it out of sight, answers its
questions (no to sending reports), presses Continue, and deletes it afterwards.
If anything looks different than it should, it stops before the update, and you
can press the buttons yourself instead. Nothing is sent to us: there's a report
you can look through and send if you like.

- **Done for real on a Beacn Mix so far** (December 26, 2026, firmware 1.2.0.83
  to 1.2.1.84, about two minutes). On a Mic, Studio or Mix Create
  nobody has tried it yet, and Lantern Audio says so first.
- **It usually takes about 2 minutes,** and the writing itself only a few
  seconds (measured on a Beacn Mix). The download comes on top, about 410 MB
  with Beacn's app.
- **There's no way back to the old firmware,** and an update that goes wrong can
  leave a device without working firmware. Beacn's own app on Windows is the
  way to repair that.
- Lantern Audio only presses Continue when your device's firmware is older than
  the newest it knows. If Beacn's app offers something else, it stops and you
  decide.
- Only one Beacn device may be plugged in, which it checks before downloading
  anything. Your settings are saved first and
  put back.
- Beacn's app and its firmware files are never shipped here. The part that runs
  a Mac program on Linux is [Darling](https://www.darlinghq.org), free software,
  downloaded when you need it and
  deleted afterwards. Its [own release page](https://github.com/Fett-Ohart/Lantern-Audio/releases/tag/helper-1)
  has the licenses and the source.

## Known issues

- **Only partly checked on real Beacn gear.** On a real Mic (firmware
  1.2.0.177 and 1.3.2.199) reading, changing and keeping the settings works,
  and so do two of the light styles. On a real
  Mix (firmware 1.2.0.83 and 1.2.1.84) the screen, the knobs and their mutes work. The
  Studio and Mix Create have been tested as simulated devices only.
  Still to check on real gear: everything about the Mix Create's
  knobs, buttons, screen and lights, the headphone "fx" and "Deep bass" settings,
  the headphone EQ on firmware 1.3.0.0, the listening test,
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
- **On a Mic or Studio with firmware older than 1.3.0,** moving "Low boost"
  and "Deep bass" may change the sound only a little.
- **"Your mix" sent over Link is taken before the Main Out fader and mute,**
  so turning down or muting Main Out doesn't change what the other PC hears.
  This is on purpose for now, but it may surprise you.
- **The AppImage needs a system from 2024 or newer** (glibc 2.39+), so it
  won't start on older systems such as Linux Mint 21.
- **An AppImage can't tidy up after itself.** Before you delete it, press
  "Put my sound back" in Settings.
- **Windows:** Lantern Audio itself is for Linux only. For a Windows PC there
  is the standalone Lantern Link app.
- Bug checks keep running in rounds, and anything new they find shows up
  here.

## Installing

Download it from the
[Releases page](https://github.com/Fett-Ohart/Lantern-Audio/releases/latest):
the .deb for Linux Mint, Ubuntu and Debian, or the AppImage for most others.
SHA256SUMS there has the checksums. What has been tried on real gear and what
hasn't is under [Known issues](#known-issues).

**The .deb** (Ubuntu 24.04, Linux Mint 22, Debian 13 or newer): double-click
the file. Your software center opens; press Install and type your password.
It sets up access to your Beacn gear for you. New versions then show up in
your Update Manager.

**With apt** (the same systems, also in one go in a terminal):

```
sudo wget -qO /etc/apt/sources.list.d/lantern.sources https://fett-ohart.github.io/Lantern-Audio/apt/lantern.sources
sudo apt-get update
sudo apt-get install lantern-audio
```

**Arch Linux** (not SteamOS: take the AppImage there). There's no ready-made
package yet, so your PC builds one from the newest published version. That took
about 15 minutes on a PC with 4 processor cores. Copy this into a terminal, as
yourself and not as root:

```
sudo pacman -Syu --needed base-devel
mkdir -p ~/lantern-audio
cd ~/lantern-audio
curl -fLO https://raw.githubusercontent.com/Fett-Ohart/Lantern-Audio/main/packaging/arch/PKGBUILD
curl -fLO https://raw.githubusercontent.com/Fett-Ohart/Lantern-Audio/main/packaging/arch/lantern-audio.install
makepkg -sic
```

It asks for your password for the parts the build needs, and again at the end
to install Lantern Audio. Then it's in your app menu. If your Beacn gear was
plugged in already, unplug it and plug it back in once.

- **Update:** quit Lantern Audio from its tray icon and run the same lines again.
  `pacman -Syu` alone doesn't bring new versions of it.
- **Remove:** `sudo pacman -R lantern-audio`. That also puts your computer's sound
  back as it was before.

**The AppImage** (SteamOS and most other desktops): download the file, then
right-click it and choose Properties. Under Permissions, tick "Allow
executing file as program" (in KDE and on SteamOS it's called "Is
executable"). Close the window and double-click the file to start Lantern
Audio. The AppImage needs glibc 2.39 or newer: SteamOS 3.6+, Linux Mint 22+,
Ubuntu 24.04+ or Fedora 40+.

### On PawOS

PawOS is Rune Paw Games' own system for Windows programs. The channels, the mixer
and the mixes work there without a driver, because PawOS's sound engine makes
them itself. So far that's tried in a virtual PC only, and there's no download
yet. [How to build it](packaging/pawos/README.md). Beacn gear hasn't been tried on
PawOS at all. On Microsoft's Windows the channels don't work.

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

Lantern Link's video is built from the copies in `crates`, which also takes a
C compiler, make, perl and nasm. With VA-API's development files, 2.20 or newer
(`libva-dev`, `libva-devel` or `libva`), it can pack video on AMD and Intel
graphics cards; without them the processor does it.

If a device is found but can't be opened, see `packaging/udev/README.md`.

Command-line tools for testing:

- `lantern-audio list` shows connected devices with model, serial and firmware
- `lantern-audio settings` reads every current setting on a Mic or Studio
- `lantern-audio watch` shows plug and unplug events and Mix dial input
- `lantern-audio demo` opens the window in demo mode
- `lantern-audio selftest` opens the window with pretend devices, clicks
  through every page by itself and reports any problems (the automatic tests
  run it off screen). With `LANTERN_SELFTEST_VIEW=simple` it goes through the
  Simple view instead
- `lantern-link-tester` (in `crates/lantern-link-tester`) is the Lantern Link
  test app; see [docs/LINK-TEST.md](docs/LINK-TEST.md)
- `lantern-audio put-back` puts your computer's sound back as it was before
  Lantern Audio (removing a package does this by itself)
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
  same license.
- No code, artwork, icons, sounds, text or screenshots from Beacn's own apps,
  and nothing taken apart from them.
- Outside libraries are kept inside this repo (vendored), so builds don't
  download code. Please add new ones the same way and list their licenses in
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
  through every page in every look (over 1,400 checks, and 300 more for the Simple view, with a pretend
  PipeWire for the sound devices and a pretend second PC for Lantern Link);
- `tests/tray_check.py`, which talks to the tray icon the same way KDE does
  (needs `dbus-run-session`, `xvfb-run` and the Python `dbus-next` package;
  skipped with a note if they're missing).

Four more checks are run by hand. `sh tests/guard_check.sh` unplugs and
replugs pretend headphones and checks that sound moves over quietly and comes
back (needs WirePlumber 0.4). The second is `sh tests/pipewire_check.sh`. It starts
a private PipeWire with pretend sound cards, loads Lantern's sound devices
and checks what the desktop sees, that routing, faders, apps and the default
output change live, and that the meters hear a test tone in the right
channel (needs `pipewire`, `wireplumber`, `pipewire-pulse` and `pactl`; it
never touches your own sound). The third,
`sh tests/goes_first_check.sh`, checks
that sound goes before other work even where the desktop's portal refuses it
(needs root, in a container say). The fourth, `sh tests/apt_source_check.sh`,
tries Lantern's own package source with stand-in packages (see
[packaging/apt](packaging/apt/README.md)).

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

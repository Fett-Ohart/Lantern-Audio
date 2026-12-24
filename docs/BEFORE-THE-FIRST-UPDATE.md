# Before the first firmware update on real hardware

Written on December 24, 2026 by a Claude from another of the owner's projects,
because the owner asked for it. It comes from reading the code (commit 61599cd),
not from testing: nothing here was run, and no Beacn gear was involved. It
doesn't replace what is already planned here. Where the owner or newer code
says otherwise, they win.

## Checklist, in this order

1. **Only read first.** The device is found, has the right name and serial, and
   its settings look sensible. Do this for a while before anything else.
2. **Copy the firmware at least twice and compare.** Make two separate backups
   and compare their `firmware.sha256` files. If they aren't identical, or if
   no backup can be made at all, don't update. (One backup already reads twice
   and compares, `firmware_backup.rs:505`. A second one after unplugging and
   plugging in again also catches a fault that both reads share.)
3. **Know the way back before you need it.** Does the device have a recovery
   mode? Can Beacn's own app on a Windows PC or a Mac repair it, and is such a
   computer at hand? If nobody knows, leave the update for last.
4. **Wear out the new USB support with harmless reads first.** Many long reads
   through Darling, hundreds rather than ten, with no drop and no difference.
   Nothing else plugged into USB, no hub, laptop on its charger, and the
   computer kept from going to sleep.
5. **Fetch the installer fresh from Beacn's own address** and check it. Never
   keep it or pass it on.
6. **Say it plainly on screen the whole time:** updating, how far, "don't
   unplug it".
7. **Clean up only once the device is back and reports the new version.** Keep
   the log. If anything went wrong, delete nothing: that folder is the only
   evidence of what happened.

## What the code does about it today

Already there: the two reads and the compare (2), a fixed https address and no
kept installer (5), the words and the bar (6), and the version check before
"Done" (7). The update can't reach a device yet either: `HELPER_KIT` is `None`
(`src/fw_update.rs:271`), and pressing Update in Beacn's app isn't written
(`src/firmware_update.rs:255`).

Worth settling before that last part is written or switched on:

- **The update makes no backup.** The plan at the top of `src/fw_update.rs`
  has it as step 2, but the real job is made with `backup: None`
  (`src/firmware_update.rs:333`), which skips it without a word. Until it is
  connected, make the backups by hand first.
- **A failed update deletes its own evidence.** `run()` always removes the work
  folder (`src/fw_update.rs:640`, and `Drop` at line 522), and `darling.log` is
  inside it. This also happens after "hasn't come back". Copy at least that log
  somewhere safe first.
- **An error can end Beacn's app in the middle of writing.** Dropping
  `HiddenSession` stops Darling and everything in it
  (`src/fw_darling.rs:222`). That is right before writing starts. Once
  `Step::Update` has begun, an early `return Err(...)`, a time limit or a `?`
  in the driver would cut the update off halfway. From there on it should wait
  for Beacn's app to finish. The device may also vanish and come back while it
  restarts, so "unplugged" (`present()`) mustn't stop anything in that phase.
- **"Nothing was changed" can become untrue.** Several messages in
  `Fail::message` say it (`src/fw_update.rs:164`), such as the ones for
  `Helper`, `Io`, `NoSpace` and `Unplugged`. After writing has begun they need
  other words: leave it plugged in, and what to do next.
- **Closing the window ends Lantern Audio during an update too.** `onClosing` in
  `qml/Main.qml:183` has no check for a running one, only the words on screen ask
  for it.
- **Nothing keeps the computer awake.** I found no sleep or suspend inhibitor
  anywhere in the code. Until there is one, switch automatic sleep off by hand
  and leave the lid open.
- **The installer is checked by size and by the app's name, not by its
  signature** (`sha256: None` at `src/fw_update.rs:266`, and `check_beacn_app`,
  `src/fw_unpack.rs:528`). The address names one version, 1.4.5.6, so a fixed
  checksum may be possible if Beacn leaves that file as it is.

## Finding out what the USB support still lacks

Added on December 24, 2026, also at the owner's request. This is our own view,
not a lawyer's.

- **Aim at the missing macOS call.** Find out which call Beacn's app makes that
  Darling doesn't answer properly, then make it behave the way Apple documents
  it. That only makes the Mac layer more complete. What the app says to the
  microphone stays Beacn's business.
- **Look at Beacn's licence terms before recording USB traffic.** Watching your
  own device so that it works on another system is common in the Linux world,
  but it can count as a mild form of reverse engineering, and the terms of their
  software may say something about it.
- **Record recognizing first, and only that.** The first recording is a session
  in which the software just finds the microphone: open it, wait until the
  device shows up, close it. Don't press Update in that session. It is
  probably enough to see where things get stuck.
- **Write down how each thing was found**, in [HOW-WE-FOUND-IT.md](HOW-WE-FOUND-IT.md).

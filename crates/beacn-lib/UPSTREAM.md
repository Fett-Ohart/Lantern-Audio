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
- src/audio/messages/mod.rs (December 16, 2026): added `Message::is_valid_for(device_type, version)`, so the app can tell ahead of time which settings a device and firmware have, using the same checks the library makes before sending. `Message::is_device_message_set` is now public too, so the app can check that a change is a change. Nothing else changed in how messages are built or read.
- src/sim.rs (December 16, 2026): simulated Mics and Studios now hold settings and answer reads like the real devices (the key, then 0xa4 and the four value bytes; a setting it never held reads as zeros). Tests can turn a setting on the "device" itself, count reads, and make reads come back unreadable or never answered. A setting change is stored only if the packet guard let it through, and headphone balance is stored as a whole number, as the library reads it. Tests cover reads, unreadable and unanswered reads, and that changes are refused before they leave the computer while the guard is read-only. They can also be told to ignore changes, as a device that doesn't take a change would.
- src/sim.rs (December 16, 2026): simulated devices can give back a made-up firmware image for testing Lantern Audio's read-only firmware backup. The image starts with a plain line saying it is simulated and not real firmware, and is worked out from the model and version; it is not Beacn firmware and holds nothing from it. Reading it sends no packets to the simulated device. Tests can make the read fail part way, come back cut short, or come back different every time, as a bad cable might. Nothing here reads firmware from real hardware.
- src/lib.rs (December 16, 2026): `pub use nusb;` so Lantern Audio's experimental read-only firmware backup can send its DFU requests (the two reads, GETSTATUS and UPLOAD, plus DETACH and a USB reset to switch a device into firmware mode and back, which the project owner said yes to on December 16, 2026) through the same nusb version. Nothing in the library itself changed; none of these go through the library's packet guard, which stays as strict as before.
- src/sim.rs (December 16, 2026, later): simulated devices can pretend to switch into firmware mode and back for Lantern Audio's firmware backup tests. `SimDevice::spec()` gives what's needed to plug the same device in again (settings included), and `read_firmware_in_firmware_mode()` gives the made-up image while it is off the normal bus. New faults: the switch is refused, ignored, never comes back, or the device drops off part way through a read. Still nothing from real firmware.
- src/sim.rs (December 16, 2026, late): simulated devices can take a made-up firmware image back, for testing Lantern Audio's experimental "put a backup back". `made_up_firmware(kind, version, seed)` makes a different made-up image per seed (header says it is simulated and not real firmware), `load_made_up_firmware` puts one on a device as if it had been updated, `write_firmware_in_firmware_mode` stores one (and takes the version from its header), and `firmware_write_started`, `firmware_broken`, `stored_firmware` and `keep_firmware` model a half-written device. New faults: the write is refused, the device is unplugged or loses power part way, or it stores the image with a byte wrong. Still nothing from real firmware, and nothing here writes to real hardware.
- src/guard.rs (December 16, 2026): `guard::allow_settings()` returns a scope that allows setting changes only while it is held. Lantern Audio holds one just for the moment it sends a change the person made, so changes are refused at every other time. Firmware, pictures and unknown packets stay refused either way. Tested.
- src/guard.rs (December 16, 2026, release check): the scope from `guard::allow_settings()` only counts on the thread that holds it, so a packet another thread sends at that moment (a Mix's own background thread starting up) is still judged as read-only. The scope can't be moved to another thread. Tested.
- src/guard.rs, src/controller (December 23, 2026): the Mix and Mix Create as controllers, for Lantern Audio's own mixer on their knobs, buttons, screen and lights. Nothing new is sent: these are the library's own documented messages (button lights and their brightness, screen brightness, pictures), let through only on the device's own thread and only when it was opened with the new `controller::open_controller`. `guard::allow_controls()` gives that permission to one thread, checks the shape of each packet, and still refuses mic settings, firmware and anything unknown. The plain `open_control_device` stays as strict as before. Tested.
- src/controller/device_kind.rs (December 23, 2026): fix, the background thread holds only a weak link to the device. It held a full one, so dropping the last handle never stopped the thread and the device was never let go of. The sender is also ready before the thread starts, dropping never waits, and a device opened as a controller always gets its own thread. Worth offering upstream. Tested.
- src/controller/device/runner.rs, messenger.rs, common.rs (December 23, 2026): fixes, both reproduced on simulated devices first. (1) A failed input poll in the middle of a picture no longer cuts it off (a half-sent picture can lock the device until it's unplugged); the picture is finished first, and one that did get cut off is sent again whole before the device is let go of. (2) A message sent while the device is still waking up, or just as its thread ends, is always answered or given up on; it could wait forever when the device was unplugged in its first third of a second. Worth offering upstream. Tested (`a_failed_input_poll_never_cuts_a_picture_off`, `unplugged_while_waking_up_nothing_is_left_waiting`; both fail without the fix).
- src/controller/common.rs, runner.rs, timers.rs (December 23, 2026): the dim time can be zero (never) or 30 seconds to an hour, and changing it wakes a dimmed screen. The timer runs here, not on the device.
- src/sim.rs (December 23, 2026): simulated Mix and Mix Create with knobs, buttons, lights, brightness and a screen that puts pictures together from their pieces, counts broken ones, and locks up when let go of partway through one, like the real ones are said to. Faults: a slow screen and failing input polls. `tests/dot.jpg` is our own 16 by 16 picture for these tests.
- src/common.rs, src/controller/device/runner.rs (December 23, 2026): the detailed log no longer names the device's serial number; people paste logs into bug reports.

- src/sim.rs (December 24, 2026): the computer can pretend to sleep and wake (`SimBus::sleep_and_wake`). Devices with the new `forgets_on_sleep` fault stay plugged in but forget what they were set to: a Mic or Studio holds the settings it was plugged in with again, a Mix's screen, lights and brightness go dark (`SimDevice::forget` does it at once). For testing Lantern Audio's putting things back after a wake; how real devices behave across a sleep isn't known yet.
- src/sim.rs, src/audio/mod.rs, src/audio/common.rs (December 17, 2026, Studio second port): a simulated Studio can have a second PC on its second USB port, with a list of playing apps and the Link channel each is on (`SimSpec::pc2`, `SimDevice::connect_pc2`/`disconnect_pc2`/`pc2_apps`). It answers the linked-app read the way `get_app_links` reads it (0xffffff length when no second PC is there) and takes `set_app_link` changes only when the packet guard lets them through. Faults: no closing zero byte, a length longer than the reply, a cut-off record. `get_app_links` now refuses a reply under 4 bytes instead of panicking on the slice, and `set_app_link` refuses an empty name or one over 249 bytes (the one-byte length counts the name plus 6 trailing bytes, so a longer name would wrap). `LinkedApp` derives PartialEq/Eq; `LinkChannel::from_u8` is pub(crate). The layout is taken from how upstream reads it, not from a real Studio. Not yet tested on hardware.
- src/lib.rs, src/sim.rs, tests/dot.jpg (December 23, 2026, later): `pub use jpeg_decoder;` so Lantern Audio can test its own pictures, a simulated Mix counts a picture as broken unless it is made of whole 8 by 8 blocks with full colour detail (the only kind programs known to work on real devices send). Nothing that is sent changed.

Noticed, not changed (December 16, 2026): at firmware exactly 1.3.0.0, `generate_fetch_message` asks for both the old (bass, mids, treble) and the new (per ear) headphone EQ, while replies are read as the old kind. Lantern Audio treats 1.3.0.0 as the old kind, like the reply decoder does. Worth checking on hardware and mentioning upstream.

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
- src/controller/common.rs, device/runner.rs, device/messenger.rs, mod.rs (December 24, 2026): a picture past the guard's size limit is refused before its first piece goes out (the guard would refuse its end, and a half-sent picture can lock the device). A picture the device keeps taking goes on to its end, however slowly; only once something else has waited 12 seconds is it cut off, so a slow device can't hold up closing for ever, and the time for finishing one that was cut off counts between pieces too. The simulated devices can now be slow without failing (`piece_takes`). `open_controller` isn't there in a browser build, where its permission can't work. Tested (`a_picture_past_the_limit_is_never_started`, `a_slow_picture_is_finished_before_letting_go`).

# Packages

| Folder | What | State (Dec 16 2026) |
| --- | --- | --- |
| `deb/build-deb.sh` | `.deb` for Ubuntu, Linux Mint, Debian | Built and checked on Ubuntu 24.04: its dependencies resolve. Uses the system's Qt 6 (6.4 or newer), so Ubuntu 24.04, Mint 22 and Debian 13 or newer. Installs the udev rule. |
| `appimage/build-appimage.sh` | One-file AppImage with Qt inside, for SteamOS and most desktops | Builds and passes the full self-test with only its bundled Qt. You supply linuxdeploy and its Qt plugin (the script downloads nothing). Needs glibc 2.39 or newer when built on Ubuntu 24.04. |
| `arch/PKGBUILD` | Arch Linux (not SteamOS) | Written, not yet built on real Arch. |
| `rpm/lantern-audio.spec` | Fedora (openSUSE needs its own package names) | Written, not yet built on real Fedora (untested). Fedora's own build system has no network while it builds, so a proper Fedora package still needs the Rust crates copied in with `cargo vendor` and the build run with `--offline`. |
| `linux/` | The desktop entry and AppStream file all packages share | Used by every package. |
| `licenses/` | The license texts every package ships: `install.sh` copies ours, the notices and the texts of everything copied into the program; `rust-crates.txt` holds every Rust library's texts (remake it with `gather.py` after changing dependencies); `LGPL-3.0.txt` goes in the AppImage for its bundled Qt | Used by every package, with no network needed. |
| `udev/` | The rule that lets the person's user open Beacn gear | Packages install it to `/usr/lib/udev/rules.d`; the AppImage can't, so the app's "Allow Lantern Audio to use your Beacn gear" button adds it to `/etc/udev/rules.d` instead (see `src/usb_access.rs`). |

The order the project owner picked: native packages first, then the
AppImage (the SteamOS route), then Flathub. Nobody should need a terminal:
packages install from the desktop's software app, and the AppImage is one
file to double-click.

Nothing here is published yet. Downloads go up only with the project
owner's yes.

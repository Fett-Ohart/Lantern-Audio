# Packages

| Folder | What | State (Dec 16 2026) |
| --- | --- | --- |
| `deb/build-deb.sh` | `.deb` for Ubuntu, Linux Mint, Debian | Built and checked on Ubuntu 24.04: its dependencies resolve. Uses the system's Qt 6 (6.4 or newer), so Ubuntu 24.04, Mint 22 and Debian 13 or newer. Installs the udev rule. |
| `appimage/build-appimage.sh` | One-file AppImage with Qt inside, for SteamOS and most desktops | Builds and passes the full self-test with only its bundled Qt. You supply linuxdeploy and its Qt plugin (the script downloads nothing). Needs glibc 2.39 or newer when built on Ubuntu 24.04. |
| `arch/PKGBUILD` | Arch Linux (not SteamOS) | Built, tested and installed with `makepkg -sic` on an up-to-date Arch system on Dec 28 2026 (Rust 1.101, Qt 6.12). It builds the published version named in `pkgver`, from its tag. How people use it is in the README. Not in the AUR yet. |
| `rpm/lantern-audio.spec` | Fedora (openSUSE needs its own package names) | Written, not yet built on real Fedora (untested). Fedora's own build system has no network while it builds, so a proper Fedora package still needs the Rust crates copied in with `cargo vendor` and the build run with `--offline`. |
| `pawos/` | One installer for PawOS, Rune Paw Games' own system for Windows programs, with Qt inside | Built on Linux. Installed, set up and tried in a virtual PC on Dec 31 2026, on no real PC yet. Not part of any release. |
| `linux/` | The desktop entry and AppStream file all packages share | Used by every package. |
| `licenses/` | The license texts every package ships: `install.sh` copies ours, the notices and the texts of everything copied into the program; `rust-crates.txt` holds every Rust library's texts (remake it with `gather.py` after changing dependencies); `LGPL-3.0.txt` goes in the AppImage for its bundled Qt | Used by every package, with no network needed. |
| `udev/` | The rule that lets the person's user open Beacn gear | Packages install it to `/usr/lib/udev/rules.d`; the AppImage can't, so the app's "Allow Lantern Audio to use your Beacn gear" button adds it to `/etc/udev/rules.d` instead (see `src/usb_access.rs`). |

The order the project owner picked: native packages first, then the
AppImage (the SteamOS route), then Flathub. Nobody should need a terminal:
packages install from the desktop's software app, and the AppImage is one
file to double-click.

## Flathub: there is no manifest here, on purpose

Checked on Dec 23 2026 at
<https://docs.flathub.org/docs/for-app-authors/requirements>. Flathub says a
manifest must hold nothing an AI wrote or helped write, and that an AI must
not open or write a submission. Much of this project was written with AI
help, so no manifest is kept here. If the project owner wants
Lantern Audio on Flathub, a person has to:

1. write the manifest themselves, from Flathub's own guide;
2. open the submission and answer the reviewers themselves;
3. say plainly which parts of the app were written with AI help and about
   how much. Flathub's reviewers then decide, and may say no.

Flathub also takes only stable releases, so an early test version is too soon.
Some of the app can't work inside Flathub's sandbox either: the allow
button for Beacn gear, restarting the sound system, and firmware updates.

Downloads go up only with the project
owner's yes.

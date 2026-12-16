# Lantern Audio 0.1.0 (early test build)

Early test build: not a finished release. Built from commit f0d67e6.
Free, unofficial and not affiliated with Beacn. Linux only.

Downloads:
- Lantern_Audio-0.1.0-x86_64.AppImage: for SteamOS (Desktop Mode) and most
  other Linux systems. Needs a system from 2024 or newer (glibc 2.39+, for
  example Linux Mint 22, Ubuntu 24.04, current SteamOS). Make it executable
  and double-click it.
- lantern-audio_0.1.0_amd64.deb: for Ubuntu 24.04, Linux Mint 22, Debian
  and similar. Installs the Beacn device access rule too.
- SHA256SUMS: checksums for both.

What's in it: settings for Beacn Mic, Studio, Mix and Mix Create; profiles
with backup; Lantern channels and mixes as sound devices (PipeWire); meters;
Lantern Link built in (link with your PCs at home, or with a PC in another
home over the internet; two ways; locked sound, always encrypted over the
internet; works with the Lantern Link app too); (?) explanations beside
harder settings; four styles; tray; start at login.

New since the first test build: linked PCs at home now find each other on
every home network, Link over the internet, meters and the mic stop being
read while the window is minimized on Wayland, and about a dozen other
fixes.

Not checked on real Beacn gear yet: everything here was tested against
simulated devices. Please report problems on the Issues page.

License: GPL-3.0-or-later. Third-party licenses are inside each download
(and in THIRD_PARTY_NOTICES in the source).

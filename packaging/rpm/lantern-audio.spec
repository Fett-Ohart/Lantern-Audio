# SPDX-License-Identifier: GPL-3.0-or-later
# Fedora package. Not yet built on a real Fedora system; please report
# problems. The package names below are Fedora's; openSUSE names its Qt
# packages differently (qt6-base-devel and so on), so it needs a copy with
# its own names.
#
# Untested. Fedora's own build system (Koji, mock) has no network while it
# builds, so `cargo build` can't fetch crates there. A proper package needs
# the crates copied in first (`cargo vendor`, shipped as a second source)
# and the build run with --offline. As written, this spec only builds on a
# machine with network access (for example a plain `rpmbuild`).
Name:           lantern-audio
Version:        1.0.2
Release:        1%{?dist}
Summary:        Unofficial Linux app for Beacn audio gear
License:        GPL-3.0-or-later
URL:            https://github.com/Fett-Ohart/Lantern-Audio
Source0:        %{url}/archive/refs/heads/main.tar.gz#/Lantern-Audio-main.tar.gz
BuildRequires:  cargo, rust, clang, gcc, gcc-c++, make, perl-interpreter, nasm, pkgconfig(libpipewire-0.3), pkgconfig(libva), qt6-qtbase-devel, qt6-qtdeclarative-devel, systemd-rpm-macros
# pw-dump and pw-metadata: pipewire-utils on Fedora, pipewire-tools on openSUSE.
Requires:       curl, qt6-qtbase, qt6-qtdeclarative, pipewire, wireplumber, (pipewire-utils or pipewire-tools)
Recommends:     qt6-qtwayland, polkit, xdg-desktop-portal
# Packs video on AMD and Intel graphics cards; it works without.
Suggests:       libva

%description
Lantern Audio is a free, unofficial native Linux app for Beacn Mic, Studio,
Mix and Mix Create, with Lantern Link for sending sound, video and files between
your own PCs. It is not made by or affiliated with Beacn.

%prep
%autosetup -n Lantern-Audio-main

%build
cargo build --release --locked -p lantern-audio

%install
id=io.github.fett_ohart.LanternAudio
install -Dm755 target/release/lantern-audio %{buildroot}%{_bindir}/lantern-audio
install -Dm644 packaging/linux/$id.desktop %{buildroot}%{_datadir}/applications/$id.desktop
install -Dm644 packaging/linux/$id.metainfo.xml %{buildroot}%{_metainfodir}/$id.metainfo.xml
for s in 32 64 256; do
    install -Dm644 assets/lantern-$s.png %{buildroot}%{_datadir}/icons/hicolor/${s}x$s/apps/$id.png
done
install -Dm644 assets/lantern.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/$id.svg
install -Dm644 packaging/udev/70-lantern-audio-beacn.rules %{buildroot}%{_udevrulesdir}/70-lantern-audio-beacn.rules
# Our license, the notices and every license text of what's copied in.
sh packaging/licenses/install.sh %{buildroot}%{_docdir}/%{name}

%post
%udev_rules_update

%preun
# Really removed (not an update): everyone's sound goes back first.
if [ $1 -eq 0 ]; then
    %{_bindir}/lantern-audio put-back everyone || :
fi

%postun
%udev_rules_update

%files
%license LICENSE THIRD_PARTY_NOTICES.md
%doc %{_docdir}/%{name}
%{_bindir}/lantern-audio
%{_datadir}/applications/io.github.fett_ohart.LanternAudio.desktop
%{_metainfodir}/io.github.fett_ohart.LanternAudio.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/io.github.fett_ohart.LanternAudio.*
%{_udevrulesdir}/70-lantern-audio-beacn.rules

%changelog
* Sun Dec 27 2026 Joshua C <107557387+Fett-Ohart@users.noreply.github.com> - 1.0.2-1
- Shortcut keys turn a Mix's knobs to the next channels.
- A little lantern greets you on the Mix's screen.
- "Hear yourself" follows the Mixer's Mic slider.

* Sun Dec 27 2026 Joshua C <107557387+Fett-Ohart@users.noreply.github.com> - 1.0.1-1
- Devices with the newest firmware say so instead of offering an update.
- Other Beacn gear is noticed before the updater downloads anything.
- The copy of the Mix's screen in the window fits at every screen scale.

* Sun Dec 27 2026 Joshua C <107557387+Fett-Ohart@users.noreply.github.com> - 1.0.0-1
- A new look: Simple for turning things up and down, Advanced for all of it.
- One choice for how everything sounds to you, and a 30-second mic check.
- Lantern Link shows a screen, a window or a camera, and sends files.

* Sat Dec 26 2026 Joshua C <107557387+Fett-Ohart@users.noreply.github.com> - 0.9.0-1
- The Beacn Mic is confirmed on real hardware.
- Lantern Audio offers to look after the computer's sound at the first start,
  and removing the package puts the sound back.
- Each app has its own loudness and mute; Lantern Link plays where you listen.

* Fri Dec 25 2026 Joshua C <107557387+Fett-Ohart@users.noreply.github.com> - 0.1.1-1
- Adding the channels no longer stops the sound on computers with the usual
  limit on open files.

* Wed Dec 16 2026 Joshua C <107557387+Fett-Ohart@users.noreply.github.com> - 0.1.0-1
- First package.

<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<!-- Copyright (C) 2026 Lantern Audio contributors -->
# Temporary USB test kit (kept for review; never merge)

This branch holds a read-only USB test for a real Linux PC. It is not part of Lantern Audio. It is kept for now so the test can be reviewed, and should never be merged.

What it holds: our own build of [Darling](https://github.com/darlinghq/darling) (open source) with Lantern Audio's USB support patches, and a small test program that lists the USB devices Darling can see. It contains no Beacn software and no Beacn files.

What the test does: it runs with no root and no password prompt, only reads, and changes nothing on any device. Everything it makes stays inside one folder.

## Run it

Plug in something ordinary, like a game controller or a USB stick. Then open a terminal and paste:

```
mkdir -p ~/lantern-usb-test-temp && cd ~/lantern-usb-test-temp
for n in 00 01 02 03; do curl -fLO https://github.com/Fett-Ohart/Lantern-Audio/raw/temp-usb-test-kit/lantern-usb-test.tar.gz.part-$n; done
curl -fLO https://github.com/Fett-Ohart/Lantern-Audio/raw/temp-usb-test-kit/SHA256SUMS && sha256sum -c SHA256SUMS
cat lantern-usb-test.tar.gz.part-* | tar xzf -
sh lantern-usb-test/run-usb-test.sh
```

The download is about 155 MB, and the folder grows to about 850 MB while the test runs. The result is printed at the end and saved in `~/lantern-usb-test-temp/lantern-usb-test/result.txt`.

## Remove it from your PC afterwards

```
rm -rf ~/lantern-usb-test-temp
```

## Licenses and source

Darling is GPL-3.0 (with parts under other open-source licenses); see `licenses/` inside the kit. The kit also carries libxml2 (MIT), ICU (Unicode license) and OpenSSL (Apache-2.0) libraries so it runs on systems with newer versions. Source: Darling commit `a6a135dc` with the submodule commits in `source/darling-commits.txt`, plus our patches in `source/`.

#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
"""Makes assets/surround/sadie-ii-d1.f32 from the University of York's SADIE II
data: the seven speaker directions Lantern Audio uses, out of 8802.

    python3 -I tools/surround/make_table.py D1_48K_24bit_256tap_FIR_SOFA.sofa assets/surround/sadie-ii-d1.f32

The file is in D1_HRIR_SOFA.zip at https://zenodo.org/records/12092466
(version 2-2). Needs numpy. It's an HDF5 file; the few parts of that format
needed to find the numbers are read here, so no other library is.
"""
import re
import struct
import sys
import zlib

import numpy as np

TAPS = 256
PLACES = 8802
# Where 7.1's speakers stand (ITU-R BS.2051 / BS.775 angles), in the order of
# src/surround.rs. SADIE counts degrees anticlockwise: 90 is the left ear.
SPEAKERS = [("front left", 30), ("front right", 330), ("centre", 0), ("rear left", 135), ("rear right", 225), ("side left", 90), ("side right", 270)]


def chunks(data, dims):
    """Every piece of a dataset with this many dimensions: where it starts in
    the dataset, and its bytes. (HDF5's version 1 B-tree, raw data nodes.)"""
    for m in re.finditer(b"TREE", data):
        kind, level, used = struct.unpack_from("<BBH", data, m.start() + 4)
        if kind != 1 or level != 0 or not 0 < used <= 64:
            continue
        size = 8 + 8 * (dims + 1) + 8
        found = []
        for i in range(used):
            length, mask, *at = struct.unpack_from(f"<II{dims + 1}QQ", data, m.start() + 24 + i * size)
            start, end = at[-1], at[-1] + length
            if mask != 0 or at[dims] != 0 or not 0 < start < end <= len(data):
                break
            found.append((at[:dims], data[start:end]))
        else:
            yield found


def doubles(raw):
    """Unpacks one piece: zlib, with the bytes of each number spread out."""
    b = np.frombuffer(zlib.decompress(raw), np.uint8)
    return b.reshape(8, -1).T.copy().view("<f8").ravel()


def dataset(data, shape):
    for found in chunks(data, len(shape)):
        try:
            parts = [(at, doubles(raw)) for at, raw in found]
        except (zlib.error, ValueError):
            continue
        if sum(p.size for _, p in parts) < np.prod(shape):
            continue
        # The pieces are all one size: as far as the next one starts.
        piece = [min([at[d] for at, _ in parts if at[d] > 0], default=shape[d]) for d in range(len(shape))]
        if np.prod(piece) != parts[0][1].size:
            continue
        out = np.full(shape, np.nan)
        for at, p in parts:
            p = p.reshape(piece)
            where = tuple(slice(a, min(a + n, s)) for a, n, s in zip(at, piece, shape))
            out[where] = p[tuple(slice(0, w.stop - w.start) for w in where)]
        if not np.isnan(out).any():
            return out
    sys.exit(f"no {shape} numbers found in that file")


def main():
    data = open(sys.argv[1], "rb").read()
    if not data.startswith(b"\x89HDF\r\n\x1a\n") or b"D1 HRIRs" not in data:
        sys.exit("that isn't SADIE II's D1 file")
    places = dataset(data, (PLACES, 3))
    sound = dataset(data, (PLACES, 2, TAPS))
    pick = []
    for name, angle in SPEAKERS:
        off = np.abs((places[:, 0] - angle + 180) % 360 - 180) + np.abs(places[:, 1])
        i = int(off.argmin())
        if off[i] > 0.6:
            sys.exit(f"nothing measured near {name}")
        pick.append(sound[i])
        print(f"{name}: measured at {places[i][0]:.1f} degrees, {places[i][1]:.1f} up")
    table = np.array(pick)
    # Both ears together get as much from the average speaker as one ear does
    # from a sound that isn't changed, less 3 dB: seven speakers together
    # then stay under what a plain mixdown gives.
    power = (table**2).sum(axis=(1, 2)).mean()
    table *= np.sqrt(0.5 / power)
    for (name, _), t in zip(SPEAKERS, table):
        l, r = 10 * np.log10((t**2).sum(axis=1))
        print(f"{name}: {l:.1f} dB in the left ear, {r:.1f} dB in the right")
    open(sys.argv[2], "wb").write(table.astype("<f4").tobytes())


main()

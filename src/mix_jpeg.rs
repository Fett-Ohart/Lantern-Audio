// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Packs a small picture as JPEG for the screen of a Mix or Mix Create.
//!
//! JPEG allows many variations, and nobody outside Beacn knows which ones
//! the device's own decoder copes with. Programs known to work on real
//! devices all send the simplest kind: baseline, full colour detail (4:4:4,
//! so blocks of 8 by 8) and the standard tables from the JPEG standard's
//! annex K. Qt's own JPEG writer halves the colour detail (4:2:0, blocks of
//! 16 by 16), which would make a picture 200 wide end in half a block, so
//! this file packs the pictures instead.

/// The order the 64 numbers of a block are written in.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50,
    43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

const LUMA_Q: [u16; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56,
    68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const CHROMA_Q: [u16; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

/// A Huffman table as the file holds it: how many codes of each length from
/// 1 to 16 bits, then the values in order.
struct Table {
    counts: [u8; 16],
    values: &'static [u8],
}

const LUMA_DC: Table = Table { counts: [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], values: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] };
const CHROMA_DC: Table = Table { counts: [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0], values: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] };
const LUMA_AC: Table = Table {
    counts: [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d],
    values: &[
        0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1,
        0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26,
        0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85,
        0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa,
        0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6,
        0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9,
        0xfa,
    ],
};
const CHROMA_AC: Table = Table {
    counts: [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77],
    values: &[
        0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42,
        0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19,
        0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55,
        0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83,
        0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8,
        0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4,
        0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9,
        0xfa,
    ],
};

/// Each value's code and how many bits it has.
fn codes(t: &Table) -> [(u16, u8); 256] {
    let mut out = [(0, 0); 256];
    let (mut code, mut at) = (0u16, 0);
    for (len, n) in (1u8..).zip(t.counts) {
        for _ in 0..n {
            out[t.values[at] as usize] = (code, len);
            code = code.wrapping_add(1);
            at += 1;
        }
        code <<= 1;
    }
    out
}

struct Bits {
    out: Vec<u8>,
    held: u32,
    n: u8,
}

impl Bits {
    fn put(&mut self, code: u16, len: u8) {
        for i in (0..len).rev() {
            self.held = self.held << 1 | u32::from(code >> i & 1);
            self.n += 1;
            if self.n == 8 {
                let b = self.held as u8;
                self.out.push(b);
                if b == 0xff {
                    // A real FF is followed by 00, so it isn't a marker.
                    self.out.push(0);
                }
                (self.held, self.n) = (0, 0);
            }
        }
    }

    /// A number as JPEG writes it: its size's code, then its bits.
    fn number(&mut self, run: u8, v: i32, table: &[(u16, u8); 256]) {
        let size = (32 - v.unsigned_abs().leading_zeros()) as u8;
        let (code, len) = table[usize::from(run << 4 | size)];
        self.put(code, len);
        let bits = if v < 0 { v + (1 << size) - 1 } else { v };
        self.put(bits as u16, size);
    }
}

/// The standard's table at this quality (1 to 100), as other programs scale it.
fn scaled(base: &[u16; 64], quality: u8) -> [u16; 64] {
    let q = u32::from(quality.clamp(1, 100));
    let by = if q < 50 { 5000 / q } else { 200 - 2 * q };
    base.map(|v| ((u32::from(v) * by + 50) / 100).clamp(1, 255) as u16)
}

fn segment(out: &mut Vec<u8>, marker: u8, body: &[u8]) {
    out.extend([0xff, marker]);
    out.extend(((body.len() + 2) as u16).to_be_bytes());
    out.extend(body);
}

/// Pack a picture (red, green, blue for each spot, row by row). None when
/// the size doesn't fit the bytes, or isn't whole blocks of 8 by 8.
pub fn pack(rgb: &[u8], w: usize, h: usize, quality: u8) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w % 8 != 0 || h % 8 != 0 || w > 800 || h > 480 || rgb.len() != w * h * 3 {
        return None;
    }
    let tables = [scaled(&LUMA_Q, quality), scaled(&CHROMA_Q, quality)];
    let mut out = vec![0xff, 0xd8];
    segment(&mut out, 0xe0, b"JFIF\0\x01\x02\0\0\x01\0\x01\0\0");
    let [h1, h0] = (h as u16).to_be_bytes();
    let [w1, w0] = (w as u16).to_be_bytes();
    segment(&mut out, 0xc0, &[8, h1, h0, w1, w0, 3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    for (id, q) in tables.iter().enumerate() {
        let mut body = vec![id as u8];
        body.extend(ZIGZAG.iter().map(|z| q[usize::from(*z)] as u8));
        segment(&mut out, 0xdb, &body);
    }
    for (id, t) in [(0x00, &LUMA_DC), (0x10, &LUMA_AC), (0x01, &CHROMA_DC), (0x11, &CHROMA_AC)] {
        let mut body = vec![id];
        body.extend(t.counts);
        body.extend(t.values);
        segment(&mut out, 0xc4, &body);
    }
    segment(&mut out, 0xda, &[3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0]);

    let huff = [(codes(&LUMA_DC), codes(&LUMA_AC)), (codes(&CHROMA_DC), codes(&CHROMA_AC))];
    // cosine[u][x], with the standard's scaling of the first row.
    let cosine: [[f32; 8]; 8] = std::array::from_fn(|u| {
        let c = if u == 0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
        std::array::from_fn(|x| 0.5 * c * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos())
    });
    let mut bits = Bits { out, held: 0, n: 0 };
    let mut last = [0i32; 3];
    for by in (0..h).step_by(8) {
        for bx in (0..w).step_by(8) {
            let mut planes = [[0f32; 64]; 3];
            for y in 0..8 {
                for x in 0..8 {
                    let at = ((by + y) * w + bx + x) * 3;
                    let [r, g, b] = [f32::from(rgb[at]), f32::from(rgb[at + 1]), f32::from(rgb[at + 2])];
                    planes[0][y * 8 + x] = 0.299 * r + 0.587 * g + 0.114 * b - 128.0;
                    planes[1][y * 8 + x] = -0.168_736 * r - 0.331_264 * g + 0.5 * b;
                    planes[2][y * 8 + x] = 0.5 * r - 0.418_688 * g - 0.081_312 * b;
                }
            }
            for (i, p) in planes.iter().enumerate() {
                let kind = usize::from(i > 0);
                let block = transform(p, &cosine, &tables[kind]);
                let (dc, ac) = &huff[kind];
                bits.number(0, block[0] - last[i], dc);
                last[i] = block[0];
                let mut run = 0u8;
                for z in &ZIGZAG[1..] {
                    let v = block[usize::from(*z)];
                    if v == 0 {
                        run += 1;
                        continue;
                    }
                    while run >= 16 {
                        let (code, len) = ac[0xf0];
                        bits.put(code, len);
                        run -= 16;
                    }
                    bits.number(run, v, ac);
                    run = 0;
                }
                if run > 0 {
                    let (code, len) = ac[0];
                    bits.put(code, len);
                }
            }
        }
    }
    // The last byte is filled up with ones.
    if bits.n > 0 {
        let fill = 8 - bits.n;
        bits.put((1 << fill) - 1, fill);
    }
    let mut out = bits.out;
    out.extend([0xff, 0xd9]);
    Some(out)
}

/// The block's cosine transform, divided by the quality table.
fn transform(p: &[f32; 64], cosine: &[[f32; 8]; 8], q: &[u16; 64]) -> [i32; 64] {
    let mut rows = [0f32; 64];
    for y in 0..8 {
        for u in 0..8 {
            rows[y * 8 + u] = (0..8).map(|x| p[y * 8 + x] * cosine[u][x]).sum();
        }
    }
    std::array::from_fn(|i| {
        let (v, u) = (i / 8, i % 8);
        let s: f32 = (0..8).map(|y| rows[y * 8 + u] * cosine[v][y]).sum();
        // Within what a baseline JPEG can hold.
        ((s / f32::from(q[i])).round() as i32).clamp(-1023, 1023)
    })
}

/// How a picture is packed, read from its own header: is it the simple kind
/// described at the top of this file?
#[cfg(test)]
fn is_simple(jpeg: &[u8]) -> bool {
    let mut at = 2;
    while let Some([0xff, marker, l1, l0]) = jpeg.get(at..at + 4) {
        let len = usize::from(u16::from_be_bytes([*l1, *l0]));
        match marker {
            0xc0 => {
                let f = jpeg.get(at + 4..at + 2 + len);
                return f.is_some_and(|f| {
                    f.len() == 15 && f[0] == 8 && f[2] % 8 == 0 && f[4] % 8 == 0 && f[5] == 3 && [f[7], f[10], f[13]] == [0x11; 3]
                });
            }
            0xc1..=0xc3 | 0xc5..=0xcf | 0xda => return false,
            _ => at += 2 + len,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpack(j: &[u8]) -> (Vec<u8>, usize, usize) {
        let mut d = beacn_lib::jpeg_decoder::Decoder::new(j);
        let px = d.decode().expect("a JPEG");
        let i = d.info().unwrap();
        assert_eq!(i.pixel_format, beacn_lib::jpeg_decoder::PixelFormat::RGB24);
        (px, i.width.into(), i.height.into())
    }

    fn worst(a: &[u8], b: &[u8]) -> u8 {
        a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
    }

    #[test]
    fn pictures_come_back_as_they_were() {
        // Smooth shades, and plain blocks of every strong colour.
        let (w, h) = (200, 416);
        let shades: Vec<u8> = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w / 2) as u8, 255 - (i % w) as u8]).collect();
        let j = pack(&shades, w, h, 92).unwrap();
        let (px, pw, ph) = unpack(&j);
        assert_eq!((pw, ph), (w, h));
        assert!(worst(&px, &shades) < 14, "{}", worst(&px, &shades));
        for c in [[0u8, 0, 0], [255, 255, 255], [255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [12, 14, 28]] {
            let plain = c.repeat(168 * 16);
            let (px, ..) = unpack(&pack(&plain, 168, 16, 92).unwrap());
            assert!(worst(&px, &plain) < 5, "{c:?}: {}", worst(&px, &plain));
        }
    }

    #[test]
    fn noise_and_hard_edges_at_every_quality_still_unpack() {
        // The hardest case for the packing: long codes and FF bytes.
        let mut x = 1u32;
        let noise: Vec<u8> = (0..800 * 64 * 3)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                if x & 1 == 0 { 0 } else { (x >> 8) as u8 | 0x80 }
            })
            .collect();
        for q in [1, 10, 50, 75, 92, 100] {
            let j = pack(&noise, 800, 64, q).unwrap();
            assert!(is_simple(&j) && j.len() < beacn_lib::guard::MAX_PICTURE);
            let (px, w, h) = unpack(&j);
            assert_eq!((w, h, px.len()), (800, 64, noise.len()));
            if q == 100 {
                assert!(worst(&px, &noise) < 12, "{}", worst(&px, &noise));
            }
        }
    }

    #[test]
    fn only_the_simple_kind_and_only_whole_blocks() {
        let j = pack(&[7; 16 * 8 * 3], 16, 8, 92).unwrap();
        assert!(is_simple(&j));
        // Halved colour detail, the kind Qt writes, isn't.
        let at = j.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
        let mut halved = j.clone();
        halved[at + 11] = 0x22;
        assert!(!is_simple(&halved));
        let mut progressive = j.clone();
        progressive[at + 1] = 0xc2;
        assert!(!is_simple(&progressive));
        assert!(!is_simple(&[]) && !is_simple(&j[..20]));
        assert!(pack(&[0; 12 * 8 * 3], 12, 8, 92).is_none(), "half a block");
        assert!(pack(&[0; 10], 8, 8, 92).is_none(), "too few bytes");
        assert!(pack(&[0; 808 * 8 * 3], 808, 8, 92).is_none(), "wider than the screen");
    }
}

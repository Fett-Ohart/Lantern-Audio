// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Recognizes the questions Beacn's app asks on the updater's hidden screen.
//!
//! Lantern only answers a question it knows for certain: the words of its
//! title and of the button must both be where they belong. Anything else
//! counts as unknown, and then the person is shown the window and answers
//! there. The words are compared by which spots are ink, so other colors or
//! slightly softer edges don't matter, but another word does.

use crate::device_api::DeviceKind;
use crate::fw_mirror::Picture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// It asks to send reports home. Lantern says no.
    Diagnostics,
    /// It misses the Mac's microphone permission. Lantern closes the note.
    Microphone,
    /// It offers new firmware for one device, if Lantern knows which name is
    /// on it. Pressing starts it.
    Firmware(Option<DeviceKind>),
    /// It says the update is over.
    Done,
}

/// A place with words in it, a row of hex digits for each line of pixels
/// (one bit a pixel, padded at the end).
pub(crate) struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    /// How much the words stand out at least; a grayed-out button doesn't.
    pub strong: i32,
    pub ink: &'static [&'static str],
}

pub(crate) struct Known {
    pub window: Window,
    /// Where to press.
    pub press: (i32, i32),
    pub areas: &'static [Area],
    /// Places (left, top, width, height) with nothing in them.
    pub empty: &'static [(usize, usize, usize, usize)],
}

/// How much of the ink has to be where it belongs, both ways round.
const ALIKE: f64 = 0.97;

fn light(p: &[u8]) -> i32 {
    (p[0] as i32 * 77 + p[1] as i32 * 150 + p[2] as i32 * 29) >> 8
}

/// Which spots of this place are ink: closer to the strongest spot than to
/// the background. None when nothing stands out enough or it's off the picture.
fn ink(p: &Picture, a: &Area) -> Option<Vec<bool>> {
    if a.x + a.w > p.width || a.y + a.h > p.height || p.rgb.len() < p.width * p.height * 3 {
        return None;
    }
    let mut spots = Vec::with_capacity(a.w * a.h);
    for y in a.y..a.y + a.h {
        for x in a.x..a.x + a.w {
            spots.push(light(&p.rgb[(y * p.width + x) * 3..]));
        }
    }
    let mut count = [0u32; 256];
    for s in &spots {
        count[*s as usize] += 1;
    }
    let ground = (0..256).max_by_key(|i| count[*i])? as i32;
    let most = spots.iter().map(|s| (s - ground).abs()).max()?;
    (most >= a.strong).then(|| spots.iter().map(|s| (s - ground).abs() * 2 > most).collect())
}

/// How much of `a`'s ink has ink of `b` on it or right beside it.
fn covered(a: &[bool], b: &[bool], w: usize, h: usize) -> f64 {
    let (mut all, mut there) = (0u32, 0u32);
    for y in 0..h {
        for x in 0..w {
            if !a[y * w + x] {
                continue;
            }
            all += 1;
            let near = [(0i32, 0i32), (1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 && b[ny as usize * w + nx as usize]
            });
            there += near as u32;
        }
    }
    if all == 0 { 0.0 } else { there as f64 / all as f64 }
}

/// How alike a place is to what it should be, 0 to 1.
pub(crate) fn alike(p: &Picture, a: &Area) -> f64 {
    let want: Vec<bool> = a
        .ink
        .iter()
        .flat_map(|row| {
            let mut bits: Vec<bool> = row.chars().flat_map(|c| { let v = c.to_digit(16).unwrap_or(0); [8, 4, 2, 1].map(|b| v & b != 0) }).collect();
            bits.resize(a.w, false);
            bits
        })
        .collect();
    if want.len() != a.w * a.h {
        return 0.0;
    }
    let Some(is) = ink(p, a) else { return 0.0 };
    // The spots themselves count too: a neighbour is only good for soft edges.
    let same = is.iter().zip(&want).filter(|(a, b)| a == b).count() as f64 / want.len() as f64;
    if same < 0.9 { 0.0 } else { covered(&is, &want, a.w, a.h).min(covered(&want, &is, a.w, a.h)) }
}

/// All of this place is as good as one color.
fn blank(p: &Picture, (x, y, w, h): (usize, usize, usize, usize)) -> bool {
    if x + w > p.width || y + h > p.height || p.rgb.len() < p.width * p.height * 3 {
        return false;
    }
    let (mut least, mut most) = (255, 0);
    for row in y..y + h {
        for col in x..x + w {
            let l = light(&p.rgb[(row * p.width + col) * 3..]);
            least = least.min(l);
            most = most.max(l);
        }
    }
    most - least < 24
}

/// The question on this picture and where to press, if it's one we know.
/// Two at once is no answer.
pub fn recognize(p: &Picture) -> Option<(Window, (i32, i32))> {
    recognize_in(p, crate::fw_windows_known::KNOWN)
}

fn recognize_in(p: &Picture, known: &[Known]) -> Option<(Window, (i32, i32))> {
    let mut found: Vec<&Known> = known.iter().filter(|k| !k.areas.is_empty() && k.areas.iter().all(|a| alike(p, a) >= ALIKE) && k.empty.iter().all(|e| blank(p, *e))).collect();
    // With a name on it, it's the one with that name.
    if found.iter().any(|k| matches!(k.window, Window::Firmware(Some(_)))) {
        found.retain(|k| k.window != Window::Firmware(None));
    }
    match found[..] {
        [one] => Some((one.window, one.press)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fw_windows_known::KNOWN;

    /// A picture with this window's words on it and nothing else.
    fn drawn(k: &Known) -> Picture {
        let (width, height) = (crate::fw_seamless::SCREEN.0 as usize, crate::fw_seamless::SCREEN.1 as usize);
        let mut p = Picture { width, height, rgb: vec![38; width * height * 3] };
        for a in k.areas {
            put(&mut p, a, 0, 230);
        }
        p
    }
    fn put(p: &mut Picture, a: &Area, right: usize, value: u8) {
        for (y, row) in a.ink.iter().enumerate() {
            for (i, c) in row.chars().enumerate() {
                for b in 0..4 {
                    if c.to_digit(16).unwrap() & (8 >> b) != 0 {
                        let at = ((a.y + y) * p.width + a.x + i * 4 + b + right) * 3;
                        p.rgb[at..at + 3].fill(value);
                    }
                }
            }
        }
    }

    #[test]
    fn every_known_window_is_recognized_and_told_apart() {
        for k in KNOWN {
            assert_eq!(recognize(&drawn(k)), Some((k.window, k.press)));
        }
        let mut both = drawn(&KNOWN[0]);
        for a in KNOWN[1].areas {
            put(&mut both, a, 0, 230);
        }
        assert_eq!(recognize(&both), None, "two at once is no answer");
    }

    #[test]
    fn a_window_with_anything_missing_moved_gray_or_added_isnt_pressed() {
        let empty = Picture { width: 1440, height: 830, rgb: vec![38; 1440 * 830 * 3] };
        assert_eq!(recognize(&empty), None);
        assert_eq!(recognize(&Picture { width: 10, height: 10, rgb: vec![0; 300] }), None);
        for k in KNOWN {
            for a in k.areas {
                let mut p = drawn(k);
                for y in a.y..a.y + a.h {
                    p.rgb[(y * 1440 + a.x) * 3..(y * 1440 + a.x + a.w) * 3].fill(38);
                }
                let without = p.clone();
                assert_ne!(recognize(&p).map(|r| r.0), Some(k.window), "{:?} without its words at {}", k.window, a.x);
                put(&mut p, a, 4, 230);
                assert_ne!(recognize(&p).map(|r| r.0), Some(k.window), "{:?} moved at {}", k.window, a.x);
                let mut p = without;
                put(&mut p, a, 0, 60);
                assert_ne!(recognize(&p).map(|r| r.0), Some(k.window), "{:?} grayed out at {}", k.window, a.x);
            }
            for e in k.empty {
                let mut p = drawn(k);
                p.rgb[((e.1 + 5) * 1440 + e.0 + 8) * 3..][..15].fill(200);
                assert_eq!(recognize(&p), None);
            }
        }
    }

    /// The words of one window never pass for another's of the same size.
    #[test]
    fn soft_edges_are_fine_but_other_words_arent() {
        let k = &KNOWN[0];
        let mut p = drawn(k);
        for px in p.rgb.chunks_exact_mut(3).step_by(97) {
            px.iter_mut().for_each(|c| *c = c.saturating_add(20));
        }
        assert_eq!(recognize(&p).map(|r| r.0), Some(k.window));
        // The same letters in another order.
        let a = &k.areas[1];
        let mut p = drawn(k);
        for y in a.y..a.y + a.h {
            let row = &mut p.rgb[(y * 1440 + a.x) * 3..(y * 1440 + a.x + a.w) * 3];
            let half = row.len() / 6 * 3;
            row.rotate_left(half);
        }
        assert_eq!(recognize(&p), None);
    }
}

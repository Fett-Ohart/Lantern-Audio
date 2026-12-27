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
    /// It's writing. This window closes by itself when it's done.
    Updating,
    /// It says that the update failed and the device has to be plugged in
    /// again.
    Failed,
    /// After that: it's ready to try again. Pressing starts it once more,
    /// which only the person decides.
    Retry(DeviceKind),
    /// It says that every update is complete, just before it closes.
    Done,
}

/// A place with words in it, a row of hex digits for each line of pixels
/// (one bit a pixel, padded at the end). The first of a window is its title,
/// and the others stand where it says.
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
    if p.rgb.len() < p.width * p.height * 3 {
        return None;
    }
    let bright: Vec<i32> = p.rgb.chunks_exact(3).take(p.width * p.height).map(light).collect();
    let mut found: Vec<(Window, (i32, i32))> = Vec::new();
    for k in known {
        for (dx, dy) in places(p, &bright, &k.areas[0]) {
            if k.areas.iter().skip(1).all(|a| near(p, a, dx, dy)) && k.empty.iter().all(|&(x, y, w, h)| moved(x, y, dx, dy).is_some_and(|(x, y)| blank(p, (x, y, w, h)))) {
                found.push((k.window, (k.press.0 + dx, k.press.1 + dy)));
            }
        }
    }
    // With a name on it, it's the one with that name.
    if found.iter().any(|(w, _)| matches!(w, Window::Firmware(Some(_)))) {
        found.retain(|(w, _)| *w != Window::Firmware(None));
    }
    match found[..] {
        [one] => Some(one),
        _ => None,
    }
}

fn moved(x: usize, y: usize, dx: i32, dy: i32) -> Option<(usize, usize)> {
    Some((usize::try_from(x as i32 + dx).ok()?, usize::try_from(y as i32 + dy).ok()?))
}

/// `a`, moved that far, is what it should be.
fn at(p: &Picture, a: &Area, dx: i32, dy: i32) -> f64 {
    let Some((x, y)) = moved(a.x, a.y, dx, dy) else { return 0.0 };
    alike(p, &Area { x, y, ..*a })
}

/// The rest of a window belongs where its title says, a pixel or two off at
/// most.
fn near(p: &Picture, a: &Area, dx: i32, dy: i32) -> bool {
    (-2..=2).any(|ox| (-2..=2).any(|oy| at(p, a, dx + ox, dy + oy) >= ALIKE))
}

/// How far from its place this title stands, wherever it is on the picture.
/// The hidden screen always has the same size and the app brings its own
/// letters, so they never get bigger or smaller, but where a window stands
/// depends on what else the app shows.
fn places(p: &Picture, bright: &[i32], title: &Area) -> Vec<(i32, i32)> {
    if title.w > p.width || title.h > p.height {
        return Vec::new();
    }
    // A few spots deep inside letters and in the ground, to pass over nearly
    // every place at once.
    let set = |x: i32, y: i32| {
        x >= 0 && y >= 0 && (x as usize) < title.w && (y as usize) < title.h
            && title.ink[y as usize].as_bytes().get(x as usize / 4).and_then(|c| (*c as char).to_digit(16)).is_some_and(|v| v & (8 >> (x % 4)) != 0)
    };
    let (mut inside, mut outside) = (Vec::new(), Vec::new());
    for y in 1..title.h as i32 - 1 {
        for x in 1..title.w as i32 - 1 {
            let around = (-1..=1).flat_map(|b| (-1..=1).map(move |a| (a, b))).filter(|(a, b)| set(x + a, y + b)).count();
            if set(x, y) && set(x - 1, y) && set(x + 1, y) {
                inside.push((x as usize, y as usize));
            } else if around == 0 {
                outside.push((x as usize, y as usize));
            }
        }
    }
    let some = |v: Vec<(usize, usize)>| -> Vec<(usize, usize)> { let step = (v.len() / 16).max(1); v.into_iter().step_by(step).collect() };
    let (inside, outside) = (some(inside), some(outside));
    let mut found: Vec<(i32, i32, f64)> = Vec::new();
    for y in 0..=p.height - title.h {
        for x in 0..=p.width - title.w {
            let spot = |&(a, b): &(usize, usize)| bright[(y + b) * p.width + x + a];
            let ground = spot(&outside[0]);
            // Half of it is enough here: `alike` decides.
            if !inside.iter().all(|s| (spot(s) - ground).abs() * 2 > title.strong) || !outside.iter().all(|s| (spot(s) - ground).abs() * 2 < title.strong) {
                continue;
            }
            let (dx, dy) = (x as i32 - title.x as i32, y as i32 - title.y as i32);
            let how = at(p, title, dx, dy);
            if how < ALIKE {
                continue;
            }
            // Soft edges match a pixel beside too: the best of them counts.
            match found.iter_mut().find(|f| (f.0 - dx).abs() <= 3 && (f.1 - dy).abs() <= 3) {
                Some(f) if f.2 < how => *f = (dx, dy, how),
                Some(_) => {}
                None => found.push((dx, dy, how)),
            }
        }
    }
    found.into_iter().map(|(x, y, _)| (x, y)).collect()
}

/// A picture with these windows' words on it and nothing else.
#[cfg(test)]
pub(crate) fn drawn(windows: &[Window], moved: (usize, usize)) -> Picture {
    let (width, height) = (crate::fw_seamless::SCREEN.0 as usize, crate::fw_seamless::SCREEN.1 as usize);
    let mut p = Picture { width, height, rgb: vec![38; width * height * 3] };
    for a in crate::fw_windows_known::KNOWN.iter().filter(|k| windows.contains(&k.window)).flat_map(|k| k.areas) {
        for (y, row) in a.ink.iter().enumerate() {
            for (x, _) in row.chars().flat_map(|c| (0..4).map(move |b| c.to_digit(16).unwrap() & (8 >> b) != 0)).enumerate().filter(|(_, ink)| *ink) {
                let at = ((a.y + y + moved.1) * width + a.x + x + moved.0) * 3;
                p.rgb[at..at + 3].fill(230);
            }
        }
    }
    p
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
        for k in KNOWN {
            assert_eq!(k.areas.len() == 1, matches!(k.window, Window::Updating | Window::Failed), "only those two have one place");
        }
    }

    #[test]
    fn a_window_with_anything_missing_moved_gray_or_added_isnt_pressed() {
        let empty = Picture { width: 1440, height: 830, rgb: vec![38; 1440 * 830 * 3] };
        assert_eq!(recognize(&empty), None);
        assert_eq!(recognize(&Picture { width: 10, height: 10, rgb: vec![0; 300] }), None);
        // Those with only one line of words are read, never pressed.
        for k in KNOWN.iter().filter(|k| k.areas.len() > 1) {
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

    #[test]
    fn a_known_window_is_found_wherever_it_stands() {
        for k in KNOWN {
            let p = drawn(k);
            for (dx, dy) in [(1, -22), (-150, 37), (200, 150), (-380, -270)] {
                let mut q = Picture { width: p.width, height: p.height, rgb: vec![38; p.rgb.len()] };
                for y in 0..p.height as i32 {
                    for x in 0..p.width as i32 {
                        let (a, b) = (x + dx, y + dy);
                        if a >= 0 && b >= 0 && a < p.width as i32 && b < p.height as i32 {
                            let (from, to) = ((y as usize * p.width + x as usize) * 3, (b as usize * p.width + a as usize) * 3);
                            q.rgb[to..to + 3].copy_from_slice(&p.rgb[from..from + 3]);
                        }
                    }
                }
                assert_eq!(recognize(&q), Some((k.window, (k.press.0 + dx, k.press.1 + dy))), "{:?} by {dx}, {dy}", k.window);
                if k.areas.len() == 1 {
                    continue;
                }
                // The button of a window that isn't there as a whole doesn't count.
                let a = &k.areas[k.areas.len() - 1];
                let (x, y) = ((a.x as i32 + dx) as usize, (a.y as i32 + dy) as usize);
                for row in y..y + a.h {
                    q.rgb[(row * 1440 + x) * 3..(row * 1440 + x + a.w) * 3].fill(38);
                }
                put(&mut q, &Area { x: x + 40, y, ..*a }, 0, 230);
                assert_ne!(recognize(&q).map(|r| r.0), Some(k.window));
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

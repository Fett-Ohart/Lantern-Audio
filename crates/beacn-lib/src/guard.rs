//! Lantern Audio change: a guard on every packet sent to a device.
//!
//! Every outgoing USB packet passes through `check` before it leaves the
//! computer. Only packets with a shape we know are allowed: reading settings,
//! keeping a Mix awake, and (when settings changes are switched on) changing a
//! setting. A Mix or Mix Create the app is using as a controller may also be
//! sent button lights and screen pictures, but only from that device's own
//! thread (see [`allow_controls`]). Anything else is refused before it reaches the device. That
//! includes anything to do with firmware, a Mix screen picture from anywhere
//! else, and any command we don't recognise, so a bug or bad input can never send the
//! device something that could change its firmware.
//!
//! The guard is an allow-list on purpose: we don't know every firmware
//! command, so we can't block them by name. We only let through what we know.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

/// What the app is currently allowed to send.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum WriteMode {
    /// Reading only (the default). Setting changes are refused.
    ReadOnly = 0,
    /// Reading, plus changing settings.
    Settings = 1,
}

/// The kind of packet, judged only by its shape.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PacketClass {
    /// Opening the device, or asking it for a value.
    Read,
    /// Keeping a Mix or Mix Create awake: ping, input poll, screen on and
    /// screen brightness. Harmless and needed just to use the device.
    Keepalive,
    /// Changing a setting (audio value, button light, Studio app link).
    Setting,
    /// A chunk of a Mix screen picture. Allowed only from the thread of a
    /// Mix the app is using as a controller, which always finishes a picture
    /// it started: stopping partway can lock the Mix until it's power cycled.
    Image,
    /// Anything else, including anything firmware-related. Always refused.
    Unknown,
}

/// Why a packet was refused.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A setting change while the app is in read-only mode.
    ReadOnly,
    /// A Mix screen picture from a thread that isn't using that Mix as a
    /// controller, or one that wouldn't fit the screen.
    Image,
    /// A packet whose shape we don't know. This is the firmware guard.
    Unknown,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refusal::ReadOnly => "setting changes are switched off",
            Refusal::Image => "a picture for the Mix screen isn't allowed here",
            Refusal::Unknown => "this command isn't on the safe list, so it wasn't sent",
        })
    }
}

static MODE: AtomicU8 = AtomicU8::new(WriteMode::ReadOnly as u8);
static REFUSED: AtomicU64 = AtomicU64::new(0);

pub fn set_mode(mode: WriteMode) {
    MODE.store(mode as u8, Ordering::SeqCst);
}

pub fn mode() -> WriteMode {
    if MODE.load(Ordering::SeqCst) == WriteMode::Settings as u8 || SCOPES.with(|s| s.get()) > 0 {
        WriteMode::Settings
    } else {
        WriteMode::ReadOnly
    }
}

thread_local! {
    // Per thread: a scope held while the USB thread sends a change the
    // person made must not let through a packet another thread (say a Mix's
    // own background thread starting up) happens to send at that moment.
    static SCOPES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Allows setting changes only while it's held. The app holds one just for
/// the moment it sends a change the person made, so setting changes are
/// refused at every other time, even if a bug tried to send one.
#[must_use = "setting changes are allowed only while this is held"]
pub struct SettingsScope(std::marker::PhantomData<*const ()>);

/// Allow setting changes until the returned scope is dropped. Firmware,
/// pictures and unknown packets stay refused either way.
pub fn allow_settings() -> SettingsScope {
    SCOPES.with(|s| s.set(s.get() + 1));
    SettingsScope(std::marker::PhantomData)
}

impl Drop for SettingsScope {
    fn drop(&mut self) {
        SCOPES.with(|s| s.set(s.get().saturating_sub(1)));
    }
}

thread_local! {
    static CONTROLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Lets this thread send button lights and screen pictures while it's held.
/// Only a Mix's or Mix Create's own thread holds one, and only when the app
/// opened that device to use it as a controller.
#[must_use = "lights and pictures are allowed only while this is held"]
pub struct ControlsScope(std::marker::PhantomData<*const ()>);

/// Allow button lights and screen pictures from this thread until the
/// returned scope is dropped. Everything else keeps its own rules: setting
/// changes for a Mic or Studio, firmware and unknown packets stay refused.
pub fn allow_controls() -> ControlsScope {
    CONTROLS.with(|s| s.set(s.get() + 1));
    ControlsScope(std::marker::PhantomData)
}

impl Drop for ControlsScope {
    fn drop(&mut self) {
        CONTROLS.with(|s| s.set(s.get().saturating_sub(1)));
    }
}

/// The largest screen picture we ever send, in bytes. A full 800 by 480
/// JPEG is far smaller.
pub const MAX_PICTURE: usize = 1024 * 1024;

/// A light or picture packet whose numbers are ones a Mix understands: one
/// of the seven lights, a brightness of 0 to 10, a picture piece within the
/// size limit, or an end marker that lands on the screen.
pub fn is_control(p: &[u8]) -> bool {
    match p.len() {
        8 => match p {
            [1, 7, 0, 4, 0..=10, 0, 0, 0] => true,
            [1, 0..=6, 0, 4, _, _, _, _] => true,
            _ => false,
        },
        1024 if p[3] == 0x50 => {
            let word = |at: usize| u32::from_le_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]]);
            if p[..3] == [0xff, 0xff, 0xff] {
                (word(4) as usize) < MAX_PICTURE && word(8) < 800 && word(12) < 480 && p[16..].iter().all(|b| *b == 0)
            } else {
                let piece = u32::from_le_bytes([p[0], p[1], p[2], 0]) as usize;
                piece <= MAX_PICTURE / 1020
            }
        }
        _ => false,
    }
}

/// How many packets have been refused since the app started.
pub fn refused_count() -> u64 {
    REFUSED.load(Ordering::Relaxed)
}

/// Judge a packet by its shape. Exact lengths and fixed bytes are checked,
/// so a packet that only looks a bit like a known one is `Unknown`.
pub fn classify(p: &[u8]) -> PacketClass {
    use PacketClass::*;
    match p.len() {
        4 => match p {
            // Opening a device: Mic/Studio send a0 then a1, a Mix sends 00 then 01.
            [0, 0, 0, 0x00 | 0x01 | 0xa0 | 0xa1] => Read,
            // Mix keepalive: ping and input poll.
            [0, 0, 0, 0xf1 | 0x05] => Keepalive,
            // Studio: read the list of linked apps.
            [0x00, 0x00, 0x01, 0xac] => Read,
            // Mic/Studio: read one value, or a group of values.
            [_, _, _, 0xa3 | 0xa5] => Read,
            _ => Unknown,
        },
        8 => match p {
            // Mic/Studio: set one value (always re-read afterwards).
            [_, _, _, 0xa4, _, _, _, _] => Setting,
            // Mix: screen brightness, and screen on/off.
            [0, 0, 0, 4, _, 0, 0, 0] => Keepalive,
            [0, 1, 0, 4, 0 | 1, 0, 0, 0] => Keepalive,
            // Mix: button brightness and button colour.
            [1, _, 0, 4, _, _, _, _] => Setting,
            _ => Unknown,
        },
        // Mix screen picture chunk.
        1024 if p[3] == 0x50 => Image,
        // Studio: set an app's link. 3-byte length, 0xac, then exactly that
        // many bytes: [name length, channel, name..., 6 trailing bytes].
        n if n > 4 && n <= 4 + 2 + 255 && p[3] == 0xac => {
            let len = p[0] as usize | (p[1] as usize) << 8 | (p[2] as usize) << 16;
            let body = &p[4..];
            if len == body.len() && body.len() >= 2 + 6 && body[0] as usize + 2 == body.len() {
                Setting
            } else {
                Unknown
            }
        }
        _ => Unknown,
    }
}

/// Decide whether a packet may be sent under the given mode.
pub fn allowed(p: &[u8], mode: WriteMode) -> Result<PacketClass, Refusal> {
    match classify(p) {
        c @ (PacketClass::Read | PacketClass::Keepalive) => Ok(c),
        PacketClass::Setting if mode == WriteMode::Settings => Ok(PacketClass::Setting),
        PacketClass::Setting => Err(Refusal::ReadOnly),
        PacketClass::Image => Err(Refusal::Image),
        PacketClass::Unknown => Err(Refusal::Unknown),
    }
}

/// Called for every outgoing packet, just before it's sent.
pub(crate) fn check(p: &[u8]) -> Result<(), Refusal> {
    if CONTROLS.with(|s| s.get()) > 0 && is_control(p) {
        return Ok(());
    }
    match allowed(p, mode()) {
        Ok(_) => Ok(()),
        Err(r) => {
            REFUSED.fetch_add(1, Ordering::Relaxed);
            let head: Vec<String> = p.iter().take(8).map(|b| format!("{b:02x}")).collect();
            log::warn!("Refused to send a {}-byte packet ({}...): {r}", p.len(), head.join(" "));
            Err(r)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every packet beacn-lib itself builds, with the class we expect.
    fn known() -> Vec<(Vec<u8>, PacketClass)> {
        use PacketClass::*;
        let mut v = vec![
            (vec![0, 0, 0, 0xa0], Read),
            (vec![0, 0, 0, 0xa1], Read),
            (vec![0, 0, 0, 0x00], Read),
            (vec![0, 0, 0, 0x01], Read),
            (vec![0x12, 0x34, 0x56, 0xa3], Read),
            (vec![0x02, 0x00, 0x00, 0xa5], Read),
            (vec![0x00, 0x00, 0x01, 0xac], Read),
            (vec![0, 0, 0, 0xf1], Keepalive),
            (vec![0, 0, 0, 5], Keepalive),
            (vec![0, 0, 0, 4, 40, 0, 0, 0], Keepalive),
            (vec![0, 1, 0, 4, 0, 0, 0, 0], Keepalive),
            (vec![0, 1, 0, 4, 1, 0, 0, 0], Keepalive),
            (vec![0x12, 0x34, 0x56, 0xa4, 1, 2, 3, 4], Setting),
            (vec![1, 7, 0, 4, 80, 0, 0, 0], Setting),
            (vec![1, 3, 0, 4, 10, 20, 30, 255], Setting),
        ];
        // An app link, built the way set_app_link builds it.
        let name = b"Discord";
        let mut body = vec![(name.len() + 6) as u8, 2];
        body.extend_from_slice(name);
        body.extend_from_slice(&[0x00, 0xcd, 0xcd, 0xcd, 0xcd, 0x00]);
        let mut pkt = vec![body.len() as u8, 0, 0, 0xac];
        pkt.extend_from_slice(&body);
        v.push((pkt, Setting));
        let mut img = vec![0u8; 1024];
        img[3] = 0x50;
        v.push((img, Image));
        v
    }

    #[test]
    fn known_packets_are_recognised() {
        for (p, want) in known() {
            assert_eq!(classify(&p), want, "packet {p:02x?}");
        }
    }

    #[test]
    fn read_only_refuses_every_setting_change() {
        for (p, class) in known() {
            let r = allowed(&p, WriteMode::ReadOnly);
            match class {
                PacketClass::Read | PacketClass::Keepalive => assert!(r.is_ok(), "{p:02x?}"),
                PacketClass::Setting => assert_eq!(r, Err(Refusal::ReadOnly), "{p:02x?}"),
                PacketClass::Image => assert_eq!(r, Err(Refusal::Image)),
                PacketClass::Unknown => unreachable!(),
            }
        }
    }

    #[test]
    fn settings_mode_still_refuses_pictures() {
        for (p, class) in known() {
            let r = allowed(&p, WriteMode::Settings);
            assert_eq!(r.is_ok(), class != PacketClass::Image, "{p:02x?}");
        }
    }

    /// Every 4-byte and 8-byte packet with a command byte we don't use is
    /// refused in both modes, whatever the other bytes are. This is the
    /// firmware guard: firmware commands use command bytes we never send.
    #[test]
    fn unknown_commands_are_refused_in_every_mode() {
        let ours4 = [0x00, 0x01, 0x05, 0xa0, 0xa1, 0xa3, 0xa5, 0xac, 0xf1];
        let ours8 = [0x04, 0xa4];
        let fills = [0x00, 0x01, 0x7f, 0x80, 0xff];
        let mut checked = 0u64;
        for cmd in 0..=255u8 {
            for &a in &fills {
                for &b in &fills {
                    let p4 = [a, b, a, cmd];
                    if !ours4.contains(&cmd) {
                        for m in [WriteMode::ReadOnly, WriteMode::Settings] {
                            assert_eq!(allowed(&p4, m), Err(Refusal::Unknown), "{p4:02x?}");
                        }
                        checked += 1;
                    }
                    let p8 = [a, b, 0, cmd, a, b, a, b];
                    if !ours8.contains(&cmd) {
                        for m in [WriteMode::ReadOnly, WriteMode::Settings] {
                            assert_eq!(allowed(&p8, m), Err(Refusal::Unknown), "{p8:02x?}");
                        }
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 12_000);
    }

    /// Packets that only look like ours are refused: wrong length, or a
    /// fixed byte changed.
    #[test]
    fn near_misses_are_refused() {
        let bad: Vec<Vec<u8>> = vec![
            vec![],
            vec![0],
            vec![0, 0, 0],
            vec![0, 0, 0, 0xa3, 0],          // a read with an extra byte
            vec![0, 0, 0, 0xa4, 1, 2, 3],    // a set one byte short
            vec![0, 0, 0, 0xa4, 1, 2, 3, 4, 5],
            vec![0, 0, 1, 0xf1],             // ping with a stray byte
            vec![0, 0, 0, 4, 40, 1, 0, 0],   // brightness with trailing data
            vec![0, 1, 0, 4, 2, 0, 0, 0],    // screen "on" with an odd value
            vec![2, 7, 0, 4, 80, 0, 0, 0],   // button packet with wrong first byte
            vec![1, 7, 1, 4, 80, 0, 0, 0],
            vec![0u8; 1023],
            vec![0u8; 1025],
            vec![0u8; 4096],
        ];
        for p in bad {
            for m in [WriteMode::ReadOnly, WriteMode::Settings] {
                assert_eq!(allowed(&p, m), Err(Refusal::Unknown), "{p:02x?}");
            }
        }
        // A 1024-byte packet that isn't a picture chunk.
        let mut p = vec![0u8; 1024];
        p[3] = 0x51;
        assert_eq!(classify(&p), PacketClass::Unknown);
    }

    #[test]
    fn app_link_with_wrong_lengths_is_refused() {
        let ok = {
            let mut body = vec![8u8, 1, b'O', b'B'];
            body.extend_from_slice(&[0, 0xcd, 0xcd, 0xcd, 0xcd, 0]);
            let mut p = vec![body.len() as u8, 0, 0, 0xac];
            p.extend_from_slice(&body);
            p
        };
        assert_eq!(classify(&ok), PacketClass::Setting);
        // Header length too big, too small, name length wrong, huge length.
        for (i, v) in [(0, 99u8), (0, 1), (4, 50), (2, 1)] {
            let mut p = ok.clone();
            p[i] = v;
            assert_eq!(classify(&p), PacketClass::Unknown, "{p:02x?}");
        }
    }

    /// Random packets of random lengths: nothing panics, and only shapes we
    /// know get through.
    #[test]
    fn random_packets_never_slip_through() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..200_000 {
            let len = match next() % 6 {
                0 => 4,
                1 => 8,
                2 => 1024,
                _ => (next() % 300) as usize,
            };
            let p: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            if let Ok(c) = allowed(&p, WriteMode::Settings) {
                assert!(matches!(p.len(), 4 | 8) || (p.len() > 4 && p[3] == 0xac), "{c:?} {p:02x?}");
            }
        }
    }

    /// The controller scope lets through lights and pictures a Mix can take,
    /// and nothing more than was allowed before it.
    #[test]
    fn a_controls_scope_allows_only_lights_and_pictures() {
        let mut end = vec![0u8; 1024];
        end[..4].copy_from_slice(&[0xff, 0xff, 0xff, 0x50]);
        end[4..8].copy_from_slice(&5000u32.to_le_bytes());
        end[8..12].copy_from_slice(&600u32.to_le_bytes());
        end[12..16].copy_from_slice(&416u32.to_le_bytes());
        let mut piece = vec![7u8; 1024];
        piece[..4].copy_from_slice(&[3, 0, 0, 0x50]);
        let good = [vec![1, 7, 0, 4, 10, 0, 0, 0], vec![1, 6, 0, 4, 9, 8, 7, 255], piece.clone(), end.clone()];
        let with = |at: usize, v: &[u8], from: &[u8]| {
            let mut p = from.to_vec();
            p[at..at + v.len()].copy_from_slice(v);
            p
        };
        let bad = [
            vec![1, 7, 0, 4, 11, 0, 0, 0],                          // brighter than 10
            vec![1, 8, 0, 4, 1, 2, 3, 4],                           // no such light
            vec![0x12, 0x34, 0x56, 0xa4, 1, 2, 3, 4],               // a Mic setting
            with(8, &800u32.to_le_bytes(), &end),                   // off the right edge
            with(12, &480u32.to_le_bytes(), &end),                  // off the bottom
            with(4, &(MAX_PICTURE as u32).to_le_bytes(), &end),     // too big
            with(1000, &[1], &end),                                 // stray data after the numbers
            with(0, &[0, 0, 0x10], &piece),                         // a piece past the size limit
            with(3, &[0x51], &piece),                               // not a picture
            vec![0, 0, 0, 0x7f],
        ];
        for p in &good {
            assert!(is_control(p));
            assert!(check(p).is_err(), "refused without the scope");
        }
        {
            let _scope = allow_controls();
            for p in &good {
                assert_eq!(check(p), Ok(()), "{:02x?}", &p[..8.min(p.len())]);
            }
            for p in &bad {
                assert!(check(p).is_err(), "{:02x?}", &p[..8.min(p.len())]);
            }
            let p = good[0].clone();
            assert!(std::thread::spawn(move || check(&p)).join().unwrap().is_err(), "another thread isn't covered");
        }
        assert!(check(&good[0]).is_err(), "and it ends with the scope");
    }

    #[test]
    fn refused_packets_are_counted() {
        let before = refused_count();
        assert!(check(&[0, 0, 0, 0x99]).is_err());
        assert!(refused_count() > before);
    }
}

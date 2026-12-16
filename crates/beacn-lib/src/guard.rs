//! Lantern Audio change: a guard on every packet sent to a device.
//!
//! Every outgoing USB packet passes through `check` before it leaves the
//! computer. Only packets with a shape we know are allowed: reading settings,
//! keeping a Mix awake, and (when settings changes are switched on) changing a
//! setting. Anything else is refused before it reaches the device. That
//! includes anything to do with firmware, the Mix screen-picture upload, and
//! any command we don't recognise, so a bug or bad input can never send the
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
    /// A chunk of a Mix screen picture. Refused for now: stopping partway
    /// through a picture can lock the Mix until it's power cycled.
    Image,
    /// Anything else, including anything firmware-related. Always refused.
    Unknown,
}

/// Why a packet was refused.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A setting change while the app is in read-only mode.
    ReadOnly,
    /// A Mix screen picture, which isn't allowed yet.
    Image,
    /// A packet whose shape we don't know. This is the firmware guard.
    Unknown,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refusal::ReadOnly => "setting changes are switched off",
            Refusal::Image => "sending pictures to the Mix screen isn't allowed yet",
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

    #[test]
    fn refused_packets_are_counted() {
        let before = refused_count();
        assert!(check(&[0, 0, 0, 0x99]).is_err());
        assert!(refused_count() > before);
    }
}

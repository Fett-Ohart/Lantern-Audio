// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Which firmware is the newest, so a device card can say when a device's is
//! older. The versions are the ones Beacn names on its public release notes
//! page, written down here by hand for each Lantern Audio release. Nothing
//! is looked up online and nothing about the device leaves this computer.
//!
//! To bring it up to date: read "BEACN App - Windows - Current Release" on
//! support.beacn.com, then change the numbers and `AS_OF` below. Beacn
//! writes "1.3.2 Build 199" for what a device reports as 1.3.2.199.

use crate::beacn_model::parse_version;
use crate::device_api::DeviceKind;
use beacn_lib::version::VersionNumber;

/// When Beacn's page was last read.
pub const AS_OF: &str = "December 2026";

/// The newest firmware known for a kind of device.
pub fn newest(kind: DeviceKind) -> VersionNumber {
    match kind {
        DeviceKind::Mic => VersionNumber(1, 3, 2, 199),
        DeviceKind::Studio => VersionNumber(1, 3, 2, 125),
        DeviceKind::Mix | DeviceKind::MixCreate => VersionNumber(1, 2, 1, 84),
        // (No firmware of its own that Lantern knows of.)
        DeviceKind::Other => VersionNumber(0, 0, 0, 0),
    }
}

/// The newest version when this device's is older, for the window. None when
/// it's up to date, newer than this list, or can't be read.
pub fn newer_than(kind: DeviceKind, firmware: &str) -> Option<String> {
    let new = newest(kind);
    (parse_version(firmware)? < new).then(|| new.to_string())
}

/// Whether this device has the newest firmware known, or a newer one. False
/// when its version can't be read.
pub fn up_to_date(kind: DeviceKind, firmware: &str) -> bool {
    parse_version(firmware).is_some_and(|v| v >= newest(kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_older_firmware_gets_a_note() {
        // (Another mic has none of its own.)
        for kind in DeviceKind::ALL.into_iter().filter(|k| *k != DeviceKind::Other) {
            let new = newest(kind).to_string();
            assert_eq!(parse_version(&new), Some(newest(kind)), "{new} reads back");
            assert_eq!(newer_than(kind, &new), None);
            assert!(up_to_date(kind, &new) && up_to_date(kind, "9.0.0.0") && !up_to_date(kind, "1.0.0.1"));
            assert_eq!(newer_than(kind, "1.0.0.1"), Some(new));
            assert_eq!(newer_than(kind, "9.0.0.0"), None, "newer than this list says nothing");
            for odd in ["", "unknown", "1.2", "1.2.x.4", "99999999999.0.0.0"] {
                assert_eq!(newer_than(kind, odd), None, "{odd}");
                assert!(!up_to_date(kind, odd), "{odd}: nobody knows");
            }
        }
        // Compared as numbers, not letters.
        assert!(newer_than(DeviceKind::Mic, "1.3.2.40").is_some());
        assert!(newer_than(DeviceKind::Mic, "1.3.10.1").is_none());
    }
}

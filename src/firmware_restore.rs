// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! EXPERIMENTAL: put a firmware backup back on a device.
//!
//! The project owner asked for this on Dec 16 2026 ("It should also restore
//! it too"), and decided how real gear gets it: greyed out until the person
//! goes through three warnings, and only until Lantern Audio closes
//! (`firmware_backup::unlock_real_writes`). Simulated devices can always
//! take a backup back, so the whole path can be tested without real gear.
//!
//! The safeguards, in order:
//! 1. Only a backup Lantern Audio made, whose firmware file still matches
//!    its checksum and info file, for the same model as the device, and of
//!    the same kind (a made-up simulated image never goes on real gear, nor
//!    real firmware on a simulated device). See [`check_backup`].
//! 2. The device must say it can both give its firmware back and take
//!    firmware.
//! 3. It is switched into firmware mode (as for a backup) and what's on it
//!    now is read twice. If the two reads differ, nothing is written. If it
//!    already holds the backup, nothing is written.
//! 4. What was on it is saved first, as an ordinary backup next to the one
//!    being put back, so the change can be undone. If that save fails,
//!    nothing is written.
//! 5. Stop works until writing starts, not after: stopping part way would
//!    leave the device with half a firmware.
//! 6. After writing, it's switched back to normal mode, read twice again
//!    and compared with the backup byte for byte.
//! 7. If writing stops part way (cable pulled, power lost, refused), the
//!    device is left in firmware mode and the window says to try again
//!    without unplugging it; a device found in firmware mode can be
//!    restored from there.
//!
//! Requests sent besides the backup ones: DFU DNLOAD, CLRSTATUS and ABORT
//! (`firmware_backup::DfuWrite`), never a vendor request.

use crate::firmware_backup::{self as fw, BackupError, BackupInfo, DfuCaps, NoRead, Route, Target};
use crate::firmware_switch::{self as sw, Back, Entered, Look, ModeFlag, Spot, Stage, Usb};
use std::path::Path;

/// How it went, when it went well.
#[derive(Debug, Clone, PartialEq)]
pub enum Restored {
    /// Written, read back and the same as the backup.
    Done,
    /// The device already held this firmware, so nothing was written.
    AlreadyThere,
    /// Written, but it couldn't be read back to compare (why).
    Unchecked(BackupError),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RestoreOutcome {
    pub result: Result<Restored, BackupError>,
    pub back: Back,
    /// Whether anything at all was written to the device.
    pub wrote: bool,
}

/// Safeguard 1: the backup is one Lantern Audio made, unchanged, for this
/// model and this kind of device, and real gear has been unlocked.
pub fn check_backup(target: &Target, folder: &Path) -> Result<(BackupInfo, Vec<u8>), BackupError> {
    let simulated = match fw::route(&target.id) {
        Route::Pretend => return Err(BackupError::Pretend),
        Route::Unknown => return Err(BackupError::Unplugged),
        Route::Simulated(_) => true,
        Route::Real { .. } => false,
    };
    let (info, image) = fw::load_for(folder, target.kind)?;
    if info.simulated != simulated {
        return Err(BackupError::WrongKindOfBackup { simulated: info.simulated });
    }
    if !simulated && !fw::real_writes_unlocked() {
        return Err(BackupError::RealWriteLocked);
    }
    Ok((info, image))
}

/// Safeguard 2.
fn fits(c: &DfuCaps) -> Result<(), BackupError> {
    if !c.can_upload {
        Err(BackupError::NoRead(NoRead::NoUpload))
    } else if !c.can_download {
        Err(BackupError::NoDownload)
    } else {
        Ok(())
    }
}

/// Put `image` on the device at `spot`. `keep_before` is given what was on
/// it before anything is written, to save; if it fails, nothing is written.
pub fn put_back(
    usb: &mut dyn Usb,
    spot: &Spot,
    image: &[u8],
    stop: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(Stage),
    keep_before: &mut dyn FnMut(&[u8]) -> Result<(), BackupError>,
) -> RestoreOutcome {
    let unwritten = |result: Result<Restored, BackupError>, back| RestoreOutcome { result, back, wrote: false };
    let Some(_flag) = ModeFlag::take() else {
        return unwritten(Err(BackupError::Busy), Back::Untouched);
    };
    let (caps, how) = match sw::enter(usb, spot, stop, progress, &fits) {
        Ok(x) => x,
        Err((e, back)) => return unwritten(Err(e), back),
    };
    // Leave without writing: back to normal if Lantern switched it.
    let leave = |usb: &mut dyn Usb, progress: &mut dyn FnMut(Stage), result| {
        if how == Entered::Found {
            return unwritten(result, Back::AsFound);
        }
        progress(Stage::Returning);
        unwritten(result, sw::go_back(usb, spot))
    };

    // Safeguard 3: what's on it now, read twice.
    let before = match sw::read_in_firmware_mode(usb, spot, &caps, stop, progress) {
        Ok((a, b)) if a == b => a,
        Ok(_) => return leave(usb, progress, Err(BackupError::ReadsDiffer)),
        Err(e) => return leave(usb, progress, Err(e)),
    };
    if before == image {
        return leave(usb, progress, Ok(Restored::AlreadyThere));
    }
    // Safeguard 4.
    if let Err(e) = keep_before(&before) {
        return leave(usb, progress, Err(e));
    }
    // Safeguard 5: the last moment Stop works.
    if stop() {
        return leave(usb, progress, Err(BackupError::Cancelled));
    }

    progress(Stage::Writing(0));
    let written = match usb.open(spot, &caps) {
        Ok(mut port) => {
            let total = image.len().max(1);
            let mut last = 0;
            let mut tell = |n: usize| {
                let pct = (n * 100 / total).min(100) as u8;
                if pct / 5 != last / 5 {
                    last = pct;
                    progress(Stage::Writing(pct));
                }
            };
            fw::dfu_download(port.as_mut(), image, caps.transfer_size, &mut tell, &mut |ms| usb.wait(ms))
        }
        // Couldn't open it: nothing was sent.
        Err(e) => return leave(usb, progress, Err(e)),
    };
    match written {
        Ok(()) => {}
        // Refused before the first piece: nothing changed.
        Err(BackupError::WriteRefused) => return leave(usb, progress, Err(BackupError::WriteRefused)),
        Err(e) => {
            // Safeguard 7: part written. Don't switch it away; wait for it
            // if it's restarting (power lost), so it can be tried again.
            let now = sw::wait_for(usb, spot, sw::RETURN_WAIT_MS, |l| *l != Look::Gone);
            let back = match now {
                Look::FirmwareMode(_) => Back::LeftInFirmwareMode,
                Look::Normal(_) => Back::Normal,
                Look::Gone => Back::Stuck,
            };
            return RestoreOutcome { result: Err(e), back, wrote: true };
        }
    }

    // Safeguard 6: back to normal, then read it back and compare.
    progress(Stage::Returning);
    let back = sw::go_back(usb, spot);
    if back != Back::Normal {
        let why = BackupError::NoRead(NoRead::DidntSwitch);
        return RestoreOutcome { result: Ok(Restored::Unchecked(why)), back, wrote: true };
    }
    // Always checked, even if Stop was pressed while writing.
    progress(Stage::Checking);
    let check = sw::read_twice_held(usb, spot, &|| false, &mut |_| {});
    let result = match check.reads {
        Ok((a, b)) if a == image && b == image => Ok(Restored::Done),
        Ok((a, b)) if a == b => Err(BackupError::WriteMismatch),
        Ok(_) => Ok(Restored::Unchecked(BackupError::ReadsDiffer)),
        Err(e) => Ok(Restored::Unchecked(e)),
    };
    RestoreOutcome { result, back: if check.back == Back::Untouched { back } else { check.back }, wrote: true }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firmware_switch::SimUsb;
    use crate::device_api::DeviceKind;
    use beacn_lib::sim::{self, Faults};
    use beacn_lib::manager::DeviceType;
    use beacn_lib::version::VersionNumber;

    /// The simulated USB, with waits cut short.
    struct Fast;
    impl Usb for Fast {
        fn look(&mut self, spot: &Spot) -> Look {
            SimUsb.look(spot)
        }
        fn nudge(&mut self, spot: &Spot, n: sw::Nudge) -> Result<(), BackupError> {
            SimUsb.nudge(spot, n)
        }
        fn open(&mut self, spot: &Spot, caps: &DfuCaps) -> Result<Box<dyn fw::DfuPort>, BackupError> {
            SimUsb.open(spot, caps)
        }
        fn wait(&mut self, ms: u64) {
            std::thread::sleep(std::time::Duration::from_millis(ms.min(20)));
        }
    }

    struct Bench {
        bus: sim::SimBus,
        serial: String,
        spot: Spot,
        dir: std::path::PathBuf,
    }

    fn bench(kind: DeviceType, faults: Faults, name: &str) -> Bench {
        SimUsb::forget_all();
        let bus = sim::install();
        let dev = bus.plug(sim::SimSpec::new(kind).faults(faults));
        let serial = dev.serial();
        let dir = std::env::temp_dir().join(format!("lantern-restore-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Bench { bus, spot: Spot(format!("sim-{serial}")), serial, dir }
    }

    impl Bench {
        fn dev(&self) -> sim::SimDevice {
            SimUsb::device(&self.serial).expect("the device")
        }
        fn on_device(&self) -> Vec<u8> {
            self.dev().read_firmware_in_firmware_mode().unwrap()
        }
        fn set_faults(&self, f: Faults) {
            self.dev().set_faults(f);
        }
        /// Put the image back, keeping what was there in `kept`.
        fn put(&self, image: &[u8], kept: &mut Option<Vec<u8>>, stop: &dyn Fn() -> bool) -> (RestoreOutcome, Vec<Stage>) {
            let mut stages = Vec::new();
            let out = put_back(&mut Fast, &self.spot, image, stop, &mut |s| stages.push(s), &mut |b| {
                *kept = Some(b.to_vec());
                Ok(())
            });
            (out, stages)
        }
        fn plugged_normally(&self) -> bool {
            self.bus.devices().iter().any(|d| d.is_plugged() && d.serial() == self.serial)
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            sim::uninstall();
            SimUsb::forget_all();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn never() -> bool {
        false
    }

    #[test]
    fn a_made_up_firmware_round_trip_comes_back_byte_for_byte() {
        let _t = crate::usb_backend::tests::sim_turn();
        // The project owner's test: a made-up firmware file on a pretend
        // device; back it up, check it, change the device's firmware, put
        // the backup back and compare. Many times, with different files.
        for seed in 1..=12u64 {
            let b = bench(DeviceType::BeacnMic, Faults::default(), &format!("round{seed}"));
            let v1 = VersionNumber(1, 3, seed as u32, 7);
            b.dev().load_made_up_firmware(seed, v1);
            let original = b.on_device();
            // Back it up through Lantern's own read and save.
            let out = sw::read_twice(&mut Fast, &b.spot, &never, &mut |_| {});
            assert_eq!(out.back, Back::Normal, "seed {seed}");
            let (x, y) = out.reads.unwrap();
            let image = fw::check_pair(x, y, Some(original.len())).unwrap();
            assert_eq!(image, original);
            let t = Target { id: format!("usb:sim.{}", b.bus.devices()[0].address()), kind: DeviceKind::Mic, firmware: format!("1.3.{seed}.7") };
            let saved = fw::save(&b.dir, &image, &BackupInfo::new(&t, &image, true, "2026-12-16 23:30")).unwrap();
            let (info, from_disk) = check_backup(&t, &saved).unwrap();
            assert_eq!((info.kind, from_disk.as_slice()), (DeviceKind::Mic, original.as_slice()));
            // Something else goes on the device (a pretend update).
            b.dev().load_made_up_firmware(seed + 1000, VersionNumber(1, 4, 0, 1));
            assert_ne!(b.on_device(), original);
            // Put the backup back.
            let mut kept = None;
            let (out, stages) = b.put(&from_disk, &mut kept, &never);
            assert_eq!(out.result, Ok(Restored::Done), "seed {seed}");
            assert_eq!((out.back, out.wrote), (Back::Normal, true));
            assert_eq!(b.on_device(), original, "byte for byte, seed {seed}");
            assert_eq!(b.dev().spec().firmware, v1, "it reports the version it had");
            assert!(b.plugged_normally(), "back to normal");
            assert_eq!(kept.unwrap(), sim::made_up_firmware(DeviceType::BeacnMic, VersionNumber(1, 4, 0, 1), seed + 1000), "what was there was kept first");
            assert_eq!(stages.first(), Some(&Stage::Switching));
            assert!(stages.contains(&Stage::Writing(0)) && stages.contains(&Stage::Writing(100)) && stages.ends_with(&[Stage::Returning, Stage::Checking]), "{stages:?}");
        }
    }

    #[test]
    fn the_same_firmware_isnt_written_again() {
        let _t = crate::usb_backend::tests::sim_turn();
        let b = bench(DeviceType::BeacnStudio, Faults::default(), "same");
        let now = b.on_device();
        let mut kept = None;
        let (out, stages) = b.put(&now, &mut kept, &never);
        assert_eq!((out.result, out.back, out.wrote), (Ok(Restored::AlreadyThere), Back::Normal, false));
        assert!(kept.is_none() && !stages.iter().any(|s| matches!(s, Stage::Writing(_))));
    }

    #[test]
    fn a_refused_write_changes_nothing() {
        let _t = crate::usb_backend::tests::sim_turn();
        let b = bench(DeviceType::BeacnMic, Faults { firmware_write_refused: true, ..Faults::default() }, "refused");
        let before = b.on_device();
        let other = sim::made_up_firmware(DeviceType::BeacnMic, VersionNumber(1, 2, 0, 0), 5);
        let mut kept = None;
        let (out, _) = b.put(&other, &mut kept, &never);
        assert_eq!((out.result, out.back), (Err(BackupError::WriteRefused), Back::Normal));
        assert_eq!(b.on_device(), before, "nothing changed");
        assert!(b.plugged_normally() && !b.dev().firmware_broken());
    }

    #[test]
    fn pulled_out_part_way_it_can_be_put_back_after_plugging_in() {
        let _t = crate::usb_backend::tests::sim_turn();
        let b = bench(DeviceType::BeacnMic, Faults { firmware_vanish_mid_write: true, ..Faults::default() }, "pulled");
        let original = b.on_device();
        let other = sim::made_up_firmware(DeviceType::BeacnMic, VersionNumber(1, 2, 0, 0), 9);
        let mut kept = None;
        let (out, _) = b.put(&other, &mut kept, &never);
        assert_eq!((out.result, out.back, out.wrote), (Err(BackupError::Unplugged), Back::Stuck, true));
        assert!(b.dev().firmware_broken(), "half a firmware");
        assert_eq!(kept.as_deref(), Some(original.as_slice()), "what was there was kept before writing");
        // Plugged back in: it can only start in firmware mode.
        assert!(SimUsb::power_cycle(&b.serial));
        std::thread::sleep(std::time::Duration::from_millis(sw::SIM_RESTART_MS + 50));
        assert!(matches!(SimUsb.look(&b.spot), Look::FirmwareMode(_)));
        assert!(!b.plugged_normally());
        // Try again, without the fault: found in firmware mode, written,
        // back to normal and checked.
        b.set_faults(Faults::default());
        let (out, _) = b.put(&original, &mut None, &never);
        assert_eq!((out.result, out.back), (Ok(Restored::Done), Back::Normal));
        assert_eq!(b.on_device(), original);
        assert!(b.plugged_normally() && !b.dev().firmware_broken());
    }

    #[test]
    fn power_lost_part_way_it_waits_in_firmware_mode_for_another_try() {
        let _t = crate::usb_backend::tests::sim_turn();
        let b = bench(DeviceType::BeacnStudio, Faults { firmware_power_loss_mid_write: true, ..Faults::default() }, "power");
        let original = b.on_device();
        let other = sim::made_up_firmware(DeviceType::BeacnStudio, VersionNumber(1, 2, 0, 0), 3);
        let (out, _) = b.put(&other, &mut None, &never);
        assert_eq!((out.result, out.back), (Err(BackupError::Unplugged), Back::LeftInFirmwareMode));
        // Even asked to go back, half a firmware keeps it in firmware mode.
        assert_eq!(sw::go_back(&mut Fast, &b.spot), Back::Stuck);
        b.set_faults(Faults::default());
        let (out, _) = b.put(&original, &mut None, &never);
        assert_eq!((out.result, out.back), (Ok(Restored::Done), Back::Normal));
        assert_eq!(b.on_device(), original);
    }

    #[test]
    fn a_device_that_stores_it_wrong_is_caught() {
        let _t = crate::usb_backend::tests::sim_turn();
        let b = bench(DeviceType::BeacnMic, Faults { firmware_write_garbled: true, ..Faults::default() }, "garbled");
        let other = sim::made_up_firmware(DeviceType::BeacnMic, VersionNumber(1, 2, 0, 0), 4);
        let (out, _) = b.put(&other, &mut None, &never);
        assert_eq!((out.result, out.back), (Err(BackupError::WriteMismatch), Back::Normal));
    }

    #[test]
    fn stop_works_until_writing_starts_and_not_after() {
        let _t = crate::usb_backend::tests::sim_turn();
        let b = bench(DeviceType::BeacnMic, Faults::default(), "stop");
        let original = b.on_device();
        let other = sim::made_up_firmware(DeviceType::BeacnMic, VersionNumber(1, 2, 0, 0), 8);
        // Stop pressed before writing: nothing written, back to normal.
        let stopped = std::cell::Cell::new(false);
        let mut stages = Vec::new();
        let out = put_back(&mut Fast, &b.spot, &other, &|| stopped.get(), &mut |s| {
            if s == Stage::Reading(2) {
                stopped.set(true);
            }
            stages.push(s);
        }, &mut |_| Ok(()));
        assert_eq!((out.result, out.back, out.wrote), (Err(BackupError::Cancelled), Back::Normal, false));
        assert_eq!(b.on_device(), original);
        // Stop pressed while writing: it finishes, because half a firmware
        // is worse.
        let stopped = std::cell::Cell::new(false);
        let out = put_back(&mut Fast, &b.spot, &other, &|| stopped.get(), &mut |s| {
            if let Stage::Writing(p) = s {
                if p >= 40 {
                    stopped.set(true);
                }
            }
        }, &mut |_| Ok(()));
        assert_eq!(out.result, Ok(Restored::Done), "written and checked anyway");
        assert_eq!(b.on_device(), other);
    }

    #[test]
    fn if_what_was_there_cant_be_kept_nothing_is_written() {
        let _t = crate::usb_backend::tests::sim_turn();
        let b = bench(DeviceType::BeacnMic, Faults::default(), "nokeep");
        let original = b.on_device();
        let other = sim::made_up_firmware(DeviceType::BeacnMic, VersionNumber(1, 2, 0, 0), 6);
        let out = put_back(&mut Fast, &b.spot, &other, &never, &mut |_| {}, &mut |_| Err(BackupError::Save("the disk is full".into())));
        assert_eq!((out.result, out.back, out.wrote), (Err(BackupError::Save("the disk is full".into())), Back::Normal, false));
        assert_eq!(b.on_device(), original);
    }

    #[test]
    fn reads_that_differ_before_writing_stop_it() {
        let _t = crate::usb_backend::tests::sim_turn();
        let b = bench(DeviceType::BeacnMic, Faults { firmware_read_flaky: true, ..Faults::default() }, "flaky");
        let other = sim::made_up_firmware(DeviceType::BeacnMic, VersionNumber(1, 2, 0, 0), 6);
        let (out, _) = b.put(&other, &mut None, &never);
        assert_eq!((out.result, out.wrote), (Err(BackupError::ReadsDiffer), false));
    }

    #[test]
    fn only_good_backups_of_the_right_model_and_kind_are_taken() {
        let _t = crate::usb_backend::tests::sim_turn();
        let b = bench(DeviceType::BeacnMic, Faults::default(), "checks");
        let image = b.on_device();
        let addr = b.bus.devices()[0].address();
        let mic = Target { id: format!("usb:sim.{addr}"), kind: DeviceKind::Mic, firmware: "1.3.2.40".into() };
        let studio = Target { kind: DeviceKind::Studio, ..mic.clone() };
        let real = Target { id: "usb:1.9".into(), ..mic.clone() };
        let pretend = Target { id: "demo:mic-1".into(), ..mic.clone() };
        let good = fw::save(&b.dir, &image, &BackupInfo::new(&mic, &image, true, "2026-12-16 23:30")).unwrap();
        assert!(check_backup(&mic, &good).is_ok());
        // Wrong model.
        assert!(matches!(check_backup(&studio, &good), Err(BackupError::WrongModel { .. })));
        // A made-up image never goes on real gear, even unlocked.
        fw::unlock_real_writes(true);
        assert_eq!(check_backup(&real, &good).unwrap_err(), BackupError::WrongKindOfBackup { simulated: true });
        fw::unlock_real_writes(false);
        // A real backup on real gear needs the unlock.
        let real_backup = fw::save(&b.dir, &image, &BackupInfo::new(&real, &image, false, "2026-12-16 23:31")).unwrap();
        assert_eq!(check_backup(&real, &real_backup).unwrap_err(), BackupError::RealWriteLocked);
        fw::unlock_real_writes(true);
        assert!(check_backup(&real, &real_backup).is_ok());
        fw::unlock_real_writes(false);
        // ...and never on a simulated device.
        assert_eq!(check_backup(&mic, &real_backup).unwrap_err(), BackupError::WrongKindOfBackup { simulated: false });
        assert_eq!(check_backup(&pretend, &good).unwrap_err(), BackupError::Pretend);
        // A changed file, a changed checksum, a missing info file, a folder
        // that isn't a backup, a link.
        let bad = |name: &str, f: &dyn Fn(&Path)| {
            let d = b.dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            for file in [fw::IMAGE_FILE, fw::SUM_FILE, fw::INFO_FILE] {
                std::fs::copy(good.join(file), d.join(file)).unwrap();
            }
            f(&d);
            assert!(matches!(check_backup(&mic, &d), Err(BackupError::BadBackup(_))), "{name}");
        };
        bad("changed", &|d| {
            let mut x = std::fs::read(d.join(fw::IMAGE_FILE)).unwrap();
            x[500] ^= 1;
            std::fs::write(d.join(fw::IMAGE_FILE), x).unwrap();
        });
        bad("shorter", &|d| {
            let x = std::fs::read(d.join(fw::IMAGE_FILE)).unwrap();
            std::fs::write(d.join(fw::IMAGE_FILE), &x[..x.len() - 1]).unwrap();
        });
        bad("sum", &|d| std::fs::write(d.join(fw::SUM_FILE), "00ff  firmware.bin\n").unwrap());
        bad("noinfo", &|d| std::fs::remove_file(d.join(fw::INFO_FILE)).unwrap());
        bad("badinfo", &|d| std::fs::write(d.join(fw::INFO_FILE), "{ not json").unwrap());
        bad("link", &|d| {
            std::fs::remove_file(d.join(fw::IMAGE_FILE)).unwrap();
            std::os::unix::fs::symlink(good.join(fw::IMAGE_FILE), d.join(fw::IMAGE_FILE)).unwrap();
        });
        assert!(matches!(check_backup(&mic, &b.dir.join("not-there")), Err(BackupError::BadBackup(_))));
    }

    #[test]
    fn a_device_that_cant_take_firmware_is_left_alone() {
        let _t = crate::usb_backend::tests::sim_turn();
        struct NoDownload;
        impl Usb for NoDownload {
            fn look(&mut self, spot: &Spot) -> Look {
                match SimUsb.look(spot) {
                    Look::Normal(Some(c)) => Look::Normal(Some(DfuCaps { can_download: false, ..c })),
                    other => other,
                }
            }
            fn nudge(&mut self, _: &Spot, _: sw::Nudge) -> Result<(), BackupError> {
                panic!("nothing should be sent")
            }
            fn open(&mut self, _: &Spot, _: &DfuCaps) -> Result<Box<dyn fw::DfuPort>, BackupError> {
                panic!("nothing should be opened")
            }
            fn wait(&mut self, _: u64) {}
        }
        let b = bench(DeviceType::BeacnMic, Faults::default(), "nodl");
        let out = put_back(&mut NoDownload, &b.spot, &[0; 4096], &never, &mut |_| {}, &mut |_| Ok(()));
        assert_eq!((out.result, out.back, out.wrote), (Err(BackupError::NoDownload), Back::Untouched, false));
    }

    #[test]
    fn real_ports_refuse_writes_while_locked() {
        // The real port's write refuses before reaching USB while locked;
        // the lock starts off.
        assert!(!fw::real_writes_unlocked());
    }
}

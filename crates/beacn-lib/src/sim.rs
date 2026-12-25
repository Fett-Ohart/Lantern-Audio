//! Lantern Audio change: simulated Beacn devices.
//!
//! A simulated bus that stands in for USB, so the whole library (finding,
//! opening, the opening handshake, the packet guard, hotplug) can be tested
//! for all four models without hardware. Install one with [`install`]; while
//! it is installed, the library lists and opens only simulated devices and
//! never real hardware. [`uninstall`] puts things back.
//!
//! How the simulated devices answer is worked out from what this library
//! sends and how it reads the replies, not from recordings of real devices.
//! So passing here shows the app and the library agree with each other; it
//! doesn't prove a real device answers the same way. Real-device checks are
//! still needed.
//!
//! Each device keeps every packet the library sent it, so tests can check
//! that nothing but known, allowed packets (see [`crate::guard`]) ever
//! reached a device.

use crate::audio::LinkChannel;
use crate::manager::{DeviceType, PID_BEACN_MIC, PID_BEACN_MIX, PID_BEACN_MIX_CREATE, PID_BEACN_STUDIO, VENDOR_BEACN};
use crate::timers::sleep;
use crate::usb::{DeviceId, DeviceInfo, Hotplug, UsbError};
use crate::version::VersionNumber;
use flume::{Receiver, Sender};
use nusb::ErrorKind;
use nusb::transfer::TransferError;
use std::collections::{HashMap, VecDeque};
use std::fmt::{Debug, Formatter};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use web_time::{Duration, Instant};

/// The bus name simulated devices report, so they can't be mistaken for real
/// ones in logs or in the app.
pub const BUS_ID: &str = "sim";

static BUS: Mutex<Option<Arc<Bus>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Start a fresh simulated bus with no devices on it. Replaces any bus
/// installed before (its devices are gone and its watchers end).
pub fn install() -> SimBus {
    let bus = Arc::new(Bus::default());
    *lock(&BUS) = Some(bus.clone());
    SimBus(bus)
}

/// Remove the simulated bus. The library goes back to real USB.
pub fn uninstall() {
    lock(&BUS).take();
}

/// The installed bus, if any.
pub fn current() -> Option<SimBus> {
    active().map(SimBus)
}

pub(crate) fn active() -> Option<Arc<Bus>> {
    lock(&BUS).clone()
}

#[derive(Default)]
pub(crate) struct Bus {
    devices: Mutex<Vec<Arc<Dev>>>,
    watchers: Mutex<Vec<Sender<Hotplug>>>,
    next_id: AtomicU64,
}

impl Bus {
    pub(crate) fn watch(&self) -> Receiver<Hotplug> {
        let (tx, rx) = flume::unbounded();
        lock(&self.watchers).push(tx);
        rx
    }

    fn tell(&self, make: impl Fn() -> Hotplug) {
        lock(&self.watchers).retain(|w| w.send(make()).is_ok());
    }

    pub(crate) fn list(&self) -> Vec<DeviceInfo> {
        lock(&self.devices).iter().map(|d| DeviceInfo::Sim(d.info.clone())).collect()
    }

    fn find(&self, id: u64) -> Option<Arc<Dev>> {
        lock(&self.devices).iter().find(|d| d.info.id == id).cloned()
    }
}

/// Handle to the installed simulated bus.
#[derive(Clone)]
pub struct SimBus(Arc<Bus>);

impl SimBus {
    /// Plug in a simulated device. Anything watching for devices hears about it.
    pub fn plug(&self, spec: SimSpec) -> SimDevice {
        let id = self.0.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let product_id = match spec.kind {
            DeviceType::BeacnMic => PID_BEACN_MIC[0],
            DeviceType::BeacnStudio => PID_BEACN_STUDIO[0],
            DeviceType::BeacnMix => PID_BEACN_MIX[0],
            DeviceType::BeacnMixCreate => PID_BEACN_MIX_CREATE[0],
        };
        let info = SimInfo {
            id,
            vendor_id: spec.vendor_id.unwrap_or(VENDOR_BEACN),
            product_id: spec.product_id.unwrap_or(product_id),
            // Addresses 1..=127 like real USB, wrapping for very long tests.
            address: ((id - 1) % 127 + 1) as u8,
        };
        let dev = Arc::new(Dev {
            info: info.clone(),
            kind: spec.kind,
            state: Mutex::new(DevState {
                plugged: true,
                serial: spec.serial,
                firmware: spec.firmware,
                faults: spec.faults,
                registers: spec.registers.iter().copied().collect(),
                registers_at_plug: spec.registers.into_iter().collect(),
                pc2: spec.pc2.map(|apps| apps.into_iter().map(|(c, n)| (c as u8, n)).collect()),
                ..DevState::default()
            }),
        });
        lock(&self.0.devices).push(dev.clone());
        self.0.tell(|| Hotplug::Connected(DeviceInfo::Sim(info.clone())));
        SimDevice(dev)
    }

    /// Every device plugged in right now.
    pub fn devices(&self) -> Vec<SimDevice> {
        lock(&self.0.devices).iter().cloned().map(SimDevice).collect()
    }

    /// Lantern Audio change: the computer sleeps and wakes up. Devices stay
    /// plugged in and connections stay open; those with the
    /// `forgets_on_sleep` fault lose what they were set to (see
    /// [`SimDevice::forget`]). How many forgot.
    pub fn sleep_and_wake(&self) -> usize {
        self.devices().iter().filter(|d| lock(&d.0.state).faults.forgets_on_sleep).map(|d| d.forget()).count()
    }
}

/// What a simulated device should be.
#[derive(Debug, Clone)]
pub struct SimSpec {
    pub kind: DeviceType,
    /// The serial the device reports. Real serials are letters and digits.
    pub serial: String,
    pub firmware: VersionNumber,
    pub faults: Faults,
    /// Override the USB ids, to test devices that aren't Beacn's or are an
    /// unknown model.
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    /// Settings the device holds from the moment it's plugged in, as the
    /// three-byte key and four-byte value the library reads (Mic and Studio).
    /// A key that isn't here reads as four zero bytes.
    pub registers: Vec<([u8; 3], [u8; 4])>,
    /// Lantern Audio change (Studio only): the second PC on the Studio's
    /// second USB port, as the list of apps it says are playing and which
    /// Link channel each is on. None: nothing is plugged into that port (or
    /// the PC there isn't running a Link app).
    pub pc2: Option<Vec<(LinkChannel, String)>>,
}

impl SimSpec {
    /// A healthy device with a made-up serial and a typical firmware version.
    pub fn new(kind: DeviceType) -> SimSpec {
        let (serial, firmware) = match kind {
            DeviceType::BeacnMic => ("SIMMIC0001", VersionNumber(1, 3, 2, 40)),
            DeviceType::BeacnStudio => ("SIMSTUDIO0001", VersionNumber(1, 3, 0, 12)),
            DeviceType::BeacnMix => ("SIMMIX0001", VersionNumber(1, 1, 4, 7)),
            DeviceType::BeacnMixCreate => ("SIMMIXCREATE0001", VersionNumber(1, 1, 4, 7)),
        };
        SimSpec {
            kind,
            serial: serial.into(),
            firmware,
            faults: Faults::default(),
            vendor_id: None,
            product_id: None,
            registers: Vec::new(),
            pc2: None,
        }
    }
    /// Lantern Audio change: a second PC on the Studio's second port,
    /// playing these apps.
    pub fn pc2(mut self, apps: &[(LinkChannel, &str)]) -> Self {
        self.pc2 = Some(apps.iter().map(|(c, n)| (*c, n.to_string())).collect());
        self
    }
    pub fn serial(mut self, s: &str) -> Self {
        self.serial = s.into();
        self
    }
    pub fn firmware(mut self, v: VersionNumber) -> Self {
        self.firmware = v;
        self
    }
    pub fn faults(mut self, f: Faults) -> Self {
        self.faults = f;
        self
    }
    pub fn registers(mut self, r: Vec<([u8; 3], [u8; 4])>) -> Self {
        self.registers = r;
        self
    }
}

/// Things that go wrong with real devices, to check the library and the app
/// cope with them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Faults {
    /// Opening is refused, like a device with no access rule (udev).
    pub no_permission: bool,
    /// Another program already holds the device.
    pub busy: bool,
    /// The device takes the opening packets but never answers.
    pub silent: bool,
    /// The opening answer is cut short.
    pub short_info: bool,
    /// The serial number in the opening answer is unreadable.
    pub garbled_serial: bool,
    /// The first read stalls once (the library clears it and tries again).
    pub stall_first_read: bool,
    /// The device is unplugged as soon as opening starts.
    pub vanish_on_open: bool,
    /// Setting reads come back with an unreadable value.
    pub bad_values: bool,
    /// Setting reads are never answered.
    pub ignore_reads: bool,
    /// Setting changes arrive but are never kept, so reading back shows the
    /// old value (beacn-lib then reports the change failed).
    pub ignore_changes: bool,
    /// A setting change is kept, but the first read after it still gives the
    /// old value.
    pub late_changes: bool,
    /// A firmware read-back fails part way.
    pub firmware_read_fails: bool,
    /// A firmware read-back ends early, as if the copy were cut short.
    pub firmware_read_short: bool,
    /// Every other firmware read-back comes back with one byte changed, as a
    /// flaky cable might give.
    pub firmware_read_flaky: bool,
    /// Lantern Audio change: the device says no to switching into firmware
    /// mode (DFU DETACH is refused).
    pub firmware_switch_refused: bool,
    /// Lantern Audio change: the device takes the switch request but stays
    /// in normal mode.
    pub firmware_switch_ignored: bool,
    /// Lantern Audio change: once in firmware mode it never comes back by
    /// itself; only unplugging it does.
    pub firmware_mode_stuck: bool,
    /// Lantern Audio change: the device drops off USB part way through a
    /// firmware read in firmware mode, as if the cable were pulled and put
    /// back.
    pub firmware_vanish_mid_read: bool,
    /// Lantern Audio change: the device refuses to take new firmware.
    pub firmware_write_refused: bool,
    /// Lantern Audio change: the cable is pulled part way through putting
    /// firmware back; it stays unplugged until plugged in again.
    pub firmware_vanish_mid_write: bool,
    /// Lantern Audio change: the power goes part way through putting
    /// firmware back; the device restarts by itself, in firmware mode.
    pub firmware_power_loss_mid_write: bool,
    /// Lantern Audio change: the device stores one byte wrong when it takes
    /// new firmware, so checking it afterwards finds a difference.
    pub firmware_write_garbled: bool,
    /// Lantern Audio change (Studio second port): the linked-app list ends
    /// without the closing zero byte.
    pub pc2_no_terminator: bool,
    /// Lantern Audio change (Studio second port): the linked-app list says
    /// it is longer than it is.
    pub pc2_short_reply: bool,
    /// Lantern Audio change (Studio second port): the last record in the
    /// linked-app list is cut off part way through its name.
    pub pc2_cut_record: bool,
    /// Lantern Audio change (Studio second port): one app's name in the
    /// linked-app list isn't valid UTF-8.
    pub pc2_bad_name: bool,
    /// Lantern Audio change: a Mix's screen is slow, so now and then a piece
    /// of a picture times out (the library then starts that picture again).
    pub slow_screen: bool,
    /// Lantern Audio change: how long a Mix takes over each piece of a
    /// picture, without ever failing one.
    pub piece_takes: std::time::Duration,
    /// Lantern Audio change: asking a Mix with newer firmware for its knobs
    /// and buttons times out.
    pub input_fails: bool,
    /// Lantern Audio change: across the computer's sleep
    /// ([`SimBus::sleep_and_wake`]) the device stays plugged in but forgets
    /// what it was set to: a Mic or Studio holds the settings it was plugged
    /// in with again, a Mix's screen, lights and brightness go dark.
    pub forgets_on_sleep: bool,
}

/// One simulated device, as a test sees it.
#[derive(Clone)]
pub struct SimDevice(Arc<Dev>);

impl SimDevice {
    pub fn kind(&self) -> DeviceType {
        self.0.kind
    }
    pub fn serial(&self) -> String {
        lock(&self.0.state).serial.clone()
    }
    /// Unplug it. Anything watching for devices hears about it, and any open
    /// connection starts failing.
    pub fn unplug(&self) {
        self.0.unplug();
    }
    pub fn is_plugged(&self) -> bool {
        lock(&self.0.state).plugged
    }
    pub fn set_faults(&self, f: Faults) {
        lock(&self.0.state).faults = f;
    }
    /// Lantern Audio change: what a sleep does to a device with the
    /// `forgets_on_sleep` fault, at once and whatever its faults.
    pub fn forget(&self) {
        let mut s = lock(&self.0.state);
        s.registers = s.registers_at_plug.clone();
        let m = &mut s.mix;
        m.screen.iter_mut().for_each(|b| *b = 0);
        m.screen_on = false;
        m.brightness = 0;
        m.button_brightness = 0;
        m.lights = [[0; 3]; 7];
    }
    /// Every packet the library sent this device, in order.
    pub fn sent(&self) -> Vec<Vec<u8>> {
        lock(&self.0.state).sent.clone()
    }
    /// How many times it was opened.
    pub fn opens(&self) -> usize {
        lock(&self.0.state).opens
    }
    /// True while some program holds the device open.
    pub fn is_claimed(&self) -> bool {
        lock(&self.0.state).claimed
    }
    /// Lantern Audio change: turn one of a Mix's four knobs (0 to 3) by this
    /// many steps, right is positive.
    pub fn turn(&self, knob: usize, steps: i8) {
        let mut s = lock(&self.0.state);
        s.mix.turns[knob] = s.mix.turns[knob].saturating_add(steps);
        self.0.tell_input(&mut s);
    }
    /// Lantern Audio change: push a button on a Mix in, or let it go. The
    /// numbers are the library's `Buttons`.
    pub fn button(&self, button: crate::controller::Buttons, down: bool) {
        let mut s = lock(&self.0.state);
        let bit = 1u16 << button as u8;
        if down { s.mix.buttons |= bit } else { s.mix.buttons &= !bit }
        self.0.tell_input(&mut s);
    }
    /// Lantern Audio change: a Mix's screen, lights and so on, as the
    /// library has set them.
    pub fn mix(&self) -> MixState {
        lock(&self.0.state).mix.clone()
    }

    /// Change a setting on the device itself, like turning a knob on it.
    pub fn set_register(&self, key: [u8; 3], value: [u8; 4]) {
        lock(&self.0.state).registers.insert(key, value);
    }
    /// A setting as the device holds it.
    pub fn register(&self, key: [u8; 3]) -> Option<[u8; 4]> {
        lock(&self.0.state).registers.get(&key).copied()
    }
    /// How many setting reads the device has answered.
    pub fn reads(&self) -> usize {
        lock(&self.0.state).reads
    }
    /// Lantern Audio change (Studio): plug a second PC into the Studio's
    /// second port, playing these apps.
    pub fn connect_pc2(&self, apps: &[(LinkChannel, &str)]) {
        lock(&self.0.state).pc2 = Some(apps.iter().map(|(c, n)| (*c as u8, n.to_string())).collect());
    }
    /// Lantern Audio change (Studio): unplug the second PC.
    pub fn disconnect_pc2(&self) {
        lock(&self.0.state).pc2 = None;
    }
    /// Lantern Audio change (Studio): the second PC's apps as the device
    /// holds them, None when no second PC is there.
    pub fn pc2_apps(&self) -> Option<Vec<(LinkChannel, String)>> {
        lock(&self.0.state).pc2.as_ref().map(|apps| apps.iter().map(|(c, n)| (LinkChannel::from_u8(*c), n.clone())).collect())
    }
    /// Lantern Audio change (Studio): how many app-link changes it took.
    pub fn app_links_set(&self) -> usize {
        lock(&self.0.state).app_links_set
    }
    /// The bus address it reports (the number after `sim.` in its location).
    pub fn address(&self) -> u8 {
        self.0.info.address
    }
    /// The firmware version it reports.
    pub fn firmware(&self) -> VersionNumber {
        lock(&self.0.state).firmware
    }
    /// How many firmware read-backs it has answered.
    pub fn firmware_reads(&self) -> usize {
        lock(&self.0.state).firmware_reads
    }

    /// Lantern Audio change: a pretend firmware read-back, for testing the
    /// app's firmware backup without hardware.
    ///
    /// Nothing here goes through the packet path or the guard, and no real
    /// device has this. The image is made-up bytes (see
    /// [`simulated_firmware_image`]), never real firmware. Reading is
    /// read-only: the device's state, settings and firmware don't change.
    /// How big the device says its firmware is, as a real device would
    /// report its flash size. A cut-short read gives fewer bytes than this.
    pub fn firmware_size(&self) -> usize {
        let s = lock(&self.0.state);
        match &s.flash {
            Some(f) => f.len(),
            None => simulated_firmware_image(self.0.kind, s.firmware).len(),
        }
    }
    pub fn read_firmware_image(&self) -> Result<Vec<u8>, UsbError> {
        self.firmware_image(false)
    }

    /// Lantern Audio change: the same pretend read-back, for a device that
    /// was switched into its (simulated) firmware mode. It is off the bus as
    /// the app's normal side sees it then, so being unplugged or claimed
    /// doesn't apply; the faults and the read count do.
    pub fn read_firmware_in_firmware_mode(&self) -> Result<Vec<u8>, UsbError> {
        self.firmware_image(true)
    }

    /// Lantern Audio change: everything needed to plug the same device in
    /// again (after a simulated firmware-mode switch): model, serial,
    /// firmware, faults, ids and the settings it holds now.
    pub fn spec(&self) -> SimSpec {
        let s = lock(&self.0.state);
        let mut registers: Vec<([u8; 3], [u8; 4])> = s.registers.iter().map(|(k, v)| (*k, *v)).collect();
        registers.sort();
        SimSpec {
            kind: self.0.kind,
            serial: s.serial.clone(),
            firmware: s.firmware,
            faults: s.faults.clone(),
            vendor_id: Some(self.0.info.vendor_id),
            product_id: Some(self.0.info.product_id),
            registers,
            pc2: s.pc2.as_ref().map(|apps| apps.iter().map(|(c, n)| (LinkChannel::from_u8(*c), n.clone())).collect()),
        }
    }

    /// Lantern Audio change: the firmware the device holds now, to carry
    /// over when the same device is plugged in again (None: the made-up
    /// image for its model and version).
    pub fn stored_firmware(&self) -> Option<Vec<u8>> {
        lock(&self.0.state).flash.clone()
    }

    /// Lantern Audio change: put firmware held by an earlier plug-in of the
    /// same device back on it.
    pub fn keep_firmware(&self, flash: Option<Vec<u8>>, broken: bool) {
        let mut s = lock(&self.0.state);
        s.flash = flash;
        s.flash_broken = broken;
    }

    /// Lantern Audio change: take new firmware, as a device in firmware
    /// mode does when a download finishes. A simulated image's version (in
    /// its header) becomes the version the device reports.
    pub fn write_firmware_in_firmware_mode(&self, image: &[u8]) -> Result<(), UsbError> {
        let mut s = lock(&self.0.state);
        if s.faults.firmware_write_refused {
            return Err(UsbError::Sim(ErrorKind::Other, "the device refused new firmware (simulated)"));
        }
        let mut stored = image.to_vec();
        if s.faults.firmware_write_garbled && !stored.is_empty() {
            let at = stored.len() / 2;
            stored[at] ^= 0xa5;
        }
        if let Some(v) = version_in_simulated_image(image) {
            s.firmware = v;
        }
        s.flash = Some(stored);
        s.flash_broken = false;
        Ok(())
    }

    /// Lantern Audio change: a firmware write has started (the old firmware
    /// is erased) or stopped part way with only `part` written.
    pub fn firmware_write_started(&self, part: &[u8]) {
        let mut s = lock(&self.0.state);
        s.flash = Some(part.to_vec());
        s.flash_broken = true;
    }

    /// Lantern Audio change: true while a firmware write is unfinished, so
    /// the device can only start in firmware mode.
    pub fn firmware_broken(&self) -> bool {
        lock(&self.0.state).flash_broken
    }

    /// Lantern Audio change, for tests: put a made-up firmware file on the
    /// device (random bytes worked out from `seed`, with a header saying
    /// it's simulated and naming `version`), as if it had been updated.
    /// Never real firmware.
    pub fn load_made_up_firmware(&self, seed: u64, version: VersionNumber) {
        let mut s = lock(&self.0.state);
        s.flash = Some(made_up_firmware(self.0.kind, version, seed));
        s.firmware = version;
        s.flash_broken = false;
    }

    fn firmware_image(&self, firmware_mode: bool) -> Result<Vec<u8>, UsbError> {
        let (kind, firmware, faults, n, flash) = {
            let mut s = lock(&self.0.state);
            if !firmware_mode && !s.plugged {
                return Err(UsbError::Sim(ErrorKind::Disconnected, "the simulated device was unplugged"));
            }
            if !firmware_mode && s.claimed {
                return Err(UsbError::Sim(ErrorKind::Busy, "the device is in use by another program (simulated)"));
            }
            s.firmware_reads += 1;
            (self.0.kind, s.firmware, s.faults.clone(), s.firmware_reads, s.flash.clone())
        };
        if faults.no_permission {
            return Err(UsbError::Sim(ErrorKind::PermissionDenied, "permission denied (simulated)"));
        }
        if faults.busy {
            return Err(UsbError::Sim(ErrorKind::Busy, "the device is in use by another program (simulated)"));
        }
        if faults.firmware_read_fails {
            return Err(UsbError::Sim(ErrorKind::Other, "the firmware read stopped part way (simulated)"));
        }
        let mut image = flash.unwrap_or_else(|| simulated_firmware_image(kind, firmware));
        if image.is_empty() {
            return Ok(image);
        }
        if faults.firmware_read_short {
            image.truncate(image.len() / 3);
        }
        if faults.firmware_read_flaky {
            // A different byte comes back wrong on every read, so no two
            // reads ever match.
            let at = (image.len() / 2 + n) % image.len();
            image[at] ^= 0x5a;
        }
        Ok(image)
    }
}

/// The made-up firmware image a simulated device gives back: a plain header
/// saying it's simulated, then bytes worked out from the model and version,
/// so each model and version gives its own image and the same one every
/// time. Never real firmware.
pub fn simulated_firmware_image(kind: DeviceType, firmware: VersionNumber) -> Vec<u8> {
    let model: u8 = match kind {
        DeviceType::BeacnMic => 1,
        DeviceType::BeacnStudio => 2,
        DeviceType::BeacnMix => 3,
        DeviceType::BeacnMixCreate => 4,
    };
    let VersionNumber(a, b, c, d) = firmware;
    let mut out = format!("LANTERN SIMULATED FIRMWARE, NOT REAL. model {model} version {a}.{b}.{c}.{d}\n").into_bytes();
    // 64 KiB plus a little, so the size isn't a round number.
    let len = 64 * 1024 + 4096 * model as usize + 37;
    let mut x: u32 = 0x9e37_79b9 ^ (model as u32) ^ a.wrapping_mul(0x0100_0193) ^ b.rotate_left(8) ^ c.rotate_left(16) ^ d.rotate_left(24);
    while out.len() < len {
        // xorshift32: cheap, fixed made-up bytes.
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        out.push((x >> 11) as u8);
    }
    out
}

/// Lantern Audio change: a made-up firmware file for tests: a header like
/// [`simulated_firmware_image`]'s, then random bytes from `seed`, of a size
/// that also depends on `seed`. Never real firmware.
pub fn made_up_firmware(kind: DeviceType, firmware: VersionNumber, seed: u64) -> Vec<u8> {
    let model: u8 = match kind {
        DeviceType::BeacnMic => 1,
        DeviceType::BeacnStudio => 2,
        DeviceType::BeacnMix => 3,
        DeviceType::BeacnMixCreate => 4,
    };
    let VersionNumber(a, b, c, d) = firmware;
    let mut out = format!("LANTERN SIMULATED FIRMWARE, NOT REAL. model {model} version {a}.{b}.{c}.{d}\n").into_bytes();
    let mut x = seed ^ 0x2545_f491_4f6c_dd1d;
    let mut next = || {
        // xorshift64
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let len = 48 * 1024 + (next() % (32 * 1024)) as usize;
    while out.len() < len {
        out.push((next() >> 24) as u8);
    }
    out
}

/// Lantern Audio change: the version named in a simulated image's header,
/// if it has one.
pub fn version_in_simulated_image(image: &[u8]) -> Option<VersionNumber> {
    let head = image.get(..image.len().min(120))?;
    let line = head.split(|b| *b == b'\n').next()?;
    let text = std::str::from_utf8(line).ok()?;
    let rest = text.strip_prefix("LANTERN SIMULATED FIRMWARE, NOT REAL. model ")?;
    let v = rest.split(" version ").nth(1)?;
    let n: Vec<u32> = v.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    match n[..] {
        [a, b, c, d] => Some(VersionNumber(a, b, c, d)),
        _ => None,
    }
}

/// Public part of a simulated device's bus entry.
#[derive(Debug, Clone)]
pub struct SimInfo {
    pub(crate) id: u64,
    pub(crate) vendor_id: u16,
    pub(crate) product_id: u16,
    pub(crate) address: u8,
}

/// The screen of a Mix and Mix Create.
pub const SCREEN: (usize, usize) = (800, 480);

/// Lantern Audio change: what a simulated Mix or Mix Create shows and holds.
#[derive(Clone, Default)]
pub struct MixState {
    turns: [i8; 4],
    buttons: u16,
    /// The screen, as red, green and blue bytes, once a picture was shown.
    pub screen: Vec<u8>,
    pub screen_on: bool,
    pub brightness: u8,
    pub button_brightness: u8,
    /// Red, green, blue of the seven lights, in the library's order.
    pub lights: [[u8; 3]; 7],
    /// Pictures shown: where each went and its size (the newest 64).
    pub pictures: Vec<[u32; 4]>,
    /// How many pictures were shown in all.
    pub shown: usize,
    /// Pictures that arrived broken: pieces missing or out of order, a wrong
    /// length, not a JPEG, or off the screen.
    pub broken: usize,
    /// How many times the computer said it's still there.
    pub pings: usize,
    /// How many pieces of pictures arrived in all.
    pub pieces: usize,
    part: Option<Vec<u8>>,
    next_piece: u32,
    slow: usize,
    /// Closed partway through a picture: like a real Mix, it answers nothing
    /// until it's unplugged.
    pub locked_up: bool,
}

/// Every program known to work on a real Mix sends pictures made of whole
/// 8 by 8 blocks with full colour detail (4:4:4). Nobody knows what a real one
/// does with another kind, so here it counts as broken.
fn simple_blocks(jpeg: &[u8]) -> bool {
    let mut at = 2;
    while let Some([0xff, marker, l1, l0]) = jpeg.get(at..at + 4) {
        if *marker == 0xc0 {
            return jpeg.get(at + 5..at + 19).is_some_and(|f| f[1] % 8 == 0 && f[3] % 8 == 0 && [f[6], f[9], f[12]] == [0x11; 3]);
        }
        at += 2 + u16::from_be_bytes([*l1, *l0]) as usize;
    }
    false
}

impl MixState {
    /// The colour of one spot on the screen.
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let at = (y * SCREEN.0 + x) * 3;
        self.screen.get(at..at + 3).map_or([0; 3], |p| [p[0], p[1], p[2]])
    }

    /// The answer to "what changed on the knobs and buttons".
    fn input(&mut self) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        for (i, t) in self.turns.iter_mut().enumerate() {
            r[4 + i] = std::mem::take(t) as u8;
        }
        r[8..10].copy_from_slice(&self.buttons.to_be_bytes());
        r
    }

    fn picture_piece(&mut self, p: &[u8]) {
        let word = |at: usize| u32::from_le_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]]);
        let index = u32::from_le_bytes([p[0], p[1], p[2], 0]);
        self.pieces += 1;
        if index != 0xff_ffff {
            if index == 0 {
                self.part = Some(Vec::new());
                self.next_piece = 0;
            }
            match &mut self.part {
                Some(part) if index == self.next_piece => {
                    part.extend_from_slice(&p[4..]);
                    self.next_piece += 1;
                }
                _ => {
                    self.broken += 1;
                    self.part = None;
                }
            }
            return;
        }
        let ok = self.part.take().is_some_and(|mut data| {
            let len = word(4) as usize + 1;
            if len > data.len() || data.len() - len >= 1020 {
                return false;
            }
            data.truncate(len);
            self.show(&data, word(8) as usize, word(12) as usize)
        });
        if !ok {
            self.broken += 1;
        }
    }

    fn show(&mut self, jpeg: &[u8], x: usize, y: usize) -> bool {
        let mut d = jpeg_decoder::Decoder::new(jpeg);
        let Ok(px) = d.decode() else { return false };
        let Some(i) = d.info() else { return false };
        let (w, h) = (i.width as usize, i.height as usize);
        if i.pixel_format != jpeg_decoder::PixelFormat::RGB24
            || i.coding_process == jpeg_decoder::CodingProcess::DctProgressive
            || !simple_blocks(jpeg)
            || x + w > SCREEN.0
            || y + h > SCREEN.1
        {
            return false;
        }
        self.screen.resize(SCREEN.0 * SCREEN.1 * 3, 0);
        for row in 0..h {
            let to = ((y + row) * SCREEN.0 + x) * 3;
            self.screen[to..to + w * 3].copy_from_slice(&px[row * w * 3..(row + 1) * w * 3]);
        }
        self.shown += 1;
        self.pictures.push([x as u32, y as u32, w as u32, h as u32]);
        if self.pictures.len() > 64 {
            self.pictures.remove(0);
        }
        true
    }
}

struct Dev {
    info: SimInfo,
    kind: DeviceType,
    state: Mutex<DevState>,
}

#[derive(Default)]
struct DevState {
    plugged: bool,
    serial: String,
    firmware: VersionNumber,
    faults: Faults,
    sent: Vec<Vec<u8>>,
    inbox: VecDeque<Vec<u8>>,
    /// Changes that show after the next read (`late_changes`).
    late: Vec<([u8; 3], [u8; 4])>,
    claimed: bool,
    stalled: bool,
    opens: usize,
    registers: HashMap<[u8; 3], [u8; 4]>,
    /// Lantern Audio change: the settings it was plugged in with, which a
    /// device that forgets across a sleep holds again.
    registers_at_plug: HashMap<[u8; 3], [u8; 4]>,
    reads: usize,
    firmware_reads: usize,
    /// Lantern Audio change: firmware put on the device (None: the made-up
    /// image worked out from model and version).
    flash: Option<Vec<u8>>,
    /// Lantern Audio change: a firmware write started and didn't finish,
    /// so the device can only start in firmware mode.
    flash_broken: bool,
    /// Lantern Audio change (Studio): the second PC's apps and the Link
    /// channel number each is on; None when no second PC is there.
    pc2: Option<Vec<(u8, String)>>,
    /// Lantern Audio change: how many app-link changes the device took.
    app_links_set: usize,
    /// Lantern Audio change: a Mix's knobs, buttons, screen and lights.
    mix: MixState,
}

impl Dev {
    /// Older Mix firmware reports knobs and buttons by itself; newer firmware
    /// (after 1.2.0.80) only when asked.
    fn tell_input(&self, s: &mut DevState) {
        if s.claimed && !s.mix.locked_up && s.firmware <= VersionNumber(1, 2, 0, 80) {
            let r = s.mix.input();
            s.inbox.push_back(r);
        }
    }

    /// A packet for a Mix or Mix Create that isn't part of opening it.
    fn mix_receive(&self, s: &mut DevState, data: &[u8]) -> Result<(), TransferError> {
        match data {
            [0, 0, 0, 5] if s.faults.input_fails => return Err(TransferError::Cancelled),
            [0, 0, 0, 5] => {
                let r = s.mix.input();
                s.inbox.push_back(r);
            }
            [0, 0, 0, 0xf1] => s.mix.pings += 1,
            [0, 0, 0, 4, b, ..] => s.mix.brightness = *b,
            [0, 1, 0, 4, off, ..] => s.mix.screen_on = *off == 0,
            [1, 7, 0, 4, b, ..] => s.mix.button_brightness = *b,
            [1, n @ 0..=6, 0, 4, b, g, r, _] => s.mix.lights[*n as usize] = [*r, *g, *b],
            _ if data.len() == 1024 && data[3] == 0x50 => {
                s.mix.slow += 1;
                if s.faults.slow_screen && s.mix.slow % 97 < 20 {
                    return Err(TransferError::Cancelled);
                }
                s.mix.picture_piece(data);
            }
            _ => {}
        }
        Ok(())
    }

    fn unplug(&self) {
        {
            let mut s = lock(&self.state);
            if !s.plugged {
                return;
            }
            s.plugged = false;
            s.inbox.clear();
        }
        if let Some(bus) = active() {
            let had = {
                let mut list = lock(&bus.devices);
                let before = list.len();
                list.retain(|d| d.info.id != self.info.id);
                before != list.len()
            };
            if had {
                let id = self.info.id;
                bus.tell(|| Hotplug::Disconnected(DeviceId::Sim(id)));
            }
        }
    }

    fn is_audio(&self) -> bool {
        matches!(self.kind, DeviceType::BeacnMic | DeviceType::BeacnStudio)
    }

    /// The device's side of a packet from the library.
    fn receive(&self, data: &[u8]) -> Result<(), TransferError> {
        if data.len() == 1024 {
            let takes = lock(&self.state).faults.piece_takes;
            std::thread::sleep(takes);
        }
        let vanish = {
            let mut s = lock(&self.state);
            if !s.plugged {
                return Err(TransferError::Disconnected);
            }
            if s.mix.locked_up {
                return Err(TransferError::Cancelled);
            }
            // Pictures are big and many; their pieces are checked as they
            // come instead of kept.
            if data.len() != 1024 {
                s.sent.push(data.to_vec());
            }
            s.faults.vanish_on_open
        };
        if vanish {
            self.unplug();
            return Err(TransferError::Disconnected);
        }

        let mut s = lock(&self.state);
        // Opening: the library sends two "who are you" packets and then
        // reads one answer with the firmware version and serial number.
        let last = if self.is_audio() { 0xa1 } else { 0x01 };
        if data == [0, 0, 0, last] && !s.faults.silent {
            let reply = info_reply(&s, last);
            s.inbox.push_back(reply);
            return Ok(());
        }
        if s.faults.silent {
            return Ok(());
        }
        // Lantern Audio change (Studio second port): the list of apps on the
        // second PC. Only a Studio answers it.
        if data == [0x00, 0x00, 0x01, 0xac] && self.kind == DeviceType::BeacnStudio {
            let reply = linked_apps_reply(&s);
            s.inbox.push_back(reply);
            return Ok(());
        }
        // Lantern Audio change (Studio second port): move one of the second
        // PC's apps to another Link channel. Laid out the way set_app_link
        // builds it: 3-byte length, 0xac, [length, channel, name, 6 bytes].
        if data.len() > 4 + 8 && data[3] == 0xac && self.kind == DeviceType::BeacnStudio {
            if !s.faults.ignore_changes
                && let Some((channel, name)) = app_link_change(data)
                && let Some(apps) = s.pc2.as_mut()
                && let Some(app) = apps.iter_mut().find(|(_, n)| *n == name)
            {
                app.0 = channel;
                s.app_links_set += 1;
            }
            return Ok(());
        }
        if !self.is_audio() {
            return self.mix_receive(&mut s, data);
        }
        // Reading a setting: three key bytes and 0xa3. The answer repeats the
        // key, then 0xa4 and the four value bytes.
        if data.len() == 4 && data[3] == 0xa3 && !s.faults.ignore_reads {
            let key = [data[0], data[1], data[2]];
            let value = if s.faults.bad_values {
                [0xff, 0xff, 0xff, 0x7f]
            } else {
                s.registers.get(&key).copied().unwrap_or([0; 4])
            };
            s.reads += 1;
            let mut reply = key.to_vec();
            reply.push(0xa4);
            reply.extend_from_slice(&value);
            s.inbox.push_back(reply);
            for (k, v) in std::mem::take(&mut s.late) {
                s.registers.insert(k, v);
            }
        }
        // Changing a setting: key, 0xa4, value. Only reaches here when the
        // packet guard let it through (the app switched to changing settings).
        if data.len() == 8 && data[3] == 0xa4 && !s.faults.ignore_changes {
            let key = [data[0], data[1], data[2]];
            let mut value = [data[4], data[5], data[6], data[7]];
            // Headphone balance is sent as a decimal number and read back as
            // a whole one (as beacn-lib expects of the real devices).
            if key == [0x0c, 0x00, 0x00] {
                value = (f32::from_le_bytes(value).round() as i32).to_le_bytes();
            }
            if s.faults.late_changes {
                s.late.push((key, value));
            } else {
                s.registers.insert(key, value);
            }
        }
        Ok(())
    }

    async fn reply(&self, capacity: usize, timeout: Duration) -> Result<Vec<u8>, TransferError> {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let mut s = lock(&self.state);
                if !s.plugged {
                    return Err(TransferError::Disconnected);
                }
                if s.faults.stall_first_read && !s.stalled {
                    s.stalled = true;
                    return Err(TransferError::Stall);
                }
                if let Some(mut r) = s.inbox.pop_front() {
                    r.truncate(capacity.max(1));
                    return Ok(r);
                }
            }
            if Instant::now() >= deadline {
                // nusb reports a timed-out transfer as cancelled.
                return Err(TransferError::Cancelled);
            }
            sleep(Duration::from_millis(2)).await;
        }
    }
}

/// The opening answer: four header bytes, the packed firmware version, then
/// the serial number ending in a zero byte. This is the layout
/// `common::get_device_info` reads.
fn info_reply(s: &DevState, last: u8) -> Vec<u8> {
    let VersionNumber(major, minor, patch, build) = s.firmware;
    let packed = (major.min(0xf) << 28) | (minor.min(0xf) << 24) | (patch.min(0xff) << 16) | build.min(0xffff);
    let mut r = vec![0, 0, 0, last];
    r.extend_from_slice(&packed.to_le_bytes());
    if s.faults.short_info {
        r.truncate(6);
        return r;
    }
    if s.faults.garbled_serial {
        r.extend_from_slice(&[0xff, 0xfe, 0x01, 0x7f]);
    } else {
        r.extend_from_slice(s.serial.as_bytes());
    }
    r.push(0);
    r.resize(64.max(r.len()), 0);
    r
}

/// Lantern Audio change (Studio second port): the linked-app answer. Three
/// length bytes (all 0xff when no second PC is there), 0xac, then one record
/// per app: [name length, channel, name], ending in a zero byte. How the
/// real Studio lays this out is taken from how beacn-lib reads it; a real
/// Studio still has to confirm it.
fn linked_apps_reply(s: &DevState) -> Vec<u8> {
    let Some(apps) = &s.pc2 else {
        return vec![0xff, 0xff, 0xff, 0xac];
    };
    let mut body = vec![];
    for (channel, name) in apps {
        let name = &name.as_bytes()[..name.len().min(255)];
        body.push(name.len() as u8);
        body.push(*channel);
        body.extend_from_slice(name);
    }
    if s.faults.pc2_bad_name {
        body.extend_from_slice(&[3, 1, 0xff, 0xfe, b'x']);
    }
    if s.faults.pc2_cut_record && !body.is_empty() {
        body.truncate(body.len() - 1);
    }
    if !s.faults.pc2_no_terminator {
        body.push(0);
    }
    let claimed = if s.faults.pc2_short_reply { body.len() + 16 } else { body.len() };
    let mut r = (claimed as u32).to_le_bytes()[..3].to_vec();
    r.push(0xac);
    r.extend_from_slice(&body);
    r
}

/// Lantern Audio change (Studio second port): read an app-link change the
/// way set_app_link builds it. None for anything that doesn't fit exactly.
fn app_link_change(p: &[u8]) -> Option<(u8, String)> {
    let len = p[0] as usize | (p[1] as usize) << 8 | (p[2] as usize) << 16;
    let body = p.get(4..)?;
    if len != body.len() || body.len() < 2 + 6 + 1 || body[0] as usize + 2 != body.len() {
        return None;
    }
    let channel = body[1];
    if channel > 4 {
        return None;
    }
    let name = std::str::from_utf8(&body[2..body.len() - 6]).ok()?;
    Some((channel, name.to_string()))
}

/// Ends a simulated claim when the last clone of its interface goes away.
struct Claim(Arc<Dev>);

impl Drop for Claim {
    fn drop(&mut self) {
        let mut s = lock(&self.0.state);
        s.claimed = false;
        s.inbox.clear();
        // Let go of partway through a picture: a real Mix can lock up.
        if s.mix.part.take().is_some() && s.plugged {
            s.mix.locked_up = true;
        }
    }
}

/// A claimed interface on a simulated device.
#[derive(Clone)]
pub struct SimInterface(Arc<Claim>);

impl Debug for SimInterface {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "SimInterface({})", self.0.0.info.id)
    }
}

fn gone() -> UsbError {
    UsbError::Sim(ErrorKind::Disconnected, "the simulated device was unplugged")
}

fn dev_for(info: &SimInfo) -> Result<Arc<Dev>, UsbError> {
    active().and_then(|b| b.find(info.id)).ok_or_else(gone)
}

pub(crate) fn open(info: &SimInfo) -> Result<SimInfo, UsbError> {
    let dev = dev_for(info)?;
    let mut s = lock(&dev.state);
    if !s.plugged {
        return Err(gone());
    }
    if s.faults.no_permission {
        return Err(UsbError::Sim(ErrorKind::PermissionDenied, "permission denied (simulated)"));
    }
    s.opens += 1;
    Ok(info.clone())
}

pub(crate) fn claim(info: &SimInfo, interface: u8) -> Result<SimInterface, UsbError> {
    let dev = dev_for(info)?;
    let want = if dev.is_audio() { 3 } else { 0 };
    let mut s = lock(&dev.state);
    if !s.plugged {
        return Err(gone());
    }
    if interface != want {
        return Err(UsbError::Sim(ErrorKind::NotFound, "no such interface (simulated)"));
    }
    if s.faults.busy || s.claimed {
        return Err(UsbError::Sim(ErrorKind::Busy, "the device is in use by another program (simulated)"));
    }
    s.claimed = true;
    drop(s);
    Ok(SimInterface(Arc::new(Claim(dev))))
}

impl SimInterface {
    fn dev(&self) -> &Arc<Dev> {
        &self.0.0
    }

    pub(crate) fn check(&self) -> Result<(), UsbError> {
        if lock(&self.dev().state).plugged { Ok(()) } else { Err(gone()) }
    }

    pub(crate) fn endpoint(&self, address: u8) -> Result<(), UsbError> {
        self.check()?;
        if address == 0x03 || address == 0x83 {
            Ok(())
        } else {
            Err(UsbError::Sim(ErrorKind::NotFound, "no such endpoint (simulated)"))
        }
    }

    pub(crate) fn max_packet_size(&self) -> usize {
        if self.dev().is_audio() { 512 } else { 64 }
    }

    pub(crate) fn send(&self, data: &[u8]) -> Result<(), TransferError> {
        self.dev().receive(data)
    }

    pub(crate) async fn read(&self, capacity: usize, timeout: Duration) -> Result<Vec<u8>, TransferError> {
        self.dev().reply(capacity, timeout).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MaybeFuture;
    use crate::audio::open_audio_device;
    use crate::controller::open_control_device;
    use crate::guard::{PacketClass, classify};
    use crate::manager::{
        DeviceLocation, HotPlugMessage, HotPlugThreadManagement, get_beacn_mic_devices, get_beacn_mix_create_device,
        get_beacn_mix_device, get_beacn_studio_devices, spawn_hotplug_handler,
    };

    /// The simulated bus is one per process, so these tests take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn turn() -> MutexGuard<'static, ()> {
        TURN.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn locations(kind: DeviceType) -> Vec<DeviceLocation> {
        match kind {
            DeviceType::BeacnMic => get_beacn_mic_devices().wait(),
            DeviceType::BeacnStudio => get_beacn_studio_devices().wait(),
            DeviceType::BeacnMix => get_beacn_mix_device().wait(),
            DeviceType::BeacnMixCreate => get_beacn_mix_create_device().wait(),
        }
    }

    /// Open a device and return its serial and firmware, or the error text.
    fn identify(kind: DeviceType, loc: DeviceLocation) -> Result<(String, VersionNumber), String> {
        match kind {
            DeviceType::BeacnMic | DeviceType::BeacnStudio => open_audio_device(loc)
                .wait()
                .map(|d| (d.get_serial(), d.get_version()))
                .map_err(|e| e.to_string()),
            _ => {
                let (tx, _rx) = flume::unbounded();
                open_control_device(loc, None, tx).wait().map(|d| (d.get_serial(), d.get_version())).map_err(|e| e.to_string())
            }
        }
    }

    const KINDS: [DeviceType; 4] =
        [DeviceType::BeacnMic, DeviceType::BeacnStudio, DeviceType::BeacnMix, DeviceType::BeacnMixCreate];

    fn only_safe_packets(dev: &SimDevice) {
        for p in dev.sent() {
            let class = classify(&p);
            assert!(
                matches!(class, PacketClass::Read | PacketClass::Keepalive),
                "{:?} was sent a {class:?} packet {p:02x?}",
                dev.kind()
            );
        }
    }

    #[test]
    fn every_model_is_found_and_identified() {
        let _t = turn();
        let bus = install();
        for kind in KINDS {
            let dev = bus.plug(SimSpec::new(kind));
            let locs = locations(kind);
            assert_eq!(locs.len(), 1, "{kind:?}");
            assert_eq!(locs[0].bus_id, BUS_ID);
            let (serial, fw) = identify(kind, locs[0].clone()).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
            assert_eq!(serial, dev.serial());
            assert_eq!(fw, SimSpec::new(kind).firmware);
            only_safe_packets(&dev);
            assert!(!dev.sent().is_empty());
        }
        uninstall();
    }

    fn wait_for(what: &str, ok: impl Fn() -> bool) {
        let started = Instant::now();
        while !ok() {
            assert!(started.elapsed() < Duration::from_secs(10), "never happened: {what}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    type Controller = Arc<Box<dyn crate::controller::BeacnControlDevice>>;

    fn open_mix(dev: &SimDevice, tx: Option<Sender<crate::controller::Interactions>>) -> (Controller, Receiver<()>) {
        let (health_tx, health) = flume::unbounded();
        let loc = DeviceLocation::from(&DeviceInfo::Sim(dev.0.info.clone()));
        (crate::controller::open_controller(loc, tx, health_tx).wait().unwrap(), health)
    }

    #[test]
    fn knobs_and_buttons_are_heard_on_old_and_new_firmware() {
        use crate::controller::{ButtonState::*, Buttons, Dials, Interactions::*};
        let _t = turn();
        let bus = install();
        for (kind, v) in [
            (DeviceType::BeacnMix, VersionNumber(1, 1, 4, 7)),
            (DeviceType::BeacnMix, VersionNumber(1, 2, 1, 84)),
            (DeviceType::BeacnMixCreate, VersionNumber(1, 2, 0, 80)),
            (DeviceType::BeacnMixCreate, VersionNumber(1, 2, 0, 81)),
        ] {
            let dev = bus.plug(SimSpec::new(kind).firmware(v));
            let (tx, rx) = flume::unbounded();
            let (d, health) = open_mix(&dev, Some(tx));
            let next = || rx.recv_timeout(std::time::Duration::from_secs(5)).expect("an input");
            wait_for("the lights get their brightness", || dev.mix().button_brightness == 8);
            dev.turn(0, 1);
            assert_eq!(next(), DialChanged(Dials::Dial1, 1), "{v:?}");
            dev.turn(3, -7);
            assert_eq!(next(), DialChanged(Dials::Dial4, -7));
            for b in [Buttons::Dial2, Buttons::Audience4, Buttons::AudienceMix, Buttons::PageRight] {
                dev.button(b, true);
                assert_eq!(next(), ButtonPress(b, Press));
                dev.button(b, false);
                assert_eq!(next(), ButtonPress(b, Release));
            }
            // Closing it lets go of it, and says so.
            drop(d);
            health.recv_timeout(std::time::Duration::from_secs(5)).expect("closed");
            assert!(!dev.is_claimed(), "a closed Mix is free for other programs");
            assert!(!dev.mix().locked_up);
            dev.unplug();
        }
        uninstall();
    }

    #[test]
    fn lights_and_brightness_reach_a_mix_only_when_used_as_a_controller() {
        use crate::controller::{ButtonLighting, messages::Message};
        use crate::types::RGBA;
        let _t = turn();
        let bus = install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMixCreate));
        let (d, _health) = open_mix(&dev, None);
        let red = RGBA { red: 200, green: 10, blue: 30, alpha: 255 };
        d.handle_message(Message::ButtonColour(ButtonLighting::Dial3, red)).wait().unwrap();
        d.handle_message(Message::ButtonBrightness(3)).wait().unwrap();
        d.handle_message(Message::DisplayBrightness(66)).wait().unwrap();
        for (secs, ok) in [(0, true), (30, true), (900, true), (3600, true), (29, false), (3601, false)] {
            assert_eq!(d.handle_message(Message::DisplayDimTime(Duration::from_secs(secs))).wait().is_ok(), ok, "{secs}");
        }
        let m = dev.mix();
        assert_eq!((m.lights[2], m.button_brightness, m.brightness, m.screen_on), ([200, 10, 30], 3, 66, true));
        dev.unplug();

        // Opened the plain way, its thread can't even set the brightness.
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMixCreate));
        let (tx, health) = flume::unbounded();
        let loc = DeviceLocation::from(&DeviceInfo::Sim(dev.0.info.clone()));
        let d = open_control_device(loc, None, tx).wait().unwrap();
        health.recv_timeout(std::time::Duration::from_secs(5)).expect("the thread stopped");
        assert!(d.handle_message(Message::ButtonBrightness(3)).wait().is_err());
        only_safe_packets(&dev);
        uninstall();
    }

    /// A picture too big to go out between two input polls.
    fn big_picture() -> crate::controller::messages::Message {
        // A real 1x1 baseline JPEG with a long comment in it.
        let mut jpeg = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dot.jpg")).unwrap();
        for _ in 0..12 {
            let mut comment = vec![0xff, 0xfe, 0xff, 0x00];
            comment.resize(2 + 0xff00, b'x');
            jpeg.splice(2..2, comment);
        }
        crate::controller::messages::Message::Image(0, 0, Arc::new(jpeg))
    }

    #[test]
    fn a_picture_past_the_limit_is_never_started() {
        use crate::controller::messages::Message;
        let _t = turn();
        let bus = install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let (d, _health) = open_mix(&dev, None);
        let Message::Image(x, y, small) = big_picture() else { unreachable!() };
        let mut jpeg = small.to_vec();
        while jpeg.len() <= crate::guard::MAX_PICTURE {
            let mut comment = vec![0xff, 0xfe, 0xff, 0x00];
            comment.resize(2 + 0xff00, b'x');
            jpeg.splice(2..2, comment);
        }
        assert!(d.handle_message(Message::Image(x, y, Arc::new(jpeg))).wait().is_err());
        assert_eq!(dev.mix().pieces, 0);
        assert!(d.handle_message(Message::Image(x, y, small)).wait().is_ok(), "one within it still goes");
        assert!(dev.mix().pieces > 0);
        uninstall();
    }

    /// More than ten seconds for one picture, while something else waits.
    #[test]
    fn a_slow_picture_is_finished_before_letting_go() {
        use crate::controller::messages::Message;
        let _t = turn();
        let bus = install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let (d, health) = open_mix(&dev, None);
        dev.set_faults(Faults { piece_takes: std::time::Duration::from_millis(15), ..Faults::default() });
        let sending = d.clone();
        let picture = std::thread::spawn(move || sending.handle_message(big_picture()).wait().is_ok());
        wait_for("the picture is on its way", || dev.mix().pieces > 0);
        let started = std::time::Instant::now();
        std::thread::sleep(std::time::Duration::from_secs(4));
        assert!(d.handle_message(Message::ButtonBrightness(3)).wait().is_ok(), "it had its turn after");
        assert!(picture.join().unwrap(), "it got there");
        assert!(started.elapsed() > std::time::Duration::from_secs(10), "it was slow enough to tell");
        drop(d);
        health.recv_timeout(std::time::Duration::from_secs(5)).expect("closed");
        let m = dev.mix();
        assert!(m.shown == 1 && !m.locked_up && m.broken == 0);
        uninstall();
    }

    #[test]
    fn a_failed_input_poll_never_cuts_a_picture_off() {
        let _t = turn();
        let bus = install();
        for n in 0..6u64 {
            let dev = bus.plug(SimSpec::new(DeviceType::BeacnMixCreate).firmware(VersionNumber(1, 2, 1, 84)));
            let (d, health) = open_mix(&dev, None);
            wait_for("awake", || dev.mix().button_brightness == 8);
            let sending = d.clone();
            let picture = std::thread::spawn(move || {
                for _ in 0..20 {
                    if sending.handle_message(big_picture()).wait().is_err() {
                        break;
                    }
                }
            });
            std::thread::sleep(std::time::Duration::from_millis(280 + n * 9));
            dev.set_faults(Faults { input_fails: true, ..Faults::default() });
            health.recv_timeout(std::time::Duration::from_secs(10)).expect("it gives up on the device");
            picture.join().unwrap();
            let m = dev.mix();
            assert!(m.shown > 0 && !m.locked_up && m.broken == 0, "run {n}: {} shown, locked up: {}, {} broken", m.shown, m.locked_up, m.broken);
            drop(d);
            dev.unplug();
        }
        uninstall();
    }

    #[test]
    fn unplugged_while_waking_up_nothing_is_left_waiting() {
        use crate::controller::messages::Message;
        let _t = turn();
        let bus = install();
        for wait in [0, 60, 150, 300] {
            let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix));
            let (d, health) = open_mix(&dev, None);
            let (tx, rx) = flume::unbounded();
            let sender = std::thread::spawn(move || {
                let _ = tx.send(d.handle_message(Message::ButtonBrightness(3)).wait().is_ok());
            });
            std::thread::sleep(std::time::Duration::from_millis(wait));
            dev.unplug();
            health.recv_timeout(std::time::Duration::from_secs(5)).expect("the thread stopped");
            rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the message was answered or given up on");
            sender.join().unwrap();
        }
        uninstall();
    }

    #[test]
    fn letting_go_partway_through_a_picture_locks_a_simulated_mix() {
        let _t = turn();
        let bus = install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let iface = claim(&dev.0.info, 0).unwrap();
        let mut piece = vec![0u8; 1024];
        piece[3] = 0x50;
        iface.send(&piece).unwrap();
        drop(iface);
        assert!(dev.mix().locked_up);
        assert!(identify(DeviceType::BeacnMix, locations(DeviceType::BeacnMix).remove(0)).is_err());
        // Pieces out of order are noticed too.
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix));
        let iface = claim(&dev.0.info, 0).unwrap();
        piece[0] = 2;
        iface.send(&piece).unwrap();
        assert_eq!(dev.mix().broken, 1);
        uninstall();
    }

    #[test]
    fn a_closed_device_can_be_opened_again() {
        let _t = turn();
        let bus = install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMic));
        let loc = locations(DeviceType::BeacnMic).remove(0);
        {
            let d = open_audio_device(loc.clone()).wait().unwrap();
            assert!(dev.is_claimed());
            // A second program can't open it while the first has it.
            let err = identify(DeviceType::BeacnMic, loc.clone()).unwrap_err();
            assert!(err.to_lowercase().contains("busy"), "{err}");
            drop(d);
        }
        assert!(!dev.is_claimed(), "closing must release the device");
        identify(DeviceType::BeacnMic, loc).unwrap();
        uninstall();
    }

    #[test]
    fn faults_give_errors_not_crashes() {
        let _t = turn();
        let bus = install();
        let cases: Vec<(Faults, &str)> = vec![
            (Faults { no_permission: true, ..Faults::default() }, "permission"),
            (Faults { busy: true, ..Faults::default() }, "busy"),
            (Faults { short_info: true, ..Faults::default() }, ""),
            (Faults { vanish_on_open: true, ..Faults::default() }, ""),
        ];
        for kind in KINDS {
            for (f, want) in &cases {
                let dev = bus.plug(SimSpec::new(kind).faults(f.clone()));
                let loc = DeviceLocation::from(&DeviceInfo::Sim(dev.0.info.clone()));
                let err = identify(kind, loc).expect_err(&format!("{kind:?} {f:?} should fail"));
                assert!(err.to_lowercase().contains(want), "{kind:?} {f:?}: {err}");
                assert!(!dev.is_claimed(), "{kind:?} {f:?}: a failed open must not keep the device");
                only_safe_packets(&dev);
                dev.unplug();
            }
        }
        uninstall();
    }

    #[test]
    fn a_silent_device_times_out() {
        let _t = turn();
        let bus = install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMix).faults(Faults { silent: true, ..Faults::default() }));
        let started = Instant::now();
        let loc = locations(DeviceType::BeacnMix).remove(0);
        assert!(identify(DeviceType::BeacnMix, loc).is_err());
        // The library waits 2 seconds for the opening answer.
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!dev.is_claimed());
        uninstall();
    }

    #[test]
    fn a_stall_is_cleared_and_opening_carries_on() {
        let _t = turn();
        let bus = install();
        for kind in KINDS {
            let dev = bus.plug(SimSpec::new(kind).faults(Faults { stall_first_read: true, ..Faults::default() }));
            let loc = DeviceLocation::from(&DeviceInfo::Sim(dev.0.info.clone()));
            assert_eq!(identify(kind, loc).unwrap().0, dev.serial());
            dev.unplug();
        }
        uninstall();
    }

    #[test]
    fn an_unreadable_serial_is_empty_not_a_crash() {
        let _t = turn();
        let bus = install();
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnStudio).faults(Faults { garbled_serial: true, ..Faults::default() }));
        let loc = DeviceLocation::from(&DeviceInfo::Sim(dev.0.info.clone()));
        assert_eq!(identify(DeviceType::BeacnStudio, loc).unwrap().0, "");
        uninstall();
    }

    #[test]
    fn other_usb_devices_are_ignored() {
        let _t = turn();
        let bus = install();
        let mut s = SimSpec::new(DeviceType::BeacnMic);
        s.vendor_id = Some(0x1234);
        bus.plug(s);
        let mut s = SimSpec::new(DeviceType::BeacnMic);
        s.product_id = Some(0x0099);
        bus.plug(s);
        for kind in KINDS {
            assert!(locations(kind).is_empty(), "{kind:?}");
        }
        uninstall();
    }

    #[test]
    fn hotplug_sees_plugs_and_unplugs() {
        let _t = turn();
        let bus = install();
        let early = bus.plug(SimSpec::new(DeviceType::BeacnStudio));
        let (tx, rx) = flume::unbounded();
        let (mtx, mrx) = flume::unbounded();
        let handle = spawn_hotplug_handler(tx, mrx);
        let next = || rx.recv_timeout(std::time::Duration::from_secs(3)).expect("hotplug message");

        // Devices already there are reported first.
        assert!(matches!(next(), HotPlugMessage::DeviceAttached(_, DeviceType::BeacnStudio, _)));
        let late = bus.plug(SimSpec::new(DeviceType::BeacnMixCreate));
        let HotPlugMessage::DeviceAttached(loc, DeviceType::BeacnMixCreate, _) = next() else { panic!("expected attach") };
        assert_eq!(loc, DeviceLocation::from(&DeviceInfo::Sim(late.0.info.clone())));
        late.unplug();
        assert!(matches!(next(), HotPlugMessage::DeviceRemoved(l) if l == loc));
        early.unplug();
        assert!(matches!(next(), HotPlugMessage::DeviceRemoved(_)));
        // Unplugging twice tells nobody twice.
        early.unplug();
        assert!(rx.recv_timeout(std::time::Duration::from_millis(300)).is_err());

        mtx.send(HotPlugThreadManagement::Quit).unwrap();
        handle.join().unwrap();
        uninstall();
    }

    #[test]
    fn nothing_but_known_packets_ever_reach_a_device() {
        let _t = turn();
        let bus = install();
        // Packets the library might be asked to send, including made-up
        // firmware-style commands. The guard must stop the unknown ones
        // before they reach the device.
        let dev = bus.plug(SimSpec::new(DeviceType::BeacnMic));
        let loc = locations(DeviceType::BeacnMic).remove(0);
        let d = open_audio_device(loc).wait().unwrap();
        let mut n = 0u32;
        for cmd in 0u8..=255 {
            for len in [4usize, 8, 64] {
                let mut p = vec![0u8; len];
                p[3] = cmd;
                p[0] = (n % 7) as u8;
                n += 1;
                let _ = crate::audio::send_raw_for_tests(&*d, p).wait();
            }
        }
        only_safe_packets(&dev);
        drop(d);
        uninstall();
    }

    /// Put the packet guard back to read-only when a test ends, even if it fails.
    struct ReadOnlyAfter;
    impl Drop for ReadOnlyAfter {
        fn drop(&mut self) {
            crate::guard::set_mode(crate::guard::WriteMode::ReadOnly);
        }
    }

    fn open_mic(bus: &SimBus, spec: SimSpec) -> (SimDevice, Box<dyn crate::audio::BeacnAudioDevice>) {
        let dev = bus.plug(spec);
        let loc = locations(dev.kind()).into_iter().last().unwrap();
        (dev, open_audio_device(loc).wait().unwrap())
    }

    #[test]
    fn settings_are_read_from_the_device() {
        use crate::audio::messages::Message;
        use crate::audio::messages::mic_setup::MicSetup;
        let _t = turn();
        let bus = install();
        let gain = Message::MicSetup(MicSetup::GetMicGain);
        let v = SimSpec::new(DeviceType::BeacnMic).firmware;
        let held = Message::MicSetup(MicSetup::MicGain(14u32.into()));
        let (dev, d) = open_mic(&bus, SimSpec::new(DeviceType::BeacnMic).registers(vec![(held.to_beacn_key(v), held.to_beacn_value(v))]));
        let got = d.handle_message(gain).wait().unwrap();
        assert!(matches!(got, Message::MicSetup(MicSetup::MicGain(g)) if g.0 == 14), "{got:?}");
        // Turned on the device itself, then read again.
        dev.set_register(held.to_beacn_key(v), Message::MicSetup(MicSetup::MicGain(9u32.into())).to_beacn_value(v));
        let got = d.handle_message(gain).wait().unwrap();
        assert!(matches!(got, Message::MicSetup(MicSetup::MicGain(g)) if g.0 == 9), "{got:?}");
        assert_eq!(dev.reads(), 2);
        only_safe_packets(&dev);
        drop(d);
        uninstall();
    }

    #[test]
    fn unreadable_or_unanswered_settings_are_errors() {
        use crate::audio::messages::Message;
        use crate::audio::messages::mic_setup::MicSetup;
        let _t = turn();
        let bus = install();
        // A setting the device never held reads as zeros, which is out of
        // range for the Mic's gain: an error, not a crash.
        let (_dev, d) = open_mic(&bus, SimSpec::new(DeviceType::BeacnMic));
        assert!(d.handle_message(Message::MicSetup(MicSetup::GetMicGain)).wait().is_err());
        drop(d);
        let (dev, d) = open_mic(&bus, SimSpec::new(DeviceType::BeacnMic).faults(Faults { bad_values: true, ..Faults::default() }));
        assert!(d.handle_message(Message::MicSetup(MicSetup::GetMicGain)).wait().is_err());
        dev.set_faults(Faults { ignore_reads: true, ..Faults::default() });
        let started = std::time::Instant::now();
        assert!(d.handle_message(Message::MicSetup(MicSetup::GetMicGain)).wait().is_err());
        assert!(started.elapsed() < Duration::from_secs(10), "a read that's never answered gives up");
        drop(d);
        uninstall();
    }

    #[test]
    fn changes_reach_the_device_only_when_allowed() {
        use crate::audio::messages::Message;
        use crate::audio::messages::mic_setup::MicSetup;
        use crate::guard::{WriteMode, set_mode};
        let _t = turn();
        let _after = ReadOnlyAfter;
        let bus = install();
        let v = SimSpec::new(DeviceType::BeacnMic).firmware;
        let start = Message::MicSetup(MicSetup::MicGain(10u32.into()));
        let key = start.to_beacn_key(v);
        let (dev, d) = open_mic(&bus, SimSpec::new(DeviceType::BeacnMic).registers(vec![(key, start.to_beacn_value(v))]));
        let change = Message::MicSetup(MicSetup::MicGain(16u32.into()));

        set_mode(WriteMode::ReadOnly);
        assert!(d.handle_message(change).wait().is_err());
        assert_eq!(dev.register(key), Some(start.to_beacn_value(v)), "refused before it left the computer");
        only_safe_packets(&dev);

        set_mode(WriteMode::Settings);
        assert!(d.handle_message(change).wait().is_ok());
        assert_eq!(dev.register(key), Some(change.to_beacn_value(v)));
        set_mode(WriteMode::ReadOnly);
        drop(d);
        uninstall();
    }

    /// A scope held on one thread doesn't let another thread's setting
    /// packet through (say a Mix's own thread starting up at that moment).
    #[test]
    fn a_settings_scope_counts_only_on_its_own_thread() {
        use crate::guard::{Refusal, WriteMode, allow_settings, check, set_mode};
        let _t = turn();
        let _after = ReadOnlyAfter;
        set_mode(WriteMode::ReadOnly);
        let set = [0x12, 0x34, 0x56, 0xa4, 1, 2, 3, 4];
        let _scope = allow_settings();
        assert!(check(&set).is_ok());
        let other = std::thread::spawn(move || check(&set)).join().unwrap();
        assert_eq!(other, Err(Refusal::ReadOnly), "another thread stays read-only");
    }

    #[test]
    fn a_settings_scope_allows_changes_only_while_held() {
        use crate::guard::{Refusal, WriteMode, allow_settings, check, set_mode};
        let _t = turn();
        let _after = ReadOnlyAfter;
        set_mode(WriteMode::ReadOnly);
        let set = [0x12, 0x34, 0x56, 0xa4, 1, 2, 3, 4];
        assert_eq!(check(&set), Err(Refusal::ReadOnly));
        {
            let _a = allow_settings();
            let b = allow_settings();
            assert_eq!(check(&set), Ok(()));
            drop(b);
            assert_eq!(check(&set), Ok(()), "still held by the first scope");
            let mut fw = vec![0u8; 64];
            fw[3] = 0x7f;
            assert_eq!(check(&fw), Err(Refusal::Unknown), "a scope never lets unknown packets through");
        }
        assert_eq!(check(&set), Err(Refusal::ReadOnly));
    }

    // Lantern Audio change: the Studio's second port (Beacn "Link").

    fn open_studio(bus: &SimBus, spec: SimSpec) -> (SimDevice, Box<dyn crate::audio::BeacnAudioDevice>) {
        open_mic(bus, spec)
    }

    #[test]
    fn a_studio_with_no_second_pc_says_so() {
        let _t = turn();
        let bus = install();
        let (dev, d) = open_studio(&bus, SimSpec::new(DeviceType::BeacnStudio));
        assert_eq!(d.get_linked_apps().wait().unwrap(), None);
        only_safe_packets(&dev);
        drop(d);
        uninstall();
    }

    #[test]
    fn the_second_pcs_apps_are_read_sorted() {
        use crate::audio::LinkChannel::*;
        let _t = turn();
        let bus = install();
        let spec = SimSpec::new(DeviceType::BeacnStudio).pc2(&[(Link2, "Spotify"), (System, "discord"), (Link1, "Game")]);
        let (dev, d) = open_studio(&bus, spec);
        let apps = d.get_linked_apps().wait().unwrap().unwrap();
        let got: Vec<(LinkChannel, &str)> = apps.iter().map(|a| (a.channel, a.name.as_str())).collect();
        assert_eq!(got, vec![(System, "discord"), (Link1, "Game"), (Link2, "Spotify")]);
        // The second PC goes away and comes back with nothing playing.
        dev.disconnect_pc2();
        assert_eq!(d.get_linked_apps().wait().unwrap(), None);
        dev.connect_pc2(&[]);
        assert_eq!(d.get_linked_apps().wait().unwrap(), Some(vec![]));
        only_safe_packets(&dev);
        drop(d);
        uninstall();
    }

    #[test]
    fn odd_linked_app_replies_are_errors_or_read_safely() {
        use crate::audio::LinkChannel::*;
        let _t = turn();
        let bus = install();
        let apps = [(Link3, "OBS"), (Link4, "Game Chat")];
        // No closing zero byte: what was there is still read.
        let f = Faults { pc2_no_terminator: true, ..Faults::default() };
        let (_dev, d) = open_studio(&bus, SimSpec::new(DeviceType::BeacnStudio).pc2(&apps).faults(f));
        assert_eq!(d.get_linked_apps().wait().unwrap().unwrap().len(), 2);
        drop(d);
        // One name that isn't valid UTF-8 is left out; the rest are read.
        let f = Faults { pc2_bad_name: true, ..Faults::default() };
        let (_dev, d) = open_studio(&bus, SimSpec::new(DeviceType::BeacnStudio).pc2(&apps).faults(f));
        let got = d.get_linked_apps().wait().unwrap().unwrap();
        assert_eq!(got.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Game Chat", "OBS"]);
        drop(d);
        // Says it's longer than it is, or a record is cut off: an error.
        for f in [Faults { pc2_short_reply: true, ..Faults::default() }, Faults { pc2_cut_record: true, pc2_no_terminator: true, ..Faults::default() }] {
            let (_dev, d) = open_studio(&bus, SimSpec::new(DeviceType::BeacnStudio).pc2(&apps).faults(f));
            assert!(d.get_linked_apps().wait().is_err());
            drop(d);
        }
        // More apps than fit in one read: an error, not a crash.
        let many: Vec<String> = (0..60).map(|i| format!("A long app name number {i:03}")).collect();
        let many: Vec<(LinkChannel, &str)> = many.iter().map(|n| (Link1, n.as_str())).collect();
        let (_dev, d) = open_studio(&bus, SimSpec::new(DeviceType::BeacnStudio).pc2(&many));
        assert!(d.get_linked_apps().wait().is_err());
        drop(d);
        // A Mic is never asked.
        let (dev, d) = open_mic(&bus, SimSpec::new(DeviceType::BeacnMic));
        assert!(d.get_linked_apps().wait().is_err());
        assert!(!dev.sent().iter().any(|p| p.len() >= 4 && p[3] == 0xac), "nothing sent to a Mic");
        drop(d);
        uninstall();
    }

    #[test]
    fn moving_a_second_pc_app_needs_the_settings_scope() {
        use crate::audio::LinkChannel::*;
        use crate::audio::LinkedApp;
        let _t = turn();
        let _after = ReadOnlyAfter;
        crate::guard::set_mode(crate::guard::WriteMode::ReadOnly);
        let bus = install();
        let (dev, d) = open_studio(&bus, SimSpec::new(DeviceType::BeacnStudio).pc2(&[(System, "Spotify")]));
        let move_it = LinkedApp { channel: Link2, name: "Spotify".into() };
        assert!(d.set_linked_app(move_it.clone()).wait().is_err(), "refused while read-only");
        assert_eq!(dev.pc2_apps().unwrap()[0].0, System);
        {
            let _scope = crate::guard::allow_settings();
            d.set_linked_app(move_it).wait().unwrap();
        }
        assert_eq!(dev.pc2_apps().unwrap()[0].0, Link2);
        assert_eq!(dev.app_links_set(), 1);
        // Names that can't be framed are refused before anything is sent.
        let _scope = crate::guard::allow_settings();
        let sent = dev.sent().len();
        assert!(d.set_linked_app(LinkedApp { channel: Link1, name: String::new() }).wait().is_err());
        assert!(d.set_linked_app(LinkedApp { channel: Link1, name: "x".repeat(250) }).wait().is_err());
        assert_eq!(dev.sent().len(), sent);
        // A name of the longest allowed length passes the guard.
        d.set_linked_app(LinkedApp { channel: Link1, name: "y".repeat(249) }).wait().unwrap();
        for p in dev.sent() {
            assert!(matches!(classify(&p), PacketClass::Read | PacketClass::Setting), "{p:02x?}");
        }
        drop(d);
        uninstall();
    }
}

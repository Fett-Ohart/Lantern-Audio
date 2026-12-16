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

use crate::manager::{DeviceType, PID_BEACN_MIC, PID_BEACN_MIX, PID_BEACN_MIX_CREATE, PID_BEACN_STUDIO, VENDOR_BEACN};
use crate::timers::sleep;
use crate::usb::{DeviceId, DeviceInfo, Hotplug, UsbError};
use crate::version::VersionNumber;
use flume::{Receiver, Sender};
use nusb::ErrorKind;
use nusb::transfer::TransferError;
use std::collections::VecDeque;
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
        }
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
}

/// Public part of a simulated device's bus entry.
#[derive(Debug, Clone)]
pub struct SimInfo {
    pub(crate) id: u64,
    pub(crate) vendor_id: u16,
    pub(crate) product_id: u16,
    pub(crate) address: u8,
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
    claimed: bool,
    stalled: bool,
    opens: usize,
}

impl Dev {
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
        let vanish = {
            let mut s = lock(&self.state);
            if !s.plugged {
                return Err(TransferError::Disconnected);
            }
            s.sent.push(data.to_vec());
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

/// Ends a simulated claim when the last clone of its interface goes away.
struct Claim(Arc<Dev>);

impl Drop for Claim {
    fn drop(&mut self) {
        lock(&self.0.state).claimed = false;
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
}

//! Lantern Audio change: one small layer between beacn-lib and the USB stack.
//!
//! Upstream beacn-lib calls `nusb` directly. Here every USB type the library
//! uses (device info, device, interface, hotplug watch, errors) is our own
//! enum with two kinds: `Real`, which is plain `nusb` and behaves exactly as
//! before, and `Sim`, which talks to the simulated devices in [`crate::sim`].
//!
//! While a simulated bus is installed (`sim::install`), listing and watching
//! devices sees only simulated devices, never real hardware, so tests can't
//! touch a real device by accident. Without one, nothing here changes how
//! the library talks to real hardware.

use crate::sim;
use std::fmt::{Display, Formatter};
use std::hash::Hash;

/// What can go wrong setting up a device. Real errors come from nusb; the
/// simulated bus can only give a kind.
#[derive(Debug)]
pub enum UsbError {
    Real(nusb::Error),
    Sim(nusb::ErrorKind, &'static str),
}

impl UsbError {
    pub fn kind(&self) -> nusb::ErrorKind {
        match self {
            UsbError::Real(e) => e.kind(),
            UsbError::Sim(k, _) => *k,
        }
    }
}

impl Display for UsbError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            UsbError::Real(e) => write!(f, "{e}"),
            UsbError::Sim(_, why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for UsbError {}

impl From<nusb::Error> for UsbError {
    fn from(e: nusb::Error) -> Self {
        UsbError::Real(e)
    }
}

/// Stable id of a connected device, used to match unplug events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceId {
    Real(nusb::DeviceId),
    Sim(u64),
}

/// A device seen on the bus, before it is opened.
#[derive(Debug, Clone)]
pub enum DeviceInfo {
    Real(nusb::DeviceInfo),
    Sim(sim::SimInfo),
}

impl DeviceInfo {
    pub fn vendor_id(&self) -> u16 {
        match self {
            DeviceInfo::Real(i) => i.vendor_id(),
            DeviceInfo::Sim(i) => i.vendor_id,
        }
    }
    pub fn product_id(&self) -> u16 {
        match self {
            DeviceInfo::Real(i) => i.product_id(),
            DeviceInfo::Sim(i) => i.product_id,
        }
    }
    pub fn id(&self) -> DeviceId {
        match self {
            DeviceInfo::Real(i) => DeviceId::Real(i.id()),
            DeviceInfo::Sim(i) => DeviceId::Sim(i.id),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn bus_id(&self) -> &str {
        match self {
            DeviceInfo::Real(i) => i.bus_id(),
            DeviceInfo::Sim(_) => sim::BUS_ID,
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn device_address(&self) -> u8 {
        match self {
            DeviceInfo::Real(i) => i.device_address(),
            DeviceInfo::Sim(i) => i.address,
        }
    }
}

/// An opened device.
#[derive(Debug, Clone)]
pub enum Device {
    Real(nusb::Device),
    Sim(sim::SimInfo),
}

/// A claimed interface of an opened device. Cloning shares the claim; it is
/// released when the last clone is dropped.
#[derive(Debug, Clone)]
pub enum Interface {
    Real(nusb::Interface),
    Sim(sim::SimInterface),
}

/// A plug or unplug event.
pub enum Hotplug {
    Connected(DeviceInfo),
    Disconnected(DeviceId),
}

/// Watches for plug and unplug events.
pub enum Watch {
    Real(nusb::hotplug::HotplugWatch),
    Sim(flume::Receiver<Hotplug>),
}

impl Watch {
    pub fn start() -> Result<Watch, UsbError> {
        if let Some(bus) = sim::active() {
            return Ok(Watch::Sim(bus.watch()));
        }
        Ok(Watch::Real(nusb::watch_devices()?))
    }

    pub async fn next(&mut self) -> Option<Hotplug> {
        match self {
            Watch::Real(w) => {
                use futures_lite::StreamExt;
                match w.next().await? {
                    nusb::hotplug::HotplugEvent::Connected(i) => Some(Hotplug::Connected(DeviceInfo::Real(i))),
                    nusb::hotplug::HotplugEvent::Disconnected(id) => Some(Hotplug::Disconnected(DeviceId::Real(id))),
                }
            }
            Watch::Sim(rx) => rx.recv_async().await.ok(),
        }
    }
}

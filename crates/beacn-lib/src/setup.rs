//! Thin wrappers around the *connection-setup* calls: listing devices,
//! opening one, claiming an interface and picking its alternate setting.
//!
//! Lantern Audio change: each call goes to nusb for real devices, or to the
//! simulated bus (see `crate::sim`) while one is installed.

use crate::sim;
use crate::usb::{Device, DeviceInfo, Interface, UsbError};

pub(crate) async fn list_devices() -> Result<impl Iterator<Item = DeviceInfo>, UsbError> {
    if let Some(bus) = sim::active() {
        return Ok(bus.list().into_iter());
    }
    #[cfg(any(feature = "async", target_arch = "wasm32"))]
    let found = nusb::list_devices().await?;
    #[cfg(not(any(feature = "async", target_arch = "wasm32")))]
    let found = {
        use nusb::MaybeFuture;
        nusb::list_devices().wait()?
    };
    Ok(found.map(DeviceInfo::Real).collect::<Vec<_>>().into_iter())
}

pub(crate) async fn open(info: &DeviceInfo) -> Result<Device, UsbError> {
    match info {
        DeviceInfo::Sim(i) => sim::open(i).map(Device::Sim),
        DeviceInfo::Real(i) => {
            #[cfg(any(feature = "async", target_arch = "wasm32"))]
            let d = i.open().await?;
            #[cfg(not(any(feature = "async", target_arch = "wasm32")))]
            let d = {
                use nusb::MaybeFuture;
                i.open().wait()?
            };
            Ok(Device::Real(d))
        }
    }
}

pub(crate) async fn claim_interface(device: &Device, interface: u8) -> Result<Interface, UsbError> {
    match device {
        Device::Sim(i) => sim::claim(i, interface).map(Interface::Sim),
        Device::Real(d) => {
            #[cfg(any(feature = "async", target_arch = "wasm32"))]
            let i = d.claim_interface(interface).await?;
            #[cfg(not(any(feature = "async", target_arch = "wasm32")))]
            let i = {
                use nusb::MaybeFuture;
                d.claim_interface(interface).wait()?
            };
            Ok(Interface::Real(i))
        }
    }
}

pub(crate) async fn set_alt_setting(interface: &Interface, alt: u8) -> Result<(), UsbError> {
    match interface {
        Interface::Sim(i) => i.check(),
        Interface::Real(i) => {
            #[cfg(any(feature = "async", target_arch = "wasm32"))]
            i.set_alt_setting(alt).await?;
            #[cfg(not(any(feature = "async", target_arch = "wasm32")))]
            {
                use nusb::MaybeFuture;
                i.set_alt_setting(alt).wait()?;
            }
            Ok(())
        }
    }
}

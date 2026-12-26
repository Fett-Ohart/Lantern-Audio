// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Light rings off when Lantern Audio closes, if the person chose that in
//! Settings (off by default).
//!
//! At Quit, and when the desktop ends the app at log-out (SIGTERM, SIGINT
//! and SIGHUP end it like Quit, see cpp/widgets_app.cpp), the window calls
//! `DeviceHub.lights_out_now()`. Each real Mic and Studio that works is sent
//! a brightness of 0; the USB thread finishes what's queued before it lets
//! go of the devices, so the change goes out before the app ends. The
//! profile keeps the brightness it had, so when Lantern Audio starts again
//! and reads the devices, the lights come back as the profile says
//! (`Hub::usb_found`). Nothing is sent while a firmware job has a device.

use crate::device_hub::qobject;
use cxx_qt_lib::QString;
use std::pin::Pin;

/// A firmware update, backup or restore has a device right now.
fn firmware_busy() -> bool {
    crate::fw_update::updating() || crate::firmware_switch::device_in_firmware_mode()
}

impl qobject::DeviceHub {
    pub fn set_lights_out(self: Pin<&mut Self>, on: bool) {
        self.hub_mut().set_lights_out(on);
    }

    pub fn lights_out_now(mut self: Pin<&mut Self>) -> i32 {
        let back = self.as_mut().hub_mut().give_back(firmware_busy());
        let n = self.as_mut().hub_mut().lights_out(firmware_busy());
        if n + back > 0 {
            log::info!("closing: light rings off on {n} devices");
            // Hands the changes to the USB thread.
            self.publish();
        }
        i32::try_from(n).unwrap_or(i32::MAX)
    }

    pub fn sim_holds(&self, serial: &QString, key: &QString, value: f64) -> bool {
        let serial = serial.to_string();
        let Some(dev) = beacn_lib::sim::current().and_then(|b| b.devices().into_iter().find(|d| d.serial() == serial && d.is_plugged())) else { return false };
        let kind = crate::usb_backend::kind_of(dev.kind());
        crate::beacn_model::sim_register_for(kind, dev.firmware(), &key.to_string(), value).is_some_and(|(k, v)| dev.register(k) == Some(v))
    }
}

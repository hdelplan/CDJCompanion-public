//! macOS HID access to the CDJ-2000nexus shell interface.
use hidapi::{HidApi, HidDevice};
use serde_json::{Value, json};
use std::{
    ffi::CString,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

#[path = "usb_location_macos.rs"]
mod socket;

fn devices(entries: &[(String, Option<u32>)]) -> Vec<Value> {
    entries
        .iter()
        .map(|(path, location)| {
            // Never conflate two devices when a hub reports a duplicate location.
            let port = location
                .filter(|id| {
                    *id != 0
                        && entries
                            .iter()
                            .filter(|(_, other)| *other == Some(*id))
                            .count()
                            == 1
                })
                .map(|id| format!("mac-usb-{id:08x}"))
                .unwrap_or_else(|| path.clone());
            json!({
                "path": path, "port": port, "instance": path,
                "label": "CDJ-2000nexus USB", "transport": "macos-hid"
            })
        })
        .collect()
}

fn enumerate() -> Result<Vec<Value>, String> {
    let api = HidApi::new().map_err(|e| e.to_string())?;
    let entries: Vec<_> = api
        .device_list()
        .filter(|d| {
            d.vendor_id() == 0x08e4 && d.product_id() == 0x0162 && d.interface_number() == 4
        })
        .filter_map(|d| {
            let path = d.path().to_str().ok()?;
            Some((path.to_owned(), socket::location(path)))
        })
        .collect();
    Ok(devices(&entries))
}
pub(super) fn discover() -> Vec<Value> {
    type Discovery = (Instant, Vec<Value>);
    static CACHE: OnceLock<Mutex<Option<Discovery>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(|| Mutex::new(None)).lock().unwrap();
    if let Some((at, devices)) = cache.as_ref()
        && at.elapsed() < Duration::from_millis(100)
    {
        return devices.clone();
    }
    let devices = enumerate().unwrap_or_default();
    *cache = Some((Instant::now(), devices.clone()));
    devices
}
pub(super) fn present(device: &Value) -> bool {
    device["instance"]
        .as_str()
        .is_some_and(|instance| discover().iter().any(|d| d["instance"] == instance))
}
pub(super) struct Transport {
    device: HidDevice,
}
impl Transport {
    pub(super) fn open(device: &Value) -> Result<Self, String> {
        if !present(device) {
            return Err("USB physical connection changed".into());
        }
        let path = CString::new(device["path"].as_str().ok_or("Missing USB path")?)
            .map_err(|e| e.to_string())?;
        let api = HidApi::new().map_err(|e| e.to_string())?;
        let handle = api.open_path(&path).map_err(|e| e.to_string())?;
        if !present(device) {
            return Err("USB changed during interface open".into());
        }
        Ok(Self { device: handle })
    }
    pub(super) fn write_report(&mut self, report: &[u8]) -> Result<(), String> {
        if report.len() != 65 || report[0] != 0 {
            return Err("Invalid host USB report".into());
        }
        let written = self.device.write(report).map_err(|e| e.to_string())?;
        if written != report.len() {
            return Err("Incomplete USB request".into());
        }
        Ok(())
    }
    pub(super) fn read_report(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, String> {
        let mut bytes = [0; 20];
        let size = self
            .device
            .read_timeout(&mut bytes, timeout.as_millis().clamp(1, 1000) as i32)
            .map_err(|e| e.to_string())?;
        if size == 0 {
            return Ok(None);
        }
        if size != bytes.len() {
            return Err(format!("Unexpected USB report size {size}"));
        }
        Ok(Some(bytes.to_vec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnect_keeps_socket_but_invalidates_session() {
        let before = devices(&[("DevSrvsID:1".into(), Some(42))]);
        let after = devices(&[("DevSrvsID:2".into(), Some(42))]);
        assert_eq!(before[0]["port"], after[0]["port"]);
        assert_ne!(before[0]["instance"], after[0]["instance"]);
        assert_eq!(after[0]["path"], "DevSrvsID:2");
    }
    #[test]
    fn ambiguous_or_missing_location_uses_session_identity() {
        for location in [None, Some(0), Some(42)] {
            let pair = devices(&[("a".into(), location), ("b".into(), location)]);
            assert_eq!(pair[0]["port"], "a");
            assert_eq!(pair[1]["port"], "b");
        }
        assert_eq!(socket::location("unknown"), None);
    }
}

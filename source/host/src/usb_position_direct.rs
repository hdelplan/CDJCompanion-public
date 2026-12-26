//! Linux direct access to the NXS shell interface. Never claims audio or resets USB.
#![cfg(target_os = "linux")]
use serde_json::{Value, json};
use std::{
    ffi::{CString, c_void},
    path::Path,
    time::Duration,
};
type Ptr = *mut c_void;
macro_rules! api {
    ($($field:ident: $ty:ty),* $(,)?) => {
        struct Api { library: Ptr, $($field: $ty),* }
        impl Api {
            unsafe fn load() -> Result<Self, String> {
                let library = unsafe { libc::dlopen(c"libusb-1.0.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
                if library.is_null() { return Err("Direct USB requires libusb-1.0.so.0".into()); }
                $(let name = CString::new(concat!("libusb_", stringify!($field))).unwrap();
                let symbol = unsafe { libc::dlsym(library, name.as_ptr()) };
                if symbol.is_null() { unsafe { libc::dlclose(library); } return Err(format!("Missing {}",name.to_string_lossy())); }
                let $field = unsafe { std::mem::transmute::<Ptr, $ty>(symbol) };)*
                Ok(Self { library, $($field),* })
            }
        }
        impl Drop for Api { fn drop(&mut self) { unsafe { libc::dlclose(self.library); } } }
    }
}
api! {
    init: unsafe extern "C" fn(*mut Ptr) -> i32,
    exit: unsafe extern "C" fn(Ptr),
    get_device_list: unsafe extern "C" fn(Ptr, *mut *mut Ptr) -> isize,
    free_device_list: unsafe extern "C" fn(*mut Ptr, i32),
    get_bus_number: unsafe extern "C" fn(Ptr) -> u8,
    get_device_address: unsafe extern "C" fn(Ptr) -> u8,
    open: unsafe extern "C" fn(Ptr, *mut Ptr) -> i32,
    close: unsafe extern "C" fn(Ptr),
    set_auto_detach_kernel_driver: unsafe extern "C" fn(Ptr, i32) -> i32,
    claim_interface: unsafe extern "C" fn(Ptr, i32) -> i32,
    release_interface: unsafe extern "C" fn(Ptr, i32) -> i32,
    interrupt_transfer: unsafe extern "C" fn(Ptr, u8, *mut u8, i32, *mut i32, u32) -> i32,
}
fn check(rc: i32) -> Result<(), String> {
    if rc < 0 {
        Err(format!(
            "Direct USB error {rc}{}",
            if rc == -3 {
                ": USB access denied; check device permissions and interface ownership"
            } else {
                ""
            }
        ))
    } else {
        Ok(())
    }
}
// A USB device can be visible in sysfs before its interfaces and udev
// permissions are ready. Only inspect the node here; do not claim an interface.
pub(super) fn enumeration_pending() -> bool {
    let discovered = discover();
    enumeration_pending_in(
        Path::new("/sys/bus/usb/devices"),
        Path::new("/dev/bus/usb"),
        &discovered,
    )
}
fn enumeration_pending_in(sysfs: &Path, nodes: &Path, discovered: &[Value]) -> bool {
    std::fs::read_dir(sysfs)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let path = entry.path();
            if read(&path, "idVendor").as_deref() != Some("08e4")
                || read(&path, "idProduct").as_deref() != Some("0162")
            {
                return false;
            }
            let (Some(bus), Some(address)) = (
                read(&path, "busnum").and_then(|s| s.parse::<u8>().ok()),
                read(&path, "devnum").and_then(|s| s.parse::<u8>().ok()),
            ) else {
                return true;
            };
            if !discovered
                .iter()
                .any(|device| device["bus"] == bus && device["address"] == address)
            {
                return true;
            }
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(nodes.join(format!("{bus:03}/{address:03}")))
                .is_err()
        })
}
fn read(path: &Path, name: &str) -> Option<String> {
    Some(std::fs::read_to_string(path.join(name)).ok()?.trim().into())
}
/// Uses physical connection generation, independent of HID attachment/detachment.
pub(super) fn discover() -> Vec<Value> {
    std::fs::read_dir("/sys/bus/usb/devices").into_iter().flatten().flatten().filter_map(|e| {
        let interface = std::fs::canonicalize(e.path()).ok()?;
        if read(&interface,"bInterfaceNumber")? != "04" || read(&interface,"bInterfaceClass")? != "03" { return None; }
        let root=interface.parent()?;
        if read(root,"idVendor")? != "08e4" || read(root,"idProduct")? != "0162" { return None; }
        // Check the measured interrupt endpoints, including packet sizes.
        for (name, address, size) in [("ep_04","04","0040"),("ep_85","85","0014")] {
            let ep=interface.join(name);
            if read(&ep,"bEndpointAddress")? != address || read(&ep,"bmAttributes")? != "03" || read(&ep,"wMaxPacketSize")? != size { return None; }
        }
        let bus=read(root,"busnum")?.parse::<u8>().ok()?;
        let address=read(root,"devnum")?.parse::<u8>().ok()?;
        let port=interface.to_string_lossy().into_owned();
        let instance=format!("{port}@{bus}:{address}");
        Some(json!({"path":format!("/dev/bus/usb/{bus:03}/{address:03}"),"port":port,"instance":instance,"label":interface.file_name()?.to_string_lossy(),"bus":bus,"address":address,"transport":"direct-usb"}))
    }).collect()
}
pub(super) fn present(device: &Value) -> bool {
    let Some(port) = device["port"].as_str() else {
        return false;
    };
    let Some(root) = Path::new(port).parent() else {
        return false;
    };
    let bus = read(root, "busnum").and_then(|s| s.parse::<u8>().ok());
    let address = read(root, "devnum").and_then(|s| s.parse::<u8>().ok());
    bus.is_some()
        && address.is_some()
        && device["instance"].as_str()
            == Some(format!("{port}@{}:{}", bus.unwrap(), address.unwrap()).as_str())
}
pub(super) struct Transport {
    api: Api,
    context: Ptr,
    handle: Ptr,
    claimed: bool,
}
impl Transport {
    pub(super) fn open(device: &Value) -> Result<Self, String> {
        if !present(device) {
            return Err("USB physical connection changed".into());
        }
        let api = unsafe { Api::load()? };
        let mut t = Self {
            api,
            context: std::ptr::null_mut(),
            handle: std::ptr::null_mut(),
            claimed: false,
        };
        unsafe {
            check((t.api.init)(&mut t.context))?;
            let mut list = std::ptr::null_mut();
            let count = (t.api.get_device_list)(t.context, &mut list);
            if count < 0 {
                return Err(format!("Direct USB enumeration error {count}"));
            }
            let mut result = Err("Verified USB device not found".into());
            for i in 0..count as usize {
                let d = *list.add(i);
                if Some((t.api.get_bus_number)(d) as u64) == device["bus"].as_u64()
                    && Some((t.api.get_device_address)(d) as u64) == device["address"].as_u64()
                {
                    result = check((t.api.open)(d, &mut t.handle))
                        .map_err(|e| format!("Opening USB device: {e}"));
                    break;
                }
            }
            (t.api.free_device_list)(list, 1);
            result?;
            if !present(device) {
                return Err("USB changed during direct open".into());
            }
            check((t.api.set_auto_detach_kernel_driver)(t.handle, 1))
                .map_err(|e| format!("Setting USB driver handling: {e}"))?;
            // Exclusive kernel claim; busy means another owner, never steal it.
            check((t.api.claim_interface)(t.handle, 4))
                .map_err(|e| format!("Claiming USB interface: {e}"))?;
            t.claimed = true;
        }
        if !present(device) {
            return Err("USB changed during interface claim".into());
        }
        Ok(t)
    }
    pub(super) fn write_report(&mut self, report: &[u8]) -> Result<(), String> {
        let mut wire = wire_report(report)?;
        let mut actual = 0;
        let rc = unsafe {
            (self.api.interrupt_transfer)(
                self.handle,
                0x04,
                wire.as_mut_ptr(),
                64,
                &mut actual,
                100,
            )
        };
        check(rc)?;
        if actual != 64 {
            return Err("Incomplete direct USB request".into());
        }
        Ok(())
    }
    pub(super) fn read_report(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, String> {
        let mut bytes = [0; 20];
        let mut actual = 0;
        let rc = unsafe {
            (self.api.interrupt_transfer)(
                self.handle,
                0x85,
                bytes.as_mut_ptr(),
                20,
                &mut actual,
                timeout.as_millis().clamp(1, 1000) as u32,
            )
        };
        // libusb can return partial data with a timeout: retain it for framing checks.
        if rc != -7 {
            check(rc)?;
        }
        if actual == 0 {
            return Ok(None);
        }
        if actual != 20 {
            return Err(format!("Unexpected direct USB report size {actual}"));
        }
        Ok(Some(bytes.to_vec()))
    }
}
fn wire_report(report: &[u8]) -> Result<[u8; 64], String> {
    if report.len() != 65 || report[0] != 0 {
        return Err("Invalid host USB report".into());
    }
    let mut wire = [0; 64];
    wire.copy_from_slice(&report[1..]);
    Ok(wire)
}
impl Drop for Transport {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_null() {
                if self.claimed {
                    let rc = (self.api.release_interface)(self.handle, 4);
                    if rc < 0 {
                        super::diagnostics::event(
                            json!({"event":"direct-usb-release-error","code":rc}),
                        );
                    }
                }
                (self.api.close)(self.handle);
            }
            if !self.context.is_null() {
                (self.api.exit)(self.context);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enumerating_player_requires_interface_and_accessible_node() {
        let root = std::env::temp_dir().join(format!("olc-usb-enumeration-{}", std::process::id()));
        let sysfs = root.join("sys");
        let nodes = root.join("nodes");
        let device = sysfs.join("1-1");
        std::fs::create_dir_all(&device).unwrap();
        for (name, value) in [
            ("idVendor", "08e4"),
            ("idProduct", "0162"),
            ("busnum", "1"),
            ("devnum", "10"),
        ] {
            std::fs::write(device.join(name), value).unwrap();
        }
        let discovered = vec![json!({"bus":1,"address":10})];
        assert!(enumeration_pending_in(&sysfs, &nodes, &[]));
        assert!(enumeration_pending_in(&sysfs, &nodes, &discovered));
        std::fs::create_dir_all(nodes.join("001")).unwrap();
        std::fs::write(nodes.join("001/010"), []).unwrap();
        assert!(!enumeration_pending_in(&sysfs, &nodes, &discovered));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn output_has_no_host_report_id() {
        let report = super::super::Query::Version.report();
        let wire = wire_report(&report).unwrap();
        assert_eq!(&wire[..3], b"?V\r");
        assert_eq!(&wire[..], &report[1..]);
        assert!(wire_report(&report[1..]).is_err());
    }
    #[test]
    fn physical_generation_rejects_missing_or_changed_device() {
        assert!(!present(&json!({})));
        assert!(!present(
            &json!({"port":"/sys/bus/usb/devices/nonexistent:1.4","instance":"wrong"})
        ));
    }
}

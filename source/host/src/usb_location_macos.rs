//! Resolve the USB socket without opening a second handle to an active HID device.
use std::ffi::c_void;
type CFRef = *const c_void;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IORegistryEntryIDMatching(id: u64) -> CFRef;
    fn IOServiceGetMatchingService(main_port: u32, matching: CFRef) -> u32;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: CFRef,
        allocator: CFRef,
        options: u32,
    ) -> CFRef;
    fn IOObjectRelease(entry: u32) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        allocator: CFRef,
        value: *const std::ffi::c_char,
        encoding: u32,
    ) -> CFRef;
    fn CFGetTypeID(value: CFRef) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(value: CFRef, kind: isize, output: *mut i64) -> u8;
    fn CFRelease(value: CFRef);
}

pub(super) fn location(path: &str) -> Option<u32> {
    let id = path.strip_prefix("DevSrvsID:")?.parse::<u64>().ok()?;
    let default = std::ptr::null();
    // SAFETY: matching is consumed by IOServiceGetMatchingService. Each other
    // owned reference is checked and released once before returning.
    unsafe {
        let matching = IORegistryEntryIDMatching(id);
        if matching.is_null() {
            return None;
        }
        let entry = IOServiceGetMatchingService(0, matching);
        if entry == 0 {
            return None;
        }
        let key = CFStringCreateWithCString(default, c"LocationID".as_ptr(), 0x08000100); // UTF-8
        if key.is_null() {
            IOObjectRelease(entry);
            return None;
        }
        let value = IORegistryEntryCreateCFProperty(entry, key, default, 0);
        CFRelease(key);
        IOObjectRelease(entry);
        if value.is_null() {
            return None;
        }
        let mut raw = 0i64;
        let ok =
            CFGetTypeID(value) == CFNumberGetTypeID() && CFNumberGetValue(value, 4, &mut raw) != 0; // kCFNumberSInt64Type
        CFRelease(value);
        // A location is a 32-bit bit pattern, sometimes exposed as signed.
        (ok && raw != 0 && (i32::MIN as i64..=u32::MAX as i64).contains(&raw)).then_some(raw as u32)
    }
}

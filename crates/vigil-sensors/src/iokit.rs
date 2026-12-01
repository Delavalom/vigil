//! Minimal IOKit registry bindings (public IOKit.framework symbols).

use std::ffi::{CStr, CString, c_char, c_void};

use core_foundation::base::TCFType;
use core_foundation::string::CFString;
use core_foundation_sys::base::{CFAllocatorRef, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::dictionary::CFMutableDictionaryRef;
use core_foundation_sys::string::CFStringRef;

use crate::cf::Owned;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CFMutableDictionaryRef;
    fn IOServiceGetMatchingServices(
        main_port: u32,
        matching: CFMutableDictionaryRef,
        existing: *mut u32,
    ) -> i32;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IOObjectRelease(obj: u32) -> i32;
    fn IORegistryEntryGetName(entry: u32, name: *mut c_char) -> i32;
    fn IORegistryEntryGetChildIterator(entry: u32, plane: *const c_char, iterator: *mut u32)
    -> i32;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> CFTypeRef;
    pub(crate) fn IOServiceOpen(
        service: u32,
        owning_task: u32,
        kind: u32,
        connect: *mut u32,
    ) -> i32;
    pub(crate) fn IOServiceClose(connect: u32) -> i32;
    pub(crate) fn IOConnectCallStructMethod(
        connection: u32,
        selector: u32,
        input: *const c_void,
        input_size: usize,
        output: *mut c_void,
        output_size: *mut usize,
    ) -> i32;
}

/// An owned io_object_t, released on drop.
pub(crate) struct IoObject(pub u32);

impl Drop for IoObject {
    fn drop(&mut self) {
        // SAFETY: we own one reference to a non-zero object.
        unsafe { IOObjectRelease(self.0) };
    }
}

impl IoObject {
    pub fn name(&self) -> String {
        let mut buf = [0 as c_char; 128]; // io_name_t
        // SAFETY: buffer is io_name_t sized; NUL-terminated on success.
        if unsafe { IORegistryEntryGetName(self.0, buf.as_mut_ptr()) } != 0 {
            return String::new();
        }
        unsafe { CStr::from_ptr(buf.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }

    /// Copies one property (cheaper than copying all of them).
    pub fn property(&self, key: &str) -> Option<Owned> {
        let k = CFString::new(key);
        // SAFETY: valid entry and key; result follows the Create rule.
        Owned::new(unsafe {
            IORegistryEntryCreateCFProperty(self.0, k.as_concrete_TypeRef(), kCFAllocatorDefault, 0)
        })
    }

    /// Children in the IOService plane.
    pub fn children(&self) -> Vec<IoObject> {
        let mut it = 0u32;
        // SAFETY: plane name is a static C string; iterator is released by drain().
        if unsafe { IORegistryEntryGetChildIterator(self.0, c"IOService".as_ptr(), &mut it) } != 0 {
            return Vec::new();
        }
        drain(it)
    }
}

fn drain(it: u32) -> Vec<IoObject> {
    let mut out = Vec::new();
    loop {
        // SAFETY: `it` is a valid iterator we own.
        let next = unsafe { IOIteratorNext(it) };
        if next == 0 {
            break;
        }
        out.push(IoObject(next));
    }
    unsafe { IOObjectRelease(it) };
    out
}

/// Services whose class matches `class` (IOServiceMatching).
pub(crate) fn services(class: &str) -> Vec<IoObject> {
    let Ok(name) = CString::new(class) else {
        return Vec::new();
    };
    let mut it = 0u32;
    // SAFETY: IOServiceGetMatchingServices consumes the matching dictionary.
    unsafe {
        let matching = IOServiceMatching(name.as_ptr());
        if matching.is_null() || IOServiceGetMatchingServices(0, matching, &mut it) != 0 {
            return Vec::new();
        }
    }
    drain(it)
}

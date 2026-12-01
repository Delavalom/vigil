//! Small CoreFoundation helpers: ownership guard and typed getters on raw refs.

use core_foundation::base::TCFType;
use core_foundation::string::CFString;
use core_foundation_sys::array::{
    CFArrayGetCount, CFArrayGetTypeID, CFArrayGetValueAtIndex, CFArrayRef,
};
use core_foundation_sys::base::{CFGetTypeID, CFRange, CFRelease, CFTypeRef};
use core_foundation_sys::data::{CFDataGetBytes, CFDataGetLength, CFDataGetTypeID, CFDataRef};
use core_foundation_sys::dictionary::{
    CFDictionaryGetTypeID, CFDictionaryGetValue, CFDictionaryRef,
};
use core_foundation_sys::number::{
    CFNumberGetTypeID, CFNumberGetValue, CFNumberRef, kCFNumberFloat64Type, kCFNumberSInt64Type,
};
use core_foundation_sys::string::{CFStringGetTypeID, CFStringRef};

/// Owns one CoreFoundation reference (Create/Copy rule) and releases it on drop.
pub(crate) struct Owned(pub CFTypeRef);

impl Owned {
    /// Wraps `r`, or None when it is null.
    pub fn new(r: CFTypeRef) -> Option<Self> {
        // `then`, not `then_some`: building Self(null) eagerly would CFRelease(NULL) on drop.
        (!r.is_null()).then(|| Self(r))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: constructed only from a non-null +1 reference.
        unsafe { CFRelease(self.0) };
    }
}

fn is_type(v: CFTypeRef, id: core_foundation_sys::base::CFTypeID) -> bool {
    // SAFETY: callers pass non-null CF objects.
    !v.is_null() && unsafe { CFGetTypeID(v) } == id
}

/// Rust string of a CFString ref (get rule), or None when null / not a string.
pub(crate) fn string(r: CFTypeRef) -> Option<String> {
    // SAFETY: type checked; wrap_under_get_rule retains, so the caller keeps its reference.
    is_type(r, unsafe { CFStringGetTypeID() })
        .then(|| unsafe { CFString::wrap_under_get_rule(r as CFStringRef) }.to_string())
}

/// Value of `key` in a CFDictionary (get rule, not retained).
pub(crate) fn dict_get(dict: CFTypeRef, key: &str) -> Option<CFTypeRef> {
    // SAFETY: dictionary type is checked; the key CFString lives across the call.
    if !is_type(dict, unsafe { CFDictionaryGetTypeID() }) {
        return None;
    }
    let k = CFString::new(key);
    let v = unsafe { CFDictionaryGetValue(dict as CFDictionaryRef, k.as_concrete_TypeRef() as _) };
    (!v.is_null()).then_some(v)
}

pub(crate) fn number_i64(v: CFTypeRef) -> Option<i64> {
    if !is_type(v, unsafe { CFNumberGetTypeID() }) {
        return None;
    }
    let mut out = 0i64;
    // SAFETY: type checked, out is a valid i64.
    let ok = unsafe {
        CFNumberGetValue(
            v as CFNumberRef,
            kCFNumberSInt64Type,
            (&mut out) as *mut i64 as _,
        )
    };
    ok.then_some(out)
}

pub(crate) fn number_f64(v: CFTypeRef) -> Option<f64> {
    if !is_type(v, unsafe { CFNumberGetTypeID() }) {
        return None;
    }
    let mut out = 0f64;
    // SAFETY: type checked, out is a valid f64.
    let ok = unsafe {
        CFNumberGetValue(
            v as CFNumberRef,
            kCFNumberFloat64Type,
            (&mut out) as *mut f64 as _,
        )
    };
    ok.then_some(out)
}

pub(crate) fn data_bytes(v: CFTypeRef) -> Option<Vec<u8>> {
    if !is_type(v, unsafe { CFDataGetTypeID() }) {
        return None;
    }
    // SAFETY: type checked; buffer sized from CFDataGetLength.
    unsafe {
        let len = CFDataGetLength(v as CFDataRef).max(0);
        let mut buf = vec![0u8; len as usize];
        CFDataGetBytes(v as CFDataRef, CFRange::init(0, len), buf.as_mut_ptr());
        Some(buf)
    }
}

/// Items of a CFArray (get rule), empty when `v` is not an array.
pub(crate) fn array_items(v: CFTypeRef) -> Vec<CFTypeRef> {
    if !is_type(v, unsafe { CFArrayGetTypeID() }) {
        return Vec::new();
    }
    // SAFETY: type checked; indices within count.
    unsafe {
        let n = CFArrayGetCount(v as CFArrayRef);
        (0..n)
            .map(|i| CFArrayGetValueAtIndex(v as CFArrayRef, i))
            .collect()
    }
}

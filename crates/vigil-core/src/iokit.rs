//! IOKit readers: disk totals, battery, and sleep-preventing power assertions.

use std::collections::{HashMap, HashSet};
use std::ffi::CString;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_foundation_sys::array::CFArrayRef;
use core_foundation_sys::base::{CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::dictionary::CFMutableDictionaryRef;
use io_kit_sys::types::io_iterator_t;
use io_kit_sys::{
    IOIteratorNext, IOObjectRelease, IORegistryEntryCreateCFProperties, IOServiceGetMatchingServices,
    IOServiceMatching, kIOMasterPortDefault,
};

/// Cumulative disk counters across all block storage drivers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DiskTotals {
    pub read_bytes: u64,
    pub write_bytes: u64,
    pub read_ops: u64,
    pub write_ops: u64,
}

fn dict_get(d: &CFDictionary<CFString, CFType>, key: &str) -> Option<CFType> {
    d.find(CFString::new(key)).map(|v| (*v).clone())
}

fn as_i64(v: CFType) -> Option<i64> {
    v.downcast::<CFNumber>().and_then(|n| n.to_i64())
}

fn as_dict(v: CFType) -> Option<CFDictionary<CFString, CFType>> {
    if v.type_of() == CFDictionary::<CFString, CFType>::type_id() {
        Some(unsafe { CFDictionary::wrap_under_get_rule(v.as_CFTypeRef() as CFDictionaryRef) })
    } else {
        None
    }
}

/// Calls `f` with the properties of every IOKit service of `class`.
fn for_each_service(class: &str, mut f: impl FnMut(&CFDictionary<CFString, CFType>)) {
    let cname = CString::new(class).unwrap();
    // SAFETY: IOServiceMatching returns a +1 dictionary that GetMatchingServices consumes.
    unsafe {
        let matching = IOServiceMatching(cname.as_ptr());
        if matching.is_null() {
            return;
        }
        let mut iter: io_iterator_t = 0;
        if IOServiceGetMatchingServices(kIOMasterPortDefault, matching as _, &mut iter) != 0 {
            return;
        }
        loop {
            let svc = IOIteratorNext(iter);
            if svc == 0 {
                break;
            }
            let mut props: CFMutableDictionaryRef = std::ptr::null_mut();
            if IORegistryEntryCreateCFProperties(svc, &mut props, kCFAllocatorDefault, 0) == 0 && !props.is_null() {
                let dict: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_create_rule(props as CFDictionaryRef);
                f(&dict);
            }
            IOObjectRelease(svc);
        }
        IOObjectRelease(iter);
    }
}

pub fn disk_totals() -> DiskTotals {
    let mut t = DiskTotals::default();
    for_each_service("IOBlockStorageDriver", |props| {
        let Some(stats) = dict_get(props, "Statistics").and_then(as_dict) else { return };
        let g = |k: &str| dict_get(&stats, k).and_then(as_i64).unwrap_or(0).max(0) as u64;
        t.read_bytes += g("Bytes (Read)");
        t.write_bytes += g("Bytes (Write)");
        t.read_ops += g("Operations (Read)");
        t.write_ops += g("Operations (Write)");
    });
    t
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
    fn IOPSCopyPowerSourcesList(blob: CFTypeRef) -> CFArrayRef;
    fn IOPSGetPowerSourceDescription(blob: CFTypeRef, ps: CFTypeRef) -> CFDictionaryRef;
    fn IOPMCopyAssertionsByProcess(out: *mut CFDictionaryRef) -> i32;
}

/// The internal battery, if this Mac has one.
pub fn battery() -> Option<crate::types::Battery> {
    // SAFETY: Copy functions return +1 objects that we wrap under the create rule;
    // GetPowerSourceDescription returns a borrowed dictionary.
    unsafe {
        let blob = IOPSCopyPowerSourcesInfo();
        if blob.is_null() {
            return None;
        }
        let blob = CFType::wrap_under_create_rule(blob);
        let list = IOPSCopyPowerSourcesList(blob.as_CFTypeRef());
        if list.is_null() {
            return None;
        }
        let list: CFArray<CFType> = CFArray::wrap_under_create_rule(list);
        for ps in list.iter() {
            let desc = IOPSGetPowerSourceDescription(blob.as_CFTypeRef(), ps.as_CFTypeRef());
            if desc.is_null() {
                continue;
            }
            let d: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_get_rule(desc);
            let kind = dict_get(&d, "Type").and_then(|v| v.downcast::<CFString>()).map(|s| s.to_string());
            if kind.as_deref() != Some("InternalBattery") {
                continue;
            }
            let num = |k: &str| dict_get(&d, k).and_then(as_i64);
            let cur = num("Current Capacity").unwrap_or(0) as f64;
            let max = num("Max Capacity").unwrap_or(100).max(1) as f64;
            let charging = dict_get(&d, "Is Charging")
                .and_then(|v| v.downcast::<CFBoolean>())
                .map(bool::from)
                .unwrap_or(false);
            let state = dict_get(&d, "Power Source State").and_then(|v| v.downcast::<CFString>()).map(|s| s.to_string());
            let est = |k: &str| num(k).filter(|&m| m > 0);
            return Some(crate::types::Battery {
                percent: (cur / max * 100.0).clamp(0.0, 100.0),
                charging,
                on_battery: state.as_deref() == Some("Battery Power"),
                time_to_empty_min: est("Time to Empty"),
                time_to_full_min: est("Time to Full Charge"),
            });
        }
        None
    }
}

/// Assertion types that keep the Mac awake.
const SLEEP_ASSERTIONS: &[&str] = &[
    "PreventUserIdleSystemSleep",
    "PreventSystemSleep",
    "PreventUserIdleDisplaySleep",
    "NoIdleSleepAssertion",
    "NoDisplaySleepAssertion",
];

/// Pids currently preventing sleep, with the assertion names they hold.
pub fn sleep_preventers() -> HashMap<i32, Vec<String>> {
    let mut out: HashMap<i32, Vec<String>> = HashMap::new();
    let mut dict: CFDictionaryRef = std::ptr::null();
    // SAFETY: on success `dict` is a +1 CFDictionary<CFNumber, CFArray<CFDictionary>>.
    unsafe {
        if IOPMCopyAssertionsByProcess(&mut dict) != 0 || dict.is_null() {
            return out;
        }
        let d: CFDictionary<CFType, CFType> = CFDictionary::wrap_under_create_rule(dict);
        let (keys, values) = d.get_keys_and_values();
        for (k, v) in keys.into_iter().zip(values) {
            let Some(pid) = CFType::wrap_under_get_rule(k).downcast::<CFNumber>().and_then(|n| n.to_i32()) else { continue };
            let arr = CFType::wrap_under_get_rule(v);
            if arr.type_of() != CFArray::<CFType>::type_id() {
                continue;
            }
            let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(arr.as_CFTypeRef() as CFArrayRef);
            let mut names = HashSet::new();
            for a in arr.iter() {
                let Some(ad) = as_dict(a.clone()) else { continue };
                let Some(t) = dict_get(&ad, "AssertType").and_then(|v| v.downcast::<CFString>()) else { continue };
                let t = t.to_string();
                let level = dict_get(&ad, "AssertLevel").and_then(as_i64).unwrap_or(255);
                if level > 0 && SLEEP_ASSERTIONS.contains(&t.as_str()) {
                    names.insert(t);
                }
            }
            if !names.is_empty() {
                let mut v: Vec<String> = names.into_iter().collect();
                v.sort();
                out.insert(pid, v);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_counters_move_forward() {
        let a = disk_totals();
        assert!(a.read_bytes > 0, "the boot disk has been read since boot");
        let path = std::env::temp_dir().join(format!("vigil-disk-{}", std::process::id()));
        std::fs::write(&path, vec![7u8; 8 << 20]).unwrap();
        let f = std::fs::File::open(&path).unwrap();
        f.sync_all().unwrap();
        let b = disk_totals();
        std::fs::remove_file(&path).ok();
        assert!(b.write_bytes >= a.write_bytes);
        assert!(b.read_ops >= a.read_ops);
    }

    #[test]
    fn battery_is_sane_when_present() {
        if let Some(b) = battery() {
            assert!((0.0..=100.0).contains(&b.percent));
        }
    }

    #[test]
    fn assertions_query_works() {
        // Hold our own assertion via caffeinate and see it.
        let mut child = std::process::Command::new("/usr/bin/caffeinate").arg("-i").spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let map = sleep_preventers();
        let pid = child.id() as i32;
        child.kill().ok();
        child.wait().ok();
        assert!(map.contains_key(&pid), "caffeinate {pid} not in {map:?}");
    }
}

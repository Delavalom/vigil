//! Apple silicon temperature sensors through the IOHID event system.
//!
//! Private but exported IOKit symbols, as used by macmon (MIT) and
//! freedomtan/sensors. Vendor page 0xff00, usage 5 = temperature sensor.
//!
//! Each IOHIDServiceClientCopyEvent costs ~1 ms (63 sensors ≈ 66 ms on an M1 Pro,
//! macOS 26), so `refresh` always re-reads the CPU/GPU die sensors and walks the
//! rest round-robin, `budget` at a time; other values may be a few samples old.

use std::ffi::c_void;

use core_foundation::base::TCFType;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_foundation_sys::base::{CFAllocatorRef, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::dictionary::CFDictionaryRef;
use core_foundation_sys::string::CFStringRef;

use crate::cf::{self, Owned};

const PAGE_APPLE_VENDOR: i32 = 0xff00;
const USAGE_TEMPERATURE: i32 = 5;
const EVENT_TEMPERATURE: i64 = 15;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDEventSystemClientCreate(allocator: CFAllocatorRef) -> *const c_void;
    fn IOHIDEventSystemClientSetMatching(client: *const c_void, matching: CFDictionaryRef) -> i32;
    fn IOHIDEventSystemClientCopyServices(client: *const c_void) -> CFTypeRef;
    fn IOHIDServiceClientCopyProperty(service: *const c_void, key: CFStringRef) -> CFTypeRef;
    fn IOHIDServiceClientCopyEvent(
        service: *const c_void,
        kind: i64,
        a: i32,
        b: i64,
    ) -> *const c_void;
    fn IOHIDEventGetFloatValue(event: *const c_void, field: i64) -> f64;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Cpu,
    Gpu,
    Other,
}

/// macmon's naming: "pACC/eACC MTR Temp Sensor*" are CPU cluster dies, "GPU MTR Temp Sensor*" GPU.
fn kind_of(name: &str) -> Kind {
    if name.starts_with("pACC MTR Temp Sensor") || name.starts_with("eACC MTR Temp Sensor") {
        Kind::Cpu
    } else if name.starts_with("GPU MTR Temp Sensor") {
        Kind::Gpu
    } else {
        Kind::Other
    }
}

struct Sensor {
    name: String,
    kind: Kind,
    svc: *const c_void, // retained by Hid::_services
    last: Option<f64>,
}

pub(crate) struct Hid {
    _client: Owned,
    _services: Owned,
    sensors: Vec<Sensor>,
    cursor: usize,
}

impl Hid {
    pub fn open() -> Option<Self> {
        let matching = CFDictionary::from_CFType_pairs(&[
            (
                CFString::new("PrimaryUsagePage").as_CFType(),
                CFNumber::from(PAGE_APPLE_VENDOR).as_CFType(),
            ),
            (
                CFString::new("PrimaryUsage").as_CFType(),
                CFNumber::from(USAGE_TEMPERATURE).as_CFType(),
            ),
        ]);
        // SAFETY: client follows the Create rule; matching dict outlives the call.
        let client =
            Owned::new(unsafe { IOHIDEventSystemClientCreate(kCFAllocatorDefault) } as CFTypeRef)?;
        unsafe { IOHIDEventSystemClientSetMatching(client.0 as _, matching.as_concrete_TypeRef()) };
        let services = Owned::new(unsafe { IOHIDEventSystemClientCopyServices(client.0 as _) })?;
        let key = CFString::new("Product");
        let sensors = cf::array_items(services.0)
            .into_iter()
            .filter_map(|svc| {
                // SAFETY: svc is an IOHIDServiceClient kept alive by `services`.
                let p = Owned::new(unsafe {
                    IOHIDServiceClientCopyProperty(svc as _, key.as_concrete_TypeRef())
                })?;
                let name = cf::string(p.0)?;
                Some(Sensor {
                    kind: kind_of(&name),
                    name,
                    svc,
                    last: None,
                })
            })
            .collect();
        let mut hid = Self {
            _client: client,
            _services: services,
            sensors,
            cursor: 0,
        };
        for s in &mut hid.sensors {
            s.last = read_one(s.svc);
        }
        Some(hid)
    }

    /// Re-reads die sensors plus `budget` others; returns (name, kind, °C) of every sensor
    /// with a sane reading, in registry order.
    pub fn refresh(&mut self, budget: usize) -> Vec<(String, Kind, f64)> {
        let n = self.sensors.len();
        let others: Vec<usize> = (0..n)
            .filter(|&i| self.sensors[i].kind == Kind::Other)
            .collect();
        for s in self.sensors.iter_mut().filter(|s| s.kind != Kind::Other) {
            s.last = read_one(s.svc);
        }
        if !others.is_empty() {
            for k in 0..budget.min(others.len()) {
                let i = others[(self.cursor + k) % others.len()];
                self.sensors[i].last = read_one(self.sensors[i].svc);
            }
            self.cursor = (self.cursor + budget) % others.len();
        }
        self.sensors
            .iter()
            .filter_map(|s| Some((s.name.clone(), s.kind, s.last?)))
            .collect()
    }
}

fn read_one(svc: *const c_void) -> Option<f64> {
    // SAFETY: svc is retained by Hid::_services; event follows the Copy rule.
    let ev = Owned::new(
        unsafe { IOHIDServiceClientCopyEvent(svc, EVENT_TEMPERATURE, 0, 0) } as CFTypeRef,
    )?;
    let t = unsafe { IOHIDEventGetFloatValue(ev.0 as _, EVENT_TEMPERATURE << 16) };
    (t > 0.0 && t < 150.0).then_some(t)
}

//! IOReport (private libIOReport.dylib) energy and GPU residency counters.
//!
//! Approach follows macmon (github.com/vladkens/macmon, MIT): subscribe to the
//! "Energy Model" group and "GPU Stats" / "GPU Performance States", then diff
//! two samples with IOReportCreateSamplesDelta.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::Instant;

use core_foundation::base::TCFType;
use core_foundation::string::CFString;
use core_foundation_sys::base::{CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::dictionary::{
    CFDictionaryCreateMutableCopy, CFDictionaryGetCount, CFDictionaryRef, CFMutableDictionaryRef,
};
use core_foundation_sys::string::CFStringRef;

use crate::cf::{self, Owned};
use crate::iokit;

#[link(name = "IOReport", kind = "dylib")]
unsafe extern "C" {
    fn IOReportCopyChannelsInGroup(
        group: CFStringRef,
        subgroup: CFStringRef,
        a: u64,
        b: u64,
        c: u64,
    ) -> CFMutableDictionaryRef;
    fn IOReportMergeChannels(a: CFDictionaryRef, b: CFDictionaryRef, nil: CFTypeRef);
    fn IOReportCreateSubscription(
        a: *const c_void,
        desired: CFMutableDictionaryRef,
        subscribed: *mut CFMutableDictionaryRef,
        channel_id: u64,
        b: CFTypeRef,
    ) -> *const c_void;
    fn IOReportCreateSamples(
        sub: *const c_void,
        channels: CFMutableDictionaryRef,
        nil: CFTypeRef,
    ) -> CFDictionaryRef;
    fn IOReportCreateSamplesDelta(
        prev: CFDictionaryRef,
        cur: CFDictionaryRef,
        nil: CFTypeRef,
    ) -> CFDictionaryRef;
    fn IOReportChannelGetGroup(item: CFDictionaryRef) -> CFStringRef;
    fn IOReportChannelGetSubGroup(item: CFDictionaryRef) -> CFStringRef;
    fn IOReportChannelGetChannelName(item: CFDictionaryRef) -> CFStringRef;
    fn IOReportChannelGetUnitLabel(item: CFDictionaryRef) -> CFStringRef;
    fn IOReportSimpleGetIntegerValue(item: CFDictionaryRef, idx: i32) -> i64;
    fn IOReportStateGetCount(item: CFDictionaryRef) -> i32;
    fn IOReportStateGetNameForIndex(item: CFDictionaryRef, idx: i32) -> CFStringRef;
    fn IOReportStateGetResidency(item: CFDictionaryRef, idx: i32) -> i64;
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Reading {
    pub cpu_w: Option<f64>,
    pub gpu_w: Option<f64>,
    pub ane_w: Option<f64>,
    pub dram_w: Option<f64>,
    pub gpu_active_pct: Option<f64>,
    pub gpu_freq_mhz: Option<f64>,
}

pub(crate) struct IoReport {
    sub: Owned,
    chan: Owned, // CFMutableDictionaryRef of subscribed channels
    prev: Option<(Owned, Instant)>,
    /// GPU DVFS frequencies in MHz for the active (non-OFF) states, lowest first.
    gpu_freqs: Vec<f64>,
}

fn copy_group(group: &str, subgroup: Option<&str>) -> Option<Owned> {
    let g = CFString::new(group);
    let s = subgroup.map(CFString::new);
    let s_ref = s.as_ref().map_or(null(), |s| s.as_concrete_TypeRef());
    // SAFETY: valid CFStrings for the call; result follows the Copy rule.
    Owned::new(
        unsafe { IOReportCopyChannelsInGroup(g.as_concrete_TypeRef(), s_ref, 0, 0, 0) }
            as CFTypeRef,
    )
}

impl IoReport {
    pub fn new() -> Option<Self> {
        let energy = copy_group("Energy Model", None);
        let gpu = copy_group("GPU Stats", Some("GPU Performance States"));
        let base = match (energy, gpu) {
            (Some(e), Some(g)) => {
                // SAFETY: both are valid channel dictionaries; merge mutates the first.
                unsafe { IOReportMergeChannels(e.0 as _, g.0 as _, null()) };
                e
            }
            (Some(x), None) | (None, Some(x)) => x,
            (None, None) => return None,
        };
        // SAFETY: base is a valid dictionary; the mutable copy follows the Create rule.
        let desired = Owned::new(unsafe {
            CFDictionaryCreateMutableCopy(
                kCFAllocatorDefault,
                CFDictionaryGetCount(base.0 as _),
                base.0 as _,
            )
        } as CFTypeRef)?;
        let mut subscribed: CFMutableDictionaryRef = null_mut();
        // SAFETY: desired is a valid mutable channel dictionary; out-param receives +1 dict.
        let sub = unsafe {
            IOReportCreateSubscription(null(), desired.0 as _, &mut subscribed, 0, null())
        };
        let subscribed = Owned::new(subscribed as CFTypeRef);
        let sub = Owned::new(sub as CFTypeRef)?;
        // Unsupported channels can be dropped by the subscription; sample what it kept.
        let chan = subscribed.unwrap_or(desired);
        Some(Self {
            sub,
            chan,
            prev: None,
            gpu_freqs: gpu_dvfs_mhz(),
        })
    }

    fn raw(&self) -> Option<(Owned, Instant)> {
        // SAFETY: subscription and channels are alive for self's lifetime.
        let s = unsafe { IOReportCreateSamples(self.sub.0, self.chan.0 as _, null()) };
        Owned::new(s as CFTypeRef).map(|s| (s, Instant::now()))
    }

    /// Averages since the previous call; None values on the first call.
    pub fn sample(&mut self) -> Reading {
        let Some(next) = self.raw() else {
            return Reading::default();
        };
        let Some(prev) = self.prev.replace(next) else {
            return Reading::default();
        };
        let cur = self.prev.as_ref().expect("just set");
        let dt = cur.1.duration_since(prev.1).as_secs_f64();
        if dt <= 0.0 {
            return Reading::default();
        }
        // SAFETY: both samples come from this subscription; delta follows the Create rule.
        let Some(delta) =
            Owned::new(
                unsafe { IOReportCreateSamplesDelta(prev.0.0 as _, cur.0.0 as _, null()) }
                    as CFTypeRef,
            )
        else {
            return Reading::default();
        };
        self.parse(&delta, dt)
    }

    fn parse(&self, delta: &Owned, dt: f64) -> Reading {
        let mut r = Reading::default();
        let items = cf::dict_get(delta.0, "IOReportChannels")
            .map(cf::array_items)
            .unwrap_or_default();
        let add = |slot: &mut Option<f64>, w: f64| *slot = Some(slot.unwrap_or(0.0) + w);
        for item in items {
            let item = item as CFDictionaryRef;
            // SAFETY: item is a channel dictionary from the sample array.
            let (group, channel) = unsafe {
                (
                    cf::string(IOReportChannelGetGroup(item) as _).unwrap_or_default(),
                    cf::string(IOReportChannelGetChannelName(item) as _).unwrap_or_default(),
                )
            };
            if group == "Energy Model" {
                let unit = cf::string(unsafe { IOReportChannelGetUnitLabel(item) } as _)
                    .unwrap_or_default();
                let raw = unsafe { IOReportSimpleGetIntegerValue(item, 0) } as f64;
                let Some(w) = energy_to_watts(raw, unit.trim(), dt) else {
                    continue;
                };
                // Channel names per macmon: "CPU Energy" (or "DIE_n_CPU Energy"), "GPU Energy",
                // "ANE"/"ANE0"/"ANE0_n", "DRAM"/"DRAM0"...
                match channel.as_str() {
                    "GPU Energy" => add(&mut r.gpu_w, w),
                    c if c.ends_with("CPU Energy") => add(&mut r.cpu_w, w),
                    c if c.starts_with("ANE") => add(&mut r.ane_w, w),
                    c if c.starts_with("DRAM") => add(&mut r.dram_w, w),
                    _ => {}
                }
            } else if group == "GPU Stats" && channel == "GPUPH" {
                let sub = cf::string(unsafe { IOReportChannelGetSubGroup(item) } as _)
                    .unwrap_or_default();
                if sub != "GPU Performance States" {
                    continue;
                }
                let states = residencies(item);
                if let Some((pct, mhz)) = gpu_from_residencies(&states, &self.gpu_freqs) {
                    r.gpu_active_pct = Some(pct);
                    r.gpu_freq_mhz = mhz;
                }
            }
        }
        r
    }
}

fn residencies(item: CFDictionaryRef) -> Vec<(String, i64)> {
    // SAFETY: item is a state-format channel dictionary; indices are within count.
    unsafe {
        (0..IOReportStateGetCount(item).max(0))
            .map(|i| {
                let name =
                    cf::string(IOReportStateGetNameForIndex(item, i) as _).unwrap_or_default();
                (name, IOReportStateGetResidency(item, i))
            })
            .collect()
    }
}

pub(crate) fn energy_to_watts(raw: f64, unit: &str, dt: f64) -> Option<f64> {
    let joules = match unit {
        "mJ" => raw / 1e3,
        "uJ" | "µJ" => raw / 1e6,
        "nJ" => raw / 1e9,
        _ => return None,
    };
    Some(joules / dt)
}

/// Active residency % and average active frequency (MHz) from GPUPH states.
/// States are [OFF, P1..Pn]; `freqs` are the MHz of P1..Pn.
pub(crate) fn gpu_from_residencies(
    states: &[(String, i64)],
    freqs: &[f64],
) -> Option<(f64, Option<f64>)> {
    let total: f64 = states.iter().map(|s| s.1.max(0) as f64).sum();
    if total <= 0.0 {
        return None;
    }
    let active: Vec<f64> = states
        .iter()
        .filter(|s| !matches!(s.0.as_str(), "OFF" | "IDLE" | "DOWN"))
        .map(|s| s.1.max(0) as f64)
        .collect();
    let used: f64 = active.iter().sum();
    let pct = (used / total * 100.0).clamp(0.0, 100.0);
    let freq = (!freqs.is_empty() && used > 0.0)
        .then(|| active.iter().zip(freqs).map(|(r, f)| r * f).sum::<f64>() / used);
    Some((pct, freq.filter(|f| *f > 0.0)))
}

/// GPU DVFS table from the `pmgr` node's "voltage-states9": (freq Hz u32, voltage u32) pairs.
/// The first entry is the OFF state and is skipped (matches the GPUPH state layout).
fn gpu_dvfs_mhz() -> Vec<f64> {
    for dev in iokit::services("AppleARMIODevice") {
        let name = dev.name();
        if name != "pmgr" && name != "pmgr-child" {
            continue;
        }
        let Some(bytes) = dev
            .property("voltage-states9")
            .and_then(|p| cf::data_bytes(p.0))
        else {
            continue;
        };
        let freqs: Vec<f64> = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64 / 1e6)
            .collect();
        if freqs.len() > 1 {
            return freqs[1..].to_vec();
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn energy_units() {
        assert_eq!(energy_to_watts(2000.0, "mJ", 1.0), Some(2.0));
        assert_eq!(energy_to_watts(2e6, "uJ", 2.0), Some(1.0));
        assert_eq!(energy_to_watts(3e9, "nJ", 1.0), Some(3.0));
        assert_eq!(energy_to_watts(1.0, "W", 1.0), None);
    }

    #[test]
    fn gpu_residency_math() {
        let s = |n: &str, v| (n.to_string(), v);
        let states = [s("OFF", 50), s("P1", 25), s("P2", 25)];
        let (pct, f) = gpu_from_residencies(&states, &[400.0, 800.0]).unwrap();
        assert!((pct - 50.0).abs() < 1e-9);
        assert_eq!(f, Some(600.0));
        assert!(gpu_from_residencies(&[s("OFF", 0)], &[]).is_none());
    }
}

//! GPU data from the IORegistry: per-process GPU time and device utilization.

use std::collections::BTreeMap;

use crate::cf;
use crate::iokit;

/// Parses "pid 651, Google Chrome" into 651.
pub(crate) fn parse_creator_pid(s: &str) -> Option<i32> {
    let rest = s.strip_prefix("pid ")?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// Cumulative GPU time (ns) per pid, summed over every IOAccelerator user client
/// ("AppUsage" → "accumulatedGPUTime"). Sorted by pid; pids with 0 ns are left out.
pub fn gpu_time_by_pid() -> Vec<(i32, u64)> {
    let mut by_pid: BTreeMap<i32, u64> = BTreeMap::new();
    for accel in iokit::services("IOAccelerator") {
        for client in accel.children() {
            let Some(pid) = client
                .property("IOUserClientCreator")
                .and_then(|p| cf::string(p.0))
                .and_then(|s| parse_creator_pid(&s))
            else {
                continue;
            };
            let Some(usage) = client.property("AppUsage") else {
                continue;
            };
            let ns: u64 = cf::array_items(usage.0)
                .into_iter()
                .filter_map(|entry| {
                    cf::dict_get(entry, "accumulatedGPUTime").and_then(cf::number_i64)
                })
                .map(|v| v.max(0) as u64)
                .sum();
            if ns > 0 {
                *by_pid.entry(pid).or_default() += ns;
            }
        }
    }
    by_pid.into_iter().collect()
}

/// "Device Utilization %" from the accelerator's PerformanceStatistics (instantaneous).
pub(crate) fn device_utilization_pct() -> Option<f64> {
    iokit::services("IOAccelerator")
        .into_iter()
        .find_map(|accel| {
            let stats = accel.property("PerformanceStatistics")?;
            cf::dict_get(stats.0, "Device Utilization %").and_then(cf::number_f64)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_creator() {
        assert_eq!(parse_creator_pid("pid 651, Google Chrome"), Some(651));
        assert_eq!(parse_creator_pid("pid 1, launchd"), Some(1));
        assert_eq!(parse_creator_pid("WindowServer"), None);
    }
}

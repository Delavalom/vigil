//! Mach absolute time conversion. On Apple Silicon one tick is 125/3 ns,
//! so every `ri_*_time` field from `proc_pid_rusage` must go through this.

#![allow(deprecated)]

use std::sync::OnceLock;

fn timebase() -> (u64, u64) {
    static TB: OnceLock<(u64, u64)> = OnceLock::new();
    *TB.get_or_init(|| {
        let mut info = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: plain out-parameter call.
        let rc = unsafe { libc::mach_timebase_info(&mut info) };
        if rc != 0 || info.denom == 0 {
            (1, 1)
        } else {
            (info.numer as u64, info.denom as u64)
        }
    })
}

/// Converts mach absolute ticks to nanoseconds.
pub fn ticks_to_ns(ticks: u64) -> u64 {
    let (n, d) = timebase();
    if n == d {
        return ticks;
    }
    ((ticks as u128 * n as u128) / d as u128) as u64
}

/// Seconds since the Unix epoch, as f64.
pub fn now_unix() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn ticks_monotonic() {
        assert!(super::ticks_to_ns(1_000_000) >= 1_000_000 / 100);
        assert_eq!(super::ticks_to_ns(0), 0);
    }
}

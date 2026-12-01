//! Mach port counts, which need a full task port. As root, macOS still
//! refuses task ports for hardened and Apple processes, and each refusal is
//! logged, so a refusal is remembered for the life of that process and
//! successful counts are refreshed at most every few seconds.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(8);

#[derive(Clone, Copy)]
struct Entry {
    started: Option<f64>,
    ports: Option<u32>,
    at: Instant,
}

static CACHE: Mutex<Option<HashMap<i32, Entry>>> = Mutex::new(None);

/// Fills `ports` for every usage entry it can, using the cache.
pub fn fill(usage: &mut [vigil_core::rusage::Usage]) {
    fill_with(usage, vigil_core::mach_task::ports, vigil_core::proc::start_time);
}

fn fill_with(
    usage: &mut [vigil_core::rusage::Usage],
    read: impl Fn(i32) -> Option<u32>,
    started: impl Fn(i32) -> Option<f64>,
) {
    let Ok(mut guard) = CACHE.lock() else { return };
    let cache = guard.get_or_insert_with(HashMap::new);
    let now = Instant::now();
    let alive: std::collections::HashSet<i32> = usage.iter().map(|u| u.pid).collect();
    cache.retain(|pid, _| alive.contains(pid));
    for u in usage.iter_mut() {
        let s = started(u.pid);
        let fresh = match cache.get(&u.pid) {
            // Same process: a refusal is final; a count is reused for a while.
            Some(e) if e.started == s && (e.ports.is_none() || now.duration_since(e.at) < REFRESH) => Some(e.ports),
            _ => None,
        };
        u.ports = match fresh {
            Some(p) => p,
            None => {
                let p = read(u.pid);
                cache.insert(u.pid, Entry { started: s, ports: p, at: now });
                p
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use vigil_core::rusage::Usage;

    #[test]
    fn refusals_are_not_retried_and_counts_are_cached() {
        let calls = Cell::new(0);
        let read = |pid: i32| {
            calls.set(calls.get() + 1);
            (pid != 7).then_some(42)
        };
        let mut usage = vec![Usage { pid: 7, ..Default::default() }, Usage { pid: 8, ..Default::default() }];
        fill_with(&mut usage, read, |_| Some(1.0));
        assert_eq!((usage[0].ports, usage[1].ports), (None, Some(42)));
        fill_with(&mut usage, read, |_| Some(1.0));
        assert_eq!(calls.get(), 2, "second pass served from the cache");
        assert_eq!(usage[1].ports, Some(42));
        // A new process with the same pid is asked again.
        fill_with(&mut usage, read, |_| Some(2.0));
        assert_eq!(calls.get(), 4);
    }
}

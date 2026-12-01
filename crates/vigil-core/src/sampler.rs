//! Turns cumulative per-process counters into the rows of the process table.

use std::collections::HashMap;
use std::time::Instant;

use crate::energy::{self, Activity, Coefficients};
use crate::proc::{self, Identity};
use crate::rusage::{self, Usage};
use crate::types::ProcessRow;
use crate::users;

/// Cumulative per-process network counters (bytes and packets, in and out).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NetUsage {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_packets: u64,
    pub tx_packets: u64,
}

/// Data from other collectors that the sampler folds into each row.
#[derive(Default)]
pub struct Extra {
    /// Usage read by the privileged helper for pids we cannot read ourselves.
    pub usage: HashMap<i32, Usage>,
    pub net: HashMap<i32, NetUsage>,
    /// Cumulative GPU time per pid, nanoseconds.
    pub gpu_ns: HashMap<i32, u64>,
}

struct Prev {
    started: Option<f64>,
    usage: Option<Usage>,
    net: Option<NetUsage>,
    gpu_ns: Option<u64>,
}

pub struct ProcessSampler {
    prev: HashMap<i32, Prev>,
    prev_at: Option<Instant>,
    identities: HashMap<i32, (Identity, Option<bool>)>,
    coefficients: Coefficients,
}

impl Default for ProcessSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessSampler {
    pub fn new() -> Self {
        Self { prev: HashMap::new(), prev_at: None, identities: HashMap::new(), coefficients: Coefficients::load() }
    }

    pub fn coefficients(&self) -> &Coefficients {
        &self.coefficients
    }

    pub fn sample(&mut self) -> Vec<ProcessRow> {
        self.sample_with(&Extra::default())
    }

    /// Samples every process. Rates are measured since the previous call.
    pub fn sample_with(&mut self, extra: &Extra) -> Vec<ProcessRow> {
        let now = Instant::now();
        let interval_s = self.prev_at.map(|p| now.duration_since(p).as_secs_f64()).unwrap_or(0.0);
        self.prev_at = Some(now);
        let sleepers = crate::iokit::sleep_preventers();
        let pids = proc::list_pids();
        let mut rows = Vec::with_capacity(pids.len());
        let mut next_prev = HashMap::with_capacity(pids.len());

        for pid in pids {
            let ident = match self.identities.get(&pid) {
                Some((id, sb)) if id.started == proc::start_time(pid) => (id.clone(), *sb),
                _ => {
                    let Some(id) = proc::identity(pid) else { continue };
                    let sb = proc::sandboxed(pid);
                    self.identities.insert(pid, (id.clone(), sb));
                    (id, sb)
                }
            };
            let (id, sandboxed) = ident;
            let usage = rusage::read_usage(pid).or_else(|| extra.usage.get(&pid).cloned());
            let net = extra.net.get(&pid).copied();
            let gpu = extra.gpu_ns.get(&pid).copied();
            // Discard the previous sample if the pid was reused by a new process.
            let prev = self.prev.remove(&pid).filter(|p| p.started == id.started);

            let mut row = ProcessRow {
                pid,
                ppid: id.ppid,
                uid: id.uid,
                user: users::user_name(id.uid),
                name: id.display_name(),
                path: id.path.clone(),
                kind: if id.translated { "Intel".into() } else { "Apple".into() },
                sandboxed,
                full: usage.is_some(),
                started: id.started,
                preventing_sleep: sleepers.contains_key(&pid),
                app_nap: proc::app_nap(pid),
                ..Default::default()
            };

            let mut act = Activity { interval_s, ..Default::default() };
            if let Some(u) = &usage {
                row.cpu_time_s = Some(u.cpu_ns() as f64 / 1e9);
                row.threads = u.threads;
                row.memory = Some(u.footprint);
                row.real_memory = Some(u.resident);
                row.peak_memory = Some(u.peak_footprint);
                row.compressed = u.compressed;
                row.ports = u.ports.or_else(|| extra.usage.get(&pid).and_then(|h| h.ports));
                row.disk_read = Some(u.disk_read);
                row.disk_written = Some(u.disk_written);
                if let (Some(p), true) = (prev.as_ref().and_then(|p| p.usage.as_ref()), interval_s > 0.0) {
                    let dcpu = u.cpu_ns().saturating_sub(p.cpu_ns());
                    row.cpu_pct = Some(100.0 * dcpu as f64 / (interval_s * 1e9));
                    let dw = u.idle_wakeups.saturating_sub(p.idle_wakeups);
                    row.idle_wakeups = Some(dw);
                    let dr = u.disk_read.saturating_sub(p.disk_read);
                    let dwr = u.disk_written.saturating_sub(p.disk_written);
                    row.disk_read_rate = Some(dr as f64 / interval_s);
                    row.disk_write_rate = Some(dwr as f64 / interval_s);
                    row.power_w = Some(u.energy_nj.saturating_sub(p.energy_nj) as f64 / 1e9 / interval_s);
                    act.cpu_ns = dcpu;
                    for i in 0..7 {
                        act.qos_ns[i] = u.qos_ns[i].saturating_sub(p.qos_ns[i]);
                    }
                    act.wakeups = dw + u.interrupt_wakeups.saturating_sub(p.interrupt_wakeups);
                    act.disk_read = dr;
                    act.disk_written = dwr;
                }
            }
            if let Some(n) = net {
                row.net_rx = Some(n.rx_bytes);
                row.net_tx = Some(n.tx_bytes);
                row.net_rx_packets = Some(n.rx_packets);
                row.net_tx_packets = Some(n.tx_packets);
                if let (Some(p), true) = (prev.as_ref().and_then(|p| p.net), interval_s > 0.0) {
                    row.net_rx_rate = Some(n.rx_bytes.saturating_sub(p.rx_bytes) as f64 / interval_s);
                    row.net_tx_rate = Some(n.tx_bytes.saturating_sub(p.tx_bytes) as f64 / interval_s);
                    act.net_rx_bytes = n.rx_bytes.saturating_sub(p.rx_bytes);
                    act.net_tx_bytes = n.tx_bytes.saturating_sub(p.tx_bytes);
                    act.net_rx_packets = n.rx_packets.saturating_sub(p.rx_packets);
                    act.net_tx_packets = n.tx_packets.saturating_sub(p.tx_packets);
                }
            }
            if let Some(g) = gpu {
                row.gpu_time_s = Some(g as f64 / 1e9);
                if let (Some(p), true) = (prev.as_ref().and_then(|p| p.gpu_ns), interval_s > 0.0) {
                    let d = g.saturating_sub(p);
                    row.gpu_pct = Some((100.0 * d as f64 / (interval_s * 1e9)).min(100.0));
                    act.gpu_ns = d;
                }
            }
            if usage.is_some() && interval_s > 0.0 && prev.as_ref().is_some_and(|p| p.usage.is_some()) {
                row.energy_impact = Some(energy::impact(&self.coefficients, &act));
            }

            next_prev.insert(pid, Prev { started: id.started, usage, net, gpu_ns: gpu });
            rows.push(row);
        }
        self.identities.retain(|pid, _| next_prev.contains_key(pid));
        self.prev = next_prev;
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_process_cpu_is_measured() {
        let mut s = ProcessSampler::new();
        s.sample();
        let t0 = Instant::now();
        let mut x = 0u64;
        while t0.elapsed().as_millis() < 400 {
            x = x.wrapping_add(1);
        }
        assert!(x > 0);
        let rows = s.sample();
        let me = rows.iter().find(|r| r.pid == std::process::id() as i32).unwrap();
        let cpu = me.cpu_pct.unwrap();
        assert!(cpu > 50.0 && cpu < 400.0, "cpu {cpu}");
        let ei = me.energy_impact.unwrap();
        assert!(ei > 40.0, "energy impact {ei}");
        assert!(me.full);
        assert!(me.memory.unwrap() > 0);
    }

    #[test]
    fn other_users_processes_are_listed_but_hidden() {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let rows = ProcessSampler::new().sample();
        let launchd = rows.iter().find(|r| r.pid == 1).unwrap();
        assert_eq!(launchd.user, "root");
        assert!(!launchd.full);
        assert!(launchd.cpu_pct.is_none());
        assert!(rows.len() > 50);
    }

    #[test]
    fn extra_usage_fills_hidden_rows() {
        let mut extra = Extra::default();
        extra.usage.insert(1, Usage { pid: 1, user_ns: 5, footprint: 1234, ..Default::default() });
        extra.gpu_ns.insert(std::process::id() as i32, 1_000_000);
        let rows = ProcessSampler::new().sample_with(&extra);
        let launchd = rows.iter().find(|r| r.pid == 1).unwrap();
        if unsafe { libc::geteuid() } != 0 {
            assert!(launchd.full);
            assert_eq!(launchd.memory, Some(1234));
        }
        let me = rows.iter().find(|r| r.pid == std::process::id() as i32).unwrap();
        assert_eq!(me.gpu_time_s, Some(0.001));
    }
}

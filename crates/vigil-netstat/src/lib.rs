//! Per-process network counters (bytes and packets in/out), like Activity Monitor's Network
//! tab, without root.
//!
//! Two backends with the same semantics (cumulative per pid, never decreasing):
//! - [`Backend::NetworkStatistics`]: the private `NetworkStatistics.framework` that `nettop`
//!   uses, loaded at runtime. Preferred.
//! - [`Backend::Nettop`]: one `/usr/bin/nettop` run per sample, parsed from CSV. Fallback.
//!
//! macOS only.

use std::collections::HashMap;

use anyhow::Result;

mod nettop;
mod nstat;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetCounters {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_packets: u64,
    pub tx_packets: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum Backend {
    NetworkStatistics,
    Nettop,
}

enum Inner {
    /// The framework, plus an optional nettop run merged in (see [`NetMonitor::set_nettop_supplement`]).
    NStat(nstat::NStat, Option<nettop::Nettop>),
    Nettop(nettop::Nettop),
}

pub struct NetMonitor {
    inner: Inner,
    /// Last value reported per pid; output is clamped to never go below it.
    last: HashMap<i32, NetCounters>,
}

impl NetMonitor {
    /// Starts monitoring. Prefers the private NetworkStatistics framework; falls back to nettop.
    pub fn new() -> Result<Self> {
        match Self::with_backend(Backend::NetworkStatistics) {
            Ok(m) => Ok(m),
            Err(e) => {
                log::info!("NetworkStatistics unavailable ({e:#}); falling back to nettop");
                Self::with_backend(Backend::Nettop)
            }
        }
    }

    /// Starts monitoring with a specific backend (no fallback).
    pub fn with_backend(backend: Backend) -> Result<Self> {
        let inner = match backend {
            Backend::NetworkStatistics => {
                Inner::NStat(nstat::NStat::new()?, nettop::Nettop::new().ok())
            }
            Backend::Nettop => Inner::Nettop(nettop::Nettop::new()?),
        };
        Ok(Self {
            inner,
            last: HashMap::new(),
        })
    }

    pub fn backend(&self) -> Backend {
        match self.inner {
            Inner::NStat(..) => Backend::NetworkStatistics,
            Inner::Nettop(_) => Backend::Nettop,
        }
    }

    /// With the NetworkStatistics backend, also merge in `nettop` (on by default when it runs).
    ///
    /// An unentitled process only gets its own user's kernel sockets from the framework; the
    /// entitled `/usr/bin/nettop` also sees other users' (root daemons) sockets and
    /// Network.framework userland flows (QUIC "channel" flows of Safari, sharingd...). Per pid
    /// the larger of the two cumulative values is reported, so the merge never over-counts.
    /// Costs one ~20 ms `nettop` run per sample. No effect on the Nettop backend.
    pub fn set_nettop_supplement(&mut self, on: bool) {
        if let Inner::NStat(_, sup) = &mut self.inner {
            if !on {
                *sup = None;
            } else if sup.is_none() {
                *sup = nettop::Nettop::new().ok();
            }
        }
    }

    /// CUMULATIVE counters per pid since each process started (or since the monitor started
    /// if earlier history is unavailable), summed over all its TCP+UDP sockets, including
    /// sockets that have already closed. Values never decrease between calls for a pid.
    /// Cheap enough to call every 1–5 s. Pids that exited are dropped.
    pub fn sample(&mut self) -> HashMap<i32, NetCounters> {
        let mut raw = match &mut self.inner {
            Inner::NStat(n, sup) => {
                let mut m = n.sample();
                if let Some(sup) = sup {
                    for (pid, c) in sup.sample() {
                        let e = m.entry(pid).or_default();
                        *e = max(*e, c);
                    }
                }
                m
            }
            Inner::Nettop(n) => n.sample(),
        };
        for (pid, c) in raw.iter_mut() {
            if let Some(prev) = self.last.get(pid) {
                *c = max(*c, *prev);
            }
        }
        self.last = raw.clone();
        raw
    }
}

pub(crate) fn add(a: NetCounters, b: NetCounters) -> NetCounters {
    NetCounters {
        rx_bytes: a.rx_bytes.saturating_add(b.rx_bytes),
        tx_bytes: a.tx_bytes.saturating_add(b.tx_bytes),
        rx_packets: a.rx_packets.saturating_add(b.rx_packets),
        tx_packets: a.tx_packets.saturating_add(b.tx_packets),
    }
}

fn max(a: NetCounters, b: NetCounters) -> NetCounters {
    NetCounters {
        rx_bytes: a.rx_bytes.max(b.rx_bytes),
        tx_bytes: a.tx_bytes.max(b.tx_bytes),
        rx_packets: a.rx_packets.max(b.rx_packets),
        tx_packets: a.tx_packets.max(b.tx_packets),
    }
}

/// True unless the pid definitely no longer exists.
pub(crate) fn pid_alive(pid: i32) -> bool {
    if pid <= 0 {
        return pid == 0;
    }
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

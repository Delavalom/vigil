//! "Energy Impact", the same score Activity Monitor, `top -stats power` and
//! `powermetrics` show.
//!
//! The score is a weighted sum of what a process did during the interval,
//! scaled so that one fully busy core at default QoS is 100. The weights come
//! from `/usr/share/pmenergy/<board-id>.plist` (Intel Macs) or
//! `/usr/share/pmenergy/default.plist` (Apple silicon).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Coefficients {
    pub cpu_time: f64,
    pub cpu_wakeups: f64,
    pub diskio_bytes_read: f64,
    pub diskio_bytes_written: f64,
    pub gpu_time: f64,
    pub network_recv_bytes: f64,
    pub network_sent_bytes: f64,
    pub network_recv_packets: f64,
    pub network_sent_packets: f64,
    /// default, maintenance, background, utility, legacy, user-initiated, user-interactive
    pub qos: [f64; 7],
}

impl Default for Coefficients {
    /// The values in macOS 26's `default.plist`.
    fn default() -> Self {
        Self {
            cpu_time: 1.0,
            cpu_wakeups: 0.0002,
            diskio_bytes_read: 4.5e-10,
            diskio_bytes_written: 2.4e-10,
            gpu_time: 0.0,
            network_recv_bytes: 0.0,
            network_sent_bytes: 0.0,
            network_recv_packets: 4e-6,
            network_sent_packets: 4e-6,
            qos: [1.0, 0.8, 0.8, 1.0, 1.0, 1.0, 1.0],
        }
    }
}

impl Coefficients {
    /// Loads the coefficients this Mac uses, falling back to the built-in defaults.
    pub fn load() -> Self {
        let dir = std::path::Path::new("/usr/share/pmenergy");
        let candidates = board_id()
            .map(|b| dir.join(format!("{b}.plist")))
            .into_iter()
            .chain(std::iter::once(dir.join("default.plist")));
        for path in candidates {
            if let Some(c) = Self::from_plist(&path) {
                return c;
            }
        }
        Self::default()
    }

    fn from_plist(path: &std::path::Path) -> Option<Self> {
        let out = std::process::Command::new("/usr/bin/plutil")
            .args(["-extract", "energy_constants", "json", "-o", "-"])
            .arg(path)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let map: HashMap<String, f64> = serde_json::from_slice(&out.stdout).ok()?;
        Some(Self::from_map(&map))
    }

    pub fn from_map(map: &HashMap<String, f64>) -> Self {
        let d = Self::default();
        let g = |k: &str, def: f64| map.get(k).copied().unwrap_or(def);
        let bg = g("kqos_background", d.qos[2]);
        Self {
            cpu_time: g("kcpu_time", d.cpu_time),
            cpu_wakeups: g("kcpu_wakeups", d.cpu_wakeups),
            diskio_bytes_read: g("kdiskio_bytesread", d.diskio_bytes_read),
            diskio_bytes_written: g("kdiskio_byteswritten", d.diskio_bytes_written),
            gpu_time: g("kgpu_time", d.gpu_time),
            network_recv_bytes: g("knetwork_recv_bytes", 0.0),
            network_sent_bytes: g("knetwork_sent_bytes", 0.0),
            network_recv_packets: g("knetwork_recv_packets", d.network_recv_packets),
            network_sent_packets: g("knetwork_sent_packets", d.network_sent_packets),
            qos: [
                g("kqos_default", 1.0),
                g("kqos_maintenance", bg),
                bg,
                g("kqos_utility", 1.0),
                g("kqos_legacy", 1.0),
                g("kqos_user_initiated", 1.0),
                g("kqos_user_interactive", 1.0),
            ],
        }
    }
}

/// What a process did during one interval (deltas, not totals).
#[derive(Clone, Debug, Default)]
pub struct Activity {
    pub interval_s: f64,
    pub cpu_ns: u64,
    pub qos_ns: [u64; 7],
    pub wakeups: u64,
    pub disk_read: u64,
    pub disk_written: u64,
    pub gpu_ns: u64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    pub net_rx_packets: u64,
    pub net_tx_packets: u64,
}

/// Energy Impact for the interval. 100 = one core busy for the whole interval.
pub fn impact(c: &Coefficients, a: &Activity) -> f64 {
    if a.interval_s <= 0.0 {
        return 0.0;
    }
    let qos_total: u64 = a.qos_ns.iter().sum();
    // CPU time not attributed to any QoS bucket counts at default weight.
    let unattributed = a.cpu_ns.saturating_sub(qos_total);
    let weighted_cpu_s: f64 = a
        .qos_ns
        .iter()
        .zip(c.qos.iter())
        .map(|(&ns, &w)| ns as f64 * w)
        .sum::<f64>()
        / 1e9
        + unattributed as f64 / 1e9 * c.qos[0];
    let score = weighted_cpu_s * c.cpu_time
        + a.wakeups as f64 * c.cpu_wakeups
        + a.disk_read as f64 * c.diskio_bytes_read
        + a.disk_written as f64 * c.diskio_bytes_written
        + a.gpu_ns as f64 / 1e9 * c.gpu_time
        + a.net_rx_bytes as f64 * c.network_recv_bytes
        + a.net_tx_bytes as f64 * c.network_sent_bytes
        + a.net_rx_packets as f64 * c.network_recv_packets
        + a.net_tx_packets as f64 * c.network_sent_packets;
    100.0 * score / a.interval_s
}

fn board_id() -> Option<String> {
    let out = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains("\"board-id\""))?;
    // "board-id" = <"Mac-06F11F11946D27C5">
    let start = line.find("<\"")? + 2;
    let end = line[start..].find('"')? + start;
    let id = &line[start..end];
    id.starts_with("Mac-").then(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_busy_core_is_100() {
        let c = Coefficients::default();
        let a = Activity { interval_s: 2.0, cpu_ns: 2_000_000_000, qos_ns: [2_000_000_000, 0, 0, 0, 0, 0, 0], ..Default::default() };
        assert!((impact(&c, &a) - 100.0).abs() < 1e-9);
    }

    #[test]
    fn background_qos_is_cheaper() {
        let c = Coefficients::default();
        let a = Activity { interval_s: 1.0, cpu_ns: 1_000_000_000, qos_ns: [0, 0, 1_000_000_000, 0, 0, 0, 0], ..Default::default() };
        assert!((impact(&c, &a) - 80.0).abs() < 1e-9);
    }

    #[test]
    fn wakeups_and_disk_add_up() {
        let c = Coefficients::default();
        let a = Activity { interval_s: 1.0, wakeups: 1000, disk_read: 1_000_000_000, ..Default::default() };
        // 1000 * 0.0002 + 1e9 * 4.5e-10 = 0.2 + 0.45 -> 65
        assert!((impact(&c, &a) - 65.0).abs() < 1e-6);
    }

    #[test]
    fn loads_this_macs_plist() {
        let c = Coefficients::load();
        assert!(c.cpu_time > 0.0);
    }

    #[test]
    fn parses_plist_keys() {
        let mut m = HashMap::new();
        m.insert("kcpu_time".to_string(), 2.0);
        m.insert("kqos_background".to_string(), 0.5);
        let c = Coefficients::from_map(&m);
        assert_eq!(c.cpu_time, 2.0);
        assert_eq!(c.qos[2], 0.5);
        assert_eq!(c.qos[1], 0.5);
    }
}

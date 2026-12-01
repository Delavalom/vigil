//! Rows and snapshots the app shows and the history database stores.

use serde::{Deserialize, Serialize};

/// One row of the process table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessRow {
    pub pid: i32,
    pub ppid: i32,
    pub uid: u32,
    pub user: String,
    pub name: String,
    pub path: Option<String>,
    /// "Apple" or "Intel" (Rosetta).
    pub kind: String,
    pub sandboxed: Option<bool>,
    /// False when the kernel hid this process's usage from us (another
    /// user's process and no helper). Usage columns are then `None`.
    pub full: bool,
    pub started: Option<f64>,

    // CPU
    pub cpu_pct: Option<f64>,
    pub cpu_time_s: Option<f64>,
    pub threads: Option<u32>,
    /// Idle wake ups during the last interval (Activity Monitor shows this count).
    pub idle_wakeups: Option<u64>,

    // Memory
    pub memory: Option<u64>,
    pub real_memory: Option<u64>,
    pub peak_memory: Option<u64>,
    /// Memory held in the compressor ("Compressed Mem").
    pub compressed: Option<u64>,
    /// Mach ports held ("Ports"). Only readable as root, and not for every process.
    pub ports: Option<u32>,

    // Energy
    pub energy_impact: Option<f64>,
    /// Measured power from the kernel's energy counters, watts.
    pub power_w: Option<f64>,
    pub preventing_sleep: bool,
    /// In App Nap ("App Nap": Yes/No).
    pub app_nap: Option<bool>,

    // Disk (totals since start, and per-second rates)
    pub disk_read: Option<u64>,
    pub disk_written: Option<u64>,
    pub disk_read_rate: Option<f64>,
    pub disk_write_rate: Option<f64>,

    // Network (totals, and per-second rates)
    pub net_rx: Option<u64>,
    pub net_tx: Option<u64>,
    pub net_rx_packets: Option<u64>,
    pub net_tx_packets: Option<u64>,
    pub net_rx_rate: Option<f64>,
    pub net_tx_rate: Option<f64>,

    // GPU
    pub gpu_pct: Option<f64>,
    pub gpu_time_s: Option<f64>,
}

/// Whole-machine numbers for one moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSnapshot {
    pub at: f64,
    pub interval_s: f64,

    // CPU, percentages of the whole machine (0-100)
    pub cpu_user: f64,
    pub cpu_system: f64,
    pub cpu_idle: f64,
    /// Per core busy percentage (0-100), in core order.
    pub cores: Vec<f64>,
    pub perf_cores: u32,
    pub efficiency_cores: u32,
    pub load_avg: [f64; 3],
    pub processes: u32,
    pub threads: u32,
    pub uptime_s: f64,

    // Memory (bytes)
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_app: u64,
    pub mem_wired: u64,
    pub mem_compressed: u64,
    pub mem_cached: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    /// 1 = normal (green), 2 = warning (yellow), 4 = critical (red).
    pub pressure_level: u32,
    /// Memory pressure as Activity Monitor graphs it, 0-100.
    pub pressure_pct: f64,

    // Disk
    pub disk_read_bytes: u64,
    pub disk_write_bytes: u64,
    pub disk_read_ops: u64,
    pub disk_write_ops: u64,
    pub disk_read_rate: f64,
    pub disk_write_rate: f64,
    pub disk_read_ops_rate: f64,
    pub disk_write_ops_rate: f64,
    pub disk_free: u64,
    pub disk_total: u64,

    // Network (all interfaces except loopback)
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    pub net_rx_packets: u64,
    pub net_tx_packets: u64,
    pub net_rx_rate: f64,
    pub net_tx_rate: f64,
    pub net_rx_packets_rate: f64,
    pub net_tx_packets_rate: f64,

    // Energy
    pub energy_impact_total: f64,
    pub battery: Option<Battery>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    pub percent: f64,
    pub charging: bool,
    pub on_battery: bool,
    /// Minutes, when macOS has an estimate.
    pub time_to_empty_min: Option<i64>,
    pub time_to_full_min: Option<i64>,
}

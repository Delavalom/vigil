//! Alert rules evaluated on every live sample. Each alert says what is wrong in
//! plain words and which one-tap fixes apply.

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use vigil_core::{ProcessRow, SystemSnapshot};

use crate::text;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertKind {
    RunawayCpu,
    MemoryLeak,
    MemoryPressure,
    Hot,
    Fans,
    BatteryHog,
    DiskFull,
}

impl AlertKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RunawayCpu => "runawayCpu",
            Self::MemoryLeak => "memoryLeak",
            Self::MemoryPressure => "memoryPressure",
            Self::Hot => "hot",
            Self::Fans => "fans",
            Self::BatteryHog => "batteryHog",
            Self::DiskFull => "diskFull",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::RunawayCpu, Self::MemoryLeak, Self::MemoryPressure, Self::Hot, Self::Fans, Self::BatteryHog, Self::DiskFull]
            .into_iter()
            .find(|k| k.as_str() == s)
    }

    /// Alerts about one app are cooled down per app; the rest per Mac.
    fn per_process(self) -> bool {
        matches!(self, Self::RunawayCpu | Self::MemoryLeak | Self::BatteryHog)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fix {
    Quit,
    ForceQuit,
    Restart,
}

impl Fix {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::ForceQuit => "forceQuit",
            Self::Restart => "restart",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub kind: AlertKind,
    pub at: f64,
    pub pid: Option<i32>,
    pub name: Option<String>,
    pub path: Option<String>,
    pub title: String,
    pub body: String,
    pub fixes: Vec<Fix>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AlertConfig {
    pub enabled: bool,
    pub runaway_cpu: bool,
    pub runaway_cpu_pct: f64,
    pub runaway_cpu_seconds: f64,
    pub memory_leak: bool,
    pub leak_growth_bytes: u64,
    pub leak_window_seconds: f64,
    pub memory_pressure: bool,
    pub pressure_seconds: f64,
    pub hot: bool,
    pub hot_celsius: f64,
    pub hot_seconds: f64,
    pub fans: bool,
    pub fans_pct: f64,
    pub fans_seconds: f64,
    pub battery_hog: bool,
    pub battery_hog_energy: f64,
    pub battery_hog_seconds: f64,
    pub disk_full: bool,
    pub disk_free_pct: f64,
    /// Don't repeat the same alert about the same thing within this many seconds.
    pub cooldown_seconds: f64,
}

impl Default for AlertConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            runaway_cpu: true,
            runaway_cpu_pct: 90.0,
            runaway_cpu_seconds: 120.0,
            memory_leak: true,
            leak_growth_bytes: 1 << 30,
            leak_window_seconds: 900.0,
            memory_pressure: true,
            pressure_seconds: 60.0,
            hot: true,
            hot_celsius: 95.0,
            hot_seconds: 60.0,
            fans: true,
            fans_pct: 85.0,
            fans_seconds: 180.0,
            battery_hog: true,
            battery_hog_energy: 60.0,
            battery_hog_seconds: 300.0,
            disk_full: true,
            disk_free_pct: 5.0,
            cooldown_seconds: 1800.0,
        }
    }
}

/// Everything the rules look at for one moment.
pub struct LiveInput<'a> {
    pub at: f64,
    pub rows: &'a [ProcessRow],
    pub system: &'a SystemSnapshot,
    pub cpu_temp_c: Option<f64>,
    /// Highest fan speed as a percentage of its maximum.
    pub fan_pct: Option<f64>,
    /// Our own pid, never alerted on.
    pub self_pid: i32,
}

/// Processes that must never get a quit button.
const PROTECTED: &[&str] = &["kernel_task", "launchd", "WindowServer", "loginwindow", "logd", "opendirectoryd", "Finder"];

type Key = (i32, Option<u64>);

fn key(r: &ProcessRow) -> Key {
    (r.pid, r.started.map(|s| (s * 1000.0) as u64))
}

#[derive(Default)]
pub struct AlertEngine {
    config: AlertConfig,
    /// When a process went above the CPU limit, and when it was last above it.
    cpu_since: HashMap<Key, (f64, f64)>,
    hog_since: HashMap<Key, (f64, f64, u32)>,
    mem: HashMap<Key, VecDeque<(f64, u64)>>,
    pressure_since: Option<f64>,
    hot_since: Option<f64>,
    fans_since: Option<f64>,
    last_fired: HashMap<(AlertKind, String), f64>,
}

/// How long a process may dip under the CPU limit without restarting the clock.
const CPU_DIP_GRACE_S: f64 = 15.0;

impl AlertEngine {
    pub fn new(config: AlertConfig) -> Self {
        Self { config, ..Default::default() }
    }

    pub fn config(&self) -> &AlertConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: AlertConfig) {
        self.config = config;
    }

    /// Seeds the cooldown from an alert recorded before a restart, so
    /// relaunching Vigil doesn't repeat alerts the person has already seen.
    pub fn remember(&mut self, kind: &str, name: Option<&str>, at: f64) {
        let Some(kind) = AlertKind::parse(kind) else { return };
        let subject = if kind.per_process() { name.unwrap_or_default() } else { "" };
        let e = self.last_fired.entry((kind, subject.to_string())).or_insert(at);
        *e = e.max(at);
    }

    fn cooled(&mut self, kind: AlertKind, subject: &str, at: f64) -> bool {
        let k = (kind, subject.to_string());
        match self.last_fired.get(&k) {
            Some(&t) if at - t < self.config.cooldown_seconds => false,
            _ => {
                self.last_fired.insert(k, at);
                true
            }
        }
    }

    fn fixes_for(r: &ProcessRow) -> Vec<Fix> {
        if PROTECTED.contains(&r.name.as_str()) || r.pid <= 1 {
            return Vec::new();
        }
        let mut f = vec![Fix::Quit, Fix::ForceQuit];
        // Only top-level apps can be relaunched; helpers nested inside an
        // app bundle (Chrome renderers, XPC services) are started by their app.
        if r.path.as_deref().is_some_and(|p| p.contains(".app/Contents/MacOS/") && p.matches(".app/").count() == 1) {
            f.push(Fix::Restart);
        }
        f
    }

    fn proc_alert(kind: AlertKind, at: f64, r: &ProcessRow, title: String, body: String) -> Alert {
        Alert { kind, at, pid: Some(r.pid), name: Some(r.name.clone()), path: r.path.clone(), title, body, fixes: Self::fixes_for(r) }
    }

    pub fn evaluate(&mut self, input: &LiveInput) -> Vec<Alert> {
        let c = self.config.clone();
        let at = input.at;
        let mut out = Vec::new();
        if !c.enabled {
            return out;
        }
        let alive: std::collections::HashSet<Key> = input.rows.iter().map(key).collect();
        self.cpu_since.retain(|k, _| alive.contains(k));
        self.hog_since.retain(|k, _| alive.contains(k));
        self.mem.retain(|k, _| alive.contains(k));

        // Per-app alerts only for processes the person can do something about.
        for r in input.rows.iter().filter(|r| r.pid != input.self_pid && !Self::fixes_for(r).is_empty()) {
            let k = key(r);

            // An app stuck at full CPU.
            if c.runaway_cpu {
                match r.cpu_pct {
                    Some(cpu) if cpu >= c.runaway_cpu_pct => {
                        let e = self.cpu_since.entry(k).or_insert((at, at));
                        e.1 = at;
                        let since = e.0;
                        if at - since >= c.runaway_cpu_seconds && self.cooled(AlertKind::RunawayCpu, &r.name, at) {
                            out.push(Self::proc_alert(
                                AlertKind::RunawayCpu,
                                at,
                                r,
                                format!("{} is using a lot of CPU", r.name),
                                format!(
                                    "It has been at {} for {}. That drains the battery and heats your Mac.",
                                    text::percent(cpu),
                                    text::duration(at - since)
                                ),
                            ));
                        }
                    }
                    // A short dip (another app briefly took a core) doesn't
                    // restart the clock; a real pause does.
                    Some(_) => {
                        if self.cpu_since.get(&k).is_some_and(|&(_, high)| at - high > CPU_DIP_GRACE_S) {
                            self.cpu_since.remove(&k);
                        }
                    }
                    None => {}
                }
            }

            // Memory that only grows.
            if c.memory_leak {
                if let Some(m) = r.memory {
                    let q = self.mem.entry(k).or_default();
                    q.push_back((at, m));
                    while q.front().is_some_and(|(t, _)| at - t > c.leak_window_seconds) {
                        q.pop_front();
                    }
                    if q.len() >= 6 {
                        let (t0, m0) = q[0];
                        let mems: Vec<u64> = q.iter().map(|x| x.1).collect();
                        let steady = crate::rising_floor(&mems, c.leak_growth_bytes / 4);
                        let covered = at - t0 >= c.leak_window_seconds * 0.8;
                        if covered && steady && m >= m0 + c.leak_growth_bytes && self.cooled(AlertKind::MemoryLeak, &r.name, at) {
                            out.push(Self::proc_alert(
                                AlertKind::MemoryLeak,
                                at,
                                r,
                                format!("{} keeps using more memory", r.name),
                                format!(
                                    "It grew from {} to {} in {} and has not let go. Restarting it frees the memory.",
                                    text::bytes(m0),
                                    text::bytes(m),
                                    text::duration(at - t0)
                                ),
                            ));
                        }
                    }
                }
            }

            // An app draining the battery.
            if c.battery_hog && input.system.battery.as_ref().is_some_and(|b| b.on_battery) {
                if let Some(e) = r.energy_impact {
                    let entry = self.hog_since.entry(k).or_insert((at, 0.0, 0));
                    entry.1 += e;
                    entry.2 += 1;
                    let (since, sum, n) = *entry;
                    let avg = sum / n as f64;
                    if at - since >= c.battery_hog_seconds {
                        if avg >= c.battery_hog_energy && self.cooled(AlertKind::BatteryHog, &r.name, at) {
                            out.push(Self::proc_alert(
                                AlertKind::BatteryHog,
                                at,
                                r,
                                format!("{} is draining your battery", r.name),
                                format!("Its energy use has been high for {}. Quitting it makes the battery last longer.", text::duration(at - since)),
                            ));
                        }
                        self.hog_since.remove(&k);
                    }
                }
            } else {
                self.hog_since.clear();
            }
        }

        let busiest = || {
            input
                .rows
                .iter()
                .filter(|r| r.pid != input.self_pid && !PROTECTED.contains(&r.name.as_str()))
                .max_by(|a, b| a.cpu_pct.unwrap_or(0.0).total_cmp(&b.cpu_pct.unwrap_or(0.0)))
        };
        let biggest = || {
            input
                .rows
                .iter()
                .filter(|r| r.pid != input.self_pid && !PROTECTED.contains(&r.name.as_str()))
                .max_by_key(|r| r.memory.unwrap_or(0))
        };

        // Memory pressure.
        if c.memory_pressure && input.system.pressure_level >= 2 {
            let since = *self.pressure_since.get_or_insert(at);
            if at - since >= c.pressure_seconds && self.cooled(AlertKind::MemoryPressure, "", at) {
                let mut a = Alert {
                    kind: AlertKind::MemoryPressure,
                    at,
                    pid: None,
                    name: None,
                    path: None,
                    title: "Your Mac is running out of memory".into(),
                    body: "Apps will slow down until some memory is freed.".into(),
                    fixes: Vec::new(),
                };
                if let Some(b) = biggest() {
                    a.body = format!("{} is using {}. Quitting it frees the most memory.", b.name, text::bytes(b.memory.unwrap_or(0)));
                    a.pid = Some(b.pid);
                    a.name = Some(b.name.clone());
                    a.path = b.path.clone();
                    a.fixes = Self::fixes_for(b);
                }
                out.push(a);
            }
        } else {
            self.pressure_since = None;
        }

        // Heat.
        if c.hot && input.cpu_temp_c.is_some_and(|t| t >= c.hot_celsius) {
            let since = *self.hot_since.get_or_insert(at);
            if at - since >= c.hot_seconds && self.cooled(AlertKind::Hot, "", at) {
                let temp = input.cpu_temp_c.unwrap_or(0.0);
                let mut a = Alert {
                    kind: AlertKind::Hot,
                    at,
                    pid: None,
                    name: None,
                    path: None,
                    title: "Your Mac is very hot".into(),
                    body: format!("The processor is at {temp:.0}°C."),
                    fixes: Vec::new(),
                };
                if let Some(b) = busiest() {
                    a.body = format!("The processor is at {temp:.0}°C. {} is the busiest app ({} CPU).", b.name, text::percent(b.cpu_pct.unwrap_or(0.0)));
                    a.pid = Some(b.pid);
                    a.name = Some(b.name.clone());
                    a.path = b.path.clone();
                    a.fixes = Self::fixes_for(b);
                }
                out.push(a);
            }
        } else {
            self.hot_since = None;
        }

        // Fans.
        if c.fans && input.fan_pct.is_some_and(|f| f >= c.fans_pct) {
            let since = *self.fans_since.get_or_insert(at);
            if at - since >= c.fans_seconds && self.cooled(AlertKind::Fans, "", at) {
                let mut a = Alert {
                    kind: AlertKind::Fans,
                    at,
                    pid: None,
                    name: None,
                    path: None,
                    title: "The fans are running loud".into(),
                    body: format!("They have been near full speed for {}.", text::duration(at - since)),
                    fixes: Vec::new(),
                };
                if let Some(b) = busiest() {
                    a.body.push_str(&format!(" {} is the busiest app.", b.name));
                    a.pid = Some(b.pid);
                    a.name = Some(b.name.clone());
                    a.path = b.path.clone();
                    a.fixes = Self::fixes_for(b);
                }
                out.push(a);
            }
        } else {
            self.fans_since = None;
        }

        // Disk space.
        let s = input.system;
        if c.disk_full && s.disk_total > 0 {
            let free_pct = 100.0 * s.disk_free as f64 / s.disk_total as f64;
            if free_pct < c.disk_free_pct && self.cooled(AlertKind::DiskFull, "", at) {
                out.push(Alert {
                    kind: AlertKind::DiskFull,
                    at,
                    pid: None,
                    name: None,
                    path: None,
                    title: "Your disk is almost full".into(),
                    body: format!("Only {} is free. Your Mac slows down when the disk is full.", text::bytes(s.disk_free)),
                    fixes: Vec::new(),
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;

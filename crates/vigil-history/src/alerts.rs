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
            leak_growth_bytes: 1_000_000_000,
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
    cpu_since: HashMap<Key, f64>,
    hog_since: HashMap<Key, (f64, f64, u32)>,
    mem: HashMap<Key, VecDeque<(f64, u64)>>,
    pressure_since: Option<f64>,
    hot_since: Option<f64>,
    fans_since: Option<f64>,
    last_fired: HashMap<(AlertKind, String), f64>,
}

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
        if r.path.as_deref().is_some_and(|p| p.contains(".app/Contents/MacOS/")) {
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

        for r in input.rows.iter().filter(|r| r.pid != input.self_pid) {
            let k = key(r);

            // An app stuck at full CPU.
            if c.runaway_cpu {
                match r.cpu_pct {
                    Some(cpu) if cpu >= c.runaway_cpu_pct => {
                        let since = *self.cpu_since.entry(k).or_insert(at);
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
                    Some(_) => {
                        self.cpu_since.remove(&k);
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
mod tests {
    use super::*;

    fn row(pid: i32, name: &str, cpu: f64, mem: u64) -> ProcessRow {
        ProcessRow {
            pid,
            name: name.into(),
            cpu_pct: Some(cpu),
            memory: Some(mem),
            energy_impact: Some(cpu),
            started: Some(100.0),
            full: true,
            path: Some(format!("/Applications/{name}.app/Contents/MacOS/{name}")),
            ..Default::default()
        }
    }

    fn run(engine: &mut AlertEngine, at: f64, rows: &[ProcessRow], sys: &SystemSnapshot, temp: Option<f64>) -> Vec<Alert> {
        engine.evaluate(&LiveInput { at, rows, system: sys, cpu_temp_c: temp, fan_pct: None, self_pid: 999_999 })
    }

    #[test]
    fn runaway_cpu_needs_two_minutes_and_respects_cooldown() {
        let mut e = AlertEngine::new(AlertConfig::default());
        let sys = SystemSnapshot::default();
        let rows = vec![row(10, "Spinner", 99.0, 1)];
        let mut fired = Vec::new();
        for i in 0..40 {
            fired.extend(run(&mut e, 1000.0 + i as f64 * 5.0, &rows, &sys, None));
        }
        assert_eq!(fired.len(), 1, "fires once, then cooldown");
        assert_eq!(fired[0].kind, AlertKind::RunawayCpu);
        assert!((fired[0].at - 1120.0).abs() < 1e-9);
        assert_eq!(fired[0].fixes, vec![Fix::Quit, Fix::ForceQuit, Fix::Restart]);
        assert!(fired[0].body.contains("99%"));
    }

    #[test]
    fn dip_resets_the_cpu_timer() {
        let mut e = AlertEngine::new(AlertConfig::default());
        let sys = SystemSnapshot::default();
        let mut fired = 0;
        for i in 0..40 {
            let cpu = if i % 20 == 19 { 10.0 } else { 99.0 };
            fired += run(&mut e, 1000.0 + i as f64 * 5.0, &[row(10, "Bursty", cpu, 1)], &sys, None).len();
        }
        assert_eq!(fired, 0);
    }

    #[test]
    fn leak_fires_on_steady_growth_only() {
        let mut e = AlertEngine::new(AlertConfig::default());
        let sys = SystemSnapshot::default();
        let mut fired = Vec::new();
        for i in 0..200 {
            let at = 1000.0 + i as f64 * 5.0;
            let leak = row(1, "Leaky", 1.0, 200_000_000 + i as u64 * 8_000_000);
            let saw = row(2, "Saw", 1.0, 500_000_000 + (i % 10) as u64 * 300_000_000);
            fired.extend(run(&mut e, at, &[leak, saw], &sys, None));
        }
        assert_eq!(fired.len(), 1, "{fired:#?}");
        assert_eq!(fired[0].name.as_deref(), Some("Leaky"));
    }

    #[test]
    fn heat_names_busiest_app_and_protects_system() {
        let mut e = AlertEngine::new(AlertConfig::default());
        let sys = SystemSnapshot::default();
        let rows = vec![row(1, "WindowServer", 300.0, 1), row(50, "Blender", 250.0, 1)];
        let mut fired = Vec::new();
        for i in 0..40 {
            fired.extend(run(&mut e, 1000.0 + i as f64 * 5.0, &rows, &sys, Some(99.0)));
        }
        let hot: Vec<_> = fired.iter().filter(|a| a.kind == AlertKind::Hot).collect();
        assert_eq!(hot.len(), 1);
        assert_eq!(hot[0].name.as_deref(), Some("Blender"));
        assert!(!hot[0].fixes.is_empty());
        let ws_runaway = fired.iter().find(|a| a.kind == AlertKind::RunawayCpu && a.name.as_deref() == Some("WindowServer")).unwrap();
        assert!(ws_runaway.fixes.is_empty(), "WindowServer never gets a quit button");
    }

    #[test]
    fn pressure_and_disk() {
        let mut e = AlertEngine::new(AlertConfig::default());
        let sys = SystemSnapshot { pressure_level: 4, disk_free: 1_000_000_000, disk_total: 500_000_000_000, ..Default::default() };
        let rows = vec![row(5, "Chrome", 1.0, 5_000_000_000)];
        let mut fired = Vec::new();
        for i in 0..20 {
            fired.extend(run(&mut e, 1000.0 + i as f64 * 5.0, &rows, &sys, None));
        }
        assert!(fired.iter().any(|a| a.kind == AlertKind::DiskFull));
        let p = fired.iter().find(|a| a.kind == AlertKind::MemoryPressure).unwrap();
        assert!(p.body.contains("Chrome is using 5.0 GB"));
    }

    #[test]
    fn disabled_does_nothing() {
        let mut e = AlertEngine::new(AlertConfig { enabled: false, ..Default::default() });
        let sys = SystemSnapshot { pressure_level: 4, ..Default::default() };
        for i in 0..50 {
            assert!(run(&mut e, i as f64 * 5.0, &[row(1, "X", 100.0, 1)], &sys, Some(110.0)).is_empty());
        }
    }

    #[test]
    fn config_roundtrips_with_missing_fields() {
        let c: AlertConfig = serde_json::from_str(r#"{"hotCelsius": 90}"#).unwrap();
        assert_eq!(c.hot_celsius, 90.0);
        assert!(c.runaway_cpu);
    }
}

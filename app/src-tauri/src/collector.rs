//! The background loop: samples everything, records history, checks alerts,
//! and pushes a `live` event to every window.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use vigil_core::sampler::{Extra, NetUsage};
use vigil_core::{ProcessRow, ProcessSampler, SystemSampler, SystemSnapshot};
use vigil_history::alerts::LiveInput;
use vigil_history::store::AlertRecord;
use vigil_history::{AlertEngine, ProcPoint, Store, SystemPoint, select_for_history};
use vigil_sensors::{SensorSample, Sensors};

use crate::settings::Settings;

/// One live update, as the UI receives it.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub at: f64,
    pub system: SystemSnapshot,
    pub sensors: SensorSample,
    pub rows: Vec<ProcessRow>,
    pub windowed: Vec<i32>,
    /// Average energy impact per process name over 12 hours.
    pub power12h: HashMap<String, f64>,
    /// App names seen in the last 12 hours.
    pub recent_apps: Vec<String>,
    pub helper_connected: bool,
    /// The running helper is an older build than the one inside this app.
    pub helper_outdated: bool,
    pub net_backend: String,
    pub hidden: usize,
    pub unread_alerts: usize,
    pub my_uid: u32,
    pub my_pid: i32,
}

/// Short system history kept in memory for the bottom-panel graphs.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tick {
    pub at: f64,
    pub cpu_user: f64,
    pub cpu_system: f64,
    pub pressure_pct: f64,
    pub pressure_level: u32,
    pub energy: f64,
    pub disk_read: f64,
    pub disk_write: f64,
    pub disk_read_ops: f64,
    pub disk_write_ops: f64,
    pub net_rx: f64,
    pub net_tx: f64,
    pub net_rx_packets: f64,
    pub net_tx_packets: f64,
    pub gpu: Option<f64>,
    pub cpu_power: Option<f64>,
    pub gpu_power: Option<f64>,
    pub cpu_temp: Option<f64>,
}

pub struct Shared {
    pub latest: Mutex<Option<Arc<Live>>>,
    pub ticks: Mutex<VecDeque<Tick>>,
    pub settings: Mutex<Settings>,
    pub store: Mutex<Store>,
    pub unread_alerts: Mutex<usize>,
    pub helper: Mutex<Option<vigil_helper::HelperClient>>,
    /// Windows that show live data right now (they say so through `watch_live`).
    pub live_watchers: Mutex<HashSet<String>>,
}

pub const TICKS_KEPT: usize = 300;

impl Shared {
    pub fn new(settings: Settings, store: Store) -> Self {
        Self {
            latest: Mutex::new(None),
            ticks: Mutex::new(VecDeque::with_capacity(TICKS_KEPT)),
            settings: Mutex::new(settings),
            store: Mutex::new(store),
            unread_alerts: Mutex::new(0),
            helper: Mutex::new(None),
            live_watchers: Mutex::new(HashSet::new()),
        }
    }

    /// Runs `f` with a connected helper, reconnecting once if needed.
    pub fn with_helper<T>(&self, f: impl Fn(&mut vigil_helper::HelperClient) -> anyhow::Result<T>) -> Option<anyhow::Result<T>> {
        let mut guard = self.helper.lock().ok()?;
        if guard.is_none() {
            *guard = vigil_helper::HelperClient::connect();
        }
        let client = guard.as_mut()?;
        match f(client) {
            Ok(v) => Some(Ok(v)),
            Err(_) => {
                // The helper may have restarted; try one fresh connection.
                *guard = vigil_helper::HelperClient::connect();
                let client = guard.as_mut()?;
                Some(f(client))
            }
        }
    }
}

fn now() -> f64 {
    vigil_core::time::now_unix()
}

pub fn spawn(app: AppHandle, shared: Arc<Shared>) {
    std::thread::Builder::new()
        .name("vigil-collector".into())
        .spawn(move || run(app, shared))
        .expect("collector thread");
}

/// An autorelease pool for one tick. This thread never returns to a run loop,
/// so nothing else drains what AppKit autoreleases here: NSWorkspace builds a
/// fresh NSRunningApplication for every app on each call, and without a pool
/// they piled up at ~70 per tick (0.5 MB a minute).
struct TickPool(*mut std::ffi::c_void);

impl TickPool {
    fn push() -> Self {
        // SAFETY: paired with the pop in Drop, on the same thread, in LIFO order.
        Self(unsafe { objc2::ffi::objc_autoreleasePoolPush() })
    }
}

impl Drop for TickPool {
    fn drop(&mut self) {
        // SAFETY: the token comes from the matching push on this thread.
        unsafe { objc2::ffi::objc_autoreleasePoolPop(self.0) };
    }
}

fn run(app: AppHandle, shared: Arc<Shared>) {
    let mut procs = ProcessSampler::new();
    let mut system = SystemSampler::new();
    let mut sensors = Sensors::new().ok();
    let mut net = vigil_netstat::NetMonitor::new().ok();
    let net_backend = net.as_ref().map(|n| format!("{:?}", n.backend())).unwrap_or_else(|| "none".into());
    let mut engine = AlertEngine::new(shared.settings.lock().map(|s| s.alerts.clone()).unwrap_or_default());
    if let Ok(store) = shared.store.lock() {
        let since = vigil_core::time::now_unix() - engine.config().cooldown_seconds;
        for a in store.alerts(since, 200).unwrap_or_default() {
            engine.remember(&a.kind, a.name.as_deref(), a.at);
        }
    }
    let self_pid = std::process::id() as i32;

    let mut last_system_record = 0.0f64;
    let mut last_proc_record = 0.0f64;
    let mut last_slow_refresh = 0.0f64;
    let mut last_prune = 0.0f64;
    let mut power12h: HashMap<String, f64> = HashMap::new();
    let mut recent_apps: Vec<String> = Vec::new();
    let mut first = true;
    let mut helper_outdated = false;

    loop {
        let started = Instant::now();
        let settings = shared.settings.lock().map(|s| s.clone()).unwrap_or_default();
        if engine.config() != &settings.alerts {
            engine.set_config(settings.alerts.clone());
        }
        let pool = TickPool::push();

        // Gather.
        let mut extra = Extra::default();
        let helper_usage = shared.with_helper(|h| h.usage_all());
        let helper_connected = matches!(helper_usage, Some(Ok(_)));
        if let Some(Ok(list)) = helper_usage {
            extra.usage = list.into_iter().map(|u| (u.pid, u)).collect();
        }
        if let Some(n) = net.as_mut() {
            extra.net = n
                .sample()
                .into_iter()
                .map(|(pid, c)| (pid, NetUsage { rx_bytes: c.rx_bytes, tx_bytes: c.tx_bytes, rx_packets: c.rx_packets, tx_packets: c.tx_packets }))
                .collect();
        }
        let mut sensor = sensors.as_mut().map(|s| s.sample()).unwrap_or_default();
        extra.gpu_ns = std::mem::take(&mut sensor.gpu_time_by_pid).into_iter().collect();
        let rows = procs.sample_with(&extra);
        let mut snap = system.sample();
        snap.energy_impact_total = rows.iter().filter_map(|r| r.energy_impact).sum();
        snap.processes = rows.len() as u32;
        snap.threads = rows.iter().filter_map(|r| r.threads).sum();
        let windowed: HashSet<i32> = crate::mac::windowed_pids();
        let at = now();

        // Slow refreshes (12 h power, recent apps).
        // Checked once a minute, and every update while an update is due so the
        // notice clears as soon as the new helper answers.
        if helper_outdated || at - last_slow_refresh > 60.0 {
            helper_outdated = helper_connected
                && shared.with_helper(|h| h.hello()).and_then(Result::ok).is_some_and(|h| h.version != vigil_helper::VERSION);
        }
        if at - last_slow_refresh > 60.0 {
            if let Ok(store) = shared.store.lock() {
                power12h = store.average_energy(at, 12.0).map(|v| v.into_iter().collect()).unwrap_or_default();
                recent_apps = store.names_since(at - 12.0 * 3600.0).unwrap_or_default();
            }
            last_slow_refresh = at;
        }

        let fan_pct = sensor
            .fans
            .iter()
            .filter(|f| f.max_rpm > f.min_rpm)
            .map(|f| 100.0 * (f.rpm - f.min_rpm).max(0.0) / (f.max_rpm - f.min_rpm))
            .fold(None, |a: Option<f64>, v| Some(a.map_or(v, |a| a.max(v))));

        // History (skip the first sample, it has no rates yet).
        if !first {
            if at - last_system_record >= settings.update_interval_s.max(5.0) - 0.05 {
                let point = SystemPoint {
                    at,
                    cpu: snap.cpu_user + snap.cpu_system,
                    mem_used: snap.mem_used,
                    mem_total: snap.mem_total,
                    swap_used: snap.swap_used,
                    pressure_level: snap.pressure_level,
                    pressure_pct: snap.pressure_pct,
                    disk_read_rate: snap.disk_read_rate,
                    disk_write_rate: snap.disk_write_rate,
                    net_rx_rate: snap.net_rx_rate,
                    net_tx_rate: snap.net_tx_rate,
                    energy_total: snap.energy_impact_total,
                    cpu_power_w: sensor.cpu_power_w,
                    gpu_power_w: sensor.gpu_power_w,
                    gpu_pct: sensor.gpu_active_pct,
                    cpu_temp_c: sensor.cpu_temp_c,
                    gpu_temp_c: sensor.gpu_temp_c,
                    fan_pct,
                    battery_pct: snap.battery.as_ref().map(|b| b.percent),
                    on_battery: snap.battery.as_ref().is_some_and(|b| b.on_battery),
                };
                if let Ok(store) = shared.store.lock() {
                    if let Err(e) = store.record_system(&point) {
                        log::warn!("record system: {e}");
                    }
                }
                last_system_record = at;
            }
            if at - last_proc_record >= 10.0 {
                let interval = if last_proc_record == 0.0 { 10.0 } else { at - last_proc_record };
                let points: Vec<ProcPoint> = rows
                    .iter()
                    .filter(|r| r.full)
                    .map(|r| ProcPoint {
                        at,
                        pid: r.pid,
                        name: r.name.clone(),
                        path: r.path.clone(),
                        cpu: r.cpu_pct.unwrap_or(0.0),
                        memory: r.memory.unwrap_or(0),
                        energy: r.energy_impact.unwrap_or(0.0),
                        disk_rate: r.disk_read_rate.unwrap_or(0.0) + r.disk_write_rate.unwrap_or(0.0),
                        net_rate: r.net_rx_rate.unwrap_or(0.0) + r.net_tx_rate.unwrap_or(0.0),
                        gpu: r.gpu_pct.unwrap_or(0.0),
                    })
                    .collect();
                let keys: [&dyn Fn(&ProcPoint) -> f64; 6] = [
                    &|p| p.cpu,
                    &|p| p.memory as f64,
                    &|p| p.energy,
                    &|p| p.disk_rate,
                    &|p| p.net_rate,
                    &|p| p.gpu,
                ];
                let keep = select_for_history(&points, 12, &keys);
                if let Ok(mut store) = shared.store.lock() {
                    if let Err(e) = store.record_processes(&keep, interval) {
                        log::warn!("record processes: {e}");
                    }
                }
                last_proc_record = at;
            }
            if at - last_prune > 3600.0 {
                if let Ok(store) = shared.store.lock() {
                    let _ = store.prune(at, settings.history_days);
                }
                last_prune = at;
            }

            // Alerts.
            let fired = engine.evaluate(&LiveInput {
                at,
                rows: &rows,
                system: &snap,
                cpu_temp_c: sensor.cpu_temp_c,
                fan_pct,
                self_pid,
            });
            for alert in fired {
                let record = AlertRecord {
                    id: 0,
                    at: alert.at,
                    kind: alert.kind.as_str().into(),
                    pid: alert.pid,
                    name: alert.name.clone(),
                    path: alert.path.clone(),
                    title: alert.title.clone(),
                    body: alert.body.clone(),
                    fixes: alert.fixes.iter().map(|f| f.as_str().to_string()).collect(),
                    resolved_at: None,
                    resolution: None,
                };
                let id = shared.store.lock().ok().and_then(|s| s.insert_alert(&record).ok()).unwrap_or(0);
                if let Ok(mut n) = shared.unread_alerts.lock() {
                    *n += 1;
                }
                let record = AlertRecord { id, ..record };
                if settings.notifications {
                    crate::notify::post(&app, &record);
                }
                let _ = app.emit("alert", &record);
            }
        }
        first = false;

        let tick = Tick {
            at,
            cpu_user: snap.cpu_user,
            cpu_system: snap.cpu_system,
            pressure_pct: snap.pressure_pct,
            pressure_level: snap.pressure_level,
            energy: snap.energy_impact_total,
            disk_read: snap.disk_read_rate,
            disk_write: snap.disk_write_rate,
            disk_read_ops: snap.disk_read_ops_rate,
            disk_write_ops: snap.disk_write_ops_rate,
            net_rx: snap.net_rx_rate,
            net_tx: snap.net_tx_rate,
            net_rx_packets: snap.net_rx_packets_rate,
            net_tx_packets: snap.net_tx_packets_rate,
            gpu: sensor.gpu_active_pct,
            cpu_power: sensor.cpu_power_w,
            gpu_power: sensor.gpu_power_w,
            cpu_temp: sensor.cpu_temp_c,
        };
        if let Ok(mut t) = shared.ticks.lock() {
            if t.len() >= TICKS_KEPT {
                t.pop_front();
            }
            t.push_back(tick.clone());
        }

        let hidden = rows.iter().filter(|r| !r.full).count();
        let unread = shared.unread_alerts.lock().map(|n| *n).unwrap_or(0);
        let live = Arc::new(Live {
            at,
            system: snap,
            sensors: sensor,
            rows,
            windowed: windowed.into_iter().collect(),
            power12h: power12h.clone(),
            recent_apps: recent_apps.clone(),
            helper_connected,
            helper_outdated,
            net_backend: net_backend.clone(),
            hidden,
            unread_alerts: unread,
            my_uid: vigil_core::users::current_uid(),
            my_pid: self_pid,
        });
        if let Ok(mut l) = shared.latest.lock() {
            *l = Some(live.clone());
        }
        // Every window gets the small tick. The full update (every process row,
        // ~400 KB of JSON evaluated as script) goes only to windows that are on
        // screen and show it, so a hidden window, the inspector and the settings
        // window cost nothing.
        let _ = app.emit("tick", &tick);
        let watchers: Vec<String> = shared.live_watchers.lock().map(|w| w.iter().cloned().collect()).unwrap_or_default();
        for label in watchers {
            let _ = app.emit_to(label.as_str(), "live", &*live);
        }
        crate::tray::update(&app, &shared, &live);
        drop(pool);

        let wait = Duration::from_secs_f64(settings.update_interval_s).saturating_sub(started.elapsed());
        std::thread::sleep(wait.max(Duration::from_millis(200)));
    }
}

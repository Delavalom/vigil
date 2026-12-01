//! The SQLite store. One row per system sample, plus the busiest processes
//! of each sample, plus the alert log.

use std::path::Path;

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// One whole-machine sample.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemPoint {
    pub at: f64,
    /// User + system CPU, 0-100 of the whole machine.
    pub cpu: f64,
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub pressure_level: u32,
    pub pressure_pct: f64,
    pub disk_read_rate: f64,
    pub disk_write_rate: f64,
    pub net_rx_rate: f64,
    pub net_tx_rate: f64,
    pub energy_total: f64,
    pub cpu_power_w: Option<f64>,
    pub gpu_power_w: Option<f64>,
    pub gpu_pct: Option<f64>,
    pub cpu_temp_c: Option<f64>,
    pub gpu_temp_c: Option<f64>,
    pub fan_pct: Option<f64>,
    pub battery_pct: Option<f64>,
    pub on_battery: bool,
}

/// One process at one moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcPoint {
    pub at: f64,
    pub pid: i32,
    pub name: String,
    pub path: Option<String>,
    pub cpu: f64,
    pub memory: u64,
    pub energy: f64,
    pub disk_rate: f64,
    pub net_rate: f64,
    pub gpu: f64,
}

/// A process summarised over a time range.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcAggregate {
    pub name: String,
    pub path: Option<String>,
    pub samples: u32,
    pub avg_cpu: f64,
    pub max_cpu: f64,
    pub avg_energy: f64,
    /// Sum of energy impact x seconds; used to rank "who used the most energy".
    pub energy_score: f64,
    pub max_memory: u64,
    pub first_memory: u64,
    pub last_memory: u64,
    pub first_at: f64,
    pub last_at: f64,
}

/// An alert as stored in the log.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertRecord {
    pub id: i64,
    pub at: f64,
    pub kind: String,
    pub pid: Option<i32>,
    pub name: Option<String>,
    pub path: Option<String>,
    pub title: String,
    pub body: String,
    pub fixes: Vec<String>,
    pub resolved_at: Option<f64>,
    pub resolution: Option<String>,
}

pub struct Store {
    conn: Connection,
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
CREATE TABLE IF NOT EXISTS system (
    at REAL PRIMARY KEY,
    cpu REAL, mem_used INTEGER, mem_total INTEGER, swap_used INTEGER,
    pressure_level INTEGER, pressure_pct REAL,
    disk_read_rate REAL, disk_write_rate REAL, net_rx_rate REAL, net_tx_rate REAL,
    energy_total REAL, cpu_power_w REAL, gpu_power_w REAL, gpu_pct REAL,
    cpu_temp_c REAL, gpu_temp_c REAL, fan_pct REAL, battery_pct REAL, on_battery INTEGER
);
CREATE TABLE IF NOT EXISTS proc (
    at REAL, pid INTEGER, name TEXT, path TEXT,
    cpu REAL, memory INTEGER, energy REAL, disk_rate REAL, net_rate REAL, gpu REAL,
    interval_s REAL
);
CREATE INDEX IF NOT EXISTS proc_at ON proc(at);
CREATE INDEX IF NOT EXISTS proc_name_at ON proc(name, at);
CREATE TABLE IF NOT EXISTS alerts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at REAL, kind TEXT, pid INTEGER, name TEXT, path TEXT,
    title TEXT, body TEXT, fixes TEXT,
    resolved_at REAL, resolution TEXT
);
CREATE INDEX IF NOT EXISTS alerts_at ON alerts(at);
"#;

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn record_system(&self, p: &SystemPoint) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO system VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
            params![
                p.at, p.cpu, p.mem_used as i64, p.mem_total as i64, p.swap_used as i64,
                p.pressure_level, p.pressure_pct, p.disk_read_rate, p.disk_write_rate,
                p.net_rx_rate, p.net_tx_rate, p.energy_total, p.cpu_power_w, p.gpu_power_w,
                p.gpu_pct, p.cpu_temp_c, p.gpu_temp_c, p.fan_pct, p.battery_pct, p.on_battery as i32
            ],
        )?;
        Ok(())
    }

    /// Stores the processes of one sample. `interval_s` is how long this
    /// sample stands for (used to turn energy impact into an energy score).
    pub fn record_processes(&mut self, points: &[ProcPoint], interval_s: f64) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare_cached("INSERT INTO proc VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)")?;
            for p in points {
                st.execute(params![
                    p.at, p.pid, p.name, p.path, p.cpu, p.memory as i64, p.energy, p.disk_rate, p.net_rate, p.gpu, interval_s
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// System samples in `[from, to]`, averaged into at most `max_points` buckets.
    pub fn system_series(&self, from: f64, to: f64, max_points: usize) -> Result<Vec<SystemPoint>> {
        let bucket = ((to - from) / max_points.max(1) as f64).max(1.0);
        let mut st = self.conn.prepare_cached(
            "SELECT MIN(at), AVG(cpu), AVG(mem_used), MAX(mem_total), AVG(swap_used), MAX(pressure_level), AVG(pressure_pct),
                    AVG(disk_read_rate), AVG(disk_write_rate), AVG(net_rx_rate), AVG(net_tx_rate), AVG(energy_total),
                    AVG(cpu_power_w), AVG(gpu_power_w), AVG(gpu_pct), AVG(cpu_temp_c), AVG(gpu_temp_c), AVG(fan_pct),
                    AVG(battery_pct), MAX(on_battery)
             FROM system WHERE at BETWEEN ?1 AND ?2
             GROUP BY MIN(CAST((at - ?1) / ?3 AS INTEGER), ?4 - 1) ORDER BY 1",
        )?;
        let rows = st.query_map(params![from, to, bucket, max_points.max(1) as i64], |r| {
            Ok(SystemPoint {
                at: r.get(0)?,
                cpu: r.get(1)?,
                mem_used: r.get::<_, f64>(2)? as u64,
                mem_total: r.get::<_, i64>(3)? as u64,
                swap_used: r.get::<_, f64>(4)? as u64,
                pressure_level: r.get(5)?,
                pressure_pct: r.get(6)?,
                disk_read_rate: r.get(7)?,
                disk_write_rate: r.get(8)?,
                net_rx_rate: r.get(9)?,
                net_tx_rate: r.get(10)?,
                energy_total: r.get(11)?,
                cpu_power_w: r.get(12)?,
                gpu_power_w: r.get(13)?,
                gpu_pct: r.get(14)?,
                cpu_temp_c: r.get(15)?,
                gpu_temp_c: r.get(16)?,
                fan_pct: r.get(17)?,
                battery_pct: r.get(18)?,
                on_battery: r.get::<_, i32>(19)? != 0,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Processes summarised by name over `[from, to]`, busiest first by `order`
    /// ("energy", "cpu" or "memory").
    pub fn top_processes(&self, from: f64, to: f64, order: &str, limit: usize) -> Result<Vec<ProcAggregate>> {
        let order_by = match order {
            "cpu" => "avg_cpu",
            "memory" => "max_memory",
            _ => "energy_score",
        };
        let sql = format!(
            "SELECT name, MAX(path), COUNT(*), AVG(cpu), MAX(cpu), AVG(energy), SUM(energy * interval_s) AS energy_score,
                    MAX(memory) AS max_memory, MIN(at), MAX(at),
                    SUM(cpu) / ((?2 - ?1) / 1.0) AS avg_cpu
             FROM proc WHERE at BETWEEN ?1 AND ?2
             GROUP BY name ORDER BY {order_by} DESC LIMIT ?3"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st
            .query_map(params![from, to, limit as i64], |r| {
                Ok(ProcAggregate {
                    name: r.get(0)?,
                    path: r.get(1)?,
                    samples: r.get(2)?,
                    avg_cpu: r.get(3)?,
                    max_cpu: r.get(4)?,
                    avg_energy: r.get(5)?,
                    energy_score: r.get(6)?,
                    max_memory: r.get::<_, i64>(7)? as u64,
                    first_at: r.get(8)?,
                    last_at: r.get(9)?,
                    ..Default::default()
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for mut a in rows {
            a.first_memory = self.memory_at_edge(&a.name, from, to, "ASC")?.unwrap_or(0);
            a.last_memory = self.memory_at_edge(&a.name, from, to, "DESC")?.unwrap_or(0);
            out.push(a);
        }
        Ok(out)
    }

    fn memory_at_edge(&self, name: &str, from: f64, to: f64, dir: &str) -> Result<Option<u64>> {
        let sql = format!("SELECT memory FROM proc WHERE name = ?1 AND at BETWEEN ?2 AND ?3 ORDER BY at {dir} LIMIT 1");
        Ok(self
            .conn
            .query_row(&sql, params![name, from, to], |r| r.get::<_, i64>(0))
            .optional()?
            .map(|v| v as u64))
    }

    /// The processes recorded closest to `at` (within `window` seconds), busiest first.
    pub fn processes_at(&self, at: f64, window: f64, limit: usize) -> Result<Vec<ProcPoint>> {
        let nearest: Option<f64> = self
            .conn
            .query_row(
                "SELECT at FROM proc WHERE at BETWEEN ?1 AND ?2 ORDER BY ABS(at - ?3) LIMIT 1",
                params![at - window, at + window, at],
                |r| r.get(0),
            )
            .optional()?;
        let Some(t) = nearest else { return Ok(Vec::new()) };
        let mut st = self.conn.prepare_cached(
            "SELECT at, pid, name, path, cpu, memory, energy, disk_rate, net_rate, gpu FROM proc WHERE at = ?1 ORDER BY energy DESC, cpu DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![t, limit as i64], row_to_proc)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Memory of one process over time (for the leak check and the inspector).
    pub fn process_series(&self, name: &str, from: f64, to: f64) -> Result<Vec<ProcPoint>> {
        let mut st = self.conn.prepare_cached(
            "SELECT at, pid, name, path, cpu, memory, energy, disk_rate, net_rate, gpu FROM proc WHERE name = ?1 AND at BETWEEN ?2 AND ?3 ORDER BY at",
        )?;
        let rows = st.query_map(params![name, from, to], row_to_proc)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Average energy impact per process name over the last `hours` (Activity Monitor's "12 hr Power").
    pub fn average_energy(&self, now: f64, hours: f64) -> Result<Vec<(String, f64)>> {
        let from = now - hours * 3600.0;
        let span = hours * 3600.0;
        let mut st = self.conn.prepare_cached(
            "SELECT name, SUM(energy * interval_s) / ?3 FROM proc WHERE at >= ?1 AND at <= ?2 GROUP BY name",
        )?;
        let rows = st.query_map(params![from, now, span], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Distinct app names seen in the last `hours`.
    pub fn names_since(&self, since: f64) -> Result<Vec<String>> {
        let mut st = self.conn.prepare_cached("SELECT DISTINCT name FROM proc WHERE at >= ?1")?;
        let rows = st.query_map(params![since], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn oldest_sample(&self) -> Result<Option<f64>> {
        Ok(self.conn.query_row("SELECT MIN(at) FROM system", [], |r| r.get(0))?)
    }

    pub fn insert_alert(&self, a: &AlertRecord) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO alerts (at, kind, pid, name, path, title, body, fixes) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![a.at, a.kind, a.pid, a.name, a.path, a.title, a.body, serde_json::to_string(&a.fixes)?],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn resolve_alert(&self, id: i64, at: f64, resolution: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE alerts SET resolved_at = ?2, resolution = ?3 WHERE id = ?1",
            params![id, at, resolution],
        )?;
        Ok(())
    }

    pub fn alerts(&self, since: f64, limit: usize) -> Result<Vec<AlertRecord>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, at, kind, pid, name, path, title, body, fixes, resolved_at, resolution FROM alerts WHERE at >= ?1 ORDER BY at DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![since, limit as i64], |r| {
            let fixes: String = r.get(8)?;
            Ok(AlertRecord {
                id: r.get(0)?,
                at: r.get(1)?,
                kind: r.get(2)?,
                pid: r.get(3)?,
                name: r.get(4)?,
                path: r.get(5)?,
                title: r.get(6)?,
                body: r.get(7)?,
                fixes: serde_json::from_str(&fixes).unwrap_or_default(),
                resolved_at: r.get(9)?,
                resolution: r.get(10)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Keeps `keep_days` of history. Older than one day, process rows are thinned
    /// to one sample per minute so a week stays small.
    pub fn prune(&self, now: f64, keep_days: f64) -> Result<()> {
        let cutoff = now - keep_days * 86400.0;
        self.conn.execute("DELETE FROM system WHERE at < ?1", params![cutoff])?;
        self.conn.execute("DELETE FROM proc WHERE at < ?1", params![cutoff])?;
        self.conn.execute("DELETE FROM alerts WHERE at < ?1", params![cutoff])?;
        let day_ago = now - 86400.0;
        // Keep the first sample of each minute; scale its interval so energy sums stay right.
        self.conn.execute(
            "DELETE FROM proc WHERE at < ?1 AND interval_s < 60 AND at NOT IN (
                SELECT MIN(at) FROM proc WHERE at < ?1 AND interval_s < 60 GROUP BY CAST(at / 60 AS INTEGER))",
            params![day_ago],
        )?;
        self.conn.execute("UPDATE proc SET interval_s = 60 WHERE at < ?1 AND interval_s < 60", params![day_ago])?;
        self.conn.execute(
            "DELETE FROM system WHERE at < ?1 AND at NOT IN (
                SELECT MIN(at) FROM system WHERE at < ?1 GROUP BY CAST(at / 30 AS INTEGER))",
            params![day_ago],
        )?;
        Ok(())
    }
}

fn row_to_proc(r: &rusqlite::Row) -> rusqlite::Result<ProcPoint> {
    Ok(ProcPoint {
        at: r.get(0)?,
        pid: r.get(1)?,
        name: r.get(2)?,
        path: r.get(3)?,
        cpu: r.get(4)?,
        memory: r.get::<_, i64>(5)? as u64,
        energy: r.get(6)?,
        disk_rate: r.get(7)?,
        net_rate: r.get(8)?,
        gpu: r.get(9)?,
    })
}

/// Picks the processes worth keeping from one sample: the union of the top
/// `n` by CPU, memory, energy, disk and network.
pub fn select_for_history<T: Clone>(rows: &[T], n: usize, keys: &[&dyn Fn(&T) -> f64]) -> Vec<T>
where
    T: HasPid,
{
    let mut keep = std::collections::BTreeSet::new();
    for key in keys {
        let mut idx: Vec<usize> = (0..rows.len()).filter(|&i| key(&rows[i]) > 0.0).collect();
        idx.sort_by(|&a, &b| key(&rows[b]).total_cmp(&key(&rows[a])));
        keep.extend(idx.into_iter().take(n));
    }
    keep.into_iter().map(|i| rows[i].clone()).collect()
}

pub trait HasPid {
    fn pid(&self) -> i32;
}

impl HasPid for ProcPoint {
    fn pid(&self) -> i32 {
        self.pid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys(at: f64, cpu: f64) -> SystemPoint {
        SystemPoint { at, cpu, mem_total: 16 << 30, mem_used: 8 << 30, pressure_level: 1, ..Default::default() }
    }

    fn pp(at: f64, name: &str, cpu: f64, mem: u64, energy: f64) -> ProcPoint {
        ProcPoint { at, pid: 10, name: name.into(), cpu, memory: mem, energy, ..Default::default() }
    }

    #[test]
    fn series_buckets_average() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..100 {
            s.record_system(&sys(1000.0 + i as f64, if i < 50 { 10.0 } else { 30.0 })).unwrap();
        }
        let series = s.system_series(1000.0, 1099.0, 2).unwrap();
        assert_eq!(series.len(), 2);
        assert!((series[0].cpu - 10.0).abs() < 1e-9);
        assert!((series[1].cpu - 30.0).abs() < 1.0);
    }

    #[test]
    fn top_processes_rank_by_energy() {
        let mut s = Store::open_in_memory().unwrap();
        for i in 0..10 {
            let at = 1000.0 + i as f64 * 5.0;
            s.record_processes(&[pp(at, "Chrome", 50.0, 1 << 30, 60.0), pp(at, "Mail", 5.0, 100 << 20, 3.0)], 5.0).unwrap();
        }
        let top = s.top_processes(900.0, 2000.0, "energy", 5).unwrap();
        assert_eq!(top[0].name, "Chrome");
        assert!((top[0].energy_score - 60.0 * 5.0 * 10.0).abs() < 1e-6);
        assert_eq!(top[1].name, "Mail");
        let avg = s.average_energy(1050.0, 12.0).unwrap();
        assert!(avg.iter().any(|(n, _)| n == "Chrome"));
    }

    #[test]
    fn moment_lookup_and_alerts() {
        let mut s = Store::open_in_memory().unwrap();
        s.record_processes(&[pp(1000.0, "A", 1.0, 1, 1.0), pp(1000.0, "B", 9.0, 1, 9.0)], 5.0).unwrap();
        s.record_processes(&[pp(2000.0, "C", 1.0, 1, 1.0)], 5.0).unwrap();
        let m = s.processes_at(1003.0, 30.0, 10).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].name, "B");
        assert!(s.processes_at(1500.0, 30.0, 10).unwrap().is_empty());

        let id = s
            .insert_alert(&AlertRecord { at: 5.0, kind: "cpu".into(), title: "t".into(), body: "b".into(), fixes: vec!["quit".into()], ..Default::default() })
            .unwrap();
        s.resolve_alert(id, 6.0, "quit").unwrap();
        let a = s.alerts(0.0, 10).unwrap();
        assert_eq!(a[0].fixes, vec!["quit".to_string()]);
        assert_eq!(a[0].resolution.as_deref(), Some("quit"));
    }

    #[test]
    fn prune_thins_old_rows_and_keeps_energy_sum() {
        let mut s = Store::open_in_memory().unwrap();
        let now = 10.0 * 86400.0;
        let old = now - 2.0 * 86400.0;
        for i in 0..12 {
            s.record_processes(&[pp(old + i as f64 * 5.0, "X", 10.0, 1, 10.0)], 5.0).unwrap();
            s.record_system(&sys(old + i as f64 * 5.0, 5.0)).unwrap();
        }
        s.record_processes(&[pp(now - 10.0, "X", 10.0, 1, 10.0)], 5.0).unwrap();
        s.prune(now, 7.0).unwrap();
        let rows = s.process_series("X", 0.0, now).unwrap();
        assert_eq!(rows.len(), 2, "one per minute for old data + the recent one");
        let top = s.top_processes(0.0, now, "energy", 1).unwrap();
        assert!((top[0].energy_score - (10.0 * 60.0 + 10.0 * 5.0)).abs() < 1e-6);
        s.prune(now + 30.0 * 86400.0, 7.0).unwrap();
        assert!(s.process_series("X", 0.0, now * 10.0).unwrap().is_empty());
    }

    #[test]
    fn select_keeps_union_of_tops() {
        let rows: Vec<ProcPoint> = (0..20).map(|i| ProcPoint { pid: i, cpu: i as f64, memory: (20 - i) as u64, ..Default::default() }).collect();
        let cpu = |p: &ProcPoint| p.cpu;
        let mem = |p: &ProcPoint| p.memory as f64;
        let keep = select_for_history(&rows, 3, &[&cpu, &mem]);
        let pids: Vec<i32> = keep.iter().map(|p| p.pid).collect();
        assert_eq!(pids, vec![0, 1, 2, 17, 18, 19]);
    }
}

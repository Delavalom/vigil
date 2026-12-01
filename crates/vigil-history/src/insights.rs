//! Plain-language answers about a stretch of history:
//! "What made my Mac hot at 3 pm?", "Which app used my battery?".

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::store::{Store, SystemPoint};
use crate::text;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Insight {
    /// energy | hot | busy | memory | leak | fans | battery | swap | quiet
    pub kind: String,
    /// info | warning | critical
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub from: f64,
    pub to: f64,
    /// The app the insight is about, if any (name as shown in the table).
    pub name: Option<String>,
    pub path: Option<String>,
}

pub struct Thresholds {
    pub hot_c: f64,
    pub busy_cpu: f64,
    pub fan_pct: f64,
    pub leak_min_growth: u64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self { hot_c: 85.0, busy_cpu: 80.0, fan_pct: 70.0, leak_min_growth: 500_000_000 }
    }
}

/// Contiguous stretches where `pred` holds, joining gaps shorter than `gap` seconds.
pub fn episodes(points: &[SystemPoint], gap: f64, pred: impl Fn(&SystemPoint) -> bool) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, p) in points.iter().enumerate() {
        if !pred(p) {
            continue;
        }
        match out.last_mut() {
            Some((_, end)) if p.at - points[*end].at <= gap => *end = i,
            _ => out.push((i, i)),
        }
    }
    out
}

fn span(points: &[SystemPoint], (a, b): (usize, usize)) -> f64 {
    // A single sample still stands for its own interval; assume 5 s.
    (points[b].at - points[a].at).max(5.0)
}

/// Builds the insights for `[from, to]`. `now` is used for clock wording.
pub fn insights(store: &Store, from: f64, to: f64, now: f64, th: &Thresholds) -> Result<Vec<Insight>> {
    let points = store.system_series(from, to, 5000)?;
    let mut out = Vec::new();
    if points.is_empty() {
        return Ok(out);
    }

    // Who used the most energy.
    let top = store.top_processes(from, to, "energy", 50)?;
    let total: f64 = top.iter().map(|a| a.energy_score).sum();
    if let Some(lead) = top.first().filter(|a| a.energy_score > 0.0 && total > 0.0) {
        let share = 100.0 * lead.energy_score / total;
        let second = top.get(1).map(|b| format!(" Next was {} ({}).", b.name, text::percent(100.0 * b.energy_score / total))).unwrap_or_default();
        out.push(Insight {
            kind: "energy".into(),
            severity: "info".into(),
            title: format!("{} used the most energy", lead.name),
            detail: format!("About {} of all app energy in this period.{second}", text::percent(share)),
            from,
            to,
            name: Some(lead.name.clone()),
            path: lead.path.clone(),
        });
    }

    let busiest_at = |at: f64| -> Result<Option<(String, Option<String>, f64, u64)>> {
        let rows = store.processes_at(at, 120.0, 20)?;
        Ok(rows
            .into_iter()
            .max_by(|a, b| a.cpu.total_cmp(&b.cpu))
            .map(|p| (p.name, p.path, p.cpu, p.memory)))
    };
    let biggest_at = |at: f64| -> Result<Option<(String, Option<String>, u64)>> {
        let rows = store.processes_at(at, 120.0, 40)?;
        Ok(rows.into_iter().max_by_key(|p| p.memory).map(|p| (p.name, p.path, p.memory)))
    };

    // Hot stretches.
    for ep in episodes(&points, 90.0, |p| p.cpu_temp_c.is_some_and(|t| t >= th.hot_c)) {
        let dur = span(&points, ep);
        if dur < 120.0 {
            continue;
        }
        let slice = &points[ep.0..=ep.1];
        let peak = slice.iter().max_by(|a, b| a.cpu_temp_c.unwrap_or(0.0).total_cmp(&b.cpu_temp_c.unwrap_or(0.0))).unwrap();
        let who = busiest_at(peak.at)?;
        let cause = who
            .as_ref()
            .map(|(n, _, cpu, _)| format!(" The busiest app then was {n} at {} CPU.", text::percent(*cpu)))
            .unwrap_or_default();
        out.push(Insight {
            kind: "hot".into(),
            severity: if peak.cpu_temp_c.unwrap_or(0.0) >= th.hot_c + 10.0 { "critical" } else { "warning" }.into(),
            title: format!("Your Mac ran hot around {}", text::clock(peak.at, now)),
            detail: format!(
                "It stayed above {:.0}°C for {} and peaked at {:.0}°C.{cause}",
                th.hot_c,
                text::duration(dur),
                peak.cpu_temp_c.unwrap_or(0.0)
            ),
            from: slice[0].at,
            to: slice[slice.len() - 1].at,
            name: who.as_ref().map(|w| w.0.clone()),
            path: who.and_then(|w| w.1),
        });
    }

    // Busy stretches.
    for ep in episodes(&points, 60.0, |p| p.cpu >= th.busy_cpu) {
        let dur = span(&points, ep);
        if dur < 300.0 {
            continue;
        }
        let slice = &points[ep.0..=ep.1];
        let mid = slice[slice.len() / 2].at;
        let who = busiest_at(mid)?;
        let cause = who.as_ref().map(|(n, _, cpu, _)| format!(" {n} was using {} CPU.", text::percent(*cpu))).unwrap_or_default();
        out.push(Insight {
            kind: "busy".into(),
            severity: "warning".into(),
            title: format!("Your Mac was very busy around {}", text::clock(slice[0].at, now)),
            detail: format!("The processor stayed above {} for {}.{cause}", text::percent(th.busy_cpu), text::duration(dur)),
            from: slice[0].at,
            to: slice[slice.len() - 1].at,
            name: who.as_ref().map(|w| w.0.clone()),
            path: who.and_then(|w| w.1),
        });
    }

    // Memory pressure.
    for ep in episodes(&points, 60.0, |p| p.pressure_level >= 2) {
        let dur = span(&points, ep);
        if dur < 60.0 {
            continue;
        }
        let slice = &points[ep.0..=ep.1];
        let critical = slice.iter().any(|p| p.pressure_level >= 4);
        let who = biggest_at(slice[slice.len() / 2].at)?;
        let cause = who.as_ref().map(|(n, _, m)| format!(" {n} was using {}.", text::bytes(*m))).unwrap_or_default();
        out.push(Insight {
            kind: "memory".into(),
            severity: if critical { "critical" } else { "warning" }.into(),
            title: format!("Memory ran short around {}", text::clock(slice[0].at, now)),
            detail: format!("For {} macOS had to squeeze memory, which slows apps down.{cause}", text::duration(dur)),
            from: slice[0].at,
            to: slice[slice.len() - 1].at,
            name: who.as_ref().map(|w| w.0.clone()),
            path: who.and_then(|w| w.1),
        });
    }

    // Fans.
    for ep in episodes(&points, 90.0, |p| p.fan_pct.is_some_and(|f| f >= th.fan_pct)) {
        let dur = span(&points, ep);
        if dur < 180.0 {
            continue;
        }
        let slice = &points[ep.0..=ep.1];
        let who = busiest_at(slice[slice.len() / 2].at)?;
        let cause = who.as_ref().map(|(n, ..)| format!(" {n} was the busiest app.")).unwrap_or_default();
        out.push(Insight {
            kind: "fans".into(),
            severity: "info".into(),
            title: format!("The fans ran loud around {}", text::clock(slice[0].at, now)),
            detail: format!("They stayed above {} speed for {}.{cause}", text::percent(th.fan_pct), text::duration(dur)),
            from: slice[0].at,
            to: slice[slice.len() - 1].at,
            name: who.as_ref().map(|w| w.0.clone()),
            path: who.and_then(|w| w.1),
        });
    }

    // Leaks: memory that only grows.
    for agg in store.top_processes(from, to, "memory", 15)? {
        let series = store.process_series(&agg.name, from, to)?;
        if series.len() < 6 {
            continue;
        }
        let first = series[0].memory;
        let last = series[series.len() - 1].memory;
        let dur = series[series.len() - 1].at - series[0].at;
        let mems: Vec<u64> = series.iter().map(|p| p.memory).collect();
        let steady = crate::rising_floor(&mems, th.leak_min_growth / 4);
        if last > first + th.leak_min_growth && last >= first * 2 && steady && dur >= 1800.0 {
            out.push(Insight {
                kind: "leak".into(),
                severity: if last > 4_000_000_000 { "critical" } else { "warning" }.into(),
                title: format!("{}'s memory keeps growing", agg.name),
                detail: format!(
                    "It went from {} to {} in {} and never went back down. That can mean a leak. Restarting it frees the memory.",
                    text::bytes(first),
                    text::bytes(last),
                    text::duration(dur)
                ),
                from: series[0].at,
                to: series[series.len() - 1].at,
                name: Some(agg.name.clone()),
                path: agg.path.clone(),
            });
        }
    }

    // Battery.
    let on_batt: Vec<&SystemPoint> = points.iter().filter(|p| p.on_battery && p.battery_pct.is_some()).collect();
    if on_batt.len() >= 2 {
        let a = on_batt[0];
        let b = on_batt[on_batt.len() - 1];
        let drop = a.battery_pct.unwrap_or(0.0) - b.battery_pct.unwrap_or(0.0);
        let hours = (b.at - a.at) / 3600.0;
        if drop >= 5.0 && hours > 0.1 {
            let lead = store.top_processes(a.at, b.at, "energy", 1)?.into_iter().next();
            let cause = lead.as_ref().map(|l| format!(" {} used the most energy while unplugged.", l.name)).unwrap_or_default();
            out.push(Insight {
                kind: "battery".into(),
                severity: if drop / hours > 25.0 { "warning" } else { "info" }.into(),
                title: format!("Battery went down {}", text::percent(drop)),
                detail: format!("That took {} on battery.{cause}", text::duration(b.at - a.at)),
                from: a.at,
                to: b.at,
                name: lead.as_ref().map(|l| l.name.clone()),
                path: lead.and_then(|l| l.path),
            });
        }
    }

    // Swap.
    if let Some(p) = points.iter().max_by_key(|p| p.swap_used) {
        if p.mem_total > 0 && p.swap_used * 4 >= p.mem_total {
            out.push(Insight {
                kind: "swap".into(),
                severity: "info".into(),
                title: "Your Mac moved memory to the disk".into(),
                detail: format!(
                    "Up to {} was stored on the disk because memory was full. Closing big apps you are not using helps.",
                    text::bytes(p.swap_used)
                ),
                from: p.at,
                to: p.at,
                name: None,
                path: None,
            });
        }
    }

    if !out.iter().any(|i| i.severity != "info") {
        out.push(Insight {
            kind: "quiet".into(),
            severity: "info".into(),
            title: "Nothing unusual".into(),
            detail: "Your Mac stayed cool, quick and had enough memory in this period.".into(),
            from,
            to,
            name: None,
            path: None,
        });
    }

    let rank = |s: &str| match s {
        "critical" => 0,
        "warning" => 1,
        _ => 2,
    };
    out.sort_by(|a, b| rank(&a.severity).cmp(&rank(&b.severity)).then(b.to.total_cmp(&a.to)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::ProcPoint;

    fn base(at: f64) -> SystemPoint {
        SystemPoint { at, cpu: 10.0, mem_total: 16_000_000_000, mem_used: 8_000_000_000, pressure_level: 1, cpu_temp_c: Some(50.0), ..Default::default() }
    }

    #[test]
    fn finds_hot_stretch_and_names_the_cause() {
        let mut s = Store::open_in_memory().unwrap();
        let t0 = 1_000_000.0;
        for i in 0..120 {
            let at = t0 + i as f64 * 5.0;
            let mut p = base(at);
            if (40..80).contains(&i) {
                p.cpu_temp_c = Some(96.0);
                p.cpu = 90.0;
            }
            s.record_system(&p).unwrap();
            let hot = (40..80).contains(&i);
            s.record_processes(
                &[ProcPoint { at, pid: 7, name: "mediaanalysisd".into(), cpu: if hot { 180.0 } else { 1.0 }, energy: if hot { 150.0 } else { 1.0 }, memory: 100, ..Default::default() }],
                5.0,
            )
            .unwrap();
        }
        let list = insights(&s, t0, t0 + 600.0, t0 + 600.0, &Thresholds::default()).unwrap();
        let hot = list.iter().find(|i| i.kind == "hot").expect("hot insight");
        assert!(hot.detail.contains("mediaanalysisd"), "{}", hot.detail);
        assert!(hot.detail.contains("3 minutes") || hot.detail.contains("4 minutes"), "{}", hot.detail);
        assert_eq!(hot.severity, "critical");
        assert!(list.iter().any(|i| i.kind == "energy" && i.title.starts_with("mediaanalysisd")));
        assert!(!list.iter().any(|i| i.kind == "quiet"));
    }

    #[test]
    fn detects_a_leak_and_ignores_a_sawtooth() {
        let mut s = Store::open_in_memory().unwrap();
        let t0 = 2_000_000.0;
        for i in 0..80 {
            let at = t0 + i as f64 * 60.0;
            s.record_system(&base(at)).unwrap();
            let leaky = 300_000_000 + i as u64 * 30_000_000;
            let saw = 1_000_000_000 + (i % 5) as u64 * 400_000_000;
            s.record_processes(
                &[
                    ProcPoint { at, pid: 1, name: "Leaky".into(), memory: leaky, cpu: 1.0, energy: 1.0, ..Default::default() },
                    ProcPoint { at, pid: 2, name: "Saw".into(), memory: saw, cpu: 1.0, energy: 1.0, ..Default::default() },
                ],
                60.0,
            )
            .unwrap();
        }
        let list = insights(&s, t0, t0 + 80.0 * 60.0, t0 + 80.0 * 60.0, &Thresholds::default()).unwrap();
        let leaks: Vec<_> = list.iter().filter(|i| i.kind == "leak").collect();
        assert_eq!(leaks.len(), 1, "{list:#?}");
        assert_eq!(leaks[0].name.as_deref(), Some("Leaky"));
        assert!(leaks[0].detail.contains("300 MB"));
    }

    #[test]
    fn quiet_period_says_so() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..10 {
            s.record_system(&base(100.0 + i as f64)).unwrap();
        }
        let list = insights(&s, 0.0, 200.0, 200.0, &Thresholds::default()).unwrap();
        assert_eq!(list.last().unwrap().kind, "quiet");
    }

    #[test]
    fn memory_pressure_names_biggest_app() {
        let mut s = Store::open_in_memory().unwrap();
        for i in 0..40 {
            let at = 5000.0 + i as f64 * 5.0;
            let mut p = base(at);
            if i >= 10 {
                p.pressure_level = 2;
            }
            s.record_system(&p).unwrap();
            s.record_processes(&[ProcPoint { at, pid: 3, name: "Google Chrome".into(), memory: 4_100_000_000, cpu: 5.0, energy: 5.0, ..Default::default() }], 5.0).unwrap();
        }
        let list = insights(&s, 5000.0, 5200.0, 5200.0, &Thresholds::default()).unwrap();
        let m = list.iter().find(|i| i.kind == "memory").unwrap();
        assert!(m.detail.contains("Google Chrome was using 4.1 GB"), "{}", m.detail);
    }
}

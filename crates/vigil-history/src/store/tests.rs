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

#[test]
fn a_repeated_alert_replaces_the_older_one() {
    let s = Store::open_in_memory().unwrap();
    let mk = |at: f64, name: Option<&str>| AlertRecord {
        id: 0,
        at,
        kind: "diskFull".into(),
        pid: None,
        name: name.map(Into::into),
        path: None,
        title: "t".into(),
        body: "b".into(),
        fixes: vec![],
        resolved_at: None,
        resolution: None,
    };
    let first = s.insert_alert(&mk(1.0, None)).unwrap();
    let other = s.insert_alert(&mk(1.5, Some("Other"))).unwrap();
    let second = s.insert_alert(&mk(2.0, None)).unwrap();
    let all = s.alerts(0.0, 10).unwrap();
    let get = |id| all.iter().find(|a| a.id == id).unwrap();
    assert_eq!(get(first).resolution.as_deref(), Some("repeated"));
    assert_eq!(get(second).resolution, None);
    assert_eq!(get(other).resolution, None, "a different app's alert stays");
}

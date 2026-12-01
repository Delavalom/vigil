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
fn a_real_pause_resets_the_cpu_timer() {
    // Busy for 95 s, idle for 30 s, repeat: never 2 minutes in a row.
    let mut e = AlertEngine::new(AlertConfig::default());
    let sys = SystemSnapshot::default();
    let mut fired = 0;
    for i in 0..60 {
        let cpu = if i % 25 >= 19 { 10.0 } else { 99.0 };
        fired += run(&mut e, 1000.0 + i as f64 * 5.0, &[row(10, "Bursty", cpu, 1)], &sys, None).len();
    }
    assert_eq!(fired, 0);
}

#[test]
fn a_short_dip_does_not_reset_the_cpu_timer() {
    // One 5 s sample at 80% (another app took the core) inside a 2-minute run.
    let mut e = AlertEngine::new(AlertConfig::default());
    let sys = SystemSnapshot::default();
    let mut fired = Vec::new();
    for i in 0..30 {
        let cpu = if i == 12 { 80.0 } else { 99.0 };
        fired.extend(run(&mut e, 1000.0 + i as f64 * 5.0, &[row(10, "Spinner", cpu, 1)], &sys, None));
    }
    assert_eq!(fired.len(), 1);
    assert!((fired[0].at - 1120.0).abs() < 1e-9);
}

#[test]
fn leak_fires_on_steady_growth_only() {
    let mut e = AlertEngine::new(AlertConfig::default());
    let sys = SystemSnapshot::default();
    let mut fired = Vec::new();
    for i in 0..200 {
        let at = 1000.0 + i as f64 * 5.0;
        let leak = row(3, "Leaky", 1.0, 200_000_000 + i as u64 * 8_000_000);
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
    assert!(
        !fired.iter().any(|a| a.name.as_deref() == Some("WindowServer")),
        "no per-app alert for WindowServer: there is nothing to press"
    );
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

#[test]
fn remembered_alerts_stay_cooled_after_restart() {
    let mut e = AlertEngine::new(AlertConfig::default());
    e.remember("diskFull", None, 1000.0);
    e.remember("runawayCpu", Some("Mail"), 1000.0);
    assert!(!e.cooled(AlertKind::DiskFull, "", 1500.0));
    assert!(!e.cooled(AlertKind::RunawayCpu, "Mail", 1500.0));
    assert!(e.cooled(AlertKind::RunawayCpu, "Safari", 1500.0));
    assert!(e.cooled(AlertKind::DiskFull, "", 1000.0 + 1801.0));
}

#[test]
fn nested_helpers_cannot_be_restarted() {
    let mut r = ProcessRow { pid: 900, name: "Google Chrome Helper (Renderer)".into(), ..Default::default() };
    r.path = Some("/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/1/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer)".into());
    assert_eq!(AlertEngine::fixes_for(&r), vec![Fix::Quit, Fix::ForceQuit]);
    r.path = Some("/Applications/Mail.app/Contents/MacOS/Mail".into());
    assert_eq!(AlertEngine::fixes_for(&r), vec![Fix::Quit, Fix::ForceQuit, Fix::Restart]);
}

#[test]
fn no_per_app_alerts_for_system_processes() {
    // kernel_task at full speed for ten minutes: nothing anyone can quit.
    let mut e = AlertEngine::new(AlertConfig::default());
    let sys = SystemSnapshot::default();
    let mut k = row(0, "kernel_task", 400.0, 1);
    k.path = None;
    let fired: usize = (0..120).map(|i| run(&mut e, 1000.0 + i as f64 * 5.0, &[k.clone()], &sys, None).len()).sum();
    assert_eq!(fired, 0);
}

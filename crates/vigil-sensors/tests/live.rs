//! Live tests against this Mac's real sensors (Apple silicon, no root).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use vigil_sensors::{Sensors, gpu_time_by_pid};

fn window_server_pid() -> i32 {
    let out = std::process::Command::new("pgrep")
        .arg("-x")
        .arg("WindowServer")
        .output()
        .expect("pgrep");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .and_then(|l| l.trim().parse().ok())
        .expect("WindowServer pid")
}

#[test]
fn sample_has_power_temps_and_gpu_time() {
    let mut s = Sensors::new().unwrap();
    let _ = s.sample();
    std::thread::sleep(Duration::from_millis(500));
    let x = s.sample();
    eprintln!("{x:#?}");

    let cpu = x.cpu_power_w.expect("cpu power");
    assert!(cpu > 0.0 && cpu < 60.0, "cpu power {cpu}");
    for w in [x.gpu_power_w, x.ane_power_w, x.dram_power_w]
        .into_iter()
        .flatten()
    {
        assert!((0.0..100.0).contains(&w), "power {w}");
    }
    let t = x.cpu_temp_c.expect("cpu temp");
    assert!(t > 20.0 && t < 110.0, "cpu temp {t}");
    if let Some(g) = x.gpu_temp_c {
        assert!(g > 15.0 && g < 110.0, "gpu temp {g}");
    }
    let pct = x.gpu_active_pct.expect("gpu active");
    assert!((0.0..=100.0).contains(&pct));
    assert!(!x.temps.is_empty());

    let ws = window_server_pid();
    assert!(!x.gpu_time_by_pid.is_empty());
    assert!(
        x.gpu_time_by_pid
            .iter()
            .any(|&(pid, ns)| pid == ws && ns > 0),
        "WindowServer {ws} missing"
    );
}

#[test]
fn free_gpu_time_by_pid_is_monotonic_for_window_server() {
    let ws = window_server_pid();
    let get = || {
        gpu_time_by_pid()
            .into_iter()
            .find(|p| p.0 == ws)
            .map(|p| p.1)
            .expect("ws")
    };
    let a = get();
    std::thread::sleep(Duration::from_millis(300));
    assert!(get() >= a);
}

#[test]
fn fans_are_consistent() {
    let mut s = Sensors::new().unwrap();
    let x = s.sample();
    eprintln!("fans: {:?}, system power: {:?}", x.fans, x.system_power_w);
    for f in &x.fans {
        assert!(f.max_rpm > f.min_rpm, "{f:?}");
        assert!(f.rpm >= 0.0 && f.rpm < 10_000.0, "{f:?}");
    }
}

#[test]
fn cpu_power_rises_under_load() {
    let mut s = Sensors::new().unwrap();
    let _ = s.sample();
    std::thread::sleep(Duration::from_millis(1000));
    let idle = s.sample().cpu_power_w.unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let n = std::thread::available_parallelism().map_or(8, |n| n.get());
    let workers: Vec<_> = (0..n)
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut x = 1u64;
                while !stop.load(Ordering::Relaxed) {
                    x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
                }
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(300)); // let clocks ramp
    let _ = s.sample();
    std::thread::sleep(Duration::from_millis(1000));
    let busy = s.sample().cpu_power_w.unwrap();
    stop.store(true, Ordering::Relaxed);
    workers.into_iter().for_each(|w| w.join().unwrap());

    eprintln!("cpu power: before {idle:.2} W, {n} threads spinning {busy:.2} W");
    assert!(busy > idle + 1.0, "idle {idle} busy {busy}");
}

#[test]
fn json_is_camel_case() {
    let mut s = Sensors::new().unwrap();
    let v = serde_json::to_value(s.sample()).unwrap();
    for k in [
        "cpuPowerW",
        "gpuActivePct",
        "cpuTempC",
        "gpuTimeByPid",
        "systemPowerW",
    ] {
        assert!(v.get(k).is_some(), "{k}");
    }
}

//! Prints one real `live` payload as JSON, for driving the UI in a browser
//! (`app/dev/mock.html`) without the Tauri shell.
use std::time::Duration;

use vigil_core::sampler::Extra;
use vigil_core::{ProcessSampler, SystemSampler};

fn main() {
    let mut sensors = vigil_sensors::Sensors::new().expect("sensors");
    let mut procs = ProcessSampler::new();
    let mut sys = SystemSampler::new();
    let mut net = vigil_netstat::NetMonitor::new().expect("netstat");
    let _ = procs.sample();
    let _ = sys.sample();
    let _ = net.sample();
    std::thread::sleep(Duration::from_secs(2));
    let s = sensors.sample();
    let mut extra = Extra::default();
    for (pid, c) in net.sample() {
        extra.net.insert(pid, vigil_core::sampler::NetUsage { rx_bytes: c.rx_bytes, tx_bytes: c.tx_bytes, rx_packets: c.rx_packets, tx_packets: c.tx_packets });
    }
    extra.gpu_ns = s.gpu_time_by_pid.iter().cloned().collect();
    let rows = procs.sample_with(&extra);
    let mut system = sys.sample();
    system.processes = rows.len() as u32;
    system.threads = rows.iter().filter_map(|r| r.threads).sum();
    let hidden = rows.iter().filter(|r| !r.full).count();
    let live = serde_json::json!({
        "at": vigil_core::time::now_unix(),
        "system": system,
        "sensors": s,
        "rows": rows,
        "windowed": [],
        "power12h": {},
        "recentApps": [],
        "helperConnected": false,
        "netBackend": format!("{:?}", net.backend()),
        "hidden": hidden,
        "unreadAlerts": 1,
        "myUid": vigil_core::users::current_uid(),
        "myPid": std::process::id(),
    });
    println!("{}", serde_json::to_string(&live).unwrap());
}

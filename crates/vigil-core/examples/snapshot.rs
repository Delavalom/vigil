//! Prints the top processes by CPU next to `top`'s %CPU and POWER for the same window.
use vigil_core::{ProcessSampler, SystemSampler};

fn main() {
    let mut p = ProcessSampler::new();
    let mut s = SystemSampler::new();
    p.sample();
    s.sample();
    let top = std::thread::spawn(|| {
        std::process::Command::new("/usr/bin/top")
            .args(["-l", "2", "-s", "2", "-n", "8", "-o", "cpu", "-stats", "pid,command,cpu,power"])
            .output()
            .unwrap()
    });
    std::thread::sleep(std::time::Duration::from_secs(2));
    let mut rows = p.sample();
    let sys = s.sample();
    let out = top.join().unwrap();
    rows.sort_by(|a, b| b.cpu_pct.unwrap_or(0.0).total_cmp(&a.cpu_pct.unwrap_or(0.0)));
    println!("{:>6} {:<28} {:>7} {:>7} {:>8} {:>10}", "PID", "NAME", "%CPU", "ENERGY", "POWER_W", "MEM_MB");
    for r in rows.iter().take(8) {
        println!(
            "{:>6} {:<28} {:>7.1} {:>7.1} {:>8.3} {:>10.1}",
            r.pid,
            r.name.chars().take(28).collect::<String>(),
            r.cpu_pct.unwrap_or(-1.0),
            r.energy_impact.unwrap_or(-1.0),
            r.power_w.unwrap_or(-1.0),
            r.memory.unwrap_or(0) as f64 / 1048576.0
        );
    }
    let hidden = rows.iter().filter(|r| !r.full).count();
    println!("\nprocesses {} (hidden usage without helper: {hidden})", rows.len());
    println!("cpu user {:.1} sys {:.1} idle {:.1}; cores {:?}", sys.cpu_user, sys.cpu_system, sys.cpu_idle, sys.cores.iter().map(|c| c.round()).collect::<Vec<_>>());
    println!("mem used {:.2} GB of {:.0} GB (app {:.2} wired {:.2} compressed {:.2} cached {:.2}) swap {:.2} GB pressure lvl {} {:.0}%",
        sys.mem_used as f64/1e9, sys.mem_total as f64/1e9, sys.mem_app as f64/1e9, sys.mem_wired as f64/1e9, sys.mem_compressed as f64/1e9, sys.mem_cached as f64/1e9, sys.swap_used as f64/1e9, sys.pressure_level, sys.pressure_pct);
    println!("disk r {:.0} KB/s w {:.0} KB/s; net rx {:.0} KB/s tx {:.0} KB/s; battery {:?}", sys.disk_read_rate/1e3, sys.disk_write_rate/1e3, sys.net_rx_rate/1e3, sys.net_tx_rate/1e3, sys.battery);
    println!("\n--- top (second sample) ---");
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text.rsplit("PID ").next().unwrap_or("");
    println!("PID {last}");
}

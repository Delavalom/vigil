//! Prints the top 10 pids by received bytes/sec over a 3 second window.
use std::time::{Duration, Instant};

use vigil_netstat::NetMonitor;

fn name(pid: i32) -> String {
    let mut buf = [0u8; 256];
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n > 0 {
        String::from_utf8_lossy(&buf[..n as usize]).into_owned()
    } else {
        "?".into()
    }
}

fn main() -> anyhow::Result<()> {
    let t0 = Instant::now();
    let mut mon = NetMonitor::new()?;
    println!("backend: {:?} (start {:?})", mon.backend(), t0.elapsed());
    let t = Instant::now();
    let a = mon.sample();
    println!("sample: {} pids in {:?}", a.len(), t.elapsed());
    std::thread::sleep(Duration::from_secs(3));
    let t = Instant::now();
    let b = mon.sample();
    let cost = t.elapsed();
    let secs = 3.0 + cost.as_secs_f64();
    let mut rows: Vec<_> = b
        .iter()
        .map(|(pid, now)| {
            let before = a.get(pid).copied().unwrap_or_default();
            (
                *pid,
                (now.rx_bytes - before.rx_bytes) as f64 / secs,
                (now.tx_bytes - before.tx_bytes) as f64 / secs,
                *now,
            )
        })
        .collect();
    rows.sort_by(|x, y| y.1.total_cmp(&x.1).then(y.3.rx_bytes.cmp(&x.3.rx_bytes)));
    println!("sample: {} pids in {cost:?}\n", b.len());
    println!(
        "{:>7} {:<24} {:>12} {:>12} {:>14} {:>14} {:>10} {:>10}",
        "PID", "NAME", "RX B/s", "TX B/s", "RX BYTES", "TX BYTES", "RX PKTS", "TX PKTS"
    );
    for (pid, rx, tx, c) in rows.into_iter().take(10) {
        println!(
            "{pid:>7} {:<24} {rx:>12.0} {tx:>12.0} {:>14} {:>14} {:>10} {:>10}",
            name(pid),
            c.rx_bytes,
            c.tx_bytes,
            c.rx_packets,
            c.tx_packets
        );
    }
    Ok(())
}

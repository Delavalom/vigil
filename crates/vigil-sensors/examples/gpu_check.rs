//! Cross-checks GPU busy measures over 2 s: IOReport residency vs summed per-pid GPU time.
use std::time::{Duration, Instant};
fn main() -> anyhow::Result<()> {
    let mut s = vigil_sensors::Sensors::new()?;
    let _ = s.sample();
    let a: u64 = vigil_sensors::gpu_time_by_pid().iter().map(|x| x.1).sum();
    let t = Instant::now();
    std::thread::sleep(Duration::from_secs(2));
    let r = s.sample();
    let b: u64 = vigil_sensors::gpu_time_by_pid().iter().map(|x| x.1).sum();
    let pct = (b - a) as f64 / t.elapsed().as_nanos() as f64 * 100.0;
    println!(
        "residency active {:?}%  freq {:?}  sum(pid gpu time) busy {pct:.1}%",
        r.gpu_active_pct, r.gpu_freq_mhz
    );
    Ok(())
}

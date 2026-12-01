//! Prints a sensor sample as JSON every second for 3 seconds.
//! `cargo run -p vigil-sensors --example dump [-- --load]`: with `--load`, spins all
//! CPU cores for the 2nd and 3rd sample so CPU power visibly rises.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    let load = std::env::args().any(|a| a == "--load");
    let t = Instant::now();
    let mut sensors = vigil_sensors::Sensors::new()?;
    eprintln!("init: {:?}", t.elapsed());
    let _ = sensors.sample(); // baseline for averages
    let stop = Arc::new(AtomicBool::new(false));
    for i in 0..3 {
        if load && i == 1 {
            let n = std::thread::available_parallelism().map_or(4, |n| n.get());
            for _ in 0..n {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    let mut x = 0u64;
                    while !stop.load(Ordering::Relaxed) {
                        x = std::hint::black_box(
                            x.wrapping_mul(6364136223846793005).wrapping_add(1),
                        );
                    }
                });
            }
        }
        std::thread::sleep(Duration::from_secs(1));
        let t = Instant::now();
        let mut s = sensors.sample();
        let took = t.elapsed();
        let pids = s.gpu_time_by_pid.len();
        s.gpu_time_by_pid.truncate(5);
        println!("{}", serde_json::to_string_pretty(&s)?);
        eprintln!(
            "sample {i}: took {took:?}, {pids} pids with GPU time, {} temps",
            s.temps.len()
        );
    }
    stop.store(true, Ordering::Relaxed);
    Ok(())
}

//! Prints one sample as `pid rx_bytes tx_bytes rx_packets tx_packets` lines (for cross-checks).
//! Usage: dump_net [nstat | nstat-only | nettop]
fn main() -> anyhow::Result<()> {
    let arg = std::env::args().nth(1).unwrap_or_default();
    let backend = match arg.as_str() {
        "nettop" => vigil_netstat::Backend::Nettop,
        _ => vigil_netstat::Backend::NetworkStatistics,
    };
    let mut mon = vigil_netstat::NetMonitor::with_backend(backend)?;
    if arg == "nstat-only" {
        mon.set_nettop_supplement(false);
    }
    let mut v: Vec<_> = mon.sample().into_iter().collect();
    v.sort_by_key(|(pid, _)| *pid);
    for (pid, c) in v {
        println!(
            "{pid} {} {} {} {}",
            c.rx_bytes, c.tx_bytes, c.rx_packets, c.tx_packets
        );
    }
    Ok(())
}

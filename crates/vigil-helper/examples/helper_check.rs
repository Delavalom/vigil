//! Asks the installed helper for its version and how many processes it can
//! fill each field for: `cargo run -p vigil-helper --example helper_check`.
use vigil_helper::client::HelperClient as Client;

fn main() -> anyhow::Result<()> {
    let mut c = Client::connect().ok_or_else(|| anyhow::anyhow!("helper not running"))?;
    let hello = c.hello()?;
    println!("helper: {hello:?}");
    // Port counts are cached and filled in the background; ask twice.
    let _ = c.usage_all()?;
    std::thread::sleep(std::time::Duration::from_secs(9));
    let all = c.usage_all()?;
    let n = all.len();
    let ports = all.iter().filter(|u| u.ports.is_some()).count();
    let compressed = all.iter().filter(|u| u.compressed.is_some()).count();
    let root_ports = all
        .iter()
        .filter(|u| u.ports.is_some() && u.pid > 0 && u.pid < 500)
        .count();
    println!("processes: {n}, ports: {ports}, compressed: {compressed}, low-pid with ports: {root_ports}");
    Ok(())
}

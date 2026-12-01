//! Prints compressed memory, ports and App Nap for the given pids.
fn main() {
    for a in std::env::args().skip(1) {
        let pid: i32 = a.parse().unwrap();
        println!(
            "{pid}: compressed={:?} ports={:?} app_nap={:?}",
            vigil_core::mach_task::compressed(pid).map(|b| b / 1_048_576),
            vigil_core::mach_task::ports(pid),
            vigil_core::proc::app_nap(pid)
        );
    }
}

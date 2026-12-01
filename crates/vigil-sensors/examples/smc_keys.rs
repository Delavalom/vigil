//! Lists SMC keys whose names start with T, F or P (diagnostics).
fn main() {
    for (k, ty, v) in vigil_sensors::smc_dump() {
        if k.starts_with(['T', 'F', 'P']) {
            println!("{k} {ty:?} {v:?}");
        }
    }
}

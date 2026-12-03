//! Self-test: the memory soak.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::AppHandle;

use super::sleep;

/// `VIGIL_SELF_TEST_SOAK=<minutes>`: after the checks, Vigil stays on the
/// Overview and records its own footprint and that of its WebKit processes
/// every 30 s. It fails when the total grew more than `VIGIL_SELF_TEST_SOAK_MB`
/// (default below) from the first to the last third of the run. The first two
/// minutes, while the page fills in, are recorded but not judged.
pub(super) const SOAK_ALLOWED_MB: f64 = 25.0;
const SOAK_WARMUP_MIN: f64 = 2.0;
const SOAK_EVERY: Duration = Duration::from_secs(30);

unsafe extern "C" {
    /// libsystem: the app a helper process works for (WebKit's XPC services
    /// report the app that opened them).
    fn responsibility_get_pid_responsible_for_pid(pid: i32) -> i32;
}

/// Footprint in MB of each WebKit process working for this app, by kind.
pub(super) fn webkit_footprints() -> Vec<(String, f64)> {
    let me = std::process::id() as i32;
    vigil_core::proc::list_pids()
        .into_iter()
        .filter(|&pid| pid != me && unsafe { responsibility_get_pid_responsible_for_pid(pid) } == me)
        .filter_map(|pid| {
            let path = vigil_core::proc::path(pid)?;
            let kind = path.rsplit('/').next()?.strip_prefix("com.apple.WebKit.")?.to_string();
            let mb = vigil_core::rusage::read_usage(pid)?.footprint as f64 / 1048576.0;
            Some((kind, mb))
        })
        .collect()
}

pub(super) fn soak(app: &AppHandle, minutes: f64, allowed_mb: f64) -> Value {
    crate::tray::show_main(app, Some(crate::menu::MenuAction { action: "tab".into(), value: Some("overview".into()) }));
    let me = std::process::id() as i32;
    let start = Instant::now();
    let mut samples = Vec::new();
    while start.elapsed().as_secs_f64() < (SOAK_WARMUP_MIN + minutes) * 60.0 {
        let main = vigil_core::rusage::read_usage(me).map_or(0.0, |u| u.footprint as f64 / 1048576.0);
        let web = webkit_footprints();
        let kind = |k: &str| web.iter().filter(|(n, _)| n == k).map(|(_, mb)| mb).sum::<f64>();
        let total = main + web.iter().map(|(_, mb)| mb).sum::<f64>();
        samples.push(json!({
            "minute": (start.elapsed().as_secs_f64() / 60.0 * 10.0).round() / 10.0,
            "main": main.round(), "webContent": kind("WebContent").round(), "gpu": kind("GPU").round(),
            "networking": kind("Networking").round(), "total": total.round(),
        }));
        sleep(SOAK_EVERY.as_millis() as u64);
    }
    let totals: Vec<f64> = samples
        .iter()
        .filter(|s| s["minute"].as_f64().is_some_and(|m| m >= SOAK_WARMUP_MIN))
        .filter_map(|s| s["total"].as_f64())
        .collect();
    let growth = soak_growth(&totals);
    json!({
        "minutes": minutes, "allowedMb": allowed_mb, "growthMb": growth.map(|g| g.round()),
        "samples": samples, "pass": growth.is_some_and(|g| g <= allowed_mb),
    })
}

/// Growth from the first third of the samples to the last third, comparing
/// means so one garbage-collection swing doesn't decide it. None below 3 samples.
fn soak_growth(totals: &[f64]) -> Option<f64> {
    let third = totals.len() / 3;
    if third == 0 {
        return None;
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    Some(mean(&totals[totals.len() - third..]) - mean(&totals[..third]))
}

#[cfg(test)]
mod tests {
    use super::soak_growth;

    #[test]
    fn soak_growth_compares_first_and_last_thirds() {
        assert_eq!(soak_growth(&[1.0, 2.0]), None);
        assert_eq!(soak_growth(&[100.0, 100.0, 100.0]), Some(0.0));
        // A steady 2 MB per sample over 9 samples: thirds average 102 and 114.
        let leak: Vec<f64> = (0..9).map(|i| 100.0 + 2.0 * i as f64).collect();
        assert_eq!(soak_growth(&leak), Some(12.0));
        // A swing in the middle doesn't count.
        assert_eq!(soak_growth(&[100.0, 100.0, 180.0, 60.0, 100.0, 100.0]), Some(0.0));
    }

    #[test]
    fn finds_our_own_webkit_processes_only() {
        // A test binary opens no web views, so nothing works for it.
        assert!(super::webkit_footprints().is_empty());
    }
}

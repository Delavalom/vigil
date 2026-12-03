//! `VIGIL_SELF_TEST=<dir>`: Vigil checks itself and quits. It snapshots every
//! window and tab in light and dark (WebKit's own snapshot, so no screen
//! recording permission is needed), flips each setting and checks the real
//! effect, and runs Restart / Quit / Force Quit on Calculator. Everything lands
//! in `<dir>/report.json` next to the PNGs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSAppearance, NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSImage};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString};
use objc2_web_kit::WKWebView;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::collector::Shared;

mod menu_bar;
mod soak;

const TABS: [&str; 9] = ["overview", "cpu", "memory", "energy", "disk", "network", "gpu", "history", "alerts"];
const TEST_APP: &str = "Calculator";

pub fn start(app: AppHandle, shared: Arc<Shared>) {
    let Some(dir) = std::env::var_os("VIGIL_SELF_TEST").map(PathBuf::from) else { return };
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        let report = run(&app, &shared, &dir);
        let _ = std::fs::write(dir.join("report.json"), serde_json::to_string_pretty(&report).unwrap_or_default());
        if std::env::var_os("VIGIL_SELF_TEST_STAY").is_none() {
            // A failed memory soak fails the run, so scripts can gate on it.
            let soak_failed = report.pointer("/soak/pass") == Some(&json!(false));
            app.exit(if soak_failed { 1 } else { 0 });
        }
    });
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn wait_for(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if f() {
            return true;
        }
        sleep(100);
    }
    f()
}

fn run(app: &AppHandle, shared: &Arc<Shared>, dir: &Path) -> Value {
    let mut out = serde_json::Map::new();
    let ready = wait_for(Duration::from_secs(20), || shared.latest.lock().map(|l| l.is_some()).unwrap_or(false));
    out.insert("liveData".into(), json!(ready));
    sleep(2500);
    out.insert("sources".into(), sources(shared));
    out.insert("snapshots".into(), snapshots(app, dir));
    out.insert("settings".into(), settings(app, shared));
    out.insert("fixes".into(), fixes(app, shared));
    out.insert("closeToMenuBar".into(), menu_bar::close_to_menu_bar(app, shared, dir));
    if let Some(minutes) = std::env::var("VIGIL_SELF_TEST_SOAK").ok().and_then(|v| v.parse::<f64>().ok()) {
        let allowed = std::env::var("VIGIL_SELF_TEST_SOAK_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(soak::SOAK_ALLOWED_MB);
        out.insert("soak".into(), soak::soak(app, minutes, allowed));
    }
    Value::Object(out)
}

/// Which data sources answer in this build (the hardened runtime and signing
/// can quietly cut off private frameworks).
fn sources(shared: &Shared) -> Value {
    let Some(l) = shared.latest.lock().ok().and_then(|l| l.clone()) else { return json!(null) };
    let some = |f: &dyn Fn(&vigil_core::ProcessRow) -> bool| l.rows.iter().filter(|r| f(r)).count();
    json!({
        "processes": l.rows.len(),
        "withEnergy": some(&|r| r.energy_impact.is_some()),
        "withCompressed": some(&|r| r.compressed.is_some()),
        "withPorts": some(&|r| r.ports.is_some()),
        "withNetwork": some(&|r| r.net_rx.is_some()),
        "withGpuTime": some(&|r| r.gpu_time_s.is_some()),
        "netBackend": l.net_backend,
        "helper": l.helper_connected,
        "cpuPowerW": l.sensors.cpu_power_w,
        "gpuActivePct": l.sensors.gpu_active_pct,
        "cpuTempC": l.sensors.cpu_temp_c,
        "temps": l.sensors.temps.len(),
        "fans": l.sensors.fans.len(),
    })
}

// ---- Snapshots -------------------------------------------------------------

fn set_appearance(app: &AppHandle, dark: bool) {
    let _ = app.run_on_main_thread(move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let name = NSString::from_str(if dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" });
        let look = NSAppearance::appearanceNamed(&name);
        NSApplication::sharedApplication(mtm).setAppearance(look.as_deref());
    });
}

/// Saves the window's web content as a PNG at its backing scale.
fn snapshot(window: &WebviewWindow, path: &Path) -> Result<(), String> {
    let (tx, rx) = mpsc::channel::<Result<Vec<u8>, String>>();
    window
        .with_webview(move |wv| {
            // SAFETY: on macOS `inner()` is the WKWebView, and this runs on the main thread.
            let web: &WKWebView = unsafe { &*(wv.inner() as *const WKWebView) };
            let tx = tx.clone();
            let block = block2::RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
                // SAFETY: WebKit passes either a valid image or a valid error.
                let res = match unsafe { image.as_ref() } {
                    Some(img) => png(img).ok_or_else(|| "PNG encode failed".to_string()),
                    None => Err(unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string()).unwrap_or_default()),
                };
                let _ = tx.send(res);
            });
            // SAFETY: a nil configuration snapshots the visible web view.
            unsafe { web.takeSnapshotWithConfiguration_completionHandler(None, &block) };
        })
        .map_err(|e| e.to_string())?;
    let bytes = rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "snapshot timed out".to_string())??;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

fn png(image: &NSImage) -> Option<Vec<u8>> {
    // SAFETY: plain NSImage → bitmap conversions with no context.
    let cg = unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg);
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(data.to_vec())
}

fn shot(window: &WebviewWindow, dir: &Path, name: &str, files: &mut Vec<Value>) {
    let path = dir.join(format!("{name}.png"));
    // A window that just opened may not have painted yet; try once more.
    let res = snapshot(window, &path).or_else(|_| {
        sleep(1500);
        snapshot(window, &path)
    });
    files.push(json!({ "name": name, "ok": res.is_ok(), "error": res.err() }));
}

fn emit_menu(app: &AppHandle, action: &str, value: Option<&str>) {
    let _ = app.emit_to("main", "menu", json!({ "action": action, "value": value }));
}

fn snapshots(app: &AppHandle, dir: &Path) -> Value {
    let mut files = Vec::new();
    let Some(main) = app.get_webview_window("main") else { return json!({ "error": "no main window" }) };
    crate::tray::show_main(app, None);
    // VIGIL_SELF_TEST_SIZE=1280x860 snapshots at another window size (README screenshots).
    if let Some((w, h)) = std::env::var("VIGIL_SELF_TEST_SIZE").ok().and_then(|v| {
        let (w, h) = v.split_once('x')?;
        Some((w.parse::<f64>().ok()?, h.parse::<f64>().ok()?))
    }) {
        let _ = main.set_size(tauri::LogicalSize::new(w, h));
        let _ = main.center();
        // Let the live graphs fill in before the pictures are taken.
        sleep(60_000);
    }
    for (look, dark) in [("light", false), ("dark", true)] {
        set_appearance(app, dark);
        sleep(800);
        for tab in TABS {
            emit_menu(app, "tab", Some(tab));
            sleep(if tab == "history" || tab == "overview" { 3500 } else { 1500 });
            shot(&main, dir, &format!("{look}-main-{tab}"), &mut files);
        }
        emit_menu(app, "tab", Some("overview"));
        sleep(800);

        let _ = crate::open_settings_window(app);
        sleep(2500);
        if let Some(w) = app.get_webview_window("settings") {
            for pane in ["general", "alerts", "helper"] {
                let _ = app.emit_to("settings", "settings-tab", pane);
                sleep(900);
                shot(&w, dir, &format!("{look}-settings-{pane}"), &mut files);
            }
            let _ = w.destroy();
        }

        let pid = std::process::id() as i32;
        let _ = crate::commands::open_inspector(app.clone(), pid, "Vigil".into());
        sleep(2500);
        if let Some(w) = app.get_webview_window(&format!("inspector-{pid}")) {
            shot(&w, dir, &format!("{look}-inspector"), &mut files);
            let _ = w.destroy();
        }
    }
    set_appearance(app, false);
    let _ = app.run_on_main_thread(|| {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).setAppearance(None);
        }
    });
    json!(files)
}

// ---- Settings --------------------------------------------------------------

unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *mut NSArray<NSDictionary<NSString, AnyObject>>;
}

/// Menu-bar-level windows (on screen, all). Since macOS 26, Control Centre
/// hosts every app's menu bar icon, so the owner can't tell us whose icon it
/// is: the test compares counts with Vigil's icon on and off instead.
fn status_items() -> (usize, usize) {
    const STATUS_LEVEL: i64 = 25;
    let count = |option: u32| {
        // SAFETY: a Copy-rule CFArray of CFDictionary, toll-free bridged to NSArray<NSDictionary>.
        let Some(list) = (unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(option, 0)) }) else { return 0 };
        let level = |d: &NSDictionary<NSString, AnyObject>| {
            d.objectForKey(&NSString::from_str("kCGWindowLayer")).and_then(|o| o.downcast::<NSNumber>().ok()).map(|n| n.integerValue() as i64)
        };
        list.iter().filter(|d| level(d) == Some(STATUS_LEVEL)).count()
    };
    (count(1), count(0))
}

fn login_item_plist() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Library/LaunchAgents/Vigil.plist")
}

fn tick_gap(shared: &Shared) -> Option<f64> {
    let at = || shared.latest.lock().ok().and_then(|l| l.as_ref().map(|l| l.at));
    let mut seen = vec![];
    let end = Instant::now() + Duration::from_secs(14);
    let mut last = at();
    while seen.len() < 4 && Instant::now() < end {
        sleep(50);
        let now = at();
        if now != last {
            if let Some(t) = now {
                seen.push(t);
            }
            last = now;
        }
    }
    (seen.len() >= 3).then(|| (seen[seen.len() - 1] - seen[1]) / (seen.len() - 2) as f64)
}

fn settings(app: &AppHandle, shared: &Arc<Shared>) -> Value {
    use tauri_plugin_autostart::ManagerExt;
    let Ok(original) = shared.settings.lock().map(|s| s.clone()) else { return json!({ "error": "settings lock" }) };
    let apply = |f: &dyn Fn(&mut crate::settings::Settings)| {
        let mut s = shared.settings.lock().map(|s| s.clone()).unwrap_or_default();
        f(&mut s);
        crate::commands::apply_settings(app, shared, s)
    };
    let mut out = serde_json::Map::new();

    let _ = apply(&|s| s.menu_bar_extra = true);
    sleep(700);
    let on = status_items();
    let _ = apply(&|s| s.menu_bar_extra = false);
    sleep(700);
    let off = status_items();
    // Each pair is (on screen, all). With a crowded menu bar the icon sits
    // behind the notch and isn't on screen, so the check counts all windows.
    out.insert("menuBar".into(), json!({ "whenOn": [on.0, on.1], "whenOff": [off.0, off.1], "pass": on.1 == off.1 + 1 }));

    let r = apply(&|s| s.launch_at_login = true);
    let enabled = app.autolaunch().is_enabled().unwrap_or(false);
    let plist = std::fs::read_to_string(login_item_plist()).unwrap_or_default();
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let _ = apply(&|s| s.launch_at_login = false);
    let disabled = !app.autolaunch().is_enabled().unwrap_or(true) && !login_item_plist().exists();
    out.insert(
        "launchAtLogin".into(),
        json!({ "error": r.err(), "enabled": enabled, "plistPointsAtApp": plist.contains(&exe), "removedAfter": disabled,
                "pass": enabled && plist.contains(&exe) && disabled }),
    );

    let _ = apply(&|s| s.update_interval_s = 2.0);
    let two = tick_gap(shared);
    let _ = apply(&|s| s.update_interval_s = 1.0);
    let one = tick_gap(shared);
    let ok = |g: Option<f64>, want: f64| g.is_some_and(|g| (g - want).abs() < 0.35 * want);
    out.insert("interval".into(), json!({ "gapAt2s": two, "gapAt1s": one, "pass": ok(two, 2.0) && ok(one, 1.0) }));

    let restored = crate::commands::apply_settings(app, shared, original);
    out.insert("restored".into(), json!(restored.is_ok()));
    Value::Object(out)
}

// ---- Fixes -----------------------------------------------------------------

fn pid_of(name: &str) -> Option<i32> {
    let out = std::process::Command::new("/usr/bin/pgrep").args(["-x", name]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().next()?.trim().parse().ok()
}

fn launch(name: &str) -> Option<i32> {
    std::process::Command::new("/usr/bin/open").args(["-g", "-a", name]).status().ok()?;
    let mut pid = None;
    wait_for(Duration::from_secs(10), || {
        pid = pid_of(name);
        pid.is_some()
    });
    sleep(1500);
    pid
}

fn fixes(app: &AppHandle, shared: &Arc<Shared>) -> Value {
    if pid_of(TEST_APP).is_some() {
        return json!({ "skipped": format!("{TEST_APP} was already open; left alone") });
    }
    let mut out = serde_json::Map::new();
    let Some(first) = launch(TEST_APP) else { return json!({ "error": format!("couldn't open {TEST_APP}") }) };

    // Restart: the old process goes, a new one comes back.
    let r = crate::commands::restart(shared, first, None);
    let mut second = None;
    wait_for(Duration::from_secs(12), || {
        second = pid_of(TEST_APP).filter(|p| *p != first);
        second.is_some()
    });
    out.insert("restart".into(), json!({ "error": r.err(), "oldPid": first, "newPid": second, "pass": second.is_some() }));

    // Quit through the same IPC call the alert buttons make.
    if let (Some(pid), Some(main)) = (second, app.get_webview_window("main")) {
        let js = format!("window.__TAURI_INTERNALS__.invoke('fix_process', {{ pid: {pid}, fix: 'quit', path: null, alertId: null }})");
        let _ = main.eval(&js);
        let gone = wait_for(Duration::from_secs(8), || pid_of(TEST_APP).is_none());
        out.insert("quitFromWebView".into(), json!({ "pid": pid, "pass": gone }));
    }

    // Force Quit.
    if let Some(pid) = launch(TEST_APP) {
        let r = crate::commands::quit(shared, pid, true);
        let gone = wait_for(Duration::from_secs(5), || pid_of(TEST_APP).is_none());
        out.insert("forceQuit".into(), json!({ "error": r.err(), "pid": pid, "pass": gone }));
    }

    // A plain process is not an app, so Restart must refuse it.
    if let Ok(mut child) = std::process::Command::new("/bin/sleep").arg("30").spawn() {
        let r = crate::commands::restart(shared, child.id() as i32, None);
        out.insert("restartRefusesNonApp".into(), json!({ "message": r.as_ref().err(), "pass": r.is_err() }));
        let _ = child.kill();
        let _ = child.wait();
    }
    Value::Object(out)
}

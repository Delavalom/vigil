//! Commands the web UI calls.

use std::sync::Arc;
use std::time::Duration;

use objc2::MainThreadMarker;
use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use vigil_history::store::AlertRecord;
use vigil_history::{Insight, ProcAggregate, ProcPoint, SystemPoint};

use crate::collector::{Shared, Tick};
use crate::mac::{self, QuitChoice};
use crate::settings::{self, Settings};

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The latest update, for a window's first paint (later ones are pushed).
/// Serialized straight from the shared copy, off the main thread.
#[tauri::command]
pub async fn live(shared: State<'_, Arc<Shared>>) -> Result<tauri::ipc::Response, String> {
    let latest = shared.latest.lock().map_err(err)?.clone();
    let json = match latest {
        Some(l) => serde_json::to_string(&*l).map_err(err)?,
        None => "null".into(),
    };
    Ok(tauri::ipc::Response::new(json))
}

/// A window starts or stops showing live data (it is shown or hidden, or its
/// last reader went away). Only watchers receive the full `live` event.
#[tauri::command]
pub fn watch_live(window: tauri::Window, shared: State<Arc<Shared>>, on: bool) {
    if let Ok(mut w) = shared.live_watchers.lock() {
        if on {
            w.insert(window.label().to_string());
        } else {
            w.remove(window.label());
        }
    }
}

#[tauri::command]
pub fn recent_ticks(shared: State<Arc<Shared>>) -> Vec<Tick> {
    shared.ticks.lock().map(|t| t.iter().cloned().collect()).unwrap_or_default()
}

#[tauri::command]
pub fn history_series(shared: State<Arc<Shared>>, from: f64, to: f64, points: usize) -> Res<Vec<SystemPoint>> {
    shared.store.lock().map_err(err)?.system_series(from, to, points.clamp(10, 2000)).map_err(err)
}

#[tauri::command]
pub fn history_top(shared: State<Arc<Shared>>, from: f64, to: f64, order: String, limit: usize) -> Res<Vec<ProcAggregate>> {
    shared.store.lock().map_err(err)?.top_processes(from, to, &order, limit.min(100)).map_err(err)
}

#[tauri::command]
pub fn history_moment(shared: State<Arc<Shared>>, at: f64) -> Res<Vec<ProcPoint>> {
    shared.store.lock().map_err(err)?.processes_at(at, 60.0, 12).map_err(err)
}

#[tauri::command]
pub fn history_insights(shared: State<Arc<Shared>>, from: f64, to: f64) -> Res<Vec<Insight>> {
    let store = shared.store.lock().map_err(err)?;
    let th = vigil_history::insights::Thresholds::default();
    vigil_history::insights(&store, from, to, vigil_core::time::now_unix(), &th).map_err(err)
}

#[tauri::command]
pub fn history_oldest(shared: State<Arc<Shared>>) -> Res<Option<f64>> {
    shared.store.lock().map_err(err)?.oldest_sample().map_err(err)
}

#[tauri::command]
pub fn alerts(shared: State<Arc<Shared>>, peek: Option<bool>) -> Res<Vec<AlertRecord>> {
    // `peek` reads without marking them seen (the sidebar badge and Overview).
    if !peek.unwrap_or(false)
        && let Ok(mut n) = shared.unread_alerts.lock()
    {
        *n = 0;
    }
    let since = vigil_core::time::now_unix() - 7.0 * 86400.0;
    shared.store.lock().map_err(err)?.alerts(since, 100).map_err(err)
}

#[tauri::command]
pub fn resolve_alert(shared: State<Arc<Shared>>, id: i64, resolution: String) -> Res<()> {
    shared.store.lock().map_err(err)?.resolve_alert(id, vigil_core::time::now_unix(), &resolution).map_err(err)
}

#[tauri::command]
pub fn get_settings(shared: State<Arc<Shared>>) -> Settings {
    shared.settings.lock().map(|s| s.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn set_settings(app: AppHandle, shared: State<Arc<Shared>>, value: Settings) -> Res<Settings> {
    apply_settings(&app, &shared, value)
}

/// Saves settings and applies them: login item, menu bar icon, update interval.
pub fn apply_settings(app: &AppHandle, shared: &Shared, value: Settings) -> Res<Settings> {
    let value = value.sanitized();
    settings::save(&value).map_err(err)?;
    {
        use tauri_plugin_autostart::ManagerExt;
        let auto = app.autolaunch();
        let enabled = auto.is_enabled().unwrap_or(false);
        if value.launch_at_login && !enabled {
            auto.enable().map_err(err)?;
        } else if !value.launch_at_login && enabled {
            auto.disable().map_err(err)?;
        }
    }
    *shared.settings.lock().map_err(err)? = value.clone();
    crate::tray::set_visible(app, value.menu_bar_extra);
    crate::menu::sync_interval(app, value.update_interval_s);
    use tauri::Emitter;
    let _ = app.emit("settings", &value);
    Ok(value)
}

#[tauri::command]
pub fn app_icon(path: String) -> Option<String> {
    mac::app_icon(&path)
}

#[tauri::command]
pub async fn symbol(app: AppHandle, name: String, size: f64, weight: f64) -> Option<String> {
    on_main(&app, move |_| mac::symbol(&name, size, weight)).await.flatten()
}

/// Runs `f` on the main thread and waits for its result.
pub async fn on_main<T: Send + 'static>(app: &AppHandle, f: impl FnOnce(MainThreadMarker) -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    app.run_on_main_thread(move || {
        let mtm = MainThreadMarker::new().expect("main thread");
        let _ = tx.send(f(mtm));
    })
    .ok()?;
    tauri::async_runtime::spawn_blocking(move || rx.recv().ok()).await.ok().flatten()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionResult {
    pub done: bool,
    pub message: Option<String>,
}

/// Sends a signal, falling back to the helper for processes we don't own.
pub fn signal(shared: &Shared, pid: i32, sig: i32) -> Result<(), String> {
    if pid <= 1 {
        return Err("That process can’t be stopped.".into());
    }
    // SAFETY: plain syscall.
    if unsafe { libc::kill(pid, sig) } == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::ESRCH) {
        return Ok(()); // already gone
    }
    if e.raw_os_error() == Some(libc::EPERM) {
        return match shared.with_helper(|h| h.signal(pid, sig)) {
            Some(Ok(())) => Ok(()),
            Some(Err(e)) => Err(format!("The helper couldn’t stop it: {e}")),
            None => Err("This process belongs to another user. Install the helper in Settings to stop it.".into()),
        };
    }
    Err(e.to_string())
}

/// Quit (polite) or force quit, the same way for apps and plain processes.
pub fn quit(shared: &Shared, pid: i32, force: bool) -> Result<(), String> {
    if mac::running_app(pid).is_some() && mac::terminate_app(pid, force) {
        return Ok(());
    }
    signal(shared, pid, if force { libc::SIGKILL } else { libc::SIGTERM })
}

fn alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

/// Quits an app and opens it again.
pub fn restart(shared: &Shared, pid: i32, path_hint: Option<&str>) -> Result<(), String> {
    let bundle = mac::app_bundle_for_pid(pid)
        .or_else(|| path_hint.and_then(mac::bundle_path))
        .or_else(|| vigil_core::proc::path(pid).and_then(|p| mac::bundle_path(&p)))
        .ok_or_else(|| "Only apps can be restarted.".to_string())?;
    quit(shared, pid, false)?;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while alive(pid) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(150));
    }
    if alive(pid) {
        quit(shared, pid, true)?;
        std::thread::sleep(Duration::from_millis(500));
    }
    let status = std::process::Command::new("/usr/bin/open").arg(&bundle).status().map_err(err)?;
    if status.success() { Ok(()) } else { Err(format!("Couldn’t open {bundle} again.")) }
}

/// Shows Activity Monitor's quit dialog, then does what the person chose.
#[tauri::command]
pub async fn quit_process(app: AppHandle, shared: State<'_, Arc<Shared>>, pid: i32, name: String, ask: bool) -> Res<ActionResult> {
    let choice = if ask {
        let n = name.clone();
        on_main(&app, move |mtm| mac::confirm_quit(mtm, &n)).await.unwrap_or(QuitChoice::Cancel)
    } else {
        QuitChoice::Quit
    };
    let force = match choice {
        QuitChoice::Cancel => return Ok(ActionResult { done: false, message: None }),
        QuitChoice::Quit => false,
        QuitChoice::ForceQuit => true,
    };
    let shared = shared.inner().clone();
    match quit(&shared, pid, force) {
        Ok(()) => Ok(ActionResult { done: true, message: None }),
        Err(m) => {
            let msg = m.clone();
            on_main(&app, move |mtm| mac::inform(mtm, &format!("Couldn’t quit “{name}”"), &msg)).await;
            Ok(ActionResult { done: false, message: Some(m) })
        }
    }
}

#[tauri::command]
pub async fn fix_process(shared: State<'_, Arc<Shared>>, pid: i32, fix: String, path: Option<String>, alert_id: Option<i64>) -> Res<()> {
    let shared = shared.inner().clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let r = match fix.as_str() {
            "quit" => quit(&shared, pid, false),
            "forceQuit" => quit(&shared, pid, true),
            "restart" => restart(&shared, pid, path.as_deref()),
            other => Err(format!("Unknown fix {other}")),
        };
        if let (Ok(()), Some(id)) = (&r, alert_id) {
            if let Ok(store) = shared.store.lock() {
                let _ = store.resolve_alert(id, vigil_core::time::now_unix(), &fix);
            }
        }
        r
    })
    .await
    .map_err(err)?;
    res
}

#[tauri::command]
pub fn send_signal(shared: State<Arc<Shared>>, pid: i32, signal: i32) -> Res<()> {
    const ALLOWED: [i32; 7] = [libc::SIGTERM, libc::SIGKILL, libc::SIGHUP, libc::SIGSTOP, libc::SIGCONT, libc::SIGINT, libc::SIGQUIT];
    if !ALLOWED.contains(&signal) {
        return Err("That signal isn’t allowed.".into());
    }
    self::signal(&shared, pid, signal)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub pid: i32,
    pub row: Option<vigil_core::ProcessRow>,
    pub parent_name: Option<String>,
    pub pgid: Option<i32>,
    pub usage: Option<vigil_core::rusage::Usage>,
    pub open_files: Option<Vec<String>>,
    pub memory_history: Vec<ProcPoint>,
    pub bundle: Option<String>,
    pub is_app: bool,
}

#[tauri::command]
pub fn inspect(shared: State<Arc<Shared>>, pid: i32) -> Detail {
    let live = shared.latest.lock().ok().and_then(|l| l.clone());
    let row = live.as_ref().and_then(|l| l.rows.iter().find(|r| r.pid == pid).cloned());
    let parent_name = row
        .as_ref()
        .and_then(|r| live.as_ref()?.rows.iter().find(|p| p.pid == r.ppid).map(|p| p.name.clone()));
    let ident = vigil_core::proc::identity(pid);
    let usage = vigil_core::rusage::read_usage(pid).or_else(|| {
        shared.with_helper(|h| h.usage(&[pid])).and_then(|r| r.ok()).and_then(|mut v| v.pop())
    });
    let open_files = vigil_core::proc::open_files(pid).or_else(|| shared.with_helper(|h| h.open_files(pid)).and_then(|r| r.ok()));
    let now = vigil_core::time::now_unix();
    let memory_history = row
        .as_ref()
        .and_then(|r| shared.store.lock().ok()?.process_series(&r.name, now - 3600.0, now).ok())
        .unwrap_or_default();
    let bundle = row.as_ref().and_then(|r| r.path.as_deref()).and_then(mac::bundle_path);
    Detail {
        pid,
        is_app: mac::running_app(pid).is_some(),
        row,
        parent_name,
        pgid: ident.map(|i| i.pgid),
        usage,
        open_files,
        memory_history,
        bundle,
    }
}

/// Runs `/usr/bin/sample` for 3 seconds and returns its report.
#[tauri::command]
pub async fn sample_process(pid: i32) -> Res<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let file = std::env::temp_dir().join(format!("vigil-sample-{pid}-{}.txt", std::process::id()));
        let out = std::process::Command::new("/usr/bin/sample")
            .args([&pid.to_string(), "3", "-mayDie", "-file"])
            .arg(&file)
            .output()
            .map_err(err)?;
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::remove_file(&file);
        if text.is_empty() {
            let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if msg.is_empty() { "Sampling failed.".into() } else { msg });
        }
        Ok(text)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn reveal(path: String) {
    mac::reveal_in_finder(&path);
}

#[tauri::command]
pub fn open_inspector(app: AppHandle, pid: i32, name: String) -> Res<()> {
    let label = format!("inspector-{pid}");
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(&app, &label, WebviewUrl::App(format!("inspector.html?pid={pid}").into()))
        .title(format!("{name} ({pid})"))
        .inner_size(560.0, 520.0)
        .min_inner_size(460.0, 400.0)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(16.0, 20.0))
        .build()
        .map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn open_settings(app: AppHandle) -> Res<()> {
    crate::open_settings_window(&app).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperInfo {
    pub status: String,
    pub version: Option<String>,
    pub connected: bool,
    /// The helper version inside this app; `version` differing means an update is due.
    pub bundled: String,
}

#[tauri::command]
pub fn helper_status(shared: State<Arc<Shared>>) -> HelperInfo {
    let connected = matches!(shared.with_helper(|h| h.hello()), Some(Ok(_)));
    let bundled = vigil_helper::VERSION.to_string();
    match vigil_helper::status() {
        vigil_helper::HelperStatus::Installed { version } => HelperInfo { status: "installed".into(), version: Some(version), connected, bundled },
        vigil_helper::HelperStatus::InstalledNotRunning => HelperInfo { status: "notRunning".into(), version: None, connected, bundled },
        vigil_helper::HelperStatus::NotInstalled => HelperInfo { status: "notInstalled".into(), version: None, connected, bundled },
    }
}

/// The helper binary shipped next to the app's executable (Contents/MacOS/vigil-helper),
/// or the workspace build when running from cargo.
pub fn helper_binary() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    for name in ["vigil-helper", "vigil-helper-aarch64-apple-darwin"] {
        let p = dir.join(name);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

#[tauri::command]
pub async fn helper_install(shared: State<'_, Arc<Shared>>) -> Res<HelperInfo> {
    let bin = helper_binary().ok_or("The helper isn’t included in this build.")?;
    tauri::async_runtime::spawn_blocking(move || vigil_helper::install(&bin)).await.map_err(err)?.map_err(err)?;
    if let Ok(mut h) = shared.helper.lock() {
        *h = None;
    }
    std::thread::sleep(Duration::from_millis(600));
    Ok(helper_status(shared))
}

#[tauri::command]
pub async fn helper_uninstall(shared: State<'_, Arc<Shared>>) -> Res<HelperInfo> {
    if let Ok(mut h) = shared.helper.lock() {
        *h = None;
    }
    tauri::async_runtime::spawn_blocking(vigil_helper::uninstall).await.map_err(err)?.map_err(err)?;
    Ok(helper_status(shared))
}

#[tauri::command]
pub async fn context_menu(app: AppHandle, window: tauri::Window, pid: i32, name: String, is_app: bool, path: Option<String>) -> Res<()> {
    crate::menu::popup_process_menu(&app, &window, pid, &name, is_app, path.as_deref()).map_err(err)
}

#[tauri::command]
pub fn set_view_menu(app: AppHandle, filter: String, tab: String) {
    crate::menu::sync_view(&app, &filter, &tab);
}

#[tauri::command]
pub fn update_status(app: AppHandle) -> crate::updates::UpdateStatus {
    crate::updates::status(&app)
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Res<crate::updates::UpdateStatus> {
    Ok(crate::updates::check(&app).await)
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Res<()> {
    crate::updates::install(&app).await
}

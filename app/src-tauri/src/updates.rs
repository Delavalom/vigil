//! Updates from GitHub Releases. The app reads `latest.json` from the newest
//! release, checks its signature against the public key in tauri.conf.json,
//! and swaps itself in place. Nothing is hosted anywhere else.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

use crate::collector::Shared;

const FIRST_CHECK: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current: String,
    pub available: Option<UpdateInfo>,
    /// Unix seconds of the last finished check.
    pub checked_at: Option<u64>,
    pub error: Option<String>,
    pub installing: bool,
}

#[derive(Default)]
pub struct Updates(pub Mutex<UpdateStatus>);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn status(app: &AppHandle) -> UpdateStatus {
    let mut s = app.state::<Updates>().0.lock().map(|s| s.clone()).unwrap_or_default();
    s.current = app.package_info().version.to_string();
    s
}

/// Asks GitHub for the newest release and remembers the answer.
pub async fn check(app: &AppHandle) -> UpdateStatus {
    let result = match app.updater() {
        Ok(u) => u.check().await.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    {
        let state = app.state::<Updates>();
        let mut s = state.0.lock().unwrap_or_else(|p| p.into_inner());
        s.checked_at = Some(now());
        match result {
            Ok(found) => {
                s.error = None;
                s.available = found.map(|u| UpdateInfo { version: u.version, notes: u.body });
            }
            // Offline, or no release published yet: keep what we knew.
            Err(e) => s.error = Some(e),
        }
    }
    let s = status(app);
    let _ = app.emit("update", &s);
    s
}

/// Downloads the newest release, replaces Vigil.app and relaunches.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    let Some(update) = update else {
        return Err("Vigil is up to date.".into());
    };
    set_installing(app, true);
    let result = update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string());
    if let Err(e) = result {
        set_installing(app, false);
        return Err(e);
    }
    app.restart();
}

fn set_installing(app: &AppHandle, on: bool) {
    if let Ok(mut s) = app.state::<Updates>().0.lock() {
        s.installing = on;
    }
    let _ = app.emit("update", status(app));
}

pub fn spawn(app: AppHandle, shared: Arc<Shared>) {
    let _ = std::thread::Builder::new().name("updates".into()).spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            let auto = shared.settings.lock().map(|s| s.auto_update).unwrap_or(true);
            if auto && std::env::var_os("VIGIL_SELF_TEST").is_none() {
                tauri::async_runtime::block_on(check(&app));
            }
            std::thread::sleep(EVERY);
        }
    });
}

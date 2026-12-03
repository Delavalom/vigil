//! Self-test: closing the main window to the menu bar and opening it again.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use super::{emit_menu, shot, sleep, tick_gap, wait_for};
use crate::collector::Shared;

/// Closing the main window with the menu bar icon on must close the window (and
/// its web page), keep Vigil running, and open it again with the action asked for.
pub(super) fn close_to_menu_bar(app: &AppHandle, shared: &Arc<Shared>, dir: &Path) -> Value {
    let Ok(original) = shared.settings.lock().map(|s| s.clone()) else { return json!({ "error": "settings lock" }) };
    let _ = crate::commands::apply_settings(app, shared, crate::settings::Settings { menu_bar_extra: true, ..original.clone() });
    let Some(main) = app.get_webview_window("main") else { return json!({ "error": "no main window" }) };
    let pages_before = super::soak::webkit_footprints().iter().filter(|(k, _)| k == "WebContent").count();
    let _ = main.close();
    let closed = wait_for(Duration::from_secs(5), || app.get_webview_window("main").is_none());
    // WebKit ends the page's process a moment after the last page goes.
    let page_gone = wait_for(Duration::from_secs(10), || !super::soak::webkit_footprints().iter().any(|(k, _)| k == "WebContent"));
    let still_collecting = tick_gap(shared).is_some();

    crate::tray::show_main(app, Some(crate::menu::MenuAction { action: "tab".into(), value: Some("history".into()) }));
    let reopened = wait_for(Duration::from_secs(5), || app.get_webview_window("main").is_some());
    sleep(3500);
    let mut files = Vec::new();
    if let Some(w) = app.get_webview_window("main") {
        shot(&w, dir, "reopened-history", &mut files);
    }
    emit_menu(app, "tab", Some("overview"));
    let _ = crate::commands::apply_settings(app, shared, original);
    json!({
        "pagesBefore": pages_before, "windowClosed": closed, "pageProcessEnded": page_gone,
        "stillCollecting": still_collecting, "reopened": reopened, "snapshot": files,
        "pass": closed && page_gone && still_collecting && reopened,
    })
}

//! The native menu bar (Vigil, File, Edit, View, Window, Help) and the
//! right-click menu on process rows.

use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::menu::{
    CheckMenuItem, CheckMenuItemBuilder, Menu, MenuBuilder, MenuEvent, MenuItemBuilder, PredefinedMenuItem, Submenu,
    SubmenuBuilder,
};
use tauri::{AppHandle, Emitter, Manager, Runtime, Wry};

use crate::collector::Shared;

pub const FILTERS: &[(&str, &str)] = &[
    ("all", "All Processes"),
    ("tree", "All Processes, Hierarchically"),
    ("mine", "My Processes"),
    ("system", "System Processes"),
    ("other", "Other User Processes"),
    ("active", "Active Processes"),
    ("inactive", "Inactive Processes"),
    ("windowed", "Windowed Processes"),
    ("recent", "Applications in Last 12 Hours"),
];

pub const TABS: &[(&str, &str, &str)] = &[
    ("overview", "Overview", "CmdOrCtrl+0"),
    ("cpu", "CPU", "CmdOrCtrl+1"),
    ("memory", "Memory", "CmdOrCtrl+2"),
    ("energy", "Energy", "CmdOrCtrl+3"),
    ("disk", "Disk", "CmdOrCtrl+4"),
    ("network", "Network", "CmdOrCtrl+5"),
    ("gpu", "GPU & Sensors", "CmdOrCtrl+6"),
    ("history", "History", "CmdOrCtrl+7"),
    ("alerts", "Alerts", "CmdOrCtrl+8"),
];

const INTERVALS: &[(f64, &str)] = &[(1.0, "Very Often (1 sec)"), (2.0, "Often (2 sec)"), (5.0, "Normally (5 sec)")];

pub const SIGNALS: &[(i32, &str)] = &[
    (libc::SIGHUP, "Hangup (SIGHUP)"),
    (libc::SIGINT, "Interrupt (SIGINT)"),
    (libc::SIGQUIT, "Quit (SIGQUIT)"),
    (libc::SIGTERM, "Terminate (SIGTERM)"),
    (libc::SIGKILL, "Kill (SIGKILL)"),
    (libc::SIGSTOP, "Pause (SIGSTOP)"),
    (libc::SIGCONT, "Resume (SIGCONT)"),
];

#[derive(Default)]
pub struct Handles {
    filters: Vec<(String, CheckMenuItem<Wry>)>,
    tabs: Vec<(String, CheckMenuItem<Wry>)>,
    intervals: Vec<(f64, CheckMenuItem<Wry>)>,
}

pub struct MenuState(pub Mutex<Handles>);

/// The process the context menu was opened on.
pub struct ContextTarget(pub Mutex<Option<(i32, String, Option<String>)>>);

#[derive(Clone, Serialize)]
pub struct MenuAction {
    pub action: String,
    pub value: Option<String>,
}

fn emit(app: &AppHandle, action: &str, value: Option<String>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
    let _ = app.emit_to("main", "menu", MenuAction { action: action.into(), value });
}

pub fn build(app: &AppHandle, interval: f64) -> tauri::Result<Menu<Wry>> {
    let mut handles = Handles::default();

    let app_menu = SubmenuBuilder::new(app, "Vigil")
        .item(&PredefinedMenuItem::about(app, Some("About Vigil"), None)?)
        .separator()
        .item(&MenuItemBuilder::with_id("settings", "Settings…").accelerator("CmdOrCtrl+,").build(app)?)
        .item(&MenuItemBuilder::with_id("helper", "Install Helper…").build(app)?)
        .separator()
        .item(&PredefinedMenuItem::services(app, None)?)
        .separator()
        .item(&PredefinedMenuItem::hide(app, Some("Hide Vigil"))?)
        .item(&PredefinedMenuItem::hide_others(app, None)?)
        .item(&PredefinedMenuItem::show_all(app, None)?)
        .separator()
        .item(&PredefinedMenuItem::quit(app, Some("Quit Vigil"))?)
        .build()?;

    let file = SubmenuBuilder::new(app, "File")
        .item(&MenuItemBuilder::with_id("window:main", "Show Main Window").accelerator("CmdOrCtrl+0").build(app)?)
        .separator()
        .item(&PredefinedMenuItem::close_window(app, None)?)
        .build()?;

    let edit = SubmenuBuilder::new(app, "Edit")
        .item(&PredefinedMenuItem::undo(app, None)?)
        .item(&PredefinedMenuItem::redo(app, None)?)
        .separator()
        .item(&PredefinedMenuItem::cut(app, None)?)
        .item(&PredefinedMenuItem::copy(app, None)?)
        .item(&PredefinedMenuItem::paste(app, None)?)
        .item(&PredefinedMenuItem::select_all(app, None)?)
        .separator()
        .item(&MenuItemBuilder::with_id("find", "Find").accelerator("CmdOrCtrl+F").build(app)?)
        .build()?;

    let mut view = SubmenuBuilder::new(app, "View");
    for (i, (id, label)) in FILTERS.iter().enumerate() {
        let item = CheckMenuItemBuilder::with_id(format!("filter:{id}"), *label).checked(i == 0).build(app)?;
        view = view.item(&item);
        handles.filters.push((id.to_string(), item));
    }
    view = view.separator();
    for (i, (id, label, accel)) in TABS.iter().enumerate() {
        let item = CheckMenuItemBuilder::with_id(format!("tab:{id}"), *label).accelerator(*accel).checked(i == 0).build(app)?;
        view = view.item(&item);
        handles.tabs.push((id.to_string(), item));
    }
    let mut freq = SubmenuBuilder::new(app, "Update Frequency");
    for (secs, label) in INTERVALS {
        let item = CheckMenuItemBuilder::with_id(format!("interval:{secs}"), *label).checked(*secs == interval).build(app)?;
        freq = freq.item(&item);
        handles.intervals.push((*secs, item));
    }
    let mut signals = SubmenuBuilder::new(app, "Send Signal to Process");
    for (sig, label) in SIGNALS {
        signals = signals.item(&MenuItemBuilder::with_id(format!("proc:signal:{sig}"), *label).build(app)?);
    }
    let view = view
        .separator()
        .item(&freq.build()?)
        .separator()
        .item(&MenuItemBuilder::with_id("proc:quit", "Quit Process").accelerator("Alt+CmdOrCtrl+Q").build(app)?)
        .item(&MenuItemBuilder::with_id("proc:inspect", "Inspect Process").accelerator("CmdOrCtrl+I").build(app)?)
        .item(&MenuItemBuilder::with_id("proc:sample", "Sample Process").accelerator("Alt+CmdOrCtrl+S").build(app)?)
        .item(&signals.build()?)
        .build()?;

    let window = SubmenuBuilder::new(app, "Window")
        .item(&PredefinedMenuItem::minimize(app, None)?)
        .item(&PredefinedMenuItem::maximize(app, Some("Zoom"))?)
        .separator()
        .item(&MenuItemBuilder::with_id("window:main", "Vigil").build(app)?)
        .build()?;

    let help = SubmenuBuilder::new(app, "Help")
        .item(&MenuItemBuilder::with_id("help:history", "What Happened Today?").build(app)?)
        .build()?;

    app.manage(MenuState(Mutex::new(handles)));
    app.manage(ContextTarget(Mutex::new(None)));
    MenuBuilder::new(app).items(&[&app_menu, &file, &edit, &view, &window, &help]).build()
}

pub fn sync_view(app: &AppHandle, filter: &str, tab: &str) {
    let Some(state) = app.try_state::<MenuState>() else { return };
    let Ok(h) = state.0.lock() else { return };
    for (id, item) in &h.filters {
        let _ = item.set_checked(id == filter);
    }
    for (id, item) in &h.tabs {
        let _ = item.set_checked(id == tab);
    }
}

pub fn sync_interval(app: &AppHandle, secs: f64) {
    let Some(state) = app.try_state::<MenuState>() else { return };
    let Ok(h) = state.0.lock() else { return };
    for (s, item) in &h.intervals {
        let _ = item.set_checked(*s == secs);
    }
}

pub fn handle(app: &AppHandle, event: MenuEvent) {
    let id = event.id().0.as_str();
    let shared = app.state::<Arc<Shared>>().inner().clone();
    match id {
        "settings" => {
            let _ = crate::open_settings_window(app);
        }
        "helper" => {
            let _ = crate::open_settings_window(app);
            let _ = app.emit_to("settings", "settings-tab", "helper");
        }
        "find" => emit(app, "find", None),
        "window:main" => emit(app, "show", None),
        "help:history" => emit(app, "tab", Some("history".into())),
        _ if id.starts_with("filter:") => {
            let v = id.trim_start_matches("filter:").to_string();
            emit(app, "filter", Some(v));
        }
        _ if id.starts_with("tab:") => {
            let v = id.trim_start_matches("tab:").to_string();
            emit(app, "tab", Some(v));
        }
        _ if id.starts_with("interval:") => {
            let secs: f64 = id.trim_start_matches("interval:").parse().unwrap_or(2.0);
            let mut s = shared.settings.lock().map(|s| s.clone()).unwrap_or_default();
            s.update_interval_s = secs;
            let _ = crate::settings::save(&s);
            if let Ok(mut cur) = shared.settings.lock() {
                *cur = s.clone();
            }
            sync_interval(app, secs);
            let _ = app.emit("settings", &s);
        }
        _ if id.starts_with("proc:") => emit(app, id, None),
        _ if id.starts_with("ctx:") => context_action(app, &shared, id),
        _ => {}
    }
}

/// Right-click menu on a process row.
pub fn popup_process_menu<R: Runtime>(
    app: &AppHandle,
    window: &tauri::Window<R>,
    pid: i32,
    name: &str,
    is_app: bool,
    path: Option<&str>,
) -> tauri::Result<()> {
    if let Some(t) = app.try_state::<ContextTarget>() {
        if let Ok(mut g) = t.0.lock() {
            *g = Some((pid, name.to_string(), path.map(str::to_string)));
        }
    }
    let mut signals = SubmenuBuilder::new(app, "Send Signal");
    for (sig, label) in SIGNALS {
        signals = signals.item(&MenuItemBuilder::with_id(format!("ctx:signal:{sig}"), *label).build(app)?);
    }
    let mut m = MenuBuilder::new(app)
        .item(&MenuItemBuilder::with_id("ctx:quit", "Quit").build(app)?)
        .item(&MenuItemBuilder::with_id("ctx:forceQuit", "Force Quit").build(app)?);
    if is_app {
        m = m.item(&MenuItemBuilder::with_id("ctx:restart", "Restart").build(app)?);
    }
    let menu = m
        .separator()
        .item(&MenuItemBuilder::with_id("ctx:inspect", "Get Info").build(app)?)
        .item(&MenuItemBuilder::with_id("ctx:sample", "Sample Process").build(app)?)
        .item(&signals.build()?)
        .separator()
        .item(&MenuItemBuilder::with_id("ctx:reveal", "Show in Finder").enabled(path.is_some()).build(app)?)
        .build()?;
    window.popup_menu(&menu)
}

fn context_action(app: &AppHandle, shared: &Arc<Shared>, id: &str) {
    let Some((pid, name, path)) = app.try_state::<ContextTarget>().and_then(|t| t.0.lock().ok()?.clone()) else { return };
    let action = id.trim_start_matches("ctx:");
    let app2 = app.clone();
    let shared = shared.clone();
    let action = action.to_string();
    tauri::async_runtime::spawn(async move {
        let result: Result<(), String> = match action.as_str() {
            "quit" => {
                let state = app2.state::<Arc<Shared>>();
                crate::commands::quit_process(app2.clone(), state, pid, name.clone(), true).await.map(|_| ())
            }
            "forceQuit" => crate::commands::quit(&shared, pid, true),
            "restart" => {
                let p = path.clone();
                tauri::async_runtime::spawn_blocking(move || crate::commands::restart(&shared, pid, p.as_deref()))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r)
            }
            "inspect" => crate::commands::open_inspector(app2.clone(), pid, name.clone()),
            "sample" => {
                let r = crate::commands::open_inspector(app2.clone(), pid, name.clone());
                let _ = app2.emit_to(format!("inspector-{pid}").as_str(), "inspector-tab", "sample");
                r
            }
            "reveal" => {
                if let Some(p) = &path {
                    crate::mac::reveal_in_finder(p);
                }
                Ok(())
            }
            a if a.starts_with("signal:") => {
                let sig: i32 = a.trim_start_matches("signal:").parse().unwrap_or(libc::SIGTERM);
                crate::commands::signal(&shared, pid, sig)
            }
            _ => Ok(()),
        };
        if let Err(msg) = result {
            let title = format!("Couldn’t do that to “{name}”");
            let _ = crate::commands::on_main(&app2, move |mtm| crate::mac::inform(mtm, &title, &msg)).await;
        }
    });
}

#[allow(dead_code)]
fn _assert_submenu(_: Submenu<Wry>) {}

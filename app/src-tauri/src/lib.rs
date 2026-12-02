//! Vigil: an Activity Monitor for macOS with history, plain answers and alerts.

mod collector;
mod commands;
mod mac;
mod menu;
mod notify;
mod selftest;
mod settings;
mod tray;
mod updates;

use std::sync::Arc;

use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub fn open_settings_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("settings") {
        w.show()?;
        w.set_focus()?;
        return Ok(());
    }
    WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Settings")
        .inner_size(620.0, 520.0)
        .resizable(false)
        .minimizable(false)
        .maximizable(false)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .build()?;
    Ok(())
}

pub fn run() {
    let settings = settings::load();
    let store = vigil_history::Store::open(&settings::data_dir().join("history.sqlite")).expect("open history database");
    let shared = Arc::new(collector::Shared::new(settings.clone(), store));

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(shared.clone())
        .manage(updates::Updates::default())
        .invoke_handler(tauri::generate_handler![
            commands::live,
            commands::recent_ticks,
            commands::history_series,
            commands::history_top,
            commands::history_moment,
            commands::history_insights,
            commands::history_oldest,
            commands::alerts,
            commands::resolve_alert,
            commands::get_settings,
            commands::set_settings,
            commands::app_icon,
            commands::symbol,
            commands::quit_process,
            commands::fix_process,
            commands::send_signal,
            commands::inspect,
            commands::sample_process,
            commands::reveal,
            commands::open_inspector,
            commands::open_settings,
            commands::helper_status,
            commands::helper_install,
            commands::helper_uninstall,
            commands::context_menu,
            commands::set_view_menu,
            commands::update_status,
            commands::check_update,
            commands::install_update,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let menu = menu::build(&handle, settings.update_interval_s)?;
            app.set_menu(menu)?;
            app.on_menu_event(|app, ev| menu::handle(app, ev));
            tray::create(&handle, settings.menu_bar_extra)?;
            notify::init(&handle);
            collector::spawn(handle.clone(), shared.clone());
            updates::spawn(handle.clone(), shared.clone());
            selftest::start(handle, shared.clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main window keeps Vigil watching from the menu bar.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let keep = window
                        .app_handle()
                        .state::<Arc<collector::Shared>>()
                        .settings
                        .lock()
                        .map(|s| s.menu_bar_extra)
                        .unwrap_or(true);
                    if keep {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("build Vigil");

    app.run(|app, event| {
        if let RunEvent::Reopen { .. } = event {
            tray::show_main(app);
        }
    });
}

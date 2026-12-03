//! The menu bar extra: a tiny CPU history graph (like Activity Monitor's Dock
//! icon) with a menu that answers "what is busy right now".

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tauri::image::Image;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager};

use crate::collector::{Live, Shared};

pub struct TrayState {
    icon: TrayIcon,
    history: Mutex<VecDeque<f64>>,
    last_menu: Mutex<f64>,
}

const W: u32 = 38;
const H: u32 = 22;
const BARS: usize = 12;

pub fn create(app: &AppHandle, visible: bool) -> tauri::Result<()> {
    let icon = TrayIconBuilder::with_id("vigil")
        .icon_templated(render(&VecDeque::new()))
        .tooltip("Vigil")
        .menu(&MenuBuilder::new(app).item(&MenuItemBuilder::with_id("tray:open", "Open Vigil").build(app)?).build()?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, ev| match ev.id().0.as_str() {
            "tray:open" => show_main(app, None),
            "tray:alerts" => show_main(app, Some(crate::menu::MenuAction { action: "alerts".into(), value: None })),
            "tray:history" => show_main(app, Some(crate::menu::MenuAction { action: "tab".into(), value: Some("history".into()) })),
            "tray:quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    icon.set_visible(visible)?;
    app.manage(TrayState { icon, history: Mutex::new(VecDeque::new()), last_menu: Mutex::new(0.0) });
    Ok(())
}

/// Shows the main window, building it again if it was closed to the menu bar,
/// then hands it `action` (a menu command such as "go to Alerts").
pub fn show_main(app: &AppHandle, action: Option<crate::menu::MenuAction>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        if let Some(a) = action {
            let _ = app.emit_to("main", "menu", a);
        }
        return;
    }
    // A new page isn't listening yet, so the action rides along in the URL.
    let Some(config) = app.config().app.windows.iter().find(|w| w.label == "main").cloned() else { return };
    let mut config = config;
    if let Some(a) = action {
        let mut url = format!("index.html?action={}", encode(&a.action));
        if let Some(v) = a.value {
            url += &format!("&value={}", encode(&v));
        }
        config.url = tauri::WebviewUrl::App(url.into());
    }
    match tauri::WebviewWindowBuilder::from_config(app, &config).and_then(|b| b.build()) {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => log::warn!("open main window: {e}"),
    }
}

/// Percent-encodes everything but ASCII letters, digits, `-`, `_` and `:`.
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b':' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn set_visible(app: &AppHandle, visible: bool) {
    if let Some(t) = app.try_state::<TrayState>() {
        let _ = t.icon.set_visible(visible);
    }
}

/// Draws CPU history as bars, black on transparent (macOS tints template images).
fn render(history: &VecDeque<f64>) -> Image<'static> {
    let mut px = vec![0u8; (W * H * 4) as usize];
    let mut put = |x: u32, y: u32, a: u8| {
        let i = ((y * W + x) * 4) as usize;
        px[i + 3] = px[i + 3].max(a);
    };
    // Rounded outline box.
    for x in 1..W - 1 {
        put(x, 2, 140);
        put(x, H - 3, 140);
    }
    for y in 3..H - 3 {
        put(0, y, 140);
        put(W - 1, y, 140);
    }
    let inner_h = (H - 8) as f64;
    let bar_w = 2u32;
    let gap = 1u32;
    for (i, v) in history.iter().rev().take(BARS).enumerate() {
        let x0 = W - 3 - (i as u32) * (bar_w + gap) - bar_w;
        let h = ((v / 100.0).clamp(0.0, 1.0) * inner_h).round().max(1.0) as u32;
        for x in x0..x0 + bar_w {
            for y in (H - 4 - h)..(H - 4) {
                put(x, y, 255);
            }
        }
    }
    Image::new_owned(px, W, H)
}

pub fn update(app: &AppHandle, shared: &Arc<Shared>, live: &Live) {
    let Some(t) = app.try_state::<TrayState>() else { return };
    let cpu = live.system.cpu_user + live.system.cpu_system;
    let img = {
        let Ok(mut h) = t.history.lock() else { return };
        h.push_back(cpu);
        while h.len() > BARS {
            h.pop_front();
        }
        render(&h)
    };
    let _ = t.icon.set_icon_templated(Some(img));

    // Rebuild the menu text at most every 5 seconds.
    let Ok(mut last) = t.last_menu.lock() else { return };
    if live.at - *last < 5.0 {
        return;
    }
    *last = live.at;
    let mut rows: Vec<_> = live.rows.iter().filter(|r| r.cpu_pct.unwrap_or(0.0) >= 1.0).collect();
    rows.sort_by(|a, b| b.cpu_pct.unwrap_or(0.0).total_cmp(&a.cpu_pct.unwrap_or(0.0)));
    let mem_pct = if live.system.mem_total > 0 { 100.0 * live.system.mem_used as f64 / live.system.mem_total as f64 } else { 0.0 };
    let temp = live.sensors.cpu_temp_c.map(|t| format!(" · {t:.0}°C")).unwrap_or_default();
    let build = || -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
        let mut m = MenuBuilder::new(app)
            .item(&MenuItemBuilder::with_id("tray:summary", format!("CPU {cpu:.0}% · Memory {mem_pct:.0}%{temp}")).enabled(false).build(app)?)
            .separator();
        if rows.is_empty() {
            m = m.item(&MenuItemBuilder::with_id("tray:none", "Nothing is busy").enabled(false).build(app)?);
        }
        for r in rows.iter().take(5) {
            m = m.item(
                &MenuItemBuilder::with_id(format!("tray:p{}", r.pid), format!("{} — {:.0}%", r.name, r.cpu_pct.unwrap_or(0.0)))
                    .enabled(false)
                    .build(app)?,
            );
        }
        let alerts = shared.unread_alerts.lock().map(|n| *n).unwrap_or(0);
        let alerts_label = match alerts {
            0 => "No New Alerts".to_string(),
            1 => "1 New Alert…".to_string(),
            n => format!("{n} New Alerts…"),
        };
        m.separator()
            .item(&MenuItemBuilder::with_id("tray:alerts", alerts_label).enabled(alerts > 0).build(app)?)
            .item(&MenuItemBuilder::with_id("tray:history", "What Happened Today?").build(app)?)
            .separator()
            .item(&MenuItemBuilder::with_id("tray:open", "Open Vigil").build(app)?)
            .item(&MenuItemBuilder::with_id("tray:quit", "Quit Vigil").build(app)?)
            .build()
    };
    if let Ok(menu) = build() {
        let _ = t.icon.set_menu(Some(menu));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn encodes_actions_for_the_url() {
        assert_eq!(super::encode("proc:signal:9"), "proc:signal:9");
        assert_eq!(super::encode("a b&c"), "a%20b%26c");
    }

    #[test]
    fn renders_bars() {
        let h: std::collections::VecDeque<f64> = [0.0, 50.0, 100.0].into_iter().collect();
        let img = super::render(&h);
        assert_eq!(img.width(), super::W);
        let filled = img.rgba().chunks(4).filter(|p| p[3] == 255).count();
        assert!(filled > 20);
    }
}

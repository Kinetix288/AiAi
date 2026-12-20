use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::paths::PortablePaths;

pub const DASHBOARD_LABEL: &str = "dashboard";

/// Opens or focuses the on-demand Dashboard WebView2 window.
/// Matte solid dark anodized chassis (#121316), frameless with native Windows 11 shadow & resize handles.
/// Uses hidden creation + `dashboard_ready` reveal (with 1500 ms fallback timer) to prevent white flash.
/// On close, the window is destroyed completely so `msedgewebview2.exe` exits and idle RAM returns to ~10-15 MB.
pub fn open_or_focus_dashboard(app: &AppHandle, paths: &PortablePaths) {
    if let Some(win) = app.get_webview_window(DASHBOARD_LABEL) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }

    let _ = std::fs::create_dir_all(&paths.webview_data_dir);

    let builder = WebviewWindowBuilder::new(
        app,
        DASHBOARD_LABEL,
        WebviewUrl::App("index.html".into()),
    )
    .title("AIAI Launcher")
    .inner_size(1180.0, 780.0)
    .min_inner_size(980.0, 660.0)
    .resizable(true)
    .decorations(false)
    .shadow(true)
    .center()
    .visible(false)
    .transparent(false)
    .background_color(tauri::window::Color(18, 19, 22, 255))
    .data_directory(paths.webview_data_dir.clone());

    if builder.build().is_ok() {
        // 1500 ms Rust fallback timer so the window can never stay stuck hidden
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            if let Some(w) = app_clone.get_webview_window(DASHBOARD_LABEL) {
                if !w.is_visible().unwrap_or(true) {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
        });
    }
}

/// Invoked by the React frontend inside `requestAnimationFrame` once mounted.
pub fn reveal_dashboard(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(DASHBOARD_LABEL) {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

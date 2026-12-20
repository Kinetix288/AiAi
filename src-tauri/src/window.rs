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

    #[derive(serde::Serialize, serde::Deserialize, Clone, Copy)]
    struct Bounds {
        width: f64,
        height: f64,
        maximized: bool,
    }
    let path = paths.window_state.clone();
    let mut state: Bounds = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Bounds {
            width: 1340.,
            height: 860.,
            maximized: false,
        });
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let (mw, mh) = monitor
        .as_ref()
        .map(|m| {
            let a = m.work_area();
            (
                a.size.width as f64 / m.scale_factor(),
                a.size.height as f64 / m.scale_factor(),
            )
        })
        .unwrap_or((1340., 860.));
    state.width = state.width.max(1040.).min(mw);
    state.height = state.height.max(700.).min(mh);
    let builder =
        WebviewWindowBuilder::new(app, DASHBOARD_LABEL, WebviewUrl::App("index.html".into()))
            .title("AIAI Launcher")
            .inner_size(state.width, state.height)
            .maximized(state.maximized)
            .min_inner_size(1040_f64.min(mw), 700_f64.min(mh))
            .resizable(true)
            .decorations(false)
            .shadow(true)
            .center()
            .visible(false)
            .transparent(false)
            .background_color(tauri::window::Color(18, 19, 22, 255))
            .data_directory(paths.webview_data_dir.clone());

    if let Ok(win) = builder.build() {
        if let Some(m) = monitor.filter(|_| !state.maximized) {
            let a = m.work_area();
            let scale = m.scale_factor();
            let _ = win.set_position(tauri::PhysicalPosition::new(
                a.position.x + (a.size.width as i32 - (state.width * scale) as i32) / 2,
                a.position.y + (a.size.height as i32 - (state.height * scale) as i32) / 2,
            ));
        }
        let handle = app.clone();
        let guard_paths = paths.clone();
        let last = std::sync::Mutex::new(state);
        win.on_window_event(move |event| {
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::CloseRequested { .. }
            ) {
                if let Some(win) = handle.get_webview_window(DASHBOARD_LABEL) {
                    if win.is_minimized().unwrap_or(true) {
                        return;
                    }
                    let mut b = last.lock().unwrap();
                    b.maximized = win.is_maximized().unwrap_or(false);
                    if !b.maximized {
                        if let Ok(size) = win.inner_size() {
                            let size = size.to_logical::<f64>(win.scale_factor().unwrap_or(1.));
                            b.width = size.width;
                            b.height = size.height;
                        }
                    }
                    if guard_paths.check_write(&path).is_ok() {
                        if let Ok(data) = serde_json::to_vec(&*b) {
                            let _ = std::fs::write(&path, data);
                        }
                    }
                }
            }
        });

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

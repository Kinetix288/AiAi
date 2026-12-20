use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::paths::PortablePaths;
use crate::server::ServerManager;

pub const DASHBOARD_LABEL: &str = "dashboard";

/// Single source of truth for the 100% (scale 1.0) logical dashboard size and minimums.
pub const BASE_WIDTH: f64 = 1340.0;
pub const BASE_HEIGHT: f64 = 860.0;
pub const BASE_MIN_WIDTH: f64 = 1040.0;
pub const BASE_MIN_HEIGHT: f64 = 700.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowGeometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy)]
struct Bounds {
    width: f64,
    height: f64,
    maximized: bool,
    #[serde(default)]
    scale: Option<u8>,
}

/// Computes the proportional logical target size, minimum size, and clamped position
/// within `work_area`. Never exceeds the available work area and never maximizes.
pub fn compute_scaled_window_bounds(
    scale_factor_ui: f64,
    work_area: WorkArea,
    current_pos: Option<(f64, f64)>,
) -> WindowGeometry {
    let scale = if scale_factor_ui.is_finite() && scale_factor_ui > 0.0 {
        scale_factor_ui
    } else {
        1.0
    };
    let max_w = work_area.width.max(1.0);
    let max_h = work_area.height.max(1.0);

    let width = (BASE_WIDTH * scale).min(max_w).round();
    let height = (BASE_HEIGHT * scale).min(max_h).round();
    let min_width = (BASE_MIN_WIDTH * scale).min(max_w).min(width).round();
    let min_height = (BASE_MIN_HEIGHT * scale).min(max_h).min(height).round();

    let min_x = work_area.x;
    let min_y = work_area.y;
    let max_x = work_area.x + (max_w - width).max(0.0);
    let max_y = work_area.y + (max_h - height).max(0.0);

    let (x, y) = match current_pos {
        Some((cx, cy)) => (cx.clamp(min_x, max_x).round(), cy.clamp(min_y, max_y).round()),
        None => (
            (work_area.x + (max_w - width) / 2.0).clamp(min_x, max_x).round(),
            (work_area.y + (max_h - height) / 2.0).clamp(min_y, max_y).round(),
        ),
    };

    WindowGeometry {
        x,
        y,
        width,
        height,
        min_width,
        min_height,
    }
}

fn logical_work_area(monitor: &tauri::Monitor) -> WorkArea {
    let a = monitor.work_area();
    let sf = monitor.scale_factor().max(0.5);
    WorkArea {
        x: a.position.x as f64 / sf,
        y: a.position.y as f64 / sf,
        width: a.size.width as f64 / sf,
        height: a.size.height as f64 / sf,
    }
}

fn save_window_state(paths: &PortablePaths, bounds: &Bounds) {
    if paths.check_write(&paths.window_state).is_ok() {
        if let Ok(data) = serde_json::to_vec(bounds) {
            let _ = std::fs::write(&paths.window_state, data);
        }
    }
}

/// Resizes the open dashboard window proportionally to `scale` (percent, e.g. 100 / 110 / 125),
/// clamping target size, minimum size, and position to the current monitor's work area.
#[tauri::command]
pub fn apply_window_scale(app: AppHandle, scale: u8) -> Result<(), String> {
    if !matches!(scale, 100 | 110 | 125) {
        return Err("Unsupported UI scale".into());
    }
    let Some(win) = app.get_webview_window(DASHBOARD_LABEL) else {
        return Ok(());
    };
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten());
    let work_area = monitor
        .as_ref()
        .map(logical_work_area)
        .unwrap_or(WorkArea {
            x: 0.0,
            y: 0.0,
            width: BASE_WIDTH * (scale as f64 / 100.0),
            height: BASE_HEIGHT * (scale as f64 / 100.0),
        });
    let dpi = monitor
        .as_ref()
        .map(|m| m.scale_factor())
        .or_else(|| win.scale_factor().ok())
        .unwrap_or(1.0)
        .max(0.5);

    let current_pos = win
        .outer_position()
        .ok()
        .map(|p| (p.x as f64 / dpi, p.y as f64 / dpi));
    let geom = compute_scaled_window_bounds(scale as f64 / 100.0, work_area, current_pos);

    let _ = win.set_min_size(Some(tauri::LogicalSize::new(geom.min_width, geom.min_height)));

    let is_max = win.is_maximized().unwrap_or(false);
    let is_min = win.is_minimized().unwrap_or(false);
    if !is_max && !is_min {
        let _ = win.set_size(tauri::LogicalSize::new(geom.width, geom.height));
        if current_pos.is_some_and(|(cx, cy)| {
            (cx - geom.x).abs() > 0.5 || (cy - geom.y).abs() > 0.5
        }) {
            let _ = win.set_position(tauri::LogicalPosition::new(geom.x, geom.y));
        }
    }

    if let Some(mgr) = app.try_state::<Arc<ServerManager>>() {
        let updated = Bounds {
            width: geom.width,
            height: geom.height,
            maximized: is_max,
            scale: Some(scale),
        };
        save_window_state(&mgr.paths, &updated);
    }

    Ok(())
}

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

    let active_scale = app
        .try_state::<Arc<ServerManager>>()
        .map(|mgr| mgr.config_clone().ui.scale)
        .filter(|s| matches!(s, 100 | 110 | 125))
        .unwrap_or(100);

    let path = paths.window_state.clone();
    let mut state: Bounds = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Bounds {
            width: BASE_WIDTH,
            height: BASE_HEIGHT,
            maximized: false,
            scale: None,
        });
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let work_area = monitor
        .as_ref()
        .map(logical_work_area)
        .unwrap_or(WorkArea {
            x: 0.0,
            y: 0.0,
            width: BASE_WIDTH * (active_scale as f64 / 100.0),
            height: BASE_HEIGHT * (active_scale as f64 / 100.0),
        });
    let scaled = compute_scaled_window_bounds(active_scale as f64 / 100.0, work_area, None);

    // Apply proportional size when the saved scale is absent or changed;
    // otherwise preserve the user's manually resized dimensions.
    if state.scale != Some(active_scale) {
        state.width = scaled.width;
        state.height = scaled.height;
        state.scale = Some(active_scale);
    } else {
        state.width = state.width.max(scaled.min_width).min(work_area.width);
        state.height = state.height.max(scaled.min_height).min(work_area.height);
    }

    let builder =
        WebviewWindowBuilder::new(app, DASHBOARD_LABEL, WebviewUrl::App("index.html".into()))
            .title("AIAI Launcher")
            .inner_size(state.width, state.height)
            .maximized(state.maximized)
            .min_inner_size(scaled.min_width, scaled.min_height)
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
            let sf = m.scale_factor();
            let _ = win.set_position(tauri::PhysicalPosition::new(
                a.position.x + (a.size.width as i32 - (state.width * sf) as i32) / 2,
                a.position.y + (a.size.height as i32 - (state.height * sf) as i32) / 2,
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
                    save_window_state(&guard_paths, &b);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn wa(x: f64, y: f64, width: f64, height: f64) -> WorkArea {
        WorkArea { x, y, width, height }
    }

    #[test]
    fn scales_baseline_up_and_down_proportionally() {
        let area = wa(0.0, 0.0, 2560.0, 1400.0);

        let g100 = compute_scaled_window_bounds(1.0, area, None);
        assert_eq!((g100.width, g100.height), (BASE_WIDTH, BASE_HEIGHT));
        assert_eq!((g100.min_width, g100.min_height), (BASE_MIN_WIDTH, BASE_MIN_HEIGHT));

        let g125 = compute_scaled_window_bounds(1.25, area, None);
        assert_eq!((g125.width, g125.height), (1675.0, 1075.0));
        assert_eq!((g125.min_width, g125.min_height), (1300.0, 875.0));

        let g080 = compute_scaled_window_bounds(0.8, area, None);
        assert_eq!((g080.width, g080.height), (1072.0, 688.0));
        assert_eq!((g080.min_width, g080.min_height), (832.0, 560.0));
    }

    #[test]
    fn clamps_target_and_min_size_to_small_work_area() {
        let small = wa(0.0, 0.0, 1280.0, 680.0);
        let g = compute_scaled_window_bounds(1.25, small, None);
        assert_eq!(g.width, 1280.0);
        assert_eq!(g.height, 680.0);
        assert!(g.min_width <= g.width && g.min_width <= small.width);
        assert!(g.min_height <= g.height && g.min_height <= small.height);
        assert_eq!((g.x, g.y), (0.0, 0.0));
    }

    #[test]
    fn nudges_window_inside_work_area_edges() {
        let area = wa(100.0, 50.0, 1920.0, 1040.0);
        // Past right and bottom edges
        let g_rb = compute_scaled_window_bounds(1.1, area, Some((900.0, 500.0)));
        assert_eq!(g_rb.x + g_rb.width, area.x + area.width);
        assert_eq!(g_rb.y + g_rb.height, area.y + area.height);
        // Past left and top edges
        let g_lt = compute_scaled_window_bounds(1.0, area, Some((-50.0, -20.0)));
        assert_eq!(g_lt.x, area.x);
        assert_eq!(g_lt.y, area.y);
    }
}

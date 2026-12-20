use std::sync::atomic::Ordering;
use std::sync::Arc;

use tauri::menu::{CheckMenuItem, Menu, MenuBuilder, MenuItem, PredefinedMenuItem, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::icons::{self, ServerStateKind};
use crate::server::{ServerManager, ServerSnapshot};
use crate::win32_process;
use crate::window;

pub const TRAY_ID: &str = "aiai-tray";

pub fn setup_tray(app: &AppHandle, snapshot: &ServerSnapshot) -> Result<(), String> {
    let menu = build_tray_menu(app, snapshot)?;
    let icon = icons::tray_icon_for_state(snapshot.status);
    let tooltip = format!(
        "AIAI Launcher — {} ({})",
        snapshot.active_model_name,
        snapshot.status.label()
    );

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                let mgr = app.state::<Arc<ServerManager>>();
                window::open_or_focus_dashboard(app, &mgr.paths);
            }
        })
        .on_menu_event(|app, event| {
            handle_menu_event(app, event.id().as_ref());
        })
        .build(app)
        .map_err(|e| format!("Failed to build tray icon: {}", e))?;

    Ok(())
}

pub fn refresh_tray(app: &AppHandle, snapshot: &ServerSnapshot) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };

    let _ = tray.set_icon(Some(icons::tray_icon_for_state(snapshot.status)));
    let tooltip = format!(
        "AIAI Launcher — {} ({})",
        snapshot.active_model_name,
        snapshot.status.label()
    );
    let _ = tray.set_tooltip(Some(tooltip));

    if let Ok(menu) = build_tray_menu(app, snapshot) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn build_tray_menu(app: &AppHandle, snap: &ServerSnapshot) -> Result<Menu<tauri::Wry>, String> {
    let open_web_ui = MenuItem::with_id(app, "open_web_ui", "Open Web UI", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let open_dashboard =
        MenuItem::with_id(app, "open_dashboard", "Open Dashboard", true, None::<&str>)
            .map_err(|e| e.to_string())?;

    // Switch Model submenu
    let mut model_sub_builder = SubmenuBuilder::new(app, "Switch Model");
    for m in &snap.models {
        let gib = m.total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let label = if m.total_bytes > 0 {
            format!("{} ({:.1} GiB)", m.display_name, gib)
        } else {
            m.display_name.clone()
        };
        let item = CheckMenuItem::with_id(
            app,
            format!("model::{}", m.id),
            label,
            true,
            m.id == snap.active_model_id,
            None::<&str>,
        )
        .map_err(|e| e.to_string())?;
        model_sub_builder = model_sub_builder.item(&item);
    }
    let model_submenu = model_sub_builder.build().map_err(|e| e.to_string())?;

    // Preset submenu
    let active_presets = snap
        .models
        .iter()
        .find(|m| m.id == snap.active_model_id)
        .map(|m| m.presets.clone())
        .unwrap_or_else(|| vec![snap.active_preset.clone()]);

    let mut preset_sub_builder = SubmenuBuilder::new(app, "Preset");
    for p in &active_presets {
        let label = format_preset_label(p);
        let item = CheckMenuItem::with_id(
            app,
            format!("preset::{}", p),
            label,
            true,
            *p == snap.active_preset,
            None::<&str>,
        )
        .map_err(|e| e.to_string())?;
        preset_sub_builder = preset_sub_builder.item(&item);
    }
    let preset_submenu = preset_sub_builder.build().map_err(|e| e.to_string())?;

    // Disabled status readout line
    let status_text = format!(
        "{} • {} • {}:{}",
        snap.active_model_name,
        snap.status.label(),
        snap.host,
        snap.port
    );
    let status_item = MenuItem::with_id(app, "status_line", status_text, false, None::<&str>)
        .map_err(|e| e.to_string())?;

    let mut builder = MenuBuilder::new(app)
        .item(&open_web_ui)
        .item(&open_dashboard)
        .item(&PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?)
        .item(&model_submenu)
        .item(&preset_submenu)
        .item(&status_item)
        .item(&PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?);

    // Contextual lifecycle item
    match snap.status {
        ServerStateKind::Loading => {
            let cancel = MenuItem::with_id(
                app,
                "cancel_load",
                "Cancel Load (Force-Kill)",
                true,
                None::<&str>,
            )
            .map_err(|e| e.to_string())?;
            builder = builder.item(&cancel);
        }
        ServerStateKind::Ready | ServerStateKind::Generating => {
            let unload = MenuItem::with_id(
                app,
                "unload_server",
                "Unload Model (Sleep)",
                true,
                None::<&str>,
            )
            .map_err(|e| e.to_string())?;
            builder = builder.item(&unload);
        }
        ServerStateKind::Sleeping | ServerStateKind::Error => {
            let wake = MenuItem::with_id(app, "wake_server", "Wake / Load Model", true, None::<&str>)
                .map_err(|e| e.to_string())?;
            builder = builder.item(&wake);
        }
    }

    let restart = MenuItem::with_id(app, "restart_server", "Restart Server", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    builder = builder.item(&restart);

    if snap.status == ServerStateKind::Error {
        let fallback = MenuItem::with_id(
            app,
            "restart_fallback",
            "Restart with Safe Fallback",
            true,
            None::<&str>,
        )
        .map_err(|e| e.to_string())?;
        builder = builder.item(&fallback);
    }

    let toggle_lan = CheckMenuItem::with_id(
        app,
        "toggle_lan",
        "LAN Mode (0.0.0.0)",
        true,
        snap.lan_mode,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let run_speed_test = MenuItem::with_id(
        app,
        "run_speed_test",
        if snap.benchmark_running {
            "Running Speed Test..."
        } else {
            "Run Speed Test"
        },
        snap.status == ServerStateKind::Ready && !snap.benchmark_running,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let check_updates =
        MenuItem::with_id(app, "check_updates", "Check for Updates", true, None::<&str>)
            .map_err(|e| e.to_string())?;
    let edit_config =
        MenuItem::with_id(app, "edit_config", "Edit config.toml", true, None::<&str>)
            .map_err(|e| e.to_string())?;
    let reload_config =
        MenuItem::with_id(app, "reload_config", "Reload Config", true, None::<&str>)
            .map_err(|e| e.to_string())?;
    let open_logs =
        MenuItem::with_id(app, "open_logs", "Open Logs Folder", true, None::<&str>)
            .map_err(|e| e.to_string())?;
    let toggle_autostart = CheckMenuItem::with_id(
        app,
        "toggle_autostart",
        "Start Dormant with Windows",
        true,
        snap.autostart_enabled,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)
        .map_err(|e| e.to_string())?;

    builder = builder
        .item(&PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?)
        .item(&toggle_lan)
        .item(&run_speed_test)
        .item(&check_updates)
        .item(&edit_config)
        .item(&reload_config)
        .item(&open_logs)
        .item(&toggle_autostart)
        .item(&PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?)
        .item(&quit);

    builder.build().map_err(|e| e.to_string())
}

fn format_preset_label(raw: &str) -> String {
    raw.split(['_', '-'])
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn handle_menu_event(app: &AppHandle, id: &str) {
    let mgr = Arc::clone(&app.state::<Arc<ServerManager>>());
    let app_handle = app.clone();

    if let Some(model_id) = id.strip_prefix("model::") {
        let model_id = model_id.to_string();
        tauri::async_runtime::spawn(async move {
            let _ = mgr.switch_model(app_handle, model_id).await;
        });
        return;
    }

    if let Some(preset_name) = id.strip_prefix("preset::") {
        let preset_name = preset_name.to_string();
        tauri::async_runtime::spawn(async move {
            let _ = mgr.switch_preset(app_handle, preset_name).await;
        });
        return;
    }

    match id {
        "open_web_ui" => {
            tauri::async_runtime::spawn(async move {
                let _ = mgr.open_web_ui_or_wake(app_handle).await;
            });
        }
        "open_dashboard" => {
            window::open_or_focus_dashboard(&app_handle, &mgr.paths);
        }
        "cancel_load" => {
            tauri::async_runtime::spawn(async move {
                mgr.cancel_load(&app_handle).await;
            });
        }
        "unload_server" => {
            tauri::async_runtime::spawn(async move {
                mgr.unload_with_note(&app_handle, Some("Unloaded by user".to_string()))
                    .await;
            });
        }
        "wake_server" => {
            tauri::async_runtime::spawn(async move {
                let _ = mgr.start_server(app_handle, false, false).await;
            });
        }
        "restart_server" => {
            tauri::async_runtime::spawn(async move {
                let _ = mgr.start_server(app_handle, false, false).await;
            });
        }
        "restart_fallback" => {
            tauri::async_runtime::spawn(async move {
                let _ = mgr.start_server(app_handle, false, true).await;
            });
        }
        "toggle_lan" => {
            tauri::async_runtime::spawn(async move {
                let _ = mgr.toggle_lan_mode(app_handle).await;
            });
        }
        "run_speed_test" => {
            tauri::async_runtime::spawn(async move {
                use tauri_plugin_notification::NotificationExt;
                match mgr.run_speed_test(app_handle.clone()).await {
                    Ok(res) => {
                        let mtp = res
                            .draft_acceptance_rate
                            .map(|r| format!(" • MTP {:.1}%", r))
                            .unwrap_or_default();
                        let _ = app_handle
                            .notification()
                            .builder()
                            .title("AIAI Launcher — Speed Test")
                            .body(format!(
                                "Gen: {:.1} tok/s • Prefill: {:.0} tok/s{}",
                                res.predicted_per_second, res.prompt_per_second, mtp
                            ))
                            .show();
                    }
                    Err(e) => {
                        let _ = app_handle
                            .notification()
                            .builder()
                            .title("AIAI Launcher — Speed Test Failed")
                            .body(e)
                            .show();
                    }
                }
            });
        }
        "check_updates" => {
            tauri::async_runtime::spawn(async move {
                mgr.check_updates_now(app_handle).await;
            });
        }
        "edit_config" => {
            let _ = win32_process::open_path_in_shell(&mgr.paths.config_path);
        }
        "reload_config" => {
            if let Ok(Some(new_hotkey)) = mgr.reload_config(&app_handle) {
                let _ = crate::register_global_hotkey(&app_handle, &new_hotkey);
            }
        }
        "open_logs" => {
            let cfg = mgr.config_clone();
            let logs_dir = mgr.paths.resolve_path(&cfg.general.logs_dir);
            let _ = std::fs::create_dir_all(&logs_dir);
            let _ = win32_process::open_path_in_shell(&logs_dir);
        }
        "toggle_autostart" => {
            let _ = mgr.toggle_autostart(&app_handle);
        }
        "quit" => {
            mgr.is_quitting.store(true, Ordering::SeqCst);
            mgr.force_kill_sync();
            app_handle.exit(0);
        }
        _ => {}
    }
}

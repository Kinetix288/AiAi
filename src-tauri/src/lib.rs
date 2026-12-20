pub mod benchmark;
pub mod config;
pub mod defender;
pub mod dxgi;
pub mod hf_importer;
pub mod icons;
pub mod logs;
pub mod models;
pub mod paths;
pub mod rocm_updater;
pub mod server;
pub mod single_instance;
pub mod storage;
pub mod telemetry;
pub mod tray;
pub mod updates;
pub mod win32_process;
pub mod window;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use tauri::{AppHandle, Manager, RunEvent, State};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::benchmark::BenchmarkResult;
use crate::config::{AppConfig, ModelConfig, StartupMode};
use crate::defender::DefenderCheckResult;
use crate::hf_importer::{HfQuantEntry, HfRepoInspection};
use crate::logs::LogTailChunk;
use crate::paths::PortablePaths;
use crate::server::{ServerManager, ServerSnapshot};
use crate::single_instance::SingleInstanceGuard;
use crate::storage::{ClearCacheResult, StorageOverview};
use crate::telemetry::TelemetrySnapshot;

pub fn register_global_hotkey(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let trimmed = hotkey.trim();
    if !trimmed.is_empty() {
        gs.register(trimmed)
            .map_err(|e| format!("Failed to register global hotkey '{}': {}", trimmed, e))?;
    }
    Ok(())
}

#[tauri::command]
fn dashboard_ready(app: AppHandle) {
    window::reveal_dashboard(&app);
}

#[tauri::command]
fn get_snapshot(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> ServerSnapshot {
    mgr.snapshot(&app)
}

#[tauri::command]
async fn open_web_ui(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.open_web_ui_or_wake(app).await
}

#[tauri::command]
async fn wake_or_load(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.start_server(app, false, false).await
}

#[tauri::command]
async fn cancel_load(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    mgr.cancel_load(&app).await;
    Ok(())
}

#[tauri::command]
async fn unload_server(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    mgr.unload_with_note(&app, Some("Unloaded by user".to_string()))
        .await;
    Ok(())
}

#[tauri::command]
async fn restart_server(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.start_server(app, false, false).await
}

#[tauri::command]
async fn restart_with_fallback(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.start_server(app, false, true).await
}

#[tauri::command]
async fn switch_model(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    model_id: String,
) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.switch_model(app, model_id).await
}

#[tauri::command]
async fn switch_preset(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    preset_name: String,
) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.switch_preset(app, preset_name).await
}

#[tauri::command]
async fn toggle_lan_mode(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.toggle_lan_mode(app).await
}

#[tauri::command]
fn toggle_browser_app_mode(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<(), String> {
    mgr.toggle_browser_app_mode(&app)
}

#[tauri::command]
fn toggle_autostart(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> Result<bool, String> {
    mgr.toggle_autostart(&app)
}

#[tauri::command]
fn set_startup_mode(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    mode: StartupMode,
) -> Result<(), String> {
    mgr.set_startup_mode(&app, mode)
}

#[tauri::command]
async fn toggle_kv_cache_persistence(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.toggle_kv_cache_persistence(app).await
}

#[tauri::command]
async fn check_defender_exclusion(
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<DefenderCheckResult, String> {
    let mgr = Arc::clone(&mgr);
    Ok(mgr.check_defender_exclusion().await)
}

#[tauri::command]
fn dismiss_defender_check(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<(), String> {
    mgr.dismiss_defender_check(&app)
}

#[tauri::command]
async fn poll_telemetry(
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<Option<TelemetrySnapshot>, String> {
    let mgr = Arc::clone(&mgr);
    Ok(mgr.poll_telemetry().await)
}

#[tauri::command]
async fn run_speed_test(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<BenchmarkResult, String> {
    let mgr = Arc::clone(&mgr);
    mgr.run_speed_test(app).await
}

#[tauri::command]
async fn update_rocm_runtime(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.update_rocm_runtime(app).await
}

#[tauri::command]
fn read_active_log_tail(
    mgr: State<'_, Arc<ServerManager>>,
    stream: String,
    offset: u64,
) -> LogTailChunk {
    mgr.read_active_log_tail(&stream, offset)
}

#[tauri::command]
async fn get_debug_summary(mgr: State<'_, Arc<ServerManager>>) -> Result<String, String> {
    let mgr = Arc::clone(&mgr);
    Ok(mgr.build_debug_summary().await)
}

#[tauri::command]
async fn check_updates_now(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.check_updates_now(app).await;
    Ok(())
}

#[tauri::command]
fn edit_config_file(mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    win32_process::open_path_in_shell(&mgr.paths.config_path)
}

#[tauri::command]
fn reload_config_file(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    if let Some(new_hotkey) = mgr.reload_config(&app)? {
        let _ = register_global_hotkey(&app, &new_hotkey);
    }
    Ok(())
}

#[tauri::command]
fn open_logs_folder(mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    let cfg = mgr.config_clone();
    let logs_dir = mgr.paths.resolve_path(&cfg.general.logs_dir);
    let _ = std::fs::create_dir_all(&logs_dir);
    win32_process::open_path_in_shell(&logs_dir)
}

// --- Phase 3 IPC Commands ---

#[tauri::command]
async fn inspect_hf_repo(
    mgr: State<'_, Arc<ServerManager>>,
    repo_input: String,
) -> Result<HfRepoInspection, String> {
    let mgr = Arc::clone(&mgr);
    mgr.inspect_hf_repo(repo_input).await
}

#[tauri::command]
async fn start_hf_import(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    repo_id: String,
    quant: HfQuantEntry,
    custom_slug: Option<String>,
) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.start_hf_import(app, repo_id, quant, custom_slug).await
}

#[tauri::command]
fn cancel_hf_import(
    mgr: State<'_, Arc<ServerManager>>,
    cleanup_parts: bool,
) -> Result<(), String> {
    mgr.cancel_hf_import(cleanup_parts)
}

#[tauri::command]
fn get_model_profile(
    mgr: State<'_, Arc<ServerManager>>,
    model_id: String,
) -> Result<ModelConfig, String> {
    mgr.get_model_profile(&model_id)
}

#[tauri::command]
fn save_model_profile(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    model_id: String,
    profile: ModelConfig,
) -> Result<(), String> {
    mgr.save_model_profile(&app, model_id, profile)
}

#[tauri::command]
async fn pick_gguf_file(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<Option<String>, String> {
    let hwnd = app
        .get_webview_window(window::DASHBOARD_LABEL)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    let models_dir = {
        let cfg = mgr.config_clone();
        mgr.paths.resolve_path(&cfg.general.models_dir)
    };
    tokio::task::spawn_blocking(move || win32_process::pick_gguf_file(hwnd, Some(&models_dir)))
        .await
        .map_err(|e| format!("File picker task panicked: {}", e))
}

#[tauri::command]
async fn list_running_apps() -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(win32_process::list_running_user_processes)
        .await
        .map_err(|e| format!("Process scan task panicked: {}", e))
}

#[tauri::command]
fn update_watchlist(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    watchlist: Vec<String>,
) -> Result<(), String> {
    mgr.update_watchlist(&app, watchlist)
}

#[tauri::command]
fn update_ergonomics(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    idle_unload_minutes: u64,
    global_hotkey: String,
) -> Result<(), String> {
    mgr.update_ergonomics(&app, idle_unload_minutes, global_hotkey)
}

#[tauri::command]
fn get_storage_overview(mgr: State<'_, Arc<ServerManager>>) -> StorageOverview {
    mgr.get_storage_overview()
}

#[tauri::command]
async fn delete_model(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    model_id: String,
) -> Result<u64, String> {
    let mgr = Arc::clone(&mgr);
    mgr.delete_model(app, model_id).await
}

#[tauri::command]
fn clear_kv_cache(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> ClearCacheResult {
    mgr.clear_kv_cache(&app)
}

pub fn run(
    paths: PortablePaths,
    config: AppConfig,
    single_instance_guard: SingleInstanceGuard,
    cli_dormant: bool,
) {
    let startup_mode = if cli_dormant {
        StartupMode::Dormant
    } else {
        config.general.startup_mode
    };
    let initial_hotkey = config.ergonomics.global_hotkey.clone();
    let manager = Arc::new(ServerManager::new(paths, config));
    let is_quitting = Arc::clone(&manager.is_quitting);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--dormant"]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        let mgr = Arc::clone(&app.state::<Arc<ServerManager>>());
                        let app_handle = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = mgr.open_web_ui_or_wake(app_handle).await;
                        });
                    }
                })
                .build(),
        )
        .manage(Arc::clone(&manager))
        .invoke_handler(tauri::generate_handler![
            dashboard_ready,
            get_snapshot,
            open_web_ui,
            wake_or_load,
            cancel_load,
            unload_server,
            restart_server,
            restart_with_fallback,
            switch_model,
            switch_preset,
            toggle_lan_mode,
            toggle_browser_app_mode,
            toggle_autostart,
            set_startup_mode,
            toggle_kv_cache_persistence,
            check_defender_exclusion,
            dismiss_defender_check,
            poll_telemetry,
            run_speed_test,
            update_rocm_runtime,
            read_active_log_tail,
            get_debug_summary,
            check_updates_now,
            edit_config_file,
            reload_config_file,
            open_logs_folder,
            inspect_hf_repo,
            start_hf_import,
            cancel_hf_import,
            get_model_profile,
            save_model_profile,
            pick_gguf_file,
            list_running_apps,
            update_watchlist,
            update_ergonomics,
            get_storage_overview,
            delete_model,
            clear_kv_cache,
        ])
        .setup(move |app| {
            let app_handle = app.handle().clone();
            let snap = manager.snapshot(&app_handle);
            tray::setup_tray(&app_handle, &snap)?;

            let _ = register_global_hotkey(&app_handle, &initial_hotkey);

            // Listen for Win32 wake events when user re-clicks pinned taskbar exe
            let wake_app = app_handle.clone();
            let wake_mgr = Arc::clone(&manager);
            single_instance_guard.spawn_wake_listener(move || {
                let mgr = Arc::clone(&wake_mgr);
                let app_h = wake_app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = mgr.open_web_ui_or_wake(app_h).await;
                });
            });

            // Clean Windows logoff/shutdown hygiene (works even while dormant in tray)
            let shutdown_mgr = Arc::clone(&manager);
            win32_process::spawn_shutdown_listener(move || {
                shutdown_mgr.force_kill_sync();
            });

            // Keep single_instance_guard alive for the lifetime of the app
            app.manage(single_instance_guard);

            match startup_mode {
                StartupMode::Dashboard => {
                    // Open Mica Dashboard immediately in Sleeping state (0 MB VRAM)
                    window::open_or_focus_dashboard(&app_handle, &manager.paths);
                }
                StartupMode::AutoLaunch => {
                    // Immediately boot llama-server.exe and open Web UI once /health == 200
                    let boot_mgr = Arc::clone(&manager);
                    let boot_app = app_handle.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = boot_mgr.start_server(boot_app, true, false).await;
                    });
                }
                StartupMode::Dormant => {
                    // Silent tray-only Sleeping mode (0 MB VRAM, 0 WebView2 RAM)
                }
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Failed to build AIAI Launcher Tauri application");

    app.run(move |app_handle, event| match event {
        RunEvent::ExitRequested { api, .. } => {
            if !is_quitting.load(Ordering::SeqCst) {
                // Keep tray daemon alive with 0 WebView2 windows (zero idle RAM)
                api.prevent_exit();
            }
        }
        RunEvent::Exit => {
            let mgr = app_handle.state::<Arc<ServerManager>>();
            mgr.force_kill_sync();
        }
        _ => {}
    });
}

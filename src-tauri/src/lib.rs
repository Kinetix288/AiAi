mod article;
pub mod benchmark;
pub mod config;
pub mod defender;
mod diagnostics;
pub mod dxgi;
mod evidence;
mod fast_download;
mod flag_codec;
pub mod gguf;
pub mod hf_importer;
pub mod icons;
mod launch;
pub mod logs;
pub mod mcp;
pub mod memory;
mod optimizer;
pub mod access;
mod shared_folders;
#[tauri::command]
fn profile_versions(mgr:State<'_,Arc<ServerManager>>,model_id:String)->Vec<(String,ModelConfig)>{
    mgr.revisions(&model_id)
}
#[tauri::command]
fn queue_restart(app:AppHandle,mgr:State<'_,Arc<ServerManager>>,enable:bool)->Result<(),String>{
    mgr.queue_restart(&app,enable)
}
#[tauri::command]
fn saved_evidence(mgr:State<'_,Arc<ServerManager>>,query:String)->Result<String,String>{
    evidence::recall(&mgr.paths,&query)
}
pub mod migration;
pub mod models;
pub mod paths;
mod ports;
mod queue;
mod recovery;
pub mod rocm_updater;
pub mod server;
pub mod single_instance;
pub mod storage;
pub mod telemetry;
pub mod tray;
pub mod updates;
pub mod vram_fit;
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
async fn toggle_lan_mode(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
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
    older: Option<String>,
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
) -> Result<(), String> {
    let mgr = Arc::clone(&mgr);
    mgr.update_rocm_runtime(app,older).await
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
    mgr.enqueue(app, repo_id, quant, custom_slug)
}

#[tauri::command]
fn cancel_hf_import(mgr: State<'_, Arc<ServerManager>>, cleanup_parts: bool) -> Result<(), String> {
    mgr.cancel_hf_import(cleanup_parts)
}

#[tauri::command]
fn recovered_profile(mgr: State<'_, Arc<ServerManager>>, model_id: String) -> Result<ModelConfig, String> {
    mgr.recovered_profile(&model_id)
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
        .map_err(|e| format!("File picker task panicked: {}", e))?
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
            memory::save_memory_plan,
            optimizer::optimize, profile_versions,queue_restart,saved_evidence,
            shared_folders::pick_shared_folder, access::notebook, access::test_endpoint, access::audit,
            memory::prompt_cache,
            mcp::get_searxng,
            mcp::set_searxng,
            mcp::check_search_tool, mcp::check_citation,
            mcp::registered_pc_tools,
            get_snapshot,
            open_web_ui,
            wake_or_load,
            cancel_load,
            unload_server,
            restart_server,
            restart_with_fallback,
            switch_free_port,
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
            cancel_generation,
            run_speed_test,
            export_benchmarks,
            update_rocm_runtime,
            read_active_log_tail,
            get_debug_summary,
            diagnostics::health_check,
            check_updates_now,
            edit_config_file,
            reload_config_file,
            open_logs_folder,
            inspect_hf_repo,
            start_hf_import,
            edit_queue,
            cancel_hf_import,
            get_model_profile,
            recovered_profile,
            save_model_profile,
            preview_command,
            launch::launch_help,
            estimate_vram_fit,
            fit_context_to_vram_cmd,
            preview_model_migration,
            start_model_migration,
            cancel_model_migration,
            preferences,
            window::apply_window_scale,
            local_model,
            model_update,
            hf_importer::search_hf,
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

#[tauri::command]
fn preferences(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    action: String,
    ui: Option<config::Ui>,
    downloads: Option<config::Downloads>,
    args: Option<Vec<String>>,
) -> Result<serde_json::Value, String> {
    let mut cfg = mgr.config_clone();
    let backup = mgr.paths.root.join("cache/config.backup.toml");
    match action.as_str() {
        "snapshot" => cfg.save_atomic(&backup)?,
        "restore" | "save" => {
            if action == "restore" {
                cfg = AppConfig::load_from_file(&backup)?;
            } else {
                cfg.ui = ui.ok_or("Missing UI settings")?;
                if !matches!(cfg.ui.scale, 100 | 110 | 125)
                    || !regex::Regex::new("^#[a-fA-F0-9]{6}$")
                        .unwrap()
                        .is_match(&cfg.ui.accent)
                {
                    return Err("Invalid appearance".into());
                }
                cfg.downloads = downloads.ok_or("Missing download settings")?;
                cfg.downloads.download_connections =
                    cfg.downloads.download_connections.clamp(1, 16);
                cfg.fallback.oom_extra_args = args.ok_or("Missing fallback")?;
            }
            mgr.paths.validate(&cfg)?;
            let prev_scale = mgr.config_clone().ui.scale;
            cfg.save_atomic(&mgr.paths.config_path)?;
            let new_scale = cfg.ui.scale;
            reload_config_file(app.clone(), mgr)?;
            if new_scale != prev_scale {
                let _ = window::apply_window_scale(app, new_scale);
            }
        }
        "get" => {}
        _ => return Err("Unknown action".into()),
    }
    Ok(
        serde_json::json!({"ui":cfg.ui,"downloads":cfg.downloads,"args":cfg.fallback.oom_extra_args}),
    )
}
#[tauri::command]
async fn local_model(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    path: String,
    mode: String,
) -> Result<String, String> {
    let mgr = Arc::clone(&mgr);
    tokio::task::spawn_blocking(move || {
        use std::{fs, path::PathBuf};
        let source = PathBuf::from(path);
        let name = source
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Invalid file")?
            .to_lowercase();
        if !source.is_file() || !name.ends_with(".gguf") || name.starts_with("mmproj") {
            return Err("Select a model GGUF".into());
        }
        let mut files = models::siblings(&source);
        let first = files.first().ok_or("Missing shards")?.clone();
        if let Some(c) = regex::Regex::new(r"-\d{5}-of-(\d{5})\.gguf$")
            .unwrap()
            .captures(&name)
        {
            if files.len() != c[1].parse::<usize>().unwrap_or_default() || !files.contains(&source) {
                return Err("Incomplete shard set".into());
            }
        }
        if mode == "link" {
            return mgr.link_local_model(&app, &first);
        }
        let projector = models::projector(&source);
        let description = format!(
            "{} shard(s) · {}",
            files.len(),
            projector.as_deref().unwrap_or("No projector")
        );
        if mode == "inspect" {
            return Ok(description);
        }
        let model_files = files.len();
        if let Some(p) = projector {
            files.push(p.into())
        }
        let cfg = mgr.config_clone();
        let root = mgr.paths.root.join("models");
        let slug = regex::Regex::new("[^a-z0-9]+")
            .unwrap()
            .replace_all(name.trim_end_matches(".gguf"), "-")
            .trim_matches('-')
            .to_string();
        if slug.is_empty() || cfg.models.contains_key(&slug) {
            return Err("Invalid or duplicate model ID".into());
        }
        let dest = root.join(&slug);
        mgr.paths.check_write(&dest)?;
        let target = match mode.as_str() {
            "copy" | "move" => {
                let portable = mgr.paths.root.canonicalize().map_err(|e| e.to_string())?;
                if mode == "move"
                    && cfg.models.values().any(|m| {
                        files.iter().any(|p| {
                            p.canonicalize().ok()
                                == mgr.paths.resolve_path(&m.model_path).canonicalize().ok()
                        })
                    })
                {
                    return Err("Cannot move a configured model".into());
                }
                if mode == "move"
                    && files
                        .iter()
                        .any(|f| !f.canonicalize().is_ok_and(|p| p.starts_with(&portable)))
                {
                    return Err("Use Copy or Link for external files.".into());
                }
                let size = files
                    .iter()
                    .try_fold(0u64, |sum, f| fs::metadata(f).map(|m| sum + m.len()))
                    .map_err(|e| e.to_string())?;
                if win32_process::get_disk_space(&root)
                    .map_err(|e| e.to_string())?
                    .free_bytes
                    < size
                {
                    return Err("Insufficient space".into());
                }
                fs::create_dir(&dest).map_err(|e| e.to_string())?;
                for file in &files {
                    let out = dest.join(file.file_name().unwrap());
                    fs::copy(file, &out).map_err(|e| e.to_string())?;
                    if mode == "move"
                        && updates::compute_sha256_streaming(file).map_err(|e| e.to_string())?
                            != updates::compute_sha256_streaming(&out).map_err(|e| e.to_string())?
                    {
                        return Err("Copy verification failed, originals kept".into());
                    }
                }
                dest.join(first.file_name().unwrap())
            }
            _ => return Err("Unknown mode".into()),
        };
        let mut profile = AppConfig::default_for_root(&mgr.paths.root)
            .models
            .into_values()
            .next()
            .unwrap();
        profile.alias = slug.clone();
        profile.display_name = slug.clone();
        profile.model_path = target.to_string_lossy().into_owned();
        profile.hf_repo.clear();
        mgr.save_model_profile(&app, slug.clone(), profile)?;
        if mode == "move" {
            // The projector can be shared by sibling models. Keep its original.
            for file in files.into_iter().take(model_files) {
                fs::remove_file(file).map_err(|e| e.to_string())?
            }
            mgr.reload_config(&app)?;
        }
        Ok(slug)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn model_update(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    model_id: String,
    apply: bool,
) -> Result<serde_json::Value, String> {
    mgr.update_shards(&app, &model_id, apply).await
}

#[tauri::command]
fn preview_command(
    mgr: State<'_, Arc<ServerManager>>,
    profile: Option<ModelConfig>,
    preset: Option<String>,
    fallback: Option<Vec<String>>,
) -> Result<Vec<String>, String> {
    let mut cfg = mgr.config_clone();
    let model = match profile {
        Some(p) => p,
        None => mgr.get_model_profile(&cfg.active.model)?,
    };
    let use_fallback = fallback.is_some();
    if let Some(args) = fallback {
        cfg.fallback.oom_extra_args = args
    }
    let args = server::assemble_server_args(
        &cfg,
        &model,
        preset.as_deref().unwrap_or(&cfg.active.preset),
        use_fallback,
        &mgr.paths,
    );
    let mut result = vec![cfg.general.server_exe.clone()];
    result.extend(server::redact_cli_args_with_config(&args, &cfg));
    Ok(result)
}

#[tauri::command]
async fn switch_free_port(app: AppHandle, mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    mgr.switch_free_port(app).await
}

#[tauri::command]
fn cancel_generation(mgr: State<'_, Arc<ServerManager>>) -> Result<(), String> {
    mgr.cancel_generation()
}

#[tauri::command]
fn export_benchmarks(app: AppHandle, mgr: State<'_, Arc<ServerManager>>,
    model: String, preset: String) -> Result<String, String> {
    let mut rows = mgr.snapshot(&app).benchmark_history;
    rows.retain(|r| (model.is_empty() || r.model_id == model)
        && (preset.is_empty() || r.preset == preset));
    diagnostics::export(&mgr.paths, "benchmarks", "csv", &benchmark::csv(&rows))
}

#[tauri::command]
fn edit_queue(app: AppHandle, mgr: State<'_, Arc<ServerManager>>, action: String, id: u64) -> Result<(), String> {
    mgr.edit_queue(&app, &action, id)
}

#[tauri::command]
fn estimate_vram_fit(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    model_id: Option<String>,
    profile: Option<ModelConfig>,
    preset: Option<String>,
) -> Result<vram_fit::VramEstimate, String> {
    let cfg = mgr.config_clone();
    let target_id = model_id.unwrap_or_else(|| cfg.active.model.clone());
    let model = match profile {
        Some(p) => p,
        None => mgr.get_model_profile(&target_id)?,
    };
    let target_preset = preset.unwrap_or_else(|| cfg.active.preset.clone());
    let args: Vec<String> = server::assemble_server_args(
        &cfg,
        &model,
        &target_preset,
        false,
        &mgr.paths,
    )
    .into_iter()
    .map(|s| s.to_string_lossy().into_owned())
    .collect();

    let (ctx, ngl, ctk, ctv, mmproj_opt) = vram_fit::parse_args_for_estimate(&args);
    let primary_path = mgr.paths.resolve_path(&model.model_path);
    let gguf_meta = gguf::parse_gguf_file(&primary_path).ok();
    let snap = mgr.snapshot(&app);
    let model_bytes = snap
        .models
        .iter()
        .find(|m| m.id == target_id)
        .map(|m| m.total_bytes)
        .unwrap_or_else(|| std::fs::metadata(&primary_path).map(|m| m.len()).unwrap_or(0));
    let mmproj_bytes = vram_fit::mmproj_file_bytes(mmproj_opt.as_deref());
    let ceiling_mb = dxgi::query_amd_vram()
        .map(|v| {
            let bytes = if v.dedicated_bytes > 0 {
                v.dedicated_bytes
            } else {
                v.budget_bytes
            };
            bytes as f64 / (1024.0 * 1024.0)
        })
        .filter(|&mb| mb > 0.0)
        .unwrap_or(vram_fit::DEFAULT_VRAM_CEILING_MB);

    let mut estimate = vram_fit::estimate_vram_with_gguf(
        model_bytes,
        mmproj_bytes,
        ctx,
        ngl,
        &ctk,
        &ctv,
        ceiling_mb,
        gguf_meta.as_ref(),
    );
    if args.iter().any(|a| matches!(a.as_str(), "--no-kv-offload" | "-nkvo")) {
        estimate.place_kv_in_ram();
    }
    Ok(estimate)
}

#[tauri::command]
fn fit_context_to_vram_cmd(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    model_id: Option<String>,
    preset: Option<String>,
) -> Result<u32, String> {
    let cfg = mgr.config_clone();
    let target_id = model_id.unwrap_or_else(|| cfg.active.model.clone());
    let target_preset = preset.unwrap_or_else(|| cfg.active.preset.clone());
    let mut model = mgr.get_model_profile(&target_id)?;

    let args: Vec<String> = server::assemble_server_args(
        &cfg,
        &model,
        &target_preset,
        false,
        &mgr.paths,
    )
    .into_iter()
    .map(|s| s.to_string_lossy().into_owned())
    .collect();
    let (_ctx, ngl, ctk, ctv, mmproj_opt) = vram_fit::parse_args_for_estimate(&args);

    let primary_path = mgr.paths.resolve_path(&model.model_path);
    let gguf_meta = gguf::parse_gguf_file(&primary_path).ok();
    let snap = mgr.snapshot(&app);
    let model_bytes = snap
        .models
        .iter()
        .find(|m| m.id == target_id)
        .map(|m| m.total_bytes)
        .unwrap_or_else(|| std::fs::metadata(&primary_path).map(|m| m.len()).unwrap_or(0));
    let mmproj_bytes = vram_fit::mmproj_file_bytes(mmproj_opt.as_deref());
    let ceiling_mb = dxgi::query_amd_vram()
        .map(|v| {
            let bytes = if v.dedicated_bytes > 0 {
                v.dedicated_bytes
            } else {
                v.budget_bytes
            };
            bytes as f64 / (1024.0 * 1024.0)
        })
        .filter(|&mb| mb > 0.0)
        .unwrap_or(vram_fit::DEFAULT_VRAM_CEILING_MB);

    let safe_ctx = vram_fit::fit_context_to_vram_with_gguf(
        model_bytes,
        mmproj_bytes,
        ngl,
        &ctk,
        &ctv,
        ceiling_mb,
        gguf_meta.as_ref(),
    )
    .ok_or_else(|| {
        "Context reduction alone isn't enough at this offload level. Try reducing -ngl, switching KV cache to q8_0/q4_0, or choosing a smaller quant."
            .to_string()
    })?;

    if let Some(memory) = model.memory.as_mut() {
        if memory.ram_kv {
            return Err("The KV cache is already in RAM. Reduce GPU offload instead.".into());
        }
        memory.context = safe_ctx;
    } else if let Some(p) = model.presets.get_mut(&target_preset) {
        vram_fit::set_context_arg(&mut p.args, safe_ctx);
    } else {
        vram_fit::set_context_arg(&mut model.base_args, safe_ctx);
    }
    mgr.save_model_profile(&app, target_id, model)?;
    Ok(safe_ctx)
}

fn migration_cancel_flag() -> &'static std::sync::Arc<std::sync::atomic::AtomicBool> {
    static FLAG: std::sync::OnceLock<std::sync::Arc<std::sync::atomic::AtomicBool>> =
        std::sync::OnceLock::new();
    FLAG.get_or_init(|| std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)))
}

#[tauri::command]
fn preview_model_migration(
    mgr: State<'_, Arc<ServerManager>>,
    target_dir: String,
) -> Result<migration::MigrationPreview, String> {
    let cfg = mgr.config_clone();
    let target = std::path::PathBuf::from(target_dir.trim());
    migration::preview_migration(&mgr.paths, &cfg, &target)
}

#[tauri::command]
async fn start_model_migration(
    app: AppHandle,
    mgr: State<'_, Arc<ServerManager>>,
    target_dir: String,
    copy_files: bool,
) -> Result<String, String> {
    use std::sync::atomic::Ordering::Relaxed;
    use tauri::Emitter;

    let cancel = Arc::clone(migration_cancel_flag());
    cancel.store(false, Relaxed);

    let paths = mgr.paths.clone();
    let cfg = mgr.config_clone();
    let target = std::path::PathBuf::from(target_dir.trim());
    let app_emit = app.clone();

    let updated_cfg = tokio::task::spawn_blocking(move || {
        migration::execute_migration(&paths, &cfg, &target, copy_files, &cancel, |prog| {
            let _ = app_emit.emit("model-migration-progress", prog);
        })
    })
    .await
    .map_err(|e| format!("Migration task panicked: {}", e))??;

    mgr.paths.validate(&updated_cfg)?;
    updated_cfg.save_atomic(&mgr.paths.config_path)?;
    reload_config_file(app, mgr)?;
    Ok(updated_cfg.general.models_dir)
}

#[tauri::command]
fn cancel_model_migration() -> Result<(), String> {
    migration_cancel_flag().store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

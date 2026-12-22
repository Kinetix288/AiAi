use std::ffi::OsString;
use std::fs::OpenOptions;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;
use tokio::sync::{watch, Mutex};

use crate::benchmark::{self, BenchmarkHistory, BenchmarkHistoryEntry, BenchmarkResult};
use crate::config::{AppConfig, ModelConfig, StartupMode};
use crate::defender::{self, DefenderCheckResult};
use crate::dxgi;
use crate::hf_importer::{self, HfImportProgress, HfQuantEntry, HfRepoInspection};
use crate::icons::ServerStateKind;
use crate::logs::{self, LogPair, LogTailChunk};
use crate::models::{self, DiscoveredModel};
use crate::paths::PortablePaths;
use crate::recovery::Checkpoint;
use crate::rocm_updater::{self, RocmUpdateProgress};
use crate::storage::{self, ClearCacheResult, StorageOverview};
use crate::telemetry::{self, TelemetrySnapshot};
use crate::tray;
use crate::updates::{self, FileHashCache, UpdateCheckResult};
use crate::win32_process::{self, JobGuard};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrashInfo {
    pub port_conflict: bool,
    pub exit_code: Option<i32>,
    pub message: String,
    pub stderr_tail: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerSnapshot {
    pub status: ServerStateKind,
    pub active_model_id: String,
    pub active_model_name: String,
    pub active_preset: String,
    pub host: String,
    pub port: u16,
    pub lan_mode: bool,
    pub lan_api_key: String,
    pub browser_app_mode: bool,
    pub global_hotkey: String,
    pub idle_unload_minutes: u64,
    pub gpu_conflict_watchlist: Vec<String>,
    pub startup_mode: StartupMode,
    pub kv_cache_persistence: bool,
    pub defender_check_dismissed: bool,
    pub autostart_enabled: bool,
    pub loading_started_ms: Option<u64>,
    pub crash_info: Option<CrashInfo>,
    pub recovered: bool,
    pub models: Vec<DiscoveredModel>,
    pub updates: Option<UpdateCheckResult>,
    pub updates_checking: bool,
    pub rocm_updating: bool,
    pub last_benchmark: Option<BenchmarkResult>,
    pub pending_settings: bool,
    pub restart_queued: bool,
    pub benchmark_running: bool,
    pub benchmark_history: Vec<BenchmarkHistoryEntry>,
    pub best_runs: Vec<usize>,
    pub hf_importing: bool,
    pub downloads: Vec<crate::queue::Row>,
    pub active_log_out: Option<String>,
    pub active_log_err: Option<String>,
    pub last_status_note: Option<String>,
}

struct RunningProcess {
    child: Child,
    job: JobGuard,
}

struct Recovery {
    active: crate::config::ActiveConfig,
    failed: ModelConfig,
    working: ModelConfig,
}

struct Attempt {
    active: crate::config::ActiveConfig,
    profile: ModelConfig,
    checkpoint: Checkpoint,
}

struct InnerState {
    launched: Option<Vec<std::ffi::OsString>>,
    waiting: Option<(AppConfig, Instant)>,
    revisions: Vec<(String, String, ModelConfig)>,
    recovered: Option<Recovery>,
    config: AppConfig,
    models: Vec<DiscoveredModel>,
    status: ServerStateKind,
    loading_started_ms: Option<u64>,
    crash_info: Option<CrashInfo>,
    updates: Option<UpdateCheckResult>,
    updates_checking: bool,
    rocm_updating: bool,
    last_benchmark: Option<BenchmarkResult>,
    benchmark_running: bool,
    benchmark_cancel: Option<tokio::sync::oneshot::Sender<()>>,
    benchmark_history: BenchmarkHistory,
    hf_importing: bool,
    queue: crate::queue::Queue,
    hf_cancel: Option<watch::Sender<bool>>,
    cleanup_import: bool,
    last_log_pair: Option<LogPair>,
    initial_update_triggered: bool,
    last_status_note: Option<String>,
    last_exit_instant: Option<Instant>,
    active_cancel: Option<watch::Sender<bool>>,
    active_run_id: u64,
    running: Option<Arc<StdMutex<Option<RunningProcess>>>>,
}

pub struct ServerManager {
    pub paths: PortablePaths,
    pub is_quitting: Arc<AtomicBool>,
    op_lock: Mutex<()>,
    inner: StdMutex<InnerState>,
}

use crate::flag_codec::append_dedup_layer;
/// Pure, deterministic CLI argument builder for `llama-server.exe`.
/// Merges core flags, `base_args`, selected preset args, optional `--lora`,
/// `extra_args`, and optional `fallback.oom_extra_args`, deduplicating single-value flags
/// so later layers cleanly override earlier ones.
pub fn assemble_server_args(
    cfg: &AppConfig,
    model: &ModelConfig,
    preset_name: &str,
    use_fallback: bool,
    paths: &PortablePaths,
) -> Vec<OsString> {
    let mut pairs: Vec<(String, Option<String>)> = Vec::new();

    let resolved_model = paths
        .resolve_path(&model.model_path)
        .to_string_lossy()
        .into_owned();

    let mut core = vec![
        "-m".to_string(),
        resolved_model,
        "--host".to_string(),
        cfg.network.host.clone(),
        "--port".to_string(),
        cfg.network.port.to_string(),
    ];

    if !model.alias.trim().is_empty() {
        core.push("--alias".to_string());
        core.push(model.alias.trim().to_string());
    }

    if let Some(api_key) = cfg.active_api_key() {
        core.push("--api-key".to_string());
        core.push(api_key.to_string());
    }

    append_dedup_layer(&mut pairs, &core);
    append_dedup_layer(&mut pairs, &model.base_args);

    let mut effective_lora = model.lora_path.trim().to_string();
    if let Some(preset) = model.presets.get(preset_name) {
        append_dedup_layer(&mut pairs, &preset.args);
        if !preset.lora_path.trim().is_empty() {
            effective_lora = preset.lora_path.trim().to_string();
        }
    }

    if !effective_lora.is_empty() {
        let resolved_lora = paths
            .resolve_path(&effective_lora)
            .to_string_lossy()
            .into_owned();
        append_dedup_layer(&mut pairs, &["--lora".to_string(), resolved_lora]);
    }

    append_dedup_layer(&mut pairs, &model.extra_args);

    if use_fallback {
        append_dedup_layer(&mut pairs, &cfg.fallback.oom_extra_args);
    }

    if let Some(memory) = &model.memory {
        memory.apply(paths, &mut pairs);
    }
    crate::flag_codec::ensure_compatible_v_cache(&mut pairs);

    // Enforce managed portable --slot-save-path after all user/preset/fallback layers,
    // stripping both space-separated and equals forms.
    crate::flag_codec::remove_flag(&mut pairs, "--slot-save-path");
    if cfg.general.kv_cache_persistence {
        let slots_dir = paths
            .resolve_path(&cfg.general.cache_dir)
            .join("slots")
            .to_string_lossy()
            .into_owned();
        pairs.push(("--slot-save-path".to_string(), Some(slots_dir)));
    }

    let mut out = Vec::with_capacity(pairs.len() * 2);
    for (flag, val) in pairs {
        out.push(OsString::from(flag));
        if let Some(v) = val {
            out.push(OsString::from(v));
        }
    }
    out
}

fn is_secret_flag(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "--api-key" | "-hft" | "--hf-token" | "--token" | "--access-token"
    )
}

/// Redacts secret flags (`--api-key`, `--hf-token`, `--token`, `--access-token`)
/// in both `--flag value` and `--flag=value` forms for safe preview/Debug Summary export.
pub fn redact_cli_args(args: &[OsString]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut redact_next = false;

    for raw in args {
        let s = raw.to_string_lossy().into_owned();
        if redact_next {
            out.push("<REDACTED>".to_string());
            redact_next = false;
            continue;
        }
        if let Some((flag, _)) = s.split_once('=') {
            if is_secret_flag(flag) {
                out.push(format!("{flag}=<REDACTED>"));
                continue;
            }
        }
        if is_secret_flag(&s) {
            out.push(s);
            redact_next = true;
        } else {
            out.push(s);
        }
    }

    out
}

/// Copies child stdout/stderr into a log file while redacting configured secrets,
/// retaining a rolling overlap buffer so secrets split across chunk boundaries are caught.
fn pipe_redacted_stream<R: std::io::Read, W: std::io::Write>(
    mut reader: R,
    mut writer: W,
    cfg: &AppConfig,
) {
    let max_secret = cfg
        .downloads
        .hf_token
        .trim()
        .len()
        .max(cfg.network.lan_api_key.trim().len());
    let keep = max_secret.saturating_sub(1);
    let mut pending = String::new();
    let mut buf = [0u8; 4096];

    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                pending.push_str(&String::from_utf8_lossy(&buf[..n]));
                if keep == 0 {
                    let _ = writer.write_all(pending.as_bytes());
                    pending.clear();
                    continue;
                }
                let redacted = crate::diagnostics::redact(&pending, cfg);
                if redacted.len() > keep {
                    let mut split = redacted.len() - keep;
                    while split > 0 && !redacted.is_char_boundary(split) {
                        split -= 1;
                    }
                    let _ = writer.write_all(redacted[..split].as_bytes());
                    pending = redacted[split..].to_string();
                } else {
                    pending = redacted;
                }
            }
            Err(_) => break,
        }
    }
    if !pending.is_empty() {
        let final_out = crate::diagnostics::redact(&pending, cfg);
        let _ = writer.write_all(final_out.as_bytes());
    }
    let _ = writer.flush();
}

/// Redacts secret CLI flags and also scrubs any occurrence of configured secrets
/// (longest-first) across all arguments.
pub fn redact_cli_args_with_config(args: &[OsString], cfg: &AppConfig) -> Vec<String> {
    redact_cli_args(args)
        .into_iter()
        .map(|arg| crate::diagnostics::redact(&arg, cfg))
        .collect()
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn preset_requires_restart(status: ServerStateKind) -> bool {
    matches!(
        status,
        ServerStateKind::Ready | ServerStateKind::Generating | ServerStateKind::Loading
    )
}

#[test]
fn preset_restart_policy_covers_each_server_state() {
    use ServerStateKind::*;
    for state in [Ready, Generating, Loading] {
        assert!(preset_requires_restart(state));
    }
    for state in [Sleeping, Error] {
        assert!(!preset_requires_restart(state));
    }
}

impl ServerManager {
    pub fn new(paths: PortablePaths, config: AppConfig) -> Self {
        let models_dir = paths.resolve_path(&config.general.models_dir);
        let discovered = models::scan_models(&models_dir, &config, &paths);
        let benchmark_history = BenchmarkHistory::load(&paths.benchmarks_path);
        let last_benchmark = benchmark_history.entries.last().map(|e| BenchmarkResult {
            timestamp: e.timestamp.clone(),
            model_id: e.model_id.clone(),
            model_name: e.model_name.clone(),
            preset: e.preset.clone(),
            prompt_tokens: 0,
            predicted_tokens: 0,
            prompt_per_second: e.prefill_tps,
            predicted_per_second: e.gen_tps,
            draft_n: None,
            draft_n_accepted: None,
            draft_acceptance_rate: e.mtp_acceptance_pct,
            baseline_tps: benchmark::BASELINE_GENERATION_TPS,
        });

        Self {
            paths,
            is_quitting: Arc::new(AtomicBool::new(false)),
            op_lock: Mutex::new(()),
            inner: StdMutex::new(InnerState {
                recovered: None,
                config,
                models: discovered,
                status: ServerStateKind::Sleeping,
                loading_started_ms: None,
                crash_info: None,
                updates: None,
                updates_checking: false,
                rocm_updating: false,
                last_benchmark,
                benchmark_running: false,
                benchmark_cancel: None,
                benchmark_history,
                hf_importing: false,
                queue: Default::default(),
                hf_cancel: None,
                cleanup_import: false,
                last_log_pair: None,
                initial_update_triggered: false,
                last_status_note: None,
                last_exit_instant: None,
                active_cancel: None,
                active_run_id: 0,
                launched: None, waiting: None, revisions: Vec::new(),
                running: None,
            }),
        }
    }

    pub fn config_clone(&self) -> AppConfig {
        self.inner.lock().unwrap().config.clone()
    }

    fn pending(&self,g:&InnerState)->bool {
        let c=&g.config;
        g.running.is_some() && g.launched.as_ref().is_some_and(|args|
            c.models.get(&c.active.model).is_some_and(|m| *args!=crate::access::signature(c,m,&self.paths)))
    }

    pub fn revisions(&self,id:&str)->Vec<(String,ModelConfig)> {
        self.inner.lock().unwrap().revisions.iter().filter(|(k,_,_)|k==id)
            .map(|(_,date,m)|(date.clone(),m.clone())).collect()
    }

    pub fn queue_restart(&self,app:&AppHandle,enable:bool)->Result<(),String>{
        {
            let mut g=self.inner.lock().unwrap();
            if enable && (!self.pending(&g) || g.benchmark_running || !matches!(g.status,ServerStateKind::Ready|ServerStateKind::Generating)){
                return Err("No pending settings or server busy.".into())
            }
            g.waiting=enable.then(||(g.config.clone(),Instant::now()));
        }
        self.emit_state(app);
        Ok(())
    }

    fn restart_idle<'a>(self:&'a Arc<Self>,app:&'a AppHandle,id:u64)
        ->std::pin::Pin<Box<dyn std::future::Future<Output=bool>+Send+'a>>{
        Box::pin(async move{
            let Ok(_lock)=self.op_lock.try_lock() else{return false};
            {
                let mut g=self.inner.lock().unwrap();
                if g.active_run_id!=id || g.benchmark_running || g.status!=ServerStateKind::Ready
                    || self.is_quitting.load(std::sync::atomic::Ordering::SeqCst) || !self.pending(&g)
                    || !g.waiting.as_ref().is_some_and(|(cfg,t)|cfg==&g.config && t.elapsed()>=Duration::from_secs(8)){
                    return false
                }
                g.waiting=None;
            }
            let _=self.start_server_locked(app.clone(),false,false).await;
            true
        })
    }

    pub fn snapshot(&self, app: &AppHandle) -> ServerSnapshot {
        let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(false);
        let guard = self.inner.lock().unwrap();

        let active_model_name = guard
            .models
            .iter()
            .find(|m| m.id == guard.config.active.model)
            .map(|m| m.display_name.clone())
            .or_else(|| {
                guard
                    .config
                    .models
                    .get(&guard.config.active.model)
                    .map(|m| m.display_name.clone())
            })
            .unwrap_or_else(|| guard.config.active.model.clone());

        ServerSnapshot {
            status: guard.status,
            active_model_id: guard.config.active.model.clone(),
            active_model_name,
            active_preset: guard.config.active.preset.clone(),
            host: guard.config.network.host.clone(),
            port: guard.config.network.port,
            lan_mode: guard.config.is_lan_mode(),
            lan_api_key: guard.config.network.lan_api_key.clone(),
            browser_app_mode: guard.config.browser.app_mode,
            global_hotkey: guard.config.ergonomics.global_hotkey.clone(),
            idle_unload_minutes: guard.config.ergonomics.idle_unload_minutes,
            gpu_conflict_watchlist: guard.config.ergonomics.gpu_conflict_watchlist.clone(),
            startup_mode: guard.config.general.startup_mode,
            kv_cache_persistence: guard.config.general.kv_cache_persistence,
            defender_check_dismissed: guard.config.general.defender_check_dismissed,
            autostart_enabled,
            loading_started_ms: guard.loading_started_ms,
            crash_info: guard.crash_info.clone(),
            recovered: guard.recovered.is_some(),
            models: guard.models.clone(),
            updates: guard.updates.clone(),
            updates_checking: guard.updates_checking,
            rocm_updating: guard.rocm_updating,
            last_benchmark: guard.last_benchmark.clone(),
            pending_settings: self.pending(&guard),
            restart_queued: guard.waiting.as_ref().is_some_and(|(cfg,_)|cfg==&guard.config),
            benchmark_running: guard.benchmark_running,
            benchmark_history: guard.benchmark_history.recent(usize::MAX),
            best_runs: guard.benchmark_history.best_indices().into_iter()
                .map(|i| guard.benchmark_history.entries.len() - 1 - i).collect(),
            hf_importing: guard.hf_importing,
            downloads: guard.queue.rows.clone(),
            active_log_out: guard
                .last_log_pair
                .as_ref()
                .map(|p| p.out_path.to_string_lossy().into_owned()),
            active_log_err: guard
                .last_log_pair
                .as_ref()
                .map(|p| p.err_path.to_string_lossy().into_owned()),
            last_status_note: guard.last_status_note.clone(),
        }
    }

    pub fn emit_state(&self, app: &AppHandle) {
        let snap = self.snapshot(app);
        let _ = app.emit("state-changed", &snap);
        tray::refresh_tray(app, &snap);
    }

    fn send_toast(app: &AppHandle, title: &str, body: &str) {
        let _ = app.notification().builder().title(title).body(body).show();
    }

    /// Stops any currently running `llama-server.exe` cleanly via JobGuard and awaits full OS exit.
    async fn stop_internal(&self) {
        let (cancel_tx, running_arc) = {
            let mut guard = self.inner.lock().unwrap();
            guard.waiting = None;
            guard.active_run_id = guard.active_run_id.wrapping_add(1);
            guard.recovered = None;
            (guard.active_cancel.take(), guard.running.take())
        };

        if let Some(tx) = cancel_tx {
            let _ = tx.send(true);
        }

        if let Some(proc_arc) = running_arc {
            let exited = tokio::task::spawn_blocking(move || {
                let mut proc_opt = proc_arc.lock().unwrap();
                if let Some(mut proc) = proc_opt.take() {
                    proc.job.terminate();
                    let _ = proc.child.kill();
                    let _ = proc.child.wait();
                    return true;
                }
                false
            })
            .await
            .unwrap_or(false);

            if exited {
                self.inner.lock().unwrap().last_exit_instant = Some(Instant::now());
            }
        }
    }

    /// Immediate force-kill for exit / Quit.
    pub fn force_kill_sync(&self) {
        let (cancel_tx, running_arc) = {
            let mut guard = self.inner.lock().unwrap();
            guard.waiting = None;
            guard.active_run_id = guard.active_run_id.wrapping_add(1);
            guard.recovered = None;
            (guard.active_cancel.take(), guard.running.take())
        };

        if let Some(tx) = cancel_tx {
            let _ = tx.send(true);
        }

        if let Some(proc_arc) = running_arc {
            if let Ok(mut proc_opt) = proc_arc.lock() {
                if let Some(mut proc) = proc_opt.take() {
                    proc.job.terminate();
                    let _ = proc.child.kill();
                    let _ = proc.child.wait();
                }
            }
        }
    }

    /// Starts (or restarts) `llama-server.exe` with the active model/preset.
    pub async fn switch_free_port(self: &Arc<Self>, app: AppHandle) -> Result<(), String> {
        let _op = self.op_lock.lock().await;
        {
            let mut g = self.inner.lock().unwrap();
            if !g.crash_info.as_ref().is_some_and(|c| c.port_conflict) {
                return Err("Port conflict already resolved".into());
            }
            let mut cfg = g.config.clone();
            cfg.network.port = crate::ports::next_free(&cfg.network.host, cfg.network.port)?;
            cfg.save_atomic(&self.paths.config_path)?;
            g.config = cfg;
        }
        self.start_server_locked(app, false, false).await
    }

    pub async fn start_server(
        self: &Arc<Self>,
        app: AppHandle,
        open_browser_on_ready: bool,
        use_fallback: bool,
    ) -> Result<(), String> {
        let _op = self.op_lock.lock().await;
        self.start_server_locked(app, open_browser_on_ready, use_fallback)
            .await
    }

    async fn start_server_locked(
        self: &Arc<Self>,
        app: AppHandle,
        open_browser_on_ready: bool,
        use_fallback: bool,
    ) -> Result<(), String> {
        self.launch_locked(app, open_browser_on_ready, use_fallback, None).await
    }

    async fn launch_locked(
        self: &Arc<Self>,
        app: AppHandle,
        open_browser_on_ready: bool,
        use_fallback: bool,
        recovery: Option<Recovery>,
    ) -> Result<(), String> {
        // Stop any existing server and await full exit first
        self.stop_internal().await;

        // Enforce VRAM release cooldown before spawning a new ROCm instance
        let (cooldown_remaining, cfg, discovered) = {
            let mut guard = self.inner.lock().unwrap();
            let models_dir = self.paths.resolve_path(&guard.config.general.models_dir);
            guard.models = models::scan_models(&models_dir, &guard.config, &self.paths);

            let cooldown = Duration::from_millis(guard.config.general.vram_release_cooldown_ms);
            let rem = guard.last_exit_instant.and_then(|t| {
                let elapsed = t.elapsed();
                if elapsed < cooldown {
                    Some(cooldown - elapsed)
                } else {
                    None
                }
            });

            guard.status = ServerStateKind::Loading;
            guard.loading_started_ms = Some(now_epoch_ms());
            guard.crash_info = None;
            guard.last_status_note = if recovery.is_some() {
                Some("Launch failed. Trying the last working settings once.".into())
            } else if use_fallback {
                Some("Starting with Safe Fallback flags".to_string())
            } else {
                None
            };

            (rem, guard.config.clone(), guard.models.clone())
        };

        self.emit_state(&app);

        if let Some(rem) = cooldown_remaining {
            tokio::time::sleep(rem).await;
        }

        let server_exe = self.paths.resolve_path(&cfg.general.server_exe);
        if !server_exe.is_file() {
            let msg = format!("llama-server.exe not found at {}", server_exe.display());
            self.set_error_state(&app, None, msg.clone(), Vec::new());
            return Err(msg);
        }

        let model_cfg = match models::resolve_model_config(&cfg, &discovered, &cfg.active.model) {
            Some(m) => m,
            None => {
                let msg = format!("Active model '{}' not found", cfg.active.model);
                self.set_error_state(&app, None, msg.clone(), Vec::new());
                return Err(msg);
            }
        };

        let model_cfg = if let Some(retry) = &recovery {
            if retry.active != cfg.active || retry.failed != model_cfg {
                return Err("Settings changed during recovery. Launch again.".into());
            }
            retry.working.clone()
        } else {
            model_cfg
        };

        if let Some(message) = crate::ports::conflict(&cfg.network.host, cfg.network.port) {
            {
                let mut g = self.inner.lock().unwrap();
                g.status = ServerStateKind::Error;
                g.loading_started_ms = None;
                g.last_status_note = None;
                g.crash_info = Some(CrashInfo {
                    port_conflict: true, message: message.clone(), exit_code: None, stderr_tail: vec![],
                });
            }
            self.emit_state(&app);
            return Err(message);
        }

        let resolved_model_file = self.paths.resolve_path(&model_cfg.model_path);
        if !resolved_model_file.is_file() {
            let msg = format!("Model file not found at {}", resolved_model_file.display());
            self.set_error_state(&app, None, msg.clone(), Vec::new());
            return Err(msg);
        }

        let logs_dir = self.paths.resolve_path(&cfg.general.logs_dir);
        if cfg.general.kv_cache_persistence {
            let slots_dir = self
                .paths
                .resolve_path(&cfg.general.cache_dir)
                .join("slots");
            self.paths.check_write(&slots_dir)?;
            let _ = std::fs::create_dir_all(&slots_dir);
        }
        let log_pair =
            match logs::prepare_run_logs(&logs_dir, &cfg.active.model, cfg.general.max_logs) {
                Ok(p) => p,
                Err(e) => {
                    self.set_error_state(&app, None, e.clone(), Vec::new());
                    return Err(e);
                }
            };

        let out_file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&log_pair.out_path)
            .map_err(|e| format!("Failed to open stdout log: {}", e))?;
        let err_file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&log_pair.err_path)
            .map_err(|e| format!("Failed to open stderr log: {}", e))?;

        if let Some(memory) = model_cfg.memory.as_ref().filter(|_| !use_fallback) {
            if let Err(e) = memory.prepare(&self.paths) {
                self.set_error_state(&app, None, e.clone(), Vec::new());
                return Err(e);
            }
        }
        let mut args = if use_fallback {
            safe_launch_args(&cfg, &model_cfg, &self.paths)
        } else {
            assemble_server_args(&cfg, &model_cfg, &cfg.active.preset, false, &self.paths)
        };

        let tool_check = match crate::launch::tool_policy(&args) {
            Ok(true) if cfg.is_lan_mode() => Err("Disable LAN mode before using PC tools.".to_string()),
            Ok(true) if !crate::launch::confirm_tools().await => Err("Local tool access declined. Disable tools in Launch options to start without them.".to_string()),
            other => other,
        };
        if let Err(e) = tool_check {
            self.set_error_state(&app, None, e.clone(), Vec::new());
            return Err(e);
        }
        let remember = model_cfg.memory.as_ref().is_some_and(|p| p.remember_sources);
        if let Err(e) = crate::access::configure(&self.paths,&cfg,&model_cfg,&mut args,remember) {
            self.set_error_state(&app, None, e.clone(), Vec::new());
            return Err(e);
        }

        let job = match JobGuard::new() {
            Ok(j) => j,
            Err(e) => {
                self.set_error_state(&app, None, e.clone(), Vec::new());
                return Err(e);
            }
        };

        let mut cmd = Command::new(&server_exe);
        for key in ["LLAMA_ARG_TOOLS","LLAMA_ARG_AGENT","LLAMA_ARG_ALLOW_UNAUTHENTICATED_TOOLS",
                    "LLAMA_ARG_TOOLS_RUNTIME","LLAMA_ARG_CONNECT","LLAMA_ARG_CONNECT_CODE","LLAMA_ARG_CORS_ORIGINS"] {
            cmd.env_remove(key);
        }
        if crate::access::managed(&cfg,&model_cfg) {
            for (key,_) in std::env::vars_os(){
                if key.to_string_lossy().to_ascii_uppercase().starts_with("LLAMA_ARG_"){cmd.env_remove(key);}
            }
        }
        cmd.args(&args)
            .env("HIP_VISIBLE_DEVICES", &cfg.general.hip_visible_devices)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);

        if let Some(parent) = server_exe.parent() {
            cmd.current_dir(parent);
        }

        if self.is_quitting.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("Launcher is closing.".into());
        }
        if recovery.is_some() && self.inner.lock().unwrap().config != cfg {
            return Err("Settings changed while preparing recovery. Launch again.".into());
        }
        let launched=crate::access::signature(&cfg,&model_cfg,&self.paths);
        let attempt = if use_fallback || recovery.is_some() {
            None
        } else {
            Checkpoint::new(&self.paths, &cfg, &model_cfg).map(|checkpoint| Attempt {
                active: cfg.active.clone(),
                profile: model_cfg,
                checkpoint,
            })
        };
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("Failed to spawn llama-server.exe: {}", e);
                self.set_error_state(&app, None, msg.clone(), Vec::new());
                return Err(msg);
            }
        };

        if let Some(stdout) = child.stdout.take() {
            let cfg_out = cfg.clone();
            std::thread::spawn(move || pipe_redacted_stream(stdout, out_file, &cfg_out));
        }
        if let Some(stderr) = child.stderr.take() {
            let cfg_err = cfg.clone();
            std::thread::spawn(move || pipe_redacted_stream(stderr, err_file, &cfg_err));
        }

        if let Err(e) = job.assign_process_handle(child.as_raw_handle()) {
            let _ = child.kill();
            let _ = child.wait();
            self.set_error_state(&app, None, e.clone(), Vec::new());
            return Err(e);
        }

        let (cancel_tx, cancel_rx) = watch::channel(false);
        let proc_arc = Arc::new(StdMutex::new(Some(RunningProcess {
            child,
            job,
        })));

        let run_id = {
            let mut guard = self.inner.lock().unwrap();
            if self.is_quitting.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("Launcher is closing.".into());
            }
            guard.waiting = None;
            guard.active_run_id = guard.active_run_id.wrapping_add(1);
            guard.active_cancel = Some(cancel_tx);
            guard.launched=(!use_fallback).then_some(launched);
            guard.running = Some(Arc::clone(&proc_arc));
            guard.last_log_pair = Some(log_pair.clone());
            guard.active_run_id
        };

        // Spawn async health poller + active watchdog
        let mgr = Arc::clone(self);
        let app_clone = app.clone();
        let port = cfg.network.port;
        let api_key = cfg.active_api_key().map(|s| s.to_string());
        let browser_cfg = cfg.browser.clone();
        let err_path = log_pair.err_path.clone();

        tokio::spawn(async move {
            mgr.supervise_run(
                app_clone,
                run_id,
                proc_arc,
                cancel_rx,
                port,
                api_key,
                browser_cfg,
                err_path,
                open_browser_on_ready,
                attempt,
                recovery,
            )
            .await;
        });

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn supervise_run(
        self: Arc<Self>,
        app: AppHandle,
        run_id: u64,
        proc_arc: Arc<StdMutex<Option<RunningProcess>>>,
        mut cancel_rx: watch::Receiver<bool>,
        port: u16,
        api_key: Option<String>,
        browser_cfg: crate::config::BrowserConfig,
        err_path: PathBuf,
        open_browser_on_ready: bool,
        attempt: Option<Attempt>,
        recovery: Option<Recovery>,
    ) {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(1200))
            .build()
            .unwrap_or_default();

        let health_url = format!("http://127.0.0.1:{}/health", port);

        // A retry is only eligible before the first successful health check.
        let mut healthy = false;
        loop {
            if *cancel_rx.borrow() {
                return;
            }
            if let Some(exit_code) = Self::check_child_exited(&proc_arc) {
                if let Some(failed) = attempt {
                    if self.retry_startup(&app, run_id, failed, open_browser_on_ready).await {
                        return;
                    }
                }
                self.handle_unexpected_exit(&app, run_id, exit_code, &err_path);
                return;
            }
            if healthy {
                break;
            }

            let mut req = client.get(&health_url);
            if let Some(ref k) = api_key {
                req = req.bearer_auth(k);
            }
            healthy = req.send().await.is_ok_and(|r| r.status().is_success());
            if !healthy {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(250)) => {}
                    _ = cancel_rx.changed() => return,
                }
            }
        }

        // Serialize checkpoint writes with launches, without holding the snapshot mutex for disk I/O.
        let op = self.op_lock.lock().await;
        if self.inner.lock().unwrap().active_run_id != run_id {
            return;
        }
        let cache_failed = attempt.is_some_and(|success| success.checkpoint.save(&self.paths).is_none());
        let should_trigger_updates = {
            let mut guard = self.inner.lock().unwrap();
            if guard.active_run_id != run_id {
                return;
            }
            if guard.config.ui.notify_on_ready && matches!(guard.status, ServerStateKind::Loading) {
                unsafe {
                    let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(
                        windows::Win32::UI::WindowsAndMessaging::MB_OK,
                    );
                }
                Self::send_toast(&app, "AIAI Launcher", "Model ready");
            }
            if cache_failed {
                guard.last_status_note = Some("Ready. Could not save recovery settings.".into());
            }
            if recovery.is_some() {
                guard.last_status_note = None;
                guard.recovered = recovery;
            }
            guard.status = ServerStateKind::Ready;
            guard.loading_started_ms = None;
            guard.crash_info = None;
            let trigger = !guard.initial_update_triggered;
            if trigger {
                guard.initial_update_triggered = true;
            }
            trigger
        };

        drop(op);
        self.emit_state(&app);

        if open_browser_on_ready {
            let _ = win32_process::open_web_ui(&browser_cfg, port, &self.paths);
        }

        // Non-blocking post-launch update check (after /health == 200)
        if should_trigger_updates {
            let mgr_u = Arc::clone(&self);
            let app_u = app.clone();
            tokio::spawn(async move {
                mgr_u.check_updates_now(app_u).await;
            });
        }

        // Phase B: Active Watchdog (Idle Auto-Unload every 2.5s, GPU Conflict every 5s)
        let metrics_url = format!("http://127.0.0.1:{port}/metrics");
        let mut last_activity = Instant::now();
        let mut last_fingerprint = String::new();
        let mut last_gpu_check = Instant::now();

        loop {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(2500)) => {}
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        return;
                    }
                }
            }

            if *cancel_rx.borrow() {
                return;
            }

            if let Some(exit_code) = Self::check_child_exited(&proc_arc) {
                self.handle_unexpected_exit(&app, run_id, exit_code, &err_path);
                return;
            }

            let (idle_minutes, watchlist) = {
                let guard = self.inner.lock().unwrap();
                if guard.active_run_id != run_id {
                    return;
                }
                (
                    guard.config.ergonomics.idle_unload_minutes,
                    guard.config.ergonomics.gpu_conflict_watchlist.clone(),
                )
            };

            // Tray supervision uses aggregate counters only. A failed sample
            // cannot prove idleness, so never unload on missing metrics.
            let mut req = client.get(&metrics_url);
            if let Some(ref k) = api_key { req = req.bearer_auth(k); }
            let activity = async {
                let body = req.send().await.ok()?.error_for_status().ok()?.text().await.ok()?;
                parse_activity(&body)
            }.await;
            if let Some((generating, fingerprint)) = activity {
                if generating || fingerprint != last_fingerprint {
                    last_activity = Instant::now();
                    last_fingerprint = fingerprint;
                }
                let desired = if generating { ServerStateKind::Generating } else { ServerStateKind::Ready };
                let changed = {
                    let mut guard = self.inner.lock().unwrap();
                    if guard.active_run_id != run_id { return; }
                    let changed = guard.status != desired;
                    guard.status = desired;
                    changed
                };
                if changed { self.emit_state(&app); }
                let queued={
                    let mut g=self.inner.lock().unwrap();
                    if g.waiting.as_ref().is_some_and(|(cfg,_)|cfg!=&g.config){g.waiting=None;}
                    g.waiting.is_some()
                };
                if queued && !generating && !last_fingerprint.is_empty() && last_activity.elapsed()>=Duration::from_secs(8)
                    && self.restart_idle(&app,run_id).await {return}
            } else {
                last_activity = Instant::now();
            }

            // 2. Idle Auto-Unload check
            if idle_minutes > 0 && last_activity.elapsed() >= Duration::from_secs(idle_minutes * 60)
            {
                let note = format!("Unloaded after {}m idle to free VRAM", idle_minutes);
                self.unload_with_note(&app, Some(note.clone())).await;
                Self::send_toast(&app, "AIAI Launcher — Model Unloaded", &note);
                return;
            }

            // 3. GPU Conflict Auto-Pause check (every 5s)
            if last_gpu_check.elapsed() >= Duration::from_secs(5) {
                last_gpu_check = Instant::now();
                if let Some(conflict) = win32_process::find_conflicting_process(&watchlist) {
                    let note = format!("Paused for {} (20 GB VRAM freed)", conflict);
                    self.unload_with_note(&app, Some(note.clone())).await;
                    Self::send_toast(&app, "AIAI Launcher — GPU Conflict Auto-Pause", &note);
                    return;
                }
            }
        }
    }

    // Box the single retry to break the launch -> supervisor -> launch future cycle.
    fn retry_startup<'a>(
        self: &'a Arc<Self>, app: &'a AppHandle, run_id: u64, failed: Attempt, open: bool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send + 'a>> {
        Box::pin(async move {
            let _op = self.op_lock.lock().await;
            let cfg = {
                let guard = self.inner.lock().unwrap();
                if guard.active_run_id != run_id || self.is_quitting.load(std::sync::atomic::Ordering::SeqCst) {
                    return true; // Stop, Quit, or a newer launch already won.
                }
                if guard.config.active != failed.active || guard.rocm_updating
                    || models::resolve_model_config(&guard.config, &guard.models, &failed.active.model).as_ref() != Some(&failed.profile)
                {
                    return false;
                }
                guard.config.clone()
            };
            let Some(working) = failed.checkpoint.previous(&self.paths, &cfg, &failed.profile) else {
                return false;
            };
            let args = |p: &ModelConfig| assemble_server_args(&cfg, p, &failed.active.preset, false, &self.paths);
            if args(&working) == args(&failed.profile) {
                return false;
            }
            self.inner.lock().unwrap().last_exit_instant = Some(Instant::now());
            let retry = Recovery { active: failed.active, failed: failed.profile, working };
            if let Err(message) = self.launch_locked(app.clone(), open, false, Some(retry)).await {
                let loading = self.inner.lock().unwrap().status == ServerStateKind::Loading;
                if loading {
                    self.set_error_state(app, None, message, vec![]);
                }
            }
            true
        })
    }

    fn check_child_exited(proc_arc: &Arc<StdMutex<Option<RunningProcess>>>) -> Option<Option<i32>> {
        let mut guard = proc_arc.lock().unwrap();
        let proc = guard.as_mut()?;
        match proc.child.try_wait() {
            Ok(Some(status)) => {
                let code = status.code();
                *guard = None;
                Some(code)
            }
            _ => None,
        }
    }

    fn handle_unexpected_exit(
        &self,
        app: &AppHandle,
        run_id: u64,
        exit_code: Option<i32>,
        err_path: &PathBuf,
    ) {
        let cfg = self.config_clone();
        let tail = logs::read_last_lines(err_path, 15)
            .into_iter()
            .map(|l| crate::diagnostics::redact(&l, &cfg))
            .collect();
        let msg = match exit_code {
            Some(c) => format!("llama-server.exe exited unexpectedly (exit code {})", c),
            None => "llama-server.exe terminated unexpectedly".to_string(),
        };

        let should_emit = {
            let mut guard = self.inner.lock().unwrap();
            if guard.active_run_id != run_id {
                return;
            }
            guard.waiting=None;
            guard.running = None;
            guard.active_cancel = None;
            guard.last_exit_instant = Some(Instant::now());
            guard.recovered = None;
            guard.last_status_note = None;
            guard.status = ServerStateKind::Error;
            guard.loading_started_ms = None;
            guard.crash_info = Some(CrashInfo {
                port_conflict: false,
                exit_code,
                message: msg.clone(),
                stderr_tail: tail,
            });
            true
        };

        if should_emit {
            self.emit_state(app);
            Self::send_toast(
                app,
                "AIAI Launcher — Server Crashed",
                &format!("{}. Open Dashboard to restart with Safe Fallback.", msg),
            );
        }
    }

    fn set_error_state(
        &self,
        app: &AppHandle,
        exit_code: Option<i32>,
        message: String,
        stderr_tail: Vec<String>,
    ) {
        {
            let mut guard = self.inner.lock().unwrap();
            guard.recovered = None;
            guard.last_status_note = None;
            guard.status = ServerStateKind::Error;
            guard.loading_started_ms = None;
            guard.crash_info = Some(CrashInfo {
                port_conflict: false,
                exit_code,
                message,
                stderr_tail,
            });
        }
        self.emit_state(app);
    }

    pub async fn unload_with_note(&self, app: &AppHandle, note: Option<String>) {
        let _op = self.op_lock.lock().await;
        self.stop_internal().await;
        {
            let mut guard = self.inner.lock().unwrap();
            guard.status = ServerStateKind::Sleeping;
            guard.loading_started_ms = None;
            guard.crash_info = None;
            guard.last_status_note = note;
        }
        self.emit_state(app);
    }

    pub async fn cancel_load(&self, app: &AppHandle) {
        self.unload_with_note(app, Some("Load cancelled by user".to_string()))
            .await;
    }

    pub async fn open_web_ui_or_wake(self: &Arc<Self>, app: AppHandle) -> Result<(), String> {
        let (status, browser_cfg, port) = {
            let guard = self.inner.lock().unwrap();
            (
                guard.status,
                guard.config.browser.clone(),
                guard.config.network.port,
            )
        };

        match status {
            ServerStateKind::Ready | ServerStateKind::Generating => {
                win32_process::open_web_ui(&browser_cfg, port, &self.paths)
            }
            ServerStateKind::Loading => Ok(()),
            ServerStateKind::Sleeping | ServerStateKind::Error => {
                self.start_server(app, true, false).await
            }
        }
    }

    pub async fn switch_model(
        self: &Arc<Self>,
        app: AppHandle,
        model_id: String,
    ) -> Result<(), String> {
        let _op = self.op_lock.lock().await;
        let was_active = {
            let mut guard = self.inner.lock().unwrap();
            let preset = guard
                .models
                .iter()
                .find(|m| m.id == model_id)
                .and_then(|m| m.presets.first().cloned())
                .unwrap_or_else(|| "default".to_string());

            guard.config.active.model = model_id;
            guard.config.active.preset = preset;
            guard.config.save_atomic(&self.paths.config_path)?;
            matches!(
                guard.status,
                ServerStateKind::Ready | ServerStateKind::Generating | ServerStateKind::Loading
            )
        };

        if was_active {
            self.start_server_locked(app, false, false).await
        } else {
            self.emit_state(&app);
            Ok(())
        }
    }

    pub async fn switch_preset(
        self: &Arc<Self>,
        app: AppHandle,
        preset_name: String,
    ) -> Result<(), String> {
        // Prompt outside both locks so a pending decision cannot block generation or stop.
        let (before, restart) = {
            let guard = self.inner.lock().unwrap();
            let active = &guard.config.active;
            if active.preset == preset_name {
                return Ok(());
            }
            (active.clone(), preset_requires_restart(guard.status))
        };
        if restart && !crate::launch::confirm_preset(&before.preset, &preset_name).await {
            return Ok(());
        }

        let _op = self.op_lock.lock().await;
        let was_active = {
            let mut guard = self.inner.lock().unwrap();
            let running = preset_requires_restart(guard.status);
            if guard.config.active != before || running != restart {
                return Err("Server state changed. Please select the preset again.".into());
            }
            if !guard.models.iter().any(|m| m.id == before.model && m.presets.contains(&preset_name)) {
                return Err("This preset is no longer available.".into());
            }
            let mut config = guard.config.clone();
            config.active.preset = preset_name;
            config.save_atomic(&self.paths.config_path)?;
            guard.config = config;
            running
        };

        if was_active {
            self.start_server_locked(app, false, false).await
        } else {
            self.emit_state(&app);
            Ok(())
        }
    }

    pub async fn toggle_lan_mode(self: &Arc<Self>, app: AppHandle) -> Result<(), String> {
        let _op = self.op_lock.lock().await;
        let was_active = {
            let mut guard = self.inner.lock().unwrap();
            if guard.config.is_lan_mode() {
                guard.config.network.host = "127.0.0.1".to_string();
            } else {
                guard.config.network.host = "0.0.0.0".to_string();
                if guard.config.network.lan_api_key.trim().is_empty() {
                    guard.config.network.lan_api_key = crate::config::generate_lan_api_key();
                }
            }
            guard.config.save_atomic(&self.paths.config_path)?;
            matches!(
                guard.status,
                ServerStateKind::Ready | ServerStateKind::Generating | ServerStateKind::Loading
            )
        };

        if was_active {
            self.start_server_locked(app, false, false).await
        } else {
            self.emit_state(&app);
            Ok(())
        }
    }

    pub fn toggle_browser_app_mode(&self, app: &AppHandle) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().unwrap();
            guard.config.browser.app_mode = !guard.config.browser.app_mode;
            guard.config.save_atomic(&self.paths.config_path)?;
        }
        self.emit_state(app);
        Ok(())
    }

    pub fn toggle_autostart(&self, app: &AppHandle) -> Result<bool, String> {
        let manager = app.autolaunch();
        let currently_enabled = manager.is_enabled().unwrap_or(false);
        if currently_enabled {
            manager
                .disable()
                .map_err(|e| format!("Failed to disable autostart: {}", e))?;
        } else {
            manager
                .enable()
                .map_err(|e| format!("Failed to enable autostart: {}", e))?;
        }
        let now_enabled = manager.is_enabled().unwrap_or(!currently_enabled);
        self.emit_state(app);
        Ok(now_enabled)
    }

    pub fn reload_config(&self, app: &AppHandle) -> Result<Option<String>, String> {
        let new_cfg = AppConfig::load_from_file(&self.paths.config_path)?;
        self.paths.validate(&new_cfg)?;
        let logs_dir = self.paths.resolve_path(&new_cfg.general.logs_dir);
        let cache_dir = self.paths.resolve_path(&new_cfg.general.cache_dir);
        let _ = self.paths.ensure_dirs(&logs_dir, &cache_dir);

        let models_dir = self.paths.resolve_path(&new_cfg.general.models_dir);
        let discovered = models::scan_models(&models_dir, &new_cfg, &self.paths);

        let hotkey_changed = {
            let mut guard = self.inner.lock().unwrap();
            let changed =
                if guard.config.ergonomics.global_hotkey != new_cfg.ergonomics.global_hotkey {
                    Some(new_cfg.ergonomics.global_hotkey.clone())
                } else {
                    None
                };
            guard.config = new_cfg;
            guard.models = discovered;
            guard.last_status_note = Some("Config reloaded from config.toml".to_string());
            changed
        };

        self.emit_state(app);
        Ok(hotkey_changed)
    }

    pub async fn check_updates_now(self: &Arc<Self>, app: AppHandle) {
        let (server_exe, hf_repo, local_shards) = {
            let mut guard = self.inner.lock().unwrap();
            if guard.updates_checking {
                return;
            }
            guard.updates_checking = true;

            let server_exe = self.paths.resolve_path(&guard.config.general.server_exe);
            let active_model = guard
                .models
                .iter()
                .find(|m| m.id == guard.config.active.model);

            let hf_repo = active_model
                .map(|m| m.hf_repo.clone())
                .filter(|s| !s.trim().is_empty());
            let shards = active_model
                .map(|m| m.shard_paths.iter().map(PathBuf::from).collect())
                .unwrap_or_default();

            (server_exe, hf_repo, shards)
        };

        self.emit_state(&app);

        let result = updates::run_update_checks(
            server_exe,
            hf_repo,
            local_shards,
            self.config_clone().downloads.hf_token,
            self.paths.hash_cache_path.clone(),
        )
        .await;

        {
            let mut guard = self.inner.lock().unwrap();
            guard.updates = Some(result);
            guard.updates_checking = false;
        }

        self.emit_state(&app);
    }

    pub fn set_startup_mode(&self, app: &AppHandle, mode: StartupMode) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().unwrap();
            guard.config.general.startup_mode = mode;
            guard.config.save_atomic(&self.paths.config_path)?;
        }
        self.emit_state(app);
        Ok(())
    }

    pub async fn toggle_kv_cache_persistence(
        self: &Arc<Self>,
        app: AppHandle,
    ) -> Result<(), String> {
        let _op = self.op_lock.lock().await;
        let was_active = {
            let mut guard = self.inner.lock().unwrap();
            guard.config.general.kv_cache_persistence = !guard.config.general.kv_cache_persistence;
            if guard.config.general.kv_cache_persistence {
                let slots_dir = self
                    .paths
                    .resolve_path(&guard.config.general.cache_dir)
                    .join("slots");
                self.paths.check_write(&slots_dir)?;
                let _ = std::fs::create_dir_all(&slots_dir);
            }
            guard.config.save_atomic(&self.paths.config_path)?;
            matches!(
                guard.status,
                ServerStateKind::Ready | ServerStateKind::Generating | ServerStateKind::Loading
            )
        };

        if was_active {
            self.start_server_locked(app, false, false).await
        } else {
            self.emit_state(&app);
            Ok(())
        }
    }

    pub async fn check_defender_exclusion(&self) -> DefenderCheckResult {
        let models_dir = {
            let guard = self.inner.lock().unwrap();
            self.paths.resolve_path(&guard.config.general.models_dir)
        };
        defender::check_defender_exclusion(&models_dir).await
    }

    pub fn dismiss_defender_check(&self, app: &AppHandle) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().unwrap();
            guard.config.general.defender_check_dismissed = true;
            guard.config.save_atomic(&self.paths.config_path)?;
        }
        self.emit_state(app);
        Ok(())
    }

    pub async fn poll_telemetry(&self) -> Option<TelemetrySnapshot> {
        let (is_active, run_id, port, api_key) = {
            let guard = self.inner.lock().unwrap();
            let active = matches!(
                guard.status,
                ServerStateKind::Ready | ServerStateKind::Generating
            );
            (
                active,
                guard.active_run_id,
                guard.config.network.port,
                guard.config.active_api_key().map(|s| s.to_string()),
            )
        };

        if !is_active {
            return None;
        }

        telemetry::poll_live_telemetry(port, api_key.as_deref(), || {
            let guard = self.inner.lock().unwrap();
            guard.active_run_id == run_id
                && matches!(
                    guard.status,
                    ServerStateKind::Ready | ServerStateKind::Generating
                )
        })
        .await
    }

    pub fn cancel_generation(&self) -> Result<(), String> {
        self.inner.lock().unwrap().benchmark_cancel.take()
            .ok_or("No launcher-owned generation")?.send(()).map_err(|_| "Generation ended".into())
    }

    pub async fn run_speed_test(
        self: &Arc<Self>,
        app: AppHandle,
    ) -> Result<BenchmarkResult, String> {
        let (cancel, stopped) = tokio::sync::oneshot::channel();
        let (port, api_key, model_id, model_name, preset) = {
            let mut guard = self.inner.lock().unwrap();
            if guard.status != ServerStateKind::Ready {
                return Err("Server must be Ready (idle) to run a speed test".to_string());
            }
            if self.pending(&guard){return Err("Restart with saved settings before benchmarking.".into())}
            if guard.recovered.is_some() {
                return Err("Save the recovered settings before benchmarking this preset.".into());
            }
            if guard.benchmark_running {
                return Err("A speed test is already in progress".to_string());
            }
            guard.benchmark_running = true;
            guard.benchmark_cancel = Some(cancel);

            let model_id = guard.config.active.model.clone();
            let model_name = guard
                .models
                .iter()
                .find(|m| m.id == model_id)
                .map(|m| m.display_name.clone())
                .unwrap_or_else(|| model_id.clone());

            (
                guard.config.network.port,
                guard.config.active_api_key().map(|s| s.to_string()),
                model_id,
                model_name,
                guard.config.active.preset.clone(),
            )
        };

        self.emit_state(&app);

        let res = tokio::select! {
            result = benchmark::run_speed_test(port, api_key.as_deref(), &model_id, &model_name, &preset) => result,
            _ = stopped => Err("Speed test cancelled".to_string()),
        };

        let llama_build = {
            let (cached, server_exe) = {
                let guard = self.inner.lock().unwrap();
                (
                    guard
                        .updates
                        .as_ref()
                        .and_then(|u| u.runtime.current_version.clone()),
                    self.paths.resolve_path(&guard.config.general.server_exe),
                )
            };
            match cached {
                Some(v) => v,
                None => updates::detect_local_rocm_version(server_exe)
                    .await
                    .unwrap_or_else(|| "unknown".to_string()),
            }
        };

        {
            let mut guard = self.inner.lock().unwrap();
            guard.benchmark_running = false;
            guard.benchmark_cancel = None;
            if let Ok(ref b) = res {
                let entry = benchmark::to_history_entry(b, &llama_build);
                let saved = guard.benchmark_history.append_with_delta(entry);
                let _ = guard
                    .benchmark_history
                    .save_atomic(&self.paths.benchmarks_path);
                let delta_str = saved
                    .delta_gen_tps
                    .map(|d| format!(" ({:+.1})", d))
                    .unwrap_or_default();
                guard.last_benchmark = Some(b.clone());
                guard.last_status_note = Some(format!(
                    "Speed test: {:.1} tok/s gen{} • {:.0} tok/s prefill",
                    b.predicted_per_second, delta_str, b.prompt_per_second
                ));
            }
        }

        self.emit_state(&app);
        res
    }

    pub async fn update_rocm_runtime(self: &Arc<Self>, app: AppHandle, older:Option<String>) -> Result<(), String> {
        let _op = self.op_lock.lock().await;

        let selected=if let Some(build)=older {
            let current={
                let g=self.inner.lock().unwrap();
                if g.running.is_some() || g.benchmark_running{return Err("Unload the model before switching runtime.".into())}
                g.updates.as_ref().and_then(|u|u.runtime.current_version.clone()).ok_or("Check the installed runtime first.")?
            };
            Some(updates::older_runtime(&build,&current).await?)
        }else{None};
        let (was_active, asset_url, asset_name, asset_sha256, install_dir, cache_dir, cooldown_ms) = {
            let mut guard = self.inner.lock().unwrap();
            if guard.rocm_updating {
                return Err("ROCm runtime update already in progress".to_string());
            }

            let runtime = selected.as_ref().or_else(||guard.updates.as_ref().map(|u| &u.runtime)).ok_or_else(|| {
                "Run 'Check Now' first to discover the latest ROCm release".to_string()
            })?;
            let url = runtime.asset_url.clone().ok_or_else(|| {
                "No Windows gfx110X .zip asset found in latest release".to_string()
            })?;
            let sha256 = runtime
                .asset_sha256
                .as_deref()
                .and_then(updates::parse_sha256_digest)
                .ok_or_else(|| {
                    "Missing trusted release SHA-256 digest for ROCm update".to_string()
                })?;
            let name = runtime
                .asset_name
                .clone()
                .unwrap_or_else(|| "llamacpp-rocm-update.zip".to_string());

            let install_dir = self.paths.validate_runtime_dir(&guard.config)?;
            let cache_dir = self.paths.resolve_path(&guard.config.general.cache_dir);
            let was_active = matches!(
                guard.status,
                ServerStateKind::Ready | ServerStateKind::Generating | ServerStateKind::Loading
            );
            let cooldown_ms = guard.config.general.vram_release_cooldown_ms;

            guard.rocm_updating = true;
            (was_active, url, name, sha256, install_dir, cache_dir, cooldown_ms)
        };

        self.emit_state(&app);

        let emit_progress = |stage: &str, percent: Option<u8>, message: String| {
            let _ = app.emit(
                "rocm-update-progress",
                RocmUpdateProgress {
                    stage: stage.to_string(),
                    percent,
                    message,
                },
            );
        };

        let result: Result<(), String> = async {
            if was_active {
                emit_progress(
                    "stopping",
                    None,
                    "Stopping llama-server and releasing VRAM...".into(),
                );
                self.stop_internal().await;
                {
                    let mut guard = self.inner.lock().unwrap();
                    guard.status = ServerStateKind::Sleeping;
                    guard.loading_started_ms = None;
                }
                self.emit_state(&app);
                tokio::time::sleep(Duration::from_millis(cooldown_ms)).await;
            }

            if !asset_url.starts_with("https://github.com/lemonade-sdk/llamacpp-rocm/")
                || hf_importer::sanitize_basename(&asset_name)? != asset_name
                || !asset_name.ends_with(".zip")
            {
                return Err("Invalid ROCm release asset".into());
            }
            let zip_path = cache_dir.join("updates").join(&asset_name);
            self.paths.check_write(&zip_path)?;
            emit_progress(
                "downloading",
                Some(0),
                format!("Downloading {}...", asset_name),
            );

            let app_dl = app.clone();
            rocm_updater::download_zip_with_progress(
                &asset_url,
                &zip_path,
                &asset_sha256,
                &self.config_clone().downloads,
                |pct, done, total, speed, n| {
                    let mb_done = done as f64 / (1024.0 * 1024.0);
                    let msg = match total {
                        Some(t) => format!(
                            "Downloading... {:.1} / {:.1} MB · {speed:.1} MB/s · {n} conn",
                            mb_done,
                            t as f64 / (1024.0 * 1024.0)
                        ),
                        None => format!("Downloading... {:.1} MB", mb_done),
                    };
                    let _ = app_dl.emit(
                        "rocm-update-progress",
                        RocmUpdateProgress {
                            stage: "downloading".to_string(),
                            percent: pct,
                            message: msg,
                        },
                    );
                },
            )
            .await?;

            emit_progress(
                "extracting",
                None,
                "Verifying archive digest, backing up runtime, extracting, and checking ROCm0...".into(),
            );

            let install_clone = install_dir.clone();
            let zip_clone = zip_path.clone();
            let sha_clone = asset_sha256.clone();
            tokio::task::spawn_blocking(move || {
                if let Err(err) = rocm_updater::verify_zip_sha256(&zip_clone, &sha_clone) {
                    let _ = std::fs::remove_file(&zip_clone);
                    crate::fast_download::remove_staging_files(&zip_clone.with_extension("zip.part"));
                    return Err(err);
                }
                rocm_updater::apply_update_with_verifier(
                    &install_clone,
                    &zip_clone,
                    rocm_updater::verify_rocm0_device,
                )
            })
            .await
            .map_err(|e| format!("Update task panicked: {}", e))??;

            emit_progress(
                "done",
                Some(100),
                "ROCm0 verified! Runtime updated cleanly.".into(),
            );
            Ok(())
        }
        .await;

        {
            let mut guard = self.inner.lock().unwrap();
            guard.rocm_updating = false;
            match &result {
                Ok(()) => {
                    guard.last_status_note =
                        Some("ROCm runtime updated and verified (ROCm0)".into());
                }
                Err(e) => {
                    guard.last_status_note = Some(format!("ROCm update error: {}", e));
                }
            }
        }
        self.emit_state(&app);

        if result.is_ok() {
            // Automatically remove stale downloaded .zip files after a successful ROCm update
            let _ = std::fs::remove_file(cache_dir.join("updates").join(&asset_name));

            // Refresh version check
            let mgr_u = Arc::clone(self);
            let app_u = app.clone();
            tokio::spawn(async move {
                mgr_u.check_updates_now(app_u).await;
            });

            if was_active {
                let _ = self.start_server_locked(app, false, false).await;
            }
        }

        result
    }

    pub fn read_active_log_tail(&self, stream: &str, offset: u64) -> LogTailChunk {
        let (path_opt, cfg) = {
            let guard = self.inner.lock().unwrap();
            let path = guard.last_log_pair.as_ref().map(|p| {
                if stream == "out" {
                    p.out_path.clone()
                } else {
                    p.err_path.clone()
                }
            });
            (path, guard.config.clone())
        };

        match path_opt {
            Some(path) => {
                let mut chunk = logs::read_log_chunk(&path, offset);
                chunk.content = crate::diagnostics::redact(&chunk.content, &cfg);
                chunk
            }
            None => LogTailChunk {
                path: String::new(),
                next_offset: 0,
                content: String::new(),
                reset: false,
            },
        }
    }

    pub async fn build_debug_summary(&self) -> String {
        let (cfg, discovered, cached_ver, last_bench) = {
            let guard = self.inner.lock().unwrap();
            (
                guard.config.clone(),
                guard.models.clone(),
                guard
                    .updates
                    .as_ref()
                    .and_then(|u| u.runtime.current_version.clone()),
                guard.last_benchmark.clone(),
            )
        };

        let server_exe = self.paths.resolve_path(&cfg.general.server_exe);
        let version = match cached_ver {
            Some(v) => v,
            None => updates::detect_local_rocm_version(server_exe)
                .await
                .unwrap_or_else(|| "unknown".to_string()),
        };

        let vram = tokio::task::spawn_blocking(dxgi::query_amd_vram)
            .await
            .ok()
            .flatten();

        let gpu_line = match vram {
            Some(v) => format!(
                "{} ({:.2} / {:.2} GB used, {:.1} GB dedicated)",
                v.adapter_name,
                v.used_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                v.budget_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                v.dedicated_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            ),
            None => "DXGI unavailable".to_string(),
        };

        let resolved_flags = models::resolve_model_config(&cfg, &discovered, &cfg.active.model)
            .map(|mc| {
                let args = assemble_server_args(&cfg, &mc, &cfg.active.preset, false, &self.paths);
                redact_cli_args_with_config(&args, &cfg).join(" ")
            })
            .unwrap_or_else(|| "<model not resolved>".to_string());

        let bench_line = match last_bench {
            Some(b) => {
                let mtp = b
                    .draft_acceptance_rate
                    .map(|r| format!(", MTP accept {:.1}%", r))
                    .unwrap_or_default();
                format!(
                    "{:.1} tok/s gen, {:.1} tok/s prefill{} ({})",
                    b.predicted_per_second, b.prompt_per_second, mtp, b.timestamp
                )
            }
            None => "No speed test run in this session".to_string(),
        };

        let summary = format!(
            "=== AIAI Launcher Debug Summary ===\n\
             GPU: {}\n\
             llama.cpp ROCm Build: {}\n\
             Active Model: {} (preset: {})\n\
             Endpoint: {}:{} (LAN: {}, KV Persist: {})\n\
             Effective CLI Flags: {}\n\
             Last Benchmark: {}",
            gpu_line,
            version,
            cfg.active.model,
            cfg.active.preset,
            cfg.network.host,
            cfg.network.port,
            cfg.is_lan_mode(),
            cfg.general.kv_cache_persistence,
            resolved_flags,
            bench_line
        );
        crate::diagnostics::redact(&summary, &cfg)
    }

    // --- Phase 3: Hugging Face Model Importer ---

    pub async fn inspect_hf_repo(&self, repo_input: String) -> Result<HfRepoInspection, String> {
        let models_dir = {
            let guard = self.inner.lock().unwrap();
            self.paths.resolve_path(&guard.config.general.models_dir)
        };
        hf_importer::inspect_hf_repo(
            &repo_input,
            &models_dir,
            &self.config_clone().downloads.hf_token,
        )
        .await
    }

    pub fn edit_queue(&self, app: &AppHandle, action: &str, id: u64) -> Result<(), String> {
        self.inner.lock().unwrap().queue.edit(action, id)?;
        self.emit_state(app);
        Ok(())
    }

    pub fn enqueue(self: &Arc<Self>, app: AppHandle, repo: String, quant: HfQuantEntry,
        custom_slug: Option<String>) -> Result<(), String> {
        let repo = hf_importer::parse_hf_repo_input(&repo)?;
        let slug = custom_slug.as_deref().unwrap_or(&quant.suggested_slug).trim()
            .chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else { '-' }).collect::<String>().trim_matches('-').to_string();
        if quant.shard_count == 0 || quant.shard_count != quant.expected_shards {
            return Err("Incomplete shard set".into());
        }
        let start = self.inner.lock().unwrap().queue.push(repo, quant, slug)?;
        self.emit_state(&app);
        if start {
            let mgr = Arc::clone(self);
            tauri::async_runtime::spawn(async move {
                loop {
                    let job = mgr.inner.lock().unwrap().queue.take();
                    let Some((row, quant)) = job else { break };
                    let result = mgr.start_hf_import(app.clone(), row.repo, quant, Some(row.slug)).await;
                    mgr.inner.lock().unwrap().queue.finish(row.id, result);
                    mgr.emit_state(&app);
                }
            });
        }
        Ok(())
    }

    async fn start_hf_import(
        self: &Arc<Self>,
        app: AppHandle,
        repo_id: String,
        quant: HfQuantEntry,
        custom_slug: Option<String>,
    ) -> Result<(), String> {
        let repo_id = hf_importer::parse_hf_repo_input(&repo_id)?;
        if quant.shards.is_empty() {
            return Err("No shards".into());
        }
        for shard in &quant.shards {
            if hf_importer::sanitize_basename(&shard.path)? != shard.filename
                || !shard.filename.to_lowercase().ends_with(".gguf")
                || shard.download_url != hf_importer::build_hf_download_url(&repo_id, &shard.path)
            {
                return Err("Invalid shard".into());
            }
        }
        let (slug, dest_dir, models_dir, mut cancel_rx) = {
            let mut guard = self.inner.lock().unwrap();
            if guard.hf_importing {
                return Err("Another model import is already in progress".to_string());
            }

            let raw_slug = custom_slug
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| quant.suggested_slug.clone());

            let slug: String = raw_slug
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect::<String>()
                .trim_matches('-')
                .to_string();

            if slug.is_empty() {
                return Err("Invalid model folder slug".to_string());
            }

            let models_dir = self.paths.resolve_path(&guard.config.general.models_dir);
            let dest_dir = models_dir.join(&slug);
            if guard.config.models.contains_key(&slug) {
                return Err(
                    "Model ID already configured. Use Update Now or a different folder.".into(),
                );
            }
            self.paths.check_write(&dest_dir)?;

            // Pre-check disk space accounting for any bytes already present for resume
            let already = hf_importer::bytes_already_on_disk(&dest_dir, &quant.shards);
            let free_bytes = win32_process::get_disk_space(&models_dir)?.free_bytes;
            let bytes = quant.shards.iter().try_fold(0u64, |sum, s| sum.checked_add(s.size))
                .ok_or("Invalid download size")?;
            if bytes != quant.total_bytes { return Err("Download size mismatch".into()); }
            hf_importer::check_disk_space_requirement(free_bytes, bytes, already)?;

            let (cancel_tx, cancel_rx) = watch::channel(false);
            guard.hf_importing = true;
            guard.hf_cancel = Some(cancel_tx);
            guard.cleanup_import = false;
            (slug, dest_dir, models_dir, cancel_rx)
        };

        self.emit_state(&app);

        let client = self.config_clone().downloads;
        let shard_total = quant.shards.len();
        let total_bytes = quant.total_bytes;
        let mut completed_bytes: u64 = 0;

        let result: Result<(), String> = async {
            for (idx, shard) in quant.shards.iter().enumerate() {
                if *cancel_rx.borrow() {
                    return Err("Cancelled".into());
                }
                let app_p = app.clone();
                let repo_p = repo_id.clone();
                let slug_p = slug.clone();
                let fname_p = shard.filename.clone();
                let base_done = completed_bytes;
                let shard_size = shard.size;

                hf_importer::download_shard_resumable(
                    &client,
                    &dest_dir,
                    shard,
                    &self.paths.hash_cache_path,
                    &mut cancel_rx,
                    |shard_done, speed_mbps, stage, connections| {
                        let overall_done = base_done.saturating_add(shard_done);
                        let percent = if total_bytes > 0 {
                            ((overall_done.saturating_mul(100)) / total_bytes).min(100) as u8
                        } else if shard_size > 0 {
                            ((shard_done.saturating_mul(100)) / shard_size).min(100) as u8
                        } else {
                            0
                        };
                        let eta_secs = if speed_mbps > 0.05 && total_bytes > overall_done {
                            let rem_mb = (total_bytes - overall_done) as f64 / (1024.0 * 1024.0);
                            Some((rem_mb / speed_mbps).ceil() as u64)
                        } else {
                            None
                        };
                        let message = match stage {
                            "verifying" => format!(
                                "Verifying SHA-256 for shard {}/{} ({})...",
                                idx + 1,
                                shard_total,
                                fname_p
                            ),
                            "already_verified" | "already_present" => format!(
                                "Shard {}/{} already verified ({})",
                                idx + 1,
                                shard_total,
                                fname_p
                            ),
                            _ => format!(
                                "Downloading shard {}/{}: {} · {connections} conn",
                                idx + 1,
                                shard_total,
                                fname_p
                            ),
                        };

                        let _ = app_p.emit(
                            "hf-import-progress",
                            HfImportProgress {
                                repo_id: repo_p.clone(),
                                slug: slug_p.clone(),
                                stage: stage.to_string(),
                                shard_index: idx + 1,
                                shard_total,
                                shard_filename: fname_p.clone(),
                                bytes_downloaded: overall_done,
                                total_bytes,
                                speed_mbps,
                                percent,
                                eta_secs,
                                message,
                            },
                        );
                    },
                )
                .await?;

                completed_bytes = completed_bytes.saturating_add(shard.size);
                if *cancel_rx.borrow() {
                    return Err("Cancelled".into());
                }
            }
            Ok(())
        }
        .await;

        let primary_path = dest_dir.join(&quant.shards[0].filename);
        let save_err = {
            let mut guard = self.inner.lock().unwrap();
            guard.hf_importing = false;
            guard.hf_cancel = None;
            let mut cleanup_errors = Vec::new();
            if guard.cleanup_import {
                for file in &quant.shards {
                    for suffix in [".part", ".part.meta.json", ".part.meta.json.tmp"] {
                        let p = dest_dir.join(format!("{}{suffix}", file.filename));
                        if let Err(e) = std::fs::remove_file(&p) {
                            if e.kind() != std::io::ErrorKind::NotFound {
                                cleanup_errors.push(format!("{}: {}", p.display(), e));
                            }
                        }
                    }
                }
                let _ = std::fs::remove_dir(&dest_dir);
                guard.cleanup_import = false;
            }

            match &result {
                Ok(()) => {
                    let model_cfg = hf_importer::build_imported_model_config(
                        &repo_id,
                        &quant,
                        &slug,
                        &primary_path,
                    );
                    guard.config.models.insert(slug.clone(), model_cfg);
                    let err = guard.config.save_atomic(&self.paths.config_path).err();
                    guard.models = models::scan_models(&models_dir, &guard.config, &self.paths);
                    guard.last_status_note = Some(format!(
                        "Imported {} ({} shard{})",
                        quant.display_name,
                        shard_total,
                        if shard_total == 1 { "" } else { "s" }
                    ));
                    err
                }
                Err(e) => {
                    let note = if cleanup_errors.is_empty() {
                        format!("Import stopped: {}", e)
                    } else {
                        format!(
                            "Import stopped: {} (cleanup failed for {} file{})",
                            e,
                            cleanup_errors.len(),
                            if cleanup_errors.len() == 1 { "" } else { "s" }
                        )
                    };
                    guard.last_status_note = Some(note);
                    None
                }
            }
        };

        self.emit_state(&app);

        if let Some(err) = save_err {
            return Err(err);
        }

        if result.is_ok() {
            let _ = app.emit(
                "hf-import-progress",
                HfImportProgress {
                    repo_id,
                    slug,
                    stage: "done".to_string(),
                    shard_index: shard_total,
                    shard_total,
                    shard_filename: quant.shards[0].filename.clone(),
                    bytes_downloaded: total_bytes,
                    total_bytes,
                    speed_mbps: 0.0,
                    percent: 100,
                    eta_secs: Some(0),
                    message: "Model imported and verified!".to_string(),
                },
            );
        }

        result
    }

    pub fn cancel_hf_import(&self, cleanup_parts: bool) -> Result<(), String> {
        let mut g = self.inner.lock().unwrap();
        if let Some(tx) = g.hf_cancel.take() {
            g.cleanup_import = cleanup_parts;
            let _ = tx.send(true);
        }
        Ok(())
    }
    // --- Phase 3: Model Profile, Watchlist & Live Ergonomics Editor ---

    pub fn recovered_profile(&self, model_id: &str) -> Result<ModelConfig, String> {
        let guard = self.inner.lock().unwrap();
        let recovered = guard.recovered.as_ref().ok_or("Recovery session ended.")?;
        if recovered.active != guard.config.active || recovered.active.model != model_id
            || models::resolve_model_config(&guard.config, &guard.models, model_id).as_ref() != Some(&recovered.failed)
        {
            return Err("Profile has changed since recovery. Open Edit Profile to review your settings.".into());
        }
        let mut working = recovered.working.clone();
        working.preset_order = working.ordered_presets();
        Ok(working)
    }

    pub fn get_model_profile(&self, model_id: &str) -> Result<ModelConfig, String> {
        let guard = self.inner.lock().unwrap();
        models::resolve_model_config(&guard.config, &guard.models, model_id)
            .map(|mut profile| {
                profile.preset_order = profile.ordered_presets();
                profile
            })
            .ok_or_else(|| format!("Model '{}' not found", model_id))
    }

    pub fn link_local_model(&self, app: &AppHandle, primary: &std::path::Path) -> Result<String, String> {
        let id = {
            let mut guard = self.inner.lock().unwrap();
            let mut cfg = guard.config.clone();
            let id = models::link_local(&mut cfg, &guard.models, &self.paths, primary)?;
            if !guard.config.models.contains_key(&id) {
                cfg.save_atomic(&self.paths.config_path)?;
                guard.config = cfg;
            }
            let dir = self.paths.resolve_path(&guard.config.general.models_dir);
            guard.models = models::scan_models(&dir, &guard.config, &self.paths);
            id
        };
        self.emit_state(app);
        Ok(id)
    }

    pub fn save_model_profile(
        &self,
        app: &AppHandle,
        model_id: String,
        mut profile: ModelConfig,
    ) -> Result<(), String> {
        if let Some(plan) = &profile.memory {
            plan.validate()?;
            if let Ok(meta) = crate::gguf::parse_gguf_file(&self.paths.resolve_path(&profile.model_path)) {
                if let Some(limit) = meta.context_length.filter(|n| *n > 0 && plan.context > *n) {
                    return Err(format!("This model declares a maximum of {limit} tokens. Choose a smaller window."));
                }
            }
        }
        for (name,preset) in &profile.presets {
            preset.access.validate()?;
            if !preset.access.absent() {
                let mut cfg=self.config_clone();
                cfg.active.preset=name.clone();
                cfg.active.model=model_id.clone();
                let mut args=assemble_server_args(&cfg,&profile,name,false,&self.paths);
                crate::access::configure(&self.paths,&cfg,&profile,&mut args,false).map_err(|e|format!("{name}: {e}"))?;
            }
        }
        if profile.presets.is_empty() {
            return Err("Model must have at least one preset".to_string());
        }
        profile.preset_order = profile.ordered_presets();
        profile.display_name = profile.display_name.trim().to_string();
        if profile.display_name.is_empty() {
            profile.display_name = model_id.clone();
        }
        profile.lora_path = profile.lora_path.trim().to_string();

        {
            let mut guard = self.inner.lock().unwrap();
            let mut next = guard.config.clone();
            let previous = next.models.insert(model_id.clone(),profile.clone());
            if next.active.model==model_id && !profile.presets.contains_key(&next.active.preset) {
                next.active.preset=profile.preset_order[0].clone();
            }
            next.save_atomic(&self.paths.config_path)?;
            if let Some(old)=previous.filter(|m|m!=&profile){
                guard.revisions.insert(0,(model_id.clone(),chrono::Local::now().format("%m-%d %H:%M:%S").to_string(),old));
                guard.revisions.truncate(12);
                guard.waiting=None;
            }
            guard.config=next;
            let models_dir = self.paths.resolve_path(&guard.config.general.models_dir);
            guard.models = models::scan_models(&models_dir, &guard.config, &self.paths);
            if guard.recovered.as_ref().is_some_and(|r| r.active.model == model_id && profile.memory == r.working.memory &&
                assemble_server_args(&guard.config, &profile, &r.active.preset, false, &self.paths)
                == assemble_server_args(&guard.config, &r.working, &r.active.preset, false, &self.paths)) {
                guard.recovered = None;
            }
            guard.last_status_note = Some(format!("Saved profile for {}", profile.display_name));
        }

        self.emit_state(app);
        Ok(())
    }

    pub fn update_watchlist(&self, app: &AppHandle, watchlist: Vec<String>) -> Result<(), String> {
        let mut cleaned: Vec<String> = Vec::new();
        for item in watchlist {
            let trimmed = item.trim();
            if !trimmed.is_empty()
                && !cleaned
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(trimmed))
            {
                cleaned.push(trimmed.to_string());
            }
        }

        {
            let mut guard = self.inner.lock().unwrap();
            guard.config.ergonomics.gpu_conflict_watchlist = cleaned;
            guard.config.save_atomic(&self.paths.config_path)?;
            guard.last_status_note = Some("Updated GPU conflict watchlist".to_string());
        }

        self.emit_state(app);
        Ok(())
    }

    pub fn update_ergonomics(
        &self,
        app: &AppHandle,
        idle_unload_minutes: u64,
        global_hotkey: String,
    ) -> Result<(), String> {
        let new_hotkey = global_hotkey.trim().to_string();
        let prev_hotkey = {
            let guard = self.inner.lock().unwrap();
            guard.config.ergonomics.global_hotkey.clone()
        };

        if new_hotkey != prev_hotkey {
            if let Err(err) = crate::register_global_hotkey(app, &new_hotkey) {
                // Roll back to previous working hotkey so user isn't left broken
                let _ = crate::register_global_hotkey(app, &prev_hotkey);
                return Err(format!("Invalid hotkey '{}': {}", new_hotkey, err));
            }
        }

        {
            let mut guard = self.inner.lock().unwrap();
            guard.config.ergonomics.idle_unload_minutes = idle_unload_minutes;
            guard.config.ergonomics.global_hotkey = new_hotkey;
            guard.config.save_atomic(&self.paths.config_path)?;
            guard.last_status_note = Some("Updated hotkey & idle unload settings".to_string());
        }

        self.emit_state(app);
        Ok(())
    }

    // --- Phase 3: Storage Manager ---

    pub fn get_storage_overview(&self) -> StorageOverview {
        let guard = self.inner.lock().unwrap();
        storage::build_storage_overview(&self.paths, &guard.config, &guard.models)
    }

    pub async fn delete_model(
        self: &Arc<Self>,
        app: AppHandle,
        model_id: String,
    ) -> Result<u64, String> {
        let _op = self.op_lock.lock().await;

        let (need_stop, models_dir, shard_paths, display_name, external) = {
            let guard = self.inner.lock().unwrap();
            let model = guard
                .models
                .iter()
                .find(|m| m.id == model_id)
                .ok_or_else(|| format!("Model '{}' not found", model_id))?;

            let active_running = guard.config.active.model == model_id
                && matches!(
                    guard.status,
                    ServerStateKind::Ready | ServerStateKind::Generating | ServerStateKind::Loading
                );
            let models_dir = self.paths.resolve_path(&guard.config.general.models_dir);
            let shard_paths: Vec<PathBuf> = model.shard_paths.iter().map(PathBuf::from).collect();
            (
                active_running,
                models_dir,
                shard_paths,
                model.display_name.clone(),
                model.external,
            )
        };

        if need_stop {
            self.stop_internal().await;
            let mut guard = self.inner.lock().unwrap();
            guard.status = ServerStateKind::Sleeping;
            guard.loading_started_ms = None;
        }

        let shard_keys: Vec<String> = shard_paths
            .iter()
            .map(|p| updates::canonical_key(p))
            .collect();

        let freed = tokio::task::spawn_blocking(move || {
            // Unlink only, even when the managed folder has not been created yet.
            if external {
                return Ok(0);
            }
            let root = models_dir.canonicalize().map_err(|e| e.to_string())?;
            if shard_paths
                .iter()
                .any(|p| !p.canonicalize().is_ok_and(|f| f.starts_with(&root)))
            {
                return Ok(0);
            }
            storage::delete_model_files(&models_dir, &shard_paths)
        })
        .await
        .map_err(|e| format!("Delete task panicked: {}", e))??;

        // Prune deleted shards from persistent hash cache
        if !shard_keys.is_empty() && self.paths.hash_cache_path.exists() {
            let mut cache = FileHashCache::load(&self.paths.hash_cache_path);
            let before = cache.entries.len();
            for key in &shard_keys {
                cache.entries.remove(key);
            }
            if cache.entries.len() != before {
                let _ = cache.save(&self.paths.hash_cache_path);
            }
        }

        {
            let mut guard = self.inner.lock().unwrap();
            guard.config.models.remove(&model_id);
            let models_dir = self.paths.resolve_path(&guard.config.general.models_dir);
            guard.models = models::scan_models(&models_dir, &guard.config, &self.paths);

            if guard.config.active.model == model_id {
                let next_pair = guard.models.first().map(|next| {
                    (
                        next.id.clone(),
                        next.presets
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "default".to_string()),
                    )
                });
                if let Some((next_id, next_preset)) = next_pair {
                    guard.config.active.model = next_id;
                    guard.config.active.preset = next_preset;
                } else {
                    guard.config.active.model.clear();
                    guard.config.active.preset.clear();
                }
            }

            guard.config.save_atomic(&self.paths.config_path)?;
            guard.last_status_note = Some(format!(
                "Deleted {} ({:.1} GiB freed)",
                display_name,
                freed as f64 / (1024.0 * 1024.0 * 1024.0)
            ));
        }

        self.emit_state(&app);
        Ok(freed)
    }

    pub async fn prompt_storage(&self, clear: bool) -> Result<u64, String> {
        let _lock = self.op_lock.lock().await;
        if clear {
            let state = self.inner.lock().unwrap();
            if state.running.is_some() || state.benchmark_running || !matches!(state.status, ServerStateKind::Sleeping | ServerStateKind::Error) {
                return Err("Stop llama-server before clearing saved prompts and sources.".into());
            }
        }
        let paths = self.paths.clone();
        tokio::task::spawn_blocking(move || crate::memory::storage(&paths, clear))
            .await.map_err(|e|e.to_string())?
    }

    pub fn clear_kv_cache(&self, app: &AppHandle) -> ClearCacheResult {
        let kv_dir = {
            let guard = self.inner.lock().unwrap();
            self.paths
                .resolve_path(&guard.config.general.cache_dir)
                .join("slots")
        };

        let result = storage::clear_directory_contents(&kv_dir);
        let note = if result.skipped_locked > 0 {
            format!(
                "Cleared {} KV cache file(s) ({} locked/in-use skipped)",
                result.deleted_files, result.skipped_locked
            )
        } else {
            format!(
                "Cleared {} KV cache file(s) ({:.1} MiB freed)",
                result.deleted_files,
                result.freed_bytes as f64 / (1024.0 * 1024.0)
            )
        };

        {
            let mut guard = self.inner.lock().unwrap();
            guard.last_status_note = Some(note);
        }
        self.emit_state(app);
        result
    }
}

fn parse_activity(body: &str) -> Option<(bool, String)> {
    let mut active = None;
    let mut deferred=false;
    let mut fingerprint = String::new();
    for line in body.lines() {
        let mut fields = line.split_whitespace();
        let Some(metric) = fields.next() else { continue };
        match metric.split('{').next()? {
            name @ ("llamacpp:requests_processing"|"llamacpp:requests_deferred") => {
                let n=fields.next()?.parse::<f64>().ok()?;
                if !n.is_finite() || n<0.0{return None}
                if name.ends_with("processing"){active=Some(active.unwrap_or(false)||n>0.)}else{deferred|=n>0.}
            },
            "llamacpp:tokens_predicted_total" | "llamacpp:prompt_tokens_total" => {
                fingerprint.push_str(fields.next()?);
                fingerprint.push('/');
            }
            _ => {}
        }
    }
    Some((active?||deferred, fingerprint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn assemble_server_args_deduplicates_overrides_fallback_lora_and_api_key() {
        let root = PathBuf::from(r"E:\AIAI");
        let paths = PortablePaths::from_root(root.clone());
        let mut cfg = AppConfig::default_for_root(&root);
        cfg.network.host = "0.0.0.0".to_string();
        cfg.network.lan_api_key = "aiai_0123456789abcdef0123456789abcdef".to_string();

        let mut model = cfg.models.get("qwen4-heretic-v3").unwrap().clone();
        model.presets.get_mut("direct").unwrap().lora_path = r"models\style.lora.gguf".to_string();

        let args: Vec<String> = assemble_server_args(&cfg, &model, "direct", true, &paths)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();

        // Fallback -c 16384 must override preset -c 32768 (only one -c present)
        let c_indices: Vec<usize> = args
            .iter()
            .enumerate()
            .filter_map(|(i, a)| if a == "-c" { Some(i) } else { None })
            .collect();
        assert_eq!(c_indices.len(), 1, "-c should be deduplicated");
        assert_eq!(args[c_indices[0] + 1], "16384");

        // Fallback -ctk/-ctv q8_0 present
        assert!(args.windows(2).any(|w| w == ["-ctk", "q8_0"]));
        assert!(args.windows(2).any(|w| w == ["-ctv", "q8_0"]));

        // LAN API key passed when host == 0.0.0.0
        assert!(args
            .windows(2)
            .any(|w| w == ["--api-key", "aiai_0123456789abcdef0123456789abcdef"]));

        // Relative lora_path resolved against portable_root
        assert!(args
            .windows(2)
            .any(|w| w == ["--lora", r"E:\AIAI\models\style.lora.gguf"]));

        // Boolean flag preserved
        assert!(args.iter().any(|a| a == "--no-reasoning-preserve"));
    }

    #[test]
    fn assemble_server_args_omits_api_key_in_local_mode() {
        let root = PathBuf::from(r"E:\AIAI");
        let paths = PortablePaths::from_root(root.clone());
        let mut cfg = AppConfig::default_for_root(&root);
        cfg.network.host = "127.0.0.1".to_string();
        cfg.network.lan_api_key = "aiai_secret".to_string();

        let model = cfg.models.get("qwen4-heretic-v3").unwrap();
        let args: Vec<String> = assemble_server_args(&cfg, model, "balanced", false, &paths)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();

        assert!(!args.iter().any(|a| a == "--api-key"));
        assert!(args.windows(2).any(|w| w == ["-c", "32768"]));
    }

    #[test]
    fn kv_cache_persistence_and_api_key_redaction_work() {
        let root = PathBuf::from(r"E:\AIAI");
        let paths = PortablePaths::from_root(root.clone());
        let mut cfg = AppConfig::default_for_root(&root);
        cfg.general.kv_cache_persistence = true;
        cfg.network.host = "0.0.0.0".to_string();
        cfg.network.lan_api_key = "aiai_supersecretkey1234567890abcdef".to_string();

        let model = cfg.models.get("qwen4-heretic-v3").unwrap();
        let raw_args = assemble_server_args(&cfg, model, "balanced", false, &paths);
        let raw_strings: Vec<String> = raw_args
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();

        assert!(raw_strings
            .windows(2)
            .any(|w| w == ["--slot-save-path", r"E:\AIAI\cache\slots"]));

        let redacted = redact_cli_args(&raw_args);
        assert!(redacted
            .windows(2)
            .any(|w| w == ["--api-key", "<REDACTED>"]));
        assert!(!redacted
            .iter()
            .any(|a| a.contains("aiai_supersecretkey1234567890abcdef")));
    }
}

impl ServerManager {
    pub async fn update_shards(
        &self,
        app: &AppHandle,
        id: &str,
        apply: bool,
    ) -> Result<serde_json::Value, String> {
        let _lock = self.op_lock.lock().await;
        let profile = self.get_model_profile(id)?;
        let primary = self.paths.resolve_path(&profile.model_path);
        let dir = primary.parent().ok_or("Invalid model path")?;
        let root = self
            .paths
            .root
            .join("models")
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let managed = self.paths.resolve_path(&self.config_clone().general.models_dir);
        if apply && (!crate::storage::is_strictly_inside_dir(&managed, &primary)
            || !dir.canonicalize().is_ok_and(|d| d.starts_with(&root))) {
            return Err(
                "Copy linked models into the portable models directory before updating".into(),
            );
        }
        let repo = self.inspect_hf_repo(profile.hf_repo.clone()).await?;
        let mut matches = repo.quants.into_iter().filter(|q| {
            q.shards
                .iter()
                .any(|f| Some(f.filename.as_ref()) == primary.file_name())
        });
        let mut q = matches
            .next()
            .ok_or("No matching filenames in repo. Inspect the repo to import a renamed quant.")?;
        if matches.next().is_some() || q.shard_count != q.expected_shards {
            return Err("Ambiguous or incomplete remote quant".into());
        }
        if let Some(projector) = models::projector(&primary) {
            let filename = std::path::Path::new(&projector).file_name();
            let mut companions = repo
                .mmproj_files
                .into_iter()
                .filter(|f| Some(f.filename.as_ref()) == filename);
            if let Some(companion) = companions.next() {
                if companions.next().is_some() {
                    return Err("Ambiguous projector".into());
                }
                q.shards.push(companion);
            }
        }
        let mut changed = vec![];
        let mut size = 0;
        let opts = self.config_clone().downloads;
        let mut verified = vec![];
        for shard in &q.shards {
            let path = dir.join(&shard.filename);
            let oid = shard
                .sha256_oid
                .as_ref()
                .filter(|s| s.len() == 64)
                .ok_or("No trusted SHA-256")?;
            if path.exists()
                && !path
                    .canonicalize()
                    .is_ok_and(|p| p.parent() == dir.canonicalize().ok().as_deref())
            {
                return Err("Unexpected file link".into());
            }
            if !path.exists() || !hf_importer::hash(&path).await?.eq_ignore_ascii_case(oid) {
                size += shard.size;
                let part = dir.join(format!("{}.update.part", shard.filename));
                if apply {
                    let (_keep, rx) = watch::channel(false);
                    crate::fast_download::fetch(
                        &shard.download_url,
                        &part,
                        oid,
                        &opts,
                        rx,
                        |done, total, speed, n| {
                            let _ = app.emit(
                                "model-transfer",
                                format!(
                                    "{} · {}% · {speed:.1} MB/s · {n} conn",
                                    shard.filename,
                                    done * 100 / total
                                ),
                            );
                        },
                    )
                    .await?;
                    if !hf_importer::hash(&part).await?.eq_ignore_ascii_case(oid) {
                        let cleanup_errs = crate::fast_download::remove_staging_files(&part);
                        if cleanup_errs.is_empty() {
                            return Err(
                                "Update failed SHA-256 verification. Corrupt staging file removed; original model unchanged."
                                    .into(),
                            );
                        }
                        return Err(format!(
                            "Update failed SHA-256 verification. Original model unchanged (cleanup failed: {}).",
                            cleanup_errs.join("; ")
                        ));
                    }
                }
                changed.push((part, path.clone()));
            }
            verified.push((path, oid.clone()));
        }
        if !apply || changed.is_empty() {
            return Ok(serde_json::json!({"count":changed.len(),"bytes":size}));
        }
        if self.get_model_profile(id)? != profile {
            return Err("Profile changed during download".into());
        }
        let stop = {
            let g = self.inner.lock().unwrap();
            g.config.active.model == id && g.running.is_some()
        };
        if stop {
            self.stop_internal().await;
            self.inner.lock().unwrap().status = ServerStateKind::Sleeping;
            self.emit_state(app);
        }
        replace_shards(&changed)?;
        let mut cache = FileHashCache::load(&self.paths.hash_cache_path);
        for (path, sha256) in verified {
            let (size, mtime_secs) =
                updates::file_size_and_mtime(&path).map_err(|e| e.to_string())?;
            cache.entries.insert(
                updates::canonical_key(&path),
                updates::CachedFileHash {
                    size,
                    mtime_secs,
                    sha256,
                },
            );
        }
        cache
            .save(&self.paths.hash_cache_path)
            .map_err(|e| e.to_string())?;
        self.reload_config(app)?;
        Ok(serde_json::json!({"count":0,"bytes":0}))
    }
}
// Hold a hard link to each original until every atomic file replacement succeeds.
fn replace_shards(files: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    use std::fs;
    let mut committed: Vec<(&PathBuf, Option<PathBuf>)> = vec![];
    for (part, path) in files {
        let backup = path
            .exists()
            .then(|| path.with_extension(format!("rollback-{}", rand::random::<u64>())));
        let result = (|| {
            if let Some(b) = &backup {
                fs::hard_link(path, b)?;
            }
            if let Err(e) = fs::rename(part, path) {
                if let Some(b) = &backup {
                    let _ = fs::remove_file(b);
                }
                return Err(e);
            }
            Ok::<_, std::io::Error>(())
        })();
        if let Err(e) = result {
            let mut reason = e.to_string();
            for (p, b) in committed.into_iter().rev() {
                if let Err(err) = match b {
                    Some(old) => fs::rename(old, p),
                    None => fs::remove_file(p),
                } {
                    reason += &format!(" Rollback failed for {}: {err}", p.display());
                }
            }
            return Err(reason);
        }
        committed.push((path, backup));
    }
    for (_, b) in committed {
        if let Some(old) = b {
            fs::remove_file(old).map_err(|e| e.to_string())?
        }
    }
    Ok(())
}
#[test]
fn rollback_shards() {
    let dir = std::env::temp_dir().join(format!("swap-{}", rand::random::<u64>()));
    std::fs::create_dir(&dir).unwrap();
    let p = dir.join("a");
    let tmp = dir.join("a.update.part");
    std::fs::write(&p, "old").unwrap();
    std::fs::write(&tmp, "new").unwrap();
    assert!(replace_shards(&[(tmp, p.clone()), (dir.join("missing"), dir.join("b"))]).is_err());
    assert_eq!(std::fs::read_to_string(p).unwrap(), "old");
    std::fs::remove_dir_all(dir).unwrap();
}

// Recovery never inherits custom arguments, speculative drafts or adapters.
fn safe_launch_args(cfg: &AppConfig, profile: &ModelConfig, paths: &PortablePaths) -> Vec<OsString> {
    let mut safe = profile.clone();
    safe.memory = None;
    safe.presets.clear();
    safe.lora_path.clear();
    safe.extra_args.clear();
    safe.base_args = "-fa off -c 16384 -ctk q8_0 -ctv f16 -ngl 99 -np 1 --metrics"
        .split_whitespace().map(String::from).collect();
    assemble_server_args(cfg, &safe, "", false, paths)
}

#[test]
fn safe_launch_is_transient() {
    let paths = PortablePaths::from_root(std::env::temp_dir());
    let cfg = AppConfig::default_for_root(&paths.root);
    let mut profile = cfg.models.values().next().unwrap().clone();
    profile.extra_args = vec!["--spec-type".into(), "draft-mtp".into()];
    let before = profile.clone();
    let args = redact_cli_args(&safe_launch_args(&cfg, &profile, &paths)).join(" ");
    assert!(args.contains("-fa off -c 16384 -ctk q8_0 -ctv f16 -ngl 99 -np 1"));
    assert!(!args.contains("draft-mtp"));
    assert_eq!(profile, before);
}

#[test]
fn tray_activity_is_unknown_when_metrics_are_missing() {
    assert_eq!(parse_activity("llamacpp:requests_processing 0\nllamacpp:requests_deferred 1").unwrap().0,true);
        assert_eq!(parse_activity("# HELP test\n"), None);
    assert_eq!(parse_activity("llamacpp:requests_processing 1\nllamacpp:tokens_predicted_total 64\n"),
        Some((true, "64/".into())));
    assert_eq!(parse_activity("llamacpp:requests_processing 0").unwrap().0, false);
}

#[test]
fn redact_cli_args_masks_aliases_and_overlapping_secrets() {
    let mut cfg = AppConfig::default_for_root(&std::env::temp_dir());
    cfg.network.lan_api_key = "secret".into();
    cfg.downloads.hf_token = "hf_secret_long".into();
    let args: Vec<OsString> = [
        "--api-key",
        "custom_key",
        "--hf-token",
        "hf_other",
        "--hf-token=hf_eq",
        "--token",
        "tok_val",
        "--access-token=acc_val",
        "--alias",
        "run-with-hf_secret_long-and-secret",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let joined = redact_cli_args_with_config(&args, &cfg).join(" ");
    for leaked in [
        "custom_key",
        "hf_other",
        "hf_eq",
        "tok_val",
        "acc_val",
        "hf_secret_long",
        "secret",
    ] {
        assert!(!joined.contains(leaked), "leaked {leaked} in: {joined}");
    }
    assert!(joined.contains("--api-key <REDACTED>"));
    assert!(joined.contains("--hf-token <REDACTED>"));
    assert!(joined.contains("--hf-token=<REDACTED>"));
    assert!(joined.contains("--token <REDACTED>"));
    assert!(joined.contains("--access-token=<REDACTED>"));
}

#[test]
fn pipe_redacted_stream_catches_split_secret() {
    struct SplitReader(Vec<&'static [u8]>, usize);
    impl std::io::Read for SplitReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.1 >= self.0.len() {
                return Ok(0);
            }
            let chunk = self.0[self.1];
            self.1 += 1;
            let n = chunk.len().min(buf.len());
            buf[..n].copy_from_slice(&chunk[..n]);
            Ok(n)
        }
    }
    let mut cfg = AppConfig::default_for_root(&std::env::temp_dir());
    cfg.network.lan_api_key = "SUPER_SECRET_SPLIT_KEY".into();
    let reader = SplitReader(vec![b"prefix SUPER_SEC", b"RET_SPLIT_KEY suffix\n"], 0);
    let mut out = Vec::new();
    pipe_redacted_stream(reader, &mut out, &cfg);
    let text = String::from_utf8(out).unwrap();
    assert!(!text.contains("SUPER_SECRET_SPLIT_KEY"), "leaked in: {text}");
    assert!(text.contains("[redacted]"), "expected redaction in: {text}");
}

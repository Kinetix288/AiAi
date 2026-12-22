export type ServerStateKind =
  | "sleeping"
  | "loading"
  | "ready"
  | "generating"
  | "error";

export type StartupMode = "dashboard" | "auto_launch" | "dormant";

export interface CrashInfo {
  port_conflict: boolean;
  exit_code: number | null;
  message: string;
  stderr_tail: string[];
}

export interface DiscoveredModel {
  external: boolean;
  mmproj:string|null; pinned:boolean; note:string;
  id: string;
  display_name: string;
  model_path: string;
  alias: string;
  hf_repo: string;
  total_bytes: number;
  shard_count: number;
  expected_shards: number;
  shard_paths: string[];
  presets: string[];
  is_configured: boolean;
}

export interface RuntimeUpdateInfo {
  current_version: string | null;
  latest_version: string | null;
  update_available: boolean;
  asset_name: string | null;
  asset_url: string | null;
  release_url: string | null;
  error: string | null;
}

export interface ModelUpdateInfo {
  hf_repo: string;
  update_available: boolean;
  reason: string;
  checked_files: number;
  error: string | null;
}

export interface LauncherUpdateInfo {
  current_version: string;
  latest_version: string | null;
  update_available: boolean;
  asset_name: string | null;
  asset_url: string | null;
  asset_size: number | null;
  asset_sha256: string | null;
  release_url: string | null;
  error: string | null;
}

export interface UpdateCheckResult {
  checked_at: string;
  runtime: RuntimeUpdateInfo;
  model: ModelUpdateInfo | null;
  launcher?: LauncherUpdateInfo | null;
}

export interface BenchmarkResult {
  timestamp: string;
  model_id: string;
  model_name: string;
  preset: string;
  prompt_tokens: number;
  predicted_tokens: number;
  prompt_per_second: number;
  predicted_per_second: number;
  draft_n: number | null;
  draft_n_accepted: number | null;
  draft_acceptance_rate: number | null;
  baseline_tps: number;
}

export interface DxgiVramInfo {
  adapter_name: string;
  used_bytes: number;
  budget_bytes: number;
  dedicated_bytes: number;
}

export interface TelemetrySnapshot {
  free_ram_mib?:number
  context_used: number | null;
  context_limit: number | null;
  vram: DxgiVramInfo | null;
  prompt_tps: number | null;
  predicted_tps: number | null;
  kv_cache_usage_ratio: number | null;
  slots: {id:number; state:string; processed:number|null; generated:number|null; reuse:number|null}[];
  active_slots: number;
  total_slots: number;
  tokens_predicted_total: number | null;
  mtp_acceptance_rate: number | null;
}

export interface DefenderCheckResult {
  excluded: boolean | null;
  permission_denied: boolean;
  models_dir: string;
  command: string;
  message: string;
}

export interface RocmUpdateProgress {
  stage: string;
  percent: number | null;
  message: string;
}

export interface LogTailChunk {
  path: string;
  next_offset: number;
  content: string;
  reset: boolean;
}

export type VramFit = "comfortable" | "tight" | "needs_mmap";

export type VramFitStatus = "fit" | "tight" | "overflow";

export interface VramEstimate {
  weights_mb: number;
  mmproj_mb: number;
  kv_cache_mb: number;
  ram_kv_mb?: number;
  overhead_mb: number;
  total_mb: number;
  ceiling_mb: number;
  headroom_mb: number;
  status: VramFitStatus;
  context_size: number;
  ngl: number;
  ctk: string;
  ctv: string;
  recommended_context: number | null;
  advice: string | null;
  source: "gguf_exact" | "heuristic_fallback";
  native_context_length: number | null;
  context_warning: string | null;
}

export interface HfShardFile {
  path: string;
  filename: string;
  size: number;
  sha256_oid: string | null;
  download_url: string;
}

export interface HfQuantEntry {
  id: string;
  display_name: string;
  quant_label: string;
  total_bytes: number;
  shard_count: number;
  expected_shards: number;
  vram_fit: VramFit;
  vram_fit_label: string;
  shards: HfShardFile[];
  suggested_slug: string;
}

export interface HfRepoInspection {
  mmproj_files:HfShardFile[];
  repo_id: string;
  quants: HfQuantEntry[];
  free_bytes: number;
  required_multiplier: number;
}

export interface HfImportProgress {
  repo_id: string;
  slug: string;
  stage: string;
  shard_index: number;
  shard_total: number;
  shard_filename: string;
  bytes_downloaded: number;
  total_bytes: number;
  speed_mbps: number;
  percent: number;
  eta_secs: number | null;
  message: string;
}

export type Access={mode:string,folders?:string[],workspace:boolean,notes:boolean,url:string,tools:string[]}
export interface PresetProfileConfig {
  access?:Access
  args: string[];
  lora_path: string;
}

export interface MemoryPlan {
  context: number;
  ram_kv: boolean;
  ram_mib: number;
  disk_gib: number;
  remember_sources: boolean;
}

export interface ModelProfileConfig {
  memory?: MemoryPlan;
  preset_order: string[];
  pinned:boolean; note:string;
  display_name: string;
  model_path: string;
  alias: string;
  hf_repo: string;
  base_args: string[];
  extra_args: string[];
  presets: Record<string, PresetProfileConfig>;
  lora_path: string;
}

export interface BenchmarkHistoryEntry {
  timestamp: string;
  llama_build: string;
  model_id: string;
  model_name: string;
  preset: string;
  prefill_tps: number;
  gen_tps: number;
  mtp_acceptance_pct: number | null;
  delta_gen_tps: number | null;
}

export interface ModelStorageItem {
  model_id: string;
  display_name: string;
  target_path: string;
  size_bytes: number;
  is_active: boolean;
  is_configured: boolean;
  is_folder: boolean;
}

export interface StorageOverview {
  drive_label: string;
  free_bytes: number;
  total_bytes: number;
  models: ModelStorageItem[];
  kv_cache_dir: string;
  kv_cache_bytes: number;
  kv_cache_files: number;
  updates_cache_bytes: number;
}

export interface ClearCacheResult {
  freed_bytes: number;
  deleted_files: number;
  skipped_locked: number;
}

export interface ServerSnapshot {
  pending_settings:boolean
  restart_queued:boolean
  status: ServerStateKind;
  active_model_id: string;
  active_model_name: string;
  active_preset: string;
  host: string;
  port: number;
  lan_mode: boolean;
  lan_api_key: string;
  browser_app_mode: boolean;
  global_hotkey: string;
  idle_unload_minutes: number;
  gpu_conflict_watchlist: string[];
  startup_mode: StartupMode;
  kv_cache_persistence: boolean;
  defender_check_dismissed: boolean;
  autostart_enabled: boolean;
  loading_started_ms: number | null;
  crash_info: CrashInfo | null;
  models: DiscoveredModel[];
  updates: UpdateCheckResult | null;
  updates_checking: boolean;
  rocm_updating: boolean;
  last_benchmark: BenchmarkResult | null;
  benchmark_running: boolean;
  best_runs: number[];
  benchmark_history: BenchmarkHistoryEntry[];
  hf_importing: boolean;
  downloads: {id:number; slug:string; repo:string; status:string; error:string|null}[];
  active_log_out: string | null;
  active_log_err: string | null;
  last_status_note: string | null;
  recovered: boolean;
}

# Implementation Plan: Local LLM Launcher (Rust + Tauri v2)

Build a portable, self-contained Windows 11 desktop launcher in **Rust + Tauri v2** to supervise, update, and manage `llama-server.exe` (ROCm/HIP) inside `E:\AIAI\`. The user interacts with the LLM via `llama-server`'s built-in browser Web UI; this app is a sleek system-tray controller and lightweight Windows 11 Mica dashboard with **zero inference overhead** and **zero idle WebView2 RAM**.

> **Execution Rule:** Implement in **two clean phases**. Complete and verify **Phase 1** fully (automated tests, release `.exe` build copied to `E:\AIAI\aiai-launcher.exe`, and live verification) before starting **Phase 2**.

---

## 1. Environment & Verified Machine Facts

Verified directly on this Windows 11 machine:
* **Hardware & OS:** Windows 11, AMD Radeon RX 7900 XT (20 GB VRAM, RDNA3 / `gfx1100`).
* **Toolchain:**
  * `rustc 1.100.1` (`x86_64-pc-windows-msvc`), `cargo 1.100.1`
  * `node v26.13.0`, `npm 11.20.0`
  * Visual Studio (2022 / 18) and Windows 11 SDK (`10.0.26100.0`) installed.
* **Shell Pitfall (Windows PowerShell 5.1):**
  * Do **not** use `&&` or `||` command chaining; use `;` and check `$LASTEXITCODE`.
  * Always invoke `npm.cmd` and `npx.cmd` (never bare `npm` / `npx`, because PowerShell execution policy blocks `.ps1` shims).
* **Installed Chromium Browsers:**
  * Microsoft Edge: `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`
  * Google Chrome: `C:\Program Files\Google\Chrome\Application\chrome.exe`
* **Existing `E:\AIAI\` Layout (keep untouched):**
  * `E:\AIAI\llama-cpp-rocm\llama-server.exe` (`lemonade-sdk/llamacpp-rocm`, currently `b1412`, bundled ROCm runtime)
  * `E:\AIAI\models\qwen4-heretic-v3\Qwen4-35B-A3B-Uncensored-Heretic-v3-GSQ-RCO-IQ3_XXS-00001-of-00002.gguf` (+ shard `00002-of-00002.gguf`, ~25.2 GiB total)
  * `E:\AIAI\logs\` (existing logs confirm `ROCm0`, `n_slots = 1`, `n_ctx_slot = 32768`, `--no-reasoning-preserve` support, and `listening on http://...`)
  * `E:\AIAI\cache\` (created on first run for WebView2 profile, hash cache, and Phase 2 KV prompt cache)
  * `E:\AIAI\run-qwen4.ps1` (keep untouched as fallback)

### Current Scaffold Status in `E:\Antigravity\aiai-launcher\`
Step 1 scaffolding is **already completed** in `E:\Antigravity\aiai-launcher\`:
* `package.json`, `index.html`, `vite.config.ts`, `tsconfig.json`, `generate-icons.mjs`
* `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`
* Custom embedded icons generated in `src-tauri/icons/` (`32x32.png`, `128x128.png`, `256x256.png`, `icon.ico`)
* `npm.cmd install` completed (`node_modules` installed cleanly with 0 vulnerabilities).

*(A new chat can inspect these files and continue directly from Step 2 — Rust backend modules — or adjust them if needed.)*

---

## 2. Confirmed Design Decisions & Tweaks

1. **Source Repo vs. Standalone Portable Binary:**
   * **Source repository:** `E:\Antigravity\aiai-launcher\`
   * **Standalone executable:** `E:\AIAI\aiai-launcher.exe` (display name: **AIAI Launcher**, custom `.ico` embedded in PE resources for Windows 11 taskbar pinning).
2. **Strict Portability — Zero Writes to `C:\`:**
   * Never call Tauri's `app_data_dir()` or `app_config_dir()` (those point to `C:\Users\...\AppData`).
   * Resolve all paths (`config.toml`, `logs/`, `cache/`, `cache/webview2/`) relative to `portable_root`:
     * Release builds: `std::env::current_exe().parent()` (`E:\AIAI\`).
     * Override: `AIAI_ROOT` environment variable (useful for dev/tests).
     * Debug builds: fall back to `E:\AIAI\` if present.
   * Explicitly set `WEBVIEW2_USER_DATA_FOLDER` before Tauri initializes **and** pass `.data_directory(portable_root.join("cache").join("webview2"))` to `WebviewWindowBuilder`.
3. **Zero Idle RAM Architecture:**
   * Configure `"windows": []` in `tauri.conf.json`.
   * On `RunEvent::ExitRequested { api, .. }`, call `api.prevent_exit()` unless an explicit `is_quitting` atomic flag is set (from *Quit*).
   * Do **not** hide the Dashboard on close—let it destroy completely so `msedgewebview2.exe` exits and idle RAM returns to ~10–15 MB (Rust tray daemon only).
4. **Tweak 1 — Prevent Mica White-Flash on Windows 11 Dark Mode:**
   * Create the Dashboard window with `.visible(false)`, `.transparent(false)` (required for Windows 11 Mica), and `.background_color(tauri::window::Color(18, 18, 22, 255))`.
   * Apply `window_vibrancy::apply_mica(&win, Some(true))` (falling back to `apply_acrylic(&win, Some((18, 18, 22, 220)))`).
   * Only call `window.show()` + `window.set_focus()` once the React frontend mounts and invokes a `dashboard_ready` Tauri command inside `requestAnimationFrame` (with a 1500 ms Rust fallback timer so the window can never stay stuck hidden).
5. **Tweak 2 — Fast-Path 25 GB SHA-256 Model Update Check:**
   * Query Hugging Face tree API (`/api/models/{hf_repo}/tree/main`) for per-file `lfs.oid` (SHA-256) and `lfs.size` — never rely on repo `lastModified` alone.
   * **Step 1 (instant):** Compare local shard file size(s) against remote `lfs.size` first. If sizes differ, report update available immediately without reading 25 GB.
   * **Step 2 (instant when cached):** Check persistent cache `E:\AIAI\cache\file_hashes.json` keyed by `(canonical_path, size, mtime_secs)`.
   * **Step 3 (first time / changed mtime only):** Compute SHA-256 inside `tokio::task::spawn_blocking` using 4 MiB buffered streaming reads so the Tokio async runtime is never blocked, then persist to `file_hashes.json`.
6. **Tray Left-Click vs. Right-Click:**
   * **Single left-click:** Open/focus the Dashboard.
   * **Right-click:** Dynamic context menu (*Open Web UI* at the top).
   * **Open Web UI shortcuts:** Top of tray menu, `Ctrl+Alt+Q` global hotkey, and re-clicking the pinned taskbar `aiai-launcher.exe` (via Win32 Named Wake Event).
7. **LAN Mode API Key:**
   * Toggling LAN Mode ON (`0.0.0.0`) auto-generates `lan_api_key` (e.g., `aiai_<32 hex chars>`) if empty, persists to `config.toml`, passes `--api-key <key>` to `llama-server.exe`, attaches `Authorization: Bearer <key>` on all internal HTTP polls (`/health`, `/slots`, `/metrics`, `/v1/chat/completions`), and exposes a masked/reveal + **Copy Key** button in the Dashboard.
   * Always open `http://127.0.0.1:<port>` locally in the browser even when `host = "0.0.0.0"`.

---

## 3. Exact `config.toml` Schema (Auto-Generate If Missing)

```toml
[general]
server_exe = "E:\\AIAI\\llama-cpp-rocm\\llama-server.exe"
models_dir = "E:\\AIAI\\models"
logs_dir = "E:\\AIAI\\logs"
cache_dir = "E:\\AIAI\\cache"
max_logs = 5
hip_visible_devices = "0"
start_dormant = false
vram_release_cooldown_ms = 1500
kv_cache_persistence = false # Phase 2: pass --slot-save-path when true

[network]
host = "127.0.0.1"          # Local-only default; toggleable to "0.0.0.0" for LAN
port = 8080
lan_api_key = ""            # Optional; auto-generated when LAN mode is enabled

[browser]
app_mode = true             # true = Chromium --app=http://127.0.0.1:8080, false = default browser tab
chromium_path = ""          # Optional override; auto-detect Edge/Chrome/Brave if empty

[ergonomics]
global_hotkey = "Ctrl+Alt+Q"
idle_unload_minutes = 25    # 0 to disable
gpu_conflict_watchlist = [
    "ArenaBreakoutInfinite.exe",
    "Resolve.exe",
    "ComfyUI.exe"
]

[fallback]
oom_extra_args = ["-ctk", "q8_0", "-ctv", "q8_0", "-c", "16384"]

[active]
model = "qwen4-heretic-v3"
preset = "balanced"

[models.qwen4-heretic-v3]
display_name = "Qwen4-35B-A3B Heretic v3"
model_path = "E:\\AIAI\\models\\qwen4-heretic-v3\\Qwen4-35B-A3B-Uncensored-Heretic-v3-GSQ-RCO-IQ3_XXS-00001-of-00002.gguf"
alias = "qwen4-heretic"
hf_repo = "OS-Software/Qwen4-35B-A3B-Uncensored-Heretic-v3-GGUF"
base_args = [
    "--load-mode", "mmap",
    "--lazy-mode", "on",
    "-ngl", "99",
    "-fa", "on",
    "-np", "1",
    "--jinja",
    "--metrics",
    "--temp", "1.0",
    "--top-p", "0.95",
    "--top-k", "20",
    "--min-p", "0"
]
extra_args = []

[models.qwen4-heretic-v3.presets.balanced]
args = ["-c", "32768", "--spec-type", "draft-mtp", "--spec-draft-n-max", "2"]

[models.qwen4-heretic-v3.presets.long_context]
args = ["-c", "65536", "-ctk", "q8_0", "-ctv", "q8_0"]

[models.qwen4-heretic-v3.presets.direct]
args = ["-c", "32768", "--spec-type", "draft-mtp", "--spec-draft-n-max", "2", "--no-reasoning-preserve"]
lora_path = ""              # Optional path to companion style LoRA .gguf
```

---

## 4. System Architecture & Lifecycle State Machine

```mermaid
flowchart TD
    User["User (Taskbar / Tray / Ctrl+Alt+Q / Dashboard)"]
    Mutex["Win32 Named Mutex + Wake Event\n(Single Instance & Port Guard)"]
    Daemon["Rust Tray Daemon (Tauri v2)\nAlways-on, ~10-15 MB RAM, 0% idle CPU"]
    WebView["On-Demand Dashboard (WebView2 + Mica)\nCreated hidden, shown after mount, destroyed on close"]
    Supervisor["Process Supervisor + Win32 Job Object\n(KILL_ON_JOB_CLOSE + 1500ms VRAM Cooldown)"]
    Llama["llama-server.exe (ROCm0 / RX 7900 XT)"]
    Browser["Browser Web UI\n(Edge/Chrome/Brave --app or Default Browser)"]
    Monitors["Background Watchdogs\n(Health / Slots Idle / GPU Conflict / Post-Launch Updates)"]

    User --> Mutex
    Mutex -->|"First instance"| Daemon
    Mutex -->|"Duplicate instance signals wake"| Daemon
    Daemon <-->|"Tauri IPC (on demand)"| WebView
    Daemon --> Supervisor
    Supervisor -->|"Direct argv + HIP_VISIBLE_DEVICES\n+ Rolling Logs"| Llama
    Daemon -->|"On HTTP 200 /health"| Browser
    Monitors -->|"Poll /health, /slots, Toolhelp32"| Daemon
    Monitors -->|"HTTP localhost (Bearer key if set)"| Llama
```

```mermaid
stateDiagram-v2
    [*] --> Sleeping: start_dormant=true or --dormant
    [*] --> Loading: Normal startup
    Sleeping --> Loading: Open Web UI / Hotkey / Switch Model / Wake
    Loading --> Ready: GET /health == 200
    Loading --> Sleeping: Cancel Load (Force-Kill)
    Loading --> Error: Early exit / Crash
    Ready --> Generating: /slots active
    Generating --> Ready: /slots idle
    Ready --> Sleeping: Unload / Idle Timeout / GPU Conflict
    Generating --> Sleeping: Unload / GPU Conflict
    Ready --> Loading: Switch Model / Preset / Restart (exit + 1500ms cooldown)
    Generating --> Loading: Switch Model / Preset / Restart (exit + 1500ms cooldown)
    Error --> Loading: Restart / Restart with Safe Fallback
    Error --> Sleeping: Dismiss / Reset
```

---

## 5. Phase 1 — Core v1 (Build & Verify First)

### Rust Dependencies (`src-tauri/Cargo.toml`)
* `tauri = { version = "2", features = ["tray-icon", "image-png"] }`
* `tauri-plugin-global-shortcut = "2"`, `tauri-plugin-notification = "2"`, `tauri-plugin-autostart = "2"`
* `tokio = { version = "1", features = ["full"] }`
* `reqwest = { version = "0.12", default-features = false, features = ["rustls-tls", "json", "stream"] }`
* `serde`, `serde_json`, `toml`, `sha2`, `hex`, `regex`, `chrono`, `rand`
* `window-vibrancy = "0.6"`
* `windows = "0.58"` (`Win32_Foundation`, `Win32_System_JobObjects`, `Win32_System_Threading`, `Win32_System_Diagnostics_ToolHelp`, `Win32_Security`, `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`; add `Win32_Graphics_Dxgi`, `Win32_Graphics_Dxgi_Common`, and `zip = "2"` in Phase 2).

### Backend Modules (`src-tauri/src/`)

1. **`paths.rs`**
   * `PortablePaths { root, config_path, webview_data_dir, hash_cache_path }`.
   * Resolves relative paths against `portable_root` and ensures `logs/`, `cache/`, and `cache/webview2/` exist.

2. **`config.rs`**
   * Serde structs matching Section 3 (`#[serde(default)]` for `lora_path` and `kv_cache_persistence`).
   * `load_or_create()` auto-generates `config.toml` with defaults relative to `portable_root` if missing.
   * `save_atomic()` writes to `config.toml.tmp` then renames.
   * `generate_lan_api_key()` generates `aiai_<32 hex chars>`.
   * `reload_config()` validates TOML before swapping state and re-registers `global_hotkey` if changed.

3. **`single_instance.rs`**
   * Acquires Win32 named mutex `Local\AIAI_Launcher_SingleInstance_v1`.
   * If `ERROR_ALREADY_EXISTS`: opens named event `Local\AIAI_Launcher_WakeEvent_v1`, calls `SetEvent`, and exits with code `0`.
   * If primary instance: checks external port guard `GET http://127.0.0.1:<port>/health` (400 ms timeout). If HTTP 200, launches browser to Web UI and exits `0`.
   * Spawns a lightweight OS thread waiting on `WaitForSingleObject(wake_event, INFINITE)` to invoke `open_web_ui_or_wake()` whenever the user re-clicks the pinned taskbar `.exe`.

4. **`win32_process.rs`**
   * `JobGuard`: creates anonymous Win32 Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, attaches spawned `llama-server.exe` handle via `AssignProcessToJobObject`, exposes `terminate()` (`TerminateJobObject`), closes handle on `Drop`.
   * `find_conflicting_process(watchlist)`: enumerates processes via `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)` + `Process32FirstW`/`Process32NextW` (<1 ms, zero shell spawning), case-insensitive match.
   * `detect_chromium(override_path)`: checks override -> Edge -> Chrome -> Brave.
   * `open_web_ui(browser, port)`: always targets `http://127.0.0.1:<port>`; spawns `<chromium> --app=...` if `app_mode` is true and Chromium is found, else opens default browser via `ShellExecuteW`.
   * `open_path_in_shell(path)`: opens `config.toml` in default editor or `logs_dir` in Explorer via `ShellExecuteW`.

5. **`models.rs`**
   * Recursively scans `models_dir` (depth <= 3) for `*.gguf`, skipping `mmproj*.gguf`.
   * Groups sharded files matching `(?i)^(.+)-(\d{5})-of-(\d{5})\.gguf$` into a single logical model entry pointing to shard `00001`, summing total bytes and tracking shard count (`2/2`).
   * Merges discovered models with `[models.<id>]` entries from `config.toml` (case-insensitive normalized path match). Assigns sensible default ROCm args (`--load-mode mmap`, `-ngl 99`, `-fa on`, `-np 1`, `--jinja`, `--metrics`, `-c 16384`) to unconfigured discovered models so dropping a new `.gguf` works immediately.

6. **`logs.rs`**
   * Creates `<sanitized_model_id>_YYYY-MM-DD_HH-MM-SS_out.log` and `_err.log` in `logs_dir`.
   * Prunes oldest runs on every launch to retain at most `max_logs` (5) runs.
   * `read_last_lines(path, 15)` returns the last 15 lines of `stderr` as UTF-8 lossy for crash diagnostics.

7. **`icons.rs`**
   * Generates embedded 32×32 RGBA `tauri::image::Image<'static>` tray icons for each state:
     * Grey (`#71717A`) = Sleeping / unloaded (0 MB VRAM)
     * Yellow (`#F59E0B`) = Loading model / warming ROCm
     * Green (`#22C55E`) = Ready / idle
     * Blue (`#3B82F6`) = Actively generating
     * Red (`#EF4444`) = Crashed / error

8. **`updates.rs`**
   * Non-blocking post-launch check triggered *after* `/health` returns 200 (and on-demand via *Check for Updates*):
     * **ROCm Runtime:** runs `llama-server.exe --version` (`CREATE_NO_WINDOW` in `spawn_blocking`), parses build tag (e.g. `b1412`), queries `https://api.github.com/repos/lemonade-sdk/llamacpp-rocm/releases/latest`, matches Windows `gfx110X` `.zip` asset.
     * **HF Model GGUF:** queries `/api/models/{hf_repo}/tree/main`, compares `lfs.size` first (instant fast-path), checks `E:\AIAI\cache\file_hashes.json`, and runs any needed SHA-256 computation inside `tokio::task::spawn_blocking` (4 MiB buffered streaming reads) to compare against `lfs.oid`.

9. **`server.rs`**
   * `assemble_server_args(cfg, model, preset_name, use_fallback)`: pure, deterministic CLI arg builder merging `-m`, `--host`, `--port`, `--alias`, `--api-key`, `--lora`, `base_args`, `preset.args`, `extra_args`, and optional `fallback.oom_extra_args`—deduplicating single-value flags so later layers cleanly override earlier ones (e.g., `-c 16384` overrides `-c 32768`).
   * `ServerManager`:
     * Enforces **VRAM release cooldown**: awaits full exit of any previous `llama-server.exe` handle + `vram_release_cooldown_ms` (1500 ms) before spawning the next instance.
     * Spawns with `CREATE_NO_WINDOW` (`0x0800_0000`), `HIP_VISIBLE_DEVICES`, direct `OsString` args, stdout/stderr redirected to rolling log files, attached to `JobGuard`.
     * Polls `GET http://127.0.0.1:<port>/health` every 250 ms until HTTP 200, racing against child exit and a `CancellationToken` (for immediate *Cancel Load / Force-Kill*).
     * Active watchdog loop (paused while Sleeping/Error):
       * **Idle Auto-Unload (every 2.5 s):** polls `/slots` (with Bearer key if configured), tracks both `is_processing` and task/token counter changes to update `Generating` vs `Ready` and reset `last_activity`; cleanly unloads to `Sleeping` after `idle_unload_minutes`.
       * **GPU Conflict Auto-Pause (every 5 s):** runs `find_conflicting_process()`; on match, unloads `llama-server.exe` to free all 20 GB VRAM and sends a Windows toast notification.
     * **Crash Watchdog:** on unexpected exit, sends Windows toast notification, captures exit code + last 15 lines of `stderr`, transitions to `Error`, and exposes one-click **Restart with Safe Fallback**.

10. **`tray.rs`, `window.rs`, `lib.rs`, `main.rs`**
    * Dynamic right-click tray menu:
      * *Open Web UI* (wakes server automatically if sleeping)
      * *Open Dashboard*
      * *Switch Model* submenu (auto-scanned sharded/single GGUFs merged with `config.toml`)
      * *Preset* submenu (active model's presets: Balanced / Long Context / Direct)
      * Disabled status readout line (`Model • State • Host:Port`)
      * Contextual *Cancel Load* / *Unload Model (Sleep)* / *Wake / Load Model*
      * *Restart Server* (+ *Restart with Safe Fallback* when in Error state)
      * *LAN Mode Toggle* (`127.0.0.1` <-> `0.0.0.0` + auto-generated API key)
      * *Check for Updates*
      * *Edit `config.toml`* + *Reload Config*
      * *Open Logs Folder*
      * *Start Dormant with Windows* (`tauri-plugin-autostart` configured with `vec!["--dormant"]`)
      * *Quit* (terminates `llama-server.exe` via Job Object and exits immediately)
    * Global hotkey (`Ctrl+Alt+Q`) via `tauri-plugin-global-shortcut` invoking `open_web_ui_or_wake()`.
    * On-demand Dashboard window (`window.rs`) with anti-white-flash `.visible(false)` -> `apply_mica` -> `dashboard_ready` show/focus + 1500 ms fallback.

### Phase 1 Frontend Dashboard (`src/`)
* Sleek Windows 11 dark Mica UI (Tailwind CSS v4, transparent body with translucent glass cards `bg-zinc-900/75 border-white/10`, **zero chat UI**).
* **Header:** App emblem, live color-coded state pill (+ elapsed timer when Loading), active endpoint badge, **Open Web UI**, contextual **Cancel Load / Unload / Wake**, and **Restart**.
* **Crash Banner (Error state only):** Exit code, last 15 lines of `stderr` in monospace viewer, and one-click **Restart with Safe Fallback** button.
* **Model & Preset Card:** Model list (shard count & total GiB) + one-click Preset switcher.
* **Network & Ergonomics Card:** LAN Mode toggle + masked/reveal/copy API key, Browser App Mode toggle, Start Dormant with Windows toggle, hotkey & idle timer readouts, GPU conflict watchlist badges.
* **Updates Card:** Async `llamacpp-rocm` + HF GGUF file-level SHA-256 status with **Check Now** button.
* **Footer:** **Edit `config.toml`**, **Reload Config**, **Open Logs Folder**.

### Phase 1 Verification Checklist (Must Pass Before Phase 2)
* **Automated (`E:\Antigravity\aiai-launcher\`):**
  * `npx.cmd tsc --noEmit` -> 0 errors.
  * `npm.cmd run build` -> clean `dist/`.
  * `cargo test --manifest-path src-tauri\Cargo.toml` -> unit tests pass for `config` (defaults, round-trip, LAN key), `models` (sharded `*-00001-of-00002.gguf` grouping, `mmproj` skip, config merge), `server` (`assemble_server_args` override/fallback deduplication, `--lora`, `--api-key`), `logs` (rotation to 5 + last 15 lines), and `updates` (version regex, `gfx110X` asset matching, fast-path size + cached SHA-256).
  * `npx.cmd tauri build --no-bundle` -> copy `src-tauri\target\release\aiai-launcher.exe` to `E:\AIAI\aiai-launcher.exe`.
* **Live Manual Verification on `E:\AIAI\aiai-launcher.exe`:**
  1. Portable check: `E:\AIAI\config.toml` auto-generates, logs write to `E:\AIAI\logs\`, WebView2 profile writes to `E:\AIAI\cache\webview2\`, nothing written to `C:\`.
  2. Lifecycle & Job Object: Yellow -> Green tray transition, Chromium `--app=` launch, quitting (or force-killing launcher) kills `llama-server.exe` immediately.
  3. Zero Idle RAM & No White-Flash: Dashboard opens cleanly with Mica dark mode (no white flash), closing Dashboard terminates all `msedgewebview2.exe` processes.
  4. Single Instance & Hotkey: Re-clicking `aiai-launcher.exe` or pressing `Ctrl+Alt+Q` opens/focuses Web UI (waking if sleeping) without spawning duplicates.
  5. Preset Switch & Cooldown: Switching presets waits for exit + 1500 ms cooldown before respawn; *Cancel Load* aborts cleanly mid-load.
  6. Crash Fallback, GPU Conflict Pause, Idle Unload, and Non-Blocking Post-Launch Update Check.

---

## 6. Phase 2 — Polish & Power Features (Start ONLY After Phase 1 Is Verified)

1. **One-Click ROCm Runtime Updater with Rollback (`rocm_updater.rs`):**
   * Triggered only on explicit user confirmation in Dashboard.
   * Stops `llama-server.exe` + waits for exit + cooldown.
   * Downloads latest `gfx110X` Windows `.zip` to `E:\AIAI\cache\updates\` with streaming progress events to Dashboard.
   * Renames `llama-cpp-rocm` -> `llama-cpp-rocm.bak` (cleaning any stale `.bak` first).
   * Extracts `.zip` into `llama-cpp-rocm` (auto-flattening if the zip wraps files in a single top-level folder).
   * Runs `llama-server.exe --list-devices` and verifies `ROCm0` is present.
   * Deletes `.bak` **only** on verification success; automatically removes failed extract and restores `.bak` -> `llama-cpp-rocm` on any error.
2. **One-Click Regression Speed Test (`benchmark.rs`):**
   * Sends standardized uncached prompt (`cache_prompt: false`, `max_tokens: 256`, `temperature: 0.0`) to `POST /v1/chat/completions` (with Bearer key if set).
   * Parses `timings` (`prompt_per_second`, `predicted_per_second`, `draft_n`, `draft_n_accepted` -> MTP draft acceptance rate `%`), compares against baseline (~117 tok/s), and stores last result for Dashboard & Debug Summary.
3. **Live Telemetry & Best-Effort DXGI VRAM Monitor (`telemetry.rs`, `dxgi.rs`):**
   * Polls `/metrics` and `/slots` every 2–5 s **only** when Dashboard is open and server is Ready/Generating (paused when closed or sleeping).
   * DXGI VRAM monitor (`Win32_Graphics_Dxgi`, `Win32_Graphics_Dxgi_Common`): `CreateDXGIFactory1::<IDXGIFactory4>()` -> enumerate `IDXGIAdapter1` -> match AMD `VendorId == 0x1002` preferring adapter name containing `RX 7900 XT` / `7900` (or largest `DedicatedVideoMemory` so an iGPU is never misread) -> `IDXGIAdapter3::QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL)`. Best-effort: any error returns `None` and falls back cleanly to `/metrics` only.
4. **KV Prompt Cache Persistence:**
   * Config toggle (`[general].kv_cache_persistence`) passing `--slot-save-path E:\AIAI\cache` when enabled.
5. **Windows Defender Exclusion Check (`defender.rs`):**
   * One-time non-intrusive check on first launch (persisted in `E:\AIAI\cache\launcher_state.json`) checking if `E:\AIAI\models` is excluded from Windows Defender real-time scanning. Handles non-admin access denial gracefully with a dismissible tip + one-click copy of `Add-MpPreference -ExclusionPath 'E:\AIAI\models'`.
6. **Live Log Tail & Copy Debug Summary:**
   * Dashboard **Logs** tab streaming the active run's log incrementally from last byte offset.
   * **Copy Debug Summary** button copying GPU name/VRAM, `llama.cpp` build tag, active model/preset/resolved flags (with `--api-key` redacted), and last benchmark numbers to clipboard.

### Phase 2 Verification Checklist
* Unit-test ROCm zip extraction + rollback on simulated `--list-devices` failure.
* Live benchmark against Qwen4 Heretic v3 confirming prefill tok/s, generation tok/s (~117 tok/s baseline), and MTP draft acceptance rate.
* Live DXGI VRAM readout matching RX 7900 XT (20 GB) in Task Manager, with polling verified stopped when Dashboard closes or server sleeps.
* Verify `--slot-save-path`, one-time Defender tip, real-time log tail, and clipboard Debug Summary (API key redacted).

---

## 7. Explicit Non-Goals (Keep Out of Scope)

* Do **not** build an embedded chat window or Spotlight Quick Ask popup (the browser Web UI handles all chat/markdown/reasoning rendering).
* Do **not** build a full multi-shard Hugging Face download manager GUI in v1.
* Do **not** include Docker or BionicGPT integration.

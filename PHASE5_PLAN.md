# Phase 5 Implementation Plan — Full-Fiber Downloader, Rich Local Model Hub, Visual Flag Controls, macOS-Rounded Polish & Strict Clean-Sweep

## Guardrails & Architecture Summary
- **100% Local & Direct:** All search, metadata, update, and download traffic connects directly from the user's PC to public Hugging Face (`huggingface.co`) and GitHub (`api.github.com`) endpoints — zero central APIs, zero Gemini calls, zero external runtime dependencies, zero writes to `C:\`, and zero idle WebView2 RAM when closed to tray.
- **Zero New External Crates or npm Packages:** Adds only `"Win32_System_Diagnostics_Debug"` (for native `MessageBeep` Ready chime) to the existing `windows = "0.58"` feature list.
- **Out of Scope:** No GPU thermal/wattage sensors and no embedded chat UI.

---

## 1. Full-Bandwidth Segmented Downloader (`src-tauri/src/fast_download.rs` — NEW)
Upgrade both Hugging Face model downloads/updates AND ROCm runtime `.zip` updates so they saturate gigabit fiber (100+ MB/s):
- **Dedicated HTTP/1.1 Multi-Connection Client:** `reqwest::Client::builder().http1_only().tcp_nodelay(true).pool_max_idle_per_host(16)` with `Accept-Encoding: identity` so parallel connections open independent TCP sockets instead of sharing one HTTP/2 congestion window. Optional HF Bearer token attached **only** to `huggingface.co` / `hf.co` hosts.
- **Segmented Parallel `Range` Fetching:**
  - Resolve redirects once (`Range: bytes=0-0`) to get the final edge CDN URL, exact `Content-Length`, and `Accept-Ranges: bytes`.
  - Pre-allocate `.part` via `File::set_len(total_size)` to avoid NTFS fragmentation, split into `download_connections` (`1–16`, default `8` in `config.toml`) balanced byte ranges, and write 512 KiB buffered blocks directly at offsets via `std::os::windows::fs::FileExt::seek_write` inside `spawn_blocking` (zero shared seek lock).
  - Persist per-segment progress in `<file>.part.meta.json` for clean **Cancel (Keep Partial)** and **Resume** without re-downloading completed segments.
  - Automatically fall back to single-stream download when `Accept-Ranges: bytes` is absent or file `< 4 MiB`.
  - Support optional `download_bandwidth_mbps` cap (`0` = Unlimited / Full Fiber) in `CONFIG`.
- **Fast SHA-256 & Telemetry:** Bump `updates::HASH_BUFFER_SIZE` to **8 MiB** inside `spawn_blocking`. Emit throttled ~200 ms progress events with live aggregate **MB/s**, active connection count (`8× conn`), %, shard X/Y, and ETA.
- **Unified Adoption:** Powers **both** Hugging Face model downloads/updates (`hf_importer.rs`) AND GitHub `llamacpp-rocm` `.zip` updates (`rocm_updater.rs`).

---

## 2. Complete Local Model Hub (`hf_importer.rs`, `models.rs`, `updates.rs`, `server.rs`)
- **Direct HF GGUF Search (`IMPORT` tab):**
  - Queries `https://huggingface.co/api/models?search=<query>&filter=gguf&sort=<sort>&direction=-1&limit=25` directly from the user's PC alongside direct `owner/repo` or URL paste.
  - Sort rocker (`Downloads` | `Trending` | `Recent` | `Likes`) + optional author filter (`unsloth`, `bartowski`, `mradermacher`, `OS-Software`, etc.).
  - Search result rows (name, author, downloads, likes, last updated, tags) with 1-click **Inspect Quants** showing quant name, total GiB, shard count, and VRAM fit vs 20 GB RX 7900 XT.
- **Automatic Vision (`mmproj`) Companion Support:**
  - `inspect_hf_repo` surfaces `mmproj*.gguf` files found in the repo (`mmproj_files`) with an **"Include Vision Projector (`mmproj`)"** checkbox on import.
  - `models.rs` auto-detects any `mmproj*.gguf` in a model's folder (keeping it hidden from the top-level model list) and wires an **"Enable Vision (`--mmproj`)"** toggle in `ModelProfileModal` → `assemble_server_args`.
- **Import Existing Local `.gguf` Model (`MODELS` tab):**
  - **Add Local Model** button opens the native Win32 `.gguf` picker (with Dashboard `hwndOwner`), detects multi-shard sibling groups (+ sibling `mmproj*.gguf`), lets you choose **Link in Place**, **Copy**, or **Move** into `E:\AIAI\models\<slug>\` (with `E:\` free-space pre-check), and generates `[models.<slug>]` immediately.
- **Concrete Per-Model & Batch Updating:**
  - Per-model update status badges in `MODELS`: **Up to Date**, **Update Available** (changed shard count & GiB), or **Local Only** (with inline **Link HF Repo** action).
  - **Check All Updates** + per-model **Update Now**: downloads only changed/missing shards via `fast_download.rs` into `.update.part`, verifies SHA-256 of **every** shard before stopping the active server or touching existing `.gguf` files, then atomically swaps and updates `file_hashes.json`.
  - Optional **Hugging Face Token** in `CONFIG` (stored locally in `config.toml`, sent only to `huggingface.co`, redacted in Debug Summary).

---

## 3. Hybrid Visual Flag Editor, Sampling Sliders & VRAM Estimator
- **Bi-Directional Flag Codec (`src-tauri/src/flag_codec.rs` — NEW + `src/utils/flagCodec.ts` — NEW):**
  - Cleanly synchronizes visual controls with CLI args without ever wiping or mangling unrecognized custom flags in the **Custom Arguments** input.
  - Managed controls with 1-line plain-English tooltips: Flash Attention (`-fa on`), Memory Mapping (`--load-mode mmap`), Lazy Loading (`--lazy-mode on`), Full GPU Offload (`-ngl 99`), KV Cache Quantization rocker (`F16` | `Q8_0` | `Q4_0`), MTP Speculative Decoding (`--spec-type draft-mtp --spec-draft-n-max 2`), Jinja Templates (`--jinja`), Drop Reasoning Preservation (`--no-reasoning-preserve`), Context Size quick pills (`16K` | `32K` | `64K` | `128K` + custom number), and Vision (`--mmproj`).
  - Sampling sliders with numeric readouts (`--temp`, `--top-p`, `--top-k`, `--min-p`, `--repeat-penalty`) + **Deterministic / Balanced / Creative** quick-fills.
- **Reusable `<VisualFlagEditor />` (`src/components/VisualFlagEditor.tsx` — NEW):**
  - Embedded in **Model Profile** (`base_args`/`extra_args`), **every Preset** (`preset.args`), and **OOM Fallback** (`fallback.oom_extra_args` in `CONFIG`).
  - Includes **Pre-Launch VRAM Estimator** bar against 20.0 GiB RX 7900 XT (*Safe* / *Tight — Enable Q8 KV* / *Likely OOM*), live read-only **Command Preview** + **Copy Command**, **Reset to Safe ROCm Defaults**, and a **1-Click "Apply & Restart" Banner** when saving edits to the currently running model or preset.

---

## 4. Bigger Window, Window State Persistence, macOS-Rounded Polish, Accent Color & UI Scale
- **`window.rs` & `paths.rs`:**
  - Default size **`1340×860`** (`min_inner_size(1040.0, 700.0)`), centered and clamped to the active monitor work area.
  - Persists `{ width, height, maximized }` to `E:\AIAI\cache\window_state.json` on resize/close and restores it on reopen.
- **macOS-Rounded Matte Geometry:**
  - Panels/bays `rounded-xl` (`12px`), modals/palette `rounded-2xl` (`16px`), buttons/inputs/rockers/tabs `rounded-lg` (`8px–10px`), badges/chips/pill toggles `rounded-full`, preserving crisp matte `#121316`/`#0B0C0E`/`#1A1C21` contrast (zero AI gradients or muddy blur).
- **Live Accent Color Picker & UI Scale (`[ui]` in `config.toml` + `CONFIG` tab):**
  - Drives all accent highlights via CSS custom properties (`--accent`, `--accent-hover`, `--accent-soft`, `--accent-ink` with automatic luminance contrast).
  - 6 curated swatches (**Signal Orange `#FF4D1A`**, **macOS Blue `#0A84FF`**, **Emerald `#30D158`**, **AMD Crimson `#E03131`**, **Amber `#FF9F0A`**, **Graphite Chalk `#D1D5DB`**) + **Custom Hex Color Picker**.
  - 3-way **UI Scale** rocker (`100%` | `110%` | `125%`).

---

## 5. Power Ergonomics
- **`Ctrl+K` Command Palette (`src/components/CommandPalette.tsx` — NEW):** Centered `rounded-2xl` quick-action modal (`↑`/`↓`/`Enter`/`Esc`) to switch models/presets, start/sleep/restart server, open chat, run speed test, toggle LAN, copy API URL, check updates, or jump tabs.
- **Model Pinning & 1-Line Notes:** Star toggle (`pinned: bool`) + short `note` per model in `config.toml`, sorting pinned models first in both `MODELS` and the tray menu.
- **One-Click "Copy Local API URL"** in `CONSOLE` (`http://127.0.0.1:<port>/v1`, noting if LAN Bearer key is active).
- **Optional "Ready" Chime / Notification** (`notify_on_ready = false` in `CONFIG`, playing `MessageBeep(MB_OK)` + toast on *Loading* → *Ready*).
- **1-Click Config Snapshot & Restore** (`E:\AIAI\cache\config.backup.toml` + atomic restore + live reload).

---

## 6. Strict Clean-Sweep — Exact Files/Folders to Delete
- **`E:\AIAI\` (Portable App Folder):** Already clean (`aiai-launcher.exe`, `config.toml`, `llama-cpp-rocm\`, `models\qwen4-heretic-v3\*.gguf`, 5 active `logs\qwen4-heretic-v3_*.log` pairs, `cache\slots\`, `cache\webview2\`, `cache\benchmarks.json`, `cache\file_hashes.json`). Post-build allowlist sweep verifies no `.part`, `.part.meta.json`, `.tmp`, `.bak`, or `cache\updates\*.zip` remain.
- **`E:\Antigravity\aiai-launcher\` (Source Repo) — Files to Delete:**
  1. `E:\Antigravity\aiai-launcher\generate-icons.mjs` (one-off Step 1 icon generator; icons are already saved in `src-tauri/icons/`)
  2. `E:\Antigravity\aiai-launcher\IMPLEMENTATION_PLAN.md` (legacy Phase 1–2 planning doc, unused by build)
- **Dependencies:** `Cargo.toml` and `package.json` have zero unused crates/packages left to prune.

---

## 7. Verification Plan
1. **New Rust Unit Tests (`cargo test --manifest-path src-tauri\Cargo.toml`):**
   - `fast_download`: segmented byte-range calculation, `.part.meta.json` persistence/resume, and single-stream fallback when `Accept-Ranges` is absent.
   - `hf_importer`: HF GGUF search URL building & JSON parsing, plus `mmproj` detection in repo inspection.
   - `models`: `mmproj*.gguf` auto-detection inside model folders (excluded from top-level model list) and pinned model sorting.
   - `flag_codec`: bi-directional visual flag & sampling slider toggling preserving arbitrary unrecognized custom flags.
   - `config`: `[ui]` accent/scale serialization + `config.backup.toml` snapshot & atomic restore.
2. **Build & Deploy:** `npx.cmd tsc --noEmit`, `npm.cmd run build`, `cargo test --manifest-path src-tauri\Cargo.toml`, and `npx.cmd tauri build --no-bundle` (0 warnings), copy final binary to `E:\AIAI\aiai-launcher.exe`, execute Clean-Sweep, and report every deleted item + live verification checklist.

# AIAI Launcher

## Current State & Resume Pointer

- **Active branch**: `main` (all 6 marathon phases merged & verified)
- **Working tree**: Clean after Phase 6 diary commit (`E:\AIAI` and `E:\AIAI\aiai-launcher.exe` untouched — live SHA-256 unchanged: `9B94668CDCF456D2D0FE973DA1EF74180A105DB72A7AF07FDED00F40D91EE1E1`)
- **Current phase & exact next unchecked step**: **v0.2.0 marathon complete (Phases 1–6)**. Ready to bump version to `0.2.0` in `Cargo.toml` / `package.json` / `tauri.conf.json` and tag `v0.2.0` to trigger `.github/workflows/release.yml`, or deploy the verified installer manually.
- **Final NSIS Installer Build (Phase 6)**:
  - Path: `E:\Antigravity\aiai-launcher\src-tauri\target\release\bundle\nsis\AIAI Launcher_0.1.0_x64-setup.exe`
  - Size: `2,870,058` bytes (2.74 MiB)
  - SHA-256: `50661FAB22C296880FFC5A5BE35EBF054C1BE11E46F5C1488ACE8A59F98A964D`
- **Last passing verification (on `main`)**:
  - `npx.cmd tsc --noEmit`: 0 errors
  - `npm.cmd run build`: 0 warnings
  - `cargo test --manifest-path src-tauri\Cargo.toml`: **76 passed, 0 failed, 0 ignored, 0 warnings** (+10 tests vs `0f35933`)
  - `npx.cmd tauri build --bundles nsis`: **0 warnings**
- **Key decisions / quirks**:
  - `gguf.rs` uses a 16 MiB bounded prefix reader with zero extra dependencies; skips large token arrays without allocating and handles per-layer `head_count_kv` arrays.
  - `migration.rs` streams copy to `.migrate.part`, verifies SHA-256 against source bytes, cleans `.migrate.part` on cancel/failure, updates `config.toml` only after all files verify, and **never** deletes source files.
  - `installer-hooks.nsh` defines a native pre-extraction `nsDialogs` page (`ModelsDirPageCreate`/`ModelsDirPageLeave`) with live `${DriveSpace}` free-space warning (< 10 GiB), overlap rejection, and auto-skip on `/S` or existing `config.toml`.
  - `updates.rs` compares strict semver (`parse_semver`/`is_newer_semver`, stable > prerelease, never recommends prerelease over stable) and surfaces non-intrusive update banner in `App.tsx` with release notes link + SHA-256 display (no auto-install).
  - `.github/workflows/ci.yml` and `release.yml` pin Node 24 action SHAs (`checkout@v7.0.1`, `upload-artifact@v7.0.2`); `release.yml` defaults `workflow_dispatch` to `dry_run: true` and publishes draft releases on `v*` tags.
  - NSIS `/D=<install_dir>` must always be the final unquoted CLI argument on silent installs (`/S /MODELSDIR=<path> /D=<dir>`).
- **Active blockers**: None (see final push status below).

## Current Status

**Autonomous improvement loop (Phases 1–3) complete on `main`.** `E:\AIAI` and `E:\AIAI\aiai-launcher.exe` (SHA-256 `9B94668CDCF456D2D0FE973DA1EF74180A105DB72A7AF07FDED00F40D91EE1E1`) remained untouched.

- GitHub Release `v0.1.0` (tag on `9654e66`): https://github.com/Kinetix288/AiAi/releases/tag/v0.1.0
  - Asset: `AIAI Launcher_0.1.0_x64-setup.exe` (2,851,318 bytes, SHA-256 `47AFD1F7139BF72F82897742999A51818DB51164E30EE92B82F4B489552EDF79`)
- `npx.cmd tsc --noEmit`: passed (0 errors)
- `npm.cmd run build`: passed (0 warnings)
- `cargo test --manifest-path src-tauri\Cargo.toml`: **66 passed, 0 failed, 0 ignored, 0 warnings**

[Windows run 50572601513](https://github.com/Kinetix288/AiAi/actions/runs/50572601513) passed npx.cmd tsc --noEmit, npm.cmd run build, cargo test --manifest-path src-tauri\Cargo.toml (42 passed, 0 failed), and npx.cmd tauri build --no-bundle. Zero warnings in both final job logs. Edge with mocked Tauri measured zero horizontal overflow on all five tabs at 1040×700 and 100%, 110%, 125%.

[Release archive](https://github.com/Kinetix288/AiAi/actions/runs/50572601513/artifacts/17344995572) independently downloaded and checked against the GitHub digest. The packaged deployment script matched the repository and the executable matched SHA256.txt and the release log.

- Executable SHA-256 `A02C18456FC1E7A2DB18C887909F8E8991762BC9027612E5A04372DBF7FB45FA`
- ZIP SHA-256 `6DF08FC0E3DFF8755FD4EF8B3527A5B8427A20AB6C5042E0C3DA5F6C2B20937E`

## Completed Slices

- 2026-12-20 - See [AUDIT_NOTES.md](AUDIT_NOTES.md) for Phase 6 findings and [AGENTS.md](AGENTS.md) for project guardrails and commands.
- 2026-12-20 03:21 CET — Preflight only. Inspected main and created PROGRESS_DIARY.md on phase6/preflight. No implementation slices completed.
- 2026-12-20 03:24 CET — Baseline restored from Phase5-source.zip (src/, src-tauri/src/, src-tauri/Cargo.toml). Removed only hash-matched IMPLEMENTATION_PLAN.md. Updated PROGRESS_DIARY.md.
- 2026-12-20 03:26 CET — Slice 1 — Port conflict and safe recovery. Files: main.rs single_instance.rs ports.rs server.rs lib.rs src/App.tsx src/types.ts, PROGRESS_DIARY.md.
- 2026-12-20 03:28 CET — Slice 2 — Health checks and redacted report export. Files: diagnostics.rs lib.rs Diagnostics.tsx src/App.tsx, PROGRESS_DIARY.md.
- 2026-12-20 03:30 CET — Slice 3 — Live slots and generation cancellation. Files: telemetry.rs server.rs lib.rs src/App.tsx src/types.ts, PROGRESS_DIARY.md.
- 2026-12-20 03:31 CET — Slice 4 — Benchmark filters, sorting, best runs and CSV. Files: benchmark.rs server.rs lib.rs src/App.tsx src/types.ts BenchmarkMatrix.tsx, PROGRESS_DIARY.md.
- 2026-12-20 03:33 CET — Slice 5 — Duplicate and reorder presets. Files: config.rs hf_importer.rs models.rs server.rs src/types.ts ModelProfileModal.tsx, PROGRESS_DIARY.md.
- 2026-12-20 03:35 CET — Slice 6 — Sequential model download queue. Files: queue.rs server.rs lib.rs src/App.tsx src/types.ts ImportModelTab.tsx, PROGRESS_DIARY.md.
- 2026-12-20 03:38 CET — Slice 7 — Dashboard shortcuts, modal escape and responsive spacing. Files: src/App.tsx src/index.css ModelProfileModal.tsx CommandPalette.tsx StorageTab.tsx LogsTab.tsx tests/dashboard.cjs .github/workflows/phase6.yml, PROGRESS_DIARY.md.
- 2026-12-20 03:40 CET — Slice 8 — Windows release verification and portable installer. Files: benchmark.rs server.rs diagnostics.rs .github/workflows/phase6.yml scripts/Deploy-Phase6.ps1, PROGRESS_DIARY.md.
- 2026-12-20 03:52 CET — Slice 8 verification — pinned Node 24 checkout and artifact actions in .github/workflows/phase6.yml. Updated PROGRESS_DIARY.md.
- 2026-12-20 04:07 CET — Slice 8 build and artifact verification complete. Final results recorded in PROGRESS_DIARY.md.
- 2026-12-20 05:27 CET — Audit Critical #1 & #2 fixed on phase6/preflight. Files: paths.rs rocm_updater.rs fast_download.rs updates.rs server.rs, PROGRESS_DIARY.md. `cargo test --manifest-path src-tauri\Cargo.toml` passed (46 passed, 0 failed, 0 warnings).
- 2026-12-20 05:30 CET — Audit Medium #3 fixed on fix/phase6-audit. Files: paths.rs flag_codec.rs server.rs window.rs, PROGRESS_DIARY.md. `cargo test` passed (49 passed, 0 failed, 0 warnings), including real Windows junction test.
- 2026-12-20 05:31 CET — Audit Medium #4 fixed on fix/phase6-audit. Files: diagnostics.rs server.rs lib.rs, PROGRESS_DIARY.md. `cargo test` passed (50 passed, 0 failed, 0 warnings).
- 2026-12-20 19:29 CET — Audit Medium #5 fixed on fix/phase6-audit. Files: config.rs fast_download.rs server.rs, PROGRESS_DIARY.md. `cargo test` passed (53 passed, 0 failed, 0 warnings).
- 2026-12-20 19:31 CET — Audit Medium #6 fixed on fix/phase6-audit. Files: fast_download.rs hf_importer.rs server.rs, PROGRESS_DIARY.md. `cargo test` passed (53 passed, 0 failed, 0 warnings).
- 2026-12-20 19:32 CET — Audit Medium #7 fixed on fix/phase6-audit. Files: fast_download.rs, PROGRESS_DIARY.md. `cargo test` passed (54 passed, 0 failed, 0 warnings).
- 2026-12-20 19:33 CET — Audit Medium #8 fixed on fix/phase6-audit. Files: fast_download.rs rocm_updater.rs hf_importer.rs server.rs, PROGRESS_DIARY.md. `cargo test` passed (55 passed, 0 failed, 0 warnings).
- 2026-12-20 19:35 CET — Audit Low #9 fixed on fix/phase6-audit. Files: telemetry.rs server.rs src/App.tsx, PROGRESS_DIARY.md. `npx.cmd tsc --noEmit` and `cargo test` passed (55 passed, 0 failed, 0 warnings).
- 2026-12-20 19:39 CET — Audit Low #10 & #11 fixed on fix/phase6-audit (`e2422b4`). Files: win32_process.rs hf_importer.rs server.rs, PROGRESS_DIARY.md. Full verification passed: `tsc --noEmit`, `npm.cmd run build`, `cargo test` (55 passed, 0 failed, 0 warnings), `npx.cmd tauri build --no-bundle` (0 warnings).
- 2026-12-20 21:14 CET — Proportional Window Scaling implemented on `feat/proportional-window-scaling`. Files: window.rs lib.rs src/components/Preferences.tsx, PROGRESS_DIARY.md. Full verification passed: `tsc --noEmit`, `npm.cmd run build`, `cargo test` (58 passed, 0 failed, 0 warnings), `npx.cmd tauri build --no-bundle` (0 warnings).
- 2026-12-20 22:27 CET — VRAM & Context-Fit Guardrail implemented on `feat/vram-context-guardrail`. Files: vram_fit.rs lib.rs src/types.ts src/components/VramFitBar.tsx src/components/ModelProfileModal.tsx src/App.tsx, PROGRESS_DIARY.md. Full verification passed: `tsc --noEmit`, `npm.cmd run build`, `cargo test` (62 passed, 0 failed, 0 warnings), `npx.cmd tauri build --no-bundle` (0 warnings).
- 2026-12-20 22:50 CET — Deployed `9B94668CDCF456D2D0FE973DA1EF74180A105DB72A7AF07FDED00F40D91EE1E1` to `E:\AIAI\aiai-launcher.exe` (backup: `E:\AIAI\aiai-launcher.exe.20261220-225031.bak`, alive PID 13208). Added `mmproj`/partial `-ngl` test (`de8c11f`, 63/63 passing). Merged into `main` (`d172f73`).
- 2026-12-20 22:58 CET — Custom NSIS installer implemented on `feat/custom-installer`. Files: main.rs paths.rs config.rs tauri.conf.json windows/installer-hooks.nsh, PROGRESS_DIARY.md. `tsc`, `build`, `cargo test` (65 passed, 0 failed, 0 warnings), and `npx.cmd tauri build --bundles nsis` (0 warnings) passed. Installer SHA-256: `47AFD1F7139BF72F82897742999A51818DB51164E30EE92B82F4B489552EDF79`.
- 2026-12-20 23:01 CET — Isolated NSIS installer smoke tests all passed (fresh install, marker consumption, upgrade safety, non-destructive uninstall, `E:\AIAI` untouched). Merged `feat/custom-installer` into `main` (`c0554fe`) and pushed to `origin/main`.
- 2026-12-20 23:04 CET — Phase 1: Tagged `v0.1.0` on `9654e66`, pushed tag, and published GitHub Release (`https://github.com/Kinetix288/AiAi/releases/tag/v0.1.0`) with `AIAI Launcher_0.1.0_x64-setup.exe`.
- 2026-12-20 23:05 CET — Phase 2 (`feat/installer-polish`): Added `README.md` (install modes, custom models dir, silent CLI `/D=` ordering rule, non-destructive uninstall) and `load_or_create_ignores_invalid_or_overlapping_installer_marker` test. `tsc`, `build`, `cargo test` (66 passed, 0 failed, 0 warnings).
- 2026-12-20 23:06 CET — Phase 3 (`chore/health-audit`): Fixed remaining hardcoded `E:\AIAI` root in `win32_process::open_web_ui` (now uses active `PortablePaths`) and updated `diagnostics::health_check` to validate external `models_dir` with `check_models_dir` and generic `"Install drive"` disk-space label. `tsc`, `build`, `cargo test` (66 passed, 0 failed, 0 warnings).
- 2026-12-20 23:10 CET — v0.2.0 Phase 1 (`feat/gguf-vram-parser`): Added bounded zero-dep GGUF v2/v3 header parser (`gguf.rs`) and wired exact per-layer K/V cache math + native `context_length` overflow warning + `gguf_exact`/`heuristic_fallback` indicator into `vram_fit.rs`, `lib.rs`, `types.ts`, and `VramFitBar.tsx`. `tsc`, `build`, `cargo test` (**71 passed**, +5 tests, 0 warnings).
- 2026-12-20 23:12 CET — v0.2.0 Phase 2 (`feat/model-dir-migration`): Added non-destructive `migration.rs` (overlap validation, live free space check, streaming `.migrate.part` copy + SHA-256 verification, mid-copy cancel cleanup, atomic `config.toml` + `model_path` rewrite, originals preserved), registered `preview_model_migration`/`start_model_migration`/`cancel_model_migration` in `lib.rs`, and added compact relocation UI in `Preferences.tsx`. `tsc`, `build`, `cargo test` (**74 passed**, +3 tests, 0 warnings).
- 2026-12-20 23:16 CET — v0.2.0 Phase 3 (`feat/nsis-wizard-page`): Upgraded `installer-hooks.nsh` to pre-extraction `nsDialogs` Model Storage wizard page with Browse, live `${DriveSpace}` free-space warning (< 10 GiB), overlap validation, silent `/MODELSDIR=` support, and upgrade/uninstall preservation. Rebuilt NSIS installer (`A3A84296C9B7C589098D579589FA2048C7418EEA2D23FF112D0F273B82FCF046`, 0 warnings) and passed all isolated smoke tests in `E:\Temp\aiai-loop-test\`.
- 2026-12-20 23:18 CET — v0.2.0 Phase 4 (`feat/launcher-updates`): Added `LauncherUpdateInfo`, strict semver comparison (`parse_semver`/`is_newer_semver`), `match_launcher_installer_asset`, offline/rate-limit handling in `updates.rs`, and non-intrusive update banner with Release Notes link & SHA-256 in `App.tsx`. `tsc`, `build`, `cargo test` (**76 passed**, +2 tests, 0 warnings).
- 2026-12-20 23:19 CET — v0.2.0 Phase 5 (`chore/release-workflow`): Added `.github/workflows/ci.yml` (PR/main verification) and `.github/workflows/release.yml` (`v*` tag + `workflow_dispatch` dry-run NSIS bundling, `SHA256.txt`, draft GitHub Release), documented CI/Release flow in `README.md`, validated workflow YAML.
- 2026-12-20 23:22 CET — v0.2.0 Phase 6 (Full Integration Sweep): Audited all new paths (zero hardcoded `E:\AIAI` in runtime code, 0 warnings), verified `tsc`, `build`, `cargo test` (**76 passed, 0 failed, 0 warnings**), and built final NSIS installer (`2,870,058` bytes, SHA-256 `50661FAB22C296880FFC5A5BE35EBF054C1BE11E46F5C1488ACE8A59F98A964D`). `E:\AIAI` untouched.

## Decisions & Gotchas

- The GitHub repository root is the launcher project. PHASE5_PLAN.md describes work absent from main.
- The previous Windows session built Phase 5 from E:\workspace\phase5\aiai-launcher. Its release matched the deployed executable at that time. The executable alone cannot supply source changes.
- The staged archive contains changed files under aiai-launcher/ plus a Windows transfer script. Check changes against main before applying. Preserve generate-icons.mjs. Only IMPLEMENTATION_PLAN.md was approved for removal.
- Keep writes portable, destroy WebView2 on tray close and avoid central AI services. Verify and document each slice before the next checkpoint. Windows testing and deployment require a Windows environment.
- The transfer manifest matched GitHub originals including line-ending normalization. No transfer script was executed.
- The launcher no longer probes another process with the API key. Safe recovery builds a temporary profile with no adapters or speculation. The free port is persisted only on explicit switch.
- Read-only checks use an allowlist of report fields, with a second secret masking pass. Warn below 10 GiB. Never show raw TOML parse errors.
- Only the dashboard requests slots, with no overlapping polls. Tray idle management uses aggregate metrics and conservatively skips unload on unknown activity. Cancel drops the launcher-owned benchmark request. External clients retain cancellation control.
- Keep the newest 100 rows plus each older winning run. Ties go to the latest. CSV exports the selected model and preset in newest-first order.
- An explicit order list keeps existing map-based TOML compatible. The console and tray consume the same ordered model snapshot. Clones have independent args and LoRA settings.
- One Rust worker owns the session queue across dashboard closure. Pending items are in memory. Partial payloads keep Phase 5 disk resume semantics. A failed job does not block the rest.
- CI uses isolated Playwright Core with Edge against built assets and mocked Tauri, no app dependency. Test 1040x700 at 100%, 110% and 125%.
- Tests were added alongside each slice. Final Windows jobs build and verify in parallel. Package deploy script checks SHA-256 before copying, after staging and after atomic replacement, preserving the previous executable in portable cache.
- The only verification warning came from GitHub Actions. The two action revisions use node24. No launcher dependencies changed.
- Use run 50572601513, which supersedes run 50571565117. Changes remain on phase6/preflight, main unchanged.
- Audit Critical #1 (ROCm rollback data loss): `validate_install_dir` and `PortablePaths::validate_runtime_dir` require the dedicated canonical `<root>\llama-cpp-rocm` folder, reject `..`, symlinks/junctions/reparse points, and overlap with `models_dir`, `logs_dir`, or `cache_dir`. `apply_update_with_verifier` no longer deletes a pre-existing `.bak` before checking the live install—it stops for manual recovery so retries after interruption cannot erase the sole rollback copy.
- Audit Critical #2 (resumed runtime download integrity): `GhAsset.digest` / `RuntimeUpdateInfo.asset_sha256` parse trusted SHA-256 digests (`parse_sha256_digest`). `rocm_updater::download_zip_with_progress` and `server.rs` fail closed if the digest is missing/invalid or mismatches before rename/extraction, invalidating bad `.part` / `.meta.json` staging files. `fast_download.rs` requires a non-empty validator (`identity` or `ETag`) to resume, cleans stale metadata on fresh restart, and runs `sync_data()` before checkpointing progress metadata.
- Audit Medium #3 (portable paths bypass): `PortablePaths::check_write` rejects symlinked/junctioned portable roots and any reparse-point ancestor along the path. `flag_codec.rs` handles `--flag=value` deduplication and adds `remove_flag`. `assemble_server_args` strips custom `--slot-save-path` (space & equals forms) after all layers and re-applies only the portable value when enabled. `server.rs` checks `check_write` before creating `slots/` and `window.rs` checks `check_write` before writing `window_state.json`.
- Audit Medium #4 (custom secrets CLI scrubber): `redact_cli_args` masks `--api-key`, `--hf-token`, `--token`, and `--access-token` in both space and `=` forms (case-insensitive flag match). `redact_cli_args_with_config` also runs `diagnostics::redact` (longest-first replacement) across all args and the final Debug Summary.
- Audit Medium #5 (raw error/log redaction): `config.rs` reports only safe line/column locations on TOML parse errors (never quoting raw lines). `fast_download.rs` strips URLs/query tokens via `safe_http_err`/`strip_urls`. `server.rs` pipes child stdout/stderr through `pipe_redacted_stream` (with rolling overlap buffer for split secrets) and redacts crash-tail/log-tail reads.
- Audit Medium #6 (cancel stall / publish after cancel): `fast_download.rs` races probe and worker header sends against `cancel.changed()`. `hf_importer.rs` adds `finalize_and_verify_part_with_cancel` and checks cancellation before hashing and before `fs::rename`. `server.rs` cleanup now includes `.part.meta.json.tmp` and surfaces non-`NotFound` removal errors in `last_status_note`.
- Audit Medium #7 (mid-download range fallback): `fast_download.rs` wraps attempts in a retry-once loop returning `FetchError::RetryFull` on ignored/malformed ranges (200 or mismatched `Content-Range`). Peers finish/drop before staging files are cleared and the download restarts from 0 as a single length-checked GET. Auth errors and cancellations are never retried.
- Audit Medium #8 (failed updates stranded parts): `fast_download::remove_staging_files` now returns non-`NotFound` removal errors instead of ignoring them. `server.rs`, `rocm_updater.rs`, and `hf_importer.rs` clean corrupt staging files on hash mismatch and surface any cleanup failures while leaving resumable network failures and originals untouched.
- Audit Low #9 (telemetry lifecycle gating): `telemetry::poll_live_telemetry` re-checks `still_active()` (run identity + Ready/Generating status) after DXGI and before `/metrics`. `src/App.tsx` gates telemetry and log polling on `document.visibilityState` (`docVisible`) and reads logs once during sleep/error instead of polling every 1.5s.
- Audit Low #10 & #11 (browser fallback boundary & stale code): `win32_process::open_web_ui` validates `E:\AIAI\cache\browser` in `app_mode` and returns an error instead of silently falling back to the C: default browser profile when Chromium is missing; shell fallback is explicitly scoped to `app_mode = false`. Removed unread `RunningProcess.logs` clone in `server.rs` and stale downloader comment/`#[allow(clippy::too_many_arguments)]` on `hf_importer::authenticated`. Retained `PortablePaths::resolve`/`default_root` until external callers are checked.
- Proportional Window Scaling: Single source of truth in `window.rs` (`BASE_WIDTH = 1340`, `BASE_HEIGHT = 860`, `BASE_MIN_WIDTH = 1040`, `BASE_MIN_HEIGHT = 700`). `compute_scaled_window_bounds` scales target and min sizes proportionally, clamps to the monitor's logical work area (accounting for taskbar and DPI), and nudges windows back inside all four edges without auto-maximizing. `Bounds.scale` (`#[serde(default)]`) tracks the last applied scale in `window_state.json` so manual resizes/drags are preserved. `apply_window_scale` runs on scale button clicks in `Preferences.tsx` and on `save`/`restore` when scale changes; CSS `zoom` on `:root` scales the entire UI uniformly.
- VRAM & Context-Fit Guardrail: Unified Rust estimator in `vram_fit.rs` (`DEFAULT_VRAM_CEILING_MB = 20480`, `ROCM_OVERHEAD_MB = 1280`, `FIT_THRESHOLD_RATIO = 0.85`). Estimates weights (scaled by `-ngl`), optional `mmproj`, KV cache (K/V quant factors across `f16`/`q8_0`/`q4_0`), and ROCm overhead against live DXGI GPU ceiling. `fit_context_to_vram` snaps to the highest safe tier (`4096`–`131072`) or surfaces clear advice when even `4096` overflows. Exposed via `estimate_vram_fit` and `fit_context_to_vram_cmd`, integrated into `VramFitBar.tsx`, `ModelProfileModal.tsx` (live draft update), and `CONSOLE` (with non-blocking overflow banner offering Fit Context & Launch or Launch Anyway).
- Custom NSIS Installer: Uses Tauri v2 `bundle.targets: ["nsis"]` (`installMode: "currentUser"`) with `src-tauri/windows/installer-hooks.nsh`. `main.rs` now calls `PortablePaths::resolve()` instead of hardcoding `E:\AIAI`. `paths.rs` allows `models_dir` on a separate drive via `check_models_dir` while strictly rejecting `..`, symlinks/reparse points, and overlap with `logs_dir`/`cache_dir`/`llama-cpp-rocm`. On fresh install (no existing `config.toml`), the installer writes the chosen folder (or `/MODELSDIR=...`) to `cache/install_models_dir.txt`, which `AppConfig::load_or_create` consumes once and removes. Upgrades and uninstalls are non-destructive and never delete `config.toml`, saved profiles, or model files.

## Known Issues / Broken State

The cloud runner cannot reach the user's Windows E: drive. Installed binary hash, native WebView2 tray memory, C: filesystem activity, real ROCm inference and live downloads are not verified. Only launcher-owned benchmark generation can be cancelled in-app. External clients must cancel their own requests.

## Next Exact Step

`main` is up to date with Phase 6, all 11 audit fixes, Proportional Window Scaling, VRAM & Context-Fit Guardrail, and the verified Custom NSIS Installer (`47AFD1F7139BF72F82897742999A51818DB51164E30EE92B82F4B489552EDF79`). Run remaining manual GUI/hardware checks on `E:\AIAI\aiai-launcher.exe` when convenient.

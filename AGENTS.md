# AiAi Launcher

Portable Windows 11 tray controller for a local llama-server with ROCm/HIP.
Read [PROGRESS_DIARY.md](PROGRESS_DIARY.md) for the verified baseline and pending deployment.
Check [AUDIT_NOTES.md](AUDIT_NOTES.md) before touching downloads, runtime updates or diagnostics.

## Layout

- `src/App.tsx` owns Dashboard state and polling. See `components/`, `utils/` and `types.ts` under `src/` for controls, helpers and IPC types.
- `src-tauri/src/main.rs` sets up portable paths before Tauri. `lib.rs` registers commands and handles startup and exit.
- `paths.rs` and `config.rs` manage storage and TOML. `window.rs` and `tray.rs` own native UI lifecycle.
- `server.rs`, `win32_process.rs` and `flag_codec.rs` manage the child process, job and launch arguments.
- `telemetry.rs`, `benchmark.rs`, `logs.rs` and `diagnostics.rs` cover monitoring and reports.
- `models.rs`, `storage.rs`, `queue.rs`, `hf_importer.rs` and `fast_download.rs` handle profiles, imports and resume.
- `updates.rs` checks releases. `rocm_updater.rs` replaces and verifies the runtime.

## Guardrails

- Keep all launcher-owned writes under `E:\AIAI\`, including temp, profiles, logs, downloads and GPU caches. Validate final destinations and reject escaping links. Treat external models as read-only.
- Require 0 MB idle WebView2 RAM in tray-only mode. Create the Dashboard on demand and destroy it on close. Keep the tray and Rust queue independent of the window.
- Poll `/slots` only with an open, active Dashboard and a ready or generating server. Tray supervision uses aggregate metrics. Stop inference polling on sleep.
- No central API, thermal monitoring or embedded chat. Keep inference local with explicit LAN opt-in. Keep HF tokens and LAN keys out of logs, previews, errors and exports.
- Preserve user TOML, models and rollback data. Verify downloads before replacement.

## Windows PowerShell from the repo root

Use an E: workspace and E: tool caches. Point TEMP, TMP and TMPDIR at an existing E: scratch folder before tests. Tests bypass launcher startup.

```powershell
npm.cmd ci
npx.cmd tsc --noEmit
npm.cmd run build
cargo test --manifest-path src-tauri\Cargo.toml
npx.cmd tauri build --no-bundle
```

For development run `npx.cmd tauri dev`. This uses the real portable root.
For the mocked Edge smoke test, build first and follow the workflow in `.github/workflows/` to set NODE_PATH to isolated playwright-core 1.52.0, then run `node tests/dashboard.cjs`.

## Deploy only when requested

Quit the launcher from the tray. Extract the verified Windows release into a separate E: folder.
From that folder run `.\Deploy-Phase6.ps1` alongside `SHA256.txt` and `aiai-launcher.exe`.
Compare `Get-FileHash E:\AIAI\aiai-launcher.exe -Algorithm SHA256` with the release hash. Record verified results in the diary.

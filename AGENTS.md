# AiAi Launcher

Portable Windows 11 tray controller for a local llama-server with ROCm/HIP.
Read [PROGRESS_DIARY.md](PROGRESS_DIARY.md) for the verified baseline and pending deployment.
Check [AUDIT_NOTES.md](AUDIT_NOTES.md) before touching downloads, runtime updates or diagnostics.

## Standing paired update rule for Codex and Antigravity

- Use `E:\workspace\release020\repo` as the development checkout. Current work is on `feat/searxng-mcp`. Read the diary for branch changes.
- After every launcher code change, test it, then use `npm.cmd run build:pair` and `npm.cmd run check:pair` from that checkout. Ordinary frontend builds do not publish the pair. For documentation-only changes, check the pair without rebuilding.
- Developer output is `E:\workspace\release020\repo\src-tauri\target\release\aiai-launcher.exe`. Use a separate scratch AIAI_ROOT for developer tests.
- The user's experiment copy is `E:\AiAI launcher\aiai-launcher.exe`. Keep this path stable. The move is complete. Future builds need write access to the new folder. Never recreate the previous copy after moving. Deliver the same launcher bytes and AIAI-BUILD.json to both. Preserve personal configuration, models, chats, logs, caches and runtime. Never copy those into Git.
- When access to the user directory is unavailable, `node scripts/paired-build.mjs stage` produces a verified pending build under `src-tauri/target/pending` and restores the previous pair. Report that installation is pending. With both apps closed, the user runs `node "E:\workspace\release020\repo\scripts\paired-build.mjs" apply` to verify and update both copies. Verify with check:pair afterward. Never silently enable PC tools in personal profiles.
- If a copy is locked, leave the session running, report the pending update and retry when closed. Do not fork another preview path. After an interrupted build verify no build is active before removing a stale `.aiai-pair.lock` in the workspace parent.
- Record the verified hash and outstanding work at the top of PROGRESS_DIARY.md. Keep the feature branch and handoff synced with GitHub. Do not merge main, publish a tag or rebuild NSIS without a separate request.
- **Never write to E:\AIAI.** It is the protected live install, outside this pair. Verify its executable SHA-256 stays `9B94668CDCF456D2D0FE973DA1EF74180A105DB72A7AF07FDED00F40D91EE1E1`.

## Layout

- `src/App.tsx` owns Dashboard state and polling. See `components/`, `utils/` and `types.ts` under `src/` for controls, helpers and IPC types.
- `src-tauri/src/main.rs` sets up portable paths before Tauri. `lib.rs` registers commands and handles startup and exit.
- `paths.rs` and `config.rs` manage storage and TOML. `window.rs` and `tray.rs` own native UI lifecycle.
- `server.rs`, `win32_process.rs` and `flag_codec.rs` manage the child process, job and launch arguments.
- `telemetry.rs`, `benchmark.rs`, `logs.rs` and `diagnostics.rs` cover monitoring and reports.
- `models.rs`, `storage.rs`, `queue.rs`, `hf_importer.rs` and `fast_download.rs` handle profiles, imports and resume.
- `updates.rs` checks releases. `rocm_updater.rs` replaces and verifies the runtime.

## Guardrails

- Keep all launcher-owned writes under the isolated portable root, including temp, profiles, logs, downloads and GPU caches. Validate final destinations and reject escaping links. Treat external models as read-only.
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

Before any debug launch set `$env:AIAI_ROOT` to an isolated E: test directory. Debug defaults can point at the protected installation.
For the mocked Edge smoke test, build first and follow the workflow in `.github/workflows/` to set NODE_PATH to isolated playwright-core 1.52.0, then run `node tests/dashboard.cjs`.

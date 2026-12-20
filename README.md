# AIAI Launcher

Portable Windows 11 system-tray controller for local `llama-server` with AMD ROCm/HIP.

- **Zero idle WebView2 RAM** when closed to the system tray (Dashboard window is created on demand and destroyed on close).
- **Portable layout**: launcher-owned writes (`config.toml`, `logs/`, `cache/`, `cache/webview2/`, `llama-cpp-rocm/`) stay inside the install directory—zero writes to `C:\Users\...\AppData`.
- **VRAM & Context-Fit Guardrail**: live segmented VRAM breakdown (Weights + Vision + KV Cache + ROCm overhead) with 1-click **Fit Context to VRAM** snapping across standard tiers.
- **Proportional Window Scaling**: `100%` / `110%` / `125%` UI scaling resizes the native dashboard window proportionally with monitor work-area clamping.

## Windows Installer & Storage Setup

Download `AIAI Launcher_<version>_x64-setup.exe` from [GitHub Releases](https://github.com/Kinetix288/AiAi/releases).

### Install Modes

1. **Interactive Wizard (Recommended)**
   - Installs per-user (`currentUser`, no admin elevation required for custom folders like `E:\AIAI`).
   - Lets you choose the **Application Install Directory** (e.g. `E:\AIAI`).
   - On a fresh install (when no `config.toml` exists yet), prompts to keep AI models in `<install_dir>\models` or pick a **separate Model Storage Directory** on another drive (e.g. `D:\AI-Models`).
   - On first launch, the launcher consumes the one-time `cache\install_models_dir.txt` marker, writes `config.toml` with your chosen `models_dir`, and deletes the marker.

2. **Silent / Unattended CLI Install**
   ```powershell
   "AIAI Launcher_0.1.0_x64-setup.exe" /S /MODELSDIR=D:\AI-Models /D=E:\AIAI
   ```
   > **Important NSIS ordering rule:** `/D=<install_dir>` **must** be the final argument on the command line and **must not** be wrapped in quotes, even if the path contains spaces.

### Non-Destructive Upgrades & Uninstalls

- **Upgrades**: Re-running the installer over an existing installation preserves `config.toml`, saved model profiles, presets, and `models_dir` untouched (the model-folder prompt is skipped and no marker is written).
- **Uninstalls**: Running `uninstall.exe` (or `uninstall.exe /S`) removes only the launcher binaries—your `config.toml`, logs, saved profiles, and model files (`.gguf`) are **never** deleted.

### Model Directory Validation Rules

- `models_dir` may live inside the install directory or on a separate drive.
- Relative paths, `..` parent traversal, symbolic links / NTFS junctions, and paths overlapping launcher-owned folders (`logs/`, `cache/`, `llama-cpp-rocm/`) are rejected; invalid first-run installer markers fall back safely to `<install_dir>\models`.

## Building from Source (Windows PowerShell)

```powershell
npm.cmd ci
npx.cmd tsc --noEmit
npm.cmd run build
cargo test --manifest-path src-tauri\Cargo.toml
npx.cmd tauri build --bundles nsis
```

## CI & Automated Releases

- **CI (`.github/workflows/ci.yml`)**: Runs `tsc --noEmit`, `npm run build`, and `cargo test` on every PR and push to `main`.
- **Release (`.github/workflows/release.yml`)**: Triggered by pushing a `v*` tag (e.g. `git tag -a v0.2.0 -m "v0.2.0" && git push origin v0.2.0`) or manually via `workflow_dispatch` (defaults to `dry_run: true`). Builds the NSIS installer, generates `SHA256.txt`, uploads artifacts, and creates a draft GitHub Release with silent install instructions.

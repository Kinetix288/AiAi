# AIAI Launcher v0.2.0

A Windows 11 tray controller for a local `llama-server` with AMD ROCm/HIP. Closing the Dashboard destroys its WebView2 window. Reopen it from the tray. The Dashboard supports 100%, 110% and 125% scaling.

## Install or upgrade

Download the x64 NSIS installer and `SHA256.txt` from [GitHub Releases](https://github.com/Kinetix288/AiAi/releases). Compare the full checksum before running setup.

```powershell
Get-FileHash '.\AIAI Launcher_0.2.0_x64-setup.exe' -Algorithm SHA256
```

Choose a writable application directory for this user. The release build normally keeps `config.toml`, logs, cache, WebView2 data and the runtime beside the executable. Setting `AIAI_ROOT` overrides that location.

On a fresh install, choose the default `models` subfolder or a separate **Model Storage Directory**. Below 10 GiB free, the wizard warns and asks whether to continue. Choose **No** to change folders. Silent setup skips this check.

```powershell
& '.\AIAI Launcher_0.2.0_x64-setup.exe' /S /MODELSDIR=D:\AI-Models /D=E:\Apps\AiAi
```

Keep `/D=` last and unquoted. On first launch the app reads `cache\install_models_dir.txt`, removes the readable marker and saves the selected folder to `config.toml`. An invalid choice falls back to the default. Use an absolute path without parent traversal, symlinks, junctions or overlap with cache, logs or the runtime.

For upgrades, install over the existing application directory. When `config.toml` exists, setup skips the model prompt and marker so the existing preferences and profiles remain in use. The uninstall hook preserves user data and models. Back up your configuration and models before upgrading.

## Estimate VRAM and choose context

The Dashboard shows estimated weights, vision, KV cache and ROCm overhead. The launcher reads a bounded GGUF v2/v3 header, looking for shard one when you select a later split file. The **GGUF** badge indicates metadata-based KV sizing and **EST** marks the fallback. With sufficient metadata it calculates KV cache from the model architecture. Otherwise it uses a heuristic. Both results are estimates of total VRAM.

Watch for a warning when the requested context exceeds the model's native context. **Fit Context to VRAM** selects a standard context tier. Check actual GPU use after loading.

## Relocate models

1. Open **Preferences → Model Storage Relocation**. Enter a new absolute folder outside the current model tree and select **Preview**.
2. Check free space and filename conflicts. Copying needs room for the GGUFs plus 512 MiB of headroom. Matching destination files can be overwritten.
3. Keep **Copy & SHA-256 verify existing GGUFs** selected to copy and verify each file. Clear it only if the models already exist at their intended relative paths.
4. Select **Relocate Models Directory**. After success, the launcher updates the model directory and profile paths under the old directory. Originals remain in place. If you cancel, previously completed copies may remain. Verify the new paths before removing any originals.

## Launcher update notifications

The Dashboard checks GitHub Releases and displays a banner for a newer version. **Release Notes** opens the project release when a valid link is available. Hover over the checksum prefix to see the full installer digest when provided. Dismissal is saved for that version. Download and run the installer yourself to upgrade.

## Build and test on Windows

Use Node.js with npm, Rust with the MSVC toolchain, Visual Studio C++ Build Tools and WebView2. In debug builds, set `AIAI_ROOT` to an isolated directory before launching to avoid using an existing development install.

```powershell
npm.cmd ci
npx.cmd tsc --noEmit
npm.cmd run build
cargo test --manifest-path src-tauri\Cargo.toml
npx.cmd tauri build --bundles nsis
```

Find the installer under `src-tauri\target\release\bundle\nsis\`.

## CI and release workflow

- [CI](.github/workflows/ci.yml) runs TypeScript, Vite and Rust tests for pull requests targeting main and pushes to main. Pushes changing only the README or progress diary are skipped.
- [Release](.github/workflows/release.yml) repeats those checks, builds NSIS and uploads the installer and `SHA256.txt` as `aiai-launcher-nsis`. A manual run defaults to a dry run. Pushing a `v*` tag creates a **draft** release. Review its assets and checksum before publishing.

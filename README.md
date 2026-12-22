# AIAI Launcher · v0.3.0 preview

A Windows 11 tray controller for a local `llama-server` with AMD ROCm/HIP. Closing the Dashboard destroys its WebView2 window. Reopen it from the tray. The Dashboard supports 100%, 110% and 125% scaling.

## Preview workflow

- **Dashboard → Optimize** checks AMD VRAM, free physical RAM, split files and GGUF layers. Review the speed or long-context draft before saving. Estimates reserve 15% VRAM and 3 GiB of RAM. Shared memory plans apply context and KV changes to every preset. Weight distribution, other applications and runtime overhead can change actual fit.
- **Optimize → Compare presets** estimates memory. Sampling JSON transfers only five numeric sampling flags. Previous profiles are held in memory for the last 12 saves across models. Restoring replaces the draft including tool choices. Review Folders & shell and Modes & MCP before saving.
- **Save profile** keeps the current session. A pending-settings card offers a cancellable restart after at least eight seconds of idle metrics. Unknown metrics prevent automatic restart. New traffic can still race a restart. **Performance & benchmarks → Compare speeds** restarts with confirmation for each preset, tests the original last and ranks generation speed. Stopping leaves the current preset active.
- **Modes & MCP** is per preset. Custom preserves existing behavior, including the optional full-session shell. Chat and Long context use localhost without managed tools. Apply the longer window separately under Optimize. Private adds --offline and does not provide OS network isolation. Research uses the existing SearXNG setup. Remove conflicting custom tool flags before switching to managed modes.
- **Coding and Agent** can expose local notebook search and three fixed operations. Windows prompts separately for each directory listing, subdirectory listing or Windows version request. Listing is limited to the launcher's workspace subfolder. The last 100 approval decisions are stored in tool-decisions.log. The separate Custom shell has full user permissions once approved for the session.
- **Agent** supports one trusted private IPv4 HTTP MCP server per preset. Enter IP:port to use /mcp, a full URL, or import a single URL-only mcpServers JSON entry. Use Test and list tools, select individual tools, save and restart. The bridge supports MCP 2025-03-26 with JSON or single-line SSE replies, up to 64 advertised names and 32 selections. No credentials, redirects or imported executables. Enabled remote tools can transmit data or make changes without Windows prompts. Only use trusted endpoints. Plain SearXNG belongs in Research.
- **Notes** stores a local plain-text notebook per model, up to 256 KiB. Paste a summary or append TXT/Markdown, then save separately before changing tabs. Saving an empty notebook removes it. Enabled models can retrieve matching lines. No automatic chat import. Saved evidence lookup returns up to three historical excerpts from source retention. Verify current claims separately.
- **Runtime** can request a specific lower build after Check Now with the model unloaded. It requires a stable Windows gfx110X ZIP with a trusted SHA-256 from the latest 50 upstream releases. The existing installer verifies the archive and ROCm0 and rolls back failed installations.

## Install or upgrade the published v0.2.0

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

## Open an existing GGUF

Choose **Open GGUF** on the Dashboard or Models page, then select a file on any local drive. For a split model, select any shard with the complete set in the same folder. AiAi selects the first shard and saves the original path in the profile. Reopening the same path keeps its settings. You can keep separate profiles for equal filenames in different folders.

Click **Launch** if the server is stopped. Switching to a different model while ready restarts the server. Wait for loading or generation to finish before switching. **Unlink** removes an external profile and keeps the original files. Use **Models > Import options** for a separate copy.

### Troubleshooting ROCm startup

Keep the runtime's support folders beside the DLLs when preparing a portable installation. For builds that ship them, include `.kpack`, `hipblaslt` and `rocblas` with their full directory structure. A missing Tensile library can cause the first inference to fail even after the model file opens.

### Automatic launch recovery

After a normal launch reaches Ready, AiAi remembers working tuning values under `cache/launch-recovery`. If llama-server exits before Ready after a tuning change, AiAi retries **once**. It prefers the same preset and can use the same model’s last successful tuning for a new preset. This needs a successful launch with this build first.

**Review settings** opens the working copy. **Save profile** keeps it for future launches. Cancel leaves your saved edits intact. The working copy can include model-wide memory and shared arguments. PC tools still require approval.

Recovery skips identical commands and incompatible changes to custom arguments, PC tools or source retention. Snapshots are tied to the primary GGUF and server executable by path, size and modification time. Canceling a load, a port conflict, a crash after Ready, or a failed recovery does not trigger a retry. The manual fallback is still available.

If the runtime reports that a quantized V cache requires Flash Attention, try **Restart with Safe Fallback**. It uses a 16,384-token context, one slot, Q8_0 keys and F16 values with Flash Attention off. Saved profiles stay intact. For normal launches with Flash Attention explicitly off, AiAi also substitutes F16 for a quantized V cache. If a driver disables Flash Attention automatically, choose F16 in the model profile.

## Launch options and PC tools

Open **Dashboard > Launch options** for the selected model, or use **Models > Model profile > Launch options**. Choose the preset in the header. Expand a category or type to reveal matches. Search by setting name, flag or description and filter by category. The list comes from the installed llama-server's help output on demand. A checkmark means the option is explicitly set. Unchecked options can still be enabled by runtime defaults. Settings with values show a field or dropdown. See **Configured only** for overrides.

Some entries are informational. Flags that exit the server or were removed cannot be used for a normal launch. Use the existing model, network, credential and memory settings for managed options. Use the individual tools below in place of the broad agent proxy. Manual commands can be edited in **Command preview · Edit startup command**.

### Share selected folders

1. Open **Dashboard > Folders & shell**. Keep LAN off and use Custom, Coding or Agent. Choose **Add folder** to share up to eight local subfolders with the selected preset.
2. Choose **Save profile** and launch, or **Apply & Restart**. In Chat enable Server Tools. Try asking the model to list folder 1 with an empty relative path using `list_shared_folder`.
3. Review the full path in the Windows prompt for each listing or text read. Only approve trusted requests. Listings return up to 100 names. `read_shared_text` supports UTF-8 files up to 32 KiB. Parent paths, links, drive roots and UNC shares are blocked. Results are shared with the requesting client. Other tools such as remote MCP servers have their own permissions.
4. To revoke access immediately stop the server. Remove the folder from the preset and save. Unrestricted native file and shell controls are mutually exclusive with shared folders. A full shell already has access to files your account can reach.

### Running local commands

1. Select the model and preset you want to use. Keep the server on localhost.
2. In **Dashboard > Folders & shell** in Custom mode, enable **Run commands on this PC**. The launcher adds `exec_shell_command` to `--tools`. Leave **Tool execution environment** unset for Windows. File tools can be selected individually. A shell already has access to files under your account.
3. Choose **Save profile** and launch, or **Apply & Restart** for the running preset. Read the Windows confirmation before allowing tools for the session.
4. Open a new chat. Use a tool-capable model and template. Check **Server Tools** in Llama Chat, enable the shell tool if needed and review tool calls. Try asking the model to run exactly `echo AIAI_SHELL_OK` once and report the output.
5. **Check running tools** reads the live server's registered tools without executing them. To revoke access immediately, stop the server. Uncheck the tool and save before starting again.

**Security:** A local client can call the tools endpoint directly. The Windows prompt authorizes the session, not individual commands. Run without elevation and avoid untrusted clients, web pages and prompts when shell or file tools are enabled. Shell commands can modify files or send data elsewhere. The launcher refuses built-in tools with LAN binding, tunnels or unrestricted origins. Selecting a tool makes it available to compatible clients. Model output and client policies determine whether it gets used.

## Editing a launch command

Open **Model profile**, choose the preview preset and expand **Command preview**. Edit the command directly. Use double quotes around paths with spaces. Choose **Save profile** to persist your changes or **Apply to profile** to review them in the form first. **Discard edits** restores the last generated command. Restart the server to use saved changes.

New flags go into the selected preset. Existing flags change in the argument section that supplied them. Editing a shared base or extra flag affects other presets. When a memory profile is enabled, editing `-c` changes the shared context window. Use **Preferences > Memory & context** for the other managed memory settings. The executable, model, network, credentials, managed slots and adapter paths stay under launcher control.

The editor compares the result with the launcher-generated arguments before accepting it. It does not execute a shell or check whether your installed llama-server supports every custom flag.

## Memory and context

In **Preferences > Memory & context**, select a window for the active model, save and restart the server. Performance uses 16K tokens, Balanced 32K and Long context 64K. Select up to 128K manually if the model and hardware allow it. The dashboard shows slot usage when the server reports it. An idle slot can still contain the last prompt.

Each profile uses a single slot with Q8 keys, F16 values and GPU offload. System RAM for active KV can free VRAM at a large speed cost. **Restore model defaults** removes the override across presets. Manual Safe Fallback launches ignore memory overrides.

The 2 GiB RAM prompt cache and optional experimental SSD cache reuse repeated input. Neither increases the active token limit. SSD caching requires a compatible runtime and a RAM cache. The server evicts older entries at the configured disk limit. A 32 GiB limit allows growth to that size. Keep enough free space for other applications.

Managed search requests automatic compaction and asks the model to retain URLs, dates, passages and unresolved questions. Check the original article if details matter. To reuse sources across chats, enable **Remember up to 100 verified passages** and allow `searxng_recall` in Chat. Search by evidence ID or keywords. Only matched passages qualify. Recall returns up to three historical matches with surrounding text and publication metadata when available. It skips records whose URL, date or quote no longer matches their evidence ID. Cached pages can be outdated. A matching ID does not establish truth or authenticate a publisher.

SSD prompts and source recall are off by default. Local files in `cache/prompts` and `cache/evidence` can contain sensitive text. Sources are shared across models with recall enabled. Turning these options off leaves saved files in place. Stop the server and use **Clear saved data** to remove recognized prompts and sources for all models.

## Web search with SearXNG

Use a tool-capable model such as Qwen Instruct, its tool-aware chat template (normally with `--jinja`), and a llama.cpp build supporting `--mcp-servers-json`. Keep llama-server on localhost. SearXNG can run on a different machine on your private network. Its HTTP `/search` API must allow JSON.

1. Open **Preferences > Web search**. Enter the private IPv4 address and HTTP port of SearXNG. For example, enter `192.168.1.10` and `8080` separately.
2. Select **Test & Save**. AiAi queries SearXNG for "SearXNG" before replacing the saved endpoint. For HTTP 403, check access rules and include `json` alongside `html` in the SearXNG `search.formats` setting.
3. Launch the model or restart llama-server after finishing any active conversation. When ready, choose **Check running tool**. This sends the same test through the current llama-server and requires at least one result. A running process keeps its previous endpoint until restarted.
4. Open **Chat**. Enable MCP and browser tools in Llama Chat settings if needed, enable `searxng_search`, `searxng_fetch` and `searxng_verify`, then approve calls when prompted. Try "Use searxng_search to find the newest TrueNAS release and cite the official URL." Other API clients must support tool calls and handle their execution.

**Privacy and scope.** Queries travel over unencrypted HTTP to your trusted server and may be forwarded to its engines. Avoid secrets and treat web snippets as untrusted. Search returns up to five leads. Reading and verifying a page make direct HTTPS requests from your PC, so publishers can see your IP. Only public HTTPS domains on port 443 are supported. Up to three redirects within the original HTTPS origin are allowed. Cross-origin redirects, private addresses and pages over 2 MiB are refused. JavaScript, paywalls, PDF and non-UTF-8 pages may prevent extraction. **Disable** removes the saved endpoint. Stop or restart llama-server to unload the tool.

AiAi saves only `{"ip":"192.168.1.10","port":8080}` in `searxng.json` beside the portable config. At launch it generates MCP JSON in memory, using this same executable in stdio mode. No additional TrueNAS service, browser proxy, Node installation or hand-written MCP configuration is required. LAN-mode launches and profiles with explicit MCP flags skip managed search. Custom UI config takes precedence over AiAi's default Llama Chat system message. Existing chats and saved UI preferences can retain their own instructions. Start a new chat after restarting the server.

### Checking current events

- **Search** accepts an optional `time_range` of `day`, `week` or `month`. These cover today, seven days or thirty days on the PC's calendar. Weekly searches request a month of results and filter locally. Undated candidates are separate when filtering. Duplicate URLs are removed and snippets are limited to 260 characters. Search engines may omit results.
- **Fetch** reads a direct article URL in 2,200-character pages. Pass `next_offset` as `offset` to continue. Publication dates come from article metadata or structured data. A missing date stays unknown. The reported event may have happened on another day.
- **Verify** takes the source URL and a 12-400 character verbatim quote in the original language. It rereads the page, normalizes whitespace and reports whether the passage occurs with nearby context. A matching quote cannot establish that an interpretation or a claim is true.

Llama Chat receives guidance to check dates, read sources, verify quotations, link to original articles and acknowledge uncertainty. The model decides which tools to call. Check its tool history before relying on an answer.

To compare evidence retention across models, run `node tests/compaction.cjs <port>` against an **idle, local** llama-server with a 32K or larger context. The test checks available RAM before each request and every half second during generation. Below 2.5 GiB it cancels its request and leaves the server running. This does not cover initial model loading. Run `node tests/compaction-memory.test.cjs` to test the guard without a model. The script sends four synthetic chat requests to loopback, with no search tools enabled in those requests. It uses the repository's compaction prompt, then gives a fresh request only the summary. It checks the source URL, evidence ID and exact passage automatically. Review the printed summaries and answers for correct dates, counts and uncertainty. The second branch snippet has no stated origin. Assigning it to the neighboring archive is an error. This tests model behavior separately from the browser's automatic trigger.

To smoke test with no model or internet access, point `TEMP`, `TMP` and `TMPDIR` at a scratch folder and run `node tests/searxng.cjs <isolated-launcher-exe> <isolated-llama-server-exe>`. The test starts an offline router and a loopback SearXNG fixture on temporary ports.

## Relocate models

1. Open **Preferences → Model Storage Relocation**. Enter a new absolute folder outside the current model tree and select **Preview**.
2. Check free space and filename conflicts. Copying needs room for the GGUFs plus 512 MiB of headroom. Matching destination files can be overwritten.
3. Keep **Copy & SHA-256 verify existing GGUFs** selected to copy and verify each file. Clear it only if the models already exist at their intended relative paths.
4. Select **Relocate Models Directory**. After success, the launcher updates the model directory and profile paths under the old directory. Originals remain in place. If you cancel, previously completed copies may remain. Verify the new paths before removing any originals.

## Launcher update notifications

The Dashboard checks GitHub Releases and displays a banner for a newer version. **Release Notes** opens the project release when a valid link is available. Hover over the checksum prefix to see the full installer digest when provided. Dismissal is saved for that version. Download and run the installer yourself to upgrade.

## Optional offline runtime checks on Windows

From the repository root, use a standalone copy of a compatible llama-server runtime with its DLLs. Adjust the runtime path below. Both tests generate a tiny untrained GGUF and launch a temporary loopback CPU server. The results test integration only. They cannot measure Qwen quality or GPU performance.

~~~powershell
$env:AIAI_TEST_RUNTIME = (Resolve-Path '..\mcp-runtime\llama-server.exe').Path
node tests/runtime-smoke.mjs src-tauri/target/release/aiai-launcher.exe $env:AIAI_TEST_RUNTIME
cargo test --locked --manifest-path src-tauri/Cargo.toml --test lifecycle -- --ignored --nocapture --test-threads=1
~~~

The Node check verifies MCP discovery, notebook recall, access boundaries, generation and metrics. Append `--dialogs` for interactive Windows approvals. Decline the read of `CLICK-NO.txt`, then approve the listing and the read of `CLICK-YES.txt` only for the printed temporary paths. This test uses temporary folders and does not change your preset. Append `--shell-check` to run a separate authenticated server with native shell access for one echo test. Neither flag is enabled by default.

The Rust check runs the launcher server manager without the Dashboard, checks queued restart cancellation and application, and verifies that Balanced and Direct benchmark results persist separately.

For an interactive check, set `$env:AIAI_TEST_DIALOGS = '1'` before the lifecycle command. Select a temporary local folder in the native picker. The test validates the path without saving a share. Choose **No** for the Cancel test preset and **Yes** for Direct. Set the variable to `presets` to skip the picker. This exercises the native commands without the Dashboard window. Use `Remove-Item Env:AIAI_TEST_DIALOGS` afterward to return to unattended testing.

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

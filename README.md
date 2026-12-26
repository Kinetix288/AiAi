<p align="center">
  <img src="src-tauri/icons/128x128.png" width="88" alt="AiAi Spark icon">
</p>

<h1 align="center">AiAi Launcher</h1>

<p align="center">
  Run local GGUF models on Windows with llama.cpp and AMD ROCm.<br>
  Pick a model, check GPU memory, and open a chat from the system tray.
</p>

<p align="center">
  <a href="https://github.com/Kinetix288/AiAi/releases/latest"><strong>Download for Windows x64</strong></a> ·
  <a href="#first-launch">First launch</a> ·
  <a href="#web-search-with-searxng">Web search</a> ·
  <a href="#troubleshooting">Troubleshooting</a>
</p>

> **Which version do I have?** The published installer is [v0.2.0](https://github.com/Kinetix288/AiAi/releases/tag/v0.2.0). This page also covers **v0.3.0 Spark**, currently on `main`. Features marked Spark are available in the preview.

![Spark Dashboard showing a loaded GGUF model, estimated VRAM, cached context and local API address](docs/dashboard.png)

*Spark preview with example model and GPU data.*

## First launch

You need Windows 11 x64, a compatible AMD GPU and driver, a Windows ROCm build of `llama-server`, and a GGUF model. The installer provides the launcher. Download the runtime and model separately.

1. **Install AiAi.** Download the x64 setup file and `SHA256.txt` from the same [release](https://github.com/Kinetix288/AiAi/releases). Compare the checksum before running setup. Choose an application folder you can write to and a model folder with enough free space.
2. **Add the runtime.** Choose a [llama.cpp ROCm build](https://github.com/lemonade-sdk/llamacpp-rocm/releases) for your GPU. Extract the complete runtime into `llama-cpp-rocm` beside `aiai-launcher.exe`. Check that `llama-cpp-rocm\llama-server.exe` exists. Keep the DLLs and support folders together.
3. **Add a model.** Put your GGUF in the model folder you selected. Keep every shard of a split model in one directory. In Spark, **Open GGUF** also links an existing model on another drive without copying it.
4. **Start chatting.** Select the model and a preset on the Dashboard. Review the VRAM estimate, launch the server, and wait for **Ready**. Select **Open Chat** to use the llama.cpp web interface.

Closing the Dashboard leaves AiAi in the tray. Choose **Stop server** to unload the model. For other local clients, copy **Local API** from the Dashboard. The default base URL is `http://127.0.0.1:8080/v1`.

<details>
<summary>Verify the download or install silently</summary>

Open PowerShell in your download folder. Substitute the exact installer filename from the release.

```powershell
Get-FileHash ".\AIAI.Launcher_0.2.0_x64-setup.exe" -Algorithm SHA256
```

Compare all 64 characters with the release checksum. If they differ, stop. For a silent install with separate application and model folders, use the following example.

```powershell
& ".\AIAI.Launcher_0.2.0_x64-setup.exe" /S /MODELSDIR=D:\AI-Models /D=D:\Apps\AiAi
```

Keep `/D=` last and unquoted. Silent setup skips the interactive warning for drives with less than 10 GiB free.

</details>

## Choose settings that fit

AiAi estimates memory for weights, context cache and runtime overhead. **GGUF** means the estimate uses model metadata. **EST** means some values were inferred. Other GPU applications and runtime settings affect how much memory is actually available.

| Goal | Where to start in Spark |
| --- | --- |
| Fit a model into VRAM | Open **Optimize** and review the proposed context and GPU offload. If the weights alone are too large, choose a smaller quantization or offload fewer layers. |
| Keep more conversation in context | Open **Preferences → Memory & context**. A larger window costs memory. RAM and SSD prompt caches speed up repeated input without extending the active window. |
| Tune a preset | Open **Launch options**, search by setting or flag, or edit the startup command in **Command preview**. Use **Configured only** to review overrides. |
| Apply edits later | **Save profile** keeps the current session running. Restart when ready or queue a restart for idle time. Switching a running preset asks for confirmation. |
| Compare performance | Open **Performance & benchmarks**. Compare generation and prompt processing speeds separately. **BEST** marks the fastest recorded generation for each model and preset pair. |

**Testing Qwen acceleration in the preview**

Duplicate your preset first. In **Edit model profile > Optimize > Qwen acceleration & V cache**, choose **Apply MTP** only for models with multi-token prediction weights. The runtime must support draft MTP. **Apply MTP + Direct** also omits previous reasoning from later turns. Check the VRAM estimate before saving. F16 V cache can use more memory, and shared memory settings still take precedence. Use **Compare speeds** under **Performance & benchmarks** to see whether the change actually helps.

## Web search with SearXNG

**Spark** can connect a tool-capable model to your existing SearXNG server. AiAi handles the MCP connection. You only need the server's private IPv4 address and HTTP port. No extra MCP service is needed on your NAS.

1. Enable JSON output in SearXNG. Under `search.formats`, include both `html` and `json`.
2. Open **Preferences → Web search**. Enter the IP and port separately, for example `192.168.1.10` and `8080`. Select **Test & Save**.
3. Start or restart the model. Once it is ready, select **Check running tool** to test the connection through llama-server.
4. In Llama Chat, enable MCP tools and allow `searxng_search`, `searxng_fetch` and `searxng_verify`. Use a runtime with MCP support and a model with a tool-aware chat template.

Try asking the model to check its sources.

> Find the latest stable TrueNAS SCALE release. Read the official release notes, check the publication date, and link directly to the source. Tell me what you could not verify.

Search queries travel over HTTP to your SearXNG server and may reach its search engines. Fetching articles contacts the source websites. Keep sensitive information out of searches. Check cited pages before relying on an answer, especially after conversation compaction.

**Checking a quote in the preview**

Open **Preferences > Check a citation**. Paste the public HTTPS article URL and 12 to 400 characters in the original language, then select **Check passage**. This works with the model stopped. A match confirms the wording on the page. Check the surrounding text and publication date before treating it as evidence for a claim. If the date is unavailable, you cannot establish freshness from this check alone.

Leave **Save this match and check recall** off for a one-time check. Enable it to save a matching passage locally and verify that AiAi can retrieve it after chat compaction. Chats with recall enabled can access saved passages.

## Folder and shell access

In **Spark**, open **Dashboard → Folders & shell** for the selected preset. Keep LAN access off. Choose the narrowest permission that meets your needs.

| Permission | What the model can do |
| --- | --- |
| **Add folder** in Custom, Coding or Agent | List names and read small UTF-8 files in up to eight selected local folders. Windows asks before each request. Text reads are limited to 32 KiB. |
| **Run commands on this PC** in Custom | Run shell commands with your Windows account's permissions. This can change or delete files anywhere your account has access. |

> **Shell approval lasts for the server session.** Local clients can call the tool directly. Folder restrictions do not constrain a full shell. Keep shell access off when reading untrusted content.

Save the profile and launch, or select **Apply & Restart**. Enable **Server Tools** in Chat. Use **Check running tools** to see what the server actually exposes. To revoke access immediately, stop the server, disable the permission and save before starting again.

## Updates and model storage

- **Upgrade** by closing AiAi from the tray and running the new installer in the same folder. An existing `config.toml` keeps your profiles and model location. Back it up before upgrading.
- **Move models** through **Preferences → Model Storage Relocation**. Preview conflicts first. Keep **Copy & SHA-256 verify existing GGUFs** enabled to copy and verify files. Originals remain in place. Check the new paths before removing them.
- **Unlink an external GGUF** in Spark to remove its profile without deleting the original model.
- **Keep local data private.** Configuration, logs and caches normally live beside the executable. Optional prompt caching and source recall can save conversation text and web passages to disk.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| Server executable missing | Check for an extra directory level between `llama-cpp-rocm` and `llama-server.exe`. |
| First response fails with a Tensile error | Extract the complete ROCm archive again, including any `rocblas`, `hipblaslt` and `.kpack` directories. |
| Quantized V cache requires Flash Attention | Set the V cache to **F16** if the runtime disables Flash Attention. In Spark, try **Restart with Safe Fallback**. |
| SearXNG returns HTTP 403 | Check JSON output and server access rules. Test the endpoint, then restart llama-server before testing the running tool. |
| Tools are missing from Chat | Check the selected preset, runtime support, chat template and enabled tools in the chat interface. |

Still stuck? [Open an issue](https://github.com/Kinetix288/AiAi/issues/new) with your launcher version, GPU, runtime build, model quantization and the relevant error from **Logs**. Remove tokens, API keys, private paths and chat content first.

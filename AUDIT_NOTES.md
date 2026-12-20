# Phase 6 audit · 2026-12-20

Static review of `E:\Antigravity\aiai-launcher`. Rust paths below are relative to `src-tauri/src/`. No build, deployment, live downloads, filesystem tracing or process measurements. Priorities reflect potential impact. All fixes below are proposals.

## Critical

1. **Runtime update can destroy unrelated data or the only rollback copy.** `server.rs:1296-1301,1389-1397`, `rocm_updater.rs:186-225,234-239`, `paths.rs:113-122`. The configured executable's parent becomes the directory to replace. Validation permits a shared folder such as models. The updater recursively deletes the sibling .bak before checking the live install, then discards the old directory on success. A retry after interruption can erase the sole good copy. Require the dedicated canonical runtime folder, reject links and shared roots, and stop for recovery if a backup exists. Test with sentinel files in a disposable tree and simulate interruption after rename.

2. **Resumed runtime bytes can reach execution without a trusted digest.** `fast_download.rs:48-50,103-110,121-142,150,212-224`, `rocm_updater.rs:35-48,138-153`, `server.rs:1389-1397`. Invalid JSON or out-of-range offsets restart safely. Plausible offsets, including all spans marked complete, can skip data in a same-length part. Metadata can also advance before payload sync. ROCm supplies an empty identity, ETag is optional and the extracted executable runs for verification. A valid substituted archive could run if staging files were modified. Verify an independently trusted release SHA-256 before extraction, fail closed on mismatch and invalidate the bad part. Require a stable validator for resume and checkpoint durable bytes only. HF imports already compare an expected hash at `hf_importer.rs:643-668`.

## Medium

3. **Portable paths can be bypassed.** `paths.rs:91-122`, `server.rs:175-188,519-525,1125-1131`, `flag_codec.rs:71-81`, `window.rs:29,99-100`. A later custom --slot-save-path can override the portable value. A linked slots directory or window_state.json can redirect writes even with a valid cache parent. A linked root is trusted after canonicalization. Reject redirected roots, validate final write targets and enforce managed output flags after merging all layers, including equals forms. Test with a disposable external junction and an absolute custom path.

4. **Custom secrets survive the CLI scrubber.** `server.rs:201-222,1505-1509,1526-1544`, `lib.rs:699-708`, `diagnostics.rs:18-25,99-104`. Preview and Debug Summary mask --api-key in both forms but preserve a custom --hf-token value or a key repeated elsewhere. The normal HF setting is sent as bearer auth, not automatically added to CLI flags. Cover token aliases and both syntaxes, then scrub configured values across the final output as health diagnostics do. Test with fake overlapping secrets.

5. **Raw error and log channels bypass redaction.** `config.rs:345-353`, `lib.rs:524`, `server.rs:536-567,1036,1793-1795`, `fast_download.rs:31-32,152-157`. TOML errors can quote malformed secret lines. Child stdout and stderr go straight to disk if the child echoes credentials. HTTP errors may carry signed CDN URLs into status text. Return safe parse locations, strip URLs from request errors and filter child output before persistence and crash-tail display. Test malformed TOML, split log writes and signed redirects with dummy values. No live credential leak was observed or tested.

6. **Cancel can stall or publish a shard after cancellation.** `fast_download.rs:70-80,152-157,180-186`, `hf_importer.rs:664-670,471`, `server.rs:1748-1751,1762-1772,1829-1835`. Probe and worker header waits ignore cancellation, join_all waits for peers, and a cancel during hashing is noticed after rename. Race sends against cancellation, drain pending file writes and check cancellation before commit. Explicit cleanup should include .part.meta.json.tmp and report removal failures. Preserve verified files and keep-mode parts.

7. **Fallback only works at probe time.** `fast_download.rs:74-102,145-153,180-186,216-224`. A 200 probe with length selects a full GET. A successful range probe followed by ignored or malformed ranges fails repeatedly. Stop peers, drain writes, invalidate offsets and retry once from zero with a full, length-checked response. Never combine a full body with partial offsets or retry cancellation and auth failures. Test 206 then 200, incorrect Content-Range and a short body.

8. **Failed updates strand large parts.** `server.rs:2265-2295`, `fast_download.rs:223-224`, `hf_importer.rs:455-469`. An update hash mismatch leaves a full .update.part after its metadata was removed. Import cleanup ignores deletion errors but claims success. Remove only known corrupt staging files, surface cleanup failures and preserve originals and resumable network failures. Test a bad hash and a locked part.

## Low

9. **One telemetry call can outlive close or sleep.** `src/App.tsx:181-212,214-251`, `server.rs:1165-1183`, `telemetry.rs:117-144,209-218`. React clears its next timer, but Rust checks state only before DXGI and can still issue /slots and /metrics afterward. Minimizing keeps the effect active. The Logs tab also polls every 1.5 s during sleep. Gate on visibility and run identity, cancel outstanding requests on destruction or sleep and read logs once on sleep. No recurring tray /slots loop found. Tray supervision uses /metrics at `server.rs:762-769`.

10. **External browser fallback can use the normal C: profile.** `win32_process.rs:421-432`. Only Chromium app mode passes a portable profile. Shell fallback delegates storage to the default browser. Make that boundary explicit and require a validated portable profile for strict mode. This is a potential external write, not proof of launcher AppData activity.

11. **Unused paths and stale annotations.** `paths.rs:17-51` has no in-tree caller for resolve/default_root. Startup pins E: at `main.rs:11`. `server.rs:81-82,594,602` stores an unread LogPair clone alongside last_log_pair. `hf_importer.rs:520-524` attaches a downloader comment and lint exemption to an auth helper. Check external callers before pruning, remove the redundant clone and move or delete the stale annotation. Static manifest and import review found no clearly unused direct dependency.

## Native checks still needed

- `main.rs:11-31` redirects temp, HIP and WebView2 before startup. `diagnostics.rs:53-65` reads AppData names only. Test helpers such as `fast_download.rs:241` use host temp. Trace launcher and child writes separately during startup, import, sleep and exit, with test temp on E:.
- `src/components/TitleBar.tsx:126`, `window.rs:70-117` and `lib.rs:484-504` indicate normal close and tray survival. Repeat open, close, rapid reopen and sleep while recording launcher-owned WebView2 processes and loopback requests. Require 0 MB WebView2 after close, no recurring /slots and no duplicate tray callbacks. Server sleep with a visible Dashboard differs from tray-only idle.

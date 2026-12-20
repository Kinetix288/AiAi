import { BenchmarkMatrix } from "./components/BenchmarkMatrix";
import {CommandPalette,copyApi} from "./components/CommandPalette"
import { Diagnostics } from "./components/Diagnostics";
import {Preferences} from "./components/Preferences"
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  ArrowRight,
  Bug,
  Check,
  Copy,
  Cpu,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  FileCode2,
  FolderOpen,
  Gauge,
  Moon,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Shield,
  ShieldAlert,
  Square,
  X,
} from "lucide-react";
import { ImportModelTab } from "./components/ImportModelTab";
import { LogsTab } from "./components/LogsTab";
import { ModelProfileModal } from "./components/ModelProfileModal";
import { Sparkline } from "./components/Sparkline";
import { StorageTab } from "./components/StorageTab";
import { TitleBar } from "./components/TitleBar";
import { VramFitBar } from "./components/VramFitBar";
import { VramMeter } from "./components/VramMeter";
import type {
  DefenderCheckResult,
  LogTailChunk,
  RocmUpdateProgress,
  ServerSnapshot,
  StartupMode,
  TelemetrySnapshot,
  VramEstimate,
} from "./types";

type TabId = "console" | "models" | "import" | "logs" | "config";

const TABS: { id: TabId; label: string }[] = [
  { id: "console", label: "CONSOLE" },
  { id: "models", label: "MODELS" },
  { id: "import", label: "IMPORT" },
  { id: "logs", label: "LOGS" },
  { id: "config", label: "CONFIG" },
];

const STARTUP_MODES: { value: StartupMode; label: string }[] = [
  { value: "dashboard", label: "Dashboard" },
  { value: "auto_launch", label: "Auto-Launch" },
  { value: "dormant", label: "Dormant in Tray" },
];

function formatGiB(bytes: number): string {
  if (bytes <= 0) return "Missing";
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`;
}

function formatPresetLabel(name: string): string {
  return name
    .split(/[_-]/)
    .filter(Boolean)
    .map((p) => p.charAt(0).toUpperCase() + p.slice(1))
    .join(" ");
}

export default function App() {
  const [snap, setSnap] = useState<ServerSnapshot | null>(null);
  const [activeTab, setActiveTab] = useState<TabId>("console");
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [revealKey, setRevealKey] = useState(false);
  const [copiedKey, setCopiedKey] = useState(false);
  const [copiedDebug, setCopiedDebug] = useState(false);
  const [copiedDefender, setCopiedDefender] = useState(false);
  const [nowMs, setNowMs] = useState(() => Date.now());

  // Phase 2 live telemetry & sparkline (last 30 samples)
  const [telemetry, setTelemetry] = useState<TelemetrySnapshot | null>(null);
  const [tpsHistory, setTpsHistory] = useState<number[]>([]);
  const [defenderInfo, setDefenderInfo] = useState<DefenderCheckResult | null>(
    null
  );
  const [confirmRocmUpdate, setConfirmRocmUpdate] = useState(false);
  const [rocmProgress, setRocmProgress] = useState<RocmUpdateProgress | null>(
    null
  );

  // Phase 3 states
  const [editingModelId, setEditingModelId] = useState<string | null>(null);
  const [hotkeyInput, setHotkeyInput] = useState("");
  const [idleInput, setIdleInput] = useState("25");
  const [ergonomicsDirty, setErgonomicsDirty] = useState(false);
  const [watchlistInput, setWatchlistInput] = useState("");
  const [runningApps, setRunningApps] = useState<string[]>([]);
  const [showAppPicker, setShowAppPicker] = useState(false);
  const [storageRefreshSignal, setStorageRefreshSignal] = useState(0);

  // Live Log Tail state (active only when LOGS tab is open)
  const [logStream, setLogStream] = useState<"err" | "out">("err");
  const [logContent, setLogContent] = useState("");
  const [logPath, setLogPath] = useState("");
  const logOffsetRef = useRef<number>(0);

  // VRAM & Context-Fit guardrail state
  const [vramEstimate, setVramEstimate] = useState<VramEstimate | null>(null);
  const [overflowDismissed, setOverflowDismissed] = useState(false);
  const [dismissedUpdateVer, setDismissedUpdateVer] = useState<string>(() => {
    try {
      return window.localStorage.getItem("aiai_dismissed_launcher_version") ?? "";
    } catch {
      return "";
    }
  });

  useEffect(() => {
    if (!snap?.active_model_id) {
      setVramEstimate(null);
      return;
    }
    let active = true;
    invoke<VramEstimate>("estimate_vram_fit", {
      modelId: snap.active_model_id,
      preset: snap.active_preset,
    })
      .then((res) => {
        if (active) setVramEstimate(res);
      })
      .catch(() => {
        if (active) setVramEstimate(null);
      });
    setOverflowDismissed(false);
    return () => {
      active = false;
    };
  }, [snap?.active_model_id, snap?.active_preset, snap?.models]);

  useEffect(() => {
    let active = true;
    let unlistenState: (() => void) | undefined;
    let unlistenRocm: (() => void) | undefined;

    invoke<ServerSnapshot>("get_snapshot")
      .then((initial) => {
        if (!active) return;
        setSnap(initial);
        if (!initial.defender_check_dismissed) {
          invoke<DefenderCheckResult>("check_defender_exclusion")
            .then((res) => {
              if (active && res.excluded !== true) {
                setDefenderInfo(res);
              }
            })
            .catch(() => {});
        }
      })
      .catch((err) => {
        if (active) setErrorBanner(String(err));
      })
      .finally(() => {
        // Reveal hidden frameless window after initial React mount & paint
        requestAnimationFrame(() => {
          invoke("dashboard_ready").catch(() => {});
        });
      });

    listen<ServerSnapshot>("state-changed", (event) => {
      if (active) setSnap(event.payload);
    }).then((fn) => {
      if (active) unlistenState = fn;
      else fn();
    });

    listen<RocmUpdateProgress>("rocm-update-progress", (event) => {
      if (active) setRocmProgress(event.payload);
    }).then((fn) => {
      if (active) unlistenRocm = fn;
      else fn();
    });

    return () => {
      active = false;
      if (unlistenState) unlistenState();
      if (unlistenRocm) unlistenRocm();
    };
  }, []);

  // Sync ergonomics inputs unless user is actively editing
  useEffect(() => {
    if (!snap || ergonomicsDirty) return;
    setHotkeyInput(snap.global_hotkey);
    setIdleInput(String(snap.idle_unload_minutes));
  }, [snap?.global_hotkey, snap?.idle_unload_minutes, ergonomicsDirty]);

  // Smooth 100ms elapsed timer while loading
  useEffect(() => {
    if (snap?.status !== "loading") return;
    setNowMs(Date.now());
    const id = window.setInterval(() => setNowMs(Date.now()), 100);
    return () => window.clearInterval(id);
  }, [snap?.status, snap?.loading_started_ms]);

  const [docVisible, setDocVisible] = useState(() => !document.hidden);
  useEffect(() => {
    const onVis = () => setDocVisible(!document.hidden);
    document.addEventListener("visibilitychange", onVis);
    return () => document.removeEventListener("visibilitychange", onVis);
  }, []);

  // Live Telemetry polling — ONLY when Dashboard is open, visible AND server is active
  const isServerActive =
    snap?.status === "ready" || snap?.status === "generating";
  useEffect(() => {
    if (!isServerActive) {
      setTelemetry(null);
      setTpsHistory([]);
      return;
    }
    if (!docVisible) return;

    let cancelled = false;
    let timer: number | undefined;
    const poll = () => {
      invoke<TelemetrySnapshot | null>("poll_telemetry")
        .then((res) => {
          if (cancelled) return;
          setTelemetry(res);
          const tps = res?.predicted_tps;
          if (typeof tps === "number" && Number.isFinite(tps) && tps >= 0) {
            setTpsHistory((prev) => [...prev.slice(-29), tps]);
          }
        })
        .catch(() => { if (!cancelled) setTelemetry(null); })
        .finally(() => { if (!cancelled) timer = window.setTimeout(poll, 2000); });
    };

    poll();
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [isServerActive, docVisible, snap?.port, snap?.active_model_id]);

  // Live Log Tail polling — reads once on sleep/error, polls every 1.5s only while active & visible
  const isLogPollingActive =
    snap?.status === "loading" ||
    snap?.status === "ready" ||
    snap?.status === "generating";
  useEffect(() => {
    if (activeTab !== "logs") return;

    let cancelled = false;
    logOffsetRef.current = 0;
    setLogContent("");

    const pollLogs = () => {
      invoke<LogTailChunk>("read_active_log_tail", {
        stream: logStream,
        offset: logOffsetRef.current,
      })
        .then((chunk) => {
          if (cancelled) return;
          setLogPath(chunk.path);
          if (chunk.reset) {
            setLogContent(chunk.content);
          } else if (chunk.content.length > 0) {
            setLogContent((prev) => {
              const combined = prev + chunk.content;
              return combined.length > 180_000
                ? combined.slice(combined.length - 160_000)
                : combined;
            });
          }
          logOffsetRef.current = chunk.next_offset;
        })
        .catch(() => {});
    };

    pollLogs();
    if (!isLogPollingActive || !docVisible) {
      return () => {
        cancelled = true;
      };
    }
    const id = window.setInterval(pollLogs, 1500);
    return () => {
      cancelled = true;
      window.clearInterval(id);
    };
  }, [activeTab, logStream, isLogPollingActive, docVisible, snap?.active_log_err, snap?.active_log_out]);

  const handleError = useCallback((msg: string) => {
    setErrorBanner(msg);
  }, []);

  const activeModel = useMemo(() => {
    if (!snap) return null;
    return snap.models.find((m) => m.id === snap.active_model_id) ?? null;
  }, [snap]);

  async function runAction(name: string, fn: () => Promise<unknown>) {
    setBusyAction(name);
    setErrorBanner(null);
    try {
      await fn();
    } catch (err) {
      setErrorBanner(String(err));
    } finally {
      setBusyAction(null);
    }
  }

  async function handleSaveErgonomics() {
    const parsedIdle = Math.max(0, Number.parseInt(idleInput, 10) || 0);
    await runAction("ergonomics", async () => {
      await invoke("update_ergonomics", {
        idleUnloadMinutes: parsedIdle,
        globalHotkey: hotkeyInput.trim(),
      });
      setErgonomicsDirty(false);
    });
  }

  async function handleAddWatchlistItem(exeName: string) {
    if (!snap) return;
    const trimmed = exeName.trim();
    if (!trimmed) return;
    if (
      snap.gpu_conflict_watchlist.some(
        (w) => w.toLowerCase() === trimmed.toLowerCase()
      )
    ) {
      setWatchlistInput("");
      return;
    }
    const next = [...snap.gpu_conflict_watchlist, trimmed];
    await runAction("watchlist-add", () =>
      invoke("update_watchlist", { watchlist: next })
    );
    setWatchlistInput("");
    setShowAppPicker(false);
  }

  async function handleRemoveWatchlistItem(exeName: string) {
    if (!snap) return;
    const next = snap.gpu_conflict_watchlist.filter((w) => w !== exeName);
    await runAction("watchlist-rm", () =>
      invoke("update_watchlist", { watchlist: next })
    );
  }

  async function handleOpenAppPicker() {
    if (showAppPicker) {
      setShowAppPicker(false);
      return;
    }
    try {
      const apps = await invoke<string[]>("list_running_apps");
      setRunningApps(apps);
      setShowAppPicker(true);
    } catch (err) {
      setErrorBanner(String(err));
    }
  }

  async function handleCopyKey() {
    if (!snap?.lan_api_key) return;
    try {
      await navigator.clipboard.writeText(snap.lan_api_key);
      setCopiedKey(true);
      setTimeout(() => setCopiedKey(false), 1800);
    } catch {
      setErrorBanner("Failed to copy API key to clipboard");
    }
  }

  async function handleCopyDebugSummary() {
    try {
      const summary = await invoke<string>("get_debug_summary");
      await navigator.clipboard.writeText(summary);
      setCopiedDebug(true);
      setTimeout(() => setCopiedDebug(false), 2000);
    } catch (err) {
      setErrorBanner(`Failed to copy debug summary: ${String(err)}`);
    }
  }

  async function handleCopyDefenderCmd() {
    if (!defenderInfo) return;
    try {
      await navigator.clipboard.writeText(defenderInfo.command);
      setCopiedDefender(true);
      setTimeout(() => setCopiedDefender(false), 2000);
    } catch {
      setErrorBanner("Failed to copy PowerShell command");
    }
  }

  useEffect(() => {
    function shortcut(e: KeyboardEvent) {
      if (e.defaultPrevented || e.isComposing || e.repeat || !snap) return;
      if (document.querySelector('[aria-label="Commands"]')) return;
      if (e.key === "Escape") {
        if (editingModelId) setEditingModelId(null);
        else if (showAppPicker) setShowAppPicker(false);
        else if (confirmRocmUpdate) setConfirmRocmUpdate(false);
        return;
      }
      if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey || editingModelId) return;
      if (e.target instanceof HTMLElement &&
        (e.target.isContentEditable || e.target.closest("input,textarea,select"))) return;
      if (/^[1-5]$/.test(e.key)) {
        e.preventDefault();
        const tab = TABS[Number(e.key) - 1].id;
        if (tab === "models") setStorageRefreshSignal(v => v + 1);
        setActiveTab(tab);
      } else if (e.key.toLowerCase() === "r") {
        e.preventDefault();
        if (activeTab === "console" && !busyAction && !snap.rocm_updating && !snap.benchmark_running) {
          void runAction("restart", () => invoke("restart_server"));
        }
      }
    }
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, [snap, editingModelId, activeTab, showAppPicker, confirmRocmUpdate, busyAction]);

  useEffect(() => { document.querySelector("main")?.scrollTo(0, 0); }, [activeTab]);

  if (!snap) {
    return (
      <div className="h-screen bg-[#121316] text-[#9AA1AE] flex items-center justify-center font-mono text-[14px]">
        INITIALIZING AIAI INSTRUMENT...
      </div>
    );
  }

  const loadingElapsedSec =
    snap.status === "loading" && snap.loading_started_ms
      ? Math.max(0, (nowMs - snap.loading_started_ms) / 1000)
      : 0;

  const activePresets = activeModel?.presets ?? [snap.active_preset];
  const maskedKey = snap.lan_api_key
    ? `${snap.lan_api_key.slice(0, 8)}${"•".repeat(16)}${snap.lan_api_key.slice(-4)}`
    : "Auto-generated when LAN Mode is enabled";

  const kvPct =
    telemetry?.kv_cache_usage_ratio != null
      ? Math.round(telemetry.kv_cache_usage_ratio * 1000) / 10
      : null;

  return (
    /* Guard 2: Locked h-screen shell with pinned TitleBar + tab bar */
    <div className="dashboard h-full flex flex-col overflow-hidden bg-[#121316] text-[#F2F4F8]">
      {/* Pinned 42px Frameless TitleBar */}
      <TitleBar
        status={snap.status}
        host={snap.host}
        port={snap.port}
        loadingElapsedSec={loadingElapsedSec}
        busy={busyAction !== null || snap.rocm_updating}
        onOpenWebUi={() => runAction("open", () => invoke("open_web_ui"))}
      />

      {/* Pinned Rackmount Navigation Bar */}
      <nav className="h-[48px] bg-[#121316] border-b border-[#262930] px-6 flex items-center justify-between gap-4 shrink-0 select-none">
        <div className="flex items-center h-full gap-1">
          {TABS.map((tab, index) => {
            const isActive = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                title={"Ctrl+" + (index + 1)}
                aria-current={isActive ? "page" : undefined}
                type="button"
                onClick={() => {
                  if (tab.id === "models") {
                    setStorageRefreshSignal((n) => n + 1);
                  }
                  setActiveTab(tab.id);
                }}
                className={`h-full px-4 text-[14px] font-semibold tracking-[0.08em] uppercase border-b-2 transition-colors cursor-pointer inline-flex items-center gap-2 ${
                  isActive
                    ? "border-[var(--accent)] text-[#F2F4F8]"
                    : "border-transparent text-[#9AA1AE] hover:text-[#F2F4F8]"
                }`}
              >
                {tab.label}
                {tab.id === "import" && snap.hf_importing && (
                  <span className="w-2 h-2 rounded-full bg-[var(--accent)] animate-pulse" />
                )}
              </button>
            );
          })}
        </div>

        {snap.last_status_note && (
          <div className="flex items-center gap-2 text-[13px] font-mono text-[#9AA1AE] truncate max-w-[440px]">
            <span className="w-1.5 h-1.5 bg-[var(--accent)] shrink-0" />
            <span className="truncate">{snap.last_status_note}</span>
          </div>
        )}
      </nav>

      <main className="flex-1 min-h-0 p-6 flex flex-col gap-5 overflow-y-auto">
        {/* Conditional IPC Error Banner */}
        {errorBanner && (
          <div className="border-l-4 border-l-[#FF3B30] bg-[#1A1C21] border border-[#262930] rounded-lg px-4 py-3 text-[14px] text-[#F2F4F8] flex items-center justify-between gap-4 shrink-0">
            <span className="break-words">{errorBanner}</span>
            <button
              type="button"
              onClick={() => setErrorBanner(null)}
              className="h-[34px] px-3 rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#9AA1AE] hover:text-[#F2F4F8] cursor-pointer shrink-0"
            >
              Dismiss
            </button>
          </div>
        )}

        {/* Conditional Windows Defender Exclusion Tip */}
        {!snap.defender_check_dismissed &&
          defenderInfo &&
          defenderInfo.excluded !== true && (
            <div className="border-l-4 border-l-[#FFB020] bg-[#1A1C21] border border-[#262930] rounded-lg p-4 flex flex-wrap items-center justify-between gap-4 shrink-0">
              <div className="flex items-start gap-3 min-w-0 flex-1">
                <Shield className="w-5 h-5 text-[#FFB020] shrink-0 mt-0.5" />
                <div className="min-w-0">
                  <div className="text-[14px] font-semibold text-[#F2F4F8]">
                    Windows Defender Exclusion Recommended
                  </div>
                  <div className="text-[13px] text-[#9AA1AE] mt-0.5">
                    {defenderInfo.message}
                  </div>
                </div>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  type="button"
                  onClick={handleCopyDefenderCmd}
                  className="h-[38px] px-4 rounded-lg bg-[#FFB020] hover:bg-[#FFC047] text-[#0B0C0E] text-[13px] font-semibold inline-flex items-center gap-2 cursor-pointer"
                >
                  {copiedDefender ? (
                    <>
                      <Check className="w-4 h-4" />
                      Copied Command
                    </>
                  ) : (
                    <>
                      <Copy className="w-4 h-4" />
                      Copy PowerShell Command
                    </>
                  )}
                </button>
                <button
                  type="button"
                  onClick={() =>
                    runAction("dismiss-defender", () =>
                      invoke("dismiss_defender_check")
                    ).then(() => setDefenderInfo(null))
                  }
                  title="Dismiss permanently"
                  aria-label="Dismiss Defender tip"
                  className="w-[38px] h-[38px] rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[#9AA1AE] hover:text-[#F2F4F8] inline-flex items-center justify-center cursor-pointer"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>
            </div>
          )}

        {/* Conditional Crash Fault Banner */}
        {snap.status === "error" && snap.crash_info && (
          <section className="border-l-4 border-l-[#FF3B30] bg-[#1A1C21] border border-[#262930] rounded-lg p-5 shrink-0">
            <div className="flex flex-wrap items-center justify-between gap-3 mb-3">
              <div className="flex flex-wrap items-center gap-3">
                <AlertTriangle className="w-5 h-5 text-[#FF3B30] shrink-0" />
                <span className="text-[15px] font-semibold text-[#F2F4F8]">
                  {snap.crash_info.message}
                </span>
                {snap.crash_info.exit_code !== null && (
                  <span className="px-2 py-0.5 rounded-lg text-[12px] font-mono font-semibold bg-[#FF3B30]/15 text-[#FF6B63] border border-[#FF3B30]/40 tabular-nums">
                    EXIT {snap.crash_info.exit_code}
                  </span>
                )}
              </div>
              <button
                type="button"
                onClick={() =>
                  runAction("recover", () => invoke(snap.crash_info?.port_conflict ? "switch_free_port" : "restart_with_fallback"))
                }
                disabled={busyAction !== null}
                className="h-[40px] px-4 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[#0B0C0E] text-[14px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50"
              >
                <ShieldAlert className="w-4 h-4" />
                {snap.crash_info.port_conflict ? "Switch to Next Free Port" : "Restart with Safe Fallback"}
              </button>
            </div>

            {snap.crash_info.stderr_tail.length > 0 && (
              <pre className="rounded-lg bg-[#0B0C0E] border border-[#262930] p-4 text-[13px] leading-[1.55] font-mono text-[#FF6B63] overflow-x-auto max-h-48 select-text">
                {snap.crash_info.stderr_tail.join("\n")}
              </pre>
            )}
          </section>
        )}

<CommandPalette snap={snap} tabs={TABS.map(t=>t.id)} jump={id=>setActiveTab(id as TabId)} error={handleError}/>
{(activeTab === "logs" || activeTab === "config") && <Diagnostics error={handleError} />}
<Preferences visible={activeTab==="config"} model={snap.models.find(m=>m.id===snap.active_model_id)} error={handleError}/>
        {/* Active Tab View */}
        {activeTab === "console" && (
          <div className="flex flex-col gap-5">
<div className="tools row"><button onClick={()=>copyApi(snap.port).catch(e=>handleError(String(e)))}>Copy Local API URL</button><code>http://127.0.0.1:{snap.port}/v1</code>{snap.lan_mode&&snap.lan_api_key&&"LAN bearer key required"}<kbd className="ml-auto">Ctrl + K · Commands</kbd></div>
            <section className="bg-[#1A1C21] border border-[#262930] rounded-lg p-5">
              <div className="flex flex-wrap items-center justify-between gap-4">
                <div className="min-w-0">
                  <div className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                    ACTIVE MODEL
                  </div>
                  <div className="flex flex-wrap items-baseline gap-3 mt-1">
                    <h1 className="text-[20px] font-semibold text-[#F2F4F8] truncate">
                      {snap.active_model_name}
                    </h1>
                    <span className="text-[13px] font-mono text-[#9AA1AE]">
                      {activeModel
                        ? `${
                            activeModel.expected_shards > 1
                              ? `${activeModel.shard_count}/${activeModel.expected_shards} shards`
                              : "Single GGUF"
                          } · ${formatGiB(activeModel.total_bytes)}`
                        : snap.active_model_id}
                    </span>
                    <span className="text-[13px] font-mono text-[#9AA1AE] bg-[#0B0C0E] border border-[#262930] px-2 py-0.5 rounded-lg">
                      {snap.host}:{snap.port}
                    </span>
                    {snap.lan_mode && (
                      <span className="text-[12px] font-mono font-semibold text-[var(--accent)] border border-[var(--accent)]/50 bg-[var(--accent)]/10 px-2 py-0.5 rounded-lg">
                        LAN
                      </span>
                    )}
                  </div>
                </div>

                {/* Primary Hardware Trigger Buttons */}
                <div className="flex flex-wrap items-center gap-2.5 shrink-0">
                  {snap.status === "loading" ? (
                    <button
                      type="button"
                      onClick={() =>
                        runAction("cancel", () => invoke("cancel_load"))
                      }
                      disabled={busyAction !== null}
                      className="h-[42px] px-5 rounded-lg bg-[#FF3B30] hover:bg-[#FF5247] text-white text-[14px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px]"
                    >
                      <Square className="w-4 h-4" />
                      Cancel Load
                    </button>
                  ) : snap.status === "ready" || snap.status === "generating" ? (
                    <>
                      <button
                        type="button"
                        onClick={() =>
                          runAction("open", () => invoke("open_web_ui"))
                        }
                        disabled={busyAction !== null || snap.rocm_updating}
                        className="h-[42px] px-5 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[#0B0C0E] text-[14px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px]"
                      >
                        <ExternalLink className="w-4 h-4" />
                        Open Chat
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          runAction("unload", () => invoke("unload_server"))
                        }
                        disabled={busyAction !== null || snap.rocm_updating}
                        className="h-[42px] px-4 rounded-lg bg-[#121316] border border-[#343842] hover:border-[#5C6370] text-[#F2F4F8] text-[14px] font-medium inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px]"
                      >
                        <Moon className="w-4 h-4 text-[#9AA1AE]" />
                        Sleep
                      </button>
                    </>
                  ) : (
                    <>
                      <button
                        type="button"
                        onClick={() =>
                          runAction("wake", () => invoke("wake_or_load"))
                        }
                        disabled={busyAction !== null || snap.rocm_updating}
                        className="h-[42px] px-6 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[#0B0C0E] text-[14px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px]"
                      >
                        <Play className="w-4 h-4" />
                        Start Server
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          runAction("open", () => invoke("open_web_ui"))
                        }
                        disabled={busyAction !== null || snap.rocm_updating}
                        className="h-[42px] px-4 rounded-lg bg-[#121316] border border-[#343842] hover:border-[#5C6370] text-[#F2F4F8] text-[14px] font-medium inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px]"
                      >
                        <ExternalLink className="w-4 h-4 text-[#9AA1AE]" />
                        Open Chat
                      </button>
                    </>
                  )}

                  <button
                    type="button"
                    onClick={() =>
                      runAction("restart", () => invoke("restart_server"))
                    }
                    disabled={busyAction !== null || snap.rocm_updating}
                    className="h-[42px] px-4 rounded-lg bg-[#121316] border border-[#343842] hover:border-[#5C6370] text-[#F2F4F8] text-[14px] font-medium inline-flex items-center gap-2 cursor-pointer disabled:opacity-50 active:translate-y-[1px]"
                  >
                    <RotateCcw className="w-4 h-4 text-[#9AA1AE]" />
                    Restart
                  </button>
                </div>
              </div>

              {/* Preset Segmented Rocker Switch Row */}
              <div className="mt-4 pt-4 border-t border-[#262930] flex flex-wrap items-center justify-between gap-4">
                <div className="flex flex-wrap items-center gap-3">
                  <span className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                    PRESET
                  </span>
                  <div className="inline-flex flex-wrap bg-[#0B0C0E] p-1 border border-[#262930] rounded-lg">
                    {activePresets.map((preset) => {
                      const isSelected = preset === snap.active_preset;
                      return (
                        <button
                          key={preset}
                          type="button"
                          onClick={() => {
                            if (!isSelected) {
                              runAction(`preset-${preset}`, () =>
                                invoke("switch_preset", { presetName: preset })
                              );
                            }
                          }}
                          disabled={busyAction !== null || snap.rocm_updating}
                          className={`h-[38px] px-4 rounded-lg text-[14px] font-semibold uppercase tracking-[0.04em] cursor-pointer transition-colors disabled:opacity-50 ${
                            isSelected
                              ? "bg-[var(--accent)] text-[#0B0C0E]"
                              : "text-[#9AA1AE] hover:text-[#F2F4F8]"
                          }`}
                        >
                          {formatPresetLabel(preset)}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <button
                  type="button"
                  onClick={() => {
                    setStorageRefreshSignal((n) => n + 1);
                    setActiveTab("models");
                  }}
                  className="h-[38px] px-3.5 rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#9AA1AE] hover:text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer"
                >
                  Switch or Manage Models
                  <ArrowRight className="w-3.5 h-3.5" />
                </button>
              </div>
            </section>

            {/* Non-intrusive Launcher Self-Update Banner (dismissable per version) */}
            {snap.updates?.launcher?.update_available &&
              snap.updates.launcher.latest_version &&
              dismissedUpdateVer !== snap.updates.launcher.latest_version && (
                <div className="rounded-lg bg-[#0A84FF]/10 border border-[#0A84FF]/35 px-4 py-2.5 flex flex-wrap items-center justify-between gap-3 text-[12.5px]">
                  <div className="flex flex-wrap items-center gap-2 text-[#D1D5DB]">
                    <span className="px-2 py-0.5 rounded bg-[#0A84FF]/20 text-[#60A5FA] font-mono text-[11px] font-bold">
                      UPDATE v{snap.updates.launcher.latest_version}
                    </span>
                    <span>
                      AIAI Launcher v{snap.updates.launcher.latest_version} is available (running v{snap.updates.launcher.current_version}).
                    </span>
                    {snap.updates.launcher.asset_sha256 && (
                      <span
                        className="font-mono text-[11px] text-[#9AA1AE]"
                        title={snap.updates.launcher.asset_sha256}
                      >
                        SHA-256: {snap.updates.launcher.asset_sha256.slice(0, 12)}…
                      </span>
                    )}
                  </div>
                  <div className="flex items-center gap-2">
                    {snap.updates.launcher.release_url && (
                      <a
                        href={snap.updates.launcher.release_url}
                        target="_blank"
                        rel="noreferrer"
                        className="h-[28px] px-3 rounded-md bg-[#121316] border border-[#343842] hover:border-[#60A5FA] text-[#F2F4F8] text-[12px] font-medium inline-flex items-center gap-1.5"
                      >
                        <ExternalLink className="w-3.5 h-3.5 text-[#60A5FA]" />
                        Release Notes
                      </a>
                    )}
                    <button
                      type="button"
                      aria-label="Dismiss update notification"
                      onClick={() => {
                        const ver = snap.updates?.launcher?.latest_version ?? "";
                        setDismissedUpdateVer(ver);
                        try {
                          window.localStorage.setItem("aiai_dismissed_launcher_version", ver);
                        } catch {}
                      }}
                      className="w-7 h-7 rounded-md hover:bg-[#1A1C21] text-[#9AA1AE] hover:text-[#F2F4F8] inline-flex items-center justify-center cursor-pointer"
                    >
                      <X className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              )}

            {/* Bay 2: 20-Segment RX 7900 XT VRAM LED Meter */}
            <VramMeter vram={telemetry?.vram} isActive={isServerActive} />

            {/* Pre-launch VRAM & Context-Fit Guardrail */}
            {vramEstimate && (
              <VramFitBar
                compact
                estimate={vramEstimate}
                onFitContext={() =>
                  runAction("fit-ctx", async () => {
                    await invoke("fit_context_to_vram_cmd", {
                      modelId: snap.active_model_id,
                      preset: snap.active_preset,
                    });
                    const updated = await invoke<VramEstimate>("estimate_vram_fit", {
                      modelId: snap.active_model_id,
                      preset: snap.active_preset,
                    });
                    setVramEstimate(updated);
                  })
                }
              />
            )}

            {vramEstimate?.status === "overflow" &&
              (snap.status === "sleeping" || snap.status === "error") &&
              !overflowDismissed && (
                <div className="rounded-lg bg-[#FF3B30]/10 border border-[#FF3B30]/40 px-4 py-3 flex flex-wrap items-center justify-between gap-3">
                  <div className="flex items-center gap-2 text-[13px] text-[#FF9B95]">
                    <AlertTriangle className="w-4 h-4 shrink-0 text-[#FF6B63]" />
                    <span>
                      Selected preset is estimated to exceed your GPU VRAM ceiling.
                    </span>
                  </div>
                  <div className="flex items-center gap-2">
                    {vramEstimate.recommended_context !== null && (
                      <button
                        type="button"
                        disabled={busyAction !== null || snap.rocm_updating}
                        onClick={() =>
                          runAction("fit-launch", async () => {
                            await invoke("fit_context_to_vram_cmd", {
                              modelId: snap.active_model_id,
                              preset: snap.active_preset,
                            });
                            await invoke("start_server");
                          })
                        }
                        className="h-[32px] px-3 rounded-md bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[#0B0C0E] text-[12px] font-semibold cursor-pointer disabled:opacity-50"
                      >
                        Fit Context &amp; Launch
                      </button>
                    )}
                    <button
                      type="button"
                      disabled={busyAction !== null || snap.rocm_updating}
                      onClick={() => {
                        setOverflowDismissed(true);
                        runAction("launch-anyway", () => invoke("start_server"));
                      }}
                      className="h-[32px] px-3 rounded-md bg-[#121316] border border-[#343842] hover:border-[#5C6370] text-[#F2F4F8] text-[12px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      Launch Anyway
                    </button>
                  </div>
                </div>
              )}

            {/* Bay 3: Live Telemetry + Speed Test & Benchmark History */}
            <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
              {/* Left: Recessed Telemetry Well */}
              <section className="lg:col-span-5 bg-[#0B0C0E] border border-[#262930] rounded-lg p-5 flex flex-col gap-5">
                <h2 className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                  LIVE TELEMETRY
                </h2>

                <div className="grid grid-cols-2 gap-4">
                  <div>
                    <div className="text-[12px] font-bold uppercase tracking-[0.08em] text-[#5C6370]">
                      GEN SPEED
                    </div>
                    <div className="font-mono font-bold tabular-nums mt-1 leading-none">
                      <span className="text-[30px] text-[#F2F4F8]">
                        {telemetry?.predicted_tps != null
                          ? telemetry.predicted_tps.toFixed(1)
                          : "0.0"}
                      </span>
                      <span className="text-[13px] font-normal text-[#9AA1AE] ml-1.5">
                        tok/s
                      </span>
                    </div>
                  </div>

                  <div>
                    <div className="text-[12px] font-bold uppercase tracking-[0.08em] text-[#5C6370]">
                      KV CACHE FILL
                    </div>
                    <div className="font-mono font-bold tabular-nums mt-1 leading-none">
                      <span className="text-[30px] text-[#F2F4F8]">
                        {kvPct != null ? kvPct.toFixed(1) : "0.0"}
                      </span>
                      <span className="text-[13px] font-normal text-[#9AA1AE] ml-1">
                        %
                      </span>
                    </div>
                    <div className="mt-2.5 h-2 rounded-lg bg-[#1A1C21] border border-[#262930] overflow-hidden">
                      <div
                        className="h-full bg-[#2ED573] transition-all duration-300"
                        style={{ width: `${kvPct ?? 0}%` }}
                      />
                    </div>
                  </div>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 text-[13px] font-mono text-[#9AA1AE] pt-3 border-t border-[#262930] tabular-nums">
                  <span>
                    SLOTS:{" "}
                    <strong className="text-[#F2F4F8]">
                      {telemetry
                        ? `${telemetry.active_slots}/${telemetry.total_slots}`
                        : "—"}
                    </strong>
                  </span>
                  <span>
                    MTP ACCEPT:{" "}
                    <strong className="text-[#F2F4F8]">
                      {telemetry?.mtp_acceptance_rate != null
                        ? `${telemetry.mtp_acceptance_rate.toFixed(1)}%`
                        : "—"}
                    </strong>
                  </span>
                </div>

                <div className="tools text-xs tabular-nums max-h-36 overflow-auto">
                  {telemetry?.slots.map(slot => <div key={slot.id} className="flex flex-wrap gap-x-3 py-1">
                    <strong>#{slot.id} · {slot.state}</strong>
                    <span>Prompt {slot.processed ?? "—"}</span>
                    <span>Generated {slot.generated ?? "—"}</span>
                    <span>KV reuse {slot.reuse == null ? "—" : Math.round(slot.reuse * 100) + "%"}</span>
                  </div>)}
                  {snap.benchmark_running ? <button onClick={() => invoke("cancel_generation").catch(e => handleError(String(e)))}>
                    Cancel Generation · Speed Test
                  </button> : !!telemetry?.slots.length && <small>Cancel external requests in the originating client.</small>}
                </div>
                <Sparkline samples={tpsHistory} active={isServerActive} />
              </section>

              {/* Right: Speed Test & Persistent History */}
              <section className="lg:col-span-7 bg-[#1A1C21] border border-[#262930] rounded-lg p-5 flex flex-col gap-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <h2 className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                      BENCHMARK & REGRESSION LOG
                    </h2>
                    <p className="text-[13px] text-[#9AA1AE] mt-0.5">
                      {snap.last_benchmark
                        ? `Last run: ${snap.last_benchmark.predicted_per_second.toFixed(
                            1
                          )} tok/s gen · ${snap.last_benchmark.prompt_per_second.toFixed(
                            0
                          )} tok/s prefill`
                        : "Baseline ~117 tok/s — start server to run an uncached speed test"}
                    </p>
                  </div>

                  <button
                    type="button"
                    onClick={() =>
                      runAction("benchmark", () => invoke("run_speed_test"))
                    }
                    disabled={
                      snap.status !== "ready" ||
                      snap.benchmark_running ||
                      busyAction !== null
                    }
                    className="h-[40px] px-4 rounded-lg bg-[#121316] border border-[#343842] hover:border-[var(--accent)] text-[14px] font-semibold text-[#F2F4F8] inline-flex items-center gap-2 cursor-pointer disabled:opacity-45 active:translate-y-[1px]"
                  >
                    <Gauge
                      className={`w-4 h-4 text-[var(--accent)] ${
                        snap.benchmark_running ? "animate-spin" : ""
                      }`}
                    />
                    {snap.benchmark_running ? "Running..." : "Run Speed Test"}
                  </button>
                </div>

                <BenchmarkMatrix snap={snap} error={handleError} />
              </section>
            </div>
          </div>
        )}

        {activeTab === "models" && (
          <StorageTab
            models={snap.models}
            activeModelId={snap.active_model_id}
            busy={busyAction !== null || snap.rocm_updating}
            onSelectModel={(modelId) =>
              runAction(`model-${modelId}`, () =>
                invoke("switch_model", { modelId })
              )
            }
            onEditModel={(modelId) => setEditingModelId(modelId)}
            onError={handleError}
            refreshSignal={storageRefreshSignal}
          />
        )}

        {activeTab === "import" && (
          <ImportModelTab queue={snap.downloads} importing={snap.hf_importing} onError={handleError} />
        )}

        {activeTab === "logs" && (
          <LogsTab
            logStream={logStream}
            onChangeStream={setLogStream}
            logPath={logPath}
            logContent={logContent}
            onClearView={() => setLogContent("")}
            onOpenLogsFolder={() =>
              runAction("open-logs", () => invoke("open_logs_folder"))
            }
            onCopyDebugSummary={handleCopyDebugSummary}
            copiedDebug={copiedDebug}
          />
        )}

        {activeTab === "config" && (
          <div className="flex flex-col gap-5">
            {/* Startup & Behavior */}
            <section className="bg-[#1A1C21] border border-[#262930] rounded-lg p-6 flex flex-col gap-4">
              <h2 className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                STARTUP & BEHAVIOR
              </h2>

              {/* Startup Mode 3-Way Segmented Rocker Switch (NO <select>) */}
              <div className="flex flex-wrap items-center justify-between gap-4 py-2 border-b border-[#262930]">
                <div className="min-w-0">
                  <div className="text-[15px] font-medium text-[#F2F4F8]">
                    Startup Mode
                  </div>
                  <div className="text-[13px] text-[#9AA1AE] mt-0.5">
                    What happens when you open AIAI Launcher manually.
                  </div>
                </div>
                <div className="inline-flex bg-[#0B0C0E] p-1 border border-[#262930] rounded-lg">
                  {STARTUP_MODES.map((opt) => {
                    const isActive = snap.startup_mode === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        disabled={busyAction !== null}
                        onClick={() => {
                          if (!isActive) {
                            runAction("startup-mode", () =>
                              invoke("set_startup_mode", { mode: opt.value })
                            );
                          }
                        }}
                        className={`h-[38px] px-4 rounded-lg text-[13px] font-semibold cursor-pointer transition-colors disabled:opacity-50 ${
                          isActive
                            ? "bg-[var(--accent)] text-[#0B0C0E]"
                            : "text-[#9AA1AE] hover:text-[#F2F4F8]"
                        }`}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </div>

              <HardwareToggleRow
                label="Browser App Mode (--app)"
                description="Open the chat Web UI in a clean dedicated Edge/Chrome window without browser tabs."
                checked={snap.browser_app_mode}
                disabled={busyAction !== null}
                onToggle={() =>
                  runAction("browser", () => invoke("toggle_browser_app_mode"))
                }
              />

              <HardwareToggleRow
                label="Start Dormant with Windows"
                description="Launch silently to the system tray on login using 0 MB VRAM and 0 MB WebView2 RAM."
                checked={snap.autostart_enabled}
                disabled={busyAction !== null}
                onToggle={() =>
                  runAction("autostart", () => invoke("toggle_autostart"))
                }
              />

              <HardwareToggleRow
                label="KV Prompt Cache Persistence"
                description="Save and reuse prompt KV slots on disk inside E:\AIAI\cache\slots."
                checked={snap.kv_cache_persistence}
                disabled={busyAction !== null || snap.rocm_updating}
                onToggle={() =>
                  runAction("kv-cache", () =>
                    invoke("toggle_kv_cache_persistence")
                  )
                }
                last
              />
            </section>

            {/* Network & LAN Security */}
            <section className="bg-[#1A1C21] border border-[#262930] rounded-lg p-6 flex flex-col gap-4">
              <h2 className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                NETWORK & LAN ACCESS
              </h2>

              <HardwareToggleRow
                label="LAN Mode (0.0.0.0)"
                description="Allow other devices on your local network to connect using a Bearer API key."
                checked={snap.lan_mode}
                disabled={busyAction !== null || snap.rocm_updating}
                onToggle={() =>
                  runAction("lan", () => invoke("toggle_lan_mode"))
                }
                last={!snap.lan_mode}
              />

              {snap.lan_mode && (
                <div className="bg-[#0B0C0E] border border-[#262930] rounded-lg px-4 py-3 flex flex-wrap items-center justify-between gap-3">
                  <span className="text-[14px] font-mono text-[#F2F4F8] truncate select-text">
                    {revealKey ? snap.lan_api_key : maskedKey}
                  </span>
                  <div className="flex items-center gap-2 shrink-0">
                    <button
                      type="button"
                      onClick={() => setRevealKey((v) => !v)}
                      className="h-[38px] px-3.5 rounded-lg bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer"
                    >
                      {revealKey ? (
                        <>
                          <EyeOff className="w-4 h-4 text-[#9AA1AE]" />
                          Hide
                        </>
                      ) : (
                        <>
                          <Eye className="w-4 h-4 text-[#9AA1AE]" />
                          Reveal
                        </>
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={handleCopyKey}
                      className="h-[38px] px-3.5 rounded-lg bg-[#1A1C21] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer"
                    >
                      {copiedKey ? (
                        <>
                          <Check className="w-4 h-4 text-[#2ED573]" />
                          Copied
                        </>
                      ) : (
                        <>
                          <Copy className="w-4 h-4 text-[#9AA1AE]" />
                          Copy Key
                        </>
                      )}
                    </button>
                  </div>
                </div>
              )}
            </section>

            {/* Ergonomics & GPU Conflict Watchlist */}
            <section className="bg-[#1A1C21] border border-[#262930] rounded-lg p-6 flex flex-col gap-5">
              <h2 className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                HOTKEY, IDLE TIMEOUT & GPU WATCHLIST
              </h2>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                <label className="flex flex-col gap-1.5">
                  <span className="text-[14px] font-medium text-[#F2F4F8]">
                    Global Hotkey
                  </span>
                  <span className="text-[13px] text-[#9AA1AE]">
                    Wakes the server and opens chat from anywhere in Windows.
                  </span>
                  <input
                    type="text"
                    value={hotkeyInput}
                    onChange={(e) => {
                      setHotkeyInput(e.target.value);
                      setErgonomicsDirty(true);
                    }}
                    placeholder="Ctrl+Alt+Q"
                    className="h-[40px] mt-1 rounded-lg bg-[#0B0C0E] border border-[#262930] px-3.5 font-mono text-[14px] text-[#F2F4F8] outline-none focus:border-[var(--accent)]"
                  />
                </label>

                <label className="flex flex-col gap-1.5">
                  <span className="text-[14px] font-medium text-[#F2F4F8]">
                    Idle Auto-Unload (minutes)
                  </span>
                  <span className="text-[13px] text-[#9AA1AE]">
                    Puts the model to sleep to free 20 GB VRAM (0 = disabled).
                  </span>
                  <input
                    type="number"
                    min={0}
                    max={1440}
                    value={idleInput}
                    onChange={(e) => {
                      setIdleInput(e.target.value);
                      setErgonomicsDirty(true);
                    }}
                    className="h-[40px] mt-1 rounded-lg bg-[#0B0C0E] border border-[#262930] px-3.5 font-mono text-[14px] text-[#F2F4F8] outline-none focus:border-[var(--accent)]"
                  />
                </label>
              </div>

              {ergonomicsDirty && (
                <div className="flex items-center justify-end gap-2">
                  <button
                    type="button"
                    onClick={() => {
                      setHotkeyInput(snap.global_hotkey);
                      setIdleInput(String(snap.idle_unload_minutes));
                      setErgonomicsDirty(false);
                    }}
                    className="h-[38px] px-4 rounded-lg bg-[#121316] border border-[#262930] text-[13px] text-[#9AA1AE] hover:text-[#F2F4F8] cursor-pointer"
                  >
                    Reset
                  </button>
                  <button
                    type="button"
                    onClick={handleSaveErgonomics}
                    disabled={busyAction !== null}
                    className="h-[38px] px-4 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[#0B0C0E] text-[13px] font-semibold inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
                  >
                    <Save className="w-4 h-4" />
                    Save & Apply
                  </button>
                </div>
              )}

              <div className="pt-4 border-t border-[#262930]">
                <div className="flex flex-wrap items-center justify-between gap-2 mb-2">
                  <div>
                    <div className="text-[15px] font-medium text-[#F2F4F8] flex items-center gap-2">
                      <Cpu className="w-4 h-4 text-[#FFB020]" />
                      GPU Conflict Watchlist
                    </div>
                    <div className="text-[13px] text-[#9AA1AE]">
                      Automatically unloads the LLM when any listed game or GPU
                      app starts.
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={handleOpenAppPicker}
                    className="h-[38px] px-3.5 rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] cursor-pointer"
                  >
                    {showAppPicker ? "Close Picker" : "Pick from Running Apps"}
                  </button>
                </div>

                <div className="flex flex-wrap gap-2 mt-3 mb-3">
                  {snap.gpu_conflict_watchlist.length > 0 ? (
                    snap.gpu_conflict_watchlist.map((proc) => (
                      <span
                        key={proc}
                        className="inline-flex items-center gap-2 px-3 py-1.5 rounded-lg text-[13px] font-mono bg-[#0B0C0E] border border-[#FFB020]/40 text-[#FFB020]"
                      >
                        {proc}
                        <button
                          type="button"
                          onClick={() => handleRemoveWatchlistItem(proc)}
                          className="text-[#9AA1AE] hover:text-[#F2F4F8] cursor-pointer"
                          title={`Remove ${proc}`}
                        >
                          <X className="w-3.5 h-3.5" />
                        </button>
                      </span>
                    ))
                  ) : (
                    <span className="text-[13px] text-[#5C6370]">
                      No watched apps configured.
                    </span>
                  )}
                </div>

                <div className="flex gap-2">
                  <input
                    type="text"
                    value={watchlistInput}
                    onChange={(e) => setWatchlistInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        handleAddWatchlistItem(watchlistInput);
                      }
                    }}
                    placeholder="Add executable name (e.g. blender.exe)"
                    className="flex-1 h-[40px] rounded-lg bg-[#0B0C0E] border border-[#262930] px-3.5 font-mono text-[13px] text-[#F2F4F8] placeholder:text-[#5C6370] outline-none focus:border-[var(--accent)]"
                  />
                  <button
                    type="button"
                    onClick={() => handleAddWatchlistItem(watchlistInput)}
                    disabled={!watchlistInput.trim()}
                    className="h-[40px] px-4 rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                  >
                    <Plus className="w-4 h-4" />
                    Add
                  </button>
                </div>

                {showAppPicker && (
                  <div className="mt-3 max-h-44 overflow-y-auto rounded-lg bg-[#0B0C0E] border border-[#262930] p-1.5 grid grid-cols-1 sm:grid-cols-2 gap-1">
                    {runningApps.length > 0 ? (
                      runningApps.map((appName) => (
                        <button
                          key={appName}
                          type="button"
                          onClick={() => handleAddWatchlistItem(appName)}
                          className="text-left px-3 py-2 rounded-lg text-[13px] font-mono text-[#F2F4F8] hover:bg-[var(--accent)] hover:text-[#0B0C0E] cursor-pointer truncate"
                        >
                          {appName}
                        </button>
                      ))
                    ) : (
                      <span className="px-3 py-2 text-[13px] text-[#5C6370]">
                        No user processes detected.
                      </span>
                    )}
                  </div>
                )}
              </div>
            </section>

            {/* Runtime & Model Updates */}
            <section className="bg-[#1A1C21] border border-[#262930] rounded-lg p-6">
              <div className="flex flex-wrap items-center justify-between gap-3 mb-4">
                <div>
                  <h2 className="text-[12px] font-bold uppercase tracking-[0.1em] text-[#9AA1AE]">
                    RUNTIME & MODEL UPDATES
                  </h2>
                  {snap.updates?.checked_at && (
                    <span className="text-[13px] font-mono text-[#5C6370]">
                      Last checked at {snap.updates.checked_at}
                    </span>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() =>
                    runAction("updates", () => invoke("check_updates_now"))
                  }
                  disabled={
                    snap.updates_checking ||
                    snap.rocm_updating ||
                    busyAction !== null
                  }
                  className="h-[38px] px-4 rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-2 cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-4 h-4 text-[#9AA1AE] ${
                      snap.updates_checking ? "animate-spin" : ""
                    }`}
                  />
                  {snap.updates_checking ? "Checking..." : "Check Now"}
                </button>
              </div>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                {/* ROCm Runtime Status */}
                <div className="rounded-lg bg-[#0B0C0E] border border-[#262930] p-4 flex flex-col gap-3">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[14px] font-semibold text-[#F2F4F8]">
                      llamacpp-rocm (gfx110X)
                    </span>
                    {snap.updates ? (
                      snap.updates.runtime.error ? (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-mono font-semibold bg-[#FFB020]/15 text-[#FFB020] border border-[#FFB020]/40">
                          ERROR
                        </span>
                      ) : snap.updates.runtime.update_available ? (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-mono font-semibold bg-[var(--accent)]/15 text-[var(--accent)] border border-[var(--accent)]/40">
                          UPDATE
                        </span>
                      ) : (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-mono font-semibold bg-[#2ED573]/15 text-[#2ED573] border border-[#2ED573]/40">
                          UP TO DATE
                        </span>
                      )
                    ) : (
                      <span className="text-[12px] font-mono text-[#5C6370]">
                        NOT CHECKED
                      </span>
                    )}
                  </div>

                  <div className="text-[13px] font-mono text-[#9AA1AE]">
                    {snap.updates ? (
                      snap.updates.runtime.error ? (
                        <span className="text-[#FFB020]">
                          {snap.updates.runtime.error}
                        </span>
                      ) : (
                        <>
                          Installed: {snap.updates.runtime.current_version ?? "?"}{" "}
                          · Latest: {snap.updates.runtime.latest_version ?? "?"}
                        </>
                      )
                    ) : (
                      "Click Check Now or wait for server Ready state."
                    )}
                  </div>

                  {snap.rocm_updating && rocmProgress && (
                    <div className="pt-2 border-t border-[#262930]">
                      <div className="flex items-center justify-between text-[13px] font-mono text-[#F2F4F8] mb-1.5">
                        <span className="truncate">{rocmProgress.message}</span>
                        {rocmProgress.percent != null && (
                          <span className="ml-2">{rocmProgress.percent}%</span>
                        )}
                      </div>
                      <div className="h-2.5 rounded-lg bg-[#1A1C21] border border-[#262930] overflow-hidden">
                        <div
                          className="h-full bg-[var(--accent)] transition-all duration-300"
                          style={{ width: `${rocmProgress.percent ?? 100}%` }}
                        />
                      </div>
                    </div>
                  )}

                  {!snap.rocm_updating &&
                    snap.updates?.runtime.update_available &&
                    snap.updates.runtime.asset_url && (
                      <div className="pt-2 border-t border-[#262930]">
                        {!confirmRocmUpdate ? (
                          <button
                            type="button"
                            onClick={() => setConfirmRocmUpdate(true)}
                            className="h-[38px] px-4 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[#0B0C0E] text-[13px] font-semibold inline-flex items-center gap-2 cursor-pointer"
                          >
                            <Download className="w-4 h-4" />
                            Update ROCm ({snap.updates.runtime.latest_version})
                          </button>
                        ) : (
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="text-[13px] text-[#FFB020] w-full">
                              Stops server, swaps runtime with automatic
                              rollback, and verifies ROCm0.
                            </span>
                            <button
                              type="button"
                              onClick={() => {
                                setConfirmRocmUpdate(false);
                                setRocmProgress(null);
                                runAction("rocm-update", () =>
                                  invoke("update_rocm_runtime")
                                );
                              }}
                              className="h-[38px] px-4 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[#0B0C0E] text-[13px] font-semibold cursor-pointer"
                            >
                              Confirm Update
                            </button>
                            <button
                              type="button"
                              onClick={() => setConfirmRocmUpdate(false)}
                              className="h-[38px] px-3.5 rounded-lg bg-[#1A1C21] border border-[#262930] text-[13px] text-[#9AA1AE] hover:text-[#F2F4F8] cursor-pointer"
                            >
                              Cancel
                            </button>
                          </div>
                        )}
                      </div>
                    )}
                </div>

                {/* HF Model SHA-256 Status */}
                <div className="rounded-lg bg-[#0B0C0E] border border-[#262930] p-4 flex flex-col gap-3">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[14px] font-semibold text-[#F2F4F8]">
                      Hugging Face GGUF (SHA-256)
                    </span>
                    {snap.updates?.model ? (
                      snap.updates.model.error ? (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-mono font-semibold bg-[#FFB020]/15 text-[#FFB020] border border-[#FFB020]/40">
                          ERROR
                        </span>
                      ) : snap.updates.model.update_available ? (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-mono font-semibold bg-[var(--accent)]/15 text-[var(--accent)] border border-[var(--accent)]/40">
                          UPDATE
                        </span>
                      ) : (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-mono font-semibold bg-[#2ED573]/15 text-[#2ED573] border border-[#2ED573]/40">
                          VERIFIED
                        </span>
                      )
                    ) : (
                      <span className="text-[12px] font-mono text-[#5C6370]">
                        {activeModel?.hf_repo ? "PENDING" : "NO REPO"}
                      </span>
                    )}
                  </div>
                  <div className="text-[13px] font-mono text-[#9AA1AE] break-words">
                    {snap.updates?.model
                      ? snap.updates.model.reason
                      : activeModel?.hf_repo ||
                        "Set hf_repo in the model profile to track updates."}
                  </div>
                </div>
              </div>
            </section>

            {/* System & Diagnostics Shortcuts */}
            <section className="bg-[#1A1C21] border border-[#262930] rounded-lg px-6 py-4 flex flex-wrap items-center justify-between gap-3">
              <div className="flex flex-wrap items-center gap-2.5">
                <button
                  type="button"
                  onClick={() =>
                    runAction("edit-config", () => invoke("edit_config_file"))
                  }
                  className="h-[38px] px-4 rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-2 cursor-pointer"
                >
                  <FileCode2 className="w-4 h-4 text-[#9AA1AE]" />
                  Edit config.toml
                </button>
                <button
                  type="button"
                  onClick={() =>
                    runAction("reload-config", () =>
                      invoke("reload_config_file")
                    )
                  }
                  disabled={busyAction !== null}
                  className="h-[38px] px-4 rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-2 cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw className="w-4 h-4 text-[#9AA1AE]" />
                  Reload Config
                </button>
                <button
                  type="button"
                  onClick={() =>
                    runAction("open-logs", () => invoke("open_logs_folder"))
                  }
                  className="h-[38px] px-4 rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-2 cursor-pointer"
                >
                  <FolderOpen className="w-4 h-4 text-[#9AA1AE]" />
                  Open Logs Folder
                </button>
                <button
                  type="button"
                  onClick={handleCopyDebugSummary}
                  className="h-[38px] px-4 rounded-lg bg-[#121316] border border-[#262930] hover:border-[#343842] text-[13px] font-medium text-[#F2F4F8] inline-flex items-center gap-2 cursor-pointer"
                >
                  {copiedDebug ? (
                    <>
                      <Check className="w-4 h-4 text-[#2ED573]" />
                      Copied Debug Summary
                    </>
                  ) : (
                    <>
                      <Bug className="w-4 h-4 text-[#9AA1AE]" />
                      Copy Debug Summary
                    </>
                  )}
                </button>
              </div>
              <span className="text-[12px] font-mono text-[#5C6370]">
                Closing window destroys WebView2 (0 MB idle RAM)
              </span>
            </section>
          </div>
        )}
      </main>

      {editingModelId && (
        <ModelProfileModal
          modelId={editingModelId} model={snap.models.find(m=>m.id===editingModelId)} running={snap.active_model_id===editingModelId&&["ready","generating","loading"].includes(snap.status)} initialPreset={snap.active_preset}
          onClose={() => setEditingModelId(null)}
          onError={handleError}
        />
      )}
    </div>
  );
}

interface HardwareToggleRowProps {
  label: string;
  description: string;
  checked: boolean;
  disabled: boolean;
  onToggle: () => void;
  last?: boolean;
}

function HardwareToggleRow({
  label,
  description,
  checked,
  disabled,
  onToggle,
  last = false,
}: HardwareToggleRowProps) {
  return (
    <div
      className={`flex items-center justify-between gap-4 py-2 ${
        last ? "" : "border-b border-[#262930]"
      }`}
    >
      <div className="min-w-0">
        <div className="text-[15px] font-medium text-[#F2F4F8]">{label}</div>
        <div className="text-[13px] text-[#9AA1AE] mt-0.5">{description}</div>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={onToggle}
        className={`relative h-7 w-12 shrink-0 rounded-lg border transition-colors cursor-pointer disabled:opacity-50 ${
          checked
            ? "bg-[var(--accent)] border-[var(--accent)]"
            : "bg-[#0B0C0E] border-[#343842]"
        }`}
      >
        <span
          className={`block h-5 w-5 rounded-lg transition-transform ${
            checked
              ? "translate-x-[22px] bg-[#0B0C0E]"
              : "translate-x-[2px] bg-[#646B7A]"
          }`}
        />
      </button>
    </div>
  );
}

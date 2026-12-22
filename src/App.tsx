import { diagnose } from "./utils/tuning"
import { Race } from "./components/Studio"
import { BenchmarkMatrix } from "./components/BenchmarkMatrix";
import {CommandPalette,copyApi} from "./components/CommandPalette"
import { Diagnostics } from "./components/Diagnostics";
import {Preferences} from "./components/Preferences"
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  ShieldCheck, LayoutDashboard, Layers, Settings2, ScrollText, Activity,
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

const navIcons = { console: LayoutDashboard, models: Layers, import: Download, logs: ScrollText, config: Settings2 };
const TABS: { id: TabId; label: string }[] = [
  { id: "console", label: "Dashboard" },
  { id: "models", label: "Models" },
  { id: "import", label: "Import" },
  { id: "logs", label: "Logs" },
  { id: "config", label: "Preferences" },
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
  const [older,setOlder]=useState("")
  const [confirmOlder,askOlder]=useState("")
  const [confirmRocmUpdate, setConfirmRocmUpdate] = useState(false);
  const [rocmProgress, setRocmProgress] = useState<RocmUpdateProgress | null>(
    null
  );

  // Phase 3 states
  const [profileTab,setProfileTab] = useState<"Model"|"Preset"|"Launch options"|"Optimize"|"Folders & shell"|"Recovery">("Preset")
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

  function openGguf(selectedPath?: string) {
    return runAction("open-gguf", async () => {
      const path = selectedPath ?? await invoke<string | null>("pick_gguf_file");
      if (!path) return;
      const modelId = await invoke<string>("local_model", { path, mode: "link" });
      if (modelId !== snap?.active_model_id) {
        await invoke("switch_model", { modelId });
      }
      setActiveTab("console");
    });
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
        if (editingModelId) {
          if (!document.querySelector("dialog[open]"))
            document.querySelector<HTMLButtonElement>('[aria-label="Model profile"] [aria-label="Close modal"]')?.click()
        }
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
      <div className="h-screen bg-[var(--canvas)] text-[var(--secondary)] flex items-center justify-center text-[13px]">
        {errorBanner || "Opening dashboard…"}
      </div>
    );
  }

  const loadingElapsedSec =
    snap.status === "loading" && snap.loading_started_ms
      ? Math.max(0, (nowMs - snap.loading_started_ms) / 1000)
      : 0;

  const canOpenGguf = !busyAction && !snap.rocm_updating &&
    snap.status !== "loading" && snap.status !== "generating";
  const activePresets = activeModel?.presets ?? [snap.active_preset];
  const maskedKey = snap.lan_api_key
    ? `${snap.lan_api_key.slice(0, 8)}${"•".repeat(16)}${snap.lan_api_key.slice(-4)}`
    : "Auto-generated when LAN Mode is enabled";

  const kvPct =
    telemetry?.kv_cache_usage_ratio != null
      ? Math.round(telemetry.kv_cache_usage_ratio * 1000) / 10
      : null;

  return (
    <div className="dashboard">
      <TitleBar
        status={snap.status}
        host={snap.host}
        port={snap.port}
        loadingElapsedSec={loadingElapsedSec}
        busy={busyAction !== null || snap.rocm_updating}
        onOpenWebUi={() => runAction("open", () => invoke("open_web_ui"))}
      />

      <nav aria-label="Workspace">
        <div className="nav-list">
          {TABS.map((tab, index) => {
            const Icon = navIcons[tab.id];
            return (
              <button
                key={tab.id}
                title={"Ctrl+" + (index + 1)}
                aria-current={activeTab === tab.id ? "page" : undefined}
                type="button"
                onClick={() => {
                  if (tab.id === "models") {
                    setStorageRefreshSignal((n) => n + 1);
                  }
                  setActiveTab(tab.id);
                }}
                className="nav-item"
              >
                <Icon size={17} /> <span>{tab.label}</span>
                {tab.id === "import" && snap.hf_importing && (
                  <span className="w-2 h-2 rounded-full bg-[var(--accent)] animate-pulse" />
                )}
              </button>
            );
          })}
        </div>

        <div className="nav-hint"><kbd>Ctrl K</kbd> Commands</div>
      </nav>

      <main className="workspace">
        <div className="page-title">
          <h1>{TABS.find(t => t.id === activeTab)?.label}</h1>
          {snap.last_status_note && <span role="status">{snap.last_status_note}</span>}
        </div>
        {/* Conditional IPC Error Banner */}
        {errorBanner && (
          <div role="alert" className="border-l-4 border-l-[var(--danger)] bg-[var(--panel)] border border-[var(--line)] rounded-lg px-4 py-3 text-[13px] text-[var(--ink)] flex items-center justify-between gap-4 shrink-0">
            <span className="break-words">{errorBanner}</span>
            <button
              type="button"
              onClick={() => setErrorBanner(null)}
              className="h-[34px] px-3 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--secondary)] hover:text-[var(--ink)] cursor-pointer shrink-0"
            >
              Dismiss
            </button>
          </div>
        )}

        {/* Conditional Windows Defender Exclusion Tip */}
        {!snap.defender_check_dismissed &&
          defenderInfo &&
          defenderInfo.excluded !== true && (
            <div className="border-l-4 border-l-[var(--warn)] bg-[var(--panel)] border border-[var(--line)] rounded-lg p-4 flex flex-wrap items-center justify-between gap-4 shrink-0">
              <div className="flex items-start gap-3 min-w-0 flex-1">
                <Shield className="w-5 h-5 text-[var(--warn)] shrink-0 mt-0.5" />
                <div className="min-w-0">
                  <div className="text-[13px] font-semibold text-[var(--ink)]">
                    Windows Defender Exclusion Recommended
                  </div>
                  <div className="text-[13px] text-[var(--secondary)] mt-0.5">
                    {defenderInfo.message}
                  </div>
                </div>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  type="button"
                  onClick={handleCopyDefenderCmd}
                  className="h-[38px] px-4 rounded-lg bg-[var(--warn)] hover:bg-[var(--warn)] text-[var(--well)] text-[13px] font-semibold inline-flex items-center gap-2 cursor-pointer"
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
                  className="w-[38px] h-[38px] rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[var(--secondary)] hover:text-[var(--ink)] inline-flex items-center justify-center cursor-pointer"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>
            </div>
          )}

        {/* Conditional Crash Fault Banner */}
        {snap.status === "error" && snap.crash_info && (
          <section className="border-l-4 border-l-[var(--danger)] bg-[var(--panel)] border border-[var(--line)] rounded-lg p-5 shrink-0">
            <div className="flex flex-wrap items-center justify-between gap-3 mb-3">
              <div className="flex flex-wrap items-center gap-3">
                <AlertTriangle className="w-5 h-5 text-[var(--danger)] shrink-0" />
                <span className="text-[15px] font-semibold text-[var(--ink)]">
                  {snap.crash_info.message}
                </span>
                {snap.crash_info.exit_code !== null && (
                  <span className="px-2 py-0.5 rounded-lg text-[12px] font-semibold bg-[var(--danger)]/15 text-[var(--danger)] border border-[var(--danger)]/40 tabular-nums">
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
                className="h-[40px] px-4 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--well)] text-[13px] font-semibold inline-flex items-center gap-2 cursor-pointer disabled:opacity-50"
              >
                <ShieldAlert className="w-4 h-4" />
                {snap.crash_info.port_conflict ? "Switch to Next Free Port" : "Restart with Safe Fallback"}
              </button>
            </div>

            <p className="profile-tip">{diagnose([snap.crash_info.message,...snap.crash_info.stderr_tail].join(" "))}</p>
            {snap.crash_info.stderr_tail.length > 0 && (
              <pre className="rounded-lg bg-[var(--well)] border border-[var(--line)] p-4 text-[13px] leading-[1.55] text-[var(--danger)] overflow-x-auto max-h-48 select-text">
                {snap.crash_info.stderr_tail.join("\n")}
              </pre>
            )}
          </section>
        )}

        {(activeTab === "logs" || activeTab === "config") && (
          <details className="disclosure diagnostics">
            <summary>Diagnostics</summary>
            <Diagnostics error={handleError} />
          </details>
        )}
        <Preferences server={snap} visible={activeTab==="config"} model={snap.models.find(m=>m.id===snap.active_model_id)} error={handleError}/>
        {/* Active Tab View */}
        {activeTab === "console" && (
          <div className="launch-view">
            <section className="launch-panel">
              <div className="launch-row">
                <div className="model-name">
                  <div className="eyebrow"><Layers size={15}/> {activeModel ? "Active model" : "Model"}</div>
                  <div className="model-heading">
                    <h2>
                      {snap.active_model_name || "Choose a model"}
                    </h2>
                    <span className="text-[13px] text-[var(--secondary)]">
                      {activeModel
                        ? `${
                            activeModel.expected_shards > 1
                              ? `${activeModel.shard_count}/${activeModel.expected_shards} shards`
                              : "Single GGUF"
                          } · ${formatGiB(activeModel.total_bytes)}`
                        : snap.active_model_id}
                    </span>

                    {snap.lan_mode && (
                      <span className="text-[12px] font-semibold text-[var(--accent)] border border-[var(--accent)]/50 bg-[var(--accent)]/10 px-2 py-0.5 rounded-lg">
                        LAN
                      </span>
                    )}
                  </div>
                </div>

                <div className="launch-actions">
                  {snap.status === "loading" ? (
                    <button
                      type="button"
                      onClick={() =>
                        runAction("cancel", () => invoke("cancel_load"))
                      }
                      disabled={busyAction !== null}
                      className="action primary"
                    >
                      <Square className="w-4 h-4" />
                      Cancel Load
                    </button>
                  ) : snap.status === "ready" || snap.status === "generating" ? (
                      <button
                        type="button"
                        onClick={() =>
                          runAction("unload", () => invoke("unload_server"))
                        }
                        disabled={busyAction !== null || snap.rocm_updating}
                        className="action primary"
                      >
                        <Square size={15} /> Stop server
                      </button>
                  ) : (
                      <button
                        type="button"
                        onClick={() =>
                          runAction("wake", () => invoke("wake_or_load"))
                        }
                        disabled={busyAction !== null || snap.rocm_updating}
                        className="action primary"
                      >
                        <Play className="w-4 h-4" />
                        Launch
                      </button>
                  )}

                  <button
                    type="button"
                    onClick={() =>
                      runAction("restart", () => invoke("restart_server"))
                    }
                    disabled={busyAction !== null || snap.rocm_updating}
                    title="Restart server (Ctrl+R)"
                    aria-label="Restart server"
                    className="action"
                  >
                    <RotateCcw className="w-4 h-4 text-[var(--secondary)]" />

                  </button>
                </div>
              </div>

              <div className="preset-row">
                <div className="preset-options" role="group" aria-label="Preset">
                  <span className="eyebrow">Preset</span>
                  <div className="segments">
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
                        aria-pressed={isSelected}
                        >
                          {formatPresetLabel(preset)}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="launch-actions">
                  <button className="link-action pc-entry" disabled={!snap.active_model_id||!!busyAction||snap.rocm_updating}
                    onClick={()=>{setProfileTab("Folders & shell");setEditingModelId(snap.active_model_id)}}><ShieldCheck size={16}/>Folders &amp; shell</button>
                  <button className="link-action" disabled={!snap.active_model_id||!!busyAction}
                    onClick={()=>{setProfileTab("Optimize");setEditingModelId(snap.active_model_id)}}>Optimize</button>
                  <button type="button" className="link-action"
                    disabled={!snap.active_model_id || !!busyAction || snap.rocm_updating}
                    onClick={()=>{setProfileTab("Launch options"); setEditingModelId(snap.active_model_id)}}>
                    Launch options
                  </button>
                  <button type="button" className="link-action"
                    title="Select a GGUF on this PC and use it in place. A running server will restart."
                    disabled={!canOpenGguf} onClick={() => openGguf()}>
                    <FolderOpen size={16}/> Open GGUF
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setStorageRefreshSignal((n) => n + 1);
                      setActiveTab("models");
                    }}
                    className="link-action"
                  >
                    Change model
                    <ArrowRight className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            </section>


            {snap.updates?.launcher?.update_available &&
              snap.updates.launcher.latest_version &&
              dismissedUpdateVer !== snap.updates.launcher.latest_version && (
                <div className="update-strip" role="status">
                  <div className="flex flex-wrap items-center gap-2 text-[var(--body)]">
                    <strong>v{snap.updates.launcher.latest_version} available</strong>
                    <span>Installed v{snap.updates.launcher.current_version}</span>
                    {snap.updates.launcher.asset_sha256 && (
                      <span
                        className="text-[11px] text-[var(--secondary)]"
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
                        className="h-[28px] px-3 rounded-md bg-[var(--canvas)] border border-[var(--edge)] hover:border-[var(--accent)] text-[var(--ink)] text-[12px] font-medium inline-flex items-center gap-1.5"
                      >
                        <ExternalLink className="w-3.5 h-3.5 text-[var(--accent)]" />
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
                      className="w-7 h-7 rounded-md hover:bg-[var(--panel)] text-[var(--secondary)] hover:text-[var(--ink)] inline-flex items-center justify-center cursor-pointer"
                    >
                      <X className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              )}

            {/* Predicted memory remains visible before launch. */}
            {snap.pending_settings && <div className="tools studio"><strong>{snap.restart_queued?"Restart queued":"Saved changes pending"}</strong>
              <p>Wait for 8 seconds of idle metrics before restarting. A new request could still arrive during restart.</p>
              <button disabled={!!busyAction||snap.benchmark_running} onClick={()=>runAction("queue",()=>invoke("queue_restart",{enable:!snap.restart_queued}))}>{snap.restart_queued?"Cancel queued restart":"Restart when idle"}</button></div>}
            {snap.recovered && (
              <div className="recovery-notice" role="status">
                <div>
                  <strong>Running with last working settings</strong>
                  <p>The saved settings failed to load. Review the working copy before saving it for future launches.</p>
                </div>
                <button className="action" disabled={!!busyAction || snap.rocm_updating}
                  onClick={()=>{setProfileTab("Recovery"); setEditingModelId(snap.active_model_id)}}>
                  Review settings
                </button>
              </div>
            )}
            {vramEstimate && !snap.recovered && (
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
                <div className="rounded-lg bg-[var(--danger)]/10 border border-[var(--danger)]/40 px-4 py-3 flex flex-wrap items-center justify-between gap-3">
                  <div className="flex items-center gap-2 text-[13px] text-[var(--danger)]">
                    <AlertTriangle className="w-4 h-4 shrink-0 text-[var(--danger)]" />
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
                        className="h-[32px] px-3 rounded-md bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--well)] text-[12px] font-semibold cursor-pointer disabled:opacity-50"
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
                      className="h-[32px] px-3 rounded-md bg-[var(--canvas)] border border-[var(--edge)] hover:border-[var(--muted)] text-[var(--ink)] text-[12px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      Launch Anyway
                    </button>
                  </div>
                </div>
              )}

            {isServerActive && telemetry?.context_limit != null && telemetry.context_used != null && (
              <div className="context-meter" title="Server slot occupancy, including cached tokens. The chat may compact earlier.">
                <span>{telemetry.active_slots ? "Active context" : "Cached context"}</span>
                <progress aria-label="Context tokens" max={telemetry.context_limit} value={telemetry.context_used}/>
                <span className="tabular-nums">{telemetry.context_used.toLocaleString()} / {telemetry.context_limit.toLocaleString()} tokens</span>
                {telemetry.context_used >= telemetry.context_limit * 0.8 && <span className="context-warning">Near limit</span>}
              </div>
            )}
            {telemetry?.free_ram_mib!=null&&<div className="profile-tip">Available system RAM · {(telemetry.free_ram_mib/1024).toFixed(1)} GiB</div>}
            <VramMeter vram={telemetry?.vram} isActive={isServerActive} />
            <details className="disclosure">
              <summary><Activity size={17}/> Performance &amp; benchmarks</summary>
              <div className="performance">
              <section className="lg:col-span-5 bg-[var(--well)] border border-[var(--line)] rounded-lg p-5 flex flex-col gap-5">
                <h2 className="text-[12px] font-bold text-[var(--secondary)]">
                  Live telemetry
                </h2>

                <div className="grid grid-cols-2 gap-4">
                  <div>
                    <div className="text-[12px] font-bold text-[var(--muted)]">
                      Generation
                    </div>
                    <div className="font-bold tabular-nums mt-1 leading-none">
                      <span className="text-[30px] text-[var(--ink)]">
                        {telemetry?.predicted_tps != null
                          ? telemetry.predicted_tps.toFixed(1)
                          : "0.0"}
                      </span>
                      <span className="text-[13px] font-normal text-[var(--secondary)] ml-1.5">
                        tok/s
                      </span>
                    </div>
                  </div>

                  <div>
                    <div className="text-[12px] font-bold text-[var(--muted)]">
                      KV cache
                    </div>
                    <div className="font-bold tabular-nums mt-1 leading-none">
                      <span className="text-[30px] text-[var(--ink)]">
                        {kvPct != null ? kvPct.toFixed(1) : "0.0"}
                      </span>
                      <span className="text-[13px] font-normal text-[var(--secondary)] ml-1">
                        %
                      </span>
                    </div>
                    <div className="mt-2.5 h-2 rounded-lg bg-[var(--panel)] border border-[var(--line)] overflow-hidden">
                      <div
                        className="h-full bg-[var(--good)] transition-all duration-300"
                        style={{ width: `${kvPct ?? 0}%` }}
                      />
                    </div>
                  </div>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 text-[13px] text-[var(--secondary)] pt-3 border-t border-[var(--line)] tabular-nums">
                  <span>
                    SLOTS:{" "}
                    <strong className="text-[var(--ink)]">
                      {telemetry
                        ? `${telemetry.active_slots}/${telemetry.total_slots}`
                        : "—"}
                    </strong>
                  </span>
                  <span>
                    MTP acceptance:{" "}
                    <strong className="text-[var(--ink)]">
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
              <section className="lg:col-span-7 bg-[var(--panel)] border border-[var(--line)] rounded-lg p-5 flex flex-col gap-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <h2 className="text-[12px] font-bold text-[var(--secondary)]">
                      Benchmark history
                    </h2>
                    <p className="text-[13px] text-[var(--secondary)] mt-0.5">
                      {snap.last_benchmark
                        ? `Last run: ${snap.last_benchmark.predicted_per_second.toFixed(
                            1
                          )} tok/s gen · ${snap.last_benchmark.prompt_per_second.toFixed(
                            0
                          )} tok/s prefill`
                        : "Baseline ~117 tok/s — start server to run an uncached speed test"}
                    </p>
                  </div>

                  <Race snap={snap}/>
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
                    className="h-[40px] px-4 rounded-lg bg-[var(--canvas)] border border-[var(--edge)] hover:border-[var(--accent)] text-[13px] font-semibold text-[var(--ink)] inline-flex items-center gap-2 cursor-pointer disabled:opacity-45 active:translate-y-[1px]"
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
            </details>
            <div className="endpoint">
              <span>Local API</span>
              <button onClick={() => copyApi(snap.port).catch(e => handleError(String(e)))} title="Copy local API URL">
                http://127.0.0.1:{snap.port}/v1 <Copy size={14} />
              </button>
              {snap.lan_mode && snap.lan_api_key && <span>LAN bearer key required</span>}
            </div>
          </div>
        )}

        {activeTab === "models" && (
          <StorageTab
            models={snap.models}
            activeModelId={snap.active_model_id}
            onOpenGguf={canOpenGguf ? openGguf : undefined}
            busy={busyAction !== null || snap.rocm_updating}
            onSelectModel={(modelId) =>
              runAction(`model-${modelId}`, () =>
                invoke("switch_model", { modelId })
              )
            }
            onEditModel={(modelId,tab="Preset") => {setProfileTab(tab);setEditingModelId(modelId)}}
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
          <div className="settings-stack">
            {/* Startup & Behavior */}
            <section className="bg-[var(--panel)] border border-[var(--line)] rounded-lg p-6 flex flex-col gap-4">
              <h2 className="text-[12px] font-bold text-[var(--secondary)]">
                Startup & behavior
              </h2>

              {/* Startup Mode 3-Way Segmented Rocker Switch (NO <select>) */}
              <div className="flex flex-wrap items-center justify-between gap-4 py-2 border-b border-[var(--line)]">
                <div className="min-w-0">
                  <div className="text-[15px] font-medium text-[var(--ink)]">
                    Startup Mode
                  </div>
                  <div className="text-[13px] text-[var(--secondary)] mt-0.5">
                    What happens when you open AIAI Launcher manually.
                  </div>
                </div>
                <div className="inline-flex bg-[var(--well)] p-1 border border-[var(--line)] rounded-lg">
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
                            ? "bg-[var(--accent)] text-[var(--well)]"
                            : "text-[var(--secondary)] hover:text-[var(--ink)]"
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
                description="Save and reuse prompt KV slots on disk in the launcher’s cache folder."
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
            <section className="bg-[var(--panel)] border border-[var(--line)] rounded-lg p-6 flex flex-col gap-4">
              <h2 className="text-[12px] font-bold text-[var(--secondary)]">
                Network & LAN access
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
                <div className="bg-[var(--well)] border border-[var(--line)] rounded-lg px-4 py-3 flex flex-wrap items-center justify-between gap-3">
                  <span className="text-[13px] text-[var(--ink)] truncate select-text">
                    {revealKey ? snap.lan_api_key : maskedKey}
                  </span>
                  <div className="flex items-center gap-2 shrink-0">
                    <button
                      type="button"
                      onClick={() => setRevealKey((v) => !v)}
                      className="h-[38px] px-3.5 rounded-lg bg-[var(--panel)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer"
                    >
                      {revealKey ? (
                        <>
                          <EyeOff className="w-4 h-4 text-[var(--secondary)]" />
                          Hide
                        </>
                      ) : (
                        <>
                          <Eye className="w-4 h-4 text-[var(--secondary)]" />
                          Reveal
                        </>
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={handleCopyKey}
                      className="h-[38px] px-3.5 rounded-lg bg-[var(--panel)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer"
                    >
                      {copiedKey ? (
                        <>
                          <Check className="w-4 h-4 text-[var(--good)]" />
                          Copied
                        </>
                      ) : (
                        <>
                          <Copy className="w-4 h-4 text-[var(--secondary)]" />
                          Copy Key
                        </>
                      )}
                    </button>
                  </div>
                </div>
              )}
            </section>

            {/* Ergonomics & GPU Conflict Watchlist */}
            <section className="bg-[var(--panel)] border border-[var(--line)] rounded-lg p-6 flex flex-col gap-5">
              <h2 className="text-[12px] font-bold text-[var(--secondary)]">
                Shortcuts, idle timeout & GPU watchlist
              </h2>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                <label className="flex flex-col gap-1.5">
                  <span className="text-[13px] font-medium text-[var(--ink)]">
                    Global Hotkey
                  </span>
                  <span className="text-[13px] text-[var(--secondary)]">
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
                    className="h-[40px] mt-1 rounded-lg bg-[var(--well)] border border-[var(--line)] px-3.5 text-[13px] text-[var(--ink)] outline-none focus:border-[var(--accent)]"
                  />
                </label>

                <label className="flex flex-col gap-1.5">
                  <span className="text-[13px] font-medium text-[var(--ink)]">
                    Idle Auto-Unload (minutes)
                  </span>
                  <span className="text-[13px] text-[var(--secondary)]">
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
                    className="h-[40px] mt-1 rounded-lg bg-[var(--well)] border border-[var(--line)] px-3.5 text-[13px] text-[var(--ink)] outline-none focus:border-[var(--accent)]"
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
                    className="h-[38px] px-4 rounded-lg bg-[var(--canvas)] border border-[var(--line)] text-[13px] text-[var(--secondary)] hover:text-[var(--ink)] cursor-pointer"
                  >
                    Reset
                  </button>
                  <button
                    type="button"
                    onClick={handleSaveErgonomics}
                    disabled={busyAction !== null}
                    className="h-[38px] px-4 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--well)] text-[13px] font-semibold inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
                  >
                    <Save className="w-4 h-4" />
                    Save & Apply
                  </button>
                </div>
              )}

              <div className="pt-4 border-t border-[var(--line)]">
                <div className="flex flex-wrap items-center justify-between gap-2 mb-2">
                  <div>
                    <div className="text-[15px] font-medium text-[var(--ink)] flex items-center gap-2">
                      <Cpu className="w-4 h-4 text-[var(--warn)]" />
                      GPU Conflict Watchlist
                    </div>
                    <div className="text-[13px] text-[var(--secondary)]">
                      Automatically unloads the LLM when any listed game or GPU
                      app starts.
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={handleOpenAppPicker}
                    className="h-[38px] px-3.5 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] cursor-pointer"
                  >
                    {showAppPicker ? "Close Picker" : "Pick from Running Apps"}
                  </button>
                </div>

                <div className="flex flex-wrap gap-2 mt-3 mb-3">
                  {snap.gpu_conflict_watchlist.length > 0 ? (
                    snap.gpu_conflict_watchlist.map((proc) => (
                      <span
                        key={proc}
                        className="inline-flex items-center gap-2 px-3 py-1.5 rounded-lg text-[13px] bg-[var(--well)] border border-[var(--warn)]/40 text-[var(--warn)]"
                      >
                        {proc}
                        <button
                          type="button"
                          onClick={() => handleRemoveWatchlistItem(proc)}
                          className="text-[var(--secondary)] hover:text-[var(--ink)] cursor-pointer"
                          title={`Remove ${proc}`}
                        >
                          <X className="w-3.5 h-3.5" />
                        </button>
                      </span>
                    ))
                  ) : (
                    <span className="text-[13px] text-[var(--muted)]">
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
                    className="flex-1 h-[40px] rounded-lg bg-[var(--well)] border border-[var(--line)] px-3.5 text-[13px] text-[var(--ink)] placeholder:text-[var(--muted)] outline-none focus:border-[var(--accent)]"
                  />
                  <button
                    type="button"
                    onClick={() => handleAddWatchlistItem(watchlistInput)}
                    disabled={!watchlistInput.trim()}
                    className="h-[40px] px-4 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                  >
                    <Plus className="w-4 h-4" />
                    Add
                  </button>
                </div>

                {showAppPicker && (
                  <div className="mt-3 max-h-44 overflow-y-auto rounded-lg bg-[var(--well)] border border-[var(--line)] p-1.5 grid grid-cols-1 sm:grid-cols-2 gap-1">
                    {runningApps.length > 0 ? (
                      runningApps.map((appName) => (
                        <button
                          key={appName}
                          type="button"
                          onClick={() => handleAddWatchlistItem(appName)}
                          className="text-left px-3 py-2 rounded-lg text-[13px] text-[var(--ink)] hover:bg-[var(--accent)] hover:text-[var(--well)] cursor-pointer truncate"
                        >
                          {appName}
                        </button>
                      ))
                    ) : (
                      <span className="px-3 py-2 text-[13px] text-[var(--muted)]">
                        No user processes detected.
                      </span>
                    )}
                  </div>
                )}
              </div>
            </section>

            {/* Runtime & Model Updates */}
            <section className="bg-[var(--panel)] border border-[var(--line)] rounded-lg p-6">
              <div className="flex flex-wrap items-center justify-between gap-3 mb-4">
                <div>
                  <h2 className="text-[12px] font-bold text-[var(--secondary)]">
                Runtime & model updates
                  </h2>
                  {snap.updates?.checked_at && (
                    <span className="text-[13px] text-[var(--muted)]">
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
                  className="h-[38px] px-4 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-2 cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-4 h-4 text-[var(--secondary)] ${
                      snap.updates_checking ? "animate-spin" : ""
                    }`}
                  />
                  {snap.updates_checking ? "Checking..." : "Check Now"}
                </button>
              </div>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                {/* ROCm Runtime Status */}
                <div className="rounded-lg bg-[var(--well)] border border-[var(--line)] p-4 flex flex-col gap-3">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[13px] font-semibold text-[var(--ink)]">
                      llamacpp-rocm (gfx110X)
                    </span>
                    {snap.updates ? (
                      snap.updates.runtime.error ? (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-semibold bg-[var(--warn)]/15 text-[var(--warn)] border border-[var(--warn)]/40">
                          ERROR
                        </span>
                      ) : snap.updates.runtime.update_available ? (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-semibold bg-[var(--accent)]/15 text-[var(--accent)] border border-[var(--accent)]/40">
                          UPDATE
                        </span>
                      ) : (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-semibold bg-[var(--good)]/15 text-[var(--good)] border border-[var(--good)]/40">
                          UP TO DATE
                        </span>
                      )
                    ) : (
                      <span className="text-[12px] text-[var(--muted)]">
                        NOT CHECKED
                      </span>
                    )}
                  </div>

                  <div className="text-[13px] text-[var(--secondary)]">
                    {snap.updates ? (
                      snap.updates.runtime.error ? (
                        <span className="text-[var(--warn)]">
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
                    <div className="pt-2 border-t border-[var(--line)]">
                      <div className="flex items-center justify-between text-[13px] text-[var(--ink)] mb-1.5">
                        <span className="truncate">{rocmProgress.message}</span>
                        {rocmProgress.percent != null && (
                          <span className="ml-2">{rocmProgress.percent}%</span>
                        )}
                      </div>
                      <div className="h-2.5 rounded-lg bg-[var(--panel)] border border-[var(--line)] overflow-hidden">
                        <div
                          className="h-full bg-[var(--accent)] transition-all duration-300"
                          style={{ width: `${rocmProgress.percent ?? 100}%` }}
                        />
                      </div>
                    </div>
                  )}

                  {snap.updates?.runtime.current_version&&!snap.rocm_updating&&<details className="studio tools">
                    <summary>Install an earlier ROCm build</summary>
                    <p>Unload first. Choose an older stable gfx110X build from the latest 50 releases. Older builds can lack fixes.</p>
                    <input aria-label="Older build" placeholder="b1420" value={older} onChange={e=>{askOlder("");setOlder(e.target.value)}}/>
                    {confirmOlder?<><button disabled={!!busyAction||isServerActive} onClick={()=>{
                      askOlder("");runAction("rocm-update",()=>invoke("update_rocm_runtime",{older:confirmOlder}))
                    }}>Replace {snap.updates.runtime.current_version} with {confirmOlder}</button>
                    <button onClick={()=>askOlder("")}>Cancel</button></>:<button disabled={!!busyAction||isServerActive||!/^b\d{3,6}$/.test(older)} onClick={()=>askOlder(older)}>Review downgrade</button>}
                  </details>}

                  {!snap.rocm_updating &&
                    snap.updates?.runtime.update_available &&
                    snap.updates.runtime.asset_url && (
                      <div className="pt-2 border-t border-[var(--line)]">
                        {!confirmRocmUpdate ? (
                          <button
                            type="button"
                            onClick={() => setConfirmRocmUpdate(true)}
                            className="h-[38px] px-4 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--well)] text-[13px] font-semibold inline-flex items-center gap-2 cursor-pointer"
                          >
                            <Download className="w-4 h-4" />
                            Update ROCm ({snap.updates.runtime.latest_version})
                          </button>
                        ) : (
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="text-[13px] text-[var(--warn)] w-full">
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
                              className="h-[38px] px-4 rounded-lg bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--well)] text-[13px] font-semibold cursor-pointer"
                            >
                              Confirm Update
                            </button>
                            <button
                              type="button"
                              onClick={() => setConfirmRocmUpdate(false)}
                              className="h-[38px] px-3.5 rounded-lg bg-[var(--panel)] border border-[var(--line)] text-[13px] text-[var(--secondary)] hover:text-[var(--ink)] cursor-pointer"
                            >
                              Cancel
                            </button>
                          </div>
                        )}
                      </div>
                    )}
                </div>

                {/* HF Model SHA-256 Status */}
                <div className="rounded-lg bg-[var(--well)] border border-[var(--line)] p-4 flex flex-col gap-3">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[13px] font-semibold text-[var(--ink)]">
                      Hugging Face GGUF (SHA-256)
                    </span>
                    {snap.updates?.model ? (
                      snap.updates.model.error ? (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-semibold bg-[var(--warn)]/15 text-[var(--warn)] border border-[var(--warn)]/40">
                          ERROR
                        </span>
                      ) : snap.updates.model.update_available ? (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-semibold bg-[var(--accent)]/15 text-[var(--accent)] border border-[var(--accent)]/40">
                          UPDATE
                        </span>
                      ) : (
                        <span className="px-2 py-0.5 rounded-lg text-[12px] font-semibold bg-[var(--good)]/15 text-[var(--good)] border border-[var(--good)]/40">
                          VERIFIED
                        </span>
                      )
                    ) : (
                      <span className="text-[12px] text-[var(--muted)]">
                        {activeModel?.hf_repo ? "PENDING" : "NO REPO"}
                      </span>
                    )}
                  </div>
                  <div className="text-[13px] text-[var(--secondary)] break-words">
                    {snap.updates?.model
                      ? snap.updates.model.reason
                      : activeModel?.hf_repo ||
                        "Set hf_repo in the model profile to track updates."}
                  </div>
                </div>
              </div>
            </section>

            {/* System & Diagnostics Shortcuts */}
            <section className="bg-[var(--panel)] border border-[var(--line)] rounded-lg px-6 py-4 flex flex-wrap items-center justify-between gap-3">
              <div className="flex flex-wrap items-center gap-2.5">
                <button
                  type="button"
                  onClick={() =>
                    runAction("edit-config", () => invoke("edit_config_file"))
                  }
                  className="h-[38px] px-4 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-2 cursor-pointer"
                >
                  <FileCode2 className="w-4 h-4 text-[var(--secondary)]" />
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
                  className="h-[38px] px-4 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-2 cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw className="w-4 h-4 text-[var(--secondary)]" />
                  Reload Config
                </button>
                <button
                  type="button"
                  onClick={() =>
                    runAction("open-logs", () => invoke("open_logs_folder"))
                  }
                  className="h-[38px] px-4 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-2 cursor-pointer"
                >
                  <FolderOpen className="w-4 h-4 text-[var(--secondary)]" />
                  Open Logs Folder
                </button>
                <button
                  type="button"
                  onClick={handleCopyDebugSummary}
                  className="h-[38px] px-4 rounded-lg bg-[var(--canvas)] border border-[var(--line)] hover:border-[var(--edge)] text-[13px] font-medium text-[var(--ink)] inline-flex items-center gap-2 cursor-pointer"
                >
                  {copiedDebug ? (
                    <>
                      <Check className="w-4 h-4 text-[var(--good)]" />
                      Copied Debug Summary
                    </>
                  ) : (
                    <>
                      <Bug className="w-4 h-4 text-[var(--secondary)]" />
                      Copy Debug Summary
                    </>
                  )}
                </button>
              </div>
              <span className="text-[12px] text-[var(--muted)]">
                Closing window destroys WebView2 (0 MB idle RAM)
              </span>
            </section>
          </div>
        )}
      </main>
      {!editingModelId && <CommandPalette snap={snap} tabs={TABS.map(t => t.id)} jump={id => setActiveTab(id as TabId)} error={handleError} />}

      {editingModelId && (
        <ModelProfileModal
          initialTab={profileTab} lan={snap.lan_mode}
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
        last ? "" : "border-b border-[var(--line)]"
      }`}
    >
      <div className="min-w-0">
        <div className="text-[15px] font-medium text-[var(--ink)]">{label}</div>
        <div className="text-[13px] text-[var(--secondary)] mt-0.5">{description}</div>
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
            : "bg-[var(--well)] border-[var(--edge)]"
        }`}
      >
        <span
          className={`block h-5 w-5 rounded-lg transition-transform ${
            checked
              ? "translate-x-[22px] bg-[var(--well)]"
              : "translate-x-[2px] bg-[#646B7A]"
          }`}
        />
      </button>
    </div>
  );
}

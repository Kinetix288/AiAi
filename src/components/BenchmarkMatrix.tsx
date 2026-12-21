import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ServerSnapshot } from "../types";

type Sort = "timestamp" | "gen_tps" | "prefill_tps";
export function BenchmarkMatrix({ snap, error }: { snap: ServerSnapshot; error: (msg: string) => void }) {
  const [model, setModel] = useState("");
  const [preset, setPreset] = useState("");
  const [sort, setSort] = useState<Sort>("timestamp");
  const [desc, setDesc] = useState(true);
  const [path, setPath] = useState("");
  const history = snap.benchmark_history;
  const rows = history.map((h, i) => ({h, i}))
    .filter(({h}) => (!model || model === h.model_id) && (!preset || preset === h.preset))
    .sort(({h:a}, {h:b}) => (desc ? -1 : 1) * (sort === "timestamp"
      ? a.timestamp.localeCompare(b.timestamp) : a[sort] - b[sort]));
  function heading(key: Sort, label: string) {
    return <button className="whitespace-normal hover:text-[var(--accent)]" onClick={() => {
      setDesc(key === sort ? !desc : true);
      setSort(key);
    }}>{label}{sort === key && (desc ? " ↓" : " ↑")}</button>;
  }
  function filter(key: "model_id" | "preset", value: string, set: (s: string) => void) {
    const values = Array.from(new Set(history.map(h => h[key])));
    return <div className="tools row text-xs">
      <strong>{key === "model_id" ? "Model" : "Preset"}</strong>
      {["", ...values].map(v => <button key={v} className="max-w-full truncate !rounded-full"
        aria-pressed={v === value} onClick={() => set(v)}>{v || "All"}</button>)}
    </div>;
  }
  return <>
    <div className="max-h-40 overflow-auto">
      {filter("model_id", model, setModel)}
      {filter("preset", preset, setPreset)}
      <div className="tools row">
        <button disabled={!rows.length} onClick={() => invoke<string>("export_benchmarks", {model, preset})
          .then(setPath).catch(e => error(String(e)))}>Export CSV · {rows.length}</button>
        <small className="break-all">{path}</small>
      </div>
    </div>
                <div className="flex-1 bg-[var(--well)] border border-[var(--line)] rounded-lg overflow-x-auto overflow-y-auto max-h-[250px]">
                  {rows.length === 0 ? (
                    <div className="p-6 text-[13px] text-[var(--muted)]">
                      No matching runs. Adjust the filters or run a benchmark.
                    </div>
                  ) : (
                    <table className="w-full text-[13px] benchmark-table">
                      <thead className="text-[var(--secondary)] bg-[var(--canvas)] border-b border-[var(--line)] sticky top-0">
                        <tr>
                          <th className="text-left px-3 py-2 font-semibold uppercase text-[11px] tracking-[0.06em]">
                            {heading("timestamp", "Date")}
                          </th>
                          <th className="text-left px-3 py-2 font-semibold uppercase text-[11px] tracking-[0.06em]">
                            Build
                          </th>
                          <th className="text-left px-3 py-2 font-semibold uppercase text-[11px] tracking-[0.06em]">
                            Model / Preset
                          </th>
                          <th className="text-right px-3 py-2 font-semibold uppercase text-[11px] tracking-[0.06em]">
                            {heading("prefill_tps", "Prefill tok/s")}
                          </th>
                          <th className="text-right px-3 py-2 font-semibold uppercase text-[11px] tracking-[0.06em]">
                            {heading("gen_tps", "Gen tok/s")}
                          </th>
                          <th className="text-right px-3 py-2 font-semibold uppercase text-[11px] tracking-[0.06em]">
                            MTP
                          </th>
                        </tr>
                      </thead>
                      <tbody>
                        {rows.map(({h, i}) => (
                          <tr
                            key={`${h.timestamp}-${i}`}
                            className="border-b border-[var(--line)] last:border-b-0 text-[var(--ink)] hover:bg-[var(--track)]"
                          >
                            <td className="px-3 py-2 text-[var(--secondary)] whitespace-normal">
                              {h.timestamp.slice(5, 16)}
                            </td>
                            <td className="px-3 py-2 whitespace-normal text-[var(--secondary)]">
                              {h.llama_build}
                            </td>
                            <td className="px-3 py-2 break-words">
                              {h.model_id} / {h.preset}
                            </td>
                            <td className="px-3 py-2 text-right whitespace-normal text-[var(--secondary)]">
                              {h.prefill_tps.toFixed(0)}
                            </td>
                            <td className="px-3 py-2 text-right whitespace-normal font-semibold">
                              {snap.best_runs.includes(i) && <span className="mr-2 rounded-full px-2 py-1 text-[10px] bg-[var(--accent-soft)] text-[var(--accent)]">BEST</span>}
                              <span>{h.gen_tps.toFixed(1)}</span>
                              {h.delta_gen_tps != null && (
                                <span
                                  className={`ml-2 px-1.5 py-0.5 rounded-lg text-[12px] font-semibold ${
                                    h.delta_gen_tps >= 0
                                      ? "bg-[var(--good)]/15 text-[var(--good)]"
                                      : "bg-[var(--danger)]/15 text-[var(--danger)]"
                                  }`}
                                >
                                  {h.delta_gen_tps >= 0 ? "+" : ""}
                                  {h.delta_gen_tps.toFixed(1)}
                                </span>
                              )}
                            </td>
                            <td className="px-3 py-2 text-right whitespace-normal text-[var(--secondary)]">
                              {h.mtp_acceptance_pct != null
                                ? `${h.mtp_acceptance_pct.toFixed(1)}%`
                                : "—"}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  )}
                </div>
  </>;
}

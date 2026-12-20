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
    return <button className="whitespace-nowrap hover:text-[var(--accent)]" onClick={() => {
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
                <div className="flex-1 bg-[#0B0C0E] border border-[#262930] rounded-lg overflow-x-auto overflow-y-auto max-h-[250px]">
                  {rows.length === 0 ? (
                    <div className="p-6 text-[14px] font-mono text-[#5C6370]">
                      No matching results. History is saved to
                      E:\AIAI\cache\benchmarks.json.
                    </div>
                  ) : (
                    <table className="w-full text-[13px] font-mono tabular-nums">
                      <thead className="text-[#9AA1AE] bg-[#121316] border-b border-[#262930] sticky top-0">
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
                            className="border-b border-[#1E2027] last:border-b-0 text-[#F2F4F8] hover:bg-[#16181D]"
                          >
                            <td className="px-3 py-2 text-[#9AA1AE] whitespace-nowrap">
                              {h.timestamp.slice(5, 16)}
                            </td>
                            <td className="px-3 py-2 whitespace-nowrap text-[#9AA1AE]">
                              {h.llama_build}
                            </td>
                            <td className="px-3 py-2 truncate max-w-[175px]">
                              {h.model_id} / {h.preset}
                            </td>
                            <td className="px-3 py-2 text-right whitespace-nowrap text-[#9AA1AE]">
                              {h.prefill_tps.toFixed(0)}
                            </td>
                            <td className="px-3 py-2 text-right whitespace-nowrap font-semibold">
                              {snap.best_runs.includes(i) && <span className="mr-2 rounded-full px-2 py-1 text-[10px] bg-[var(--accent-soft)] text-[var(--accent)]">BEST</span>}
                              <span>{h.gen_tps.toFixed(1)}</span>
                              {h.delta_gen_tps != null && (
                                <span
                                  className={`ml-2 px-1.5 py-0.5 rounded-lg text-[12px] font-semibold ${
                                    h.delta_gen_tps >= 0
                                      ? "bg-[#2ED573]/15 text-[#2ED573]"
                                      : "bg-[#FF3B30]/15 text-[#FF6B63]"
                                  }`}
                                >
                                  {h.delta_gen_tps >= 0 ? "+" : ""}
                                  {h.delta_gen_tps.toFixed(1)}
                                </span>
                              )}
                            </td>
                            <td className="px-3 py-2 text-right whitespace-nowrap text-[#9AA1AE]">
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

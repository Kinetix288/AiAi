import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Report = {
  rows: ["pass" | "warn" | "fail", string][];
  text: string;
  path: string | null;
};

const colors = { pass: "#30D158", warn: "#FFB020", fail: "#FF6B63" };

export function Diagnostics({ error }: { error: (msg: string) => void }) {
  const [report, setReport] = useState<Report>();
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  async function check(save: boolean) {
    setBusy(true);
    setCopied(false);
    try {
      setReport(await invoke<Report>("health_check", { save }));
    } catch (e) {
      error(String(e));
    } finally {
      setBusy(false);
    }
  }
  return <section className="tools bay shrink-0">
    <div className="row">
      <h2 className="mr-auto">Diagnostics</h2>
      <button disabled={busy} onClick={() => check(false)}>{busy ? "Checking…" : "Run Health Check"}</button>
      <button disabled={busy} onClick={() => check(true)}>Export Diagnostics Report</button>
      {report && <button disabled={busy} onClick={() => navigator.clipboard.writeText(report.text)
        .then(() => setCopied(true)).catch(e => error(String(e)))}>{copied ? "Copied" : "Copy to Clipboard"}</button>}
    </div>
    {report && <div aria-live="polite">
      <div className="grid md:grid-cols-2 gap-2 max-h-52 overflow-auto">
        {report.rows.map(([level, label], i) => <div key={i} className="break-all">
          <strong className="uppercase text-xs mr-2" style={{color: colors[level]}}>{level}</strong>{label}
        </div>)}
      </div>
      {report.path && <p className="mt-3 break-all">Saved to {report.path}</p>}
    </div>}
  </section>;
}

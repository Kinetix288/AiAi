import { useState } from "react"
import { invoke } from "@tauri-apps/api/core"

export type Source = {
  title: string
  url: string
  quote?: string
  context?: string
  quote_found: boolean
  published_date?: string | null
  date_source?: string | null
  checked_at?: string
  evidence_id?: string
  recalled?: boolean
  storage_warning?: string
}

export function Passage({ source, original }: { source: Source; original?: string }) {
  const [notice, setNotice] = useState("")
  async function copy() {
    try {
      await navigator.clipboard.writeText([
        source.title, source.url, "Publication date: " + (source.published_date || "unknown"),
        source.quote, source.evidence_id && "Evidence ID: " + source.evidence_id
      ].filter(Boolean).join("\n"))
      setNotice("Citation copied")
    } catch { setNotice("Clipboard unavailable. Select and copy the text above.") }
  }
  return <section className="citation-result">
    <strong>{source.quote_found ? "Exact passage found" : "No exact match"}</strong>
    <p>{source.title}</p>
    <p>{original && original !== source.url ? "Final URL after redirect" : "Source"}<br/>{source.url}</p>
    <p>Published {source.published_date || "— date unavailable"} {source.date_source && "(" + source.date_source + ")"}</p>
    {source.checked_at && <p>Saved {new Date(source.checked_at).toLocaleString()}</p>}
    {source.quote_found && source.quote && <>
      <blockquote>{source.quote}</blockquote>
      {source.context && <details><summary>Surrounding text</summary><p>{source.context}</p></details>}
      {source.evidence_id && <p>Evidence ID <code>{source.evidence_id}</code></p>}
      {source.recalled && <p>Saved and read back successfully.</p>}
      {source.storage_warning && <p role="alert">{source.storage_warning}</p>}
      <button type="button" onClick={copy}>Copy citation</button>
      <span role="status">{notice}</span>
    </>}
  </section>
}

export function CitationCheck() {
  const [url, setUrl] = useState("")
  const [quote, setQuote] = useState("")
  const [remember, setRemember] = useState(false)
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<Source>()
  const [error, setError] = useState("")
  const count = Array.from(quote.trim().replace(/\s+/gu, " ")).length
  function reset() { setError(""); setResult(undefined) }
  async function check() {
    reset()
    setBusy(true)
    try {
      setResult(await invoke<Source>("check_citation", { url: url.trim(), quote, remember }))
    } catch (e) { setError(String(e)) }
    finally { setBusy(false); setRemember(false) }
  }
  return <details className="editor search-settings citation">
    <summary>Check a citation</summary>
    <p>Check a quote against a public HTTPS article without starting a model. AiAi contacts the publisher directly. A match confirms the wording only.</p>
    <label>Article URL<input disabled={busy} type="url" maxLength={2048} placeholder="https://…" value={url}
      onChange={e=>{reset(); setUrl(e.target.value)}} /></label>
    <label>Original passage · {count} / 400
      <textarea disabled={busy} rows={3} maxLength={1000} value={quote} placeholder="Paste 12–400 characters in the original language"
        onChange={e=>{reset();setQuote(e.target.value)}}/>
    </label>
    <label className="remember"><input type="checkbox" checked={remember} disabled={busy}
      onChange={e=>{reset();setRemember(e.target.checked)}}/> Save this match and check recall</label>
    {remember && <p>Saved passages are available to chats with recall enabled. Only the latest 100 are kept.</p>}
    <button className="primary" type="button" disabled={busy || !url.trim() || count < 12 || count > 400} onClick={check}>
      {busy ? "Checking article…" : "Check passage"}
    </button>
    {error && <p role="alert">{error}</p>}
    {result && <div aria-live="polite"><Passage source={result} original={url.trim()}/></div>}
  </details>
}

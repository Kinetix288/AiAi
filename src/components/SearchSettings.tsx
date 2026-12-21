import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import type { ServerSnapshot } from "../types"

type Endpoint = { ip: string; port: number }

export function SearchSettings({ server }: { server: ServerSnapshot }) {
  const [ip, setIp] = useState("")
  const [port, setPort] = useState("")
  const [saved, setSaved] = useState<Endpoint | null>(null)
  const [busy, setBusy] = useState(true)
  const [note, setNote] = useState("")
  const [error, setError] = useState("")
  const [invalidFile, setInvalidFile] = useState(false)
  const [changed, setChanged] = useState(false)

  useEffect(() => {
    let active = true
    invoke<Endpoint | null>("get_searxng").then(value => {
      if (!active || !value) return
      setSaved(value)
      setIp(value.ip)
      setPort(String(value.port))
    }).catch(e => { if (active) { setInvalidFile(true); setError(String(e)) } })
      .finally(() => { if (active) setBusy(false) })
    return () => { active = false }
  }, [])

  async function run(action: "save" | "disable" | "restart" | "check") {
    setBusy(true)
    setNote("")
    setError("")
    try {
      if (action === "check") {
        await invoke("check_search_tool")
        setNote("The running server returned results. Search, article reading and quote checks are registered.")
      } else if (action === "restart") {
        await invoke("restart_server")
        setChanged(false)
        setNote(saved ? "When the server is ready, check the running tool." : "Search disabled.")
      } else {
        const endpoint = action === "save" ? { ip: ip.trim(), port: Number(port) } : null
        if (endpoint && (!/^(\d{1,3}\.){3}\d{1,3}$/.test(endpoint.ip) ||
          endpoint.ip.split(".").some(x => Number(x) > 255) ||
          !Number.isInteger(endpoint.port) || endpoint.port < 1 || endpoint.port > 65535)) {
          throw new Error("Enter an IPv4 address without http:// and a port from 1 to 65535.")
        }
        await invoke("set_searxng", { endpoint })
        setInvalidFile(false)
        setSaved(endpoint)
        setChanged(true)
        setNote((endpoint ? "SearXNG responded. Saved." : "Search disabled for future launches.") +
          " Changes take effect next time llama-server starts.")
      }
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }

  return <details className="editor search-settings">
    <summary>Web search · SearXNG {invalidFile ? "· Check settings" : saved ? "· Configured" : "· Off"}</summary>
    <p>Queries travel over HTTP to your SearXNG server and its search engines. Article reading and quote checks connect directly to public HTTPS sites, which can see your IP. Both tests search for “SearXNG”.</p>
    <div className="row">
      <label>Server IP<input placeholder="192.168.1.10" autoComplete="off" disabled={busy}
        value={ip} onChange={e => setIp(e.target.value)} /></label>
      <label>Port<input type="number" placeholder="8080" min={1} max={65535}
        disabled={busy} value={port} onChange={e => setPort(e.target.value)} /></label>
    </div>
    <div className="row">
      <button className="primary" disabled={busy || !ip || !port} onClick={() => run("save")}>Test &amp; Save</button>
      {(saved || invalidFile) && <button disabled={busy} onClick={() => run("disable")}>Disable</button>}
      {server.status === "ready" && (saved || changed) &&
        <button disabled={busy} onClick={() => run("restart")}>Restart llama-server</button>}
      {saved && !server.lan_mode && server.status === "ready" &&
        <button disabled={busy || changed} onClick={() => run("check")}>Check running tool</button>}
    </div>
    {saved && <p>Saved server {saved.ip}:{saved.port}. Restart after changes, then check the running tool.</p>}
    {server.lan_mode && <p>Switch llama-server to localhost to use managed search.</p>}
    {error && <p role="alert">{error}</p>}
    <p role="status">{busy ? "Working…" : note}</p>
  </details>
}

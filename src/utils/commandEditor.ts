import type { ModelProfileConfig } from "../types"

export type CommandDraft = { original: string[], text: string }

// Windows command-line quoting. Never evaluate shell syntax.
export function formatCommand(args: string[]) {
  return args.map(s => s && !/[\s"]/.test(s) ? s :
    '"' + s.replace(/(\\*)"/g, '$1$1\\"').replace(/\\+$/, '$&$&') + '"').join(" ")
}

export function splitCommand(text: string) {
  const tokens: string[] = []
  let i = 0
  while (i < text.length) {
    if (/\s/.test(text[i])) { i++; continue }
    let quoted = false, token = ""
    while (i < text.length && (quoted || !/\s/.test(text[i]))) {
      if (text[i] === "\\" || text[i] === '"') {
        const start = i
        while (text[i] === "\\") i++
        const n = i - start
        if (text[i] !== '"') { token += "\\".repeat(n); continue }
        token += "\\".repeat(Math.floor(n / 2))
        if (n % 2) token += '"'
        else quoted = !quoted
        i++
      } else token += text[i++]
    }
    if (quoted) throw Error("Close the double quote before saving.")
    tokens.push(token)
  }
  return tokens
}

const aliases = new Map(Object.entries({
  "--ctx-size":"-c", "--model":"-m", "--gpu-layers":"-ngl", "--n-gpu-layers":"-ngl",
  "--parallel":"-np", "--flash-attn":"-fa", "--cache-type-k":"-ctk", "--cache-type-v":"-ctv"
}))
const fixed = new Set(["-m","--host","--port","--alias","-a","-hft","--api-key","--agent","-ag","--hf-token","--token",
  "--access-token","--api-key-file","--slot-save-path","--lora","--mcp-servers-json","--mcp-servers-config"])
const memory = new Set(["-ctk","-ctv","-np","-kvo","-nkvo","--kv-offload","--no-kv-offload",
  "--cache-ram","-cram","--cache-disk","-cdisk","--cache-disk-max-size","--kv-unified-per-slot"])
const needsValue = new Set(["--tools","--tools-runtime","-c","-ctk","-ctv","-np","-ngl","--temp","--top-p","--top-k",
  "--min-p","--repeat-penalty","--mmproj","--threads","-t","--batch-size","-b"])

function groups(tokens: string[]) {
  const list: {key:string, args:string[]}[] = []
  for (const token of tokens) {
    if (/^--?[a-zA-Z]/.test(token)) {
      const flag = token.split("=",1)[0]
      list.push({key:aliases.get(flag) ?? flag, args:[token]})
    } else if (list.length) list[list.length-1].args.push(token)
    else throw Error("Expected a flag after the executable.")
  }
  return list
}

const same = (a: unknown,b: unknown) => JSON.stringify(a) === JSON.stringify(b)
const redacted = (s:string) => /<redacted>|\[redacted\]/i.test(s)
function byFlag(args: string[]) {
  const map = new Map<string,string[][]>()
  for (const {key,args:part} of groups(args.slice(1))) {
    const values = map.get(key) ?? []
    values.push(part)
    map.set(key,values)
  }
  return map
}

// Apply only changed flags to their original layer. Never copy a redacted
// command back into the stored profile or flatten unrelated presets.
export function editCommand(profile:ModelProfileConfig, preset:string, draft:CommandDraft) {
  const wanted = splitCommand(draft.text)
  if (wanted[0] !== draft.original[0]) throw Error("Keep the launcher’s server executable unchanged.")
  const before = byFlag(draft.original), after = byFlag(wanted)
  const next = structuredClone(profile)
  const selected = next.presets[preset]
  if (!selected) throw Error("Choose a preset first.")
  const layers = [groups(next.base_args),groups(selected.args),groups(next.extra_args)]
  for (const key of new Set([...before.keys(), ...after.keys()])) {
    const old = before.get(key) ?? [], parts = after.get(key) ?? []
    if (same(old,parts)) continue
    if (fixed.has(key.toLowerCase()) || [...old,...parts].flat().some(redacted))
      throw Error("Keep launcher-managed model, network, adapter and credential flags unchanged.")
    if (next.memory && memory.has(key)) throw Error("Change "+key+" in Preferences → Memory & context or restore model defaults.")
    for (const args of parts) {
      const value = args[0].includes("=") ? args[0].slice(args[0].indexOf("=")+1) : args[1]
      if (needsValue.has(key) && !value) throw Error("Supply a value for "+key+".")
      if (key === "-c") {
        if (!value || !/^\d+$/.test(value) || Number(value) < 1 || Number(value)>4294967295)
          throw Error("Context must be a positive whole number.")
        if (next.memory) {
          if (Number(value)<4096 || Number(value)>131072) throw Error("Choose a context between 4096 and 131072.")
          next.memory.context = Number(value)
        }
      }
    }
    if (key === "-c" && next.memory) {
      if (parts.length !== 1) throw Error("Keep one context size while Memory & context is enabled.")
      continue
    }
    const owners = layers.filter(layer=>layer.some(g=>g.key===key))
    if (owners.length>1 && !parts.length) throw Error("Remove "+key+" from its individual argument sections to clear inherited values.")
    const layer = owners.at(-1) ?? layers[1]
    const first = layer.findIndex(g=>g.key===key)
    for (let i=layer.length-1;i>=0;i--) if (layer[i].key===key) layer.splice(i,1)
    layer.splice(first<0 ? layer.length : first,0,...parts.map(args=>({key,args})))
  }
  ;[next.base_args,selected.args,next.extra_args] = layers.map(layer=>layer.flatMap(g=>g.args))
  return next
}

export function verifyCommand(text:string, generated:string[]) {
  const wanted = splitCommand(text)
  const normalize = (args:string[]) => groups(args.slice(1)).map(({key,args})=>{
    const i = args[0].indexOf("=")
    return JSON.stringify([key,...(i<0 ? [] : [args[0].slice(i+1)]),...args.slice(1)])
  }).sort()
  if (wanted[0] !== generated[0] || !same(normalize(wanted),normalize(generated)))
    throw Error("The generated command differs. Check duplicate flags, memory overrides and Flash Attention compatibility.")
}

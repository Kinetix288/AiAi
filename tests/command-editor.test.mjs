import { test } from "node:test"
import assert from "node:assert/strict"
import { editCommand, formatCommand, splitCommand, verifyCommand } from "../src/utils/commandEditor.ts"

const model = {
  base_args:["-ngl","99","--jinja"], extra_args:["--top-k","40"],
  presets:{active:{args:["--temp","0.7"]},other:{args:["--temp","1"]}}
}
const original = ["D:\\Local apps\\llama-server.exe","-m","D:\\My models\\Qwen.gguf","--host","127.0.0.1",
  "--api-key","<REDACTED>",...model.base_args,...model.presets.active.args,...model.extra_args]
const line = formatCommand(original)
const change = text => editCommand(model,"active",{original,text})

test("Windows paths, escaped quotes, empty and Unicode values survive a round trip",()=>{
  const tokens = [...original,"D:\\temp\\new file\\",'a\\"b','{"name":"České zprávy"}',"","--seed","-1"]
  assert.deepEqual(splitCommand(formatCommand(tokens)),tokens)
  assert.deepEqual(splitCommand('--path="D:\\my data\\file"'),["--path=D:\\my data\\file"])
  assert.throws(()=>splitCommand('"missing end'))
})

test("preserves layers, unrelated presets and redacted fields",()=>{
  const result = change(line.replace("-ngl 99","--gpu-layers=42").replace("--top-k 40","--top-k 22")
    .replace("--temp 0.7","--temp 0.25")+' --threads 6 --prompt "text with spaces"')
  assert.deepEqual(result.base_args,["--gpu-layers=42","--jinja"])
  assert.deepEqual(result.extra_args,["--top-k","22"])
  assert.deepEqual(result.presets.active.args,["--temp","0.25","--threads","6","--prompt","text with spaces"])
  assert.deepEqual(result.presets.other,model.presets.other)
  assert.equal(model.base_args[1],"99")
  assert(!JSON.stringify(result).includes("REDACTED"))
  assert.deepEqual(change(line.replace("--jinja","")).base_args,["-ngl","99"])
})

test("rejects managed changes, incomplete values and conflicting generated flags",()=>{
  for (const text of [line.replace("127.0.0.1","0.0.0.0"),line.replace("<REDACTED>","secret"),
    line.replace("llama-server.exe","other.exe"),line.replace("Qwen","Other"),line+" -c",line+" --token x"])
    assert.throws(()=>change(text))
  assert.throws(()=>verifyCommand(line+" --temp 2",original))
  verifyCommand(line.replace("-ngl 99","--gpu-layers=99"),original)
})

test("updates a memory-managed context without flattening preset arguments",()=>{
  const profile = {...model,memory:{context:32768}}
  const edit = text=>editCommand(profile,"active",{original:[...original,"-c","32768"],text})
  const next = edit(line+" --ctx-size=65536")
  assert.equal(next.memory.context,65536)
  assert.deepEqual(next.presets,model.presets)
  assert.throws(()=>edit(line+" -c 1024"))
  assert.throws(()=>edit(line+" -c 32768 -ctv q4_0"))
})

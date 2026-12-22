import { test } from "node:test"
import assert from "node:assert/strict"
import { tune, sampling, importSampling, diagnose } from "../src/utils/tuning.ts"
const p={base_args:["-ngl","99"],extra_args:[],presets:{main:{args:["--ctx-size=2000","-fa","off","--temp","0.3","--no-kv-offload"]}}}
test("Plan only edits draft and normalizes aliases",()=>{
 const q=tune(p,"main",22,8192,false)
 assert.deepEqual(q.presets.main.args.slice(0,8),["--temp","0.3","-ngl","22","-fa","on","-c","8192"])
 assert.ok(!q.presets.main.args.includes("--no-kv-offload"))
 assert.equal(p.presets.main.args[0],"--ctx-size=2000")
 assert.throws(()=>tune({...p,extra_args:["-ngl=99"]},"main",1,4096,true))
})
test("Shared plan preserves retention choices",()=>{
 const memory={remember_sources:true,ram_mib:1024,disk_gib:3}
 const q=tune({...p,memory},"main",18,32768,true)
 assert.deepEqual(q.memory,{...memory,context:32768,ram_kv:true})
})
test("Transfer excludes access and invalid numeric arguments",()=>{
 assert.equal(sampling(["--tools","all","--api-key","secret"]),"{}")
 assert.deepEqual(importSampling(["--top-k=22"],'{"--top-k":5}'),["--top-k","5"])
 for(const json of ['{"--tools":1}','{"--temp":"--tools"}','{"--top-k":1.5}','{"__proto__":1}'])assert.throws(()=>importSampling([],json))
 assert.match(diagnose("quantized V cache requires flash_attn to be enabled"),/F16/)
})

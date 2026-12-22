// Usage: node tests/runtime-smoke.mjs <launcher.exe> <llama-server.exe> [--shell-check] [--dialogs]
// Never uses an existing server, profile, model, notebook, or search endpoint.
import assert from "node:assert/strict"
import { spawn } from "node:child_process"
import { createHash, randomBytes } from "node:crypto"
import { once } from "node:events"
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs"
import { createServer } from "node:net"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { setTimeout as wait } from "node:timers/promises"
import { writeFixture } from "./fixture-gguf.mjs"

const [launcher,llama]=process.argv.slice(2,4).map(p=>realpathSync(p))
assert(launcher&&llama,"Provide both executable paths")
const dialogs=process.argv.includes("--dialogs")
const root=mkdtempSync(join(tmpdir(),"AiAi integration "))
const shared=join(root,dialogs?"Shared test - YES to listing":"Shared test")
const model=join(root,"fixture.gguf")
const nonce=()=>randomBytes(20).toString("hex")
const id=nonce()
const note=nonce()
const env=Object.fromEntries(Object.entries(process.env).filter(([k])=>!/^(LLAMA_|AIAI_|HF_|HUGGING_FACE)/i.test(k)))
Object.assign(env,{TEMP:root,TMP:root,TMPDIR:root,LLAMA_CACHE:root,HIP_CACHE_PATH:root,AMD_COMGR_CACHE_DIR:root,HF_HOME:root})
async function run(shell){
  const sock=createServer()
  sock.listen(0,"127.0.0.1")
  await once(sock,"listening")
  const port=sock.address().port
  await new Promise(resolve=>sock.close(resolve))
  const key=nonce()
  const access={mode:"Coding",folders:[shared],notes:true}
  const cfg={mcpServers:{aiai:{command:launcher,args:["--aiai-bridge"],timeout_ms:dialogs?90000:10000,
    env:{AIAI_ROOT:root,AIAI_ACCESS:JSON.stringify(access),AIAI_MODEL:id}}}}
  const flags=shell?["--tools","exec_shell_command"]:["--mcp-servers-json",JSON.stringify(cfg)]
  const child=spawn(llama,["--host","127.0.0.1","--port",String(port),"--offline","--no-webui",
    "--model",model,"--alias","fixture","--device","none","-ngl","0","-c","1024","-np","1",
    "--threads","1","--metrics","--api-key",key,...flags],
    {cwd:root,env,windowsHide:true,stdio:["ignore","ignore","pipe"],timeout:dialogs?320000:45000})
  let log=""
  child.stderr.on("data",b=>{log=(log+b).slice(-4096)})
  const closed=once(child,"close")
  async function request(route,body,auth=true){
    const headers={"Content-Type":"application/json"}
    if(auth) headers.Authorization="Bearer "+key
    return fetch("http://127.0.0.1:"+port+route,{headers,method:body?"POST":"GET",
      body:body?JSON.stringify(body):undefined,redirect:"error",signal:AbortSignal.timeout(dialogs?95000:6000)})
  }
  async function json(route,body){
    const r=await request(route,body)
    const result=await r.json()
    assert(r.ok,route+" status "+r.status+" "+JSON.stringify(result).slice(0,240))
    return result
  }
  try{
    await once(child,"spawn")
    let ready=false
    for(let i=0;i<120&&child.exitCode===null;i++){
      const res=await request("/health").catch(()=>null)
      if(res?.ok){ready=true;break}
      await wait(100)
    }
    assert(ready,"Isolated server did not start")
    const data=await json("/tools")
    const tools=data.tools??data
    console.log("Registered",tools.map(t=>t.tool))
    const blocked=await request("/tools",{tool:"no_such_tool",params:{}},false)
    assert([401,403].includes(blocked.status),"Tool endpoint did not reject missing credentials")
    const call=(tool,params)=>json("/tools",{tool,params})
    if(shell){
      assert(tools.some(t=>t.type==="server"&&t.tool==="exec_shell_command"))
      assert(!tools.some(t=>t.type==="mcp"))
      const marker="AIAI_"+nonce()
      const reply=await call("exec_shell_command",{command:"echo "+marker,description:"Check local command output",timeout:5})
      assert.match(reply.plain_text_response,new RegExp(marker))
      console.log("PASS authenticated shell echo")
      return
    }
    assert(!tools.some(t=>t.type==="server"))
    for(const name of ["list_shared_folder","read_shared_text","find_notes"])
      assert(tools.some(t=>t.type==="mcp"&&t.tool==="aiai_"+name),name)
    const result=await call("aiai_find_notes",{query:"fixture"})
    assert(JSON.parse(result.plain_text_response).untrusted_excerpts.includes("fixture "+note))
    for(const [tool,params,reason] of [
      ["aiai_read_shared_text",{folder:1,path:"../outside.txt"},"relative path"],
      ["aiai_list_shared_folder",{folder:2,path:""},"Folder not shared"]
    ]){
      const res=await request("/tools",{tool,params})
      const text=await res.text()
      assert(text.includes(reason),text.slice(0,180))
      assert(!text.includes(note))
    }
    console.log("PASS bridge environment, notebook lookup, traversal and unshared folder rejection")
    if(dialogs){
      const secret=nonce()
      writeFileSync(join(shared,"CLICK-NO.txt"),secret)
      const params={folder:1,path:"CLICK-NO.txt"}
      console.log("Decline the first read of",join(shared,"CLICK-NO.txt"))
      const denied=await (await request("/tools",{tool:"aiai_read_shared_text",params})).text()
      assert(!denied.includes(secret),"First read returned the file. Choose No at the first prompt.")
      assert(denied.includes("Access declined"),"Unexpected denial response: "+denied.slice(0,240))
      console.log("Allow one listing of",shared)
      const list=await call("aiai_list_shared_folder",{folder:1,path:""})
      assert(JSON.parse(list.plain_text_response).untrusted_entries.some(e=>JSON.stringify(e).includes("CLICK-NO.txt")))
      params.path="CLICK-YES.txt"
      writeFileSync(join(shared,params.path),secret)
      console.log("Allow one read of",join(shared,params.path))
      const read=await call("aiai_read_shared_text",params)
      assert.equal(JSON.parse(read.plain_text_response).untrusted_text,secret)
      console.log("PASS denied read, approved listing and approved read")
    }
    const reply=await json("/v1/chat/completions",{model:"fixture",messages:[{role:"user",content:"test"}],
      stream:false,temperature:0,cache_prompt:false,max_tokens:16})
    assert.equal(reply.usage.completion_tokens,16)
    assert(reply.timings.predicted_per_second>0)
    const metrics=await (await request("/metrics")).text()
    assert.match(metrics,/llamacpp:requests_processing\s+0(?:\.0+)?\s/)
    assert.match(metrics,/llamacpp:tokens_predicted_total\s+[1-9]/)
    console.log("PASS GGUF load, generated 16 tokens, benchmark timings, idle metrics")
  }catch(e){
    console.error(log.replaceAll(key,"<redacted>"))
    throw e
  }finally{
    if(child.exitCode===null)child.kill()
    await closed
  }
}
try{
  mkdirSync(shared)
  writeFixture(model)
  writeFileSync(join(root,"outside.txt"),note)
  writeFileSync(join(root,"notebook-"+createHash("sha256").update(id).digest("hex")+".txt"),"fixture "+note)
  await run(false)
  if(process.argv.includes("--shell-check"))await run(true)
}finally{
  rmSync(root,{recursive:true,maxRetries:5,retryDelay:200})
}

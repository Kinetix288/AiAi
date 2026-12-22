// Run against an already built Windows executable with node tests/bridge-smoke.mjs path-to-exe.
import assert from "node:assert/strict"
import { createServer } from "node:http"
import { spawn } from "node:child_process"
import { once } from "node:events"
import { createHash } from "node:crypto"
import { mkdtempSync,writeFileSync,rmSync } from "node:fs"
import { tmpdir } from "node:os"
import { join,resolve } from "node:path"
const exe=resolve(process.argv[2])
const server=createServer(async(req,res)=>{
  let data=""
  for await (const chunk of req)data+=chunk
  const {method,params,id}=JSON.parse(data)
  if(method==="initialize")res.setHeader("Mcp-Session-Id","fixture")
  else assert.equal(req.headers["mcp-session-id"],"fixture")
  if(method==="notifications/initialized"){res.writeHead(202);res.end();return}
  const out=method==="initialize"?{protocolVersion:"2025-03-26"}:
    method==="tools/list"?{tools:["allowed","disabled"].map(name=>({name,inputSchema:{type:"object"}}))}:
    {content:[{type:"text",text:params.name}]}
  if(method==="tools/call")assert.equal(params.name,"allowed")
  const json=JSON.stringify({jsonrpc:"2.0",id,result:out})
  res.end(method==="tools/list"?"data: "+json+"\n\n":json)
})
server.listen(0,"127.0.0.1")
await once(server,"listening")
const root=mkdtempSync(join(tmpdir(),"aiai-bridge-"))
try{
  const path=join(root,"notebook-"+createHash("sha256").update("fixture").digest("hex")+".txt")
  writeFileSync(path,"My local fixture")
  const access={mode:"Agent",folders:[root],notes:true,url:"http://127.0.0.1:"+server.address().port+"/mcp",tools:["allowed"]}
  const proc=spawn(exe,["--aiai-bridge"],{windowsHide:true,cwd:root,timeout:25000,
    env:{...process.env,AIAI_ACCESS:JSON.stringify(access),AIAI_ROOT:root,AIAI_MODEL:"fixture"}})
  let output=""
  proc.stdout.on("data",b=>output+=b)
  const requests=[["initialize",{protocolVersion:"2025-03-26"}],["tools/list",{}],
    ["tools/call",{name:"read_shared_text",arguments:{folder:1,path:"../blocked.txt"}}],
    ["tools/call",{name:"list_shared_folder",arguments:{folder:2,path:""}}],
    ...["find_notes","remote_allowed","remote_disabled","windows_version"].map(name=>["tools/call",{name,arguments:{query:"fixture"}}])]
  proc.stdin.end(requests.map(([method,params],id)=>JSON.stringify({id,method,params,jsonrpc:"2.0"})+"\n").join(""))
  const [code]=await once(proc,"close")
  assert.equal(code,0)
  const results=output.trim().split(/\r?\n/).map(x=>JSON.parse(x).result)
  assert.equal(results[0].protocolVersion,"2025-03-26")
  assert.deepEqual(results[1].tools.map(t=>t.name),["find_notes","list_shared_folder","read_shared_text","remote_allowed"])
  assert.ok(results[2].isError&&results[3].isError)
  results.splice(2,2)
  assert.match(results[2].content[0].text,/My local fixture/)
  assert.equal(results[3].content[0].text,"allowed")
  assert.ok(results[4].isError&&results[5].isError)
  console.log("PASS handshake, session, JSON/SSE, retrieval, remote call and disabled tool rejection")
}finally{
  server.close()
  rmSync(root,{recursive:true})
}

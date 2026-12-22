import {test} from "node:test"
import assert from "node:assert/strict"
import fs from "node:fs"
import path from "node:path"
import os from "node:os"
import {pairedUpdate,experimentDirectory} from "../scripts/paired-build.mjs"

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(),"aiai-pair-"))
  const dev = path.join(root,"dev"), user = path.join(root,"user")
  const exe = dir => path.join(dir,"aiai-launcher.exe")
  const record = dir => path.join(dir,"AIAI-BUILD.json")
  for (const dir of [dev,user]) {
    fs.mkdirSync(dir)
    fs.writeFileSync(exe(dir),"MZold")
  }
  fs.writeFileSync(path.join(user,"config.toml"),"experiment")
  t.after(()=>{
    assert.equal(fs.readFileSync(path.join(user,"config.toml"),"utf8"),"experiment")
    for (const dir of [dev,user]) {
      for (const f of [exe(dir),record(dir)]) if (fs.existsSync(f)) fs.unlinkSync(f)
      if(dir===user) fs.unlinkSync(path.join(dir,"config.toml"))
      fs.rmdirSync(dir)
    }
    fs.rmdirSync(root)
  })
  let source = "one"
  const run = build=>pairedUpdate(dev,user,"0.2.0",()=>source,build)
  return {run,dev,user,exe,record,change:()=>{source="two"}}
}

test("single build produces independent identical copies and matching records",t=>{
  const {run,dev,user,exe,record,change} = fixture(t)
  let builds=0
  run(()=>{builds++;fs.writeFileSync(exe(dev),"MZnew")})
  assert.equal(builds,1)
  assert.equal(fs.readFileSync(exe(user),"utf8"),"MZnew")
  assert.equal(run(),fs.readFileSync(record(user),"utf8"))
  assert.equal(run(),fs.readFileSync(record(dev),"utf8"))
  change()
  assert.throws(()=>run(),/out of date/)
  fs.writeFileSync(exe(user),"MZchanged")
  assert.equal(fs.readFileSync(exe(dev),"utf8"),"MZnew")
  assert.throws(()=>run(),/out of date/)
})

test("build failure, bad output and source edits preserve the previous pair",t=>{
  const {run,dev,user,exe,change} = fixture(t)
  run(()=>{})
  for (const build of [
    ()=>{fs.writeFileSync(exe(dev),"MZpartial");throw Error("failed")},
    ()=>fs.writeFileSync(exe(dev),"invalid"),
    ()=>{fs.writeFileSync(exe(dev),"MZnew");change()}
  ]) {
    assert.throws(()=>run(build))
    for (const dir of [dev,user]) assert.equal(fs.readFileSync(exe(dir),"utf8"),"MZold")
  }
})

test("external metadata change during build rolls back both executables",t=>{
  const {run,dev,user,exe,record} = fixture(t)
  run(()=>{})
  const prior = fs.readFileSync(record(dev),"utf8")
  assert.throws(()=>run(()=>{
    fs.writeFileSync(exe(dev),"MZnew")
    fs.writeFileSync(record(user),"external")
  }),/changed externally/)
  for (const dir of [dev,user]) assert.equal(fs.readFileSync(exe(dir),"utf8"),"MZold")
  assert.equal(fs.readFileSync(record(dev),"utf8"),prior)
  assert.equal(fs.readFileSync(record(user),"utf8"),"external")
})

test("follow the move and refuse ambiguous or partial experiment folders",t=>{
  const {dev,user,exe,run} = fixture(t)
  run(()=>{})
  assert.throws(()=>experimentDirectory(dev,user),/exactly one/)
  fs.unlinkSync(exe(dev))
  assert.throws(()=>experimentDirectory(dev,user),/Incomplete/)
  const runtime = path.join(user,"llama-cpp-rocm")
  const server = path.join(runtime,"llama-server.exe")
  fs.mkdirSync(runtime)
  fs.writeFileSync(server,"demo")
  try {
    assert.equal(experimentDirectory(dev,user),user)
    assert.equal(experimentDirectory(user,dev),user)
  } finally {
    fs.unlinkSync(server)
    fs.rmdirSync(runtime)
  }
})

test("staging preserves both copies and install rejects stale or altered bytes",t=>{
  const {dev,user,exe,record,run}=fixture(t)
  run(()=>{})
  const pending=fs.mkdtempSync(path.join(os.tmpdir(),"aiai-candidate-"))
  try {
    let source="one"
    const pair = build => pairedUpdate(dev,user,"0.2.0",()=>source,build,pending)
    const stage = ()=>pair(()=>fs.writeFileSync(exe(dev),"MZcandidate"))
    stage()
    for(const dir of [dev,user]) assert.equal(fs.readFileSync(exe(dir),"utf8"),"MZold")
    source="new inputs"
    assert.throws(()=>pair(null),/stale/)
    source="one"
    fs.writeFileSync(exe(pending),"MZaltered")
    assert.throws(()=>pair(null),/modified/)
    stage()
    pair(null)
    for(const dir of [dev,user]) assert.equal(fs.readFileSync(exe(dir),"utf8"),"MZcandidate")
    assert.equal(run(),fs.readFileSync(record(pending),"utf8"))
  } finally {
    for(const f of [exe(pending),record(pending)]) if(fs.existsSync(f))fs.unlinkSync(f)
    fs.rmdirSync(pending)
  }
})

test("stale embedded Windows icon cannot ship",async()=>{
  const {verifyIcon}=await import("../scripts/paired-build.mjs")
  const ico=Buffer.alloc(26)
  ico.writeUInt16LE(1,2)
  ico.writeUInt16LE(1,4)
  ico.writeUInt32LE(4,14)
  ico.writeUInt32LE(22,18)
  ico.write("mark",22)
  verifyIcon(Buffer.from("MZmark"),ico)
  assert.throws(()=>verifyIcon(Buffer.from("MZold!"),ico),/stale/)
  assert.throws(()=>verifyIcon(Buffer.from("MZmark"),ico.subarray(0,25)))
})

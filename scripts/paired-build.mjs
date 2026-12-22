import { createHash, randomUUID } from "node:crypto"
import { spawnSync } from "node:child_process"
import * as fs from "node:fs"
import path from "node:path"
import { fileURLToPath } from "node:url"

const exe = "aiai-launcher.exe"
const record = "AIAI-BUILD.json"
const hash = data => createHash("sha256").update(data).digest("hex")
const digest = file => hash(fs.readFileSync(file))

// Never follow a redirected destination. The CLI has no arbitrary target option.
function checkPath(file, directory = false) {
  const stat = fs.lstatSync(file, { throwIfNoEntry:false })
  if (!stat && !directory) return
  if (!stat || (directory ? !stat.isDirectory() : !stat.isFile()) ||
      stat.isSymbolicLink() || path.relative(file, fs.realpathSync.native(file)) !== "") {
    throw Error("Missing or redirected pair path: " + file)
  }
}

function inputs(repo) {
  const sum = createHash("sha256")
  function add(name) {
    const file = path.join(repo,name)
    const stat = fs.lstatSync(file)
    if (stat.isSymbolicLink()) throw Error("Linked build input: " + name)
    if (stat.isDirectory()) {
      for (const child of fs.readdirSync(file).sort()) add(name + "/" + child)
    } else {
      sum.update(JSON.stringify([name,digest(file)]))
    }
  }
  for (const name of ["src","index.html","package.json","package-lock.json","tsconfig.json",
    "vite.config.ts","src-tauri/src","src-tauri/icons","src-tauri/capabilities","src-tauri/windows",
    "src-tauri/Cargo.toml","src-tauri/Cargo.lock","src-tauri/build.rs","src-tauri/tauri.conf.json"]) add(name)
  return sum.digest("hex")
}

// A cached Windows resource can outlive the source ICO. Check each image payload
// before staging or applying, even when the Rust build reports success.
export function verifyIcon(binary, icon) {
  const count = icon.readUInt16LE(4)
  if (!count || icon.readUInt32LE(0)!==65536 || icon.length<6+16*count)
    throw Error("Invalid launcher ICO header.")
  for (let i=0;i<count;i++) {
    const entry = 6+16*i
    const start = icon.readUInt32LE(entry+12)
    const length = icon.readUInt32LE(entry+8)
    if (!length || start+length>icon.length || !binary.includes(icon.subarray(start,start+length)))
      throw Error("Launcher has a stale or missing "+(icon[entry]||256)+"px Windows icon.")
  }
}

function describe(dev, version, source) {
  const file = path.join(dev,exe)
  return JSON.stringify({version, sourceSha256:source, executable:exe,
    bytes:fs.statSync(file).size, sha256:digest(file).toUpperCase()},null,2) + "\n"
}

export function pairedUpdate(dev, user, version, fingerprint, build, pending = null) {
  if (!path.relative(dev,user)) throw Error("Two distinct directories required.")
  const files = [path.join(dev,exe),path.join(user,exe),path.join(dev,record),path.join(user,record)]
  const [artifact,preview] = files
  for (const dir of [dev,user]) checkPath(dir,true)
  for (const file of files) checkPath(file)
  const source = fingerprint()
  function verify() {
    const info = describe(dev,version,source)
    if (digest(artifact)!==digest(preview) ||
        files.slice(2).some(file=>fs.readFileSync(file,"utf8")!==info))
      throw Error("Pair or build record out of date. Run npm.cmd run build:pair.")
    return info
  }
  if (!build && !pending) return verify()
  if (pending) checkPath(pending,true)
  // Keep the previous bytes in memory until both files and both records verify.
  // Never rename the Cargo output into the user's folder.
  const originals = files.map(file=>fs.existsSync(file) ? fs.readFileSync(file) : null)
  const changed = new Set([0])
  function replace(index, bytes) {
    const file = files[index]
    checkPath(file)
    if (fs.existsSync(file) && digest(file)===hash(bytes)) return
    const stage = file+"."+randomUUID()+".tmp"
    try {
      fs.writeFileSync(stage,bytes,{flag:"wx"})
      if (digest(stage)!==hash(bytes)) throw Error("Staging verification failed.")
      fs.renameSync(stage,file)
      changed.add(index)
    } finally {
      if (fs.existsSync(stage)) fs.unlinkSync(stage)
    }
  }
  try {
    if (build) {
      build()
    } else {
      for (const name of [exe,record]) checkPath(path.join(pending,name))
      if (fs.readFileSync(path.join(pending,record),"utf8")!==describe(pending,version,source))
        throw Error("Pending build is stale or modified. Stage it again.")
      const candidate = fs.readFileSync(path.join(pending,exe))
      if (hash(candidate).toUpperCase()!==JSON.parse(fs.readFileSync(path.join(pending,record),"utf8")).sha256)
        throw Error("Pending file changed during verification.")
      replace(0,candidate)
    }
    checkPath(artifact)
    if (fingerprint()!==source) throw Error("Build inputs changed during compilation. Retry.")
    const bytes = fs.readFileSync(artifact)
    if (bytes.length<2 || bytes.toString("ascii",0,2)!=="MZ") throw Error("Invalid Windows build.")
    const info = Buffer.from(describe(dev,version,source))
    if (build && pending) {
      if (!originals[0]) throw Error("Missing current development build.")
      for (const [file,content] of [[exe,bytes],[record,info]]) {
        const target = path.join(pending,file)
        checkPath(target)
        const tmp = target+"."+randomUUID()+".tmp"
        try {
          fs.writeFileSync(tmp,content,{flag:"wx"})
          fs.renameSync(tmp,target)
        } finally {
          if (fs.existsSync(tmp)) fs.unlinkSync(tmp)
        }
      }
      if (describe(pending,version,source)!==info.toString()) throw Error("Pending build failed verification.")
      replace(0,originals[0])
      return info.toString()
    }
    for (const i of [1,2,3]) {
      const current = fs.existsSync(files[i]) ? digest(files[i]) : null
      if (current!==(originals[i] ? hash(originals[i]) : null)) throw Error("Pair changed externally. Retry.")
      replace(i,i===1 ? bytes : info)
    }
    return verify()
  } catch (error) {
    const failures = []
    for (const i of [...changed].reverse()) {
      try {
        if (originals[i]) replace(i,originals[i])
        else if (fs.existsSync(files[i])) fs.unlinkSync(files[i])
      } catch { failures.push(files[i]) }
    }
    if (failures.length) throw Error("Rollback incomplete. Check " + failures.join(", "),{cause:error})
    throw error
  }
}

// During the one-time move never create a second user installation.
export function experimentDirectory(destination, previous) {
  const found = [destination,previous].filter(dir=>fs.existsSync(path.join(dir,exe)))
  if (found.length!==1) throw Error("Expected exactly one experiment launcher. Check the move before updating.")
  const dir = found[0]
  checkPath(dir,true)
  for (const name of [record,"config.toml","llama-cpp-rocm/llama-server.exe"]) {
    if (!fs.existsSync(path.join(dir,name))) throw Error("Incomplete experiment folder: " + dir)
  }
  return dir
}

function main() {
  const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)),"..")
  const base = path.dirname(repo)
  if (process.platform!=="win32" || path.relative("E:/workspace/release020/repo",repo)!=="")
    throw Error("Run from the paired E: development checkout only.")
  const dev = path.join(repo,"src-tauri/target/release")
  const user = experimentDirectory("E:/AiAI launcher",path.join(base,"Search Preview"))
  for (const dir of [repo,base,dev,user]) checkPath(dir,true)
  const version = JSON.parse(fs.readFileSync(path.join(repo,"package.json"),"utf8")).version
  const mode = process.argv[2]
  if (!["build","check","stage","apply"].includes(mode)) throw Error("Choose build, check, stage or apply.")
  const pending = path.join(repo,"src-tauri/target/pending")
  if (mode==="stage" && !fs.existsSync(pending)) fs.mkdirSync(pending)
  const env = {...process.env, AIAI_ROOT:path.join(base,"unit"), CARGO_HOME:path.join(base,"cargo"),
    CARGO_TARGET_DIR:path.join(repo,"src-tauri/target"), npm_config_cache:path.join(base,"npm")}
  env.TEMP = env.TMP = env.TMPDIR = path.join(base,"tmp")
  function run(cmd,...args) {
    const r = spawnSync(cmd,args,{cwd:repo,env,stdio:"inherit",windowsHide:true})
    if (r.error || r.status!==0) throw r.error ?? Error(cmd+" failed")
  }
  function compile() {
    run(process.execPath,"node_modules/typescript/bin/tsc","--noEmit")
    run(process.execPath,"node_modules/vite/bin/vite.js","build")
    run("cargo","build","--locked","--release","--features","tauri/custom-protocol","--manifest-path","src-tauri/Cargo.toml")
  }
  const lock = path.join(base,".aiai-pair.lock")
  let fd
  try {
    fd = fs.openSync(lock,"wx")
    const ico=fs.readFileSync(path.join(repo,"src-tauri/icons/icon.ico"))
    const verifyWindowsIcon=dir=>verifyIcon(fs.readFileSync(path.join(dir,exe)),ico)
    if (mode==="apply") verifyWindowsIcon(pending)
    if (mode==="check") verifyWindowsIcon(dev)
    const info = pairedUpdate(dev,user,version,()=>inputs(repo),
      mode==="build" || mode==="stage" ? ()=>{compile();verifyWindowsIcon(dev)} : null,
      mode==="apply" || mode==="stage" ? pending : null)
    if (mode==="stage") {
      console.log("Verified staged update. Both installed copies remain unchanged.\n"+info)
      return
    }
    if (mode==="apply") {
      for (const name of [exe,record]) fs.unlinkSync(path.join(pending,name))
    }
    console.log("Verified developer and experiment copies\n"+info)
  } finally {
    if (fd!==undefined) { fs.closeSync(fd); fs.unlinkSync(lock) }
  }
}

if (process.argv[1] && path.resolve(process.argv[1])===fileURLToPath(import.meta.url)) {
  try { main() } catch (error) { console.error(error.message); process.exitCode = 1 }
}

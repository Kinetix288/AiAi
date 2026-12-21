import {test} from "node:test"
import assert from "node:assert/strict"
import {availableTools,current,defaultValue,parseHelp,restriction,selectedTools,updateOption} from "../src/utils/launchOptions.ts"

const lines = [
  ["-c,    --ctx-size N","size (default: 4096)"],
  ["-fa,   --flash-attn [on|off|auto]","attention (default: auto)"],
  ["--jinja, --no-jinja","template"],
  ["--threads N","CPU threads (default: -1)"],
  ["--tools TOOL1,TOOL2,...","available tools: read_file,"],
  ["","exec_shell_command, get_info"],
  ["","note: optional"],
  ["--api-key KEY","secret"],
  ["--host HOST","listen"],
  ["--agent, --no-agent","tools and proxy"]
]
const opts = parseHelp(lines.map(([k,d])=>k.padEnd(40)+d).join("\r\n"))
const profile={base_args:["--threads","-1","--jinja"],presets:{main:{args:[]},other:{args:[]}},extra_args:[]}
const tools=opts[4]
test("multiline help, aliases, defaults and managed options",()=>{
  assert.equal(opts.length,8)
  assert.deepEqual(availableTools(opts),["read_file","exec_shell_command","get_info"])
  assert.deepEqual(opts[1].choices,["on","off","auto"])
  assert.equal(defaultValue(opts[1]),"auto")
  assert.equal(current(profile,"main",opts[3]).value,"-1")
  for(const opt of opts.slice(5))assert(restriction(opt,profile))
})
test("shell opt-in affects only the selected preset and preserves other tools",()=>{
  assert(!current(profile,"main",tools))
  const next=updateOption(profile,"main",tools,"--tools","exec_shell_command")
  assert.deepEqual(next.presets.main.args,["--tools","exec_shell_command"])
  assert.deepEqual(next.presets.other.args,[])
  assert.deepEqual(profile.presets.main.args,[])
  next.presets.main.args=["--tools=read_file,exec_shell_command"]
  assert.deepEqual(selectedTools(current(next,"main",tools).value,availableTools(opts)),["read_file","exec_shell_command"])
  const reduced=updateOption(next,"main",tools,"--tools","read_file")
  assert.deepEqual(reduced.presets.main.args,["--tools","read_file"])
  assert.deepEqual(selectedTools("all",availableTools(opts)),availableTools(opts))
})
test("disabling the last tool cannot expose an earlier shell grant",()=>{
  const inherited={...profile,base_args:["--tools","all"],extra_args:["--tools=exec_shell_command"]}
  assert(!current(updateOption(inherited,"main",tools,null),"main",tools))
})
test("negative switches and managed context",()=>{
  const next=updateOption(profile,"main",opts[2],"--no-jinja")
  assert.deepEqual(next.base_args,["--threads","-1","--no-jinja"])
  next.memory={context:32768}
  assert.equal(updateOption(next,"main",opts[0],"-c","65536").memory.context,65536)
})

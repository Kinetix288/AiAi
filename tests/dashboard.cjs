// CI-only smoke test of the built dashboard. No live model or remote requests.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

// Runs in the browser with both the command editor and base arguments expanded.
function checkProfileLayout(dialog) {
  const area = dialog.querySelector(".profile-scroll");
  const rect = el => el.getBoundingClientRect();
  const panel = dialog.querySelector(".fit-panel");
  const command = dialog.querySelector(".command-editor");
  const base = dialog.querySelector(".profile-fields details[open]");
  const footer = area.nextElementSibling;
  if (rect(panel).bottom > rect(command).top || rect(command).bottom > rect(base).top)
    throw Error("Profile panels overlap");
  if (area.scrollWidth > area.clientWidth + 2 || rect(area).bottom > rect(footer).top + 1 ||
      rect(footer).bottom > innerHeight + 1) throw Error("Profile controls clipped");
  const slider = base.querySelector("input[type=range]");
  slider.scrollIntoView({block:"center"});
  const {left,top,width,height} = rect(slider);
  if (document.elementFromPoint(left+width/2,top+height/2) !== slider)
    throw Error("Profile slider covered");
  area.scrollTop = area.scrollHeight;
  if (rect(area.querySelector("fieldset")).bottom > rect(footer).top + 1)
    throw Error("Last preset unreachable");
  area.scrollTop = 0;
}

(async () => {
  const browser = await chromium.launch({ channel: "msedge", headless: true });
  try {
    for (const scale of [100, 110, 125]) {
      const page = await browser.newPage({viewport: {width:1040, height:700}});
      page.setDefaultTimeout(6000);
      page.on("pageerror", e => console.error("Page error", String(e)));
      await page.route("**/*", route => {
        const url = new URL(route.request().url());
        if (url.origin !== "http://localhost") return route.abort();
        const file = path.resolve("dist", "." + (url.pathname === "/" ? "/index.html" : url.pathname));
        if (!file.startsWith(path.resolve("dist") + path.sep) || !fs.existsSync(file)) return route.abort();
        return route.fulfill({ path: file });
      });
      await page.addInitScript(scale => {
        const model = {id:"local", display_name:"Local GGUF", presets:["balanced","creative"],
          model_path:"E:/AIAI/models/local/test.gguf", shard_count:1, expected_shards:1,
          alias:"local", hf_repo:"", total_bytes:2**30, pinned:false, note:""};
        const snap = {status:"sleeping", active_model_id:"local", active_model_name:"Local GGUF",
          active_preset:"balanced", models:[model], gpu_conflict_watchlist:[], host:"127.0.0.1",
          port:8080, global_hotkey:"Ctrl+Alt+L", idle_unload_minutes:5, startup_mode:"dashboard",
          defender_check_dismissed:true, benchmark_history:[], best_runs:[], downloads:[], lan_api_key:""};
        if (scale===110) { snap.status="ready"; snap.recovered=true; }
        window.restarts = 0;
        window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener(){}};
        window.__TAURI_INTERNALS__ = {
          metadata:{currentWindow:{label:"dashboard"},currentWebview:{label:"dashboard"}},
          transformCallback:()=>1, unregisterCallback(){},
          invoke:async (cmd, args) => {
            if (cmd==="pick_shared_folder") return "D:/My Documents/Example";
            if (cmd==="pick_gguf_file") return window.pickPath || null;
            if (cmd==="local_model") {
              window.linked = args;
              return "external-gguf";
            }
            if (cmd==="switch_preset") window.presetChanged=true;
            if (cmd==="switch_model") window.selected = args.modelId;
            if (cmd==="launch_help") return [
              "--tools TOOL1,TOOL2,...".padEnd(40)+"available tools: read_file, exec_shell_command, write_file",
              "-t,    --threads N".padEnd(40)+"CPU threads (default: 8)",
              "--jinja, --no-jinja".padEnd(40)+"Chat templates"
            ].join("\n");
            if (cmd==="registered_pc_tools") return ["exec_shell_command"];
            if (cmd==="estimate_vram_fit") return {
              status:"overflow", weights_mb:25800, kv_cache_mb:2048, overhead_mb:1300,
              total_mb:29148, ceiling_mb:20480, headroom_mb:-8668, recommended_context:null,
              advice:"Reduce GPU offload or choose a smaller quant.", source:"gguf_exact"
            };
            if (cmd==="get_snapshot") return snap;
            if (cmd==="recovered_profile") return {...model,preset_order:model.presets,base_args:[],
              extra_args:[],lora_path:"",presets:{balanced:{args:["-c","8192"],lora_path:""},creative:{args:[],lora_path:""}}};
            if (cmd==="preferences") return {ui:{accent:"#FF4D1A",scale},downloads:{
              hf_token:"",download_connections:8,download_bandwidth_mbps:0},args:[]};
            if (cmd==="restart_server") window.restarts++;
            if (cmd==="prompt_cache") return 0;
            if (cmd==="save_memory_plan") { window.savedPlan=args.plan; return null; }
            if (cmd==="get_model_profile") return {...model,preset_order:model.presets,base_args:[],
              extra_args:[],lora_path:"",presets:{balanced:{args:[],lora_path:""},creative:{args:[],lora_path:""}}};
            if (cmd==="save_model_profile") {window.savedProfile=args.profile; return null}
            if (cmd==="preview_command") return ["llama-server","-m","Model File.gguf","--port","8080",...(args.profile?.presets[args.preset]?.args??[])];
            if (cmd==="read_active_log_tail") return {content:"",next_offset:0,path:""};
            return null;
          }
        };
      }, scale);
      await page.goto("http://localhost/");
      await page.waitForSelector("main");
      await page.waitForFunction(s => Number(document.documentElement.style.zoom) === s/100, scale);
      for (let n=1;n<=5;n++) {
        await page.keyboard.press("Control+"+n);
        await page.waitForSelector('nav button:nth-child('+n+')[aria-current="page"]');
        await page.waitForTimeout(120);
        const dimensions = await page.evaluate(() => {
          const main = document.querySelector("main");
          return [main.scrollWidth - main.clientWidth, Math.round(main.getBoundingClientRect().bottom),
            document.documentElement.scrollWidth - document.documentElement.clientWidth];
        });
        console.log("Scale",scale,"tab",n,"overflow/bottom/document",dimensions);
        assert.ok(dimensions[0]<=2 && Math.abs(dimensions[1]-700)<=2 && dimensions[2]<=2);
        if(n===1){
          if (scale===110) {
            await page.getByRole("button",{name:"Review settings"}).click();
            await page.getByText("Recovered settings",{exact:false}).waitFor();
            await page.getByRole("button",{name:"Save profile"}).click();
            await page.waitForFunction(()=>window.savedProfile);
            assert.deepEqual(await page.evaluate(()=>window.savedProfile.presets.balanced.args),["-c","8192"]);
            assert.equal(await page.evaluate(()=>window.restarts),0);
            await page.evaluate(()=>{window.savedProfile=undefined});
          }
          await page.getByRole("button",{name:"Folders & shell",exact:true}).click();
          const shell = page.getByRole("checkbox",{name:"Run commands on this PC"});
          assert.equal(await shell.isChecked(),false);
          await page.getByRole("button",{name:"Add folder",exact:true}).click();
          await page.getByText("D:/My Documents/Example",{exact:true}).waitFor();
          assert.equal(await shell.isDisabled(),true);
          await page.getByRole("button",{name:"Remove",exact:true}).click();
          assert.equal(await shell.isEnabled(),true);
          await shell.check();
          await page.getByRole("button",{name:"Save profile"}).click();
          await page.waitForFunction(()=>window.savedProfile?.presets?.balanced?.args.includes("exec_shell_command"));
          assert.deepEqual(await page.evaluate(()=>window.savedProfile.presets.balanced.args),["--tools","exec_shell_command"]);
          await page.evaluate(()=>{window.savedProfile=undefined});
          const open = page.getByRole("button", {name:"Open GGUF"});
          await open.click();
          await page.waitForFunction(()=>!document.querySelector("button[title^='Select a GGUF']:disabled"));
          assert.equal(await page.evaluate(()=>window.linked), undefined);
          await page.evaluate(()=>window.pickPath="D:/My Models/Qwen.gguf");
          await open.click();
          await page.waitForFunction(()=>window.selected==="external-gguf");
          assert.deepEqual(await page.evaluate(()=>window.linked),{path:"D:/My Models/Qwen.gguf",mode:"link"});
          await page.keyboard.press("Control+r");
          await page.waitForFunction(()=>window.restarts===1);
          await page.keyboard.press("Control+k");
          await page.waitForSelector('[aria-label="Commands"]');
          await page.keyboard.press("Escape");
          await page.waitForSelector('[aria-label="Commands"]',{state:"hidden"});
        }
        if(n===2){
          await page.getByText("Link HF Repo",{exact:true}).click();
          await page.waitForSelector('[aria-label="Model profile"]');
          const profile = page.locator('[aria-label="Model profile"]');
          await profile.getByPlaceholder("owner/repo").waitFor();
          await profile.getByRole("button",{name:"Preset",exact:true}).click();
          await profile.getByLabel("Preview preset").selectOption("creative");
          await profile.getByLabel("Preview preset").selectOption("balanced");
          assert.equal(await page.evaluate(()=>window.presetChanged),undefined);
          await page.getByText("Duplicate Preset",{exact:true}).first().click();
          await page.waitForFunction(()=>document.querySelector('[aria-label="Preview preset"]').value==="balanced_copy");
          await profile.getByText("Cancel",{exact:true}).click();
          await profile.getByText("Keep editing").click();
          await page.locator(".command-editor summary").click();
          const line = page.getByLabel("Command Preview",{exact:true});
          await page.waitForFunction(()=>document.querySelector(".command-editor textarea")?.value.includes("8080"));
          await page.locator(".profile-scroll .fit-panel").waitFor();
          await page.locator('[aria-label="Model profile"]').evaluate(checkProfileLayout);
          const original = await line.inputValue();
          await line.fill(original.replace("8080","9090"));
          await page.getByText("Apply to profile",{exact:true}).click();
          await page.locator(".command-editor [role=alert]").waitFor();
          await line.fill(original+" --temp 0.6");
          await page.getByText("Save profile",{exact:true}).click();
          await page.waitForFunction(()=>window.savedProfile);
          assert.deepEqual(await page.evaluate(()=>window.savedProfile.presets.balanced_copy.args),["--temp","0.6"]);
          await page.waitForSelector('[aria-label="Model profile"]',{state:"hidden"});
        }
        if(n===5){
          const settings = page.locator(".memory-settings");
          await settings.locator("summary").click();
          await settings.getByRole("button",{name:/Long context/}).click();
          await settings.getByLabel("SSD prompt cache").selectOption("32");
          await settings.getByText("Save memory settings").click();
          await page.waitForFunction(()=>window.savedPlan?.context===65536);
          assert.equal(await page.evaluate(()=>window.savedPlan.disk_gib),32);
          await settings.getByText("Restore model defaults").click();
          await page.waitForFunction(()=>window.savedPlan===null);
        }
        if(n===3){
          await page.getByPlaceholder("Search models").focus();
          await page.keyboard.press("Control+1");
          assert.equal(await page.locator('nav [aria-current]').innerText(),"IMPORT");
          await page.evaluate(()=>document.activeElement.blur());
        }
      }
      await page.close();
    }
  } finally { await browser.close(); }
})().catch(err => {console.error(err); process.exitCode = 1;});

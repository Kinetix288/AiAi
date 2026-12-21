// Run with an isolated AiAi build and a local copy of llama-server. No GGUF or external network needed.
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { setTimeout: wait } = require("node:timers/promises");

async function listen(server) {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return server.address().port;
}

async function test() {
  const [launcher, llama] = process.argv.slice(2).map(p => fs.realpathSync(p));
  assert(launcher && llama, "Pass paths to aiai-launcher.exe and llama-server.exe");
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "AiAi search "));
  const models = path.join(root, "empty");
  fs.mkdirSync(models);
  const fixture = http.createServer((req, res) => {
    if (req.url === "/search?q=week&format=json&time_range=month") {
      const now = new Date();
      return res.end(JSON.stringify({results:[
        {url:"https://example.org/stale",publishedDate:"2000-01-01"},
        {url:"https://example.org/unknown"},
        {url:"https://example.org/current",publishedDate:now.toISOString()},
      ]}));
    }
    if (req.url !== "/search?q=foo+%26+bar&format=json") return res.writeHead(400).end();
    res.setHeader("Content-Type", "application/json");
    res.end(JSON.stringify({ results: [{ title: "Test", content: "fixture", url: "https://example.org" }] }));
  });
  let child;
  try {
    const endpoint = "127.0.0.1:" + await listen(fixture);
    const probe = http.createServer();
    const port = await listen(probe);
    await new Promise(resolve => probe.close(resolve));
    const config = { mcpServers: { searxng: {
      command: launcher, args: ["--aiai-searxng", endpoint], timeout_ms: 20000, env: { AIAI_SOURCE_ROOT: root },
    } } };
    child = spawn(llama, [
      "--models-dir", models, "--no-models-autoload", "--offline",
      "--host", "127.0.0.1", "--port", String(port), "--mcp-servers-json", JSON.stringify(config),
    ], { cwd: root, env: { ...process.env, AIAI_ROOT: root }, stdio: "inherit" });
    await once(child, "spawn");
    const url = "http://127.0.0.1:" + port + "/tools";
    let tools;
    for (let i = 0; i < 100 && child.exitCode === null; i++) {
      const response = await fetch(url, { signal: AbortSignal.timeout(1000) }).catch(() => null);
      if (response?.ok) {
        tools = await response.json();
        break;
      }
      await wait(100);
    }
    for (const name of ["searxng_search","searxng_fetch","searxng_verify","searxng_recall"]) {
      assert(tools?.some(t => t.type === "mcp" && t.mcp_server === "searxng" && t.tool === name),
        "llama-server did not register " + name);
    }
    async function call(tool, params) {
      const reply = await fetch(url, {
        method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({tool, params}), signal: AbortSignal.timeout(22000),
      });
      return reply.json();
    }
    const recall = await call("searxng_recall", {query:"example"});
    assert.deepEqual(JSON.parse(recall.plain_text_response).saved_sources, []);
    const data = await call("searxng_search", {query:"foo & bar"});
    assert.equal(JSON.parse(data.plain_text_response).results[0].snippet, "fixture");
    const week = JSON.parse((await call("searxng_search", {query:"week",time_range:"week"})).plain_text_response);
    assert.deepEqual(week.results.map(r => r.url), ["https://example.org/current"]);
    assert.equal(week.undated_candidates[0].url, "https://example.org/unknown");
    const refused = await call("searxng_fetch", {url:"https://127.0.0.1/"});
    assert.match(JSON.stringify(refused), /public HTTPS/);
    console.log("PASS: llama-server -> AiAi MCP -> mock SearXNG -> llama-server");
  } finally {
    if (child?.pid && child.exitCode === null) {
      const exited = once(child, "exit");
      child.kill();
      await exited;
    }
    fixture.close();
    fs.rmSync(root, { recursive: true, force: true });
  }
}

test().catch(error => { console.error(error); process.exitCode = 1; });

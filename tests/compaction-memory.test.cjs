const {test} = require("node:test");
const assert = require("node:assert/strict");
const {withMemoryGuard} = require("./compaction.cjs");
const GiB = 2 ** 30;

test("low memory prevents dispatch", async () => {
  await assert.rejects(withMemoryGuard(() => assert.fail("request sent"), () => GiB), /2.5 GiB/);
});

test("low memory cancels an active request", {timeout:2000}, async () => {
  let available = 4 * GiB;
  await assert.rejects(withMemoryGuard(signal => new Promise((resolve,reject) => {
    signal.addEventListener("abort", () => reject(signal.reason), {once:true});
    available = GiB;
  }), () => available, 5), /2.5 GiB/);
});

test("successful completion releases the monitor", async () => {
  let checks = 0;
  assert.equal(await withMemoryGuard(async () => "ok", () => {
    checks++;
    return 2.5 * GiB;
  }, 5), "ok");
  await new Promise(resolve => setTimeout(resolve,30));
  assert.equal(checks,1);
});

import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { hold } from "../src/client/daemon.ts";
import { until, write } from "./helpers.ts";
import { CALL, state, team } from "./team.ts";

test("an agent at work holds sharing until it finishes", async (c) => {
  const t = await team(c);
  hold.start(t.web.root, "session");
  write(t.web.root, { "half.js": "// half done" });
  await until("the wait", () => t.logs.some((l) => /agent is working/.test(l)));
  await new Promise((r) => setTimeout(r, 600));
  assert.equal(await t.head(), 1);
  hold.end(t.web.root, "session");
  await until("sharing", async () => (await t.head()) === 2);
});
test("a build that changes commands runs only after a person has read it", async (c) => {
  const t = await team(c);
  const r = await t.app.api.post("requests", { title: "Login", need: "CHANGE_SCRIPTS", contract: CALL });
  await t.web.browser.post(`requests/${r.id}/approve`);
  const held = await state(t, r.id, "review", "failed", "accepted");
  assert.equal(held.state, "review");
  assert.match(held.draft.risks.join(), /changes the commands that run/);
  assert.equal(existsSync(join(t.w.dir, "ran.txt")), false);
  await t.web.browser.post(`requests/${r.id}/approve`);
  const done = await state(t, r.id, "accepted", "failed", "rejected");
  assert.equal(done.state, "accepted");
  assert.deepEqual(["started", "checking"].map((k) => done.events.filter((e: any) => e.kind === k).length), [1, 1], "reading a build is not a new round");
  assert.equal(done.events.filter((e: any) => /reading the project/.test(e.text)).length, 1, "the AI did not build twice");
});
test("two builds that touch the same lines are combined by the AI, not thrown away", async (c) => {
  const t = await team(c);
  const r = await t.app.api.post("requests", { title: "Login", need: "CLASH", contract: CALL });
  await t.web.browser.post(`requests/${r.id}/approve`);
  const done = await state(t, r.id, "accepted", "failed", "rejected");
  assert.equal(done.state, "accepted", JSON.stringify(done.events, null, 1));
  assert.ok(done.events.some((e: any) => /same lines meanwhile/.test(e.text)));
});
test("a short outage does not lose a finished build", async (c) => {
  const t = await team(c);
  const r = await t.app.api.post("requests", { title: "Login", need: "SLOW", contract: CALL });
  await t.web.browser.post(`requests/${r.id}/approve`);
  await state(t, r.id, "building");
  await t.w.halt(); await new Promise((x) => setTimeout(x, 2500)); await t.w.boot();
  assert.equal((await state(t, r.id, "accepted", "failed")).state, "accepted");
});
test("packages a teammate adds are installed here too", async (c) => {
  const t = await team(c);
  const config = JSON.stringify({ ...JSON.parse(readFileSync(join(t.web.root, "counterpart.json"), "utf8")), setup: "node setup.mjs" });
  write(t.web.root, { "counterpart.json": config, "setup.mjs": 'import { appendFileSync } from "node:fs"; appendFileSync(".installed", "x");', ".gitignore": ".installed\n", "package.json": "{}" }); t.web.trust();
  await until("version 2", async () => (await t.head()) === 2); await until("Sara's copy", () => existsSync(join(t.app.root, "setup.mjs"))); t.app.trust();
  await until("setup on Sara's computer", () => existsSync(join(t.app.root, ".installed")));
});

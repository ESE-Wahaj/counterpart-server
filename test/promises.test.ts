import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { runChecks } from "../src/client/verify.ts";
import { until, write } from "./helpers.ts";
import { CALL, state, team } from "./team.ts";

test("once Sara's login works, Ali cannot share a change that breaks it, until Sara agrees", async (c) => {
  const t = await team(c);
  const r = await t.app.api.post("requests", { title: "Login", need: "login", contract: CALL });
  await t.web.browser.post(`requests/${r.id}/approve`);
  await state(t, r.id, "accepted");
  const file = join(t.web.root, "server.js");
  await until("Ali's copy", () => readFileSync(file, "utf8").includes('"/login"'));
  const head = await t.head();
  writeFileSync(file, readFileSync(file, "utf8").replace("token:", "accessToken:"));
  await until("the refusal", () => t.logs.some((l) => /Not shared yet/.test(l)));
  assert.equal(await t.head(), head);
  assert.match((await until("the status", async () => { const m = (await t.app.api.get("brief")).members.find((m: any) => m.name === "Ali"); return /^Not/.test(m.status) && m; })).status, /^Not shared yet\. This breaks "Login", which Sara relies on/);
  assert.equal((await t.app.api.get("insights")).stoppedByPromises, 1);
  assert.deepEqual(await t.web.browser.post(`promises/${r.id}/release`), { released: false });
  await assert.rejects(t.app.api.post(`promises/${r.id}/release`), /Only a person/);
  assert.deepEqual(await t.app.browser.post(`promises/${r.id}/release`), { released: true });
  writeFileSync(file, readFileSync(file, "utf8") + "\n// new login shape\n");
  await until("the new shape to reach Sara", () => readFileSync(join(t.app.root, "server.js"), "utf8").includes("accessToken"));
});
test("an unclear request comes back as a question, and an answer needs approval again", async (c) => {
  const t = await team(c);
  const r = await t.app.api.post("requests", { title: "Login", need: "ASK_FIRST", contract: CALL });
  await t.web.browser.post(`requests/${r.id}/approve`);
  const q = await state(t, r.id, "question", "failed");
  assert.equal(q.events.at(-1).text, "Log in with email or phone?");
  await assert.rejects(t.web.api.post(`requests/${r.id}/answer`, { text: "phone" }), /Only the person who asked/);
  await t.app.api.post(`requests/${r.id}/answer`, { text: "use email" });
  assert.equal((await t.app.api.get(`requests/${r.id}`)).state, "pending");
  await t.web.browser.post(`requests/${r.id}/approve`);
  assert.equal((await state(t, r.id, "accepted", "failed")).state, "accepted");
  const { changed, ...measured } = (await t.app.api.get("insights")).requests[0]; assert.ok(changed > 0); assert.deepEqual({ ...measured, waitedForApproval: 0, approvalToWorking: 0, askToWorking: 0 }, { id: 1, title: "Login", from: "Sara", to: "Ali", state: "accepted", waitedForApproval: 0, approvalToWorking: 0, askToWorking: 0, builds: 2, fixes: 0, questions: 1, imported: false, byHand: false, firstTry: false });
});
test("example calls never touch the working folder, and installed packages survive the cleanup", async (c) => {
  const t = await team(c), root = join(t.w.dir, "app");
  mkdirSync(join(root, "node_modules", "words"), { recursive: true });
  write(root, {
    "node_modules/words/index.js": "module.exports = 'kept';", "node_modules/words/package.json": '{"name":"words"}',
    "app.js": `const fs = require("node:fs"), word = require("words");
      require("node:http").createServer((q, s) => { if (q.url === "/add") fs.appendFileSync("data.txt", "x"); s.end(JSON.stringify({ word, n: fs.existsSync("data.txt") ? fs.readFileSync("data.txt", "utf8").length : 0 })); }).listen(process.env.PORT);`,
  });
  const cases = [{ name: "adds one", method: "GET", path: "/add", expect: { status: 200, json: { word: "kept", n: 1 } } }];
  const r = await runChecks(root, { service: { start: "node app.js", url: "http://127.0.0.1:{port}" } }, [{ cases }, { cases }, { cases }, { cases }]);
  assert.equal(r.ok, true, r.detail);
  assert.equal(existsSync(join(root, "data.txt")), false);
  assert.equal(readFileSync(join(root, "node_modules/words/index.js"), "utf8"), "module.exports = 'kept';");
});

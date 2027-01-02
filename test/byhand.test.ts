import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { world } from "./helpers.ts";

const cli = fileURLToPath(new URL("../src/cli.ts", import.meta.url));
test("people finish a request by themselves, and open it again", async () => {
  const w = await world(), ali = await w.person("Ali", "server"), sara = await w.person("Sara", "app"), rob = await w.person("Rob", "web"), reader = await w.person("Rea", "look", { role: "read" }), get = (id: number) => ali.browser.get<any>(`requests/${id}`), go = (p: typeof ali, id: number, a: string, b = {}) => p.browser.post(`requests/${id}/${a}`, b);
  const { id } = await sara.browser.post<any>("requests", { title: "Which address?", need: "Where is staging?", kind: "question", to: ali.id });
  await assert.rejects(go(rob, id, "done"), /involved/); await assert.rejects(go(reader, id, "done"), /involved/); await assert.rejects(go(rob, id, "mine"), /for Ali/);
  await go(ali, id, "mine"); let r = await get(id); assert.deepEqual([r.state, r.byHand, r.assignee], ["approved", true, ali.id]); assert.match(r.waitingFor, /by hand/);
  await assert.rejects(ali.ws.api.post(`requests/${id}/claim`, {}), /by hand/, "no computer builds it meanwhile");
  await go(ali, id, "done", { text: "staging.example.com" }); r = await get(id); assert.deepEqual([r.state, r.byHand], ["accepted", true]); assert.match(r.events.at(-1).text, /No computer checked it[^]*staging\.example\.com/);
  const ins = await ali.browser.get<any>("insights"); assert.deepEqual([ins.working, ins.byHand], [0, 1], "it does not count as built and checked");
  await assert.rejects(go(rob, id, "reopen"), /involved/); await go(sara, id, "reopen", { text: "The port too" }); r = await get(id); assert.deepEqual([r.state, r.byHand], ["pending", false]); assert.match(r.events.at(-1).text, /The port too/);
  await go(sara, id, "cancel"); await go(sara, id, "reopen"); assert.equal((await get(id)).state, "pending");
  // Back to a build after all.
  await go(ali, id, "mine"); await go(ali, id, "approve"); r = await get(id); assert.deepEqual([r.state, r.byHand], ["approved", false]);
  const open = await sara.browser.post<any>("requests", { title: "Anyone", need: "Water the plants" }); await go(rob, open.id, "done"); assert.equal((await get(open.id)).assignee, rob.id);
});
test("a project that keeps notes only has requests too, and a yes means doing it", async () => {
  const w = await world(), ali = await w.person("Ali", "server"), p = (await ali.browser.post<any>(`/orgs/${w.org}/projects`, { name: "Only notes", mode: "notes" })).id; ali.browser.project = p;
  const { id } = await ali.browser.post<any>("requests", { title: "Call the bank", need: "About the card" }); await ali.browser.post(`requests/${id}/approve`); const r = await ali.browser.get<any>(`requests/${id}`); assert.deepEqual([r.state, r.byHand, r.assignee], ["approved", true, ali.id]); await ali.browser.post(`requests/${id}/done`); assert.equal((await ali.browser.get<any>(`requests/${id}`)).state, "accepted");
});
test("signing in goes to the usual server unless somebody names one, and says when a local one is not there", async (t) => {
  const home = mkdtempSync(join(tmpdir(), "counterpart-login-")), away = mkdtempSync(join(tmpdir(), "counterpart-away-"));
  // A server that thinks it lives elsewhere still opens its own page.
  const odd = createServer((q, r) => { r.setHeader("content-type", "application/json"); r.end(q.url === "/api/about" ? "{}" : JSON.stringify({ deviceCode: "d", userCode: "ABCD-EFGH", url: "http://localhost:4747/connect?code=ABCD-EFGH", pending: true })); }); await new Promise<void>((r) => odd.listen(0, "127.0.0.1", r)); t.after(() => { odd.closeAllConnections(); odd.close(); });
  const at = `http://127.0.0.1:${(odd.address() as any).port}`, page = `${at}/connect?code=ABCD-EFGH`;
  const run = (...args: string[]) => new Promise<string>((done) => { let out = ""; const p = spawn(process.execPath, ["--disable-warning=ExperimentalWarning", cli, ...args], { cwd: away, env: { ...process.env, COUNTERPART_HOME: home, COUNTERPART_DEFAULT_SERVER: at }, windowsHide: true }), end = setTimeout(() => p.kill(), 20_000), hear = (d: Buffer) => { out += d; if (/check that/.test(out)) p.kill(); }; p.stdout.on("data", hear); p.stderr.on("data", hear); p.once("exit", () => { clearTimeout(end); done(out); }); });
  assert.match(readFileSync(cli, "utf8"), /COUNTERPART_DEFAULT_SERVER[^\n]*\|\| "https:\/\/counter-part\.org"/);
  const first = await run("login", "--no-open"); assert.ok(first.includes(page), first); assert.ok(!first.includes("localhost:4747"));
  const dead = await run("login", "http://127.0.0.1:9", "--no-open"); assert.match(dead, /No Counterpart server answers at http:\/\/127\.0\.0\.1:9, which is this computer/); assert.match(dead, /counterpart login /);
  writeFileSync(join(home, "account.json"), JSON.stringify({ server: "http://127.0.0.1:4747", token: "x", name: "Ali" })); const again = await run("login", "--no-open"); assert.ok(again.includes(page), again); assert.match(again, /last signed in to a server on this computer/);
});

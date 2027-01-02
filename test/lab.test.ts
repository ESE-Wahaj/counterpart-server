import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { seal as sealInPage } from "../src/shared/crypto.ts";
import { newKeyPair, seal, unseal } from "../src/shared/crypto.ts";
import { secretParts } from "../src/tester.ts";
import { until, world, write } from "./helpers.ts";

// What teams asked for after using test computers for a while: where a run tested, why it could not, logins, files, plans, and numbers nobody takes twice.
const cli = fileURLToPath(new URL("../src/cli.ts", import.meta.url)), A = "a".repeat(40), B = "b".repeat(40), C = "c".repeat(40);
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, key = "", agent = "", ci = "", hook: any; const heard: string[] = [];
before(async () => {
  hook = createServer((q, s) => { let t = ""; q.on("data", (d) => (t += d)).on("end", () => { heard.push(JSON.parse(t).text); s.end("ok"); }); }); await new Promise<void>((r) => hook.listen(0, "127.0.0.1", () => r()));
  w = await world({ CALL_PRIVATE: "1", SERVER_KEY: "a-test-key-that-is-long-enough-0123456789" }); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile");
  key = (await ali.browser.post("testers", { name: "Test PC", hours: 26 })).token;
  agent = (await sara.browser.post("tokens", { name: "Claude Code", scopes: ["requests", "notes", "production", "code:read"] })).token;
  ci = (await ali.browser.post("tokens", { name: "CI", scopes: ["production"] })).token;
});
after(() => { hook.close(); return w.end(); });
const use = async (name: string, args: unknown, k = agent) => { const r = await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${k}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) }), out = ((await r.json()) as any).result; return { ok: r.status === 200 && !out?.isError, v: out?.structuredContent, text: out?.content?.[0]?.text ?? "" }; };
const api = async (method: string, path: string, k: string, body?: unknown) => { const r = await fetch(`${w.url}/api/projects/${w.project}/${path}`, { method, headers: { authorization: `Bearer ${k}`, "content-type": "application/json" }, ...(body === undefined ? {} : { body: Buffer.isBuffer(body) ? new Uint8Array(body) : JSON.stringify(body) }) }); return { status: r.status, v: await r.json().catch(() => null) as any }; };
const report = async (v: object) => { const r = await api("POST", "tests", key, v); assert.equal(r.status, 200, JSON.stringify(r.v)); return r.v; };
const live = async (place: string, commit: string, state = "live") => assert.equal((await api("POST", "deploys", ci, { place, commit, state, url: `https://${place}.example.com` })).status, 200);
const tests = () => ali.browser.get("tests"), titles = async () => (await tests()).broken.filter((q: any) => !q.unsure).map((q: any) => q.title).sort();
const pc = async () => (await tests()).computers[0];

test("blocked is not broken, and a run that could not test clears nothing", async () => {
  await report({ passed: 40, failed: 1, problems: [{ key: "checkout/pay", title: "Pay button does nothing", area: "Checkout" }] });
  const r = await report({ passed: 0, failed: 0, blocked: 33, blocked_cause: { code: "no_browser", text: "Approve the browser tools" }, problems: [{ title: "Open the till", area: "Till", blocked: true }] });
  assert.equal(r.result, "blocked"); assert.match(r.not_tested, /33 could not be tested: no browser/); assert.deepEqual(r.new_problems, []);
  const t = await tests(); assert.deepEqual(t.broken.map((q: any) => q.title), ["Pay button does nothing"], "the old failure stays, the blocked one is not one");
  assert.deepEqual(t.untested.map((g: any) => [g.cause, g.count, g.said]), [["no_browser", 33, "Approve the browser tools"]]);
  await assert.rejects(ali.browser.post(`tests/${r.number}/solved`, { key: (await ali.browser.get(`tests/${r.number}`)).problems[0].key }), /changed in the meantime/, "nothing was broken, so nothing is solved");
  const s = (await use("test_runs", {})).v; assert.deepEqual(s.at_a_glance, { broken: 1, flaky: 0, not_tested: 33 }); assert.equal(Object.keys(s)[0], "at_a_glance"); assert.equal(s.runs[0].result, "could not test: no browser"); assert.equal(s.not_tested[0].cause, "no_browser");
  assert.equal((await use("test_runs", { group_by: "cause" })).v.not_tested_by_cause[0].count, 33); const by = (await use("test_runs", { group_by: "area" })).v; assert.deepEqual(by.broken_by_area.map((a: any) => [a.area, a.count]), [["Checkout", 1]]); assert.equal(by.broken_now, undefined);
  assert.equal((await use("get_context", { task: "Change the till" })).v.broken_on_last_test_run.length, 0);
  // Half of the app was tested: what is blocked there stays as it was, the rest is judged.
  await report({ passed: 30, failed: 0, blocked: 2, problems: [{ title: "Checkout could not open", area: "checkout", blocked: true, cause: "env_down" }] }); assert.deepEqual(await titles(), ["Pay button does nothing"]);
  await report({ passed: 41, failed: 0 }); assert.deepEqual(await titles(), []);
});
test("a problem keeps its key when its title changes", async () => {
  const one = { key: "Owner-Portal/tills-pairing", title: "Pairing a till fails", area: "Owner portal" };
  assert.deepEqual((await report({ passed: 1, failed: 1, problems: [one] })).new_problems, [one.title]);
  assert.deepEqual((await report({ passed: 1, failed: 1, problems: [{ ...one, title: "The code for a new till is refused" }] })).new_problems, []);
  const q = (await tests()).broken[0]; assert.equal(q.key, "owner-portal/tills-pairing"); assert.equal(q.title, "The code for a new till is refused");
  assert.equal((await api("POST", "tests", key, { passed: 1, problems: [{ key: "Has spaces!", title: "x" }] })).status, 400);
  const p = await report({ passed: 2, failed: 0, partial: true, works_again: ["owner-portal/tills-pairing"] }); assert.deepEqual(p.works_again, ["The code for a new till is refused"]); assert.deepEqual(await titles(), []); assert.deepEqual((await ali.browser.get(`tests/${p.number}`)).fixed, ["The code for a new till is refused"]);
  // It comes back later: that is news again, although it was seen before.
  assert.deepEqual((await report({ passed: 1, failed: 1, problems: [one] })).new_problems, [one.title]); await report({ passed: 9, failed: 0 });
});
test("a run says where it tested, and the deployments know which version was live", async () => {
  await live("staging", A);
  const s = await report({ passed: 8, failed: 1, target: "staging", problems: [{ key: "menu/save", title: "Menu is not saved", area: "Menu" }] }), r = await ali.browser.get(`tests/${s.number}`);
  assert.equal(r.place, "staging"); assert.equal(r.targetVersion, A); assert.equal(r.targetUrl, "https://staging.example.com"); assert.equal(r.sha, A); assert.ok(r.deployAt > 0);
  // Production is another place with a history of its own.
  await live("production", B); await report({ passed: 9, failed: 0, target: { place: "production", version: B.slice(0, 8) } }); const t = await tests(); assert.deepEqual(t.broken.map((q: any) => [q.title, q.target]), [["Menu is not saved", "staging"]]);
  const at = (await use("production_status", {})).v.live.find((l: any) => l.place === "production"); assert.equal(at.tested.passed, 9); assert.equal(at.tested.this_version, true);
  await live("production", C); assert.equal((await ali.browser.get("production")).live.find((l: any) => l.place === "production").tested.this_version, false, "the new version was not tested yet");
  const c = (await use("get_context", { task: "Change how the menu is saved" })).v; assert.equal(c.broken_on_last_test_run[0].target, "staging"); assert.equal(c.broken_on_last_test_run[0].first_failing_version, A);
  assert.equal((await api("POST", "tests", key, { passed: 1, target: { place: "moon" } })).status, 400);
});
test("history shows when it began, and what fails now and then is not called broken", async () => {
  const flaky = { key: "chat/send", title: "A message is not sent", area: "Chat" }, on = (version: string, bad: boolean) => report({ passed: 5, failed: bad ? 1 : 0, target: { place: "preview", version }, problems: bad ? [flaky] : [] });
  await on("1.0", false); await on("1.1", true); assert.ok((await titles()).includes(flaky.title), "the first failure counts"); await on("1.1", false);
  const r = await on("1.2", true); assert.deepEqual(r.flaky, [flaky.title]); assert.deepEqual(r.new_problems, []); assert.ok(!(await titles()).includes(flaky.title), "it failed and passed on 1.1, so one failure is not enough");
  const q = (await ali.browser.get(`tests/${r.number}`)).problems[0]; assert.equal(q.flaky, true); assert.deepEqual(q.history.map((h: any) => h.result), ["passed", "failed", "passed", "failed"]);
  const again = await on("1.3", true); assert.deepEqual(again.new_problems, [flaky.title]); const b = (await tests()).broken.find((x: any) => x.key === flaky.key); assert.equal(b.unsure, undefined); assert.equal(b.since.version, "1.2"); assert.equal(b.since.run, r.number);
  await on("1.4", false);
});
test("areas and roles make a map of what was tested, and agents hear when a part last passed", async () => {
  await report({ passed: 9, failed: 1, partial: true, target: "staging", areas: [{ area: "Reports", role: "manager", passed: 4 }, { area: "Reports", role: "cashier", failed: 1 }, "Stock"], problems: [] });
  await ali.browser.post("sheets", { kind: "cases" }).catch(() => {}); const sheet = (await ali.browser.get("sheets")).find((s: any) => s.key === "cases" || s.kind === "cases");
  await use("write_rows", { sheet: "Test cases", rows: [{ cells: { Case: "Close the day", Area: "Closing" } }] }); assert.ok(sheet !== null);
  const map = (await tests()).areas, of = (a: string, r = "") => map.find((x: any) => x.area === a && x.role === r); assert.equal(of("Reports", "manager").result, "passed"); assert.equal(of("Reports", "cashier").result, "failed"); assert.equal(of("Stock").result, "passed"); assert.equal(of("Closing").result, "never");
  const c = (await use("get_context", { task: "Make the reports page faster" })).v.last_passed; assert.deepEqual(c.map((a: any) => [a.as, a.last_passed === "never" ? "never" : a.last_passed.target]), [["cashier", "never"], ["manager", "staging"]]); assert.match(c[1].last_passed.age, /minutes/); assert.equal(c[1].last_passed.version, A);
});
test("asking for a place: agents need a yes for production, the same wish is one run, and only what failed is run again", async () => {
  const c = await pc(); await ali.browser.raw("PUT", `testers/${c.id}`, { name: "Test PC", hours: 26, agents: ["staging"] });
  const s = await use("ask_for_tests", { target: "staging" }); assert.equal(s.v.state, "asked", s.text); assert.equal(s.v.target.version, A); assert.equal((await use("ask_for_tests", { target: { place: "production" } })).v.state, "waiting"); assert.equal((await use("ask_for_tests", { branch: "x" })).v.state, "waiting", "code of a branch is another permission");
  const same = await ali.browser.post("tests/ask", { target: { place: "staging" } }); assert.equal(same.number, s.v.number); assert.equal(same.already, true); let r = await ali.browser.get(`tests/${s.v.number}`); assert.deepEqual(r.also, ["Ali"]); assert.equal(r.position, 1);
  const only = await ali.browser.post("tests/ask", { target: { place: "staging" }, only: ["menu/save"] }); assert.notEqual(only.number, s.v.number); assert.equal((await ali.browser.get(`tests/${only.number}`)).position, 2); await assert.rejects(ali.browser.post("tests/ask", { only: ["no/such"] }), /No test run has seen/);
  const job = (await api("POST", "tests/next", key, {})).v; assert.equal(job.run, s.v.number); assert.deepEqual(job.target, { place: "staging", url: "https://staging.example.com", version: A });
  assert.equal((await ali.browser.post("tests/ask", { target: { place: "staging" } })).number, s.v.number, "the same version is being tested already");
  await api("POST", `tests/${job.run}/doing`, key, { done: 3, total: 40, text: "Checkout" }); r = await ali.browser.get(`tests/${job.run}`); assert.deepEqual([r.doing.done, r.doing.total, r.doing.text], [3, 40, "Checkout"]);
  assert.equal((await api("POST", "tests", key, { run: job.run, passed: 1, target: "production" })).status, 400, "it was asked about staging"); await report({ run: job.run, passed: 8, failed: 1, problems: [{ key: "menu/save", title: "Menu is not saved", area: "Menu" }] });
  assert.equal((await ali.browser.get(`tests/${only.number}`)).state, "asked", "a computer takes one run at a time"); const next = (await api("POST", "tests/next", key, {})).v; assert.deepEqual(next.only, ["menu/save"]); assert.deepEqual(next.only_titles, ["Menu is not saved"]); const done = await report({ run: next.run, passed: 1, failed: 0 }); assert.deepEqual(done.works_again, ["Menu is not saved"], "it was asked for this one only, and did not name it");
  for (const x of (await tests()).runs.filter((x: any) => ["waiting", "asked"].includes(x.state))) await ali.browser.post(`tests/${x.number}/cancel`);
});
test("a computer that is not ready refuses at once, and says why", async () => {
  const ready = async (capabilities: object) => (await api("POST", "tests/ready", key, { capabilities })).v.problems;
  assert.deepEqual((await ready({ browser: true, accounts: ["staging"], login_valid_until: Date.now() + 9e6, cookie: "x" })).map((p: any) => p.place), ["production"]); assert.equal(JSON.stringify((await pc()).ready).includes("cookie"), false, "only what we know is kept");
  await assert.rejects(ali.browser.post("tests/ask", { target: { place: "production" } }), /no test accounts for production/); await ready({ browser: true, accounts: ["staging"], login_valid_until: { staging: 1 } }); await assert.rejects(ali.browser.post("tests/ask", { target: "staging" }), /login for staging has expired/);
  await ready({ browser: false }); assert.match((await use("ask_for_tests", { target: "staging" })).text, /no browser works there/); assert.equal((await api("POST", "tests/ready", agent, {})).status, 403); await ready({});
});
test("logins for test accounts: locked for one computer, there only while a run lasts, never in what it prints or sends", async () => {
  const dir = join(w.dir, "lab"); mkdirSync(dir, { recursive: true }); const env = { ...process.env, COUNTERPART_PROJECT: `${w.url}/${w.org}/shop`, COUNTERPART_TOKEN: key, COUNTERPART_HOME: join(w.dir, "lab-home") }, node = [process.execPath, "--disable-warning=ExperimentalWarning", cli] as const, run = (...a: string[]) => spawnSync(node[0], [node[1], node[2], ...a], { cwd: dir, env, encoding: "utf8", windowsHide: true });
  const value = JSON.stringify({ user: "boss@staging.example", password: "Kj8#pwLong22" }); assert.deepEqual(secretParts([value]).sort(), ["Kj8#pwLong22", value].sort()); assert.deepEqual(secretParts(["URL=https://a.example\nTOKEN='abcdef1234'"]).filter((x) => x.length < 20), ["abcdef1234"]);
  writeFileSync(join(dir, "ready.mjs"), `import { writeFileSync, readdirSync } from "node:fs"; writeFileSync(process.env.COUNTERPART_RESULT, JSON.stringify({ capabilities: { browser: true, accounts: ["staging"], login_valid_until: "2999-01-01" } }));`);
  await assert.rejects(sara.browser.post(`testers/${(await pc()).id}/login`, { name: "STAGING", publicKey: "x".repeat(60), sealed: "x" }), /not shown its lock/);
  assert.match(run("tester", "check", "--run", "node ready.mjs").stdout, /production: it has no test accounts/); const c = await pc(); assert.ok(c.publicKey); assert.equal(c.ready.login_valid_until, Date.parse("2999-01-01"));
  const k = newKeyPair(); assert.equal(unseal(await sealInPage("A=ü\nB=2", k.publicKey, "tester X"), k.publicKey, k.privateKey, "tester X"), "A=ü\nB=2", "what the page locks, the computer opens"); // An agent cannot give one, and nobody but the computer can fetch it.
  await sara.browser.post(`testers/${c.id}/login`, { name: "STAGING", publicKey: c.publicKey, sealed: seal(value, c.publicKey, "tester STAGING") }); assert.equal((await api("POST", `testers/${c.id}/login`, agent, { name: "X", publicKey: c.publicKey, sealed: "x" })).status, 403); assert.equal((await api("GET", "tests/logins", agent)).status, 403);
  assert.deepEqual((await pc()).logins.map((l: any) => [l.name, l.by]), [["STAGING", "Sara"]]); assert.ok(!w.db.sql("SELECT value FROM tester_secrets").includes("Kj8"));
  writeFileSync(join(dir, "shot.png"), PNG); writeFileSync(join(dir, "go.mjs"), `import { readFileSync, writeFileSync } from "node:fs"; import { join } from "node:path"; const e = process.env, l = JSON.parse(readFileSync(join(e.COUNTERPART_SECRETS_DIR, "STAGING"), "utf8"));
writeFileSync("where.txt", e.COUNTERPART_SECRETS_DIR); console.log("signed in with " + l.password); console.log("counterpart: 1/2 Login"); await new Promise((r) => setTimeout(r, 1500)); writeFileSync("page.log", "GET /login password=" + l.password + " 500");
writeFileSync(e.COUNTERPART_RESULT, JSON.stringify({ passed: 1, failed: 1, summary: "Used " + l.password, target: e.COUNTERPART_TARGET, problems: [{ key: "login/boss", title: "Login fails", area: "Login", attachments: [{ name: "Login page", path: "shot.png" }, "page.log", "gone.png"] }] }));`);
  let out = ""; const child = spawn(node[0], [node[1], node[2], "tester", "--run", "node go.mjs", "--check", "node ready.mjs"], { cwd: dir, env, windowsHide: true }); for (const s of [child.stdout, child.stderr]) s.on("data", (d: Buffer) => (out += d));
  try {
    await until("the check", () => /production: it has no test/.test(out)); const a = await ali.browser.post("tests/ask", { target: { place: "staging" } }), of = () => ali.browser.get(`tests/${a.number}`);
    await until("how far it is", async () => { const r = await of(); return r.doing?.text === "Login" || r.state === "done"; }); const r = await until("the result", async () => { const r = await of(); return r.state === "done" && r.problems[0].attachments.length === 2 && r; });
    assert.equal(r.summary, "Used [hidden]"); assert.equal(r.place, "staging"); assert.match(out, /signed in with \[hidden\]/); assert.ok(!out.includes("Kj8")); assert.match(out, /gone\.png is not there/); assert.ok(!existsSync(readFileSync(join(dir, "where.txt"), "utf8")), "the folder is gone"); assert.deepEqual(readdirSync(join(w.dir, "lab-home", `runs-${w.project}`)), []);
    const [shot, log] = r.problems[0].attachments; assert.equal(shot.name, "Login page.png"); assert.equal(shot.kind, "image/png"); const got = await ali.browser.raw("GET", `test-files/${shot.id}`); assert.deepEqual(Buffer.from(await got.arrayBuffer()), PNG); assert.equal(got.headers.get("x-content-type-options"), "nosniff");
    assert.equal(await (await ali.browser.raw("GET", `test-files/${log.id}`)).text(), "GET /login password=[hidden] 500"); const q = (await use("test_runs", { id: a.number })).v.problems[0]; assert.match(q.end_of_log, /\[hidden\] 500/); assert.deepEqual(q.attachments, ["Login page.png", "page.log"]);
    // Taken away, it is not there in the next run.
    await sara.browser.post(`testers/${c.id}/login`, { name: "STAGING" }); const b = await ali.browser.post("tests/ask", { target: { place: "staging" } }); const lost = await until("the next run", async () => { const r = await ali.browser.get(`tests/${b.number}`); return r.state === "lost" && r; }); assert.match(lost.said, /ended with an error/);
  } finally { child.kill(); }
});
test("files: only pictures and text, only for its own runs, and a project can keep none", async () => {
  const r = await report({ passed: 0, failed: 1, target: "staging", problems: [{ key: "a/b", title: "A", area: "Home" }] }), put = (q: string, body: Buffer, k = key) => api("POST", `tests/${r.number}/files?${q}`, k, body);
  assert.equal((await put("problem=a/b&name=x.png", PNG)).status, 200); assert.equal((await put("problem=1&name=x.png", Buffer.from("<html><script>"))).status, 415); assert.equal((await put("problem=1&name=x.svg", Buffer.from("<svg/>"))).status, 415); assert.equal((await put("problem=9&name=x.png", PNG)).status, 404); assert.equal((await put("problem=1&name=x.png", PNG, agent)).status, 403); assert.equal((await put("problem=1&name=x.log", Buffer.alloc(2_000_001, 65))).status, 413);
  await put("problem=1&name=k.log", Buffer.from(`key sk_live_${"a1B2".repeat(8)}`)); const f = (await ali.browser.get(`tests/${r.number}`)).problems[0].attachments.find((x: any) => x.name === "k.log"); assert.ok(!(await (await ali.browser.raw("GET", `test-files/${f.id}`)).text()).includes("sk_live"));
  const used = () => Number(w.db.sql(`SELECT bytes FROM projects WHERE id = '${w.project}'`).trim()), full = used(); w.db.sql("UPDATE test_files SET at = now_ms() - 31 * 86400000::bigint"); await until("old files to go", () => w.db.sql("SELECT count(*) FROM test_files").trim() === "0"); assert.ok(used() < full);
  assert.equal((await put("problem=1&name=y.png", PNG)).status, 200); await ali.browser.raw("PUT", "tests/settings", { files: false }); assert.equal(w.db.sql("SELECT count(*) FROM test_files").trim(), "0", "switched off means gone"); assert.equal((await put("problem=1&name=x.png", PNG)).status, 403); await assert.rejects(sara.browser.raw("PUT", "tests/settings", { files: true }), /does not allow/); await assert.rejects(ali.browser.raw("PUT", "tests/settings", { issues: true }), /Connect GitHub first/); await ali.browser.raw("PUT", "tests/settings", { files: true }); await report({ passed: 1, failed: 0, target: "staging" });
});
test("test kit: scripts reach the test computer in versions, and only a person switches one on", async () => {
  const kit = join(ali.root, "testlab"); write(kit, { "run.mjs": `import { writeFileSync } from "node:fs"; import { word } from "./lib/word.mjs"; writeFileSync(process.env.COUNTERPART_RESULT, JSON.stringify({ passed: 1, failed: 0, summary: word }));`, "lib/word.mjs": `export const word = "one";`, "node_modules/x.js": "no" });
  const env = { ...process.env, COUNTERPART_HOME: join(w.dir, "ali-home") }, push = (cwd = ali.root) => spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "tester", "kit", "push", "testlab"], { cwd, env, encoding: "utf8", windowsHide: true });
  const p = push(); assert.match(p.stdout, /Version 1, 2 files\. It waits until a person switches it on/, p.stderr); assert.equal((await api("GET", "tests/kit", key)).v.version, null); assert.equal((await api("GET", "tests/kit", agent)).status, 403); assert.equal((await api("POST", "tests/kit", key, { files: { a: "YQ==" } })).status, 403); assert.equal((await api("POST", "tests/kit/1/on", agent, {})).status, 403);
  for (const f of ["../x", "C:/x", "node_modules/a"]) assert.equal((await api("POST", "tests/kit", agent, { files: { [f]: "YQ==" } })).status, 400, f); assert.match((await api("POST", "tests/kit", agent, { files: { "a.js": Buffer.from(`k = "sk_live_${"a1B2".repeat(8)}"`).toString("base64") } })).v.error, /looks like a real/);
  write(kit, { ".env": "X=1" }); assert.match(push().stderr, /may hold passwords/); assert.equal((await ali.browser.get("tests/kit?version=1")).files["lib/word.mjs"].length > 0, true); await ali.browser.post("tests/kit/1/on");
  const lab = { ...process.env, COUNTERPART_PROJECT: `${w.url}/${w.org}/shop`, COUNTERPART_TOKEN: key, COUNTERPART_HOME: join(w.dir, "lab-home") }, go = async () => { const a = await ali.browser.post("tests/ask", { what: `run ${Math.random()}` }), o = spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "tester", "--kit", "--run", "node run.mjs", "--no-wait"], { cwd: w.dir, env: lab, encoding: "utf8", windowsHide: true }), r = await ali.browser.get(`tests/${a.number}`); assert.equal(r.state, "done", o.stdout + o.stderr); return r; };
  let r = await go(); assert.equal(r.summary, "one"); assert.equal(r.kit, 1);
  const v = await ali.browser.post("tests/kit", { files: { "run.mjs": (await ali.browser.get("tests/kit?version=1")).files["run.mjs"], "lib/word.mjs": Buffer.from(`export const word = "two";`).toString("base64") } }); assert.equal(v.state, "on", "a person who sends it has said yes"); r = await go(); assert.equal(r.summary, "two"); assert.equal(r.kit, 2);
  await ali.browser.post("tests/kit/1/on"); assert.equal((await go()).summary, "one", "and back");
});
test("planned runs: at a time, after a release, and the team hears when one did not happen", async () => {
  const id = (await pc()).id, plan = (v: object) => ali.browser.post("tests/plans", { tester: id, ...v }), runs = async (p: string) => (await tests()).runs.filter((r: any) => r.plan === p);
  await assert.rejects(plan({ kind: "time", cron: "0 25 * * *" }), /five fields/); await assert.rejects(plan({ kind: "time", cron: "0 2 * * *", tz: "Mars/Base" }), /time zone/); await assert.rejects(sara.browser.post("tests/plans", { tester: id, kind: "deploy", place: "staging" }), /does not allow/);
  const night = await plan({ kind: "time", cron: "0 2 * * *", tz: "Asia/Karachi", place: "staging" }); assert.equal(new Date(night.next).getUTCHours(), 21, "two at night in Karachi"); await plan({ kind: "deploy", place: "production", ask: true }); await plan({ kind: "deploy", place: "staging" });
  await api("POST", "tests/ready", key, { capabilities: {} });
  await ali.browser.raw("PUT", "alerts", { hook: `http://127.0.0.1:${(hook.address() as any).port}/x` }); heard.length = 0;
  w.db.sql("UPDATE test_plans SET next = now_ms() - 1 WHERE kind = 'time'"); const [r] = await until("the night run", async () => { const l = await runs("time"); return l.length && l; }); assert.equal(r.state, "asked"); assert.equal(r.place, "staging"); assert.equal(r.askedBy, null); assert.ok((await tests()).plans.find((p: any) => p.kind === "time").next > Date.now(), "and the next one is set");
  // A release starts one. A newer release before it ran changes what it tests, not how many there are.
  await live("staging", B); await live("staging", C); const d = (await runs("deploy")).filter((x: any) => x.place === "staging"); assert.equal(d.length, 1); assert.equal(d[0].targetVersion, C); await live("staging", A, "failed"); assert.equal((await runs("deploy")).length, 1); await live("production", A); assert.equal((await runs("deploy")).find((x: any) => x.place === "production").state, "waiting", "production waits for a person");
  w.db.sql("UPDATE test_runs SET created = created - 3700000 WHERE plan IS NOT NULL"); await until("the alarm", () => heard.some((t) => /planned test run of staging did not happen/.test(t))); await new Promise((x) => setTimeout(x, 11_000)); assert.equal(heard.filter((t) => /did not happen/.test(t)).length, 2, "once for each: the night run and the one after the release");
  // A computer that is not ready does not try. The reason is told instead.
  await api("POST", "tests/ready", key, { capabilities: { browser: false } }); heard.length = 0; await live("staging", B); const miss = (await runs("deploy")).find((x: any) => x.state === "lost"); assert.match(miss.said, /no browser works there/); await until("the reason", () => heard.some((t) => /no browser works there/.test(t))); await api("POST", "tests/ready", key, { capabilities: {} });
  for (const p of (await tests()).plans) await ali.browser.raw("DELETE", `tests/plans/${p.id}`); for (const x of (await tests()).runs.filter((x: any) => ["waiting", "asked"].includes(x.state))) await ali.browser.post(`tests/${x.number}/cancel`);
});
test("alerts: only what is new, only the areas and places somebody chose", async () => {
  await ali.browser.raw("PUT", "alerts", { events: { on: ["test.new_failure", "test.works_again", "production.error_spike"], areas: ["Checkout"], targets: ["staging"], digest: { hour: 8, tz: "Europe/Berlin" } } }); await assert.rejects(ali.browser.raw("PUT", "alerts", { events: { on: ["x"] } }), /no event/); heard.length = 0;
  const bad = (more: object[] = []) => report({ passed: 1, failed: 1 + more.length, target: "staging", problems: [{ key: "co/a", title: "Total is wrong <!here>", area: "Checkout" }, ...more] });
  await bad([{ key: "ad/a", title: "Admin is slow", area: "Admin" }]); await until("the news", () => heard.length); assert.match(heard[0]!, /A test began to fail on staging\. Checkout: Total is wrong &lt;!here&gt;/); assert.ok(!heard[0]!.includes("Admin"));
  await bad(); await new Promise((r) => setTimeout(r, 800)); assert.equal(heard.length, 1, "an open problem is no news"); await report({ passed: 5, failed: 0, target: "staging" }); await until("the good news", () => heard.length === 2); assert.match(heard[1]!, /works again on staging/);
  for (let i = 0; i < 24; i++) await api("POST", "errors", ci, { message: `Boom ${i}` }); await until("the spike", () => heard.some((t) => /errors came in within 10 minutes/.test(t))); assert.equal(heard.length, 3, "told once");
  assert.ok(Number(w.db.sql("SELECT digest_next FROM alerts").trim()) > Date.now()); w.db.sql("UPDATE alerts SET digest_next = now_ms() - 1"); await until("the digest", () => heard.some((t) => /test runs in the last day/.test(t)));
});
test("numbers: two agents never get the same migration", async () => {
  write(ali.root, { "services/api/migrations/0041_orders.sql": "SELECT 1;\n" }); const { pass } = await import("./helpers.ts"); await ali.ws.publish("Orders", pass);
  const ask = (what: string, k = agent) => use("reserve", { kind: "migration", scope: "services/api", what }, k), other = (await ali.browser.post("tokens", { name: "Codex", scopes: ["requests"] })).token;
  const got = await Promise.all([ask("a"), ask("b", other), ask("c"), ask("d", other)]); assert.deepEqual(got.map((g) => g.v.number).sort(), [42, 43, 44, 45], got.map((g) => g.text).join()); assert.equal((await use("reserve", { kind: "error code", above: 900 })).v.number, 901);
  const mine = got[0]!.v.number, theirs = got[1]!.v.number; assert.ok(!(await use("reserve", { kind: "migration", scope: "services/api", release: theirs })).ok, "only its holder gives it back"); assert.ok((await use("reserve", { kind: "migration", scope: "services/api", release: mine })).ok);
  assert.equal((await ask("e")).v.number, mine === 45 ? 45 : 46, "a gap stays, so the order never breaks"); const l = await sara.browser.get("reservations"); assert.ok(l.some((r: any) => r.n === theirs && r.user === "Ali" && r.app === "Codex")); await ali.browser.post("reservations/release", { kind: "error code", number: 901 });
  // Taken for a request that is cancelled, it is free again.
  const q = await sara.browser.post("requests", { title: "New table", need: "One more", to: "Ali" }), n = (await use("reserve", { kind: "error code", request: q.id })).v.number; await sara.browser.post(`requests/${q.id}/cancel`); assert.equal((await use("reserve", { kind: "error code" })).v.number, n);
});
test("two people who change the same call from two files hear of each other", async () => {
  await use("start_work", { what: "New order fields", routes: ["POST /orders/{id}"] }, agent); const key2 = (await ali.browser.post("tokens", { name: "Cursor", scopes: ["requests"] })).token;
  const r = (await use("start_work", { what: "Order page", routes: ["post /orders/:order"] }, key2)).v; assert.deepEqual(r.teammates_close_to_this[0].same_calls, ["POST /orders/{}"]); assert.match(r.next, /changing the same call/); assert.equal((await use("start_work", { what: "Else", routes: ["GET /orders/{id}"] }, key2)).v.teammates_close_to_this.length, 0);
});
test("a request can wait for another to be merged, and live on staging", async () => {
  const ask = (title: string, more = {}) => use("ask_teammate", { title, need: "Please", to: "Ali", ...more }), first = (await ask("API")).v.id; assert.match((await ask("x", { after: [{ request: 999 }] })).text, /no request #999/); assert.match((await ask("x", { after: [{ request: first, state: "soon" }] })).text, /deployed:staging/);
  const merged = (await ask("Page", { after: [{ request: first }] })).v, there = (await ask("App", { after: [{ request: first, state: "deployed:staging" }], example_calls: undefined, contract: [{ name: "a", method: "GET", path: "/a", expect: { status: 200 } }] })).v; assert.equal(merged.state, "waiting"); assert.equal(merged.waiting_on, `#${first}`); assert.match((await use("request_status", { id: there.id })).v.waiting_for, new RegExp(`#${first} to be live on staging`)); assert.equal((await ali.browser.get(`requests/${there.id}`)).contract.length, 1, "contract is the same as example_calls");
  await assert.rejects(ali.browser.post(`requests/${merged.id}/approve`), /waiting/);
  w.db.sql(`UPDATE requests SET state = 'accepted', version = 1 WHERE number = ${first} AND project_id = '${w.project}'`); await live("elsewhere", A); assert.equal((await ali.browser.get(`requests/${merged.id}`)).state, "pending", "now a person approves it"); assert.equal((await ali.browser.get(`requests/${there.id}`)).state, "waiting");
  assert.equal((await api("POST", "deploys", ci, { place: "staging", version: 1 })).status, 200); assert.equal((await ali.browser.get(`requests/${there.id}`)).state, "pending");
});
test("a freeze: agents hear it, and cannot order a release until it ends", async () => {
  await ali.browser.raw("PUT", `/projects/${w.project}`, { freezes: [{ place: "Production", from: "00:00", to: "23:59", tz: "UTC", why: "Dinner service" }] }).catch((e: Error) => assert.fail(e.message)); await assert.rejects(ali.browser.raw("PUT", `/projects/${w.project}`, { freezes: [{ place: "production", from: "7 pm", to: "23:00" }] }), /19:00/);
  await ali.browser.raw("PUT", "agent", { }).catch(() => {}); const c = (await use("get_context", { task: "anything" })).v; assert.match(c.frozen_now[0].say, /production is frozen until 23:59/); assert.equal((await use("production_status", {})).v.frozen[0].why, "Dinner service");
  const has = w.db.sql(`SELECT count(*) FROM agents WHERE project_id = '${w.project}'`).trim() !== "0", order = (title: string, more = {}) => use("give_command", { title, task: "Do it", ...more });
  assert.match((await order("Deploy the API to production")).text, /frozen until 23:59.*Dinner service/s); assert.match((await order("Go live", { releases_to: "production" })).text, /frozen/); const other = await order("Fix the menu"); assert.ok(has ? other.ok : /no server agent yet/.test(other.text), other.text);
  await ali.browser.raw("PUT", `/projects/${w.project}`, { freezes: [] }); assert.equal((await use("get_context", { task: "anything" })).v.frozen_now, undefined);
});

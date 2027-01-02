import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { tame } from "../src/tester.ts";
import { until, world } from "./helpers.ts";

const cli = fileURLToPath(new URL("../src/cli.ts", import.meta.url)), SHA = "ab12cd34ef56ab12cd34ef56ab12cd34ef56ab12";
let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, reader: any, key = "", agent = "", pc: any, post: any; const mails: any[] = [];
before(async () => {
  post = createServer((q, r) => { let t = ""; q.on("data", (d) => (t += d)).on("end", () => { mails.push(JSON.parse(t)); r.writeHead(200, { "content-type": "application/json" }).end('{"id":"1"}'); }); }); await new Promise<void>((r) => post.listen(0, "127.0.0.1", () => r()));
  w = await world({ RESEND_KEY: "mail-key", MAIL_FROM: "Counterpart <hello@counter-part.org>", MAIL_API: `http://127.0.0.1:${(post.address() as any).port}`, CALL_PRIVATE: "1", SERVER_KEY: "a-test-key-that-is-long-enough-0123456789" }); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); reader = await w.person("Rita", "", { role: "read" });
  // The team that asked for this keeps its code on its own computers.
  await ali.browser.raw("PUT", `/projects/${w.project}`, { mode: "notes" });
  const made = await ali.browser.post("testers", { name: "Test PC", hours: 26, mail: false }); key = made.token;
  agent = (await sara.browser.post("tokens", { name: "Claude Code", scopes: ["requests", "notes"] })).token;
});
after(() => { post.close(); return w.end(); });
const rpc = async (method: string, params: unknown, k: string) => { const r = await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${k}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) }); return { status: r.status, out: (await r.json().catch(() => ({}))).result as any }; };
const use = async (name: string, args: unknown, k: string) => { const r = await rpc("tools/call", { name, arguments: args }, k); return { ok: r.status === 200 && !r.out.isError, v: r.out?.structuredContent, text: r.out?.content?.[0]?.text ?? "" }; };
const api = (method: string, path: string, k: string, body?: unknown) => fetch(`${w.url}/api/projects/${w.project}/${path}`, { method, headers: { authorization: `Bearer ${k}`, "content-type": "application/json" }, ...(body ? { body: JSON.stringify(body) } : {}) });
const one = async () => (await ali.browser.get("tests")).computers.find((c: any) => c.name === "Test PC");

test("a test computer writes notes and results under its own name, and can do nothing else", async () => {
  const names = (await rpc("tools/list", {}, key)).out.tools.map((t: any) => t.name).sort(); assert.deepEqual(names, ["fetch", "get_context", "next_test", "project_brief", "read_note", "read_sheet", "report_tests", "search", "test_runs", "write_note", "write_rows"]);
  const others = (await rpc("tools/list", {}, agent)).out.tools.map((t: any) => t.name); assert.ok(others.includes("ask_for_tests") && others.includes("test_runs") && !others.includes("report_tests") && !others.includes("next_test"));
  assert.match((await rpc("initialize", { protocolVersion: "2025-11-25" }, key)).out.instructions, /You are connected as a test computer/);
  assert.ok((await use("write_note", { title: "Nightly run", body: "All roles were used." }, key)).ok);
  const n = (await ali.browser.get("notes")).find((x: any) => x.title === "Nightly run"); assert.equal(n.author, "Test PC"); assert.equal(n.tester, true); assert.equal(n.app, null);
  assert.ok((await use("write_note", { title: "Nightly run", body: "And again.", mode: "add" }, key)).ok);
  await sara.browser.post("notes", { title: "Sara's note", kind: "note", body: "Mine" }); const no = await use("write_note", { title: "Sara's note", body: "x", mode: "add" }, key); assert.ok(!no.ok); assert.match(no.text, /only its own notes/);
  const d = await use("write_note", { title: "Ship on Friday", body: "Because", kind: "decision" }, key); assert.match(d.v.next, /proposal/);
  for (const [t, a] of [["ask_teammate", { title: "x", need: "y" }], ["give_command", { title: "x", task: "y" }], ["ask_for_tests", {}], ["start_work", { what: "x" }], ["save_chat", { title: "x", text: "y" }]] as const) { const r = await use(t, a, key); assert.ok(!r.ok, t); }
  for (const [m, p, b] of [["GET", "requests"], ["POST", "requests", { title: "x", need: "y" }], ["GET", "versions"], ["POST", "chats", { source: "a", agent: "b", title: "c", lines: [{ who: "agent", text: "x" }] }], ["POST", "intent", { what: "x" }], ["POST", "tests/ask", {}], ["POST", "tokens", { name: "x", scopes: ["notes"] }], ["POST", "testers", { name: "Two" }], ["GET", "secrets"], ["DELETE", "notes/1"]] as const) assert.equal((await api(m, p, key, b)).status, 403, `${m} ${p}`);
  // Nobody else can write a result, and it counts as neither a person nor a builder.
  assert.equal((await api("POST", "tests", agent, { passed: 1, failed: 0 })).status, 403); assert.ok(!(await use("report_tests", { passed: 1, failed: 0 }, agent)).ok);
  const m = (await ali.browser.get("brief")).members.find((x: any) => x.name === "Test PC"); assert.equal(m.tester, true); assert.equal(m.robot, false); assert.equal(m.role, "read");
  await assert.rejects(ali.browser.raw("PUT", `members/${m.id}`, { role: "admin" }), /test computer/);
  await assert.rejects(ali.browser.post("testers", { name: "sara" }), /already has that name/); await assert.rejects(sara.browser.post("testers", { name: "Mine" }), /does not allow/);
});
test("runs become a history: what is new, what is still broken, and what works again", async () => {
  const pay = { title: "Pay button does nothing after 2 tries", area: "Checkout", files: ["web/src/checkout/pay.tsx:41"], detail: `As a customer: opened the cart, pressed Pay. Nothing happened. Key: sk_live_${"a1B2".repeat(8)}`, note: "Nightly run" };
  const first = await use("report_tests", { commit: SHA, passed: 40, failed: 1, blocked: 1, minutes: 30, agent: "Claude Code", summary: "Every role.", problems: [pay, { title: "Cannot open the admin app", blocked: true, area: "Admin" }] }, key); assert.ok(first.ok, first.text); assert.equal(first.v.result, "failed"); assert.deepEqual(first.v.new_problems, [pay.title]);
  const second = await use("report_tests", { commit: SHA, passed: 41, failed: 2, problems: [{ ...pay, title: "Pay button does nothing after 5 tries" }, { title: "Logo is too large", area: "Home" }] }, key); assert.deepEqual(second.v.new_problems, ["Logo is too large"]);
  const r = await ali.browser.get(`tests/${first.v.number}`); assert.equal(r.computer, "Test PC"); assert.equal(r.app, "Claude Code"); assert.equal(r.problems[0].noteTitle, "Nightly run"); assert.ok(!JSON.stringify(r).includes("sk_live_a1B2"), "keys are blanked"); assert.ok(r.finished - r.started > 29 * 60_000);
  assert.equal((await ali.browser.get(`tests/${second.v.number}`)).problems[0].before, 1);
  // A run of one part, on the same branch, does not clear the rest. It says what it saw working.
  await use("report_tests", { passed: 3, failed: 0, partial: true, works_again: ["logo is too large"] }, key); let b = (await ali.browser.get("tests")).broken; assert.deepEqual(b.map((q: any) => q.title), ["Pay button does nothing after 5 tries"]);
  // Another branch is a history of its own.
  await use("report_tests", { branch: "new-login", passed: 1, failed: 1, problems: [{ title: "Login loops", area: "Login" }] }, key); b = (await ali.browser.get("tests")).broken; assert.deepEqual(b.map((q: any) => q.lane), ["", "new-login"]);
  for (const bad of [{}, { passed: -1 }, { passed: 1, commit: "zz" }, { passed: 1, url: "javascript:alert(1)" }, { passed: 1, branch: "a;b" }, { passed: 1, problems: [{ detail: "x" }] }, { passed: 1, problems: [{ title: "x", link: "javascript:x" }] }]) assert.equal((await api("POST", "tests", key, bad)).status, 400, JSON.stringify(bad));
});
test("a developer's agent hears what is broken before it changes that part", async () => {
  const hear = async (a: object) => (await use("get_context", a, agent)).v.broken_on_last_test_run.map((q: any) => q.problem);
  assert.deepEqual(await hear({ task: "Make the checkout page faster" }), ["Pay button does nothing after 5 tries"]);
  assert.deepEqual(await hear({ task: "Tidy up", files: ["web/src/checkout/pay.tsx"] }), ["Pay button does nothing after 5 tries"]);
  assert.deepEqual(await hear({ task: "Change the login form" }), ["Login loops"]);
  assert.deepEqual(await hear({ task: "Write the yearly report", files: ["docs/report.md"] }), []);
  const q = (await use("get_context", { task: "Checkout" }, agent)).v.broken_on_last_test_run[0]; assert.equal(q.commit, SHA); assert.equal(q.on, "the main branch"); assert.match(q.open_it, /\/tests\/\d+$/);
  assert.equal((await use("project_brief", {}, agent)).v.last_test_run.failed, 2);
  // A person can close one, and a later run opens it again.
  const run = (await ali.browser.get("tests")).broken[0]; await ali.browser.post(`tests/${run.run}/solved`, { key: run.key }); assert.deepEqual(await hear({ task: "Checkout" }), []);
  await use("report_tests", { passed: 41, failed: 1, problems: [{ title: "Pay button does nothing after 9 tries", area: "Checkout" }] }, key); assert.equal((await hear({ task: "Checkout" })).length, 1);
  await use("report_tests", { passed: 42, failed: 0 }, key); assert.deepEqual(await hear({ task: "Checkout" }), []);
  const last = (await ali.browser.get("tests")).runs.find((r: any) => r.passed === 42); assert.deepEqual((await ali.browser.get(`tests/${last.number}`)).fixed, ["Pay button does nothing after 9 tries"]);
});
test("asking for a run: an agent's wish waits for a person, and the result comes back as a record", async () => {
  const a = await use("ask_for_tests", { pull: 7, what: "Only the login" }, agent); assert.ok(a.ok, a.text); assert.equal(a.v.state, "waiting"); assert.equal((await use("ask_for_tests", { pull: 7, what: "Only the login" }, agent)).v.number, a.v.number, "asked twice, in line once");
  assert.equal((await use("next_test", {}, key)).v.run, null); assert.equal((await api("POST", `tests/${a.v.number}/approve`, agent, {})).status, 403); await assert.rejects(reader.browser.post(`tests/${a.v.number}/approve`), /does not allow/); await assert.rejects(reader.browser.post("tests/ask"), /does not allow/);
  await sara.browser.post(`tests/${a.v.number}/approve`); const job = (await use("next_test", {}, key)).v; assert.equal(job.run, a.v.number); assert.equal(job.pull, 7); assert.equal(job.what, "Only the login");
  const wait = use("test_runs", { id: a.v.number, wait_seconds: 20 }, agent); await use("report_tests", { run: job.run, commit: SHA, passed: 5, failed: 0 }, key); const got = (await wait).v; assert.equal(got.result, "passed"); assert.equal(got.on, "#7"); assert.equal(got.only_a_part, true);
  assert.match((await use("report_tests", { run: job.run, passed: 5, failed: 0 }, key)).text, /already has its result/);
  const c = await one(); await ali.browser.raw("PUT", `testers/${c.id}`, { name: "Test PC", hours: 26, mail: false, agentsAsk: true }); const free = await use("ask_for_tests", { branch: "main" }, agent); assert.equal(free.v.state, "asked"); await ali.browser.post(`tests/${free.v.number}/cancel`);
  for (const branch of ["-x", "a b", "a;rm", "$(x)"]) assert.ok(!(await use("ask_for_tests", { branch }, agent)).ok, branch);
  assert.match((await use("ask_for_tests", { computer: "Nobody" }, agent)).text, /no test computer called/);
});
test("the program on the test computer runs the team's own command, and sends only the result", async () => {
  const dir = join(w.dir, "pc"); mkdirSync(dir, { recursive: true }); assert.equal(tame('a" & del %PATH% `x`\n$(y)'), "a del PATH x y");
  writeFileSync(join(dir, "check.mjs"), `import { writeFileSync } from "node:fs"; const e = process.env; console.log("SECRET SOURCE LINE");
if (e.COUNTERPART_BRANCH === "slow") await new Promise((r) => setTimeout(r, 60000));
if (e.COUNTERPART_BRANCH === "crash") process.exit(3);
writeFileSync(e.COUNTERPART_RESULT, JSON.stringify({ commit: "${SHA}", passed: 7, failed: 1, summary: "Asked: " + e.COUNTERPART_ASKED, problems: [{ title: "Broken on " + e.COUNTERPART_BRANCH }] }));`);
  let out = ""; const env = { ...process.env, COUNTERPART_PROJECT: `${w.url}/${w.org}/shop`, COUNTERPART_TOKEN: key }; pc = spawn(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "tester", "--run", "node check.mjs", "--minutes", "5"], { cwd: dir, env, windowsHide: true }); for (const s of [pc.stdout, pc.stderr]) s.on("data", (d: Buffer) => (out += d));
  const done = (n: number) => until(`run ${n}`, async () => { const r = await ali.browser.get(`tests/${n}`); return !["asked", "running"].includes(r.state) && r; });
  try {
    await until("the program", () => /waits for test runs/.test(out)); assert.ok((await one()).online);
    const a = await sara.browser.post("tests/ask", { branch: "feature/pay", what: "Look at \"pay\" & more" }), r = await done(a.number); assert.equal(r.state, "done"); assert.equal(r.failed, 1); assert.equal(r.summary, "Asked: Look at pay more"); assert.equal(r.problems[0].title, "Broken on feature/pay"); assert.equal(r.askedBy, "Sara");
    const b = await sara.browser.post("tests/ask", { branch: "crash" }), lost = await done(b.number); assert.equal(lost.state, "lost"); assert.match(lost.said, /ended with an error/); assert.ok(!JSON.stringify(await ali.browser.get("tests")).includes("SECRET SOURCE"));
    const c = await sara.browser.post("tests/ask", { branch: "slow" }); await until("it runs", async () => (await ali.browser.get(`tests/${c.number}`)).state === "running"); await sara.browser.post(`tests/${c.number}/cancel`); await until("it stops", () => /was cancelled/.test(out));
    const d = await sara.browser.post("tests/ask", { branch: "after" }); assert.equal((await done(d.number)).state, "done", "the next one starts at once");
  } finally { pc.kill(); }
  writeFileSync(join(dir, "mine.json"), JSON.stringify({ passed: 9, failed: 0 })); const sent = spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "tester", "report", "mine.json"], { cwd: dir, env, encoding: "utf8", windowsHide: true }); assert.match(sent.stdout, /Run \d+: passed/, sent.stderr);
});
test("a test computer that falls silent is missed once, and its return is told too", async () => {
  const heard: string[] = [], hook = createServer((q, s) => { let t = ""; q.on("data", (d) => (t += d)).on("end", () => { heard.push(JSON.parse(t).text); s.end("ok"); }); }); await new Promise<void>((r) => hook.listen(0, "127.0.0.1", () => r()));
  try {
    await ali.browser.raw("PUT", "alerts", { hook: `http://127.0.0.1:${(hook.address() as any).port}/x` }); heard.length = 0; const old = (h: number) => w.db.sql(`UPDATE testers SET wrote = now_ms() - ${h} * 3600000::bigint`);
    old(25); await new Promise((r) => setTimeout(r, 11_000)); assert.equal((await one()).quiet, null); assert.equal(heard.length, 0);
    old(27); await until("the alert", () => heard.length > 0); assert.match(heard[0]!, /Shop: The test computer "Test PC" has not written anything for 26 hours\. .*\/tests$/s); assert.ok((await one()).quiet);
    await new Promise((r) => setTimeout(r, 11_000)); assert.equal(heard.length, 1, "told once");
    await use("report_tests", { passed: 1, failed: 0 }, key); await until("the good news", () => heard.length > 1); assert.match(heard[1]!, /writes again/); assert.equal((await one()).quiet, null);
    // By email too, if the admin left that on. It goes to people, never to the computer itself.
    assert.equal(mails.length, 0); const c = await one(); await ali.browser.raw("PUT", `testers/${c.id}`, { name: "Test PC", hours: 26, mail: true }); old(27); const m = await until("the email", () => mails[0]);
    assert.equal(m.subject, "Test PC has gone quiet in Shop"); assert.match(m.text, /has not written anything for 26 hours/); assert.ok(m.text.includes("/shop/tests")); assert.ok(!JSON.stringify(mails.map((x) => x.to)).includes("robot")); assert.equal(mails.length, 1, "only the admin");
  } finally { hook.close(); }
});
test("a new key ends the old one, and removing the computer keeps what it wrote", async () => {
  const c = await one(), next = (await ali.browser.post(`testers/${c.id}/key`)).token; assert.equal((await rpc("tools/list", {}, key)).status, 401); assert.equal((await rpc("tools/list", {}, next)).status, 200);
  await ali.browser.raw("DELETE", `testers/${c.id}`); assert.equal((await rpc("tools/list", {}, next)).status, 401); const n = (await ali.browser.get("notes")).find((x: any) => x.title === "Nightly run"); assert.equal(n.author, "Test PC"); assert.equal(n.tester, true); assert.ok(!(await ali.browser.get("brief")).members.some((m: any) => m.name === "Test PC")); assert.deepEqual((await ali.browser.get("tests")).broken, []); assert.ok((await ali.browser.get("tests")).runs.length > 5);
});

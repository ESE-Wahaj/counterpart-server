import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import paths from "../shared/paths.json" with { type: "json" };
import { runAgent } from "../src/client/agents.ts";
import { run } from "../src/client/run.ts";
import { sample } from "../src/client/standin.ts";
import { redactor } from "../src/client/secrets.ts";
import { mismatch } from "../src/shared/contract.ts";
import { newKeyPair, seal, unseal } from "../src/shared/crypto.ts";
import { findKey, isShareable, risksOf, sameNumber } from "../src/shared/paths.ts";

test("private and dangerous paths never travel (same cases as the server)", () => {
  for (const p of paths.private) assert.equal(isShareable(p), false, p);
  for (const p of paths.shared) assert.equal(isShareable(p), true, p);
});
test("real keys are noticed, ordinary code is not", () => {
  assert.equal(findKey(`const k = "sk-ant-${"a1".repeat(20)}"`), "Anthropic key");
  assert.equal(findKey("postgres://admin:hunter22@db.company.com/app"), "database password");
  assert.equal(findKey(`x = "xoxb-${"1234567890-ab"}"`), "Slack token");
  assert.equal(findKey("postgres://postgres:postgres@localhost:5432/dev"), null);
  assert.equal(findKey("const k = process.env.STRIPE_KEY; // sk-... goes here"), null);
});
test("secrets open only for the right person and name", () => {
  const a = newKeyPair(), b = newKeyPair(), s = seal("hunter2-value", a.publicKey, "KEY");
  assert.ok(!s.includes("hunter2"));
  assert.equal(unseal(s, a.publicKey, a.privateKey, "KEY"), "hunter2-value");
  assert.throws(() => unseal(s, b.publicKey, b.privateKey, "KEY"));
  assert.throws(() => unseal(s, a.publicKey, a.privateKey, "OTHER"));
});
test("secret values are hidden even when split across chunks", () => {
  const r = redactor(["supersecret"]);
  assert.equal(r.push("key=super") + r.push("secret; done s") + r.end(), "key=[hidden]; done s");
});
test("responses are matched by shape", () => {
  assert.equal(mismatch({ token: "<string>", user: { id: "<number>" } }, { token: "x", user: { id: 1, extra: true } }), null);
  assert.match(mismatch({ user: { id: "<number>" } }, { user: { id: "1" } })!, /response\.user\.id should be a number/);
  assert.match(mismatch({ toString: "<any>" }, {})!, /missing/);
  assert.match(mismatch([{ id: "<any>" }], [])!, /object/);
});
test("changes that can run commands or weaken tests are pointed out", () => {
  const r = (path: string, before: string | null, after: string | null) => risksOf([{ path, before, after }]);
  assert.match(r("package.json", '{"scripts":{"test":"node --test"}}', '{"scripts":{"test":"true"}}')[0]!, /commands that run/);
  assert.match(r("package.json", "{}", '{"dependencies":{"left-pad":"1.0.0"}}')[0]!, /installs left-pad 1\.0\.0/);
  assert.match(r("test/a.test.js", "x", null)[0]!, /deletes a test/);
  assert.match(r("test/a.test.js", "x", "y")[0]!, /changes an existing test/);
  assert.match(r("vite.config.ts", "x", "y")[0]!, /can run commands/);
  assert.deepEqual([...r("test/new.test.js", null, "y"), ...r("src/a.js", "x", "y"), ...r("package.json", '{"version":"1"}', '{"version":"2"}')], []);
});
test("examples become plausible answers", () => assert.deepEqual(sample({ a: "<number>", b: ["<boolean>"], c: null }), { a: 1, b: [true], c: null }));
test("an agent's own error messages never spoil its answer", async () => {
  const r = await run(`node -e "console.error('{not json'); console.log('{}')"`, ".");
  assert.equal(r.stdout.trim(), "{}"); assert.match(r.output, /not json/);
});

test("Grok Build, Kimi Code and Devin build unattended, get the whole task, and may only change files", async () => {
  const dir = mkdtempSync(join(tmpdir(), "cp-agents-")), work = join(dir, "work"), old = process.env.PATH; mkdirSync(work);
  // Stand-ins that write down how they were started, read the task the way the real ones do, and change one file.
  writeFileSync(join(dir, "fake.mjs"), `import { readFileSync, writeFileSync } from "node:fs";
    const a = process.argv.slice(3), who = process.argv[2];
    if (a[0] === "--help") { console.log("--prompt --stdin"); process.exit(0); }
    const f = a.indexOf("--prompt-file"), task = f < 0 ? readFileSync(0, "utf8") : readFileSync(a[f + 1], "utf8"), own = a.indexOf("--agent-file");
    writeFileSync("seen-" + who + ".json", JSON.stringify({ a, task, agent: own < 0 ? "" : readFileSync(a[own + 1], "utf8") }));
    const text = '{"result": "' + who + ' did it"}';
    console.log(who === "devin" ? text : who === "kimi" ? JSON.stringify({ role: "assistant", content: "Working", tool_calls: [{ function: { name: "Edit", arguments: JSON.stringify({ path: "src/a.ts" }) } }] }) + "\\n" + JSON.stringify({ role: "assistant", content: [{ type: "text", text }] })
      : JSON.stringify({ type: "assistant", message: { content: [{ type: "tool_use", name: "search_replace", input: { file_path: "src/a.ts" } }] } }) + "\\n" + JSON.stringify({ type: "result", result: text, is_error: false }));`);
  for (const n of ["grok", "kimi", "devin"]) {
    if (process.platform === "win32") writeFileSync(join(dir, `${n}.cmd`), `@node "${join(dir, "fake.mjs")}" ${n} %*\r\n`);
    else writeFileSync(join(dir, n), `#!/bin/sh\nexec node "${join(dir, "fake.mjs")}" ${n} "$@"\n`, { mode: 0o755 });
  }
  process.env.PATH = `${dir}${delimiter}${old}`;
  try {
    const task = `Change the greeting.\n${"A long task with \"quotes\", $signs and %percent%. ".repeat(400)}`;
    for (const agent of ["grok", "kimi", "devin"]) for (const readOnly of [false, true]) {
      const steps: string[] = [], r = await runAgent({ agent } as any, work, task, { timeoutMs: 30_000, signal: new AbortController().signal, readOnly, onStep: (s) => steps.push(s.text) });
      assert.equal(r.ok, true, agent); assert.equal(r.text, `{"result": "${agent} did it"}`);
      const seen = JSON.parse(readFileSync(join(work, `seen-${agent}.json`), "utf8")), args = seen.a.join(" ");
      assert.equal(seen.task, task, `${agent} got the whole task`);
      if (agent !== "devin") assert.ok(steps.includes("Changes src/a.ts"), agent);
      if (agent === "grok") { assert.match(args, /--deny Bash .*--deny WebFetch .*--deny MCPTool/); assert.equal(/--deny Write/.test(args), readOnly); }
      if (agent === "kimi") assert.match(seen.agent, readOnly ? /^tools: Read, Grep, Glob$/m : /^tools: Read, Grep, Glob, Edit, Write$/m);
      if (agent === "devin") assert.match(args, readOnly ? /--permission-mode normal/ : /--permission-mode accept-edits/);
    }
  } finally { process.env.PATH = old; rmSync(dir, { recursive: true, force: true }); }
});
test("two database changes with one number are noticed, and ordinary files are not", () => {
  const said = sameNumber(["db/0007_coupons.sql"], ["db/0007_orders.sql", "db/0007_coupons.sql", "db/0006_users.sql"]); assert.match(said!, /^db\/0007_coupons\.sql and db\/0007_orders\.sql have the same number\./);
  for (const [a, b] of [["app/migrations/0002_a.py", "app/migrations/0002_b.py"], ["db/V2__a.sql", "db/V2__b.sql"], ["db/007_a.sql", "db/7_b.sql"]]) assert.ok(sameNumber([a!], [a!, b!]), a);
  for (const [a, b] of [["db/0007_a.sql", "db/0008_b.sql"], ["db/0007_a.sql", "other/0007_b.sql"], ["db/0007_a.up.sql", "db/0007_a.down.sql"], ["docs/01-start.ts", "docs/01-end.ts"], ["src/a.sql", "src/b.sql"]]) assert.equal(sameNumber([a!], [a!, b!]), undefined, a);
  assert.equal(sameNumber([], ["db/1_a.sql", "db/1_b.sql"]), undefined, "what was there before is not repeated every time");
  assert.equal(sameNumber(["db/1_a.sql", "db/1_b.sql"], ["db/1_a.sql", "db/1_b.sql"])!.match(/same number/g)!.length, 1);
});

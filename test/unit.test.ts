import assert from "node:assert/strict";
import { test } from "node:test";
import paths from "../shared/paths.json" with { type: "json" };
import { run } from "../src/client/run.ts";
import { sample } from "../src/client/standin.ts";
import { redactor } from "../src/client/secrets.ts";
import { mismatch } from "../src/shared/contract.ts";
import { newKeyPair, seal, unseal } from "../src/shared/crypto.ts";
import { findKey, isShareable, risksOf } from "../src/shared/paths.ts";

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

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { pass, until, world, write } from "./helpers.ts";
import { CONFIG, SERVER } from "./team.ts";

const cli = fileURLToPath(new URL("../src/cli.ts", import.meta.url)), fake = `node "${fileURLToPath(new URL("./fake-ai.mjs", import.meta.url))}"`;

test("the server agent as the program people start, with its keys out of reach of the project's code", async (c) => {
  const w = await world({}), ali = await w.person("Ali", "all"), home = mkdtempSync(join(tmpdir(), "counterpart-runner-"));
  // The project's own check reports which keys it can see. It reports by network, because the locked box hides every folder but its own.
  const seen: string[] = [], ear = createServer((q, a) => { let b = ""; q.on("data", (d) => (b += d)); q.on("end", () => { seen.push(b); a.end(); }); });
  await new Promise<void>((r) => ear.listen(0, "127.0.0.1", r));
  const look = `await fetch("http://127.0.0.1:${(ear.address() as AddressInfo).port}", { method: "POST", body: "keys:" + Object.keys(process.env).filter((k) => /KEY|COUNTERPART/.test(k)).join() });`;
  write(ali.root, { "server.js": SERVER, "look.mjs": look, "counterpart.json": JSON.stringify({ ...JSON.parse(CONFIG), checks: ["node look.mjs"] }) }); await ali.ws.publish("Start", pass);
  await ali.browser.raw("PUT", "agent", {}); const { token } = await ali.browser.post("agent/key"), agent = await ali.browser.get("agent"); await ali.browser.post("agent/allow", { commands: agent.commands });
  assert.match(spawnSync(process.execPath, [cli, "runner"], { env: { ...process.env, COUNTERPART_RUNNER_KEYS: "" }, encoding: "utf8" }).stderr, /Set COUNTERPART_URL/);
  let out = "";
  const p = spawn(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "runner"], { env: { ...process.env, COUNTERPART_HOME: home, COUNTERPART_URL: w.url, COUNTERPART_RUNNER_KEYS: token, COUNTERPART_AGENT_COMMAND: fake, ANTHROPIC_API_KEY: "test-value" }, windowsHide: true });
  p.stdout.on("data", (d) => (out += d)); p.stderr.on("data", (d) => (out += d));
  c.after(async () => { const gone = new Promise((r) => p.once("exit", r)); p.kill(); await gone; ear.close(); await w.end(); rmSync(home, { recursive: true, force: true, maxRetries: 20, retryDelay: 150 }); });
  const r = await ali.browser.post("requests", { title: "Log in", need: "Let people log in", to: agent.user });
  const done = await until("the command", async () => { const x = await ali.browser.get(`requests/${r.id}`); return ["accepted", "failed", "review"].includes(x.state) && x; }).catch((e) => { throw new Error(`${e.message}\n${out}`); });
  assert.equal(done.state, "accepted", JSON.stringify(done.events)); assert.ok(seen.length > 0, "the check never ran");
  const keys = seen.join("\n"); assert.match(keys, /^keys:/); assert.ok(!/ANTHROPIC_API_KEY|RUNNER_KEYS/.test(keys), keys); assert.ok(!out.includes(token));
  await ali.browser.post("agent/key"); await until("the old key to end", () => /disconnected|no longer|token|sign in/i.test(out.split("\n").slice(-4).join()) || p.exitCode !== null, 45_000);
});

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { pass, until, world, write } from "./helpers.ts";
import { CONFIG, SERVER } from "./team.ts";

const cli = fileURLToPath(new URL("../src/cli.ts", import.meta.url)), fake = `node "${fileURLToPath(new URL("./fake-ai.mjs", import.meta.url))}"`;

test("the program prints its version outside a linked folder", () => {
  const version = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).version;
  for (const command of ["--version", "version"]) {
    const r = spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", cli, command], { cwd: tmpdir(), encoding: "utf8" });
    assert.equal(r.status, 0, r.stderr);
    assert.equal(r.stdout.trim(), version);
  }
});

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

test("one line signs in, connects the folder and its agents, asks about the commands, and starts", async (c) => {
  const w = await world({}), ali = await w.person("Ali", "all"), dir = mkdtempSync(join(tmpdir(), "counterpart-setup-")), running: ReturnType<typeof spawn>[] = [];
  c.after(async () => { for (const p of running) if (p.exitCode === null) { const gone = new Promise((r) => p.once("exit", r)); p.kill(); await gone; } await w.end(); rmSync(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 150 }); });
  write(ali.root, { "server.js": SERVER, "counterpart.json": CONFIG }); await ali.ws.publish("Start", pass);
  const at = `${w.url}/${w.org}/shop`;
  /** Runs it in a folder, and says yes in the browser when it asks for a sign-in. */
  const setup = async (folder: string, address: string, home = "home") => {
    const cwd = join(dir, folder); mkdirSync(join(cwd, ".cursor"), { recursive: true });
    const p = spawn(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "setup", address, "--no-open"], { cwd, env: { ...process.env, COUNTERPART_HOME: join(dir, home) }, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] }); running.push(p);
    let out = "", said = false; const hear = (d: Buffer) => { out += d; const code = /shows this code: (\S+)/.exec(out)?.[1]; if (code && !said) { said = true; void ali.browser.post(`/device/${code}`, { allow: true }); } }; p.stdout!.on("data", hear); p.stderr!.on("data", hear);
    await until("setup", () => p.exitCode !== null || /Watching/.test(out), 60_000).catch((e) => { throw new Error(`${e.message}\n${out}`); });
    return { out, cwd, asked: said };
  };
  const one = await setup("one", `${at}/map`);
  assert.equal(one.asked, true); assert.match(one.out, /Connected to Shop as Ali\..*Agents: .*Cursor/); assert.match(one.out, /Received 2 files/); assert.match(one.out, /these commands of the project will run/); assert.match(one.out, /counterpart trust/);
  assert.ok(!/Watching/.test(one.out), "nobody was there to allow the commands, so nothing runs"); assert.match(readFileSync(join(one.cwd, ".cursor", "mcp.json"), "utf8"), /counterpart/); assert.ok(existsSync(join(one.cwd, "server.js")));
  // Once more: nothing is asked twice, and nothing is connected twice.
  spawnSync(process.execPath, [cli, "trust"], { cwd: one.cwd, env: { ...process.env, COUNTERPART_HOME: join(dir, "home") } });
  const again = await setup("one", at); assert.equal(again.asked, false); assert.match(again.out, /Ready\./); assert.match(again.out, /Watching/); assert.ok(!/Received/.test(again.out));
  // A project without any code yet: this folder becomes version 1.
  await ali.browser.post(`/orgs/${w.org}/projects`, { name: "Fresh", area: "all" });
  const fresh = await setup("fresh", `${w.url}/${w.org}/fresh`); assert.equal(fresh.asked, false); assert.match(fresh.out, /your files become version 1/); assert.match(fresh.out, /Watching/);
  assert.match((await setup("one", `${w.url}/${w.org}/fresh`)).out, /This folder belongs to .*shop/);
  for (const [bad, why] of [["shop", /"shop" names no project/], [w.url, /names no project[\s\S]*counterpart connect/], ["ftp://x/a/b", /has to start with https/]] as const) { const r = await setup("bad", bad); assert.match(r.out, why); assert.equal(r.asked, false); assert.ok(!existsSync(join(r.cwd, ".counterpart")), "nothing was connected"); }
});
test("status --json prints one parseable object with the same versions as status", async (c) => {
  const w = await world({}), ali = await w.person("Ali", "all");
  c.after(async () => await w.end());
  write(ali.root, { "server.js": SERVER }); await ali.ws.publish("Start", pass);
  const run = (...args: string[]) => spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", cli, ...args], { cwd: ali.root, encoding: "utf8" });
  const text = run("status"); assert.equal(text.status, 0, text.stderr);
  const json = run("status", "--json"); assert.equal(json.status, 0, json.stderr);
  const parsed = JSON.parse(json.stdout);
  assert.equal(parsed.project, "Shop"); assert.equal(parsed.version, 1); assert.equal(parsed.newestVersion, 1);
  assert.match(text.stdout, new RegExp(`version ${parsed.version}`)); assert.ok(Array.isArray(parsed.members)); assert.ok(Array.isArray(parsed.waiting));
});

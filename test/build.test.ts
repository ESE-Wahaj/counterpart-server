import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { until, world } from "./helpers.ts";

const cli = fileURLToPath(new URL("../src/cli.ts", import.meta.url)), APK = Buffer.from("a finished app ".repeat(5000)), SUM = createHash("sha256").update(APK).digest("hex");
let w: Awaited<ReturnType<typeof world>>, ali: any, key = "", agent = "", files: any, at = "", pc: any, out = "";
before(async () => {
  files = createServer((q, r) => { if (q.url === "/latest") r.writeHead(302, { location: "/files/rider-1.4.apk" }).end(); else if (q.url === "/page") r.writeHead(200, { "content-type": "text/html" }).end("<h1>Sign in</h1>"); else if (q.url === "/away") r.writeHead(302, { location: "http://example.com/x.apk" }).end(); else if (q.url!.endsWith(".apk")) r.end(APK); else r.writeHead(404).end(); }); await new Promise<void>((r) => files.listen(0, "127.0.0.1", () => r())); at = `http://127.0.0.1:${files.address().port}`;
  w = await world({}); ali = await w.person("Ali", "web"); const c = await ali.browser.post("testers", { name: "Phone PC", hours: 26, mail: false }); key = c.token;
  await ali.browser.raw("PUT", `testers/${c.id}`, { name: "Phone PC", hours: 26, mail: false, agents: ["code", "staging", "preview"] });
  agent = (await ali.browser.post("tokens", { name: "Claude Code", scopes: ["requests", "notes"] })).token;
  const dir = join(w.dir, "phone"); mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "run.mjs"), `import { readFileSync, writeFileSync } from "node:fs"; import { createHash } from "node:crypto"; const e = process.env, f = e.COUNTERPART_BUILD; writeFileSync(e.COUNTERPART_RESULT, JSON.stringify({ passed: 1, failed: 1, summary: [e.COUNTERPART_BUILD_NAME, f.split(/[\\\\/]/).at(-1), createHash("sha256").update(readFileSync(f)).digest("hex").slice(0, 8), e.COUNTERPART_TARGET].join(" "), problems: [{ key: "login", title: "Login hangs", detail: "x" }] }));`);
  pc = spawn(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "tester", "--run", "node run.mjs"], { cwd: dir, env: { ...process.env, COUNTERPART_PROJECT: `${w.url}/${w.org}/shop`, COUNTERPART_TOKEN: key, COUNTERPART_HOME: join(w.dir, "phone-home") }, windowsHide: true }); for (const s of [pc.stdout, pc.stderr]) s.on("data", (d: Buffer) => (out += d));
  await until("the program", () => /waits for test runs/.test(out));
});
after(async () => { pc?.kill(); files.close(); await w.end(); });
const done = (n: number) => until(`run ${n}`, async () => { const r = await ali.browser.get(`tests/${n}`); return ["done", "lost"].includes(r.state) && r; }), ask = (b: object) => ali.browser.post("tests/ask", b);
const use = async (name: string, args: unknown) => (await (await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${agent}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) })).json()).result;

test("a finished app is downloaded, checked and tested, and has a history of its own", async () => {
  const a = await ask({ build: { url: `${at}/latest`, name: "rider", sha256: SUM.toUpperCase() }, target: "staging" }), r = await done(a.number);
  assert.equal(r.state, "done", r.said); assert.equal(r.summary, `rider latest ${SUM.slice(0, 8)} staging`); assert.equal(r.build.name, "rider"); assert.equal(r.lane, "app rider");
  const other = await done((await ask({ build: { url: `${at}/files/admin.apk`, name: "admin" }, target: "staging" })).number); assert.match(other.summary, /^admin admin\.apk/);
  const all = await ali.browser.get("tests"), lanes = all.broken.map((q: any) => q.lane).sort(); assert.deepEqual(lanes, ["app admin", "app rider"]); assert.equal(all.broken.find((q: any) => q.lane === "app rider").build.url, `${at}/latest`);
  assert.deepEqual((await ali.browser.get("brief")).broken ?? [], [], "it says nothing about the main branch");
});
test("another file, a page or an unencrypted address is never started", async () => {
  for (const [path, sum, why] of [["/files/rider-1.4.apk", "0".repeat(64), /fingerprint is another/], ["/page", "", /a web page, not to a file/], ["/gone", "", /answered 404/], ["/away", "", /not encrypted/]] as const) { const r = await done((await ask({ build: { url: at + path, name: "rider", sha256: sum || undefined } })).number); assert.equal(r.state, "lost", path); assert.match(r.said, why); }
  await assert.rejects(ask({ build: "http://example.com/a.apk" }), /https/); await assert.rejects(ask({ build: "file:///etc/passwd" }), /https/); await assert.rejects(ask({ build: { url: `${at}/a.apk`, sha256: "abc" } }), /64 signs/); await assert.rejects(ask({ build: `${at}/a.apk`, branch: "x" }), /not both/); await assert.rejects(ask({ build: `${at}/a.apk?key=sk_live_${"a1B2c3D4".repeat(4)}` }), /real/);
});
test("an agent may ask for code by itself here, but a program from the internet waits for a person", async () => {
  const code = (await use("ask_for_tests", { branch: "feature/x" })).structuredContent, app = (await use("ask_for_tests", { build: { url: `${at}/files/rider-1.4.apk`, name: "rider" }, target: { place: "staging" } })).structuredContent;
  assert.equal(code.state, "asked"); assert.equal(app.state, "waiting"); await ali.browser.post(`tests/${app.number}/approve`); assert.equal((await done(app.number)).state, "done");
});

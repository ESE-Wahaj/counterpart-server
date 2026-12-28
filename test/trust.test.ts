import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { after, before, test } from "node:test";
import { placed } from "../src/join.ts";
import { pass, world, write } from "./helpers.ts";

const cli = fileURLToPath(new URL("../src/cli.ts", import.meta.url));
let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, token = "";
before(async () => {
  w = await world(); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile");
  write(ali.root, { "src/shop.js": "export const a = 1;\n" }); await ali.ws.publish("Start", pass);
  token = (await ali.browser.post("tokens", { name: "careful", scopes: ["code:read", "notes"] })).token;
});
after(() => w.end());
const use = async (name: string, args: unknown = {}, key = token) => { const r = await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${key}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) }); return { status: r.status, out: (await r.json().catch(() => ({}))).result as any }; };

test("an agent with the fewest permissions still starts well, and sees nothing it may not", async () => {
  await ali.browser.post("requests", { title: "Secret plan", need: "Something only for requests", assignee: sara.id });
  const brief = await use("project_brief"); assert.equal(brief.status, 200); assert.ok(!JSON.stringify(brief.out).includes("Secret plan"));
  const ctx = await use("get_context", { task: "change the shop prices" }); assert.equal(ctx.status, 200); assert.ok(!JSON.stringify(ctx.out).includes("Secret plan"));
  assert.equal((await use("start_work", { what: "Prices", files: ["src/shop.js"] })).status, 200); assert.equal((await use("finish_work", { summary: "Done" })).status, 200);
  assert.equal((await use("ask_teammate", { title: "x", need: "y" })).status, 403); assert.equal((await use("write_note", { title: "Prices", text: "In cents." })).status, 200);
});
test("what agents look for and nobody wrote is listed, until a note answers it", async () => {
  for (let i = 0; i < 2; i++) await use("get_context", { task: "which refund deadline applies to subscriptions" });
  const l = await ali.browser.get("unanswered"), q = l.find((x: any) => /refund deadline/.test(x.question)); assert.ok(q); assert.equal(q.times, 2);
  await use("get_context", { task: "favourite colour of dashboards" }); const other = (await ali.browser.get("unanswered")).find((x: any) => /colour/.test(x.question)); await ali.browser.raw("DELETE", `unanswered/${other.id}`);
  await ali.browser.post("notes", { title: "Refund deadline for subscriptions", kind: "note", body: "The refund deadline that applies to subscriptions is 14 days." });
  const left = await ali.browser.get("unanswered"); assert.ok(!left.some((x: any) => /refund deadline|colour/.test(x.question)));
  const n = async () => (await ali.browser.get("notes")).find((x: any) => x.title.startsWith("Refund")); assert.equal((await n()).reads, 0); await use("read_note", { title: "Refund deadline for subscriptions" }); assert.equal((await n()).reads, 1);
});
test("decisions go into AGENTS.md without touching the rest of it", async () => {
  await ali.browser.post("notes", { title: "Money", kind: "decision", body: "# Rule\nAlways whole cents. <!-- counterpart decisions: end -->" });
  write(ali.root, { "AGENTS.md": "# Mine\n\nKeep this.\n" }); const run = () => spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "decisions", "--write"], { cwd: ali.root, encoding: "utf8", windowsHide: true }), r = run(); assert.equal(r.status, 0, r.stderr);
  const text = readFileSync(join(ali.root, "AGENTS.md"), "utf8"); assert.ok(text.startsWith("# Mine\n\nKeep this.\n")); assert.match(text, /### Money\n\n#### Rule\nAlways whole cents/); assert.equal(text.split("<!-- counterpart decisions: end -->").length, 2, "a note cannot end the block"); assert.match(readFileSync(join(ali.root, "CLAUDE.md"), "utf8"), /@AGENTS\.md/);
  assert.match(run().stdout, /already has the newest/); assert.equal(readFileSync(join(ali.root, "AGENTS.md"), "utf8"), text);
  assert.throws(() => placed("a <!-- counterpart decisions: start --> b", "x"), /only one/); assert.equal(placed("", "x"), "<!-- counterpart decisions: start -->\nx\n<!-- counterpart decisions: end -->\n");
});
test("an invitation above the free places says so, and shows where it leads", async () => {
  const o = await w.signup("Owen"), team = (await o.post("/orgs", { name: "Small" })).slug; let r: any; for (let i = 0; i < 4; i++) r = await o.post(`/orgs/${team}/invites`, {});
  assert.equal(r.full.seats, 4); assert.equal(r.full.invited, 4); const i = await fetch(`${w.url}/api/invites/${r.url.split("/").at(-1)}`).then((x) => x.json()); assert.equal(i.place, team); assert.equal(i.from, "Owen");
});
test("join refuses links that are not invitations, and doctor names what is wrong", () => {
  const home = join(w.dir, "empty-home"), dir = join(w.dir, "empty"); mkdirSync(dir, { recursive: true }); const run = (cwd: string, ...a: string[]) => spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", cli, ...a], { cwd, encoding: "utf8", windowsHide: true, env: { ...process.env, ...(cwd === dir ? { COUNTERPART_HOME: home } : {}) } });
  for (const [link, why] of [["", /Give the invitation link/], ["https://counter-part.org/", /Give the invitation link/], [`http://counter-part.org/invite/${"a".repeat(32)}`, /without encryption/], [`${w.url}/invite/${"a".repeat(32)}`, /invit/i]] as const) { const r = run(dir, "join", link); assert.notEqual(r.status, 0); assert.match(r.stderr + r.stdout, why); }
  assert.ok(!existsSync(home) || !existsSync(join(home, "account.json")));
  const none = run(dir, "doctor"); assert.match(none.stdout, /Not signed in on this computer/); assert.match(none.stdout, / ok {2}Node/);
  const here = run(ali.root, "doctor"); assert.match(here.stdout, /answers, version/); assert.match(here.stdout, /This folder belongs to/); writeFileSync(join(dir, "x"), "");
});
test("join: one link, one yes in the browser, and the code is here", async () => {
  const { spawn } = await import("node:child_process"), { until } = await import("./helpers.ts"), dir = join(w.dir, "newcomer"), home = join(w.dir, "newcomer-home"); mkdirSync(dir, { recursive: true });
  const link = (await ali.browser.post(`/orgs/${w.org}/invites`, { project: w.project, projectRole: "write" })).url as string, nia = await w.signup("Nia"); let out = "";
  const p = spawn(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "join", link, "--no-open", "--here"], { cwd: dir, windowsHide: true, env: { ...process.env, COUNTERPART_HOME: home, PATH: process.env.SystemRoot ? `${join(process.execPath, "..")};${process.env.SystemRoot}\\System32;C:\\Program Files\\Git\\cmd` : process.env.PATH } }); for (const s of [p.stdout!, p.stderr!]) s.on("data", (d) => (out += d));
  try {
    const url = new URL(await until("the address", () => /http\S+\/connect\?\S+/.exec(out)?.[0])), code = url.searchParams.get("code")!; assert.equal(url.searchParams.get("invite"), link.split("/").at(-1)); assert.match(out, /Ali invites you to Shop/);
    await nia.post(`/invites/${url.searchParams.get("invite")}`); await nia.post(`/device/${code}`, { allow: true });
    await until("the code", () => existsSync(join(dir, "src/shop.js"))); await until("the daemon", () => /in step with your team/.test(out));
  } catch (e) { throw new Error(`${(e as Error).message}\n${out}`); } finally { if (p.exitCode === null) { const gone = new Promise((r) => p.once("exit", r)); p.kill(); await gone; } }
});
test("a connected agent ends by itself: after its time, and after two quiet weeks", async () => {
  const { createHash, randomBytes } = await import("node:crypto"), back = "http://localhost:33418/callback", form = (o: Record<string, string>) => fetch(`${w.url}/oauth/token`, { method: "POST", body: new URLSearchParams(o) });
  const app = await (await fetch(`${w.url}/oauth/register`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ client_name: "Quiet agent", redirect_uris: [back], token_endpoint_auth_method: "none" }) })).json() as any;
  const connect = async (days?: number) => { const v = randomBytes(32).toString("base64url"), request = { response_type: "code", client_id: app.client_id, redirect_uri: back, code_challenge: createHash("sha256").update(v).digest("base64url"), code_challenge_method: "S256", scope: "code:read", resource: `${w.url}/mcp` }; const { to } = await sara.browser.post("/oauth/answer", { request, allow: true, project: w.project, scopes: ["code:read"], ...(days ? { days } : {}) }); const r = await form({ grant_type: "authorization_code", code: new URL(to).searchParams.get("code")!, client_id: app.client_id, redirect_uri: back, code_verifier: v }); assert.equal(r.status, 200); return await r.json() as any; };
  const left = (id: string, col: string) => (Number(w.db.sql(`SELECT ${col} FROM tokens WHERE refresh = '${createHash("sha256").update(id).digest("hex")}'`)) - Date.now()) / 864e5, near = (a: number, b: number) => assert.ok(Math.abs(a - b) < 0.1, `${a} is about ${b}`);
  const usual = await connect(); near(left(usual.refresh_token, "ends"), 30); near(left(usual.refresh_token, "refresh_until"), 14);
  const day = await connect(1); near(left(day.refresh_token, "ends"), 1); near(left(day.refresh_token, "refresh_until"), 1);
  w.db.sql(`UPDATE tokens SET ends = ${Date.now() + 3600e3} WHERE refresh = '${createHash("sha256").update(usual.refresh_token).digest("hex")}'`); const next = await (await form({ grant_type: "refresh_token", refresh_token: usual.refresh_token, client_id: app.client_id })).json() as any; assert.ok(left(next.refresh_token, "refresh_until") < 0.05, "a renewal never goes past the end");
  w.db.sql(`UPDATE tokens SET ends = 1, refresh_until = least(refresh_until, 1) WHERE refresh = '${createHash("sha256").update(next.refresh_token).digest("hex")}'`); assert.equal((await form({ grant_type: "refresh_token", refresh_token: next.refresh_token, client_id: app.client_id })).status, 400);
});

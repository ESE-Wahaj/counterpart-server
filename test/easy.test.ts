import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { placeOf } from "../src/join.ts";
import { pass, world, write } from "./helpers.ts";

// What an agent asks of a teammate becomes a request and never a note, and the address of a project is all that somebody needs.
let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, nia: any, token = "";
const cli = fileURLToPath(new URL("../src/cli.ts", import.meta.url));
before(async () => {
  w = await world(); ali = await w.person("Ali Raza", "backend API"); sara = await w.person("Sara Khan", "web"); nia = await w.signup("Nia Shah");
  write(ali.root, { "src/shop.js": `app.post("/orders", placeOrder);\n` }); await ali.ws.publish("Start", pass); await sara.ws.pull();
  token = (await sara.browser.post("tokens", { name: "Sara's agent", scopes: ["code:read", "requests", "notes"] })).token;
});
after(() => w.end());
const rpc = (t: string, method: string, params: any, at = "/mcp", more: Record<string, string> = {}) => fetch(`${w.url}${at}`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", ...(t ? { authorization: `Bearer ${t}` } : {}), ...more }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
const use = async (name: string, args: any = {}, t = token, at = "/mcp") => { const j: any = await (await rpc(t, "tools/call", { name, arguments: args }, at)).json(); if (!j.result || j.result.isError) throw new Error(j.result?.content[0].text ?? j.error?.message ?? j.error); return j.result.structuredContent ?? j.result.content[0].text; };
const notes = async () => (await ali.browser.get("notes")).map((n: any) => n.title), requests = async () => (await ali.browser.get("requests")) as any[];

test("a note that asks somebody is not saved, and the answer says how to ask instead", async () => {
  await assert.rejects(use("write_note", { title: "Request: refund endpoint", body: "We need POST /refunds." }), /Not saved.*ask_teammate with title "refund endpoint"/s);
  await assert.rejects(use("write_note", { title: "Refunds", body: "Ali, could you add POST /refunds for the web app?" }), /and to "Ali Raza"/);
  await assert.rejects(use("write_note", { title: "Refunds", kind: "handoff", body: "The user needs the backend team to add POST /refunds." }), /Not saved/);
  await assert.rejects(use("write_note", { title: "Request for Ali", kind: "decision", body: "Add it" }), /Not saved/);
  assert.deepEqual(await notes(), []);
  const r = await use("ask_teammate", { title: "refund endpoint", need: "We need POST /refunds.", to: "Ali" }); assert.equal(r.state, "pending"); assert.match(r.url, /\/requests\/\d+$/);
  const row = (await requests()).find((x) => x.id === r.id); assert.equal(row.title, "refund endpoint"); assert.equal(row.assignee, ali.local.user);
  // Knowledge goes through, and so does a note that the agent stands by.
  await use("write_note", { title: "How refunds work", body: "Refunds are paid out within five days. Please note that prices are in cents." });
  await use("write_note", { title: "Ticket: words", body: "Ali said please in the meeting.", asks_nobody: true });
  await assert.rejects(use("write_note", { title: "How refunds work", mode: "add", body: "Backend team, please add a list of refunds." }), /Not saved/); await use("write_note", { title: "How refunds work", mode: "add", body: "They show up in the list after a minute." });
  await use("start_work", { what: "The refund page" }); const end = await use("finish_work", { message: "Refund page", learned: [{ title: "Please add refunds", body: "Ali needs to add it" }, { title: "Refund page", body: "It reads the list once a minute." }] }); assert.deepEqual(end.saved_as_notes, ["Refund page"]); assert.match(end.not_saved[0].why, /ask_teammate/);
  assert.deepEqual((await notes()).sort(), ["How refunds work", "Refund page", "Ticket: words"]);
});
test("people write what they like, and a switched-off tool keeps the wish instead", async () => {
  await ali.browser.post("notes", { title: "Request: a person wrote this", body: "Sara, please look at it." }); assert.ok((await notes()).includes("Request: a person wrote this"));
  await sara.api.post("notes", { title: "Request: from the vault folder", body: "Ali, please look." }); assert.ok((await notes()).includes("Request: from the vault folder"), "files of a vault folder are kept as they are");
  await ali.browser.raw("PUT", "mcp", { off: ["ask_teammate"] });
  await assert.rejects(use("write_note", { title: "Request: off", body: "x" }), /Not saved/); await assert.rejects(use("ask_teammate", { title: "While off", need: "x" }), /The request is kept/);
  await ali.browser.raw("PUT", "mcp", { turn: ["ask_teammate"], on: true }); assert.ok((await requests()).some((r) => r.title === "While off"), "made as soon as the tool is on");
  const alone = (await sara.browser.post("tokens", { name: "notes only", scopes: ["notes"] })), id = alone.id ?? (await sara.browser.get("mcp")).connections.find((c: any) => c.name === "notes only").id; await sara.browser.raw("PUT", `tokens/${id}`, { tools: ["write_note"] });
  await use("write_note", { title: "Request: nowhere to go", body: "x" }, alone.token); assert.ok((await notes()).includes("Request: nowhere to go"), "a connection that cannot ask is not sent in a circle");
});
test("somebody is found the way people call them", async () => {
  for (const to of ["Ali", "@ali", "ALI RAZA", "backend", "the backend team"]) { const r = await use("ask_teammate", { title: `To ${to}`, need: "x", to }); assert.equal((await requests()).find((x) => x.id === r.id)!.assignee, ali.local.user, to); }
  for (const to of ["anyone", "the team"]) assert.ok((await use("ask_teammate", { title: to, need: "x", to })).id);
  await assert.rejects(use("ask_teammate", { title: "x", need: "x", to: "Bob" }), /No teammate called Bob\. Teammates: Ali Raza \(backend API\)/); await assert.rejects(use("ask_teammate", { title: "x", need: "x", to: "Sara" }), /is the person you work for/);
  const omar = await w.person("Ali Omar", "payments"); await assert.rejects(use("ask_teammate", { title: "x", need: "x", to: "Ali" }), /more than one teammate: .*Ali Omar.*whole name/); assert.ok((await use("ask_teammate", { title: "x", need: "x", to: "payments" })).id); await ali.browser.raw("PUT", `members/${omar.local.user}`, { role: null });
  const g: any = await (await rpc(token, "tools/list", {})).json(), t = g.result.tools.find((x: any) => x.name === "ask_teammate"); assert.equal(t._meta["anthropic/alwaysLoad"], true); assert.match(t.title, /request/); assert.match((await (await rpc(token, "prompts/get", { name: "make_request", arguments: { what: "a refund route" } })).json() as any).result.messages[0].content.text, /a refund route.*ask_teammate/s);
});
test("requests that were lost in notes are shown, until somebody asks", async () => {
  w.db.sql(`UPDATE notes SET app = 'Old agent', author = '${sara.local.user}', title = 'Backend needs to send dates' WHERE project_id = '${w.project}' AND title = 'Request: from the vault folder'`);
  const l = await ali.browser.get("asked-in-notes"), n = l.find((x: any) => x.title === "Backend needs to send dates"); assert.equal(n.toName, "Ali Raza"); assert.ok(!l.some((x: any) => x.title === "How refunds work" || x.title === "Request: a person wrote this"));
  assert.equal((await ali.browser.get(`notes/${n.number}`)).asks.toName, "Ali Raza"); await sara.browser.post("requests", { title: "Dates", need: "x\n\nFrom the note [[Backend needs to send dates]]" });
  assert.ok(!(await ali.browser.get("asked-in-notes")).some((x: any) => x.number === n.number)); assert.equal((await ali.browser.get(`notes/${n.number}`)).asks, null);
});
test("the linked folder's own tools do the same, and keep the kind of a request", async () => {
  const c = new Client({ name: "test", version: "1" }); await c.connect(new StdioClientTransport({ command: process.execPath, args: ["--disable-warning=ExperimentalWarning", cli, "mcp", sara.root] }));
  try {
    const call = async (name: string, a: any) => { const r: any = await c.callTool({ name, arguments: a }); return `${r.isError ? "ERROR " : ""}${r.content[0].text}`; };
    assert.match(await call("write_note", { title: "Please add paging", body: "x" }), /ERROR .*Not saved.*ask_teammate/s); assert.match(await call("write_note", { title: "Paging", body: "Lists come in pages of 50." }), /Saved for everyone/);
    await call("ask_teammate", { title: "White map", need: "It stays white", kind: "bug", steps: "1. Log in", happened: "White", expected: "A map", to: "Ali", checked_existing: true });
    const r = (await requests()).find((x) => x.title === "White map")!; assert.equal(r.kind, "bug"); assert.match(r.need, /\*\*Steps\*\*\n1\. Log in/);
  } finally { await c.close(); }
});

/** Signs in the way a real program does: it only knows an address. */
async function byAddress(address: string, b: any, answer: (ask: any) => Promise<any>) {
  let info: any, tokens: any, verifier = "", to: URL | undefined; const back = "http://localhost:33419/callback";
  const provider: any = { redirectUrl: back, clientMetadata: { client_name: "Pasted", redirect_uris: [back], grant_types: ["authorization_code", "refresh_token"], response_types: ["code"], token_endpoint_auth_method: "none" }, clientInformation: () => info, saveClientInformation: (i: any) => (info = i), tokens: () => tokens, saveTokens: (t: any) => (tokens = t), redirectToAuthorization: (u: URL) => { to = u; }, saveCodeVerifier: (v: string) => (verifier = v), codeVerifier: () => verifier };
  const first = new StreamableHTTPClientTransport(new URL(address), { authProvider: provider }); await assert.rejects(new Client({ name: "t", version: "1" }).connect(first), /Unauthorized/);
  const request = Object.fromEntries(to!.searchParams), ask = await b.post("/oauth/ask", request), done = new URL((await b.post("/oauth/answer", { request, allow: true, scopes: ["code:read", "requests", "notes"], ...(await answer(ask)) })).to);
  await first.finishAuth(done.searchParams.get("code")!); const c = new Client({ name: "t", version: "1" }); await c.connect(new StreamableHTTPClientTransport(new URL(address), { authProvider: provider })); return { c, ask, token: tokens.access_token as string };
}
test("the address in the browser is enough: a project's page, a page inside it, and the first page", async () => {
  for (const at of [`/${w.org}/shop`, `/${w.org}/shop/requests/1`, `/mcp/${w.org}/shop`]) {
    const { c, ask } = await byAddress(w.url + at, sara.browser, async () => ({ project: w.project })); assert.equal(ask.project, "shop", at); assert.match(JSON.stringify(await c.callTool({ name: "project_brief", arguments: {} })), /Shop/); assert.ok(!(await c.listTools()).tools.some((t) => t.name === "list_projects")); await c.close();
  }
  for (const at of ["", "/", "/setup", "/mcp"]) { const { c, ask } = await byAddress(w.url + at, sara.browser, async () => ({ every: true })); assert.equal(ask.project, null, at); assert.ok((await c.listTools()).tools.some((t) => t.name === "list_projects"), at); await c.close(); }
  // For one project's page nothing else can be allowed, and browsers still get pages.
  await assert.rejects(byAddress(`${w.url}/${w.org}/shop/notes`, sara.browser, async () => ({ every: true })), /asked for one project/);
  for (const at of ["/", `/${w.org}/shop`, "/setup"]) { const p = await fetch(w.url + at, { headers: { accept: "text/html" } }); assert.equal(p.status, 200, at); assert.match(p.headers.get("content-type")!, /text\/html/); }
  for (const at of ["/api/login", "/oauth/register", "/invite/abcdefghijklmnop", "/docs/x/y", "/assets/x"]) assert.notEqual((await rpc("", "ping", {}, at)).headers.get("www-authenticate")?.includes("resource_metadata"), true, at);
  assert.equal((await rpc(token, "ping", {}, `/${w.org}/shop`)).status, 200); assert.equal((await rpc(token, "ping", {}, `/${w.org}/other`)).status, 403); assert.equal((await rpc(token, "ping", {}, `/${w.org}/shop`, { origin: "https://evil.example" })).status, 403); assert.equal((await fetch(`${w.url}/${w.org}/shop`, { headers: { accept: "text/event-stream" } })).status, 405);
  const meta: any = await (await fetch(`${w.url}/.well-known/oauth-protected-resource/${w.org}/shop`)).json(); assert.equal(meta.resource, `${w.url}/${w.org}/shop`);
});
test("one connection for all projects takes any address of a project", async () => {
  const { c } = await byAddress(w.url, ali.browser, async () => ({ every: true })); await ali.browser.post(`/orgs/${w.org}/projects`, { name: "Second" });
  const at = async (project: string) => { const r: any = await c.callTool({ name: "project_brief", arguments: { project } }); return r.isError ? r.content[0].text : r.structuredContent.in_project; };
  for (const p of [`${w.url}/${w.org}/shop`, `${w.url}/${w.org}/shop/requests/3?x=1#y`, `${w.url}/mcp/${w.org}/shop`, `https://counter-part.org/${w.org}/shop/notes`, `${w.org}/shop`, "Shop", w.project]) assert.equal(await at(p), `${w.org}/shop`, p);
  assert.match(await at(`${w.url}/${w.org}/nothing`), /No project here matches/); await c.close();
});
test("somebody who is not in the project can ask to join, and learns nothing about it", async () => {
  const count = () => ali.browser.get("knocks"); assert.deepEqual(await nia.post("/knock", { project: `${w.org}/shop` }), await nia.post("/knock", { project: "no/where" })); await nia.post("/knock", { project: `${w.org}/shop` }); await nia.post("/knock", { project: "x" });
  const l = await count(); assert.equal(l.length, 1); assert.equal(l[0].name, "Nia Shah"); await assert.rejects(sara.browser.get("knocks"), /role|admin/i); await sara.browser.post("/knock", { project: `${w.org}/shop` }); assert.equal((await count()).length, 1, "a member has nothing to ask");
  await assert.rejects(sara.api.post("/knock", { project: `${w.org}/shop` }), /Only a person/);
  const inv = await ali.browser.post(`/orgs/${w.org}/invites`, { project: w.project, projectRole: "write", email: l[0].email }); assert.equal((await count()).length, 0, "answered"); await nia.post(`/invites/${inv.url.split("/").at(-1)}`); assert.ok((await nia.get("/me")).projects.some((p: any) => p.slug === "shop"));
});

test("every way to write an address is understood", () => {
  const at = (s: string | undefined) => { const p = placeOf(s, "https://counter-part.org"); return `${p.server} ${p.org ?? "-"} ${p.slug ?? "-"}`; };
  for (const [said, want] of [["https://counter-part.org/acme/shop", "https://counter-part.org acme shop"], ["counter-part.org/acme/shop/", "https://counter-part.org acme shop"], ["https://counter-part.org/acme/shop/requests/4?x#y", "https://counter-part.org acme shop"], ["https://counter-part.org/mcp/acme/shop", "https://counter-part.org acme shop"], ["acme/shop", "https://counter-part.org acme shop"], [" \"acme/shop\" ", "https://counter-part.org acme shop"], ["http://localhost:4747/acme/shop", "http://localhost:4747 acme shop"], ["localhost:4747/acme/shop", "http://localhost:4747 acme shop"], ["127.0.0.1:4747/a/b", "http://127.0.0.1:4747 a b"], [undefined, "https://counter-part.org - -"], ["https://counter-part.org/mcp", "https://counter-part.org - -"], ["https://counter-part.org/setup", "https://counter-part.org - -"], ["counter-part.org", "https://counter-part.org - -"]] as const) assert.equal(at(said), want, said);
  assert.throws(() => at("http://counter-part.org/a/b"), /without encryption/); assert.throws(() => at("https://counter-part.org/invite/abcdefghijklmnop"), /counterpart join/); assert.throws(() => at("shop"), /names no project/); assert.throws(() => at("a/b & calc"), /names no project/); assert.throws(() => at("ftp://x/a/b"), /https/);
});
test("counterpart connect: every agent here, in one go, and again without harm", () => {
  const dir = mkdtempSync(join(tmpdir(), "cp-connect-")), log = join(dir, "log.txt"), state = join(dir, "state.json");
  writeFileSync(join(dir, "fake.mjs"), `import { appendFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
    const [who, , verb, ...a] = process.argv.slice(2), f = ${JSON.stringify(state)}, s = existsSync(f) ? JSON.parse(readFileSync(f, "utf8")) : {}, url = a.find((x) => x.includes("://")), name = a.find((x) => x.startsWith("counterpart"));
    appendFileSync(${JSON.stringify(log)}, [who, verb, ...a].join(" ") + "\\n");
    if (verb === "add") { if (s[who + name]) { console.error("already exists"); process.exit(1); } s[who + name] = url; writeFileSync(f, JSON.stringify(s)); }
    if (verb === "get" || verb === "list") { const u = s[who + (name ?? "counterpart")]; if (!u) process.exit(1); console.log("counterpart:\\n  URL: " + u); }
    if (verb === "login" && process.env.NO_LOGIN) process.exit(1);`);
  for (const n of ["claude", "codex", "gemini"]) if (process.platform === "win32") writeFileSync(join(dir, `${n}.cmd`), `@"${process.execPath}" "${join(dir, "fake.mjs")}" ${n} %*\r\n`); else writeFileSync(join(dir, n), `#!/bin/sh\nexec "${process.execPath}" "${join(dir, "fake.mjs")}" ${n} "$@"\n`, { mode: 0o755 });
  const sys = process.platform === "win32" ? [`${process.env.SystemRoot}\\System32`] : ["/usr/bin", "/bin"], go = (args: string[], env = {}, path = [dir, ...sys], cwd = dir) => spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", cli, "connect", ...args], { cwd, encoding: "utf8", windowsHide: true, env: { ...process.env, COUNTERPART_HOME: join(dir, "home"), PATH: path.join(delimiter), Path: path.join(delimiter), ...env } }), said = () => { const t = existsSync(log) ? readFileSync(log, "utf8") : ""; rmSync(log, { force: true }); return t; };
  try {
    const one = go([]), t = said(); assert.equal(one.status, 0, one.stdout + one.stderr); assert.match(t, /claude add --transport http --scope user counterpart https:\/\/counter-part\.org\/mcp\n/); assert.match(t, /claude login counterpart/); assert.match(t, /codex add counterpart --url https:\/\/counter-part\.org\/mcp/); assert.ok(!/codex login/.test(t), "its add signs in already"); assert.match(one.stdout, / ok {2}Claude Code: connected/); assert.match(one.stdout, /NEXT Gemini/);
    const again = go([]), u = said(); assert.equal(again.status, 0); assert.ok(!/ add /.test(u), `nothing is added twice: ${u}`); assert.match(u, /codex login counterpart/);
    const proj = go(["counter-part.org/acme/shop/notes"]), v = said(); assert.match(v, /codex add counterpart-shop --url https:\/\/counter-part\.org\/mcp\/acme\/shop/); assert.match(proj.stdout, /FIX {2}Claude Code: it has a connection called counterpart to another address/);
    const no = go([], { NO_LOGIN: "1" }); assert.match(no.stdout, /NEXT Claude Code: start it, type \/mcp/); said(); const shut = go(["--no-open"]); assert.ok(!/login/.test(said())); assert.match(shut.stdout, /run: claude mcp login counterpart/);
    const none = go([], {}, sys, tmpdir()); assert.equal(none.status, 1); assert.match(none.stdout, /No agent was found/); assert.match(go(["shop"]).stderr, /names no project/);
  } finally { rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }); }
});
test("setup stops before it does harm, and says what to do", async () => {
  const home = join(w.dir, "h"), box = join(w.dir, "box"); mkdirSync(home, { recursive: true }); mkdirSync(box, { recursive: true }); mkdirSync(join(home, "cp"), { recursive: true });
  const t = await sara.account; writeFileSync(join(home, "cp", "account.json"), JSON.stringify({ server: w.url, token: t }));
  const run = (args: string[], cwd = box, timeout = 20_000) => { const r = spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", cli, ...args], { cwd, encoding: "utf8", windowsHide: true, input: "", timeout, env: { ...process.env, COUNTERPART_HOME: join(home, "cp"), HOME: home, USERPROFILE: home, PATH: process.platform === "win32" ? `${process.env.SystemRoot}\\System32;C:\\Program Files\\Git\\cmd` : process.env.PATH } }); return r.stdout + r.stderr; };
  assert.match(run(["setup"]), /Give the address/); assert.match(run(["setup", w.url]), /counterpart connect/); assert.match(run(["setup", `${w.url}/${w.org}/second`]), /not in .*second.*Ask to join/s);
  const out = run(["setup", `${w.url}/${w.org}/shop/requests`], home, 9000); // it goes on and keeps the folder in step, until it is stopped
   assert.match(out, /The code goes into .*shop/); assert.ok(existsSync(join(home, "shop", "src/shop.js"))); assert.ok(!existsSync(join(home, ".git")), "a home folder is never made a project"); assert.ok(!existsSync(join(home, ".counterpart")));
  const many = join(w.dir, "many"); mkdirSync(join(many, "other", ".git"), { recursive: true }); assert.match(run(["setup", `${w.url}/${w.org}/shop`], many, 9000), /The code goes into .*shop/); assert.ok(!existsSync(join(many, ".git")), "other projects are never shared with this one");
  const g = await ali.browser.post(`/orgs/${w.org}/projects`, { name: "Talk", mode: "notes" }); const pid = (await ali.browser.get("/me")).projects.find((p: any) => p.slug === g.slug).id; await ali.browser.raw("PUT", `/projects/${pid}/members/${sara.local.user}`, { role: "write" });
  assert.match(run(["setup", `${w.url}/${w.org}/${g.slug}`]), /no code to fetch.*No agent was found/s);
});

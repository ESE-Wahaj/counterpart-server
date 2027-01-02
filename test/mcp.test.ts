import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { before, after, test } from "node:test";
import { UnauthorizedError } from "@modelcontextprotocol/sdk/client/auth.js";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { pass, world, write } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, token = "";
before(async () => {
  w = await world(); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile");
  write(ali.root, { "src/shop.js": `import { db } from "./db.js";\napp.post("/orders", placeOrder);\n`, "src/db.js": "export const db = 1;\n" }); await ali.ws.publish("Start", pass);
  await ali.browser.post("notes", { title: "Orders", kind: "decision", body: "Orders are never deleted. [[src/shop.js]]" });
  token = (await ali.browser.post("tokens", { name: "agent", scopes: ["code:read", "requests", "notes", "production"] })).token;
});
after(() => w.end());
const post = (body: unknown, headers: Record<string, string> = {}, path = "/mcp") => fetch(`${w.url}${path}`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", ...(token ? { authorization: `Bearer ${token}` } : {}), ...headers }, body: JSON.stringify(body) });
const NEW = "2026-07-28", meta = { "io.modelcontextprotocol/protocolVersion": NEW, "io.modelcontextprotocol/clientCapabilities": {} };
const modern = (method: string, params: any = {}, headers = {}) => post({ jsonrpc: "2.0", id: 1, method, params: { ...params, _meta: meta } }, { "mcp-protocol-version": NEW, "mcp-method": method, ...(params.name ? { "mcp-name": params.name } : {}), ...headers });

test("the official client connects and works with the real project", async () => {
  const c = new Client({ name: "test", version: "1" }); await c.connect(new StreamableHTTPClientTransport(new URL(`${w.url}/mcp`), { requestInit: { headers: { authorization: `Bearer ${token}` } } }));
  assert.match(c.getInstructions()!, /get_context/);
  const { tools } = await c.listTools(); assert.equal(tools.length, 45); assert.deepEqual(tools.map((t) => t.name).filter((n) => /approve|secret/.test(n)), ["secret_status", "ask_for_secret"], "no tool can approve or read secrets");
  const use = async (name: string, args: any = {}) => { const r: any = await c.callTool({ name, arguments: args }); if (r.isError) throw new Error(r.content[0].text); return r.structuredContent ?? r.content[0].text; };
  assert.equal((await use("project_brief")).decisions[0].title, "Orders");
  const ctx = await use("get_context", { task: "let people cancel orders" }); assert.equal(ctx.knowledge[0].body, "Orders are never deleted. [[src/shop.js]]"); assert.deepEqual(ctx.files, ["src/shop.js"]); assert.deepEqual(ctx.connected_files, ["src/db.js"]);
  const hit = (await use("search", { query: "orders" })).results; assert.ok(hit.some((h: any) => h.id === "n:1"));
  for (const h of hit) assert.ok((await use("fetch", { id: h.id })).text.length > 5, `${h.id} opens`);
  assert.equal((await use("read_file", { path: "src/shop.js", from_line: 2, to_line: 2 })).text, `app.post("/orders", placeOrder);\n`);
  assert.deepEqual((await use("list_files", { folder: "src" })).files, ["src/db.js", "src/shop.js"]);
  assert.equal((await use("why_file", { path: "src/shop.js" })).changes[0].what, "Start"); assert.equal((await use("what_changed", { since: 0 })).versions.length, 1);
  await use("write_note", { title: "From afar", body: "Hello" }); await assert.rejects(use("write_note", { title: "From afar", body: "x" }), /already a note/); await use("write_note", { title: "from afar", body: "again", mode: "add" });
  assert.equal((await use("read_note", { title: "From afar" })).body, "Hello\n\nagain");
  await assert.rejects(use("give_command", { title: "x", task: "y" }), /no server agent yet/);
  await ali.browser.raw("PUT", "agent", {}); const cmd = await use("give_command", { title: "Cancel orders", task: "Let people cancel" }); assert.equal(cmd.state, "pending"); assert.match(cmd.url, /\/shop\/requests\/1$/);
  assert.equal((await use("request_status", { id: cmd.id })).to, "Server agent"); await use("ask_teammate", { title: "A screen", need: "For orders", to: "Sara" }); assert.deepEqual((await use("production_status")).live, []);
  await assert.rejects(use("read_file", { path: "../../etc/passwd" }), /not in the newest/); await assert.rejects(use("get_context"), /"task" is missing/);
  await c.close();
});
test("the newest protocol, exactly as written", async () => {
  const d = await (await modern("server/discover")).json(); assert.equal(d.result.resultType, "complete"); assert.deepEqual(d.result.supportedVersions.slice(0, 2), [NEW, "2025-11-25"]); assert.equal(d.result.cacheScope, "private"); assert.ok(d.result.ttlMs > 0);
  const l = await (await modern("tools/list")).json(); assert.ok(l.result.ttlMs && l.result.tools.every((t: any) => t.inputSchema.type === "object")); assert.equal(l.result._meta["io.modelcontextprotocol/serverInfo"].name, "counterpart");
  assert.equal((await (await modern("tools/call", { name: "project_brief" })).json()).result.isError, false);
  const is = async (r: Promise<Response>, status: number, code: number) => { const x = await r; assert.equal(x.status, status); assert.equal((await x.json()).error.code, code); };
  await is(modern("tools/list", {}, { "mcp-method": "tools/call" }), 400, -32020); await is(modern("tools/call", { name: "project_brief" }, { "mcp-name": "search" }), 400, -32020); await is(modern("tools/list", {}, { "mcp-protocol-version": "2025-11-25" }), 400, -32020);
  await is(modern("ping"), 404, -32601); await is(modern("tools/call", { name: "nope" }), 400, -32602);
  const old = await post({ jsonrpc: "2.0", id: 1, method: "tools/list" }, { "mcp-protocol-version": "1999-01-01" }); assert.equal(old.status, 400); assert.deepEqual((await old.json()).error.data.supported[0], NEW);
  assert.equal((await modern("tools/call", { name: "=?base64?cHJvamVjdF9icmllZg==?=" })).status, 400); assert.equal((await modern("tools/call", { name: "project_brief" }, { "mcp-name": "=?base64?cHJvamVjdF9icmllZg==?=" })).status, 200);
  assert.equal((await post({ jsonrpc: "2.0", method: "notifications/initialized" })).status, 202); assert.equal((await fetch(`${w.url}/mcp`, { headers: { authorization: `Bearer ${token}` } })).status, 405);
  assert.equal((await post([{ jsonrpc: "2.0", id: 1, method: "ping" }, { jsonrpc: "2.0", id: 2, method: "ping" }]).then((r) => r.json())).length, 2);
});
test("nobody gets in without a token, from another website, or with a browser's sign-in", async () => {
  const none = await fetch(`${w.url}/mcp`, { method: "POST", body: "{}" }); assert.equal(none.status, 401);
  assert.match(none.headers.get("www-authenticate")!, new RegExp(`^Bearer resource_metadata="${w.url}/.well-known/oauth-protected-resource/mcp", scope="code:read`));
  assert.equal((await fetch(`${w.url}/mcp`, { method: "POST", headers: { cookie: ali.browser.cookie, "x-counterpart": "1" }, body: "{}" })).status, 401);
  assert.equal((await post({}, { origin: "https://evil.example" })).status, 403); assert.equal((await post({ jsonrpc: "2.0", id: 1, method: "ping" }, { origin: w.url })).status, 200);
  assert.equal((await post({ jsonrpc: "2.0", id: 1, method: "ping" }, {}, "/mcp/other/project")).status, 403); assert.equal((await post({ jsonrpc: "2.0", id: 1, method: "ping" }, {}, `/mcp/${w.org}/shop`)).status, 200);
  const small = (await ali.browser.post("tokens", { name: "small", scopes: ["requests"] })).token;
  const r = await post({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "read_file", arguments: { path: "src/shop.js" } } }, { authorization: `Bearer ${small}` }); assert.equal(r.status, 403); assert.match(r.headers.get("www-authenticate")!, /insufficient_scope.*scope="requests code:read"/);
});
test("sign-in: the official client connects by address alone, and a person says yes", async () => {
  let to: URL | undefined, saved: any, info: any, verifier = "";
  const place = `${w.url}/mcp/${w.org}/shop`, provider: any = { redirectUrl: "http://localhost:33418/callback", clientMetadata: { client_name: "Test agent", redirect_uris: ["http://localhost:33418/callback"], grant_types: ["authorization_code", "refresh_token"], response_types: ["code"], token_endpoint_auth_method: "none" }, clientInformation: () => info, saveClientInformation: (i: any) => { info = i; }, tokens: () => saved, saveTokens: (t: any) => { saved = t; }, redirectToAuthorization: (u: URL) => { to = u; }, saveCodeVerifier: (v: string) => { verifier = v; }, codeVerifier: () => verifier };
  const t = new StreamableHTTPClientTransport(new URL(place), { authProvider: provider }); await assert.rejects(new Client({ name: "test", version: "1" }).connect(t), UnauthorizedError);
  assert.equal(to!.pathname, "/oauth/authorize"); const q = Object.fromEntries(to!.searchParams), scopes = ["code:read", "notes"];
  assert.equal((await sara.browser.post("/oauth/ask", q)).name, "Test agent");
  await assert.rejects(sara.browser.post("/oauth/ask", { ...q, redirect_uri: "https://evil.example/cb" }), /did not register/); await assert.rejects(sara.browser.post("/oauth/ask", { ...q, resource: "https://other.example/mcp" }), /different server/); await assert.rejects(sara.browser.post("/oauth/ask", { ...q, code_challenge_method: "plain" }), /unsafe/);
  await assert.rejects(ali.api.post("/oauth/answer", { request: q, allow: true, project: w.project, scopes }), /Only a person/);
  assert.match((await sara.browser.post("/oauth/answer", { request: q, allow: false })).to, /error=access_denied/);
  const back = new URL((await sara.browser.post("/oauth/answer", { request: q, allow: true, project: w.project, scopes: [...scopes, "code:write"] })).to); assert.equal(back.searchParams.get("iss"), w.url); assert.equal(back.searchParams.get("state") ?? undefined, q.state);
  const code = back.searchParams.get("code")!, exchange = (more = {}) => fetch(`${w.url}/oauth/token`, { method: "POST", body: new URLSearchParams({ grant_type: "authorization_code", code, client_id: info.client_id, redirect_uri: provider.redirectUrl, code_verifier: verifier, ...more }) });
  await t.finishAuth(code); assert.equal(saved.scope, "code:read notes", "only what was asked for and allowed");
  assert.equal((await exchange()).status, 400, "a code works once");
  const c = new Client({ name: "test", version: "1" }); await c.connect(new StreamableHTTPClientTransport(new URL(place), { authProvider: provider })); assert.equal(((await c.callTool({ name: "read_note", arguments: { title: "Orders" } })) as any).structuredContent.kind, "decision"); await c.close();
  const again = await fetch(`${w.url}/oauth/token`, { method: "POST", body: new URLSearchParams({ grant_type: "refresh_token", refresh_token: saved.refresh_token, client_id: info.client_id }) }), next = await again.json(); assert.equal(again.status, 200);
  assert.equal((await post({ jsonrpc: "2.0", id: 1, method: "ping" }, { authorization: `Bearer ${saved.access_token}` })).status, 200, "other windows of the same app keep working"); assert.equal((await post({ jsonrpc: "2.0", id: 1, method: "ping" }, { authorization: `Bearer ${next.access_token}` })).status, 200);
  const row = (await sara.browser.get("tokens")).find((x: any) => x.app); assert.equal(row.name, "Test agent"); await sara.browser.raw("DELETE", `tokens/${row.id}`);
  assert.equal((await post({ jsonrpc: "2.0", id: 1, method: "ping" }, { authorization: `Bearer ${next.access_token}` })).status, 401); assert.equal((await post({ jsonrpc: "2.0", id: 1, method: "ping" }, { authorization: `Bearer ${saved.access_token}` })).status, 401); assert.equal((await fetch(`${w.url}/oauth/token`, { method: "POST", body: new URLSearchParams({ grant_type: "refresh_token", refresh_token: next.refresh_token, client_id: info.client_id }) })).status, 400);
  assert.equal(createHash("sha256").update(verifier).digest("base64url"), q.code_challenge);
});

test("an admin shapes what agents may use, and each connection can be narrower", async () => {
  const list = async () => (await (await modern("tools/list")).json()).result.tools.map((t: any) => t.name) as string[], use = async (name: string, args = {}) => (await (await modern("tools/call", { name, arguments: args })).json()).result;
  await assert.rejects(sara.browser.raw("PUT", "mcp", { off: ["search"] }), /role/); await assert.rejects(ali.api.post("mcp/try", { tool: "project_brief" }), /Only a person/);
  await ali.browser.raw("PUT", "mcp", { off: ["production_status", "made_up"], say: "Prices are in cents." });
  assert.match((await (await modern("tools/list")).json()).result.tools.find((t: any) => t.name === "production_status").description, /^SWITCHED OFF/, "agents see that it is off"); assert.match((await use("production_status")).content[0].text, /switched production_status off/); assert.match((await (await modern("server/discover")).json()).result.instructions, /Prices are in cents/);
  const page = await ali.browser.get("mcp"), mine = page.connections.find((c: any) => c.name === "agent"); assert.ok(mine.calls > 0); assert.ok(page.calls.some((c: any) => c.tool === "production_status" && !c.ok)); assert.equal(page.tools.filter((t: any) => t.fits && !t.on).length, 1); assert.ok(!JSON.stringify(page).includes("cancel orders"), "what agents asked is not kept");
  assert.equal((await sara.browser.get("mcp")).connections.length, 0, "others see only their own"); await assert.rejects(sara.browser.raw("PUT", `tokens/${mine.id}`, { tools: [] }), /has ended/);
  await ali.browser.raw("PUT", `tokens/${mine.id}`, { tools: ["search", "fetch"] }); assert.deepEqual((await list()).sort(), ["fetch", "search"]); assert.match((await use("project_brief")).content[0].text, /This connection may not/);
  // An admin can take away from someone else's agent, not add to it.
  const hers = (await sara.browser.post("tokens", { name: "hers", scopes: ["requests"] })).token, id = (await ali.browser.get("mcp")).connections.find((c: any) => c.name === "hers").id; assert.ok(hers);
  await sara.browser.raw("PUT", `tokens/${id}`, { tools: ["search", "fetch"] }); await ali.browser.raw("PUT", `tokens/${id}`, { tools: ["search"] }); await assert.rejects(ali.browser.raw("PUT", `tokens/${id}`, { tools: ["search", "fetch"] }), /Only its owner/); await assert.rejects(ali.browser.raw("PUT", `tokens/${id}`, { tools: null }), /Only its owner/);
  const tried = await ali.browser.post("mcp/try", { tool: "search", arguments: { query: "orders" } }); assert.equal(tried.ok, true); assert.ok(tried.result.results.length); await assert.rejects(ali.browser.post("mcp/try", { tool: "give_command", arguments: { title: "x", task: "y" } }), /Only tools that read/); await assert.rejects(ali.browser.post("mcp/try", { tool: "production_status" }), /switched/);
  // The program in a linked folder follows the same switches.
  const c = new Client({ name: "t", version: "1" }); await c.connect(new StdioClientTransport({ command: process.execPath, args: ["--disable-warning=ExperimentalWarning", "src/cli.ts", "mcp", ali.root], env: { ...process.env } as Record<string, string> }));
  const names = (await c.listTools()).tools.map((t) => t.name); assert.ok(names.includes("start_work")); assert.match(c.getInstructions()!, /Prices are in cents/); assert.equal((await c.callTool({ name: "list_requests", arguments: { which: "open" } }) as any).isError, undefined); assert.match((await c.callTool({ name: "agent_status", arguments: {} }) as any).content[0].text, /online/); await c.close();
  await ali.browser.raw("PUT", "mcp", { off: [], say: "" }); await ali.browser.raw("PUT", `tokens/${mine.id}`, { tools: null }); assert.equal((await list()).length, 45);
});
test("a request for a teammate is not lost when the tool is off: the admins see it, and one press makes it", async () => {
  await ali.browser.raw("PUT", "mcp", { turn: ["ask_teammate", "plan_goal"], on: false }); const hers = (await sara.browser.post("tokens", { name: "Sara's AI", scopes: ["requests", "notes"] })).token;
  const ask = async (title: string) => (await (await post({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "ask_teammate", arguments: { title, need: "A login for our tests", to: "Ali" } } }, { authorization: `Bearer ${hers}` })).json()).result;
  const no = await ask("Test accounts"); assert.equal(no.isError, true); assert.match(no.content[0].text, /admins were asked.*request is kept/s); await ask("Test accounts");
  const before = (await ali.browser.get("requests")).length, page = await ali.browser.get("mcp"), kept = page.wishes.filter((x: any) => x.tool === "ask_teammate"); assert.equal(kept.length, 1, "asked twice is one"); assert.equal(kept[0].title, "Test accounts"); assert.equal(kept[0].user, "Sara"); assert.ok(!JSON.stringify(page.wishes).includes("A login"), "only its title is shown");
  assert.equal((await sara.browser.get("mcp")).wishes.length, 1); await assert.rejects(sara.browser.raw("PUT", "mcp", { turn: ["ask_teammate"], on: true }), /role/);
  assert.equal((await (await ali.browser.raw("PUT", "mcp", { turn: ["ask_teammate"], on: true })).json()).requests, 1);
  const all = await ali.browser.get("requests"), made = all.find((r: any) => r.title === "Test accounts"); assert.equal(all.length, before + 1); assert.equal(made.state, "pending", "a person still says yes"); assert.ok(!(await ali.browser.get("mcp")).wishes.some((x: any) => x.tool === "ask_teammate"));
  const now = await ali.browser.get("mcp"); assert.equal(now.tools.find((t: any) => t.name === "plan_goal").on, false, "one switch leaves the others alone"); assert.equal(now.changed.by, "Ali"); assert.match(now.changed.detail, /switched on: ask_teammate/);
  const log = await ali.browser.get("log"); assert.ok(log.some((a: any) => a.action === "mcp.set" && a.actor === "Ali")); await assert.rejects(sara.browser.get("log"), /role/); await ali.browser.raw("PUT", "mcp", { turn: ["plan_goal"], on: true });
  // A connection without the permission can be given it later, by its owner only.
  const small = (await sara.browser.post("tokens", { name: "small one", scopes: ["notes"] })).token, id = (await sara.browser.get("mcp")).connections.find((c: any) => c.name === "small one").id, tryIt = () => post({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "ask_teammate", arguments: { title: "Later", need: "x", to: "Ali" } } }, { authorization: `Bearer ${small}` });
  const r = await tryIt(); assert.equal(r.status, 403); assert.match((await r.json()).error, /\/setup/); await assert.rejects(ali.browser.raw("PUT", `/me/connections/${id}`, { requests: true }), /has ended/); await sara.browser.raw("PUT", `/me/connections/${id}`, { requests: true }); assert.equal((await tryIt()).status, 200);
});

test("an agent by address says what it does, and its words name the versions and link its conversation", async () => {
  const { token: key } = await sara.browser.post("tokens", { name: "Antigravity", scopes: ["code:read", "requests", "notes"] });
  const use = async (name: string, args: object) => { const r = (await (await post({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }, { authorization: `Bearer ${key}` })).json() as any).result; return r.isError ? r.content[0].text : r.structuredContent; };
  assert.match(await use("finish_work", { message: "x" }), /Call start_work first/);
  await sara.ws.pull(); await ali.api.post("intent", { what: "Rename the shop", files: ["src/shop.js"] });
  const s = await use("start_work", { what: "Adding slots", files: ["src/slots.js", "src/shop.js"] }); assert.equal(s.teammates_close_to_this[0].who, "Ali"); await ali.api.post("intent", { what: "" });
  assert.equal((await ali.browser.get("brief")).members.find((m: any) => m.name === "Sara").doing, "Adding slots");
  write(sara.root, { "src/slots.js": "export const slots = [];\n" }); await sara.ws.publish("Update src/slots.js", pass, { auto: true });
  write(ali.root, { "src/other.js": "1\n" }); await ali.ws.publish("Update src/other.js", pass, { auto: true });
  const list = async () => (await ali.browser.get("versions?after=0")).map((v: any) => v.message); assert.ok((await list()).includes("Adding slots"));
  const done = await use("finish_work", { message: "Delivery slots, because shops asked" }); assert.equal(done.versions.length, 1); assert.equal(done.versions[0].what, "Delivery slots, because shops asked");
  const names = await list(); assert.ok(names.includes("Delivery slots, because shops asked") && names.includes("Update src/other.js") && !names.includes("Adding slots"), "only its own versions get new words");
  assert.equal((await ali.browser.get("brief")).members.find((m: any) => m.name === "Sara").doing, null);
  // Written down after the work, it still leads to the version.
  await use("save_chat", { title: "Slots", text: "Two hours each.", files: ["src/slots.js"] }); assert.deepEqual((await use("search_chats", { version: done.versions[0].version })).conversations.map((c: any) => c.title), ["Slots"]);
});
test("a request says who has to do something, and an agent can wait for that instead of asking again", async () => {
  const { token: key } = await sara.browser.post("tokens", { name: "Waits", scopes: ["requests"] });
  const use = async (name: string, args: object) => (await (await post({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }, { authorization: `Bearer ${key}` })).json() as any).result.structuredContent;
  const r = await use("ask_teammate", { title: "Opening hours", need: "For each day", to: "Ali" }), now = await use("request_status", { id: r.id }); assert.match(now.waiting_for, /^Ali to approve it\. Only a person/); assert.match(now.history[0].at, /^20\d\d-.*Z$/);
  const from = Date.now(); setTimeout(() => ali.browser.post(`requests/${r.id}/decline`, { reason: "Not now" }).catch(() => ali.browser.post(`requests/${r.id}/cancel`, {})), 1200);
  const later = await use("request_status", { id: r.id, wait_seconds: 30 }); assert.notEqual(later.state, "pending"); assert.ok(Date.now() - from < 15_000, "it answers when something happened, not at the end");
});

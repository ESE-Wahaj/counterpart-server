import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { after, before, test } from "node:test";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { pass, world, write } from "./helpers.ts";

// One connection for all projects of a person, and the first steps of each member.
let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, second = "", other: { org: string; id: string };
const id = async (b: any, org: string, slug: string) => (await b.get("/me")).projects.find((p: any) => p.org === org && p.slug === slug).id as string;
before(async () => {
  w = await world(); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile");
  write(ali.root, { "src/shop.js": `app.post("/orders", placeOrder);\n` }); await ali.ws.publish("Start", pass);
  await ali.browser.post("notes", { title: "Orders", kind: "decision", body: "Orders are never deleted." });
  await ali.browser.raw("PUT", "mcp", { say: "Prices are in cents." });
  const r = await ali.browser.post(`/orgs/${w.org}/projects`, { name: "Garden", about: "Plants and pots", mode: "notes" }); second = await id(ali.browser, w.org, r.slug);
  await ali.browser.raw("POST", `/projects/${second}/notes`, { title: "Watering orders", kind: "note", body: "Water the plants at six." });
  // A project of Sara's own, which Ali is not in.
  const mine = (await sara.browser.get("/me")).orgs.find((o: any) => o.own) ?? await sara.browser.post("/orgs", { name: "Sara alone" }), s = await sara.browser.post(`/orgs/${mine.slug}/projects`, { name: "Secret garden" }); other = { org: mine.slug, id: await id(sara.browser, mine.slug, s.slug) };
  await sara.browser.raw("POST", `/projects/${other.id}/notes`, { title: "Hidden orders", kind: "note", body: "Nobody else reads this." });
});
after(() => w.end());

const form = (o: Record<string, string>) => ({ method: "POST", body: new URLSearchParams(o) });
/** What an agent and a person do together: register, ask, press Allow, and get a token. */
async function connect(b: any, answer: object, at = "/mcp", name = "Agent") {
  const back = "http://localhost:4100/callback", verifier = randomBytes(32).toString("base64url");
  const client = (await (await fetch(`${w.url}/oauth/register`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ client_name: name, redirect_uris: ["http://127.0.0.1/callback"] }) })).json()).client_id;
  const request = { client_id: client, redirect_uri: back, response_type: "code", code_challenge: createHash("sha256").update(verifier).digest("base64url"), code_challenge_method: "S256", resource: `${w.url}${at}`, scope: "code:read requests notes production offline_access" };
  const to = new URL((await b.post("/oauth/answer", { request, allow: true, scopes: ["code:read", "requests", "notes"], ...answer })).to), res = await fetch(`${w.url}/oauth/token`, form({ grant_type: "authorization_code", code: to.searchParams.get("code")!, client_id: client, redirect_uri: back, code_verifier: verifier }));
  return { client, ...(await res.json()) } as { client: string; access_token: string; refresh_token: string; scope: string };
}
const raw = (token: string, method: string, params: any = {}, at = "/mcp") => fetch(`${w.url}${at}`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${token}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
const user = (token: string, at?: string) => async (name: string, args: any = {}) => { const j = await (await raw(token, "tools/call", { name, arguments: args }, at)).json(); if (!j.result || j.result.isError) throw new Error(j.result?.content[0].text ?? j.error?.message ?? j.error); return j.result.structuredContent ?? j.result.content[0].text; };
const rowOf = async (b: any, name: string) => (await b.get("/me/access")).tokens.find((t: any) => t.name === name);

test("one connection works in every project of its owner, and in no other", async () => {
  const t = await connect(sara.browser, { every: true, name: "Sara's agent" }); assert.equal(t.scope, "code:read requests notes");
  const c = new Client({ name: "test", version: "1" }); await c.connect(new StreamableHTTPClientTransport(new URL(`${w.url}/mcp`), { requestInit: { headers: { authorization: `Bearer ${t.access_token}` } } }));
  const guide = c.getInstructions()!; assert.ok(guide.length <= 4096, "agents cut what is longer"); assert.match(guide, new RegExp(`${w.org}/shop`)); assert.match(guide, /Do not wait to be asked/); assert.ok(!guide.includes("garden") || guide.includes(`${other.org}/`));
  const { tools } = await c.listTools(); assert.ok(tools.some((x) => x.name === "list_projects") && !tools.some((x) => x.name === "report_tests")); assert.ok(tools.every((x) => x.title && x.annotations?.readOnlyHint !== undefined && (x.name === "list_projects" || (x.inputSchema.properties as any).project))); await c.close();
  const use = user(t.access_token), all = (await use("list_projects")).projects.map((p: any) => p.project); assert.deepEqual(all.sort(), [`${w.org}/shop`, `${other.org}/secret-garden`].sort(), "not Garden, where she was not added");
  await assert.rejects(use("get_context", { task: "orders" }), /Say which project.*\/shop/);
  const ctx = await use("get_context", { task: "cancel orders", project: `${w.org}/shop` }); assert.equal(ctx.in_project, `${w.org}/shop`); assert.equal(ctx.team_instructions, "Prices are in cents."); assert.equal(ctx.knowledge[0].title, "Orders");
  await assert.rejects(use("get_context", { task: "x", project: `${w.org}/garden` }), /No project here matches/); await assert.rejects(use("get_context", { task: "x", project: second }), /No project here matches/);
  // A search in all of them, and each find opens without naming the project again.
  const found = await use("search", { query: "orders" }); assert.deepEqual(found.searched.sort(), all.sort()); assert.ok(found.results.some((r: any) => r.project === `${other.org}/secret-garden`)); assert.ok(!JSON.stringify(found).includes("Watering"));
  for (const r of found.results) assert.ok((await use("fetch", { id: r.id })).text.length > 3, r.id);
  await assert.rejects(use("fetch", { id: `${w.org}/garden|n:1` }), /No project here matches/);
  await use("write_note", { project: "Secret Garden", title: "By name", body: "Works" }); assert.equal((await use("read_note", { project: `${other.org}/secret-garden`, title: "By name" })).body, "Works");
  await assert.rejects(use("write_note", { title: "Nowhere", body: "x" }), /Say which project/);
});

test("the folder's git address finds the project, however it is written", async () => {
  const t = await connect(ali.browser, { every: true, name: "By folder" }), use = user(t.access_token);
  w.db.sql(`INSERT INTO github (project_id, repo, branch, mode, installation) VALUES ('${w.project}', 'Acme/Shop-Web', 'main', 'pull', 1)`);
  for (const at of ["git@github.com:acme/shop-web.git", "https://github.com/Acme/Shop-Web", "ssh://git@github.com/acme/shop-web.git", "https://x:y@github.com/acme/shop-web.git/", "acme/shop-web", "github.com/acme/shop-web"]) assert.equal((await use("get_context", { task: "orders", project: at })).in_project, `${w.org}/shop`, at);
  const none = await use("list_projects", { repository: "git@github.com:somebody/else.git" }); assert.equal(none.projects.length, 0); assert.match(none.next, /none of the/);
  assert.equal((await use("list_projects", { repository: "https://github.com/acme/shop-web.git" })).projects[0].project, `${w.org}/shop`);
  w.db.sql(`DELETE FROM github WHERE project_id = '${w.project}'`);
});

test("only the chosen projects, more by one press, and none that the person may not open", async () => {
  await assert.rejects(connect(sara.browser, { projects: [second] }), /No such project/); await assert.rejects(connect(sara.browser, { projects: [] }), /at least one/); await assert.rejects(connect(sara.browser, {}), /Pick a project/);
  await assert.rejects(connect(sara.browser, { every: true }, `/mcp/${w.org}/shop`), /asked for one project/);
  const t = await connect(sara.browser, { projects: [w.project], name: "Chosen" }), use = user(t.access_token), row = await rowOf(sara.browser, "Chosen"); assert.deepEqual(row.reaches, [w.project]); assert.equal(row.kind, "account");
  assert.equal((await use("project_brief")).in_project, `${w.org}/shop`, "with one project it need not be named");
  await sara.browser.raw("PUT", `/me/connections/${row.id}`, { add: other.id }); assert.equal((await use("list_projects")).projects.length, 2);
  await assert.rejects(sara.browser.raw("PUT", `/me/connections/${row.id}`, { add: second }), /No such project/); await assert.rejects(ali.browser.raw("PUT", `/me/connections/${row.id}`, { every: true }), /has ended/);
  await sara.browser.raw("PUT", `/me/connections/${row.id}`, { projects: [other.id] }); assert.deepEqual((await use("list_projects")).projects.map((p: any) => p.project), [`${other.org}/secret-garden`]);
  await sara.browser.raw("DELETE", `/me/access/tokens/${row.id}`); assert.equal((await raw(t.access_token, "ping")).status, 401);
});

test("the address of one project works with it too, and stays inside", async () => {
  const t = await connect(sara.browser, { every: true, name: "Inside" }), at = `/mcp/${w.org}/shop`, use = user(t.access_token, at);
  assert.equal((await use("project_brief")).project.name ?? (await use("project_brief")).project, "Shop"); const names = (await (await raw(t.access_token, "tools/list", {}, at)).json()).result.tools.map((x: any) => x.name); assert.ok(!names.includes("list_projects"));
  assert.equal((await raw(t.access_token, "ping", {}, `/mcp/${w.org}/garden`)).status, 403); assert.equal((await raw(t.access_token, "ping", {}, "/mcp/no/where")).status, 403);
  // It opens nothing but the agent's own door.
  const api = (p: string) => fetch(`${w.url}/api/${p}`, { headers: { authorization: `Bearer ${t.access_token}` } }).then((r) => r.status);
  for (const p of [`projects/${w.project}/brief`, `orgs/${w.org}`, "me/access"]) assert.equal(await api(p), 403, p);
  const page = await fetch(`${w.url}/mcp`, { headers: { accept: "text/html" }, redirect: "manual" }); assert.equal(page.status, 303); assert.equal(page.headers.get("location"), "/setup"); assert.equal((await fetch(`${w.url}/mcp`, { headers: { accept: "text/event-stream" } })).status, 405);
});

test("an admin sees it, narrows it here, ends it here, or keeps such connections out", async () => {
  const t = await connect(sara.browser, { every: true, name: "Watched" }), use = user(t.access_token), mine = () => ali.browser.get("mcp").then((m: any) => m.connections.find((c: any) => c.name === "Watched"));
  const row = await mine(); assert.equal(row.every, true); assert.equal((await sara.browser.get("mcp")).connections.some((c: any) => c.name === "By folder"), false, "a member sees only their own");
  await ali.browser.raw("PUT", `tokens/${row.id}`, { tools: ["search", "fetch"] }); await assert.rejects(use("project_brief", { project: `${w.org}/shop` }), /may not use this tool/); assert.ok(await use("project_brief", { project: `${other.org}/secret-garden` }), "only in this project");
  await assert.rejects(ali.browser.raw("PUT", `tokens/${row.id}`, { tools: null }), /Only its owner/); await sara.browser.raw("PUT", `tokens/${row.id}`, { tools: null }); assert.ok(await use("project_brief", { project: `${w.org}/shop` }));
  await ali.browser.raw("PUT", "mcp", { apart: true }); await assert.rejects(use("project_brief", { project: `${w.org}/shop` }), /No project here matches/); assert.equal(await mine(), undefined); await ali.browser.raw("PUT", "mcp", { apart: false }); assert.ok(await mine());
  await ali.browser.raw("DELETE", `tokens/${row.id}`); assert.equal(await mine(), undefined); assert.deepEqual((await use("list_projects")).projects.map((p: any) => p.project), [`${other.org}/secret-garden`], "her other projects go on");
});

test("leaving a project closes it at once, and coming back does not open a chosen one again", async () => {
  const t = await connect(sara.browser, { projects: [w.project, other.id], name: "Leaving" }), use = user(t.access_token), him = (await sara.browser.get("/me")).id; assert.equal((await use("list_projects")).projects.length, 2);
  await ali.browser.raw("PUT", `members/${him}`, { role: null }); assert.equal((await use("list_projects")).projects.length, 1); await assert.rejects(use("project_brief", { project: `${w.org}/shop` }), /No project here matches/);
  await ali.browser.raw("PUT", `members/${him}`, { role: "write" }); assert.equal((await use("list_projects")).projects.length, 1);
});

test("a helper who was let in for a day comes as a person, without their agents", async () => {
  const t = await connect(ali.browser, { every: true, name: "Helper" }), use = user(t.access_token), me = (await ali.browser.get("/me")).id, org = `(SELECT id FROM orgs WHERE slug = '${other.org}')`;
  w.db.sql(`INSERT INTO org_members (org_id, user_id, role, visitor) VALUES (${org}, '${me}', 'admin', true)`);
  assert.equal((await ali.browser.raw("GET", `/projects/${other.id}/brief`)).status, 200); assert.ok(!(await use("list_projects")).projects.some((p: any) => p.project.startsWith(`${other.org}/`))); assert.equal((await raw(t.access_token, "ping", {}, `/mcp/${other.org}/secret-garden`)).status, 403);
  w.db.sql(`DELETE FROM org_members WHERE org_id = ${org} AND user_id = '${me}'`);
});

test("the sign-in renews itself, and a copied one ends for both", async () => {
  const t = await connect(sara.browser, { every: true, name: "Renewed" }), renew = (r: string) => fetch(`${w.url}/oauth/token`, form({ grant_type: "refresh_token", refresh_token: r, client_id: t.client }));
  const next = await (await renew(t.refresh_token)).json(); assert.equal((await raw(t.access_token, "ping")).status, 200, "another window of the same app keeps working"); assert.equal((await raw(next.access_token, "ping")).status, 200);
  // The second window renews with what it still has. Both go on, each with its own, and each can renew again.
  const other = await (await renew(t.refresh_token)).json(); for (const x of [next, other]) assert.equal((await raw(x.access_token, "ping")).status, 200);
  const later = await (await renew(other.refresh_token)).json(); assert.equal((await raw(later.access_token, "ping")).status, 200); assert.equal((await raw(next.access_token, "ping")).status, 200);
  assert.equal((await fetch(`${w.url}/oauth/token`, form({ grant_type: "refresh_token", refresh_token: t.refresh_token, client_id: "cpc_somebody_else" }))).status, 400, "only the app it belongs to");
  assert.equal((await ali.browser.get("/me")).id.length > 0, true); assert.equal(w.db.sql("SELECT count(*) FROM tokens WHERE name = 'Renewed'"), "1", "it is still one connection");
  // Many at the same moment, as after a computer wakes up: all get through, up to the limit.
  const many = await Promise.all(Array.from({ length: 20 }, () => renew(t.refresh_token))), good = many.filter((r) => r.status === 200).length; assert.ok(good >= 8 && good <= 12, `${good} of 20`);
  w.db.sql("UPDATE spent_refresh SET at = at - 1200000"); assert.equal((await renew(t.refresh_token)).status, 400); for (const x of [t, next, other, later]) assert.equal((await raw(x.access_token, "ping")).status, 401, "a copy that comes back late ends all of it");
  assert.ok((await ali.browser.get(`/orgs/${w.org}/audit`)).some((a: any) => a.action === "token.copied")); assert.ok((await (await fetch(`${w.url}/.well-known/oauth-authorization-server`)).json()).scopes_supported.includes("offline_access"));
});

test("each member sees their own first steps, and an admin sees who is set up", async () => {
  const omar = await w.person("Omar", ""), at = "start", my = async () => (await omar.browser.get(at)); w.db.sql(`DELETE FROM tokens WHERE user_id = (SELECT id FROM users WHERE id = '${(await omar.browser.get("/me")).id}') AND kind = 'device'`); w.db.sql(`DELETE FROM first_uses WHERE user_id = '${(await omar.browser.get("/me")).id}'`);
  let s = await my(); assert.equal(s.me.agents, 0); assert.equal(s.me.used, null); assert.equal(s.team, null, "only admins see the others"); assert.equal(s.project.shared, true);
  const t = await connect(omar.browser, { every: true, name: "Omar's agent" }); s = await my(); assert.equal(s.me.agents, 1); assert.equal(s.me.used, null, "connected is not yet working"); assert.deepEqual(s.connections.map((c: any) => c.here), [true]);
  await user(t.access_token)("project_brief"); s = await my(); assert.ok(s.me.used > 0); assert.equal(s.me.gave, false);
  await user(t.access_token)("write_note", { title: "My first", body: "Hello" }); assert.equal((await my()).me.gave, true);
  const seen = (await ali.browser.get(at)).team.find((p: any) => p.name === "Omar"); assert.equal(seen.agents, 1); assert.ok(seen.used); assert.ok(!("email" in seen));
  await assert.rejects(omar.browser.post(`start/${s.me.id}`, {}), /role/); await assert.rejects(ali.browser.post(`start/${s.me.id}`, {}), /sends no email/); await assert.rejects(ali.api.get("start"), /Only a person/);
});

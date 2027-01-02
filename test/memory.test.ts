import assert from "node:assert/strict";
import { createServer } from "node:http";
import { after, before, test } from "node:test";
import { until, world } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, token = ""; const heard: string[] = [];
const chat = createServer((q, r) => { let t = ""; q.on("data", (d) => (t += d)); q.on("end", () => { heard.push(JSON.parse(t).text); r.end("ok"); }); });
before(async () => {
  await new Promise<void>((r) => chat.listen(0, "127.0.0.1", r));
  w = await world({ CALL_PRIVATE: "1", SERVER_KEY: "k".repeat(40) }); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile");
  token = (await ali.browser.post("tokens", { name: "Claude on the old laptop", scopes: ["code:read", "requests", "notes", "production"] })).token;
});
after(async () => { chat.close(); await w.end(); });
const call = async (name: string, args = {}, key = token) => (await (await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", authorization: `Bearer ${key}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) })).json()).result;
const use = async (name: string, args = {}) => { const r = await call(name, args); if (r.isError) throw new Error(r.content[0].text); return r.structuredContent ?? r.content[0].text; };

test("a decision always comes up, and a question finds a note that uses other words", async () => {
  await ali.browser.post("notes", { title: "No secrets in the repository", kind: "decision", body: "# Why\nPasswords stay in the vault, because the repository is copied everywhere." });
  await ali.browser.post("notes", { title: "Buttons are round", kind: "decision", body: "It looks friendlier." });
  await ali.api.post("notes", { title: "How a change goes live", body: "Merge it, and the server picks it up." }); await ali.api.post("notes", { title: "Lunch", body: "The place at the corner." });
  const c = await use("get_context", { task: "Store the Stripe API key for the new payments integration" }), all = [...c.knowledge, ...c.team_decisions];
  assert.ok(all.some((n: any) => n.title === "No secrets in the repository")); assert.equal(c.team_decisions.find((d: any) => d.title === "Buttons are round").says, "It looks friendlier.", "a rule comes along even when no word fits");
  assert.ok(!JSON.stringify(c).includes("Lunch"));
  const find = async (query: string) => (await use("search", { query })).results.map((r: any) => r.title);
  assert.equal((await find("how do I ship to production"))[0], "How a change goes live"); assert.deepEqual(await find("where do passwords go"), ["No secrets in the repository"]); assert.deepEqual(await find("lunch"), ["Lunch"]);
  assert.deepEqual(await find("how do I"), []); assert.deepEqual(await find("'); DROP TABLE notes; --"), []); await find("' | !! & <-> \\ :*");
});
test("an agent can propose a decision, but only a person puts it in force", async () => {
  const made = await use("write_note", { title: "Use Redis", body: "Sessions are slow.", kind: "decision" }); assert.match(made.next, /until a person accepts/);
  const now = async () => (await use("get_context", { task: "make sessions with redis" })), names = (c: any) => [...c.knowledge, ...c.team_decisions].map((n: any) => n.title);
  assert.ok(!names(await now()).includes("Use Redis")); assert.ok(!(await use("project_brief")).decisions.some((d: any) => d.title === "Use Redis")); assert.equal((await use("read_note", { title: "Use Redis" })).state, "proposed");
  const n = (await ali.browser.get("notes")).find((x: any) => x.title === "Use Redis"); assert.equal(n.app, "Claude on the old laptop");
  await assert.rejects(ali.api.post(`notes/${n.number}/accept`), /Only a person/); await assert.rejects(ali.browser.post(`notes/${n.number}/accept`, { edition: 9 }), /a moment ago/);
  await sara.browser.post(`notes/${n.number}/accept`, { edition: 1 }); assert.ok(names(await now()).includes("Use Redis"));

  await assert.rejects(use("write_note", { title: "Use Redis", body: "Never mind.", kind: "decision", mode: "replace" }), /Read the note/);
  const { edition } = await use("read_note", { title: "Use Redis" }); await use("write_note", { title: "Use Redis", body: "Never mind.", kind: "note", mode: "replace", edition });
  let note = await ali.browser.get(`notes/${n.number}`); assert.deepEqual([note.body, note.kind, note.proposal.body, note.proposal.app], ["Sessions are slow.", "decision", "Never mind.", "Claude on the old laptop"]);
  assert.match((await ali.api.post("notes", { number: n.number, edition: 1, title: "Use Redis", body: "From a folder", kind: "decision" })).state, /proposed/, "a linked folder is an agent's way in too");
  await ali.browser.post(`notes/${n.number}/refuse`); note = await ali.browser.get(`notes/${n.number}`); assert.deepEqual([note.proposal, note.state, note.edition], [null, "accepted", 1]);

  await use("write_note", { title: "Use Redis", body: "For sessions and queues.", kind: "decision", mode: "replace", edition: 1 }); await ali.browser.post(`notes/${n.number}/accept`);
  note = await ali.browser.get(`notes/${n.number}`); assert.deepEqual([note.body, note.edition, note.editions.length], ["For sessions and queues.", 2, 2]);
  await use("write_note", { title: "Use Redis", body: "Old idea", kind: "decision", mode: "replace", edition: 2 }); w.db.sql(`UPDATE notes SET edition = 3 WHERE number = ${n.number} AND title = 'Use Redis'`); await assert.rejects(ali.browser.post(`notes/${n.number}/accept`), /changed after this was proposed/);
  await ali.browser.post(`notes/${n.number}/review`, { at: Date.now() - 1000 }); assert.equal((await use("project_brief")).decisions.find((d: any) => d.title === "Use Redis").to_be_reviewed, true);
  await ali.browser.post(`notes/${n.number}/right`); assert.equal((await ali.browser.get(`notes/${n.number}`)).reviewBy, null);
  await ali.browser.post(`notes/${n.number}/retire`); assert.ok(!names(await now()).includes("Use Redis"));
  const said = (await ali.browser.get(`/orgs/${w.org}/audit`)).map((a: any) => `${a.action} ${a.detail}`).join("\n"); assert.match(said, /decision\.proposed Use Redis \(with Claude on the old laptop\)/); assert.match(said, /decision\.accepted/); assert.match(said, /decision\.retired/);
});
test("a pinned note is read first and an agent cannot change it by itself", async () => {
  const n = await ali.browser.post("notes", { title: "Start here", body: "Run it with npm start." }); await ali.browser.post(`notes/${n.number}/pin`, { on: true });
  assert.equal((await use("project_brief")).read_first[0].title, "Start here"); assert.equal((await use("get_context", { task: "colours of the map" })).knowledge[0].title, "Start here");
  await use("write_note", { title: "Start here", body: "More", mode: "add" }); assert.equal((await ali.browser.get(`notes/${n.number}`)).body, "Run it with npm start.");
});
test("a real key is refused, and a link to nothing is said", async () => {
  await assert.rejects(ali.browser.post("notes", { title: "Stripe", body: `Use ${"sk_live_"}${"4eC39HqLyjWDarjtT1zdp7dc"}` }), /looks like a real/); await assert.rejects(use("write_note", { title: "AWS", body: `AKIA${"IOSFODNN7EXAMPLQ"}` }), /looks like a real/);
  const r = await ali.browser.post("notes", { title: "Links", body: "[[Lunch]] [[Nowhere]] [[#99]] [[GET /orders]] [[100%_x]]" }); assert.deepEqual(r.missing.sort(), ["#99", "100%_x", "Nowhere"]);
  assert.deepEqual((await use("write_note", { title: "Links", body: "ok", mode: "add" })).links_to_nothing.sort(), ["#99", "100%_x", "Nowhere"]);
});
test("a team hears when a decision changes, and the address stays secret", async () => {
  const at = `http://127.0.0.1:${(chat.address() as any).port}/T0/very-secret`; await assert.rejects(sara.browser.raw("PUT", "alerts", { hook: at }), /role/); await assert.rejects(ali.browser.raw("PUT", "alerts", { hook: "http://127.0.0.1:9/x" }), /Nobody answered/);
  await ali.browser.raw("PUT", "alerts", { hook: at }); assert.equal(heard.length, 1); assert.ok(!JSON.stringify(await ali.browser.get("alerts")).includes("very-secret")); assert.equal(w.db.sql("SELECT count(*) FROM alerts WHERE encode(sealed, 'escape') LIKE '%very-secret%'"), "0");
  await use("write_note", { title: "Ship on <!channel> Fridays", body: "Yes.", kind: "decision" }); await until("the news", () => heard.length > 1);
  assert.match(heard[1]!, /Ali's AI \(Claude on the old laptop\) proposed the decision "Ship on &lt;!channel&gt; Fridays"\nhttp.*\/notes\/\d+$/);
});
test("a project that keeps notes only offers nothing that needs code", async () => {
  const p = (await ali.browser.post(`/orgs/${w.org}/projects`, { name: "Only notes", mode: "notes" })).id, was = ali.browser.project; ali.browser.project = p;
  assert.equal((await ali.browser.get("/me")).projects.find((x: any) => x.id === p).mode, "notes"); const key = (await ali.browser.post("tokens", { name: "x", scopes: ["code:read", "code:write", "requests", "notes", "production"] })).token;
  const ask = async (method: string) => (await (await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", authorization: `Bearer ${key}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "x", version: "1" } } }) })).json()).result;
  assert.deepEqual((await ask("tools/list")).tools.map((t: any) => t.name).sort(), ["agent_run", "answer_question", "ask_for_secret", "ask_for_tests", "ask_teammate", "check_keys", "fetch", "get_context", "import_api", "list_agents", "list_calls", "list_requests", "post_message", "project_brief", "read_chat", "read_messages", "read_note", "read_sheet", "request_status", "reserve", "run_agent", "run_calls", "save_call", "save_chat", "search", "search_chats", "secret_status", "send_call", "test_runs", "whats_new", "withdraw_request", "write_note", "write_rows"]); assert.match((await ask("initialize")).instructions, /The code itself is not here/);
  assert.match((await call("read_file", { path: "a" }, key)).content[0].text, /notes only/);
  const nothing = (await ali.browser.get("mcp")).tools.find((t: any) => t.name === "read_file"); assert.deepEqual([nothing.on, nothing.switched, nothing.fits], [false, true, false]);
  await assert.rejects(ali.browser.raw("PUT", `/projects/${p}`, { mode: "some" }), /notes only/); await ali.browser.raw("PUT", `/projects/${p}`, { mode: "all", about: "Everything" }); assert.equal((await ask("tools/list")).tools.length, 45); ali.browser.project = was;
});
test("a refresh token that comes back later ends the whole connection", async () => {
  const p = w.db.sql("SELECT id FROM projects WHERE name = 'Shop'").trim(), { createHash } = await import("node:crypto"), sha = (t: string) => createHash("sha256").update(t).digest("hex");
  w.db.sql(`INSERT INTO tokens (id, hash, kind, user_id, project_id, name, scopes, client, refresh, refresh_until, expires) SELECT 'conn', '${sha("a")}', 'access', '${ali.id}', '${p}', 'Copied', '{notes}', NULL, '${sha("one")}', 9999999999999, 9999999999999`);
  const c = (await (await fetch(`${w.url}/oauth/register`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ client_name: "t", redirect_uris: ["http://localhost:1/x"] }) })).json()).client_id; w.db.sql(`UPDATE tokens SET client = '${c}' WHERE id = 'conn'`);
  const renew = async (t: string) => { const r = await fetch(`${w.url}/oauth/token`, { method: "POST", body: new URLSearchParams({ grant_type: "refresh_token", refresh_token: t, client_id: c }) }); return { status: r.status, ...(await r.json() as any) }; };
  const one = await renew("one"); assert.equal(one.status, 200); assert.equal((await renew("one")).status, 200); const two = await renew(one.refresh_token); assert.equal(two.status, 200, "asking twice at once ends nothing");
  w.db.sql("UPDATE spent_refresh SET at = at - 1200000"); assert.equal((await renew("one")).status, 400); assert.equal((await renew(two.refresh_token)).status, 400, "the thief's copy and the real one both end"); assert.equal(w.db.sql("SELECT count(*) FROM tokens WHERE id = 'conn'"), "0");
});

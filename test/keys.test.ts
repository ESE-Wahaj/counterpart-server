import assert from "node:assert/strict";
import { createServer } from "node:http";
import { after, test } from "node:test";
import { freePort, pass, world, write } from "./helpers.ts";

const port = await freePort(), seen: any[] = []; let round = 0, live = "", postmanName = "One order";
const json = (r: any, s: number, v: unknown) => { r.writeHead(s, { "content-type": "application/json" }); r.end(JSON.stringify(v)); };
const shop = createServer((q, r) => { let b = ""; q.on("data", (d) => (b += d)).on("end", () => {
  const u = new URL(q.url!, "http://x"), auth = q.headers.authorization ?? "", at = u.pathname; seen.push({ method: q.method, at, auth, key: q.headers["x-api-key"], query: u.search, body: b, type: q.headers["content-type"] });
  if (at === "/token") { const f = new URLSearchParams(b); if (f.get("client_secret") !== "client-secret-77") return json(r, 401, { error: "invalid_client" }); live = `made-token-${++round}`; return json(r, 200, { access_token: live, expires_in: 600 }); }
  if (at === "/api/login") return json(r, 200, { data: { token: "signed-in-4711" } });
  if (at === "/api/me") return json(r, ["Bearer rider-key-123", "Bearer admin-key-456", "Bearer signed-in-4711", `Bearer ${live || "?"}`, `Basic ${Buffer.from("ann:pass-word-9").toString("base64")}`].includes(auth) || q.headers["x-api-key"] === "head-key-88" || u.searchParams.get("api_key") === "query-key-99" ? 200 : 401, { you: auth || "nobody" });
  if (at === "/api/admin") return json(r, auth === "Bearer admin-key-456" ? 200 : auth ? 403 : 401, {});
  if (at === "/api/open") return json(r, 200, {});
  if (at === "/v3/api-docs") return json(r, 200, { openapi: "3.0.0", info: { title: "Self told" }, servers: [{ url: `http://127.0.0.1:${port}/api` }], paths: { "/me": { get: { summary: "Who am I", responses: { 200: { description: "ok" } } } } } });
  // Postman's own service, as far as we use it.
  if (at === "/collections") return q.headers["x-api-key"] === "PMAK-good" ? json(r, 200, { collections: [{ uid: "1-a", name: "Shop" }, { uid: "1-b", name: "Broken" }] }) : json(r, 401, {});
  if (at === "/collections/1-a") return json(r, 200, { collection: { info: { name: "Shop", _postman_id: "abc" }, auth: { type: "bearer", bearer: [{ key: "token", value: "do-not-keep" }] }, item: [{ name: "Orders", item: [{ id: "x1", name: postmanName, request: { method: "GET", url: { raw: "{{base}}/orders/:id" } } }, { id: "x2", name: "Make one", request: { method: "POST", url: { raw: "{{base}}/orders" }, body: { mode: "urlencoded", urlencoded: [{ key: "a", value: "b c" }] } } }] }] } });
  if (at === "/collections/1-b") return json(r, 200, { collection: { info: { name: "Broken" }, item: [] } });
  json(r, 404, {});
}); }).listen(port, "127.0.0.1");
after(() => { shop.closeAllConnections(); shop.close(); });
const at = `http://127.0.0.1:${port}`;
const w = await world({ CALL_PRIVATE: "1", SERVER_KEY: "k".repeat(40), POSTMAN_API_URL: at }), ali = await w.person("Ali", "server"), sara = await w.person("Sara", "app"), reader = await w.person("Rob", "look", { role: "read" });
const token = (await ali.browser.post("tokens", { name: "Claude", scopes: ["code:read", "requests", "notes"] })).token;
const use = async (name: string, args = {}) => { const r = (await (await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", authorization: `Bearer ${token}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) })).json()).result; if (r.isError) throw new Error(r.content[0].text); return r.structuredContent; };
const auths = [{ name: "Rider", kind: "bearer", token: "{{key_rider}}", check: "/me", main: true }, { name: "Admin", kind: "bearer", token: "{{key_admin}}", check: "/me" }, { name: "Old", kind: "bearer", token: "{{key_old}}", check: "/me" }, { name: "Head", kind: "header", key: "X-Api-Key", value: "{{key_head}}", check: "/me" }, { name: "Asked", kind: "query", key: "api_key", value: "{{key_query}}", check: "/me" }, { name: "Basic", kind: "basic", user: "ann", pass: "{{key_basic}}", check: "/me" }, { name: "Machine", kind: "client", url: `${at}/token`, id: "shop", secret: "{{key_client}}", check: "/me" }, { name: "Open", kind: "bearer", token: "{{key_rider}}", check: "/open" }];
const hidden = { key_rider: "rider-key-123", key_admin: "admin-key-456", key_old: "ended-key-000", key_head: "head-key-88", key_query: "query-key-99", key_basic: "pass-word-9", key_client: "client-secret-77" }, env = { name: "Test", url: `${at}/api`, vars: {}, hidden, writes: false, agents: true, auths };
let id = "";

test("every kind of key signs in, is tested with and without it, and is never shown", async () => {
  await assert.rejects(ali.browser.raw("PUT", "envs", { ...env, auths: [{ name: "Bare", kind: "bearer", token: "real-key-in-the-open" }] }), /hidden value/);
  await assert.rejects(ali.browser.raw("PUT", "envs", { ...env, auths: [{ name: "Lost", kind: "bearer", token: "{{nowhere}}" }] }), /no such value/);
  await assert.rejects(sara.browser.raw("PUT", "envs", env), /role/);
  id = (await (await ali.browser.raw("PUT", "envs", env)).json() as any).id;
  const r = await sara.browser.post<any>("calls/check", { env: id }), by = Object.fromEntries(r.keys.map((k: any) => [k.name, k.state]));
  assert.deepEqual(by, { Rider: "works", Admin: "works", Old: "refused", Head: "works", Asked: "works", Basic: "works", Machine: "works", Open: "unproven" }, JSON.stringify(r.keys));
  const all = JSON.stringify([r, await sara.browser.get("calls")]); for (const k of Object.values(hidden)) assert.ok(!all.includes(k), k);
  assert.equal((await sara.browser.get<any>("calls")).envs[0].checked.Old.state, "refused"); assert.equal((await sara.browser.get<any>("calls")).log.length, 0, "a test of a key is not something a person sent");
  await assert.rejects(reader.browser.post("calls/check", { env: id }), /role|read only/);
});
test("a call uses the usual key, another one, or none, and a made token is renewed when it ends", async () => {
  const send = (call: object, more = {}) => sara.browser.post<any>("calls/send", { env: id, call, ...more }), me = { method: "GET", path: "/me" };
  const usual = await send(me); assert.equal(usual.status, 200); assert.equal(usual.key, "Rider"); assert.equal(seen.at(-1).auth, "Bearer rider-key-123"); assert.ok(!JSON.stringify(usual).includes("rider-key-123"), "also not when the server repeats it");
  await send({ ...me, auth: "admin" }); assert.equal(seen.at(-1).auth, "Bearer admin-key-456"); assert.equal((await send({ ...me, auth: "none" })).status, 401); await assert.rejects(send({ ...me, auth: "Nobody" }), /no key called Nobody/);
  await send({ ...me, headers: { Authorization: "Basic {{key_basic}}" } }); assert.match(seen.at(-1).auth, /^Basic pass/, "the call's own header wins over the usual key");
  const one = await send({ ...me, auth: "Machine" }), before = round; assert.equal(one.status, 200); assert.ok(!JSON.stringify(one).includes(live)); await send({ ...me, auth: "Machine" }); assert.equal(round, before, "a token is kept while it is good"); live = "ended"; assert.equal((await send({ ...me, auth: "Machine" })).status, 200); assert.equal(round, before + 1);
  const each = await sara.browser.post<any>("calls/each", { env: id, call: { method: "GET", path: "/admin" } }); assert.deepEqual(each.keys.slice(0, 3).map((k: any) => [k.name, k.status]), [["none", 401], ["Rider", 403], ["Admin", 200]]);
  const typed = await send(me, { once: { kind: "bearer", token: "admin-key-456" } }); assert.equal(typed.status, 200); assert.ok(!w.db.sql("SELECT coalesce(string_agg(to_jsonb(call_log)::text, ''), '') FROM call_log").includes("admin-key-456"));
});
test("a saved call can be the key, and keys stay when only the address of an environment changes hands", async () => {
  const { saved } = await ali.browser.post<any>("calls", { calls: [{ title: "Sign in", method: "POST", path: "/login", body: "{}", take: { token: "data.token" } }, { title: "Me", method: "GET", path: "/me", auth: "Signed" }] });
  await ali.browser.raw("PUT", "envs", { ...env, id, hidden: Object.fromEntries(Object.keys(hidden).map((k) => [k, null])), auths: [...auths, { name: "Signed", kind: "login", call: saved[0], check: "/me" }] });
  assert.equal((await sara.browser.post<any>("calls/check", { env: id, names: ["Signed"] })).keys[0].state, "works", "signing in may be a POST even where only reading is allowed");
  await ali.browser.raw("PUT", "envs", { ...env, id, name: "Staging", hidden: Object.fromEntries(Object.keys(hidden).map((k) => [k, null])), auths: undefined }); assert.equal((await ali.browser.get<any>("calls")).envs[0].auths.length, 9);
});
test("any address can be tried by a person, never by an agent, and nothing of the team goes along", async () => {
  const r = await sara.browser.post<any>("calls/send", { env: "any", url: at, call: { method: "POST", path: "/api/open", body: "{}" }, once: { kind: "header", key: "X-Api-Key", value: "mine-only-1" } }); assert.equal(r.status, 200); assert.equal(seen.at(-1).key, "mine-only-1"); assert.equal(seen.at(-1).auth, "");
  await assert.rejects(sara.browser.post("calls/send", { env: "any", url: at, call: { method: "GET", path: "/{{key_rider}}" } }), /no value/); await assert.rejects(use("send_call", { environment: "any", path: "/me" }), /environment/i);
});
test("an agent sees the names of the keys, tests them, and sends with one", async () => {
  const l = await use("list_calls"); assert.deepEqual(l.environments[0].keys.slice(0, 3).map((k: any) => [k.name, k.usual, k.last_test]), [["Rider", true, "works"], ["Admin", false, "works"], ["Old", false, "refused"]]);
  assert.equal((await use("check_keys", { keys: ["Admin"] })).keys[0].state, "works"); assert.equal((await use("send_call", { path: "/admin", method: "GET", key: "Admin" })).status, 200); assert.ok(!JSON.stringify(l).includes("admin-key-456"));
});
test("a whole Postman account comes in at once, again without doubles, and never over the team's own changes", async () => {
  await assert.rejects(ali.browser.post("calls/postman", { key: "wrong" }), /refused this key/); await assert.rejects(sara.browser.post("calls/postman", { key: "PMAK-good" }), /role|admin/i);
  assert.deepEqual((await ali.browser.post<any>("calls/postman", { key: "PMAK-good" })).map((c: any) => c.name), ["Shop", "Broken"]);
  const { id: source, result } = await ali.browser.post<any>("calls/sources", { kind: "postman", key: "PMAK-good" }); assert.equal(result.new, 2); assert.equal(result.left_out.length, 1); assert.deepEqual(result.values_needed.sort(), ["id"]);
  const find = async (t: string) => (await sara.browser.get<any>("calls")).calls.find((c: any) => c.title === t), order = await find("One order"); assert.equal(order.path, "/orders/{{id}}"); assert.equal(order.folder, "Orders"); assert.equal(order.headers.Authorization, undefined, "the usual key signs in"); assert.equal(result.key.kind, "bearer"); assert.equal((await find("Make one")).body, "a=b%20c");
  assert.ok(!JSON.stringify(await ali.browser.get("calls")).includes("PMAK")); assert.ok(!w.db.sql("SELECT encode(sealed, 'escape') FROM api_sources").includes("PMAK-good"));
  assert.deepEqual((({ new: n, changed, same }) => [n, changed, same])(await use("import_api", { from: "source" })), [0, 0, 2]);
  postmanName = "One order, please"; assert.equal((await use("import_api", { from: "source", name: "Postman" })).changed, 1);
  const now = await find("One order, please"); await sara.browser.post("calls", { calls: [{ ...now, title: "Ours" }] }); postmanName = "Theirs"; const r = await use("import_api", { from: "source" }); assert.deepEqual([r.changed, r.changed_by_your_team], [0, ["Theirs"]]); assert.ok(await find("Ours"));
  await ali.browser.raw("DELETE", `calls/sources/${source}`); await assert.rejects(use("import_api", { from: "source" }), /connected yet/); assert.ok(await find("Ours"));
});
test("an API that describes itself is found at the usual places, and the routes of the code become calls", async () => {
  const dry = await use("import_api", { from: "address", address: at, try_only: true }); assert.deepEqual([dry.title, dry.already_there, dry.new], ["Self told", 1, 0]);
  await assert.rejects(use("import_api", { from: "address", address: "http://127.0.0.1:1" }), /environment of this project/); await assert.rejects(ali.browser.post("calls/whole", { from: "address", address: `${at}/api/open` }), /no OpenAPI description/);
  write(ali.root, { "server.js": "app.get('/orders/:id', a);\napp.get('/bills/:bill/lines', b);\napp.post('/bills', c);\n", "docs/openapi.json": JSON.stringify({ openapi: "3.0.0", info: { title: "Filed" }, paths: { "/filed": { get: { responses: {} } } } }) }); await ali.ws.publish("Start", pass);
  const r = await use("import_api", { from: "code" }); assert.deepEqual([r.new, r.already_there], [2, 1], JSON.stringify(r)); assert.equal((await sara.browser.get<any>("calls")).calls.find((c: any) => c.title === "GET /bills/:bill/lines").path, "/bills/{{bill}}/lines");
  assert.equal((await use("import_api", { from: "files" })).new, 1); await assert.rejects(use("import_api", { from: "content", content: "{}" }), /neither/);
  assert.equal((await use("import_api", { from: "content", content: JSON.stringify({ openapi: "3.1.0", info: { title: "Given" }, paths: { "/given": { delete: { responses: { 204: {} } } } } }) })).new, 1);
});
test("the end", async () => { await w.end(); });

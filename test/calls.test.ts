import assert from "node:assert/strict";
import { createServer } from "node:http";
import { after, test } from "node:test";
import { freePort, world } from "./helpers.ts";

const port = await freePort(), seen: any[] = [];
const shop = createServer((q, r) => { let b = ""; q.on("data", (d) => (b += d)).on("end", () => {
  seen.push({ method: q.method, url: q.url, key: q.headers["x-api-key"], auth: q.headers.authorization, type: q.headers["content-type"], body: b });
  const say = (s: number, v: unknown, h = {}) => { r.writeHead(s, { "content-type": "application/json", ...h }); r.end(typeof v === "string" ? v : JSON.stringify(v)); }, u = q.url!.split("?")[0]!;
  if (u === "/api/login") return say(200, { data: { token: "session-4711", user: { id: 7 } } }, { "set-cookie": "sid=very-private; Path=/" });
  if (u === "/api/me") return q.headers.authorization === "Bearer session-4711" ? say(200, { id: 7, name: "Ann" }) : say(401, { error: "sign in" });
  if (u === "/api/echo") return say(200, { key: q.headers["x-api-key"], text: `you sent ${q.headers["x-api-key"]}` });
  if (u === "/api/orders" && q.method === "POST") return say(201, { id: 12, table: JSON.parse(b).table });
  if (u === "/api/away") return say(302, "", { location: "http://127.0.0.1:1/" });
  say(404, { error: "nothing here" });
}); }).listen(port, "127.0.0.1");
after(() => { shop.closeAllConnections(); shop.close(); });
const home = `http://127.0.0.1:${port}/api`;

test("a team saves calls, sends them with hidden values, chains them, and so does an agent when it may", async () => {
  const w = await world({ CALL_PRIVATE: "1", SERVER_KEY: "k".repeat(40) }), ali = await w.person("Ali", "server"), sara = await w.person("Sara", "app"), send = (who: typeof ali, call: object, more = {}) => who.browser.post("calls/send", { call, ...more }) as Promise<any>;
  await assert.rejects(send(ali, { method: "GET", path: "/me" }), /no environment yet/);
  await assert.rejects(sara.browser.raw("PUT", "envs", { name: "Test", url: home }), /role/);
  const { id } = await (await ali.browser.raw("PUT", "envs", { name: "Test", url: home, vars: { table: "4" }, hidden: { api_key: "hush-hush-99" }, writes: false, agents: false })).json() as any;
  const shown = await sara.browser.get<any>("calls"); assert.deepEqual(shown.envs[0].hidden, ["api_key"]); assert.ok(!JSON.stringify(shown).includes("hush-hush"), "a hidden value is never shown");

  const echo = await send(sara, { method: "GET", path: "/echo", headers: { "X-Api-Key": "{{api_key}}" } }); assert.equal(seen.at(-1).key, "hush-hush-99"); assert.equal(echo.status, 200); assert.ok(!JSON.stringify(echo).includes("hush-hush"), "also not when the server repeats it"); assert.match(echo.body, /\[hidden\]/);
  await assert.rejects(send(sara, { method: "GET", path: "/me", headers: { Authorization: "Bearer real-token" } }), /readable by the whole team/);
  await assert.rejects(send(sara, { method: "POST", path: "/orders", body: "{}" }), /reading only/); await assert.rejects(send(sara, { method: "GET", path: "/{{nothing}}" }), /no value for nothing/); await assert.rejects(send(sara, { method: "GET", path: "http://example.com/" }), /only the path/);
  assert.equal((await send(sara, { method: "GET", path: "/away" })).status, 302, "it follows nobody elsewhere");
  // The host cannot be changed through a value either.
  await send(sara, { method: "GET", path: "/{{x}}" }, { vars: { x: "@evil.example/" } }); assert.ok(seen.at(-1).url.startsWith("/api/"));

  await ali.browser.raw("PUT", "envs", { id, name: "Test", url: home, vars: { table: "4" }, hidden: { api_key: null }, writes: true, agents: false });
  await assert.rejects(ali.browser.raw("PUT", "envs", { id, name: "Test", url: "https://other.example", hidden: { api_key: null } }), /not carried over/);
  const login = { folder: "Orders", title: "Sign in", method: "POST", path: "/login", body: "{}", expect: { status: 200 }, take: { token: "data.token" } }, me = { folder: "Orders", title: "Who am I", method: "GET", path: "/me", headers: { Authorization: "Bearer {{token}}" }, expect: { status: 200, json: { id: "<number>", name: "<string>" } } }, order = { folder: "Orders", title: "Order", method: "POST", path: "/orders", body: '{"table":"{{table}}"}', expect: { status: 201, json: { table: "<number>" } } };
  const { saved } = await ali.browser.post<any>("calls", { calls: [login, me, order] }); assert.deepEqual(saved, [1, 2, 3]);
  const first = await send(sara, login); assert.deepEqual(first.took, { token: "session-4711" }); assert.ok(first.ok); assert.ok(!JSON.stringify(first.headers).includes("very-private"));
  const who = await send(sara, me, { vars: first.took }); assert.ok(who.ok && who.checks.length === 2); const wrong = await send(sara, order); assert.equal(seen.at(-1).body, '{"table":"4"}'); assert.equal(seen.at(-1).type, "application/json"); assert.equal(wrong.ok, false); assert.match(wrong.checks[1].detail, /table should be a number but was string/);

  const all = await sara.browser.get<any>("calls"); assert.equal(all.calls.length, 3); assert.ok(all.log.length >= 5); assert.ok(!JSON.stringify(all.log).includes("session-4711"), "the list of what was sent holds no values");
  await sara.browser.post("calls", { ...me, number: 2, edition: 1, title: "Me" }); await assert.rejects(ali.browser.post("calls", { ...me, number: 2, edition: 1, title: "Mine" }), /Somebody else changed/);

  // An agent
  const token = await sara.browser.post<any>("tokens", { name: "Claude", scopes: ["requests", "notes"] }), tool = async (name: string, args = {}) => { const r = await (await fetch(`${w.url}/mcp/${w.org}/shop`, { method: "POST", headers: { authorization: `Bearer ${token.token}`, "content-type": "application/json", accept: "application/json, text/event-stream" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) })).json() as any; return r.result.isError ? `ERROR ${r.result.content[0].text}` : JSON.parse(r.result.content[0].text); };
  assert.equal((await tool("list_calls")).calls.length, 3); assert.match(await tool("send_call", { number: 2 }), /Agents may not send/);
  await ali.browser.raw("PUT", "envs", { id, name: "Test", url: home, vars: { table: "4" }, hidden: { api_key: null }, writes: true, agents: true });
  const ran = await tool("run_calls", { folder: "orders" }); assert.equal(ran.worked, 2); assert.equal(ran.failed, 1); assert.match(ran.results[2].wrong[0], /number/);
  assert.equal((await tool("send_call", { method: "GET", path: "/me" })).status, 401); assert.equal((await tool("save_call", { title: "Health", method: "GET", path: "/health" })).number, 4); assert.equal((await tool("list_calls", { search: "health" })).calls[0].saved_by, "Sara");
  await assert.rejects(ali.browser.raw("DELETE", `envs/${"nope"}/x`)); await ali.browser.raw("DELETE", `envs/${id}`); assert.equal((await ali.browser.get<any>("calls")).envs.length, 0);
  await w.end();
});

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { after, before, test } from "node:test";
import { join } from "node:path";
import { groups, readApi } from "../src/shared/import.ts";
import { readYaml } from "../src/shared/yaml.ts";
import { until, world, write } from "./helpers.ts";

const POSTMAN = JSON.stringify({ info: { name: "Shop", schema: "https://schema.getpostman.com/json/collection/v2.1.0/collection.json" }, auth: { type: "bearer" }, variable: [{ key: "baseUrl", value: "https://staging.shop.test/api" }, { key: "apiKey", value: "real-value" }], item: [
  { name: "Orders", item: [
    { name: "All orders", request: { method: "GET", header: [{ key: "Authorization", value: "Bearer real-value" }, { key: "X-Shop", value: "7" }], url: { raw: "{{baseUrl}}/orders?limit=5&api_key=real-value", query: [{ key: "limit", value: "5" }, { key: "api_key", value: "real-value" }] } }, response: [{ code: 200, body: '{"orders":[],"total":3}' }] },
    { name: "One order", request: { method: "GET", url: { raw: "{{baseUrl}}/orders/:id", variable: [{ key: "id", value: "" }] } }, response: [] },
    { name: "New order", event: [{ listen: "test", script: { exec: ["pm.response.to.have.status(201);"] } }], request: { method: "POST", url: "{{baseUrl}}/orders", body: { mode: "raw", raw: '{"item":"tea","password":"real-value"}' } } }] },
  { name: "Upload", request: { method: "POST", url: "{{baseUrl}}/upload", body: { mode: "formdata", formdata: [{ key: "f", type: "file" }] } } }] });
const OPENAPI = `openapi: 3.0.3
info: {title: Shop, version: "1"}
servers: [{url: "https://{env}.shop.test/api", variables: {env: {default: staging}}}]
security: [{key: []}]
paths:
  /users/{id}:
    parameters:
      - {name: id, in: path, required: true, schema: {type: integer}, example: 4}
    get:
      tags: [Users]
      summary: One user
      responses:
        "200":
          description: ok
          content:
            application/json:
              schema: {$ref: "#/components/schemas/User"}
    delete:
      tags: [Users]
      deprecated: true
      responses: {"204": {description: gone}}
  /users:
    post:
      tags: [Users]
      requestBody:
        required: true
        content: {application/json: {schema: {$ref: "#/components/schemas/New"}}}
      responses: {"201": {description: made}}
components:
  schemas:
    New: {type: object, required: [email], properties: {email: {type: string, format: email}, age: {type: integer}}}
    User:
      allOf:
        - $ref: "#/components/schemas/New"
        - type: object
          required: [id, boss]
          properties: {id: {type: integer}, boss: {$ref: "#/components/schemas/User"}, note: {type: string}}
`;
test("a Postman collection becomes calls, without anybody's keys", () => {
  const r = readApi(POSTMAN); assert.deepEqual([r.kind, r.base, r.found.length, r.skipped.length], ["Postman", "https://staging.shop.test", 3, 1]); assert.ok(!JSON.stringify(r).includes("real-value"));
  assert.deepEqual(r.found[0]!.call, { name: "All orders", method: "GET", path: "/api/orders?limit=5", headers: { "X-Shop": "7" }, expect: { status: 200, json: { orders: "<array>", total: "<number>" } } });
  assert.deepEqual(r.found[1]!.left, ["id"]); assert.match(r.found[1]!.note.join(), /guess/); assert.deepEqual(r.found[2]!.call.body, { item: "tea", password: "example" }); assert.equal(r.found[2]!.call.expect.status, 201); assert.ok(!/guess/.test(r.found[2]!.note.join()));
  assert.deepEqual(groups(r.found).map((g) => [g.title, g.contract.length]), [["Orders", 3]]);
});
test("an OpenAPI file promises only what it guarantees", () => {
  const r = readApi(OPENAPI); assert.deepEqual([r.kind, r.base, r.skipped.length], ["OpenAPI", "https://staging.shop.test/api", 1]);
  const [one, made] = r.found; assert.equal(one!.call.path, "/users/4"); assert.deepEqual(Object.keys((one!.call.expect.json as any)).sort(), ["boss", "email", "id"]); assert.equal((one!.call.expect.json as any).id, "<number>"); assert.match(one!.note.join(), /sign-in/);
  assert.deepEqual([made!.call.body, made!.call.expect], [{ email: "someone@example.com" }, { status: 201 }]);
  assert.throws(() => readApi("hello: 1"), /not a Postman/); assert.throws(() => readApi("{"), /not valid JSON/);
});
test("YAML is read as written, or refused", () => {
  assert.deepEqual(readYaml("a: &x {b: 'it''s'} # c\nd: *x\ne: >-\n  one\n  two\nf:\n- 1\n- g: |\n    x\n    y\n  h: \"3\"\n"), { a: { b: "it's" }, d: { b: "it's" }, e: "one two", f: [1, { g: "x\ny\n", h: "3" }] });
  for (const bad of ["a: 1\na: 2", "a: [1", "a:\n\t- 1", "a: !!binary x", "a: *no", "? a\n: b"]) assert.throws(() => readYaml(bad), /Line \d+ of the file/, bad);
  assert.equal((readYaml("__proto__: {x: 1}\na: 1") as any).x, undefined); assert.equal(({} as any).x, undefined);
});

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, base = "", total: unknown = 3; const got: { method: string; url: string; auth?: string | undefined }[] = [];
const app = createServer((q, r) => { got.push({ method: q.method!, url: q.url!, auth: q.headers.authorization }); const out = (s: number, v: unknown) => { r.writeHead(s, { "content-type": "application/json" }); r.end(JSON.stringify(v)); };
  if (q.url!.startsWith("/api/orders") && q.method === "GET") return q.headers.authorization === "Bearer staging-key" ? out(200, { orders: [], total, more: 1 }) : out(401, { error: `no ${q.headers.authorization}` }); if (q.url === "/api/away") { r.writeHead(302, { location: "/api/orders" }); return r.end(); } out(q.method === "POST" ? 201 : 404, {}); });
before(async () => { await new Promise<void>((r) => app.listen(0, "127.0.0.1", r)); base = `http://127.0.0.1:${(app.address() as any).port}`; w = await world({ CALL_PRIVATE: "1", SERVER_KEY: "k".repeat(40) }); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); });
after(async () => { app.close(); await w.end(); });
const checked = async () => { await ali.browser.post("promises/check"); await until("the check", async () => (await ali.browser.get("staging")).busy === false && (await ali.browser.get("staging")).checked); return (await ali.browser.get("brief")).stagingPromises; };

test("existing calls become promises that every agent sees, and nothing is added twice", async () => {
  const list = groups(readApi(POSTMAN).found.filter((f) => !f.left.length)); assert.deepEqual(await sara.api.post("promises/import", { groups: list, from: "shop.json" }), { promises: [1], calls: 2, already: 0 }); assert.deepEqual(await ali.browser.post("promises/import", { groups: list }), { promises: [], calls: 0, already: 2 });
  await assert.rejects(ali.browser.post("promises/import", { groups: [{ title: "x", contract: [{ name: "x", method: "GET", path: "/x", headers: { Authorization: "Bearer x" }, expect: { status: 200 } }] }] }), /carries Authorization/);
  assert.deepEqual((await ali.browser.get("requests")).filter((r: any) => r.id === 1), [], "nobody asked for it to be built"); const b = await ali.browser.get("brief"); assert.deepEqual([b.promises.length, b.stagingPromises.length], [0, 1]);
  const { token } = await ali.browser.post("tokens", { name: "a", scopes: ["requests", "notes", "code:read"] }), r = (await (await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", authorization: `Bearer ${token}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "project_brief", arguments: {} } }) })).json()).result.structuredContent;
  assert.deepEqual(r.must_keep_working[0].calls, ["GET /api/orders?limit=5 -> 200", "POST /api/orders -> 201"]);
  write(ali.root, { "a.js": "1\n" }); await ali.ws.publish("Code is shared without them", async () => ({ ok: true, checks: "passed" as const, detail: "", promises: [] }));
});
test("promises are checked on the running app, without its code", async () => {
  await assert.rejects(ali.browser.post("promises/check"), /Set the address/); await assert.rejects(sara.browser.raw("PUT", "staging", { url: base }), /role/); await assert.rejects(ali.api.post("promises/check"), /Set the address/);
  await ali.browser.raw("PUT", "staging", { url: `${base}/`, header: "Authorization", value: "Bearer staging-key" }); assert.ok(!JSON.stringify(await ali.browser.get("staging")).includes("staging-key"));
  let [p] = await checked(); assert.deepEqual([p.works, p.detail.split("\n")], [true, ["✓ All orders", "– New order: not called, because it changes data"]]); assert.ok(!got.some((g) => g.method === "POST"));
  total = "3"; [p] = await checked(); assert.equal(p.works, false); assert.match(p.detail, /response\.total should be a number but was string/); total = 3;
  await ali.browser.raw("PUT", "staging", { url: base, header: "Authorization", writes: true }); [p] = await checked(); assert.equal(p.works, true); assert.ok(got.some((g) => g.method === "POST"));
  await assert.rejects(ali.browser.raw("PUT", "staging", { url: "http://localhost:1", header: "Authorization" }), /not carried over/);
  await ali.browser.raw("PUT", "staging", { url: base, header: "Authorization", value: "Bearer wrong-value" }); [p] = await checked(); assert.match(p.detail, /expected status 200 but got 401/); assert.ok(!p.detail.includes("wrong-value"));
  await ali.browser.post("promises/import", { groups: [{ title: "Away", contract: [{ name: "Away", method: "GET", path: "/api/away", expect: { status: 200 } }] }] }); p = (await checked()).find((x: any) => x.title === "Away"); assert.match(p.detail, /got 302/, "a redirect is not followed");
});
test("a build machine checks with a token alone, and its result shows for everyone", async () => {
  const { token } = await ali.browser.post("tokens", { name: "CI", scopes: ["requests"] });
  const run = (...args: string[]) => new Promise<{ code: number | null; out: string }>((done) => { const c = spawn(process.execPath, ["--disable-warning=ExperimentalWarning", join(import.meta.dirname, "../src/cli.ts"), "promises", ...args], { cwd: w.dir, env: { ...process.env, COUNTERPART_TOKEN: token, COUNTERPART_PROJECT: `${w.url}/${w.org}/shop` }, windowsHide: true }); let out = ""; c.stdout.on("data", (d) => (out += d)); c.stderr.on("data", (d) => (out += d)); c.on("exit", (code) => done({ code, out })); });
  let r = await run("check", "--url", base, "--header", "Authorization: Bearer staging-key"); assert.equal(r.code, 1, r.out); assert.match(r.out, /1 of 2 promises do not work/); assert.ok(!r.out.includes("staging-key"));
  const all = (await ali.browser.get("brief")).stagingPromises; assert.equal(all.find((p: any) => p.id === 1).works, true); await ali.browser.post(`promises/${all.find((p: any) => p.title === "Away").id}/release`, {});
  r = await run("check", "--url", base, "--header", "Authorization: Bearer staging-key"); assert.equal(r.code, 0, r.out); assert.match((await run()).out, /✓ #1 Orders/);
  write(w.dir, { "api.yaml": OPENAPI }); r = await run("import", "api.yaml", "--dry-run"); assert.match(r.out, /GET \/users\/4 -> 200/); assert.match(r.out, /Nothing was changed/); assert.equal((await ali.browser.get("brief")).stagingPromises.length, 1); r = await run("import", "api.yaml"); assert.match(r.out, /Added 2 calls as 1 promises/);
});
test("a server on the internet never calls its own network", async () => {
  const o = await world({ SERVER_KEY: "k".repeat(40) }), bo = await o.person("Bo", "web");
  try { await assert.rejects(bo.browser.raw("PUT", "staging", { url: "http://example.com" }), /https/); for (const u of ["https://127.0.0.1", "https://localhost", "https://[::1]", "https://169.254.169.254", "https://10.0.0.8"]) { await bo.browser.raw("PUT", "staging", { url: u }); await bo.browser.post("promises/import", { groups: [{ title: u, contract: [{ name: u, method: "GET", path: `/${u.length}${u.at(-1) === "]" ? "b" : u.at(-1)}`, expect: { status: 200 } }] }] }); o.db.sql("SELECT 1"); await assert.rejects(bo.browser.post("promises/check"), /private network|Too many|quickly/); await assert.rejects(bo.browser.raw("PUT", "alerts", { hook: u }), /private network/); } }
  finally { await o.end(); }
});

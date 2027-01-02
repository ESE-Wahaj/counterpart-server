import assert from "node:assert/strict";
import { test } from "node:test";
import { type Example, answerFor, FORMATS, keep, openApi, rowsOf, sampleBody, SAMPLES, starter, typesOf, usual } from "../src/shared/answers.ts";
import { world } from "./helpers.ts";

test("sample data fits the name of the field and keeps the kind of value", () => {
  assert.equal(sampleBody('{"email":"x","quantity":1,"active":true,"token":"{{token}}","lines":[{"product":"a","price":2}]}', "/orders"), '{\n  "email": "{{$email}}",\n  "quantity": {{$count}},\n  "active": true,\n  "token": "{{token}}",\n  "lines": [\n    {\n      "product": "{{$product}}",\n      "price": {{$price}}\n    }\n  ]\n}');
  assert.match(sampleBody("", "/customers"), /"phone": "\{\{\$phone\}\}"/); assert.match(sampleBody("", "/login"), /\{\{password\}\}/, "a password is a hidden value, never made up");
});
test("the usual answers fit the kind of call, and what is there stays", () => {
  const mine: Example = { name: "Mine", status: 404, kind: "application/json", body: "{}", about: "" }, of = (method: string, path: string, more = {}) => usual({ method, path, expect: {}, examples: [], ...more }).map((x) => x.status);
  assert.deepEqual(of("GET", "/orders"), [200, 401, 403, 429, 500]); assert.deepEqual(of("POST", "/orders"), [201, 400, 401, 403, 409, 422, 429, 500]); assert.deepEqual(of("DELETE", "/orders/{{id}}"), [204, 401, 403, 404, 429, 500]);
  assert.equal(usual({ method: "GET", path: "/orders/1", expect: {}, examples: [mine] }).find((x) => x.status === 404)!.name, "Mine");
  assert.deepEqual(JSON.parse(answerFor(200, { id: "<number>", email: "<string>", tags: "<array>" }).body), { id: 42, email: "ada@example.com", tags: [] });
});
test("a real answer is kept without what signs somebody in", () => {
  const k = keep({ status: 200, kind: "application/json; charset=utf-8", body: JSON.stringify({ access_token: "abc", items: Array.from({ length: 9 }, (_, i) => ({ id: i })) }) }), v = JSON.parse(k.body); assert.equal(v.access_token, "example"); assert.equal(v.items.length, 5); assert.equal(k.kind, "application/json");
});
test("an answer becomes a table and types", () => {
  const v = { page: 1, items: [{ id: 1, to: { city: "A" } }, { id: 2, note: null, to: { city: "B" } }] }; assert.deepEqual(rowsOf(v), { at: "items", head: ["id", "to", "note"], rows: [["1", '{"city":"A"}', ""], ["2", '{"city":"B"}', "null"]] }); assert.equal(rowsOf({ a: 1 }), null);
  assert.equal(typesOf(v), "export interface Answer {\n  page: number;\n  items: Item[];\n}\n\nexport interface Item {\n  id: number;\n  to: To;\n  note?: null;\n}\n\nexport interface To {\n  city: string;\n}"); assert.match(typesOf([1, "a"]), /export type Answer = \(number \| string\)\[\];/);
});
test("saved calls become an OpenAPI file that can be read back", async () => {
  const { readApi } = await import("../src/shared/import.ts"), doc: any = openApi("Shop", starter(), "https://api.example.com"); assert.equal(doc.openapi, "3.1.0"); assert.ok(doc.paths["/orders/{order_id}"].get.responses[404]); assert.ok(!JSON.stringify(doc).includes("Bearer"));
  const back = readApi(JSON.stringify(doc)); assert.equal(back.found.length, starter().length); assert.equal(back.base, "https://api.example.com"); const order = back.found.find((f) => f.call.name === "One order")!; assert.ok(order.answers!.length >= 5); assert.ok(order.answers!.some((x) => x.status === 404 && /not_found/.test(x.body)));
  const pm = readApi(JSON.stringify({ info: { name: "P" }, item: [{ name: "Me", request: { method: "GET", url: "{{u}}/me" }, response: [{ name: "Fine", code: 200, body: '{"id":1,"token":"real-one"}' }, { name: "Out", code: 401, body: "no" }] }] })); assert.deepEqual(pm.found[0]!.answers!.map((x) => [x.name, x.status, x.kind]), [["Fine", 200, "application/json"], ["Out", 401, "text/plain"]]); assert.ok(!pm.found[0]!.answers![0]!.body.includes("real-one"));
});
test("without any server, the sample shop runs from its expected answers, for people and agents", async () => {
  const w = await world({}), ali = await w.person("Ali", "server"), sara = await w.person("Sara", "app");
  await ali.browser.post("calls", { calls: starter() }); const all = (await sara.browser.get<any>("calls")).calls; assert.equal(all.length, 8); let vars = {};
  for (const c of all) { const r = await sara.browser.post<any>("calls/send", { env: "Examples", call: c, vars }); assert.ok(r.ok && r.sample, `${c.title}: ${JSON.stringify(r.checks)}`); vars = { ...vars, ...r.took }; }
  assert.deepEqual(vars, { token: "sample-token", order_id: "42" });
  const one = all.find((x: any) => x.title === "One order"), at = one.examples.findIndex((x: any) => x.status === 404), miss = await sara.browser.post<any>("calls/send", { env: "Examples", call: { ...one, example: at } }); assert.equal(miss.status, 404); assert.equal(miss.ok, false);
  assert.equal((await sara.browser.get<any>("calls")).log.length, 0, "nothing was sent, so nothing is in the list");
  // Every name the app offers is one the server knows, and none of them repeats a fixed text.
  const names = { ...one, expect: {}, examples: [{ name: "x", status: 200, kind: "application/json", body: JSON.stringify(Object.fromEntries(SAMPLES.map(([n]) => [n.slice(1), `{{${n}}}`]))) }] }, made = JSON.parse((await sara.browser.post<any>("calls/send", { env: "Examples", call: names })).body); for (const [k, v] of Object.entries(made)) assert.ok(v && !String(v).includes("{{"), k); assert.match(made.email, /@example\.com$/); assert.match(made.date, /^\d{4}-\d\d-\d\d$/);
  // Saving without examples, as an older agent does, keeps them.
  const { examples: _, ...old } = one; await sara.browser.post("calls", { ...old, title: "One" }); assert.equal((await ali.browser.get<any>("calls")).calls.find((x: any) => x.number === one.number).examples.length, one.examples.length);
  await assert.rejects(sara.browser.post("calls", { title: "x", method: "GET", path: "/x", examples: [{ status: 200, body: `{"key":"sk_live_${"a1B2c3D4".repeat(4)}"}` }] }), /real/); await assert.rejects(sara.browser.post("calls/send", { env: "Examples", call: { method: "GET", path: "/x" } }), /no expected answer yet/);
  const token = await sara.browser.post<any>("tokens", { name: "Claude", scopes: ["requests"] }), tool = async (name: string, args = {}) => (await (await fetch(`${w.url}/mcp/${w.org}/shop`, { method: "POST", headers: { authorization: `Bearer ${token.token}`, "content-type": "application/json", accept: "application/json, text/event-stream" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) })).json() as any).result.structuredContent;
  const got = await tool("send_call", { number: one.number, environment: "Examples", example: at }); assert.equal(got.status, 404); assert.match(got.note, /Nothing was sent/); assert.ok((await tool("list_calls")).calls[3].answers.length >= 5); assert.equal((await tool("run_calls", { folder: "Sample shop", environment: "Examples" })).worked, 8);
  // The results page shows more than requests now.
  const r = await ali.browser.get<any>("insights"); for (const k of ["requests", "goals", "tests", "calls", "releases", "promises"]) assert.ok(Array.isArray(r[k]), k); assert.equal((await fetch(`${w.url}/api/projects/${w.project}/insights`, { headers: { authorization: `Bearer ${token.token}` } }).then((x) => x.json()) as any).tests, undefined, "a tool gets only what its right covers");
  await w.end();
});
test("each format has something to start from", () => { for (const [l, k, b] of FORMATS) assert.ok(l && k.includes("/") && b, l); });

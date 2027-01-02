import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { world } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, rita: any, agent = "", pc = "";
before(async () => { w = await world(); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); rita = await w.person("Rita", "", { role: "read" }); agent = (await sara.browser.post("tokens", { name: "Claude Code", scopes: ["code:read", "requests", "notes"] })).token; pc = (await ali.browser.post("testers", { name: "Test PC", hours: 26, mail: false })).token; });
after(() => w.end());
const rpc = async (method: string, params: any, k = agent, h: Record<string, string> = {}) => { const r = await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${k}`, ...h }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) }); return { status: r.status, v: await r.json() as any }; };
const use = async (name: string, args: unknown, k = agent) => { const r = (await rpc("tools/call", { name, arguments: args }, k)).v.result; return { ok: !r.isError, v: r.structuredContent, text: r.content[0].text as string }; };
const modern = (name: string) => ({ "mcp-protocol-version": "2026-07-28", "mcp-method": "prompts/get", "mcp-name": name });

test("people share a table, and nobody's change is lost", async () => {
  const { number } = await ali.browser.post("sheets", { title: "Devices", about: "What we test on", columns: ["Name", { name: "Count", type: "number" }, { name: "State", type: "choice", options: ["Open", "Done"] }] });
  assert.deepEqual((await ali.browser.post(`sheets/${number}/rows`, { rows: [{ cells: { Name: "Pixel", Count: "3", state: "open" } }, { cells: { Name: "=HYPERLINK(1)" } }] })).rows, [{ row: 1 }, { row: 2 }]);
  await sara.browser.post(`sheets/${number}/rows`, { rows: [{ row: 1, edition: 1, cells: { State: "Done" } }] }); await assert.rejects(ali.browser.post(`sheets/${number}/rows`, { rows: [{ row: 1, edition: 1, cells: { Count: 4 } }] }), /Someone changed row 1/);
  const s = await ali.browser.get(`sheets/${number}`); assert.deepEqual(s.rows[0].cells, { c1: "Pixel", c2: 3, c3: "Done" }); assert.equal(s.rows[0].author, "Sara"); assert.equal((await ali.browser.get(`sheets/${number}/rows/1`)).changes[0].was.c3, "Open");
  // All or none.
  await assert.rejects(ali.browser.post(`sheets/${number}/rows`, { rows: [{ cells: { Name: "a" } }, { cells: { Count: "many" } }] }), /Row 2[\s\S]*Nothing was saved/); assert.equal((await ali.browser.get(`sheets/${number}`)).rows.length, 2);
  await assert.rejects(ali.browser.post(`sheets/${number}/rows`, { rows: [{ cells: { Name: `sk_live_${"a1B2".repeat(8)}` } }] }), /real/); await assert.rejects(rita.browser.post(`sheets/${number}/rows`, { rows: [{ cells: { Name: "x" } }] })); await assert.rejects(ali.browser.post("sheets", { title: "Requests", columns: ["a"] }), /taken/); await assert.rejects(ali.browser.post("sheets/requests/rows", { rows: [] }), /fills itself/);
  // A new name for a column keeps what is in it.
  await ali.browser.raw("PUT", `sheets/${number}`, { columns: [{ id: "c1", name: "Device" }, { id: "c3", name: "State", type: "choice", options: ["Open", "Done"] }, { name: "Owner", type: "person" }] }); assert.equal((await ali.browser.get(`sheets/${number}`)).rows[0].cells.c1, "Pixel");
  const csv = await (await ali.browser.raw("GET", `sheets/${number}/csv`)).text(); assert.match(csv, /Device,State,Owner\r\nPixel,Done,\r\n'=HYPERLINK\(1\)/);
  const back = await ali.browser.post("sheets/bring", { title: "Copy", csv }); assert.equal(back.rows, 2); assert.equal((await ali.browser.get(`sheets/${back.number}`)).rows[1].cells.c1, "=HYPERLINK(1)");
  assert.deepEqual((await ali.browser.post("sheets/bring", { sheet: number, csv: "Device;Colour\nMoto;red" })).columns_not_found, ["Colour"]);
  await assert.rejects(sara.browser.raw("DELETE", `sheets/${number}`), /made this sheet/); await ali.browser.raw("DELETE", `sheets/${back.number}`);
});
test("agents write test cases, the test computer answers them, and everyone sees the result", async () => {
  const names = (await rpc("tools/list", {}, agent)).v.result.tools.map((t: any) => t.name); assert.ok(names.includes("read_sheet") && names.includes("write_rows"));
  const made = await use("write_rows", { sheet: "Test cases", rows: [{ cells: { Case: "Log in with a wrong password", Area: "Login", Steps: "1. Open /login", Expected: "A clear message", Priority: "High" } }, { cells: { Case: "Pay by card", Area: "Checkout" } }] }); assert.ok(made.ok, made.text); assert.deepEqual(made.v.rows, ["TC-1", "TC-2"]);
  const seen = await use("read_sheet", { sheet: "Test cases" }, pc); assert.equal(seen.v.rows[0].cells.Case, "Log in with a wrong password"); assert.equal(seen.v.rows[0].last_result, "not tested yet");
  assert.ok(!(await use("write_rows", { sheet: "Test cases", rows: [{ row: 1, cells: { Area: "x" } }] }, pc)).ok, "only its own rows"); assert.ok((await use("write_rows", { sheet: "Test cases", rows: [{ cells: { Case: "Log out" } }] }, pc)).ok);
  const run = await use("report_tests", { cases: [{ case: "TC-1", result: "passed" }, { case: "Pay by card", result: "failed", detail: "Nothing happened" }, { case: "TC-99", result: "passed" }] }, pc); assert.ok(run.ok, run.text); assert.deepEqual([run.v.new_problems, run.v.cases_not_found], [["TC-2 Pay by card"], ["TC-99"]]);
  const r = await ali.browser.get(`tests/${run.v.number}`); assert.deepEqual([r.passed, r.failed], [2, 1]); assert.deepEqual(r.cases.map((x: any) => [x.n, x.result]), [[2, "failed"], [1, "passed"]]);
  const again = await use("report_tests", { cases: [{ case: 1, result: "failed" }, { case: 2, result: "passed" }] }, pc); assert.deepEqual(again.v.new_problems, ["TC-1 Log in with a wrong password"]);
  const s = await ali.browser.get("sheets/cases"); assert.deepEqual(s.rows.map((x: any) => x.last?.result), ["failed", "passed", undefined]); assert.equal((await ali.browser.get(`sheets/${s.number}/rows/2`)).results.length, 2);
  assert.ok((await use("get_context", { task: "Change the login form" })).v.broken_on_last_test_run.some((q: any) => /wrong password/.test(q.problem)));
  assert.ok((await ali.browser.get(`search?q=${encodeURIComponent("credit card checkout")}`)).some((h: any) => h.id.startsWith("s:")), "cases are found by search"); assert.match((await ali.browser.get("vault?as=json"))["Tests/Cases/TC-2 Pay by card.md"], /result: passed[\s\S]*\[\[Run 1\]\]/);
  await ali.browser.post("requests", { title: "Dark mode", need: "For the night", to: sara.id }).catch(() => ali.browser.post("requests", { title: "Dark mode", need: "For the night" }));
  assert.match(JSON.stringify((await use("read_sheet", { sheet: "Requests", find: "dark" })).v.rows), /Dark mode/); assert.equal((await ali.browser.get("sheets")).filter((x: any) => x.live).length, 3); assert.equal((await ali.browser.get("sheets/problems")).rows.length, 2);
});
test("agents get ready-made prompts, by the old and the new protocol", async () => {
  const list = (await rpc("prompts/list", {})).v.result.prompts; assert.deepEqual(list.map((p: any) => p.name), ["make_request", "start_task", "wrap_up", "tidy_memory", "write_test_cases", "explain", "hand_over"]); assert.deepEqual((await rpc("prompts/list", {}, pc)).v.result.prompts, []);
  const g = await rpc("prompts/get", { name: "start_task", arguments: { task: "Add dark mode" } }); assert.match(g.v.result.messages[0].content.text, /Add dark mode[\s\S]*get_context/);
  assert.equal((await rpc("prompts/get", { name: "start_task", arguments: {} })).v.error.code, -32602); assert.equal((await rpc("prompts/get", { name: "nope" })).v.error.code, -32602);
  assert.ok((await rpc("initialize", { protocolVersion: "2025-11-25" })).v.result.capabilities.prompts);
  const meta = { _meta: { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": { name: "t", version: "1" }, "io.modelcontextprotocol/clientCapabilities": {} } };
  assert.equal((await rpc("prompts/get", { name: "wrap_up", ...meta }, agent, modern("wrap_up"))).v.result?.resultType, "complete"); assert.equal((await rpc("prompts/get", { name: "wrap_up", ...meta }, agent, modern("other"))).status, 400);
});
test("work that ends keeps what was learned", async () => {
  assert.ok((await use("start_work", { what: "Look at the queue" })).ok); const f = await use("finish_work", { message: "Read it", learned: [{ title: "The queue is not first in, first out", body: "It sorts by price." }] }); assert.ok(f.ok, f.text); assert.deepEqual(f.v.saved_as_notes, ["The queue is not first in, first out"]);
  assert.ok((await use("start_work", { what: "Again" })).ok); assert.equal((await use("finish_work", { message: "x", learned: [{ title: "the queue is not first in, first out", body: "Twice" }] })).v.not_saved.length, 1);
});

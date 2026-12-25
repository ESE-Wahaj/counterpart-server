/**
 * How many breaking changes reach a teammate? Run: npm run benchmark
 * Plants known mistakes in a small shop API and checks each one the way Counterpart does before sharing,
 * with and without promises. No AI is used, so the result is the same every time.
 */
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runChecks, type Job } from "../src/client/verify.ts";
import { parseContract } from "../src/shared/contract.ts";

const APP = `const { createServer } = require("node:http");
const products = [{ id: 1, name: "Rice", price: 2450, stock: 12 }, { id: 2, name: "Tea", price: 680, stock: 0 }];
const orders = [];
const app = createServer(async (req, res) => {
  const send = (status, body) => { res.writeHead(status, { "content-type": "application/json" }); res.end(JSON.stringify(body)); };
  let raw = ""; for await (const part of req) raw += part;
  let body = {}; try { body = JSON.parse(raw || "{}"); } catch { return send(400, { error: "Bad JSON" }); }
  const call = req.method + " " + req.url;
  if (call === "GET /products") return send(200, products);
  if (call === "POST /login") {
    if (!body.email || !body.password) return send(400, { error: "Email and password are needed" });
    if (body.password !== "demo-pass") return send(401, { error: "Wrong email or password" });
    return send(200, { token: "t" + Date.now(), user: { id: 7, email: body.email } });
  }
  if (call === "POST /orders") {
    const p = products.find((x) => x.id === body.productId);
    if (!p || !(body.quantity > 0)) return send(400, { error: "Unknown product or quantity" });
    if (p.stock < body.quantity) return send(409, { error: p.name + " is out of stock" });
    p.stock -= body.quantity;
    const order = { id: orders.length + 1, total: p.price * body.quantity, status: "placed" };
    orders.push(order);
    return send(201, order);
  }
  if (call === "GET /orders") return send(200, orders);
  send(404, { error: "Not found" });
});
module.exports = app;
if (require.main === module) app.listen(process.env.PORT);
`;
// Typical project tests: every route answers, with the main status code.
const TESTS = `const { test, after } = require("node:test"), assert = require("node:assert"), app = require("../app.js");
const base = new Promise((r) => app.listen(0, () => r("http://127.0.0.1:" + app.address().port)));
after(() => app.close());
const post = async (path, body) => fetch(await base + path, { method: "POST", body: JSON.stringify(body) });
test("lists products", async () => { const r = await fetch(await base + "/products"); assert.equal(r.status, 200); assert.equal((await r.json()).length, 2); });
test("logs in", async () => assert.equal((await post("/login", { email: "a@b.c", password: "demo-pass" })).status, 200));
test("places an order", async () => assert.equal((await post("/orders", { productId: 1, quantity: 1 })).status, 201));
`;
const PROMISES: Job[] = [
  ["Login", [
    { method: "POST", path: "/login", body: { email: "a@b.c", password: "demo-pass" }, expect: { status: 200, json: { token: "<string>", user: { id: "<number>", email: "a@b.c" } } } },
    { method: "POST", path: "/login", body: { email: "a@b.c", password: "nope" }, expect: { status: 401, json: { error: "<string>" } } }]],
  ["Place an order", [
    { method: "POST", path: "/orders", body: { productId: 1, quantity: 2 }, expect: { status: 201, json: { id: "<number>", total: 4900 } } },
    { method: "POST", path: "/orders", body: { productId: 2, quantity: 1 }, expect: { status: 409, json: { error: "<string>" } } },
    { method: "GET", path: "/products", expect: { status: 200, json: [{ id: 1, stock: 10 }] } }]],
].map(([title, cases], i) => ({ cases: parseContract(cases), promise: { id: i + 1, title: title as string, to: "Sara" } }));

type Change = [name: string, from: string, to: string];
const BREAKING: Change[] = [
  ["Token field renamed", "{ token: \"t\"", "{ accessToken: \"t\""],
  ["User moved out of the login answer", ", user: { id: 7, email: body.email }", ""],
  ["User id became text", "id: 7,", "id: \"7\","],
  ["Wrong password answers 400, not 401", "send(401,", "send(400,"],
  ["Error field renamed", "{ error: \"Wrong email", "{ message: \"Wrong email"],
  ["Any password is accepted", "body.password !== \"demo-pass\"", "!body.password"],
  ["Total ignores quantity", "p.price * body.quantity", "p.price"],
  ["Total returned as text", "total: p.price * body.quantity", "total: String(p.price * body.quantity)"],
  ["Stock no longer goes down", "    p.stock -= body.quantity;\n", ""],
  ["Sells what is out of stock", "p.stock < body.quantity", "false"],
  ["Order route renamed", "\"POST /orders\"", "\"POST /order\""],
  ["Login crashes", "    if (!body.email", "    body.email.missing.toString();\n    if (!body.email"],
  // Real mistakes outside the agreed examples: promises are not expected to notice these.
  ["Order status text changed", "status: \"placed\"", "status: \"new\""],
  ["Empty login answers 500, not 400", "return send(400, { error: \"Email", "return send(500, { error: \"Email"],
];
const HARMLESS: Change[] = [
  ["Extra field added", "status: \"placed\"", "status: \"placed\", currency: \"PKR\""],
  ["Error wording improved", "Wrong email or password", "That email or password is not right"],
  ["Internal rename", "const order = {", "const saved = 1; const order = {"],
  ["New route added", "  if (call === \"GET /orders\")", "  if (call === \"GET /health\") return send(200, { ok: true });\n  if (call === \"GET /orders\")"],
];

const config = { checks: ["node --test --test-timeout=5000 --test-force-exit"], service: { start: "node app.js", url: "http://127.0.0.1:{port}", readyPath: "/products" } };
async function shared([name, from, to]: Change, jobs: Job[]) {
  if (APP.split(from).length !== 2) throw new Error(`The change "${name}" no longer fits the sample app.`);
  const dir = mkdtempSync(join(tmpdir(), "counterpart-bench-"));
  try {
    mkdirSync(join(dir, "test"));
    writeFileSync(join(dir, "app.js"), APP.replace(from, () => to));
    writeFileSync(join(dir, "test", "app.test.js"), TESTS);
    return (await runChecks(dir, config, jobs)).ok;
  } finally { rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); }
}
const queue = [["", "", ""] as Change, ...BREAKING, ...HARMLESS].slice(1).map((change, i) => ({ change, i })), rows: { name: string; tests: boolean; promises: boolean }[] = [];
await Promise.all([1, 2, 3].map(async () => { for (let n; (n = queue.shift());) rows[n.i] = { name: n.change[0], tests: await shared(n.change, []), promises: await shared(n.change, PROMISES) }; }));
const mark = (ok: boolean) => (ok ? "shared" : "stopped"), line = (r: (typeof rows)[number]) => `| ${r.name} | ${mark(r.tests)} | ${mark(r.promises)} |`;
const bad = rows.slice(0, BREAKING.length), good = rows.slice(BREAKING.length), count = (l: typeof rows, k: "tests" | "promises") => l.filter((r) => r[k]).length;
console.log(`| Breaking change | Project tests only | With promises |\n|---|---|---|\n${bad.map(line).join("\n")}\n| **Reached the teammate** | **${count(bad, "tests")} of ${bad.length}** | **${count(bad, "promises")} of ${bad.length}** |\n`);
console.log(`| Harmless change | Project tests only | With promises |\n|---|---|---|\n${good.map(line).join("\n")}`);

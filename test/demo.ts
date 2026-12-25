/**
 * A team of four on one computer, with real servers, real syncing and the real Claude Code building.
 * Run: npm run demo          (add -- --agent codex to build with another agent)
 */
import { existsSync } from "node:fs";
import { join } from "node:path";
import { startDaemon } from "../src/client/daemon.ts";
import { runProject } from "../src/runner.ts";
import { fakeGitHub } from "./fake-github.ts";
import { PASSWORD, until, world, write } from "./helpers.ts";

const at = process.argv.indexOf("--agent"), agent = at > 0 ? process.argv[at + 1] : undefined;
const gh = await fakeGitHub("corner-shop/shop"), w = await world({ GITHUB_API_URL: gh.url, GITHUB_URL: gh.url, SERVER_KEY: "demo".repeat(10) }), own = { quietSeconds: 2, buildMinutes: 10, ...(agent ? { agent } : {}) };
const ali = await w.person("Ali", "API and orders", own), sara = await w.person("Sara", "mobile app", own), omar = await w.person("Omar", "payments and accounts", own), zoya = await w.person("Zoya", "website", own);
write(ali.root, {
  "README.md": "# Corner Shop\n\nOrder groceries from the shop on your street.\n\n| Part | Folder | Who |\n|---|---|---|\n| API | `api/` | Ali |\n| Accounts and payments | `accounts/` | Omar |\n| Mobile app | `mobile/` | Sara |\n| Website | `web/` | Zoya |\n\nRun it with `npm start`, test it with `npm test`.\n",
  "package.json": JSON.stringify({ name: "corner-shop", type: "module", scripts: { test: "node --test", start: "node api/server.js" } }, null, 2),
  "counterpart.json": JSON.stringify({ checks: ["npm test"], service: { start: "npm start", url: "http://127.0.0.1:{port}", readyPath: "/health" } }, null, 2),
  "api/server.js": `import { createServer } from "node:http";
import { products, findProduct } from "./products.js";
import { orders } from "./orders.js";
import { opening } from "./hours.js";
import { sendJson } from "./respond.js";

export const app = createServer(async (req, res) => {
  const { pathname } = new URL(req.url, "http://shop");
  if (req.method === "GET" && pathname === "/health") return sendJson(res, 200, { ok: true });
  if (req.method === "GET" && pathname === "/products") return sendJson(res, 200, products);
  if (req.method === "GET" && pathname === "/orders") return sendJson(res, 200, orders);
  if (req.method === "GET" && pathname === "/hours") return sendJson(res, 200, opening);
  sendJson(res, 404, { error: "Not found" });
});

if (process.env.PORT) app.listen(Number(process.env.PORT));
`,
  "api/respond.js": `/** Every answer is JSON, also when something goes wrong. */\nexport function sendJson(res, status, body) {\n  res.writeHead(status, { "content-type": "application/json" });\n  res.end(JSON.stringify(body));\n}\n`,
  "api/products.js": `import { rupees } from "./money.js";\n\nexport const products = [\n  { id: 1, name: "Basmati rice 5 kg", price: rupees(2450), stock: 12 },\n  { id: 2, name: "Green tea 200 g", price: rupees(680), stock: 0 },\n  { id: 3, name: "Honey 500 g", price: rupees(1350), stock: 7 },\n];\n\nexport const findProduct = (id) => products.find((p) => p.id === id);\n`,
  "api/money.js": `/** Prices are whole rupees. Anything else is a mistake in the data. */\nexport function rupees(n) {\n  if (!Number.isInteger(n) || n < 0) throw new Error("Not a price: " + n);\n  return n;\n}\n`,
  "api/orders.js": `import { findProduct } from "./products.js";\n\nexport const orders = [];\nexport const totalOf = (items) => items.reduce((sum, i) => sum + findProduct(i.productId).price * i.quantity, 0);\n`,
  "api/hours.js": `export const opening = { days: "Monday to Saturday", from: "09:00", to: "21:00" };\n`,
  "test/api.test.js": `import assert from "node:assert/strict";\nimport { test, after } from "node:test";\nimport { app } from "../api/server.js";\n\nawait new Promise((r) => app.listen(0, r));\nconst base = "http://127.0.0.1:" + app.address().port;\nafter(() => app.close());\n\ntest("lists products", async () => {\n  const res = await fetch(base + "/products");\n  assert.equal(res.status, 200);\n  assert.equal((await res.json()).length, 3);\n});\n`,
});
ali.trust();
const daemons: Awaited<ReturnType<typeof startDaemon>>[] = [], start = async (p: typeof ali) => { daemons.push(await startDaemon(p.root, (s) => console.log(`${p.name.padEnd(5)} ${s}`), 800)); };
await start(ali);
await Promise.all([sara, omar, zoya].map(start));
for (const p of [sara, omar, zoya]) { await until("the first version", () => existsSync(join(p.root, "counterpart.json")) && existsSync(join(p.root, "api/server.js"))); p.trust(); }
write(sara.root, {
  "mobile/cart.js": `import { money } from "../shared/format.js";\n\nexport function cartTotal(items) {\n  return items.reduce((sum, i) => sum + i.price * i.quantity, 0);\n}\nexport const cartLabel = (items) => items.length + " items, " + money(cartTotal(items));\n`,
  "mobile/checkout.js": `import { cartTotal } from "./cart.js";\n\n// Placing the order needs POST /orders from the API.\nexport const summary = (items) => ({ total: cartTotal(items), count: items.length });\n`,
  "mobile/screens/home.js": `import { cartLabel } from "../cart.js";\n\nexport const home = (products, cart) => ({ title: "Corner Shop", rows: products.filter((p) => p.stock > 0), footer: cartLabel(cart) });\n`,
  "mobile/screens/checkout.js": `import { summary } from "../checkout.js";\n\nexport const checkout = (cart) => ({ title: "Your order", ...summary(cart), button: "Place order" });\n`,
  "shared/format.js": `/** Used by the app and the website, so prices look the same in both. */\nexport const money = (n) => "Rs " + n.toLocaleString("en-PK");\n`,
});
write(omar.root, {
  "accounts/passwords.js": `import { randomBytes, scryptSync, timingSafeEqual } from "node:crypto";\n\nexport function hash(password) {\n  const salt = randomBytes(16);\n  return salt.toString("hex") + ":" + scryptSync(password, salt, 32).toString("hex");\n}\nexport function matches(password, stored) {\n  const [salt, key] = stored.split(":").map((h) => Buffer.from(h, "hex"));\n  return timingSafeEqual(scryptSync(password, salt, 32), key);\n}\n`,
  "accounts/customers.js": `import { hash, matches } from "./passwords.js";\n\nconst customers = new Map();\nexport function add(email, password) {\n  if (customers.has(email)) throw new Error("This email already has an account.");\n  const c = { id: customers.size + 1, email, password: hash(password) };\n  customers.set(email, c);\n  return { id: c.id, email };\n}\nexport const check = (email, password) => { const c = customers.get(email); return c && matches(password, c.password) ? { id: c.id, email } : null; };\n`,
  "test/accounts.test.js": `import assert from "node:assert/strict";\nimport { test } from "node:test";\nimport { add, check } from "../accounts/customers.js";\n\ntest("a customer can come back", () => {\n  add("sana@example.com", "rice and tea");\n  assert.equal(check("sana@example.com", "wrong"), null);\n  assert.equal(check("sana@example.com", "rice and tea").email, "sana@example.com");\n});\n`,
});
await until("Sara's files at Zoya", () => existsSync(join(zoya.root, "shared/format.js")));
write(zoya.root, {
  "web/index.html": "<!doctype html>\n<title>Corner Shop</title>\n<link rel=\"stylesheet\" href=\"style.css\">\n<main id=\"list\"></main>\n<script type=\"module\" src=\"main.js\"></script>\n",
  "web/main.js": `import { money } from "../shared/format.js";\nimport { card } from "./card.js";\n\nconst products = await (await fetch("/products")).json();\ndocument.querySelector("#list").append(...products.map((p) => card(p.name, money(p.price), p.stock > 0)));\n`,
  "web/card.js": `export function card(name, price, available) {\n  const el = document.createElement("article");\n  el.textContent = name + " " + price + (available ? "" : " (sold out)");\n  return el;\n}\n`,
  "web/style.css": "body { font-family: system-ui; margin: 2rem auto; max-width: 60rem; }\narticle { border-bottom: 1px solid #ddd; padding: 0.8rem 0; }\n",
});
await until("Zoya's files at Ali", () => existsSync(join(ali.root, "web/card.js")) && existsSync(join(ali.root, "accounts/customers.js")));
const note = (p: typeof ali, kind: string, title: string, body: string) => p.browser.post("notes", { title, body, kind });
await note(ali, "decision", "Prices are whole rupees", "No decimals anywhere, so totals never have rounding errors. `rupees()` in [[api/money.js]] refuses anything else.\n\nThis also decides how [[Order rules]] work out a total.");
await note(ali, "note", "Order rules", "1. The total comes from **our** prices, never from the phone.\n2. Stock goes down when the order is placed.\n3. If anything is out of stock, nothing changes.\n\nSee [[Prices are whole rupees]] and [[api/orders.js]].");
await note(omar, "decision", "Passwords use scrypt", "Built into Node, so there is no package to keep up to date. See [[accounts/passwords.js]].\n\n- [x] Hashing\n- [ ] Log in route\n- [ ] Reset by email");
await note(zoya, "handoff", "Website: product list done", "The list works in [[web/main.js]]. Next is a cart page, which should reuse [[mobile/cart.js]] and wait for [[Order rules]].");
await sara.browser.post("requests", {
  to: ali.id, title: "Place an order", need: "The mobile checkout needs to place an order. Send a list of product ids and quantities. Work out the total from our own prices, reduce the stock, and return the new order. If something is out of stock or the quantity is more than we have, change nothing and return 409 with an error naming the product. Bad input is 400.",
  contract: [
    { name: "places an order", method: "POST", path: "/orders", body: { items: [{ productId: 1, quantity: 2 }] }, expect: { status: 201, json: { id: "<any>", total: 4900, items: "<array>" } } },
    { name: "refuses what is out of stock", method: "POST", path: "/orders", body: { items: [{ productId: 2, quantity: 1 }] }, expect: { status: 409, json: { error: "<string>" } } },
    { name: "refuses an empty order", method: "POST", path: "/orders", body: { items: [] }, expect: { status: 400, json: { error: "<string>" } } },
    { name: "stock went down", method: "GET", path: "/products", expect: { status: 200, json: [{ id: 1, stock: 10 }] } },
  ],
});
await zoya.browser.post("requests", { to: omar.id, title: "Log in with email and password", need: "The website needs a log in. Use the customers in accounts/. Return a token the site can keep. Wrong details are 401.\n\nAlso add `npm run lint` that checks every file with `node --check`.", contract: [{ name: "refuses wrong details", method: "POST", path: "/login", body: { email: "nobody@example.com", password: "nope" }, expect: { status: 401, json: { error: "<string>" } } }] });
// The server agent, and a stand-in for GitHub on this computer. Nothing here touches the real GitHub.
await ali.browser.raw("PUT", "agent", { uses: agent ?? "claude", budget: 3, minutes: 10, parallel: 2 });
const robot = await runProject(w.url, (await ali.browser.post("agent/key")).token, (s) => console.log(`agent ${s}`), 800);
await ali.browser.post("agent/allow", { commands: (await ali.browser.get("agent")).commands });
gh.push({ "LICENSE": "MIT\n" }, "First commit", "main", "Omar");
await ali.browser.post("github", { repo: gh.repo, token: gh.token, mode: "push" });
await until("the code on GitHub", () => gh.text("api/server.js"));
const code = gh.text("api/server.js")!;
gh.push({ "api/server.js": code.replace(/.*"\/hours".*\n/, "") }, "Remove opening hours", "no-hours", "dana"); gh.open("no-hours", "Remove opening hours");
gh.push({ "web/about.html": "<h1>About the shop</h1>\n" }, "About page", "about", "dana"); gh.open("about", "Add an about page");
await ali.browser.post("github/do/sync");
await ali.api.post("deploys", { version: 2, url: "https://shop.example" });
await ali.api.post("deploys", { version: 3, place: "staging" });
for (const n of [14, 27, 31]) await ali.api.post("errors", { message: `TypeError: Cannot read properties of undefined (reading 'price') for product ${n}`, stack: `TypeError: Cannot read properties of undefined (reading 'price')\n    at totalOf (/srv/shop/api/orders.js:4:82)\n    at Server.<anonymous> (/srv/shop/api/server.js:12:11)` });
const me = async (p: typeof ali) => (await p.browser.get("/me")).email as string;
console.log(`\nFolders  ${w.dir}\nOpen     ${w.url}\nSign in  ${await me(ali)}, ${await me(sara)}, ${await me(omar)} or ${await me(zoya)}\nPassword ${PASSWORD}\n\nApprove "Place an order" as Ali and watch. Press Ctrl+C to stop and clean up.\n`);
const stop = async () => { await Promise.all([robot, ...daemons].map((d) => d.stop())); gh.end(); await w.end(); process.exit(0); };
process.on("SIGINT", stop).on("SIGTERM", stop);
// Also stops when this file appears, for computers where Ctrl+C cannot be sent.
if (process.env.DEMO_STOP) setInterval(() => { if (existsSync(process.env.DEMO_STOP!)) void stop(); }, 500);

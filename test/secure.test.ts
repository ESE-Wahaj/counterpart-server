import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createServer } from "node:http";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { Api, inspect } from "../src/client/api.ts";
import { startStandin } from "../src/client/standin.ts";
import { pass, PASSWORD, until, world, write } from "./helpers.ts";

test("an encrypted server is pinned, and an impostor is refused before anything is sent", async (c) => {
  const w = await world({}), dir = join(w.dir, "tls"), other = join(w.dir, "tls2"); c.after(() => w.end());
  const server = w.url.replace("http:", "https:");
  await w.halt(); await w.boot({ TLS_DIR: other, PUBLIC_URL: server }); const fake = await inspect(server);
  await w.halt(); await w.boot({ TLS_DIR: dir, PUBLIC_URL: server }); const mine = await inspect(server);
  assert.equal(mine.known, false); assert.notEqual(mine.fingerprint, fake.fingerprint);
  const api = new Api({ server, cert: mine.pem });
  assert.equal((await api.get("/about")).first, true);
  await assert.rejects(new Api({ server, cert: fake.pem }).get("/about"), /Cannot reach the server/);
  await assert.rejects(new Api({ server }).get("/about"), /Cannot reach the server/);
  const cli = (...args: string[]) => spawnSync(process.execPath, ["--disable-warning=ExperimentalWarning", fileURLToPath(new URL("../src/cli.ts", import.meta.url)), ...args], { encoding: "utf8", input: "" });
  assert.match(cli("login", server, "--fingerprint", fake.fingerprint).stderr, /not the server you were told about/);
  assert.match(cli("login", server).stderr, /Not connected\. Nothing was sent/);
  assert.match(cli("login", "http://192.168.1.9:4747").stderr, /without encryption/);
});
test("a forgotten password is replaced by a link that works once and ends every old sign-in", async (c) => {
  const w = await world({}); c.after(() => w.end());
  const ann = await w.signup("Ann"), link = w.admin("reset-link", "ANN@test.example"), code = /reset\/(\S+)/.exec(link)![1];
  const { Browser } = await import("./helpers.ts"), b = new Browser({ server: w.url });
  await b.post("/reset", { code, password: "an even longer password" });
  assert.equal((await b.get("/me")).name, "Ann");
  await assert.rejects(ann.get("/me"), /has ended/);
  await assert.rejects(b.post("/reset", { code, password: "an even longer password" }), /already used/);
  await assert.rejects(new Browser({ server: w.url }).post("/login", { email: "ann@test.example", password: PASSWORD }), /do not match/);
});
test("the stand-in answers as agreed, passes other calls on, and steps aside when the real thing lands", async (c) => {
  const w = await world(), ali = await w.person("Ali", ""), sara = await w.person("Sara", "");
  const real = createServer((q, r) => { r.end(JSON.stringify({ real: q.url })); }); await new Promise<void>((d) => real.listen(0, "127.0.0.1", d));
  const r = await sara.api.post("requests", { title: "Login", need: "x", contract: [
    { method: "POST", path: "/login", body: { pw: "bad" }, expect: { status: 401, json: { error: "<string>" } } },
    { method: "POST", path: "/login", body: { pw: "good" }, expect: { status: 200, json: { token: "<string>", roles: ["admin"] } } },
  ] });
  const s = await startStandin(sara.api, 0, `http://127.0.0.1:${(real.address() as any).port}`, () => {});
  c.after(async () => { await s.stop(); real.closeAllConnections(); real.close(); await w.end(); });
  const call = async (pw: string, origin = "http://localhost:5173") => { const x = await fetch(`http://127.0.0.1:${s.port}/login`, { method: "POST", headers: { origin }, body: JSON.stringify({ pw }) }); return { status: x.status, json: await x.json() as any, cors: x.headers.get("access-control-allow-origin") }; };
  assert.deepEqual(await call("good"), { status: 200, json: { token: "example", roles: ["admin"] }, cors: "http://localhost:5173" });
  assert.equal((await call("bad")).status, 401);
  assert.equal((await call("anything")).status, 200);
  assert.equal((await call("good", "https://evil.example")).cors, null);
  assert.deepEqual(await (await fetch(`http://127.0.0.1:${s.port}/products`)).json(), { real: "/products" });
  write(ali.root, { "a.js": "1" }); await ali.ws.publish("a", pass);
  await ali.browser.post(`requests/${r.id}/decline`);
  await until("the real answer", async () => (await call("good")).json.real === "/login");
});
test("a connection the server closed while idle does not fail the next call", async (c) => {
  let calls = 0;
  const server = createServer((q, r) => { r.end(JSON.stringify({ calls: ++calls })); });
  const uses = new Map<unknown, number>();
  server.on("connection", (socket) => { socket.prependListener("data", () => { const n = (uses.get(socket) ?? 0) + 1; uses.set(socket, n); if (n === 2) socket.resetAndDestroy(); }); });
  await new Promise<void>((d) => server.listen(0, "127.0.0.1", d));
  c.after(() => { server.closeAllConnections(); server.close(); });
  const api = new Api({ server: `http://127.0.0.1:${(server.address() as any).port}` });
  await api.get("x");
  await new Promise((r) => setTimeout(r, 50));
  await api.get("x");
  assert.equal(uses.size, 2);
});

import { existsSync } from "node:fs";
import { join } from "node:path";
import type { TestContext } from "node:test";
import { fileURLToPath } from "node:url";
import type { Local } from "../src/client/config.ts";
import { startDaemon } from "../src/client/daemon.ts";
import { until, world, write } from "./helpers.ts";

export const SERVER = `const http = require("node:http");
const send = (res, code, body) => { res.writeHead(code, { "content-type": "application/json" }); res.end(JSON.stringify(body)); };
http.createServer((req, res) => {
  const url = req.url;
  if (url === "/health") return send(res, 200, { ok: true });
  // ROUTES
  send(res, 404, { error: "not found" });
}).listen(process.env.PORT);
`;
export const CONFIG = JSON.stringify({ checks: ["node --check server.js"], service: { start: "node server.js", url: "http://127.0.0.1:{port}", readyPath: "/health" } });
const AI: Partial<Local> = { agentCommand: `node "${fileURLToPath(new URL("./fake-ai.mjs", import.meta.url))}"` };
export const CALL = [{ name: "logs in", method: "POST", path: "/login", body: { email: "a@b.c" }, expect: { status: 200, json: { token: "<string>" } } }];

export async function team(c: TestContext) {
  const w = await world(), web = await w.person("Ali", "web and API", AI), app = await w.person("Sara", "mobile app", AI);
  write(web.root, { "server.js": SERVER, "counterpart.json": CONFIG });
  web.trust();
  const logs: string[] = [], began = Date.now(), quiet = (s: string) => { logs.push(`${Date.now() - began}ms ${s}`); };
  process.env.FAKE_ROOT = web.root;
  const d1 = await startDaemon(web.root, quiet, 50);
  const d2 = await startDaemon(app.root, quiet, 50);
  await until("first sync", () => existsSync(join(app.root, "server.js")));
  app.trust();
  c.after(async () => { await Promise.all([d1.stop(), d2.stop()]); await w.end(); });
  return { w, web, app, logs, head: async () => (await web.api.get("brief")).version as number };
}
export const state = async (t: Awaited<ReturnType<typeof team>>, id: number, ...wanted: string[]) => until(`request to be ${wanted}`, async () => { const r = await t.app.api.get(`requests/${id}`); return wanted.includes(r.state) && r; }).catch(async (e) => { throw new Error(`${e.message}\n${t.logs.join("\n")}\n${JSON.stringify((await t.app.api.get(`requests/${id}`)).events, null, 1)}`); });


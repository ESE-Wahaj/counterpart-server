import { createServer, request as httpRequest } from "node:http";
import { mismatch } from "../shared/contract.ts";
import type { BuildRequest, ContractCase } from "../shared/types.ts";
import type { Api } from "./api.ts";

const SAMPLES: Record<string, unknown> = { "<string>": "example", "<number>": 1, "<boolean>": true, "<array>": [], "<object>": {}, "<any>": "example" };
export function sample(value: any): any {
  if (typeof value === "string" && value in SAMPLES) return structuredClone(SAMPLES[value]);
  if (Array.isArray(value)) return value.map(sample);
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, sample(v)]));
  return value;
}

const WAITING = new Set(["pending", "approved", "building", "question", "review", "delivered", "failed", "rejected"]);
/** The agreed answer closest to this call: same body first, then a success, then anything that fits. */
export function pick(requests: BuildRequest[], method: string, url: string, body: unknown): { request: BuildRequest; call: ContractCase } | null {
  let best: { request: BuildRequest; call: ContractCase } | null = null, top = -1;
  for (const request of requests) {
    if (!WAITING.has(request.state)) continue;
    for (const call of request.contract) {
      if (call.method !== method || call.path.split("?")[0] !== url.split("?")[0]) continue;
      const score = (call.path === url ? 4 : 0) + (call.body !== undefined && mismatch(call.body, body) === null && mismatch(body, call.body) === null ? 8 : 0) + (call.expect.status < 400 ? 2 : 0);
      if (score > top) { top = score; best = { request, call }; }
    }
  }
  return best;
}

/** Answers like the finished feature will, until it is finished. Everything else goes to the real app. */
export async function startStandin(api: Api, port: number, real?: string, log: (s: string) => void = console.log) {
  let requests: BuildRequest[] = [];
  const refresh = async () => { requests = await api.get("requests"); };
  await refresh();
  const target = real ? new URL(real) : null;
  if (target && target.protocol !== "http:") throw new Error("--to must be a plain http address on this computer, such as http://127.0.0.1:3000");
  const stop = new AbortController();
  api.watch((what) => { if (what === "requests" || what === "hello") void refresh().catch(() => {}); }, stop.signal);

  const server = createServer(async (req, res) => {
    const parts: Buffer[] = [];
    let size = 0;
    try { for await (const p of req) { size += p.length; if (size > 20_000_000) { res.writeHead(413).end(); return; } parts.push(p); } } catch { return; }
    const raw = Buffer.concat(parts);
    // Only pages from this computer may read the answers.
    const origin = req.headers.origin, local = origin && /^https?:\/\/(localhost|127\.0\.0\.1|\[::1\])(:\d+)?$/.test(origin);
    const cors: Record<string, string> = local ? { "access-control-allow-origin": origin, "access-control-allow-credentials": "true", vary: "Origin" } : {};
    let body: unknown;
    try { body = JSON.parse(raw.toString("utf8")); } catch { /* not JSON */ }
    const wanted = req.method === "OPTIONS" ? String(req.headers["access-control-request-method"] ?? "") : req.method ?? "GET";
    const found = pick(requests, wanted, req.url ?? "/", body);
    if (found && req.method === "OPTIONS") return void res.writeHead(204, { ...cors, "access-control-allow-methods": wanted, "access-control-allow-headers": String(req.headers["access-control-request-headers"] ?? "content-type") }).end();
    if (found) {
      const { call, request } = found, json = call.expect.json;
      log(`${call.method} ${req.url}  stand-in for #${request.id} (${call.name})`);
      const empty = [204, 304].includes(call.expect.status) || call.expect.status < 200;
      return void res.writeHead(call.expect.status < 200 ? 200 : call.expect.status, { ...cors, "x-counterpart-stand-in": `request ${request.id}`, ...(empty ? {} : { "content-type": "application/json" }) }).end(empty ? undefined : JSON.stringify(json === undefined ? {} : sample(json)));
    }
    if (!target) return void res.writeHead(404, { ...cors, "content-type": "application/json" }).end(JSON.stringify({ error: "No open request covers this call. Add --to with your real app's address to pass other calls on." }));
    const out = httpRequest({ hostname: target.hostname, port: target.port || 80, method: req.method, path: req.url, headers: { ...req.headers, host: target.host } }, (r) => { res.writeHead(r.statusCode ?? 502, { ...r.headers, ...cors }); r.pipe(res); r.on("error", () => res.destroy()); });
    out.on("error", () => { if (!res.headersSent) res.writeHead(502, { ...cors, "content-type": "application/json" }).end(JSON.stringify({ error: `The real app at ${target.origin} is not answering.` })); else res.destroy(); });
    out.end(raw);
  });
  await new Promise<void>((done, fail) => { server.once("error", fail); server.listen(port, "127.0.0.1", done); });
  return { port: (server.address() as { port: number }).port, waiting: () => requests.filter((r) => WAITING.has(r.state) && r.contract.length), stop: async () => { stop.abort(); server.closeAllConnections(); await new Promise((r) => server.close(r)); } };
}

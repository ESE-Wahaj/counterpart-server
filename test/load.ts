/**
 * How does one server behave with 100,000 people in its database? Run: npm run load
 * Everything runs on this computer: the server, PostgreSQL and the callers, so a real server has more to give.
 */
import { Agent, request } from "node:http";
import { cpus, totalmem } from "node:os";
import { world } from "./helpers.ts";

const PEOPLE = 100_000, TEAM = 5, SIGNED_IN = 2000, LISTENERS = 2000, SECONDS = 8, CALLERS = 64;
const w = await world({ DB_CONNECTIONS: "20", RUST_LOG: "error" });
try {
  const token = (i: number) => `load-${i}`;
  const step = async (what: string, f: () => unknown) => { const at = performance.now(); await f(); console.log(`${what}: ${((performance.now() - at) / 1000).toFixed(1)} s`); };
  await step(`Made ${PEOPLE.toLocaleString()} people in ${(PEOPLE / TEAM).toLocaleString()} teams of ${TEAM}, 40 files each, and one team of 50 with 5,000 files`, () => w.db.sql(`
    INSERT INTO users (id, email, name, pass) SELECT 'u' || i, 'p' || i || '@load.example', 'Person ' || i, '' FROM generate_series(0, ${PEOPLE - 1}) i;
    INSERT INTO orgs (id, slug, name) SELECT 'o' || i, 'org-' || i, 'Team ' || i FROM generate_series(0, ${PEOPLE / TEAM - 1}) i;
    INSERT INTO projects (id, org_id, slug, name, head) SELECT 'p' || i, 'o' || i, 'app', 'App ' || i, 1 FROM generate_series(0, ${PEOPLE / TEAM - 1}) i;
    INSERT INTO org_members (org_id, user_id, role) SELECT 'o' || i / ${TEAM}, 'u' || i, 'member' FROM generate_series(0, ${PEOPLE - 1}) i;
    INSERT INTO project_members (project_id, user_id, role) SELECT 'p' || i / ${TEAM}, 'u' || i, 'write' FROM generate_series(0, ${PEOPLE - 1}) i;
    INSERT INTO org_members (org_id, user_id, role) SELECT 'o0', 'u' || i, 'member' FROM generate_series(5, 49) i;
    INSERT INTO project_members (project_id, user_id, role) SELECT 'p0', 'u' || i, 'write' FROM generate_series(5, 49) i;
    INSERT INTO versions (project_id, number, author, message, checks) SELECT 'p' || i, 1, 'u' || i * ${TEAM}, 'First version', 'passed' FROM generate_series(0, ${PEOPLE / TEAM - 1}) i;
    INSERT INTO tree (project_id, path, hash, author, version) SELECT 'p' || i, 'src/part' || f % 6 || '/file' || f || '.ts', '\\x00', 'u' || i * ${TEAM} + f % ${TEAM}, 1 FROM generate_series(1, 4000) i, generate_series(1, 40) f;
    INSERT INTO symbols (project_id, path, kind, name, line, snippet, words) SELECT project_id, path, 'export', 'load' || right(path, 6), 1, 'export function load', to_tsvector('simple', 'load order item ' || path) FROM tree;
    INSERT INTO tree (project_id, path, hash, author, version) SELECT 'p0', 'src/area' || f % 60 || '/file' || f || '.ts', '\\x00', 'u' || f % 50, 1 FROM generate_series(1, 5000) f;
    INSERT INTO symbols (project_id, path, kind, name, line, snippet, words) SELECT project_id, path, 'export', 'load' || right(path, 6), 1, 'export function load', to_tsvector('simple', 'load order item ' || path) FROM tree WHERE project_id = 'p0';
    INSERT INTO imports (project_id, path, spec) SELECT 'p0', 'src/area' || f % 60 || '/file' || f || '.ts', './file' || (f + 60 * k) || '.ts' FROM generate_series(1, 4800) f, generate_series(1, 3) k;
    INSERT INTO sessions (id, hash, user_id, agent, expires) SELECT 's' || i, encode(sha256(convert_to('load-' || i, 'UTF8')), 'hex'), 'u' || i, 'load', now_ms() + 86400000 FROM generate_series(0, ${SIGNED_IN - 1}) i;
    ANALYZE;`));
  const pool = new Agent({ keepAlive: true, maxSockets: Infinity }), { hostname, port } = new URL(w.url);
  const call = (i: number, path: string, method = "GET", body = "") => new Promise<number>((done, fail) => {
    const r = request({ hostname, port, path: `/api/${path}`, method, agent: pool, headers: { cookie: `counterpart=${token(i)}`, "x-counterpart": "1", ...(body ? { "content-type": "application/json" } : {}) } }, (res) => { let n = 0, text = ""; res.on("data", (d) => { n += d.length; if (res.statusCode !== 200) text += d; }).on("end", () => (res.statusCode === 200 ? done(n) : fail(new Error(`${method} ${path}: ${res.statusCode} ${text}`)))); });
    r.on("error", fail).end(body);
  });
  const p = (l: number[], q: number) => l[Math.min(l.length - 1, Math.floor(l.length * q))]!.toFixed(1), rows: string[] = [];
  const measure = async (name: string, path: (i: number) => string, who = (n: number) => 50 + (n * 7919) % (SIGNED_IN - 50), callers = CALLERS, seconds = SECONDS / 4) => {
    await call(who(0), path(who(0)));
    const times: number[] = [], end = performance.now() + seconds * 1000; let n = 0;
    await Promise.all(Array.from({ length: callers }, async () => { while (performance.now() < end) { const i = who(n++), at = performance.now(); await call(i, path(i)); times.push(performance.now() - at); } }));
    times.sort((a, b) => a - b); rows.push(`| ${name} | ${callers} | ${Math.round(times.length / seconds).toLocaleString()} | ${p(times, 0.5)} ms | ${p(times, 0.95)} ms |`);
  };
  const of = (i: number) => `projects/p${Math.floor(i / TEAM)}`;
  await measure("Who am I, and my projects", () => "me");
  await measure("Project overview", (i) => `${of(i)}/brief`);
  await measure("Search files, code, notes, requests", (i) => `${of(i)}/search?q=order`);
  await measure("Project map, 40 files", (i) => `${of(i)}/graph`);
  await measure("Project map, 5,000 files", () => "projects/p0/graph", (n) => n % 50, 8);
  await measure("Search in 5,000 files", () => "projects/p0/search?q=order", (n) => n % 50, 8);

  // People with the app open: each holds one live connection.
  const heard = new Map<number, (at: number) => void>(); let open = 0;
  const began = performance.now();
  for (let i = 0; i < LISTENERS; i += 100) await Promise.all(Array.from({ length: 100 }, (_, k) => new Promise<void>((done, fail) => {
    const id = i + k;
    request({ hostname, port, path: `/api/${of(id)}/events`, agent: false, headers: { cookie: `counterpart=${token(id)}` } }, (res) => { if (res.statusCode !== 200) return fail(new Error(`events: ${res.statusCode}`)); res.on("data", (d) => { if (String(d).includes("hello")) { open++; done(); } else if (String(d).includes("notes")) heard.get(id)?.(performance.now()); }).on("error", () => {}); }).on("error", fail).end();
  })));
  const connect = (performance.now() - began) / 1000, waits: number[] = [];
  for (let t = 0; t < 60; t++) { const writer = 100 + t * TEAM; const at = performance.now(), all = Promise.all(Array.from({ length: TEAM }, (_, k) => new Promise<number>((done) => heard.set(writer + k, done)))); await call(writer, `${of(writer)}/notes`, "POST", JSON.stringify({ title: "Load", body: "x", kind: "note" })); waits.push(Math.max(...await all) - at); }
  waits.sort((a, b) => a - b);
  console.log(`\nMeasured on ${cpus()[0]!.model.trim()}, ${cpus().length} threads, ${Math.round(totalmem() / 2 ** 30)} GB, one server process.\n\n| What | Callers at once | Per second | Middle | 95 of 100 within |\n|---|---|---|---|---|\n${rows.join("\n")}\n\n${open.toLocaleString()} people connected live in ${connect.toFixed(1)} s. A change reached the whole team of ${TEAM} in ${p(waits, 0.5)} ms (middle), ${p(waits, 0.95)} ms (95 of 100).`);
} finally { await w.end(); }
process.exit(0);

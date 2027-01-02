import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync, readFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after } from "node:test";
import { fileURLToPath } from "node:url";
import { Api, ApiError } from "../src/client/api.ts";
import { fingerprint, projectConfig, saveLocal, type Local } from "../src/client/config.ts";
import { Workspace } from "../src/client/workspace.ts";
import { newKeyPair, randomToken } from "../src/shared/crypto.ts";

const here = fileURLToPath(new URL("..", import.meta.url)), exe = (n: string) => (process.platform === "win32" ? `${n}.exe` : n);
export function write(root: string, files: Record<string, string | Buffer>) {
  for (const [p, text] of Object.entries(files)) { mkdirSync(dirname(join(root, p)), { recursive: true }); writeFileSync(join(root, p), text); }
}
// Windows lends out ports from 49152 up to other programs, so stay below.
let nextPort = 21_000 + (process.pid % 280) * 100;
/** Each test process has its own range, so files running side by side never take each other's port. */
export async function freePort(): Promise<number> {
  for (;;) { const port = nextPort++; if (await new Promise<boolean>((done) => { const s = createServer().once("error", () => done(false)).listen(port, "127.0.0.1", () => s.close(() => done(true))); })) return port; }
}

/** One database program for each test file, because starting it is the slowest part. Each server in it gets a database of its own. */
let cluster: Promise<{ url: string }> | undefined;
/** A throwaway database, or an empty one inside TEST_DATABASE_URL. Never touches databases already on this computer. */
async function database(dir: string): Promise<{ url: string; sql(q: string): string; end(): void }> {
  const roots = process.platform === "win32" ? ["C:/Program Files/PostgreSQL"] : ["/usr/lib/postgresql"];
  const dirs = roots.flatMap((r) => { try { return readdirSync(r).sort().reverse().map((v) => join(r, v, "bin")); } catch { return []; } });
  const bin = [...dirs, ...(process.env.PATH ?? "").split(process.platform === "win32" ? ";" : ":")].find((d) => existsSync(join(d, exe("initdb"))));
  const psql = (at: string, q: string) => { const r = spawnSync(join(bin ?? "", exe("psql")), [at, "-v", "ON_ERROR_STOP=1", "-Atqc", q], { encoding: "utf8", windowsHide: true }); if (r.status !== 0) throw new Error(r.stderr); return r.stdout.trim(); };
  const shared = process.env.TEST_DATABASE_URL;
  if (shared) {
    const name = `t_${randomToken().replace(/\W/g, "").toLowerCase().slice(0, 16)}`, url = shared.replace(/\/[^/]*$/, `/${name}`);
    psql(shared, `CREATE DATABASE ${name}`);
    return { url, sql: (q) => psql(url, q), end: () => { psql(shared, `DROP DATABASE ${name} WITH (FORCE)`); } };
  }
  if (!bin) throw new Error("Tests need PostgreSQL installed, or TEST_DATABASE_URL.");
  const at = await (cluster ??= (async () => {
    const home = mkdtempSync(join(tmpdir(), "counterpart-db-")), data = join(home, "db"); let port = await freePort();
    spawnSync(join(bin, exe("initdb")), ["-D", data, "-U", "counterpart", "-A", "trust", "-E", "UTF8", "--locale=C", "-N"], { windowsHide: true });
    const start = () => spawnSync(join(bin, exe("pg_ctl")), ["-D", data, "-o", `-p ${port} -c listen_addresses=127.0.0.1 -c fsync=off -c max_connections=300 -c unix_socket_directories=`, "-l", join(home, "db.log"), "-w", "start"], { stdio: "ignore", windowsHide: true });
    // Test files start side by side, and another one may take the port first.
    let up = start(); for (let i = 0; i < 5 && up.status !== 0; i++) { port = await freePort(); up = start(); }
    if (up.status !== 0) throw new Error(`The test database did not start.\n${existsSync(join(home, "db.log")) ? readFileSync(join(home, "db.log"), "utf8").slice(-2000) : ""}`);
    // However the program ends, its database ends with it.
    process.once("exit", () => { spawnSync(join(bin, exe("pg_ctl")), ["-D", data, "-m", "immediate", "-w", "stop"], { stdio: "ignore", windowsHide: true }); /* Windows may still hold a file on a busy computer. A folder left in the temporary folder is no failed test. */ try { rmSync(home, { recursive: true, force: true, maxRetries: 20, retryDelay: 150 }); } catch {} });
    return { url: `postgres://counterpart@127.0.0.1:${port}` };
  })());
  const name = `t_${randomToken().replace(/\W/g, "").toLowerCase().slice(0, 16)}`, url = `${at.url}/${name}`;
  psql(`${at.url}/postgres`, `CREATE DATABASE ${name}`);
  return { url, sql: (q) => psql(url, q), end() {} };
}

/** A signed-in browser. */
export class Browser extends Api {
  cookie = "";
  /** Each person comes from their own address, as they would through a real proxy. */
  #from = Array.from({ length: 4 }, () => Math.floor(Math.random() * 250) + 1).join(".");
  async raw(method: string, path: string, body?: unknown): Promise<Response> {
    const res = await fetch(`${this.server}/api/${path.startsWith("/") ? path.slice(1) : `projects/${this.project}/${path}`}`, { method, headers: { "x-counterpart": "1", "x-forwarded-for": this.#from, cookie: this.cookie, "content-type": "application/json" }, ...(method === "GET" ? {} : { body: JSON.stringify(body ?? {}) }) });
    const set = res.headers.get("set-cookie"); if (set) this.cookie = set.split(";")[0]!;
    if (!res.ok) throw new ApiError(res.status, ((await res.json().catch(() => ({}))) as { error?: string }).error ?? `${res.status}`);
    return res;
  }
}
export const PASSWORD = "a long test password";

/** One server per test file, with a new team and project for each test. Tests that need an empty server ask for `own`. */
let common: ReturnType<typeof boot> | undefined;
after(async () => { if (common) await (await common).end(); });
export async function world(settings?: Record<string, string>) {
  const at = settings ? await boot(settings) : await (common ??= boot({})), tag = settings ? "" : `.${randomToken().replace(/\W/g, "").slice(0, 8)}`;
  return team(at, tag.toLowerCase(), Boolean(settings));
}
async function boot(settings: Record<string, string>) {
  const dir = mkdtempSync(join(tmpdir(), "counterpart-test-")), db = await database(dir); let port = await freePort(), url = `http://127.0.0.1:${port}`;
  process.env.COUNTERPART_HOME = join(dir, "home");
  const program = [process.env.COUNTERPART_SERVER ?? "", join(here, "server/target/release", exe("counterpart-server")), join(here, "server/target/debug", exe("counterpart-server"))].filter(existsSync).sort((a, b) => Number(b === process.env.COUNTERPART_SERVER) - Number(a === process.env.COUNTERPART_SERVER) || statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
  if (!program) throw new Error("Build the server first: npm run build");
  let output = "", server: ChildProcess;
  const env = { ...process.env, DATABASE_URL: db.url, LISTEN: `127.0.0.1:${port}`, PUBLIC_URL: url, OPEN_SIGNUP: "1", TRUST_PROXY: "1", WEB_DIR: join(here, "app/dist"), DB_CONNECTIONS: "8", ...settings };
  const start = async (more: Record<string, string> = {}) => {
    const from = output.length;
    server = spawn(program, [], { env: { ...env, ...more }, windowsHide: true });
    for (const s of [server.stdout!, server.stderr!]) s.on("data", (d) => (output += d));
    await until("the server", () => { if (server.exitCode !== null) throw new Error(output); return output.slice(from).includes("Counterpart is ready"); });
  };
  const halt = async () => { const gone = new Promise((r) => server.once("exit", r)); server.kill(); await gone; };
  for (let tries = 0; ; tries++) try { await start(); break; } catch (e) {
    if (tries > 4 || !/AddrInUse/.test(String(e))) throw e;
    port = await freePort(); url = `http://127.0.0.1:${port}`; Object.assign(env, { LISTEN: `127.0.0.1:${port}`, PUBLIC_URL: url });
  }
  const admin = (...args: string[]) => spawnSync(program, args, { env, encoding: "utf8", windowsHide: true }).stdout;
  return { dir, url, db, boot: start, halt, admin, log: () => output, async end() { await halt().catch(() => {}); db.end(); rmSync(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 150 }); } };
}
function team(at: Awaited<ReturnType<typeof boot>>, tag: string, own: boolean) {
  const { url } = at, dir = mkdtempSync(join(at.dir, "w-"));
  let project = "", org = "", owner: Browser;
  const signup = async (name: string) => { const b = new Browser({ server: url }); await b.post("/signup", { name, email: `${name.toLowerCase().replaceAll(" ", ".")}${tag}@test.example`, password: PASSWORD }); return b; };
  return {
    ...at, dir, signup,
    get project() { return project; }, get org() { return org; }, get owner() { return owner; },
    async person(name: string, area: string, extra: Partial<Local> & { role?: string } = {}) {
      const browser = await signup(name), { role = "write", ...custom } = extra;
      if (!project) { owner = browser; org = (await browser.post("/orgs", { name: "Shop team" })).slug; at.db.sql(`INSERT INTO licences (id, org_id, holder, seats, issued, key) SELECT 'test-' || id, id, name, 50, 1, '' FROM orgs WHERE slug = '${org}'`); project = (await browser.post(`/orgs/${org}/projects`, { name: "Shop", area })).id; }
      else { owner.project = project; const link = (await owner.post(`/orgs/${org}/invites`, { project, projectRole: role })).url as string; await browser.post(`/invites/${link.split("/").at(-1)}`); }
      browser.project = project;
      const id = (await browser.get("/me")).id as string;
      await browser.raw("PUT", `members/${id}`, { area });
      const computer = async (folder: string) => {
        const root = join(dir, folder); mkdirSync(root, { recursive: true });
        spawnSync("git", ["init", "-q"], { cwd: root, windowsHide: true });
        const start = await browser.post("/device", { name: folder });
        await browser.post(`/device/${start.userCode}`, { allow: true });
        const { token } = await browser.post("/device/finish", { deviceCode: start.deviceCode }), keys = newKeyPair();
        const d = await new Api({ server: url, token, project }).post("devices", { name: folder, publicKey: keys.publicKey });
        const local: Local = { server: url, project, org, slug: "shop", projectName: "Shop", token: d.token, device: d.id, user: id, name, ...keys, autoShare: true, quietSeconds: 0, maxBudgetUsd: 1, buildMinutes: 1, ...custom };
        saveLocal(root, local);
        const api = new Api(local), ws = new Workspace(root, api);
        return { root, api, ws, local, account: token, trust() { local.trusted = fingerprint(projectConfig(root)); saveLocal(root, local); } };
      };
      return { id, name, browser, computer, ...await computer(name) };
    },
    async end() { if (own) await at.end(); },
  };
}
export const pass = async () => ({ ok: true, checks: "passed" as const, detail: "", promises: [] as number[] });
export async function until<T>(what: string, get: () => Promise<T | false | undefined | null> | T | false | undefined | null, ms = 40_000): Promise<T> {
  for (const end = Date.now() + ms; Date.now() < end;) { const v = await get(); if (v) return v; await new Promise((r) => setTimeout(r, 60)); }
  throw new Error(`Timed out waiting for ${what}`);
}

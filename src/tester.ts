import { createHash } from "node:crypto";
import { createWriteStream, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { pipeline } from "node:stream/promises";
import { Api, ApiError } from "./client/api.ts";
import { dataDir, findRoot, loadLocal, privately } from "./client/config.ts";
import { run } from "./client/run.ts";
import { newKeyPair, unseal } from "./shared/crypto.ts";

/** The project this computer tests. Its key comes from the Tests page and stays in the environment. */
export async function testProject(): Promise<{ api: Api; page: string; name: string }> {
  const { COUNTERPART_TOKEN: token, COUNTERPART_PROJECT: at } = process.env;
  if (!token || !at) throw new Error("Set COUNTERPART_PROJECT to the project's address and COUNTERPART_TOKEN to the key from its Tests page.");
  const u = new URL(at), [org, slug] = u.pathname.split("/").filter(Boolean);
  if (u.protocol === "http:" && !/^(127(\.\d{1,3}){3}|localhost|\[::1\])$/.test(u.hostname)) throw new Error("COUNTERPART_PROJECT must be an https address.");
  const { projects, name } = await new Api({ server: u.origin, token }).get<{ projects: any[]; name: string }>("/me"), p = projects.find((x) => x.org === org && x.slug === slug);
  if (!p) throw new Error(`This key does not open ${org}/${slug}.`);
  return { api: new Api({ server: u.origin, token, project: p.id }), page: `${u.origin}/${org}/${slug}/tests`, name };
}
/** Words from a teammate, for a program that may put them into a command line. The signs that mean something to a shell are left out. */
export const tame = (t: string) => t.replace(/["`$%&|<>^\\!;(){}\r\n\t\0]+/g, " ").replace(/ {2,}/g, " ").trim();
function result(file: string): object {
  let j: any; try { j = JSON.parse(readFileSync(file, "utf8")); } catch { throw new Error(`${file} is not a JSON file that can be read.`); }
  if (typeof j !== "object" || j === null || Array.isArray(j)) throw new Error(`${file} must hold one object, such as { "passed": 41, "failed": 1, "problems": [{ "title": "…" }] }`);
  return j;
}

/** What must not be printed or sent: each value, its lines, and the parts of it that are named like a password. */
export function secretParts(values: string[]): string[] {
  const out = new Set<string>(), private_ = /pass|secret|token|key|pin|code|cookie|credential/i;
  const leaves = (v: unknown, name = "") => { if (typeof v === "string") { if (private_.test(name)) out.add(v); } else if (v && typeof v === "object") for (const [k, x] of Object.entries(v)) leaves(x, Array.isArray(v) ? name : k); };
  for (const v of values) {
    out.add(v.trim());
    try { leaves(JSON.parse(v)); } catch { for (const l of v.split(/\r?\n/)) { const m = /^\s*([\w.-]+)\s*[=:]\s*(.+?)\s*$/.exec(l); if (m && private_.test(m[1]!)) out.add(m[2]!.replace(/^(["'])(.*)\1$/, "$2")); } }
  }
  return [...out].filter((v) => v.length >= 6).sort((a, b) => b.length - a.length);
}
const hide = (text: string, parts: string[]) => parts.reduce((t, v) => t.replaceAll(v, "[hidden]"), text);
/** The same for a result, where a value may also stand in its written form, with \n and \". */
const hideIn = (j: object, parts: string[]): any => JSON.parse(JSON.stringify(j, (_, v) => (typeof v === "string" ? hide(v, parts) : v)));

/** Pictures and logs that a result names. They are read before anything is sent, so a wrong name is noticed while the result is still here. */
interface File { problem: number; name: string; data: Buffer }
const LIMIT = 2_000_000;
function files(j: any, at: string, parts: string[], log: (s: string) => void): File[] {
  const out: File[] = [];
  for (const [i, q] of (Array.isArray(j.problems) ? j.problems : []).entries()) for (const a of Array.isArray(q?.attachments) ? q.attachments : []) {
    const path = resolve(at, typeof a === "string" ? a : String(a?.path ?? "")), name = String((typeof a === "object" && a?.name) || basename(path));
    if (out.length === 20) { log("Only the first 20 files are sent."); return out; }
    if (!existsSync(path) || !statSync(path).isFile()) { log(`${name} is not there, so it is not sent.`); continue; }
    if (statSync(path).size > LIMIT) { log(`${name} is larger than 2 MB, so it is not sent.`); continue; }
    let data = readFileSync(path); if (/\.(txt|log|json|md|xml)$/i.test(path)) data = Buffer.from(hide(data.toString("utf8"), parts));
    // The server reads what a text is from its name, so a friendly name keeps the ending.
    const end = /\.\w+$/.exec(path)?.[0] ?? ""; out.push({ problem: i + 1, name: name.toLowerCase().endsWith(end.toLowerCase()) ? name : name + end, data });
  }
  return out;
}
/** Sends a result, then its files. A file that cannot be sent never loses the result. */
async function deliver(api: Api, given: object, more: object, at: string, parts: string[], log: (s: string) => void): Promise<any> {
  const j = hideIn(given, parts), send = files(j, at, parts, log);
  for (const q of Array.isArray(j.problems) ? j.problems : []) if (q && typeof q === "object") delete q.attachments;
  const r = await api.post("tests", { ...j, ...more });
  for (const f of send) try { await api.raw("POST", `tests/${r.number}/files?${new URLSearchParams({ problem: String(f.problem), name: f.name })}`, f.data); } catch (e) { log(`${f.name} was not sent: ${(e as Error).message}`); if (e instanceof ApiError && e.status === 403) break; }
  return r;
}

/** This computer's own lock. The key stays here, so only this computer can open what teammates lock for it. */
async function myKeys(api: Api): Promise<{ publicKey: string; privateKey: string }> {
  const file = dataDir(`tester-${api.project}.json`); let keys: any;
  try { keys = JSON.parse(readFileSync(file, "utf8")); } catch { mkdirSync(dirname(file), { recursive: true }); privately(file, JSON.stringify(keys = newKeyPair())); }
  const r = await api.post("tests/lock", { publicKey: keys.publicKey });
  if (r.logins_to_give_again) console.log(`This computer has a new lock. ${r.logins_to_give_again} logins have to be given to it again, on the Tests page.`);
  return keys;
}
/** Logins for one run, as files in a folder that is gone afterwards. Asked for each time, so taking one away counts from the next run on. */
async function logins(api: Api, dir: string): Promise<string[]> {
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const rows = await api.get<{ name: string; sealed: string }[]>("tests/logins"); if (!rows.length) return [];
  const keys = await myKeys(api), values: string[] = [];
  for (const r of rows) { const v = unseal(r.sealed, keys.publicKey, keys.privateKey, `tester ${r.name}`); privately(join(dir, r.name), v); values.push(v); }
  return secretParts(values);
}
/** The team's shared scripts, kept in one folder. Files that are no longer part of them go. What the scripts installed there stays. */
async function kit(api: Api, log: (s: string) => void): Promise<string> {
  const dir = dataDir(`kit-${api.project}`), mark = join(dir, ".counterpart-kit.json"); mkdirSync(dir, { recursive: true });
  let have: { version?: number; files: string[] } = { files: [] }; try { have = JSON.parse(readFileSync(mark, "utf8")); } catch { /* none yet */ }
  const k = await api.get(`tests/kit?version=${have.version ?? 0}`);
  if (k.version === null) throw new Error("No test kit is switched on. Send one with counterpart tester kit push <folder>, or on the Tests page.");
  if (k.same) return dir;
  const inside = (f: string) => { const at = resolve(dir, f); if (!at.startsWith(resolve(dir) + (process.platform === "win32" ? "\\" : "/"))) throw new Error(`${f} is outside the test kit.`); return at; };
  for (const f of have.files) if (!(f in k.files)) rmSync(inside(f), { force: true });
  for (const [f, data] of Object.entries<string>(k.files)) { const at = inside(f); mkdirSync(dirname(at), { recursive: true }); writeFileSync(at, Buffer.from(data, "base64")); }
  writeFileSync(mark, JSON.stringify({ version: k.version, files: Object.keys(k.files) })); log(`Test kit: version ${k.version}, ${Object.keys(k.files).length} files.`);
  return dir;
}
/** What a check says it can do. Dates may be written as people write them. */
function abilities(j: any): object {
  const c = j.capabilities ?? j, when = (v: unknown) => { const n = typeof v === "number" ? v : Date.parse(String(v)); if (!Number.isFinite(n)) throw new Error(`login_valid_until is no date: ${v}`); return n; };
  if (c.login_valid_until != null) c.login_valid_until = typeof c.login_valid_until === "object" ? Object.fromEntries(Object.entries(c.login_valid_until).map(([k, v]) => [k, when(v)])) : when(c.login_valid_until);
  return c;
}
async function check(api: Api, command: string, cwd: string, log: (s: string) => void, stop?: AbortSignal): Promise<{ place: string | null; why: string }[]> {
  const dir = room(api), out = join(dir, "result.json");
  try {
    const parts = await logins(api, join(dir, "logins"));
    const r = await run(command, cwd, { free: true, timeoutMs: 300_000, signal: stop, onLine: (l) => console.log(hide(l, parts)), env: { COUNTERPART_CHECK: "1", COUNTERPART_RESULT: out, COUNTERPART_SECRETS_DIR: join(dir, "logins") } });
    if (stop?.aborted) return [];
    let say: object; try { say = existsSync(out) ? { capabilities: abilities(hideIn(result(out), parts)) } : { error: r.timedOut ? "It took longer than 5 minutes." : r.ok ? "The check wrote no result file." : "The check ended with an error." }; } catch (e) { say = { error: (e as Error).message.replaceAll(out, "the result file") }; }
    const { problems } = await api.post("tests/ready", say);
    log(problems.length ? `Not ready: ${problems.map((p: any) => `${p.place ? `${p.place}: ` : ""}${p.why}`).join(" ")}` : "Ready.");
    return problems;
  } finally { rmSync(dir, { recursive: true, force: true }); }
}
/** A folder for one run, in this person's own data folder. */
const rooms = (api: Api) => dataDir(`runs-${api.project}`);
const room = (api: Api) => { mkdirSync(rooms(api), { recursive: true, mode: 0o700 }); return mkdtempSync(join(rooms(api), "run-")); };

/** Sends a folder of test scripts to the team's test computers. From a person's own folder, or with a token in the environment. */
async function pushKit(folder: string) {
  const from = resolve(folder); if (!existsSync(from) || !statSync(from).isDirectory()) throw new Error(`${folder} is not a folder.`);
  let api: Api; try { api = new Api(loadLocal(findRoot())); } catch { api = (await testProject()).api; }
  const all: Record<string, string> = {}; let size = 0;
  const walk = (dir: string, at: string) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      if (["node_modules", ".git", ".counterpart", ".DS_Store"].includes(e.name) || e.isSymbolicLink()) continue;
      const name = at + e.name, path = join(dir, e.name);
      if (e.isDirectory()) walk(path, `${name}/`);
      else if (/^\.env(\.|$)/.test(e.name) && !/example|sample/.test(e.name)) throw new Error(`${name} may hold passwords, so nothing was sent. Move it out, and give logins to the test computer on the Tests page.`);
      else { size += statSync(path).size; if (size > 5_000_000) throw new Error("A test kit can be 5 MB."); all[name] = readFileSync(path).toString("base64"); }
    }
  };
  walk(from, "");
  const r = await api.post("tests/kit", { files: all });
  console.log(`Version ${r.version}, ${r.files} files. ${r.state === "on" ? "It is used from the next run on." : `It waits until a person switches it on: ${r.url}`}`);
}

export interface Options { run?: string; minutes?: string; "no-wait"?: boolean; check?: string; kit?: boolean }
export async function tester(args: string[], opt: Options, stop?: AbortSignal, log = (s: string) => console.log(`${new Date().toISOString()}  ${s}`)): Promise<void> {
  const [action, file] = args;
  if (action === "kit") { if (file !== "push" || !args[2]) throw new Error("Use: counterpart tester kit push <folder>"); return pushKit(args[2]); }
  const { api, page, name } = await testProject();
  if (action === "report") {
    if (!file) throw new Error("Name the file: counterpart tester report result.json");
    const n = Number(process.env.COUNTERPART_RUN), dir = process.env.COUNTERPART_SECRETS_DIR, parts = dir && existsSync(dir) ? secretParts(readdirSync(dir).map((f) => readFileSync(join(dir, f), "utf8"))) : [];
    const r = await deliver(api, result(resolve(file)), n ? { run: n } : {}, dirname(resolve(file)), parts, console.log);
    return console.log(`Run ${r.number}: ${r.result}.${r.not_tested ? ` ${r.not_tested}.` : ""}${r.new_problems.length ? ` New: ${r.new_problems.join("; ")}.` : ""}\n${r.url}`);
  }
  if (action === "attach") {
    const [, n, problem, path] = args; if (!Number(n) || !problem || !path) throw new Error("Use: counterpart tester attach <run> <key or number of the problem> <file>");
    const dir = process.env.COUNTERPART_SECRETS_DIR, parts = dir && existsSync(dir) ? secretParts(readdirSync(dir).map((f) => readFileSync(join(dir, f), "utf8"))) : [], [f] = files({ problems: [{ attachments: [path] }] }, process.cwd(), parts, (s) => { throw new Error(s); });
    await api.raw("POST", `tests/${n}/files?${new URLSearchParams({ problem, name: f!.name })}`, f!.data); return console.log(`Sent ${f!.name}.`);
  }
  if (action === "check") { const cmd = opt.run ?? opt.check; if (!cmd) throw new Error('Use: counterpart tester check --run "your check"'); await myKeys(api); if ((await check(api, cmd, opt.kit ? await kit(api, log) : process.cwd(), log, stop)).length) process.exitCode = 1; return; }
  if (action || !opt.run) throw new Error('Use: counterpart tester --run "your command", or counterpart tester check | report | attach | kit push');
  const minutes = Math.round(Number(opt.minutes ?? 120)); if (!(minutes >= 1 && minutes <= 1440)) throw new Error("--minutes is a number from 1 to 1440.");
  // Whatever a run left behind when this computer was switched off, logins first of all.
  rmSync(rooms(api), { recursive: true, force: true });
  await myKeys(api);
  log(`${name} waits for test runs. ${page}`);
  let checked = 0, fine = true;
  while (!stop?.aborted) {
    try {
      const cwd = opt.kit ? await kit(api, log) : process.cwd();
      // Every half hour, and sooner while something is wrong, so a repaired login is noticed.
      if (opt.check && Date.now() - checked > (fine ? 30 : 5) * 60_000) { fine = !(await check(api, opt.check, cwd, log, stop)).length; checked = Date.now(); }
      // The server answers as soon as somebody asks, or after 25 seconds with nothing.
      const job = await (await api.raw("POST", "tests/next", { wait: opt["no-wait"] ? 0 : 25, minutes, idle: true, kit: opt.kit === true }, stop)).json() as any;
      if (job.run) await test(api, job, opt.run, minutes, opt.kit === true, log, stop); else if (opt["no-wait"]) return log("Nobody waits for a run.");
      if (opt["no-wait"]) return;
    } catch (e) {
      if (stop?.aborted) return;
      if (e instanceof ApiError && [401, 404].includes(e.status)) throw new Error("This key no longer works. Make a new one on the Tests page.");
      if (opt["no-wait"]) throw e;
      log((e as Error).message); await new Promise((r) => { const t = setTimeout(r, 15_000); stop?.addEventListener("abort", () => { clearTimeout(t); r(0); }, { once: true }); });
    }
  }
}
const BIGGEST = 1024 ** 3;
/** Fetches the app that a run is for. A file with another fingerprint than the one that was given is never started. */
async function download(build: { url: string; sha256: string }, dir: string, stop: AbortSignal): Promise<string> {
  const near = (u: URL) => u.protocol === "https:" || ["127.0.0.1", "localhost"].includes(u.hostname);
  let at = new URL(build.url), res: Response;
  // Download pages often lead on to another address. That one has to be encrypted too.
  for (let i = 0; ; i++) {
    if (!near(at)) throw new Error("the address is not encrypted (https)"); if (i > 5) throw new Error("the address leads in circles");
    res = await fetch(at, { redirect: "manual", signal: AbortSignal.any([stop, AbortSignal.timeout(1_200_000)]) }); const to = res.headers.get("location");
    if (res.status < 300 || res.status > 399 || !to) break; await res.body?.cancel(); at = new URL(to, at);
  }
  if (!res.ok || !res.body) throw new Error(`the address answered ${res.status}`);
  if (/^text\/html/.test(res.headers.get("content-type") ?? "")) { await res.body.cancel(); throw new Error("the address leads to a web page, not to a file"); }
  const name = basename(decodeURIComponent(new URL(build.url).pathname)).replace(/[^\w.-]/g, "_").replace(/^\.+/, "") || "app", file = join(dir, "build", name), sum = createHash("sha256"); mkdirSync(dirname(file), { recursive: true });
  let size = 0; const count = async function* (body: AsyncIterable<Uint8Array>) { for await (const part of body) { size += part.length; if (size > BIGGEST) throw new Error("the file is larger than 1 GB"); sum.update(part); yield part; } };
  await pipeline(count(res.body as unknown as AsyncIterable<Uint8Array>), createWriteStream(file));
  if (build.sha256 && sum.digest("hex") !== build.sha256) { rmSync(file, { force: true }); throw new Error("the file is not the one that was meant, its fingerprint is another. It was not started"); }
  return file;
}
async function test(api: Api, job: any, command: string, minutes: number, useKit: boolean, log: (s: string) => void, stop?: AbortSignal) {
  const dir = room(api), out = join(dir, "result.json"), safe = join(dir, "logins"), end = new AbortController(), t = job.target ?? {}, where = [job.build ? `the app ${job.build.name}`.trim() : job.pull ? `pull request #${job.pull}` : job.branch || (t.place ? "" : "the main branch"), t.place].filter(Boolean).join(" on ");
  log(`Run ${job.run}: ${where}${job.asked_by ? `, for ${job.asked_by}` : ""}`);
  const state = async () => (await api.get(`tests/${job.run}`)).state as string, halt = () => end.abort();
  stop?.addEventListener("abort", halt, { once: true });
  // Someone may cancel it in the app while it runs.
  const look = setInterval(() => void state().then((s) => { if (s === "cancelled") { log(`Run ${job.run} was cancelled.`); halt(); } }, () => {}), 5000);
  // Results must not get lost because the network is down for a moment.
  const send = new Api({ server: api.server, token: api.token, project: api.project }); send.patience = 600_000;
  // A line such as "counterpart: 12/40 Checkout" shows on the page how far the run is. No other line leaves this computer.
  let told = 0, news: object | null = null; const tell = () => { if (!news || Date.now() - told < 3000) return; told = Date.now(); void api.post(`tests/${job.run}/doing`, news).catch(() => {}); news = null; }, telling = setInterval(tell, 1000);
  const lost = (why: string) => { log(`Run ${job.run}: ${why}`); return send.post(`tests/${job.run}/lost`, { why }); };
  try {
    let parts: string[] = [], cwd = process.cwd();
    try { if (useKit) cwd = await kit(api, log); parts = await logins(api, safe); } catch (e) { return void await lost(`The run could not be prepared: ${(e as Error).message}`); }
    let app = ""; if (job.build) { log(`Run ${job.run}: downloading ${new URL(job.build.url).host}`); try { app = await download(job.build, dir, end.signal); } catch (e) { return void await lost(end.signal.aborted ? "The program on the test computer was stopped." : `The app could not be downloaded: ${(e as Error).message}.`); } }
    const r = await run(command, cwd, { free: true, timeoutMs: minutes * 60_000, signal: end.signal,
      onLine: (l) => { const clean = hide(l, parts), m = /^counterpart: (\d+)\/(\d+)\s*(.*?)\s*$/.exec(clean); if (m) { news = { done: Number(m[1]), total: Number(m[2]), text: m[3] }; tell(); } console.log(clean); },
      env: { COUNTERPART_RUN: String(job.run), COUNTERPART_BRANCH: job.branch, COUNTERPART_PULL: job.pull ? String(job.pull) : "", COUNTERPART_COMMIT: job.commit, COUNTERPART_ASKED: tame([job.what, ...(job.only_titles?.length ? [`Only these: ${job.only_titles.join("; ")}`] : [])].filter(Boolean).join(". ")), COUNTERPART_ONLY: (job.only ?? []).join(","), COUNTERPART_BUILD: app, COUNTERPART_BUILD_NAME: job.build?.name ?? "", COUNTERPART_BUILD_URL: job.build?.url ?? "", COUNTERPART_TARGET: t.place ?? "", COUNTERPART_TARGET_URL: t.url ?? "", COUNTERPART_TARGET_VERSION: t.version ?? "", COUNTERPART_SECRETS_DIR: safe, COUNTERPART_RESULT: out } });
    if (await state().catch(() => "running") !== "running") return log(`Run ${job.run} is finished.`);
    if (end.signal.aborted) return void await lost("The program on the test computer was stopped.");
    if (existsSync(out)) { try { const d = await deliver(send, result(out), { run: job.run }, cwd, parts, log); return log(`Run ${job.run}: ${d.result}. ${d.url}`); } catch (e) { return void await lost(`The result could not be read: ${(e as Error).message.replaceAll(out, "the result file")}`); } }
    // What the command printed stays on this computer, because it could hold code.
    await lost(r.timedOut ? `It took longer than ${minutes} minutes, so it was stopped.` : r.ok ? "The command ended without reporting a result." : "The command ended with an error and reported no result. The test computer's own window shows what happened.");
  } finally { clearInterval(look); clearInterval(telling); stop?.removeEventListener("abort", halt); rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); }
}

import { spawnSync } from "node:child_process";
import { closeSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, realpathSync, renameSync, rmdirSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, sep } from "node:path";
import { randomToken, sha256 } from "../shared/crypto.ts";
import { findKey, isShareable, sameNumber } from "../shared/paths.ts";
import type { Manifest, Snapshot } from "../shared/types.ts";
import { Api, ApiError } from "./api.ts";

/** Linux and Mac say "not a directory" where Windows says "not found", when a folder in the path has become a file. */
const missing = (e: unknown) => ["ENOENT", "ENOTDIR"].includes((e as NodeJS.ErrnoException).code ?? "");
const look = (path: string) => { try { return lstatSync(path); } catch (e) { if (missing(e)) return undefined; throw e; } };

export const MAX_FILE = 5_000_000;
const MARKERS = /^<{7} [\s\S]*^={7}\r?$[\s\S]*^>{7} /m;

interface State {
  base: number | null; manifest: Manifest; paused?: boolean;
  /** The Git branch this folder shares from. */
  branch?: string | null;
  /** Files whose line endings here differ from the shared copy. */
  endings?: Record<string, "crlf" | "lf">;
  /** Clashes that could not be merged: the file, and where the teammate's copy was put. */
  unsettled?: Record<string, string>;
}
export interface PullResult { from: number | null; to: number | null; changed: string[]; merged: string[]; conflicts: string[]; backup: string | null }
export interface CheckOutcome { ok: boolean; checks: "passed" | "none"; detail: string; promises?: number[]; broke?: boolean }
export type PublishResult =
  | { status: "published"; snapshot: Snapshot; notice?: string }
  | { status: "nothing" }
  | { status: "conflict" | "checks-failed" | "blocked" | "busy"; detail: string };
interface Step { path: string; expect: string | undefined; data: Buffer | null; from?: string }

const git = (root: string, ...args: string[]) => spawnSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 128_000_000, windowsHide: true });
const lf = (d: Buffer) => Buffer.from(d.toString("latin1").replaceAll("\r\n", "\n"), "latin1");
const crlf = (d: Buffer) => Buffer.from(d.toString("latin1").replaceAll("\r\n", "\n").replaceAll("\n", "\r\n"), "latin1");
const binary = (d: Buffer) => d.subarray(0, 8000).includes(0);

/** Project files as they are on disk, leaving out whatever .gitignore names. */
export function listFiles(root: string): string[] {
  const listed = git(root, "ls-files", "-co", "--exclude-standard", "-z");
  let paths: string[] = [];
  if (listed.status === 0) paths = listed.stdout.split("\0").filter(Boolean);
  else {
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const full = join(dir, e.name), rel = relative(root, full).split(sep).join("/");
        // Without Git the ignore rules cannot be read, and guessing could share something private.
        if (e.name === ".gitignore") throw new Error("This folder has a .gitignore, but Git could not read it, so nothing was shared. Install Git and run: git init");
        if (e.isDirectory() && isShareable(rel) && !["dist", "build", ".next", "__pycache__", ".venv", "venv", "coverage", "target"].includes(e.name)) walk(full);
        else if (e.isFile()) paths.push(rel);
      }
    };
    walk(root);
  }
  return [...new Set(paths)].sort().filter((p) => isShareable(p) && look(join(root, p))?.isFile());
}

export class Workspace {
  root: string; api: Api; dir: string;
  #seen = new Map<string, { at: number; size: number; raw: string; base: string | undefined; hash: string }>();
  constructor(root: string, api: Api, stateDir = join(root, ".counterpart")) {
    this.root = realpathSync.native(root); this.api = api; this.dir = stateDir;
    mkdirSync(this.dir, { recursive: true });
    if (!existsSync(join(this.dir, ".gitignore"))) writeFileSync(join(this.dir, ".gitignore"), "*\n");
  }

  state(): State {
    try { return JSON.parse(readFileSync(join(this.dir, "state.json"), "utf8")); } catch { return { base: null, manifest: {} }; }
  }
  save(state: State) { this.#replace(join(this.dir, "state.json"), JSON.stringify(state)); }
  #replace(file: string, data: string | Buffer) {
    const temp = `${file}.${randomToken().slice(0, 6)}.tmp`;
    writeFileSync(temp, data);
    // Editors and virus scanners on Windows hold files for a moment, so try a few times.
    for (let i = 0; ; i++) try { renameSync(temp, file); return; } catch (e) {
      if (i < 5 && ["EPERM", "EBUSY", "EACCES"].includes((e as NodeJS.ErrnoException).code ?? "")) { Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 60 * (i + 1)); continue; }
      rmSync(temp, { force: true }); throw e;
    }
  }

  /** One sync at a time, even when the background program and a command run together. */
  async #locked<T>(work: () => Promise<T>): Promise<T> {
    const file = join(this.dir, "sync.lock");
    for (const until = Date.now() + 180_000; ;) {
      try { closeSync(openSync(file, "wx")); break; } catch (e) { if (!["EEXIST", "EPERM"].includes((e as NodeJS.ErrnoException).code ?? "")) throw e; }
      // The holder touches the file every few seconds. If it stopped, it crashed.
      const age = Date.now() - (statSync(file, { throwIfNoEntry: false })?.mtimeMs ?? Date.now());
      if (age > 30_000) { rmSync(file, { force: true }); continue; }
      if (Date.now() > until) throw new Error("Another sync is still running. Try again in a moment.");
      await new Promise((r) => setTimeout(r, 150));
    }
    const alive = setInterval(() => { try { const t = new Date(); utimesSync(file, t, t); } catch { /* finishing */ } }, 5000);
    try { return await work(); } finally { clearInterval(alive); rmSync(file, { force: true }); }
  }

  /** Why nothing may be shared or received right now, if there is a reason. */
  guard(state = this.state()): string | null {
    if (state.paused) return "Paused. To continue: counterpart resume";
    const at = this.#gitDir();
    if (!at) return null;
    const busy = [["MERGE_HEAD", "merge"], ["rebase-merge", "rebase"], ["rebase-apply", "rebase"], ["CHERRY_PICK_HEAD", "cherry-pick"], ["REVERT_HEAD", "revert"]].find(([f]) => existsSync(join(at, f!)));
    if (busy) return `Waiting for your Git ${busy[1]} to finish.`;
    const branch = this.branch();
    if (state.branch !== undefined && state.branch !== null && branch !== state.branch) return `You switched Git branch from ${state.branch} to ${branch ?? "no branch"}, so syncing stopped to protect the team's files. Switch back, or follow this branch with: counterpart resume`;
    return null;
  }
  #gitAt: string | null | undefined;
  #gitDir(): string | null {
    if (this.#gitAt && existsSync(this.#gitAt)) return this.#gitAt;
    const r = git(this.root, "rev-parse", "--absolute-git-dir");
    return (this.#gitAt = r.status === 0 ? r.stdout.trim() : null);
  }
  /** Read straight from the file, because this is asked every few seconds. */
  branch(): string | null {
    const at = this.#gitDir();
    try { return at ? /^ref: refs\/heads\/(.+)$/m.exec(readFileSync(join(at, "HEAD"), "utf8"))?.[1]?.trim() ?? null : null; } catch { return null; }
  }

  /** The file's content, or null when nothing has exactly this name. "Button.js" is not "button.js", even on Windows. */
  #read(path: string): Buffer | null {
    const full = join(this.root, path);
    if (!look(full)?.isFile()) return null;
    if (relative(this.root, realpathSync.native(full)).split(sep).join("/") !== path) return null;
    return readFileSync(full);
  }

  /** Every shared file here, with the hash it has (or would have) for the team. `quick` trusts size and time for files already seen. */
  scan(quick = false, state = this.state()): { manifest: Manifest; big: string[]; ignored: string[] } {
    const manifest: Manifest = {}, big: string[] = [], ignored: string[] = [];
    const endings = { ...state.endings }, side = new Set(Object.values(state.unsettled ?? {}));
    const variants = new Map(Object.keys(state.manifest).map((p) => [p.toLowerCase(), p]));
    const have = new Set<string>();
    for (let path of listFiles(this.root)) {
      if (side.has(path)) continue;
      const known = variants.get(path.toLowerCase());
      // Git remembers the old spelling after a rename that only changes upper and lower case. The disk knows the real one.
      if (known && known !== path) try { path = relative(this.root, realpathSync.native(join(this.root, path))).split(sep).join("/"); } catch { continue; }
      have.add(path.toLowerCase());
      const base = state.manifest[path], stat = look(join(this.root, path));
      if (!stat?.isFile()) continue;
      if (stat.size > MAX_FILE) { big.push(path); if (base) manifest[path] = base; continue; }
      const seen = this.#seen.get(path);
      if (quick && seen && seen.at === stat.mtimeMs && seen.size === stat.size && seen.base === base) { manifest[path] = seen.hash; continue; }
      let data: Buffer;
      try { data = readFileSync(join(this.root, path)); } catch (e) { if (missing(e)) continue; throw e; }
      const raw = sha256(data);
      let hash = raw;
      if (base && raw !== base && !binary(data)) {
        // The same text with other line endings is not a change.
        const unix = sha256(lf(data)), dos = sha256(crlf(data));
        if (unix === base) endings[path] = "crlf"; else if (dos === base) endings[path] = "lf";
        if (endings[path]) hash = endings[path] === "crlf" ? unix : dos;
      } else delete endings[path];
      manifest[path] = hash;
      this.#seen.set(path, { at: stat.mtimeMs, size: stat.size, raw, base, hash });
    }
    // A shared file that .gitignore now covers has not been deleted. Teammates keep theirs.
    for (const [path, hash] of Object.entries(state.manifest)) if (!have.has(path.toLowerCase()) && look(join(this.root, path))?.isFile()) { manifest[path] = hash; ignored.push(path); }
    if (JSON.stringify(endings) !== JSON.stringify(state.endings ?? {})) this.save({ ...this.state(), endings });
    return { manifest, big, ignored };
  }
  dirty(manifest = this.scan().manifest, base = this.state().manifest): string[] {
    return [...new Set([...Object.keys(base), ...Object.keys(manifest)])].filter((p) => base[p] !== manifest[p]).sort();
  }
  /** A file's content the way the team stores it. */
  shared(path: string, state = this.state()): Buffer {
    const data = readFileSync(join(this.root, path)), e = state.endings?.[path];
    return e === "crlf" ? lf(data) : e === "lf" ? crlf(data) : data;
  }

  /** Refuses paths that leave the project, including through a linked folder. */
  #target(path: string): string {
    if (!isShareable(path)) throw new Error(`Refusing to write ${path}: that path is not shareable.`);
    const full = join(this.root, path);
    let parent = dirname(full);
    while (!existsSync(parent)) parent = dirname(parent);
    const real = realpathSync.native(parent);
    if (real !== this.root && !real.startsWith(this.root + sep)) throw new Error(`Refusing to write ${path}: it leads outside the project.`);
    if (look(full)?.isSymbolicLink()) throw new Error(`Refusing to write ${path}: it is a link.`);
    return full;
  }
  #merge(mine: Buffer, base: Buffer, theirs: Buffer) {
    if ([mine, base, theirs].some(binary)) return null;
    const dir = mkdtempSync(join(tmpdir(), "counterpart-merge-")), dos = mine.includes("\r\n");
    try {
      const names = ["mine", "base", "theirs"].map((n) => join(dir, n));
      [mine, base, theirs].forEach((data, i) => writeFileSync(names[i]!, lf(data)));
      const r = spawnSync("git", ["merge-file", "-p", "-L", "yours", "-L", "before", "-L", "teammate", ...names as [string, string, string]], { maxBuffer: 64_000_000, windowsHide: true });
      if (r.error) throw new Error("Git is needed to merge edits. Install it from git-scm.com, then try again.");
      if (r.status === null || r.status > 127) return null;
      return { data: dos ? crlf(r.stdout) : r.stdout, clean: r.status === 0 };
    } finally { rmSync(dir, { recursive: true, force: true }); }
  }

  /** Saves what is there now, then writes. Deletions go first, so a folder can become a file and names can change case. */
  #apply(plan: Step[], state: State): string | null {
    if (!plan.length) return null;
    const now = (path: string) => { const d = this.#read(path); return { d, hash: d ? sha256(d) : undefined }; };
    const backup = join(this.dir, "backups", `${Date.now()}`), saved: { path: string; before: string | null; after: string | null }[] = [];
    mkdirSync(join(backup, "files"), { recursive: true });
    const keep = (path: string, after: Buffer | null) => {
      const { d, hash } = now(path);
      if (d) { mkdirSync(dirname(join(backup, "files", path)), { recursive: true }); writeFileSync(join(backup, "files", path), d); }
      saved.push({ path, before: hash ?? null, after: after ? sha256(after) : null });
      return hash;
    };
    for (const s of plan) {
      this.#target(s.path);
      if (keep(s.from ?? s.path, s.from ? null : s.data) !== s.expect) throw new Error(`${s.path} changed while syncing. It will be retried.`);
      if (s.from) keep(s.path, s.data);
    }
    writeFileSync(join(backup, "index.json"), JSON.stringify({ state, saved }));
    for (const s of plan) {
      const gone = s.from ?? (s.data ? null : s.path);
      if (!gone) continue;
      if (now(gone).hash !== s.expect) throw new Error(`${gone} changed while syncing. It will be retried.`);
      rmSync(this.#target(gone), { force: true });
      for (let d = dirname(join(this.root, gone)); d !== this.root && d.startsWith(this.root); d = dirname(d)) try { rmdirSync(d); } catch { break; }
    }
    for (const s of plan) {
      if (!s.data) continue;
      const full = this.#target(s.path);
      // Last look before writing, so an edit saved a moment ago is never overwritten.
      if (!s.from && now(s.path).hash !== s.expect) throw new Error(`${s.path} changed while syncing. It will be retried.`);
      if (look(full)?.isDirectory()) throw new Error(`${s.path} is a file for the team but a folder here, with files of yours inside. Move them, and it will be retried.`);
      mkdirSync(dirname(full), { recursive: true });
      this.#replace(full, s.data);
    }
    const old = readdirSync(join(this.dir, "backups")).sort();
    for (const n of old.slice(0, -30)) rmSync(join(this.dir, "backups", n), { recursive: true, force: true });
    return backup;
  }

  /**
   * Brings in the newest version. Works out every change first and touches nothing if any file clashes,
   * unless `markers` is set, in which case both sides are written for a person to settle.
   */
  pull(markers = false) { return this.#locked(async () => { const why = this.guard(); if (why) throw new Error(why); return this.#pull(markers); }); }
  async #pull(markers = false): Promise<PullResult> {
    const { manifest: local } = this.scan();
    const state = this.state();
    const news = await this.api.get<{ head: number | null; to: number | null; files: Record<string, string | null> }>(`changes?from=${state.base ?? 0}`);
    const out: PullResult = { from: state.base, to: news.to, changed: [], merged: [], conflicts: [], backup: null };
    if (news.to === null || news.to === state.base) return out;
    const next: Manifest = { ...state.manifest };
    for (const [p, h] of Object.entries(news.files)) if (h) next[p] = h; else delete next[p];

    const lower = new Map(Object.keys(news.files).filter((p) => !news.files[p]).map((p) => [p.toLowerCase(), p]));
    const jobs: { path: string; from?: string; base?: string; theirs?: string; mine: Buffer | null; same: boolean; untouched: boolean }[] = [];
    const renamed = new Set<string>();
    for (const [path, h] of Object.entries(news.files)) if (h) { const old = lower.get(path.toLowerCase()); if (old && old !== path) renamed.add(old); }
    for (const path of Object.keys(news.files)) {
      if (renamed.has(path)) continue;
      this.#target(path);
      const theirs = news.files[path] ?? undefined, twin = lower.get(path.toLowerCase());
      const from = theirs && twin && twin !== path && this.#read(path) === null ? twin : undefined, here = from ?? path;
      const base = state.manifest[here], mine = this.#read(here);
      const hash = mine ? local[here] ?? sha256(mine) : undefined;
      const loose = mine && theirs && !binary(mine) && (sha256(lf(mine)) === theirs || sha256(crlf(mine)) === theirs);
      jobs.push({ path, ...(from ? { from } : {}), base, theirs, mine, same: !from && (hash === theirs || Boolean(loose)), untouched: hash === base });
    }
    const need = jobs.filter((j) => !j.same).flatMap((j) => [j.theirs, !j.untouched && j.mine && j.theirs ? j.base : undefined]).filter((h): h is string => Boolean(h));
    const blobs = await this.api.blobs(need);
    const plan: Step[] = [], unsettled = { ...state.unsettled }, endings = { ...state.endings };
    const style = (path: string, d: Buffer) => (endings[path] === "crlf" ? crlf(d) : endings[path] === "lf" ? lf(d) : d);
    for (const j of jobs) {
      if (j.same) continue;
      const expect = j.mine ? sha256(j.mine) : undefined, theirs = j.theirs ? blobs.get(j.theirs)! : null, step = { path: j.path, expect, ...(j.from ? { from: j.from } : {}) };
      if (j.untouched) { if (theirs || j.mine) plan.push({ ...step, data: theirs && style(j.from ?? j.path, theirs) }); out.changed.push(j.path); continue; }
      const merged = j.mine && theirs ? this.#merge(j.mine, j.base ? blobs.get(j.base)! : Buffer.alloc(0), theirs) : null;
      if (merged?.clean) { plan.push({ ...step, data: merged.data }); out.merged.push(j.path); continue; }
      out.conflicts.push(j.path);
      if (!markers) continue;
      if (merged) plan.push({ ...step, data: merged.data });
      else if (j.mine && theirs) {
        // Pictures and the like cannot hold markers, so both copies are kept until a person picks one.
        const dot = j.path.lastIndexOf("."), side = dot > j.path.lastIndexOf("/") + 1 ? `${j.path.slice(0, dot)}.teammate${j.path.slice(dot)}` : `${j.path}.teammate`;
        const there = this.#read(side);
        plan.push({ path: side, expect: there ? sha256(there) : undefined, data: theirs }); unsettled[j.path] = side;
      } else if (!j.mine && theirs) plan.push({ ...step, data: theirs });
    }
    if (out.conflicts.length && !markers) return out;
    out.backup = this.#apply(plan, state);
    this.save({ ...this.state(), base: news.to, manifest: next, unsettled, branch: state.branch ?? this.branch() });
    return out;
  }

  /** Puts files back as they were before the last sync, and pauses. Later edits are kept. */
  undo() {
    return this.#locked(async (): Promise<{ restored: string[]; kept: string[] } | null> => {
      const dir = join(this.dir, "backups");
      const last = existsSync(dir) ? readdirSync(dir).filter((n) => existsSync(join(dir, n, "index.json"))).sort().at(-1) : undefined;
      if (!last) return null;
      const { state, saved } = JSON.parse(readFileSync(join(dir, last, "index.json"), "utf8")) as { state: State; saved: { path: string; before: string | null; after: string | null }[] };
      const restored: string[] = [], kept: string[] = [];
      const ready = saved.filter(({ path, after }) => { const d = this.#read(path); const same = (d ? sha256(d) : null) === after; if (!same) kept.push(path); return same; });
      for (const { path, before } of ready) if (!before) rmSync(this.#target(path), { force: true });
      for (const { path, before } of ready) { if (before) { const full = this.#target(path); mkdirSync(dirname(full), { recursive: true }); this.#replace(full, readFileSync(join(dir, last, "files", path))); } restored.push(path); }
      this.save({ ...state, paused: true });
      renameSync(join(dir, last, "index.json"), join(dir, last, "undone.json"));
      return { restored, kept };
    });
  }
  resume() { const s = this.state(); delete s.paused; this.save({ ...s, branch: this.branch() }); }

  /** Writes an earlier version's files here as ordinary edits, so it is checked and shared like any other change. */
  restore(version: number) {
    return this.#locked(async () => {
      const pulled = await this.#pull();
      if (pulled.conflicts.length || this.dirty().length) throw new Error("You have work here that is not shared yet. Share it or set it aside first.");
      const state = this.state(), old = (await this.api.get<{ files: Manifest }>(`changes?from=0&to=${version}`)).files;
      const paths = [...new Set([...Object.keys(state.manifest), ...Object.keys(old)])].filter((p) => old[p] !== state.manifest[p]);
      const blobs = await this.api.blobs(paths.map((p) => old[p]).filter((h): h is string => Boolean(h)));
      this.#apply(paths.map((path) => { const d = this.#read(path); return { path, expect: d ? sha256(d) : undefined, data: old[path] ? blobs.get(old[path])! : null }; }), state);
      return paths;
    });
  }

  /** Waits in line after losing a race, so the slowest checks are not repeated for ever. */
  async #turn() {
    for (const until = Date.now() + 600_000; Date.now() < until;) {
      if (!(await this.api.post("turn")).ahead) return;
      await new Promise((r) => setTimeout(r, 700));
    }
  }

  /** Shares this folder's work, but only once `check` passes on exactly the files being shared. */
  publish(message: string, check: () => Promise<CheckOutcome>, extra: { request?: number; attempt?: string; allowDeletes?: boolean; auto?: boolean } = {}) { return this.#locked(() => this.#publish(message, check, extra)); }
  async #publish(message: string, check: () => Promise<CheckOutcome>, { allowDeletes, ...extra }: { request?: number; attempt?: string; allowDeletes?: boolean; auto?: boolean }): Promise<PublishResult> {
    const why = this.guard();
    if (why) return { status: "blocked", detail: why };
    let inLine: NodeJS.Timeout | undefined;
    try {
      for (let tries = 0; tries < 8; tries++) {
        const pulled = await this.#pull();
        if (pulled.conflicts.length) return { status: "conflict", detail: pulled.conflicts.join(", ") };
        const { manifest: before, big } = this.scan(), state = this.state();
        const waiting = Object.entries(state.unsettled ?? {}).filter(([, side]) => existsSync(join(this.root, side)));
        if (waiting.length) return { status: "blocked", detail: `Choose a version of ${waiting[0]![0]}: keep the one you want under that name, then delete ${waiting[0]![1]}.` };
        const grown = big.find((p) => state.manifest[p]);
        if (grown) return { status: "blocked", detail: `${grown} is now larger than 5 MB, so it can no longer be shared. Make it smaller, or move it out of the project.` };
        const changed = this.dirty(before, state.manifest);
        if (!changed.length) return { status: "nothing" };
        const lost = changed.filter((p) => !before[p]), total = Object.keys(state.manifest).length;
        if (!allowDeletes && lost.length > 10 && lost.length > total * 0.3) return { status: "blocked", detail: `This would delete ${lost.length} of the team's ${total} files. If you mean to, run: counterpart share --allow-deletes` };
        const upload = new Map<string, Buffer>();
        for (const path of changed) {
          if (!before[path]) continue;
          const data = this.shared(path, state), text = binary(data) ? "" : data.toString("utf8");
          if (MARKERS.test(text)) return { status: "blocked", detail: `${path} still has conflict markers.` };
          const key = findKey(text);
          if (key) return { status: "blocked", detail: `${path} seems to contain a real ${key}. Move it to a secret: counterpart secret set NAME` };
          upload.set(before[path]!, data);
        }
        const result = await check();
        if (!result.ok) return { status: "checks-failed", detail: result.detail };
        const after = this.scan().manifest;
        if (this.dirty(after, before).length) continue; // edited (or generated files) during the checks: check again
        await this.api.upload(upload);
        try {
          const snapshot = await this.api.post<Snapshot>("versions", { parent: state.base, changes: Object.fromEntries(changed.map((p) => [p, before[p] ?? null])), message, checks: result.checks, promises: result.promises ?? [], evidence: result.detail.slice(0, 6000), ...extra });
          const s = this.state();
          this.save({ ...s, base: snapshot.id, manifest: after, unsettled: {}, branch: s.branch ?? this.branch() });
          const notice = sameNumber(changed.filter((p) => before[p] && !state.manifest[p]), Object.keys(before));
          return { status: "published", snapshot, ...(notice ? { notice } : {}) };
        } catch (e) {
          if (!(e instanceof ApiError) || e.status !== 409 || /no longer current/.test(e.message)) throw e;
          await this.#turn();
          inLine ??= setInterval(() => void this.api.post("turn").catch(() => {}), 15_000);
        }
      }
      return { status: "busy", detail: "Files kept changing while they were being checked. It will be tried again." };
    } finally { if (inLine) { clearInterval(inLine); await this.api.post("turn", { done: true }).catch(() => {}); } }
  }

  /** Writes one version, and optionally unshared changes on top, into an empty folder. */
  async checkout(version: number, extra: Record<string, string | null> = {}) {
    const { files } = await this.api.get<{ files: Manifest }>(`changes?from=0&to=${version}`);
    const want: Record<string, string | null> = { ...files, ...extra }, blobs = await this.api.blobs(Object.values(want).filter((h): h is string => Boolean(h)));
    for (const [path, hash] of Object.entries(want)) {
      if (!hash) continue;
      const full = this.#target(path);
      mkdirSync(dirname(full), { recursive: true });
      writeFileSync(full, blobs.get(hash)!);
    }
    this.save({ base: version, manifest: files });
  }
}

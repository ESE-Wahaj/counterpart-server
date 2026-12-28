import { copyFileSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, unlinkSync } from "node:fs";
import { createServer } from "node:net";
import { availableParallelism, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { mismatch } from "../shared/contract.ts";
import type { ContractCase, ProjectConfig } from "../shared/types.ts";
import { run, start, stopTree, tail } from "./run.ts";
import { listFiles, type CheckOutcome } from "./workspace.ts";

function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const s = createServer().once("error", reject).listen(0, "127.0.0.1", () => { const { port } = s.address() as { port: number }; s.close(() => resolve(port)); });
  });
}

/** Makes each call against an app that is running, and compares what comes back. */
export async function callCases(base: string, cases: ContractCase[], wait = () => AbortSignal.timeout(10_000), extra: Record<string, string> = {}): Promise<{ ok: boolean; detail: string }> {
  const lines: string[] = [];
  let ok = true;
  for (const c of cases) {
    let problem: string | null = null;
    try {
      const target = new URL(base + c.path);
      if (target.origin !== new URL(base).origin) throw new Error("the path leads away from the app");
      const res = await fetch(target, {
        method: c.method, redirect: "manual", signal: wait(),
        headers: { ...(c.body !== undefined ? { "content-type": "application/json" } : {}), ...c.headers, ...extra },
        ...(c.body !== undefined && c.method !== "GET" ? { body: JSON.stringify(c.body) } : {}),
      });
      const text = await res.text();
      if (res.status !== c.expect.status) problem = `expected status ${c.expect.status} but got ${res.status}: ${text.slice(0, 300)}`;
      else if (c.expect.json !== undefined) {
        let actual: unknown;
        try { actual = JSON.parse(text); } catch { problem = `expected JSON but got: ${text.slice(0, 200)}`; }
        problem ??= mismatch(c.expect.json, actual);
      }
    } catch (e) { problem = (e as Error).message; }
    if (problem) ok = false;
    lines.push(problem ? `✗ ${c.name}: ${problem}` : `✓ ${c.name}`);
  }
  return { ok, detail: lines.join("\n") };
}

/** Starts the real app and calls it the way the requester said they will. */
export async function runContract(cwd: string, service: NonNullable<ProjectConfig["service"]>, cases: ContractCase[], signal?: AbortSignal, also?: string[]): Promise<{ ok: boolean; detail: string }> {
  const port = await freePort();
  const base = service.url.replace("{port}", String(port)).replace(/\/+$/, "");
  const origin = new URL(base);
  if (!["127.0.0.1", "localhost", "[::1]"].includes(origin.hostname)) return { ok: false, detail: "service.url must point at this computer." };
  const app = start(service.start.replace("{port}", String(port)), cwd, { PORT: String(port) }, undefined, { also });
  const wait = () => signal ? AbortSignal.any([signal, AbortSignal.timeout(10_000)]) : AbortSignal.timeout(10_000);
  try {
    const until = Date.now() + 60_000;
    for (;;) {
      if (app.child.exitCode !== null) return { ok: false, detail: `The app stopped before it was ready.\n${tail(app.output())}` };
      try { await fetch(base + (service.readyPath ?? "/"), { signal: wait(), redirect: "manual" }); break; } catch { /* not up yet */ }
      if (signal?.aborted || Date.now() > until) return { ok: false, detail: `The app did not start listening at ${base}.\n${tail(app.output())}` };
      await new Promise((r) => setTimeout(r, 50));
    }
    return await callCases(base, cases, wait);
  } finally { await stopTree(app.child); }
}

export interface Job { cases: ContractCase[]; promise?: { id: number; title: string; to: string } }

/** Runs in a throwaway copy, so example calls never write into the data of someone's working folder. */
async function inCopy<T>(root: string, files: string[], work: (dir: string) => Promise<T>): Promise<T> {
  const dir = mkdtempSync(join(tmpdir(), "counterpart-run-"));
  const linked: string[] = [];
  try {
    for (const path of files) { mkdirSync(dirname(join(dir, path)), { recursive: true }); copyFileSync(join(root, path), join(dir, path)); }
    // Installed packages are borrowed, not copied: they can be huge.
    for (const path of new Set(["node_modules", ".venv", "venv", ...files.filter((p) => /(^|\/)package\.json$/.test(p)).map((p) => join(dirname(p), "node_modules"))])) {
      if (existsSync(join(root, path)) && !existsSync(join(dir, path))) { symlinkSync(realpathSync(join(root, path)), join(dir, path), "junction"); linked.push(join(dir, path)); }
    }
    return await work(dir);
  } finally {
    // Undo the links first. If one will not go, leave the copy, so the real packages are never at risk.
    try { for (const l of linked) unlinkSync(l); rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch { /* harmless leftovers */ }
  }
}

export async function runChecks(root: string, config: ProjectConfig, jobs: Job[] = [], opts: { signal?: AbortSignal } = {}): Promise<CheckOutcome> {
  const lines: string[] = [];
  for (const command of config.checks ?? []) {
    const r = await run(command, root, { signal: opts.signal });
    if (!r.ok) return { ok: false, checks: "none", detail: `✗ ${command}${r.timedOut ? " (took too long)" : ""}\n${tail(r.output)}` };
    lines.push(`✓ ${command}`);
  }
  if (jobs.length && !config.service) return { ok: false, checks: "none", detail: "There are example calls to test, but counterpart.json has no service to start, so they cannot be tested." };
  // Each set gets its own fresh app and files, so one set's leftovers never change another's result.
  const results: { ok: boolean; detail: string }[] = [], queue = jobs.map((job, i) => ({ job, i })), files = jobs.length ? listFiles(root) : [];
  await Promise.all(Array.from({ length: Math.min(Math.max(2, Math.floor(availableParallelism() / 2)), jobs.length) }, async () => {
    for (let next; (next = queue.shift());) { const { job, i } = next; results[i] = await inCopy(root, files, (dir) => runContract(dir, config.service!, job.cases, opts.signal, [root])); }
  }));
  let ok = true, broke = false;
  jobs.forEach(({ promise }, i) => {
    const r = results[i]!;
    if (!r.ok) { ok = false; if (promise) broke = true; }
    if (!promise) lines.push(r.detail);
    else lines.push(r.ok ? `✓ Still works for ${promise.to}: ${promise.title}` : `✗ This breaks "${promise.title}", which ${promise.to} relies on (request #${promise.id}).\n${r.detail}`);
  });
  if (!ok) return { ok, checks: "none", detail: lines.join("\n"), broke };
  const tested = Boolean(config.checks?.length || jobs.length);
  return { ok, checks: tested ? "passed" : "none", detail: tested ? lines.join("\n") : "No checks are set up, so nothing was tested." };
}

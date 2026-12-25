import { spawn, type ChildProcess } from "node:child_process";
import { boxArgs, boxed } from "./box.ts";

/** Longest a check may take. */
const LIMIT_MS = 900_000;
export interface RunResult { ok: boolean; output: string; /** Without error messages, for programs that answer in JSON. */ stdout: string; timedOut: boolean }

/** Stops a process we started, and everything it started. */
export async function stopTree(child: ChildProcess) {
  if (!child.pid || child.exitCode !== null) return;
  if (process.platform === "win32") await new Promise<void>((done) => { const k = spawn("taskkill", ["/PID", String(child.pid), "/T", "/F"], { windowsHide: true, stdio: "ignore" }); k.on("close", () => done()).on("error", () => done()); });
  else try { process.kill(-child.pid, "SIGKILL"); } catch { child.kill("SIGKILL"); }
}

/** Keys the AI agent needs and the project's own code must never see. Filled by the server agent when it starts. */
export const agentKeys: Record<string, string> = {};
export function keepFromChecks() {
  for (const [k, v] of Object.entries(process.env)) {
    if (k === "COUNTERPART_HOME" || k === "COUNTERPART_AGENT_COMMAND" || k === "COUNTERPART_BOX" || !/(KEY|KEYS|TOKEN|SECRET|PASSWORD|CREDENTIALS)$|^(ANTHROPIC|CLAUDE|OPENAI|CODEX|GEMINI|GOOGLE|AWS|AZURE|COUNTERPART|DATABASE)_/i.test(k)) continue;
    if (!/^COUNTERPART_/.test(k)) agentKeys[k] = v!;
    delete process.env[k];
  }
}

/** `free` runs outside the locked box, for the AI agents themselves. `also` are more folders the box may read. */
export interface Where { free?: boolean; also?: string[]; onLine?: (line: string) => void }
/** `command` always comes from this computer's own trusted settings, never from a request. */
export function start(command: string, cwd: string, env: Record<string, string> = {}, input?: string, where: Where = {}) {
  const [program, args, shell] = boxed() && !where.free ? ["bwrap", [...boxArgs(cwd, where.also), "/bin/sh", "-c", command], false] as const : [command, [], true] as const;
  const child = spawn(program, args, { cwd, shell, windowsHide: true, detached: process.platform !== "win32", env: { ...process.env, ...env }, stdio: [input === undefined ? "ignore" : "pipe", "pipe", "pipe"] });
  let output = "", stdout = "", part = "";
  const keep = (d: Buffer) => { output = (output + d.toString()).slice(-200_000); };
  child.stdout!.on("data", (d: Buffer) => { stdout = (stdout + d.toString()).slice(-400_000); keep(d); if (where.onLine) { const all = (part + d.toString()).split("\n"); part = all.pop()!; for (const l of all) where.onLine(l); } });
  child.stderr!.on("data", keep);
  if (input !== undefined) { child.stdin!.on("error", () => {}); child.stdin!.end(input); }
  return { child, output: () => output, stdout: () => stdout };
}

export function run(command: string, cwd: string, opts: { env?: Record<string, string>; input?: string; timeoutMs?: number; signal?: AbortSignal } & Where = {}): Promise<RunResult> {
  return new Promise((resolve) => {
    const { child, output, stdout } = start(command, cwd, opts.env, opts.input, opts);
    let timedOut = false;
    const timer = setTimeout(() => { timedOut = true; void stopTree(child); }, opts.timeoutMs ?? LIMIT_MS);
    const abort = () => void stopTree(child);
    opts.signal?.addEventListener("abort", abort, { once: true });
    if (opts.signal?.aborted) abort();
    const done = (ok: boolean, extra = "") => { clearTimeout(timer); opts.signal?.removeEventListener("abort", abort); resolve({ ok: ok && !timedOut, output: output() + extra, stdout: stdout(), timedOut }); };
    child.on("error", (e) => done(false, e.message));
    child.on("close", (code) => done(code === 0));
  });
}

export const tail = (text: string, n = 2500) => (text.length > n ? `…${text.slice(-n)}` : text).trim();

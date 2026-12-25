import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { sha256 } from "./shared/crypto.ts";
import { AGENTS, installed } from "./client/agents.ts";
import { Api, ApiError } from "./client/api.ts";
import { dataDir, fingerprint, loadLocal, projectConfig, saveLocal, type Local } from "./client/config.ts";
import { boxed, openBox } from "./client/box.ts";
import { startDaemon } from "./client/daemon.ts";
import { keepFromChecks } from "./client/run.ts";

interface Settings { user: string; uses: string; budget: number; minutes: number; parallel: number; commands: string | null; allowed: boolean }

/** The server agent: a teammate without a person. It builds commands, and tests pull requests, on a computer that is always on. */
export async function runProject(server: string, key: string, log: (s: string) => void, pollMs = 3000) {
  const me = await new Api({ server, token: key }).get("/me"), p = me.projects[0];
  if (!p || !me.device) throw new Error("This is not a server agent's key. Make one in the project, under Server agent.");
  const root = dataDir("runner", p.id), api = new Api({ server, token: key, project: p.id }), say = (s: string) => log(`${p.slug}: ${s}`);
  mkdirSync(root, { recursive: true });
  if (!existsSync(join(root, ".git"))) spawnSync("git", ["init", "-q"], { cwd: root, windowsHide: true });

  /** Follows what people chose in the app. Commands run only if a person allowed exactly this text of them. */
  const follow = async () => {
    const s = await api.get<Settings>("agent"), file = join(root, "counterpart.json");
    let trusted: string | undefined;
    try { if (existsSync(file) && s.allowed && sha256(readFileSync(file)) === s.commands) trusted = fingerprint(projectConfig(root)); } catch { /* not valid: stays untrusted */ }
    const next: Local = {
      server, project: p.id, org: p.org, slug: p.slug, projectName: p.name, token: key, device: me.device, user: me.id, name: me.name, publicKey: "", privateKey: "",
      runner: true, autoShare: false, quietSeconds: 0, maxBudgetUsd: s.budget, buildMinutes: s.minutes, parallel: s.parallel,
      ...(trusted ? { trusted } : {}), ...(s.uses ? { agent: s.uses } : {}), ...(process.env.COUNTERPART_AGENT_COMMAND ? { agentCommand: process.env.COUNTERPART_AGENT_COMMAND } : {}),
    };
    if (!existsSync(join(root, ".counterpart", "local.json")) || JSON.stringify(loadLocal(root)) !== JSON.stringify(next)) saveLocal(root, next);
  };
  await follow();
  await api.post("agent/hello", { has: Object.keys(AGENTS).filter((id) => AGENTS[id]!.build && installed(id)), box: boxed() ? "bubblewrap" : "" });
  const daemon = await startDaemon(root, say, pollMs), timer = setInterval(() => void follow().catch(() => {}), pollMs);
  return { root, done: daemon.done.finally(() => clearInterval(timer)), stop: async () => { clearInterval(timer); await daemon.stop(); } };
}

export async function runner() {
  const server = process.env.COUNTERPART_URL, keys = (process.env.COUNTERPART_RUNNER_KEYS ?? "").split(/[\s,]+/).filter(Boolean);
  if (!server || !keys.length) throw new Error("Set COUNTERPART_URL to the server's address and COUNTERPART_RUNNER_KEYS to one or more keys from the project's Server agent page.");
  keepFromChecks();
  const log = (s: string) => console.log(`${new Date().toISOString()}  ${s}`), box = openBox();
  log(box.on ? "The project's code runs in a locked box." : `The project's code runs without a locked box, with the same rights as this program. ${box.why}`);
  let stopping = false;
  const running = new Set<Awaited<ReturnType<typeof runProject>>>();
  const quit = () => { stopping = true; void Promise.all([...running].map((r) => r.stop())).then(() => process.exit(0)); };
  process.on("SIGINT", quit).on("SIGTERM", quit);
  // One project with a problem must not stop the others.
  await Promise.all(keys.map(async (key) => {
    while (!stopping) {
      try { const r = await runProject(server, key, log); running.add(r); await r.done; running.delete(r); }
      catch (e) { log((e as Error).message); if (e instanceof ApiError && e.status === 401) return; }
      if (!stopping) await new Promise((r) => setTimeout(r, 15_000));
    }
  }));
  if (!stopping) process.exitCode = 1;
}

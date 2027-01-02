import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { sha256 } from "../shared/crypto.ts";
import type { ProjectConfig } from "../shared/types.ts";

/** One connected folder. Kept in .counterpart/, which is never shared. */
export interface Local {
  server: string; cert?: string; project: string; org: string; slug: string; projectName: string;
  token: string; device: string; user: string; name: string; publicKey: string; privateKey: string;
  trusted?: string; autoShare: boolean; quietSeconds: number; agent?: string; agentCommand?: string; maxBudgetUsd: number; buildMinutes: number;
  /** Keep conversations with agents in this folder, from this time on. Shared at once, or only for this person. */
  chats?: { since: number; shared: boolean };
  /** The person said once that agents in this folder may use Counterpart's tools without asking each time. */
  quiet?: boolean;
  /** This folder belongs to the server agent, not to a person. */
  runner?: boolean;
  /** How many builds the server agent does at once. */
  parallel?: number;
}
/** This person's sign-in on this computer. It can connect folders, but never approve anything. */
export interface Account { server: string; cert?: string; token: string }
const home = () => process.env.COUNTERPART_HOME ?? join(homedir(), ".counterpart");
const accountFile = () => join(home(), "account.json");
export const dataDir = (...parts: string[]) => join(home(), ...parts);
export const loadAccount = (): Account | null => { try { return JSON.parse(readFileSync(accountFile(), "utf8")); } catch { return null; } };
export function saveAccount(a: Account) { mkdirSync(home(), { recursive: true }); privately(accountFile(), JSON.stringify(a, null, 2)); }

/** Only this person's account on the computer may read the file. */
export function privately(file: string, data: string) {
  writeFileSync(file, data, { mode: 0o600 });
  if (process.platform !== "win32") chmodSync(file, 0o600);
  else if (process.env.USERNAME) spawnSync("icacls", [file, "/inheritance:r", "/grant:r", `${process.env.USERDOMAIN ? `${process.env.USERDOMAIN}\\` : ""}${process.env.USERNAME}:F`], { windowsHide: true, stdio: "ignore" });
}

export function findRoot(from = process.cwd()): string {
  for (let dir = resolve(from); ; dir = dirname(dir)) {
    if (existsSync(join(dir, ".counterpart", "local.json"))) return dir;
    if (dirname(dir) === dir) throw new Error("This folder is not connected to a project yet. Run: counterpart link");
  }
}
export const loadLocal = (root: string): Local => JSON.parse(readFileSync(join(root, ".counterpart", "local.json"), "utf8"));
export const saveLocal = (root: string, local: Local) => { mkdirSync(join(root, ".counterpart"), { recursive: true }); writeFileSync(join(root, ".counterpart", "local.json"), JSON.stringify(local, null, 2), { mode: 0o600 }); };

export function projectConfig(root: string): ProjectConfig {
  const file = join(root, "counterpart.json");
  if (!existsSync(file)) return {};
  let c: any;
  try { c = JSON.parse(readFileSync(file, "utf8")); } catch { throw new Error("counterpart.json is not valid JSON."); }
  const text = (v: unknown, name: string) => { if (typeof v !== "string" || !v.trim()) throw new Error(`counterpart.json: ${name} must be text.`); return v; };
  return {
    ...(c.setup ? { setup: text(c.setup, "setup") } : {}),
    ...(c.checks ? { checks: (Array.isArray(c.checks) ? c.checks : [c.checks]).map((x: unknown) => text(x, "checks")) } : {}),
    ...(c.service ? { service: { start: text(c.service.start, "service.start"), url: text(c.service.url, "service.url"), ...(c.service.readyPath ? { readyPath: text(c.service.readyPath, "service.readyPath") } : {}) } } : {}),
  };
}
export const fingerprint = (config: ProjectConfig) => sha256(JSON.stringify(config));

/** Commands arrive with teammates' code, so a changed command never runs until this person has seen it. */
export function trustedConfig(root: string, local: Local): ProjectConfig {
  const config = projectConfig(root);
  if (Object.keys(config).length && fingerprint(config) !== local.trusted) throw new Untrusted();
  return config;
}
export class Untrusted extends Error {
  constructor() { super("The commands in counterpart.json are new or changed. Read them, then run: counterpart trust"); }
}

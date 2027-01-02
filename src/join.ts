// The commands around getting started: joining by an invitation, looking for problems, and the decisions as a file.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { AGENTS, installed } from "./client/agents.ts";
import { Api } from "./client/api.ts";
import { fingerprint, loadAccount, loadLocal, projectConfig } from "./client/config.ts";

export interface Invitation { server: string; code: string; org: string; project: string | null; from: string; place: string | null }
/** Reads the link that a teammate sent. */
export async function invitation(link: string | undefined): Promise<Invitation> {
  let u: URL | undefined; try { u = new URL(link ?? ""); } catch { /* explained below */ }
  const code = /^\/invite\/([\w-]{16,64})\/?$/.exec(u?.pathname ?? "")?.[1];
  if (!u || !code) throw new Error("Give the invitation link you got. For example: counterpart join https://counter-part.org/invite/...");
  if (u.protocol !== "https:" && !/^(127(\.\d{1,3}){3}|localhost|\[::1\])$/.test(u.hostname)) throw new Error("Only a server on this computer may be used without encryption. Ask for a link that starts with https.");
  const r = await fetch(`${u.origin}/api/invites/${code}`, { signal: AbortSignal.timeout(20_000) }).catch(() => { throw new Error(`${u.origin} does not answer. Check your connection, then try again.`); }), v = await r.json().catch(() => ({})) as any;
  if (!r.ok) throw new Error(v.error ?? "This invitation does not work any more. Ask for a new one.");
  return { server: u.origin, code, org: v.org, project: v.project, from: v.from, place: v.place };
}
/** Such as D:\\Projects: folders side by side, no file of its own, and nothing that says it is a project. */
export function holdsProjects(dir: string): boolean {
  const all = readdirSync(dir, { withFileTypes: true }); if (all.some((f) => [".git", ".counterpart"].includes(f.name))) return false;
  const seen = all.filter((f) => !f.name.startsWith(".")); return seen.length > 0 && seen.every((f) => f.isDirectory()) && seen.some((f) => [".git", "package.json", ".counterpart"].some((m) => existsSync(join(dir, f.name, m))));
}
/** The folder for the code. The one we are in when it is empty or already a project, and a new one beside everything else. */
export function folderFor(name: string, here: boolean): string {
  const cwd = process.cwd(), own = resolve(cwd) === resolve(homedir()), inside = readdirSync(cwd);
  if (here && !own) return cwd;
  if (!own && (!inside.length || inside.some((f) => [".git", "counterpart.json", ".counterpart", "package.json"].includes(f)))) return cwd;
  const to = join(cwd, name); mkdirSync(to, { recursive: true }); return to;
}
export interface Place { server: string; org?: string; slug?: string }
/** What people paste to say which project: its page, a page inside it, its address for agents, or only team/shop. Without a project it means all of them. */
export function placeOf(said: string | undefined, usual: string): Place {
  const t = (said ?? "").trim().replace(/^["'<]+|["'>]+$/g, ""), whole = !t ? usual : /^[a-z]+:\/\//i.test(t) ? t : /^(localhost|\[::1\]|[\w-]+(\.[\w-]+)+)(:\d+)?(\/|$)/i.test(t) ? `${/^(localhost|127\.|\[)/i.test(t) ? "http" : "https"}://${t}` : `${usual}/${t}`;
  let u: URL; try { u = new URL(whole); } catch { throw new Error(`"${t}" is not an address. Copy the one your browser shows when your project is open, such as https://counter-part.org/team/shop`); }
  if (!/^https?:$/.test(u.protocol)) throw new Error("The address has to start with https://");
  if (u.protocol === "http:" && !/^(127(\.\d{1,3}){3}|localhost|\[::1\])$/.test(u.hostname)) throw new Error("Only a server on this computer may be used without encryption. Use its https address.");
  const w = u.pathname.split("/").filter(Boolean); if (w[0] === "mcp") w.shift();
  if (w[0] === "invite") throw new Error(`This is an invitation. Run: counterpart join ${u.origin}${u.pathname}`);
  if (!w.length || ["setup", "home", "account"].includes(w[0]!)) return { server: u.origin };
  if (w.length < 2 || !w.slice(0, 2).every((x) => /^[\w-]{1,80}$/.test(x))) throw new Error(`"${t}" names no project. Copy the address your browser shows when your project is open, such as https://counter-part.org/team/shop`);
  return { server: u.origin, org: w[0]!, slug: w[1]! };
}
/** Each agent's own commands for an address: what adds it, what shows it, and what signs in. A project's address counts in this folder where the agent can do that, and has a name of its own where it cannot. */
const BY_ADDRESS: Record<string, (url: string, slug?: string) => { add: string[]; look: string[]; login?: string[]; then?: string; itself?: boolean }> = {
  claude: (url, slug) => ({ add: ["mcp", "add", "--transport", "http", "--scope", slug ? "local" : "user", "counterpart", url], look: ["mcp", "get", "counterpart"], login: ["mcp", "login", "counterpart"] }),
  codex: (url, slug) => { const name = slug ? `counterpart-${slug}` : "counterpart"; return { add: ["mcp", "add", name, "--url", url], look: ["mcp", "get", name], login: ["mcp", "login", name], itself: true }; }, // its add opens the browser by itself
  gemini: (url, slug) => ({ add: ["mcp", "add", "counterpart", url, "--transport", "http", "--scope", slug ? "project" : "user"], look: ["mcp", "list"], then: "start it and type /mcp auth counterpart" }),
  grok: (url, slug) => ({ add: ["mcp", "add", "--transport", "http", "--scope", slug ? "project" : "user", "counterpart", url], look: ["mcp", "get", "counterpart"], then: "start it, type /mcps, and press i on counterpart" }),
};
export interface Connected { name: string; state: "ready" | "sign in" | "other" | "failed"; say: string }
/** Connects every agent on this computer by address. Nothing has to be installed or linked for it, and it can be run again. */
export function connectAll(at: Place, opts: { login?: boolean; say?: (text: string) => void } = {}): Connected[] {
  const url = at.org ? `${at.server}/mcp/${at.org}/${at.slug}` : `${at.server}/mcp`, say = opts.say ?? (() => {});
  if (!/^https?:\/\/[\w.:[\]-]+\/mcp(\/[\w-]+\/[\w-]+)?$/.test(url)) throw new Error("This is not the address of a project."); // it becomes part of a command
  const shell = process.platform === "win32";
  return Object.keys(BY_ADDRESS).filter(installed).map((id) => {
    const how = BY_ADDRESS[id]!(url, at.slug), name = AGENTS[id]!.name;
    const quiet = (a: string[]) => { const r = spawnSync(id, a, { windowsHide: true, encoding: "utf8", shell, timeout: 45_000 }); return { ok: r.status === 0, text: `${r.stdout ?? ""}${r.stderr ?? ""}` }; };
    const there = (text: string) => text.split(/[\s"',()]+/).includes(url);
    say(`${name}: connecting …`);
    const line = `${id} ${how.add.join(" ")}`, signIn = `run: ${id} ${how.login?.join(" ")}`, before = quiet(how.look).text;
    if (!there(before)) {
      if (how.itself && opts.login === false) return { name, state: "sign in", say: `run: ${line}` };
      if (how.itself) say(`${name}: your browser opens. Press Allow there.`);
      const added = how.itself ? { ok: spawnSync(id, how.add, { stdio: "inherit", shell, timeout: 300_000 }).status === 0, text: "" } : quiet(how.add);
      if (added.ok && how.itself) return { name, state: "ready", say: "connected and signed in" };
      if (!added.ok) {
        const old = how.itself ? quiet(how.look).text : before;
        if (how.itself && there(old)) return { name, state: "sign in", say: signIn };
        if (/https?:\/\//.test(old) && /\bcounterpart\b/.test(old)) return { name, state: "other", say: `it has a connection called counterpart to another address. To replace it, run: ${id} mcp remove counterpart, then this command again` };
        return { name, state: "failed", say: `${line} did not work${added.text.trim() ? `: ${added.text.trim().split("\n").at(-1)!.slice(0, 200)}` : ""}` };
      }
    }
    if (!how.login) return { name, state: "sign in", say: how.then! };
    if (opts.login === false) return { name, state: "sign in", say: signIn };
    say(`${name}: your browser opens. Press Allow there.`);
    const done = spawnSync(id, how.login, { stdio: "inherit", shell, timeout: 300_000 }).status === 0;
    return done ? { name, state: "ready", say: "connected and signed in" } : { name, state: "sign in", say: id === "claude" ? "start it, type /mcp, choose counterpart and sign in" : signIn };
  });
}

const START = "<!-- counterpart decisions: start -->", END = "<!-- counterpart decisions: end -->";
/** Puts our part into a file and leaves every other line of it alone. */
export function placed(old: string, text: string): string {
  const a = old.indexOf(START), b = old.indexOf(END), part = `${START}\n${text.trim()}\n${END}`;
  if ((a < 0) !== (b < 0) || b < a) throw new Error("AGENTS.md has only one of the two marks that Counterpart puts around its part. Remove that mark, then try again.");
  return a < 0 ? `${old.trimEnd()}${old.trim() ? "\n\n" : ""}${part}\n` : old.slice(0, a) + part + old.slice(b + END.length);
}
export async function decisions(api: Api, root: string, write: boolean): Promise<string> {
  const { text, count } = await api.get<{ text: string; count: number }>("handbook");
  if (!count) return "There are no accepted decisions yet.";
  if (!write) return text;
  const file = join(root, "AGENTS.md"), claude = join(root, "CLAUDE.md"), read = (f: string) => (existsSync(f) ? readFileSync(f, "utf8") : "");
  const old = read(file), next = placed(old, text), changed = next !== old; if (changed) writeFileSync(file, next);
  // Claude Code reads CLAUDE.md, which can point to the other file.
  const theirs = read(claude), point = !/AGENTS\.md/.test(theirs); if (point) writeFileSync(claude, `${theirs.trimEnd()}${theirs.trim() ? "\n\n" : ""}@AGENTS.md\n`);
  return changed || point ? `${count} ${count === 1 ? "decision is" : "decisions are"} in AGENTS.md now${point ? ", and CLAUDE.md points to it" : ""}. Share or commit the change as usual.` : "AGENTS.md already has the newest decisions.";
}

/** Looks at everything that has to be right, and says how to correct what is not. */
export async function doctor(root: string | undefined): Promise<boolean> {
  let fine = true;
  const say = (ok: boolean | null, what: string, fix = "") => { if (ok === false) fine = false; console.log(`${ok === null ? "  -  " : ok ? " ok  " : "FIX  "}${what}${fix && ok !== true ? `\n       ${fix}` : ""}`); };
  const [big = 0, small = 0] = process.versions.node.split(".").map(Number); say(big > 22 || (big === 22 && small >= 18), `Node ${process.versions.node}`, "Counterpart needs Node 22.18 or newer. Install it from nodejs.org.");
  const run = (c: string, a: string[]) => { const r = spawnSync(c, a, { encoding: "utf8", windowsHide: true, shell: process.platform === "win32" && c === "npm", timeout: 15_000 }); return r.status === 0 ? r.stdout.trim() : ""; };
  const git = run("git", ["--version"]); say(!!git, git || "Git", "Install Git from git-scm.com.");
  const npm = run("npm", ["--version"]); say(npm ? true : null, npm ? `npm ${npm}` : "npm was not found", "It is only needed to install or update this program.");
  if (Number(npm.split(".")[0]) >= 12) say(null, "This npm refuses programs from an address unless you allow it", "To update Counterpart: npm install -g --allow-remote=root https://counter-part.org/counterpart.tgz");
  const local = root && existsSync(join(root, ".counterpart", "local.json")) ? loadLocal(root) : undefined, account = loadAccount(), at = local ?? account;
  if (!at) say(null, "Not signed in on this computer", "counterpart join <invitation link>, or counterpart setup <address of your project>");
  else {
    const began = Date.now(), up = await new Api({ server: at.server, ...(at.cert ? { cert: at.cert } : {}) }).get("/about").then((v: any) => v, () => null); say(!!up, up ? `${at.server} answers, version ${up.version}` : `${at.server} does not answer`, "Check your connection. If the server is your own, check that it is running.");
    if (up && !at.cert) { const date = Date.parse(await fetch(`${at.server}/health`).then((r) => r.headers.get("date") ?? "", () => "")); if (date) { const off = Math.round(Math.abs(date - (began + Date.now()) / 2) / 1000); say(off < 120, off < 120 ? "This computer's clock is right" : `This computer's clock is ${Math.round(off / 60)} minutes off`, "Set the clock by itself in your system's settings. Signing in fails when it is wrong."); } }
    if (up && account) { const ok = await new Api(account).get("/me").then(() => true, () => false); say(ok || (local ? null : false), ok ? "Signed in on this computer" : "The sign-in on this computer has ended", `counterpart login ${account.server}`); }
    if (up && local) {
      const ok = await new Api(local).get("brief").then(() => true, (e) => (e as Error).message); say(ok === true, ok === true ? `This folder belongs to ${local.org}/${local.slug}` : `This folder cannot reach ${local.org}/${local.slug}: ${ok}`, `counterpart setup ${local.server}/${local.org}/${local.slug}`);
      say(local.trusted === fingerprint(projectConfig(root!)), "The project's commands were read and allowed", "Read them, then run: counterpart trust");
    }
  }
  const have = Object.keys(AGENTS).filter(installed), names = (l: string[]) => l.map((id) => AGENTS[id]!.name).join(", "); say(have.length ? true : null, have.length ? `Agents on this computer: ${names(have)}` : "No AI agent was found on this computer", "Install one, such as Claude Code or Codex, then run counterpart setup again.");
  if (local) { const not = have.filter((id) => !(existsSync(join(root!, AGENTS[id]!.file)) && readFileSync(join(root!, AGENTS[id]!.file), "utf8").includes("counterpart"))); if (have.length) say(!not.length, not.length ? `Not connected in this folder: ${names(not)}` : "All of them are connected in this folder", `counterpart agents connect ${not.join("\n       counterpart agents connect ")}`); }
  else say(null, "This folder is not connected to a project");
  console.log(fine ? "\nEverything that was checked is fine." : "\nCorrect the lines marked FIX, then run counterpart doctor again.");
  return fine;
}

#!/usr/bin/env -S node --disable-warning=ExperimentalWarning
import { spawn, spawnSync } from "node:child_process";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { hostname } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { parseArgs } from "node:util";
import { newKeyPair } from "./shared/crypto.ts";
import type { Member, ProjectConfig } from "./shared/types.ts";
import { AGENTS, builder, connect, exclude, installed } from "./client/agents.ts";
import { Api, inspect } from "./client/api.ts";
import { dataDir, findRoot, fingerprint, loadAccount, loadLocal, projectConfig, saveAccount, saveLocal, trustedConfig, type Local } from "./client/config.ts";
import { hold } from "./client/daemon.ts";
import { Workspace } from "./client/workspace.ts";
import { byAddress, decisions, doctor, folderFor, invitation } from "./join.ts";

const HELP = `Counterpart: ask for what you need, and only working code reaches you.

Set up
  counterpart join <invitation>  Join a project from the link a teammate sent: sign in, accept, connect every AI agent here.
                                 --here uses this folder for the code. Otherwise it makes a new one when this one is in use.
  counterpart setup <address>    All of it in one go: sign in, connect this folder and every AI agent on this computer, start.
                                 The address is the one of your project, such as https://counter-part.org/team/shop
  counterpart doctor             Checks everything that has to be right, and says how to correct it
  counterpart login [server]     Sign in on this computer, confirmed in your browser
  counterpart link [org/project] Connect this folder to a project
  counterpart start              Keep this folder in sync and handle requests
  counterpart open               Open the project in your browser
  counterpart agents             See which AI agents are connected
  counterpart --version          Print the version of this program
  counterpart agents connect <name>   ${Object.keys(AGENTS).join(", ")}
  counterpart agents use <name>       Which one builds for your teammates
  counterpart chats on [--share]      Keep conversations with agents, and what came of them

Day to day
  counterpart status             What is happening here
  counterpart share [text]       Check and share your work now
  counterpart pull [--markers]   Get the newest version. --markers shows clashes in the files
  counterpart undo               Put files back as before the last sync, and pause
  counterpart restore <version>  Bring back an earlier version for the whole team
  counterpart resume             Continue after undo, or follow the Git branch you are on
  counterpart trust              Read and accept the commands in counterpart.json

The project's memory
  counterpart vault save <folder>  Everything the team knows, as linked Markdown for Obsidian
  counterpart vault add <folder> [--dry-run]   Bring in Markdown notes you already have. --dry-run only says what would happen

Promises
  counterpart promises           What must keep working, and whether it does
  counterpart promises import <file> [--dry-run]   Add the calls of a Postman collection or OpenAPI file
  counterpart promises check [--url https://staging.example.com] [--header "Name: value"] [--writes]
      Calls a running copy of the app, without its code. Only calls that read, unless you add --writes.
      On a build machine, without a folder: set COUNTERPART_PROJECT (the project's address) and COUNTERPART_TOKEN.

While you wait
  counterpart standin [--port 4800] [--to http://127.0.0.1:3000]
      Answers calls you asked a teammate for, as agreed, until the real thing arrives.
  counterpart decisions [--write]  Your team's decisions as text, or written into AGENTS.md for agents that are not connected
  counterpart report [--csv]     Times and results so far, measured from the record

Secrets
  counterpart secret set NAME          Asks for the value, or reads it from a pipe
  counterpart secret grant NAME Sara   For every computer Sara has connected
  counterpart secret revoke NAME Sara
  counterpart secret list
  counterpart run -- npm start         Run a program with your secrets

Run your own server
  counterpart server [--port 4747] [--lan] [--open-signup]
      Uses DATABASE_URL, or starts its own database when PostgreSQL is installed.
      --lan lets other computers on your network connect, always encrypted.
  counterpart server reset-link <email>   For someone who forgot their password
  counterpart goal "Name" "What should be true"   Something big: the server agent plans it, you approve the parts
  counterpart goals              How far every goal is
  counterpart runner             The server agent. Needs COUNTERPART_URL and COUNTERPART_RUNNER_KEYS
`;

function askHidden(question: string): Promise<string> {
  if (!process.stdin.isTTY) return new Promise((done) => { let s = ""; process.stdin.setEncoding("utf8").on("data", (d) => (s += d)).on("end", () => done(s.replace(/\r?\n$/, ""))); });
  return new Promise((done) => {
    const rl = createInterface({ input: process.stdin, output: process.stdout, terminal: true });
    rl.question(question, (answer) => { rl.close(); process.stdout.write("\n"); done(answer); });
    (rl as any)._writeToOutput = () => {};
  });
}

function guessConfig(root: string): ProjectConfig {
  try {
    const pkg = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
    const real = (s?: string) => Boolean(s && !/no test specified/.test(s));
    return {
      ...(pkg.dependencies || pkg.devDependencies ? { setup: existsSync(join(root, "package-lock.json")) ? "npm ci" : "npm install" } : {}),
      ...(real(pkg.scripts?.test) ? { checks: ["npm test"] } : {}),
      ...(real(pkg.scripts?.start) ? { service: { start: "npm start", url: "http://127.0.0.1:{port}" } } : {}),
    };
  } catch { return {}; }
}

function openBrowser(url: string) {
  const [cmd, args] = process.platform === "win32" ? ["rundll32", ["url.dll,FileProtocolHandler", url]] : process.platform === "darwin" ? ["open", [url]] : ["xdg-open", [url]];
  spawn(cmd as string, args as string[], { stdio: "ignore", detached: true }).on("error", () => {}).unref();
}

const ask = (question: string) => new Promise<string>((done) => { const rl = createInterface({ input: process.stdin, output: process.stdout }); rl.question(question, (a) => { rl.close(); done(a.trim()); }); });

async function login(server: string | undefined, print: string | undefined, noOpen: boolean | undefined, next = " Next, in a project folder: counterpart link", invite = "") {
  const old = loadAccount(), address = (server ?? old?.server ?? "http://127.0.0.1:4747").replace(/\/+$/, "");
  const url = new URL(address.includes("://") ? address : `https://${address}`);
  if (url.protocol === "http:" && !/^(127(\.\d{1,3}){3}|localhost|\[::1\])$/.test(url.hostname)) throw new Error("Only a server on this computer may be used without encryption. Use its https address.");
  let cert: string | undefined;
  if (url.protocol === "https:") {
    const seen = await inspect(url.origin);
    if (print ? seen.fingerprint !== print.toLowerCase() : false) throw new Error("This is not the server you were told about. Someone may be intercepting the connection. Nothing was sent.");
    if (!seen.known) {
      if (!print) {
        console.log(`This server uses its own certificate. Compare this with what the person running the server sees:\n\n  ${seen.fingerprint}\n`);
        if (!process.stdin.isTTY || !/^y(es)?$/i.test(await ask("Is it exactly the same? (yes/no) "))) throw new Error("Not connected. Nothing was sent.");
      }
      cert = seen.pem;
    }
  }
  const at = { server: url.origin, ...(cert ? { cert } : {}) }, api = new Api(at);
  const { deviceCode, userCode, url: plain } = await api.post("/device", { name: hostname() }), page = invite ? `${plain}&invite=${invite}` : plain;
  console.log(`Open ${page}\nand check that it shows this code: ${userCode}`);
  if (!noOpen) openBrowser(page);
  for (;;) {
    await new Promise((r) => setTimeout(r, 1500));
    const r = await api.post("/device/finish", { deviceCode });
    if (r.token) { saveAccount({ ...at, token: r.token }); console.log(`Signed in.${next}`); return; }
  }
}

/** Sign-in, folder, agents and commands, one after the other. It can be run again: whatever is done already is skipped. */
async function setup(address: string | undefined, print: string | undefined, noOpen: boolean | undefined): Promise<boolean> {
  let u: URL | undefined; try { u = new URL(address ?? ""); } catch { /* explained below */ }
  const [org, slug] = u?.pathname.split("/").filter(Boolean) ?? [];
  if (!u || !/^https?:$/.test(u.protocol) || !org || !slug) throw new Error("Give the address of your project, as your browser shows it. For example: counterpart setup https://counter-part.org/team/shop");
  const root = process.cwd(), want = `${org}/${slug}`, account = loadAccount();
  const linked = existsSync(join(root, ".counterpart", "local.json")) ? loadLocal(root) : undefined;
  if (linked && (linked.server !== u.origin || `${linked.org}/${linked.slug}` !== want)) throw new Error(`This folder belongs to ${linked.org}/${linked.slug} on ${linked.server}. Use another folder for ${want}.`);
  const signedIn = account?.server === u.origin && await new Api(account).get("/me").then(() => true, (e) => { if (e.status === 401) return false; throw e; });
  if (!signedIn) await login(u.origin, print, noOpen, "");
  const works = linked && await new Api(linked).get("brief").then(() => true, (e) => { if (e.status === 401) return false; throw e; });
  if (works) attach(root, linked.projectName, linked.name); else if (!(await link(want, false))) return false;
  const local = loadLocal(root), config = projectConfig(root);
  // Nothing to run means nothing to read. The question comes as soon as the project gets a command.
  if (!Object.keys(config).length) saveLocal(root, { ...local, trusted: fingerprint(config) });
  else if (local.trusted !== fingerprint(config)) {
    console.log(`\nTo test work before it is shared, these commands of the project will run on your computer:\n${JSON.stringify(config, null, 2)}`);
    if (!process.stdin.isTTY) { console.log("Read them, then run: counterpart trust\nAfter that: counterpart start"); return false; }
    if (!/^y(es)?$/i.test(await ask("Allow them? (yes/no) "))) { console.log("Nothing was allowed. When you have looked at them: counterpart trust, then counterpart start"); return false; }
    saveLocal(root, { ...local, trusted: fingerprint(config) });
  }
  console.log(`\nReady. Start your AI agent in this folder and ask it: "Use counterpart to tell me what is happening in this project."\nAn agent that was already open has to be restarted once.\n`);
  return true;
}
/** From a teammate's link to working agents. The person says yes once, in the browser, to the invitation and to this computer. */
async function joinIn(link: string | undefined, noOpen: boolean | undefined, here: boolean | undefined): Promise<boolean> {
  const i = await invitation(link), account = loadAccount(), signedIn = account?.server === i.server && await new Api(account).get("/me").then(() => true, () => false);
  console.log(`${i.from} invites you to ${i.project ?? i.org}.`);
  if (!signedIn) await login(i.server, undefined, noOpen, "", i.code);
  const api = new Api(loadAccount()!), mine = async () => (await api.get<{ projects: any[]; orgs: any[] }>("/me")), into = (m: { projects: any[]; orgs: any[] }) => (i.project ? m.projects.find((p) => `${p.org}/${p.slug}` === i.place) : m.orgs.find((o) => o.slug === i.place));
  let p = into(await mine());
  if (!p) {
    const page = `${i.server}/invite/${i.code}`; console.log(`Open ${page}\nand accept the invitation.`); if (!noOpen) openBrowser(page);
    for (const end = Date.now() + 600_000; !p; p = into(await mine())) { if (Date.now() > end) throw new Error("The invitation was not accepted. Run the same command again when you are ready."); await new Promise((r) => setTimeout(r, 2000)); }
  }
  if (!i.project) { console.log(`You are in ${i.org} now. Its projects appear at ${i.server}/home as soon as someone adds you to one.`); return false; }
  if (p.mode === "notes") {
    const done = byAddress(`${i.server}/mcp/${i.place}`);
    console.log(`${p.name} keeps notes and decisions, so there is no code to fetch.\n${done.length ? `Connected: ${done.join(", ")}. Start each one again. It asks you to sign in once, in Claude Code with /mcp.` : "No agent could be connected by itself."}\nFor other agents: ${i.server}/${i.place}/mcp`); return false;
  }
  const to = folderFor(p.slug, here ?? false); if (to !== process.cwd()) { process.chdir(to); console.log(`The code goes into ${to}`); }
  return setup(`${i.server}/${i.place}`, undefined, noOpen);
}
/** Every agent on this computer gets the project's tools. */
function attach(root: string, project: string, me: string) {
  const agents = Object.keys(AGENTS).filter((id) => installed(id) || (id === "cursor" && existsSync(join(root, ".cursor"))) || (id === "vscode" && existsSync(join(root, ".vscode"))) || (id === "antigravity" && existsSync(join(root, ".agents")))), done = agents.filter((id) => { try { connect(root, id); return true; } catch (e) { console.log((e as Error).message); return false; } });
  console.log(`Connected to ${project} as ${me}.${done.length ? ` Agents: ${done.map((id) => AGENTS[id]!.name).join(", ")}.` : " No AI agent was found on this computer yet. Install one, then run this again."}`);
}

/** Returns whether the folder is ready to start. */
async function link(want: string | undefined, hints = true): Promise<boolean> {
  const account = loadAccount(), root = process.cwd();
  if (!account) throw new Error("Sign in first: counterpart login <server address>");
  if (existsSync(join(root, ".counterpart", "local.json"))) {
    const old = loadLocal(root);
    try { await new Api(old).get("brief"); throw new Error(`This folder is already connected to ${old.org}/${old.slug}.`); } catch (e) { if ((e as { status?: number }).status !== 401) throw e; }
  }
  const api = new Api(account), { projects } = await api.get<{ projects: any[] }>("/me");
  let p = want ? projects.find((x) => `${x.org}/${x.slug}` === want || x.slug === want || x.id === want) : projects.length === 1 ? projects[0] : undefined;
  if (!p && projects.length && !want && process.stdin.isTTY) {
    projects.forEach((x, i) => console.log(`  ${i + 1}. ${x.org}/${x.slug}`));
    p = projects[Number(await ask("Which project? ")) - 1];
  }
  if (!p) throw new Error(projects.length ? `Say which project:\n${projects.map((x) => `  counterpart link ${x.org}/${x.slug}`).join("\n")}` : `You have no projects yet. Create one at ${account.server}`);
  // Git reads the ignore rules and merges edits, so every connected folder is a Git folder.
  if (spawnSync("git", ["--version"], { windowsHide: true }).status !== 0) throw new Error("Git is needed. Install it from git-scm.com, then try again.");
  if (spawnSync("git", ["rev-parse", "--git-dir"], { cwd: root, windowsHide: true }).status !== 0) spawnSync("git", ["init", "-q"], { cwd: root, windowsHide: true });
  const keys = newKeyPair(), d = await new Api({ ...account, project: p.id }).post("devices", { name: hostname(), publicKey: keys.publicKey });
  const local: Local = { server: account.server, ...(account.cert ? { cert: account.cert } : {}), project: p.id, org: p.org, slug: p.slug, projectName: p.name, token: d.token, device: d.id, user: d.user, name: d.name, ...keys, autoShare: true, quietSeconds: 20, maxBudgetUsd: 3, buildMinutes: 20 };
  const first = p.head === null;
  if (first && !existsSync(join(root, "counterpart.json"))) writeFileSync(join(root, "counterpart.json"), `${JSON.stringify(guessConfig(root), null, 2)}\n`);
  // Whoever starts the project wrote these commands, so they begin as trusted. Everyone else reads them first.
  if (first) local.trusted = fingerprint(projectConfig(root));
  const ws = new Workspace(root, new Api(local));
  if (first && process.stdin.isTTY) {
    // Nobody else has these files yet, so this is the moment to notice one that should stay here.
    const { manifest, big } = ws.scan(), files = Object.keys(manifest), tops = [...new Set(files.map((f) => (f.includes("/") ? `${f.split("/")[0]}/` : f)))];
    console.log(`\nThese ${files.length} files would be shared with everybody in the project:\n  ${tops.slice(0, 25).join("\n  ")}${tops.length > 25 ? `\n  and ${tops.length - 25} more` : ""}${big.length ? `\nToo large, so they stay here: ${big.slice(0, 5).join(", ")}` : ""}\nWhat .gitignore names stays here. Files with real keys in them are stopped as well.`);
    if (!/^y(es)?$/i.test(await ask("Share them, and later changes by itself after the checks pass? (yes/no) "))) { local.autoShare = false; console.log("Nothing is shared by itself in this folder. When you are ready: counterpart share"); }
  }
  saveLocal(root, local); exclude(root, ".counterpart/");
  attach(root, p.name, d.name);
  if (first) { console.log(hints ? "Check the commands in counterpart.json, then run: counterpart start" : "You are the first one here, so your files become version 1. The commands to test and start it are in counterpart.json."); return true; }
  const r = await ws.pull();
  if (r.conflicts.length) { console.log(`These files here differ from the project: ${r.conflicts.slice(0, 10).join(", ")}${r.conflicts.length > 10 ? ` and ${r.conflicts.length - 10} more` : ""}\nNothing was changed. To combine them: counterpart pull --markers\nOr connect an empty folder instead.`); return false; }
  console.log(`Received ${r.changed.length} files (version ${r.to}).${hints ? " Next, read the project's commands: counterpart trust" : ""}`); return true;
}

async function main() {
  const argv = process.argv.slice(2), command = argv.shift() ?? "help";
  if (command === "busy" || command === "idle") {
    // Called by an agent's own hooks. It must never get in the agent's way, so problems stay silent.
    try { let text = ""; if (!process.stdin.isTTY) for await (const d of process.stdin) text += d; let id = "hook"; try { id = JSON.parse(text).session_id ?? id; } catch { /* no details */ } (command === "busy" ? hold.start : hold.end)(findRoot(), id); } catch { /* not a connected folder */ }
    return;
  }
  if (command === "run") {
    const root = findRoot(), local = loadLocal(root);
    if (argv[0] === "--") argv.shift();
    if (!argv.length) throw new Error("Say what to run, e.g. counterpart run -- npm start");
    const { runWithSecrets } = await import("./client/secrets.ts");
    process.exitCode = await runWithSecrets(new Api(local), local, argv, process.cwd());
    return;
  }
  const { values: opt, positionals: args } = parseArgs({ args: argv, allowPositionals: true, options: {
    share: { type: "boolean" }, here: { type: "boolean" }, write: { type: "boolean" }, port: { type: "string" }, lan: { type: "boolean" }, "open-signup": { type: "boolean" }, fingerprint: { type: "string" }, markers: { type: "boolean" }, "no-open": { type: "boolean" }, to: { type: "string" }, csv: { type: "boolean" }, "allow-deletes": { type: "boolean" }, "dry-run": { type: "boolean" }, url: { type: "string" }, header: { type: "string", multiple: true }, writes: { type: "boolean" },
  } });
  if (["help", "--help", "-h"].includes(command)) return console.log(HELP);
  if (["version", "--version"].includes(command)) return console.log(JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).version);
  if (command === "server") { const { serve } = await import("./serve.ts"); return serve(args, { port: Number(opt.port ?? 4747), lan: opt.lan ?? false, openSignup: opt["open-signup"] ?? false }); }
  if (command === "runner") { const { runner } = await import("./runner.ts"); return runner(); }
  if (command === "login") return login(args[0], opt.fingerprint, opt["no-open"]);
  if (command === "logout") { rmSync(dataDir("account.json"), { force: true }); return console.log("Signed out on this computer. Connected folders keep working. To end those too, open Account in the web app."); }
  if (command === "setup" && !(await setup(args[0], opt.fingerprint, opt["no-open"]))) return;
  if (command === "join") { if (!(await joinIn(args[0], opt["no-open"], opt.here))) return; const { startDaemon } = await import("./client/daemon.ts"), d = await startDaemon(process.cwd()); console.log(`Keeping ${process.cwd()} in step with your team.\nPress Ctrl+C to stop. To go on later: counterpart start`); const quit = () => void d.stop().then(() => process.exit(0)); process.on("SIGINT", quit).on("SIGTERM", quit); return d.done.then(() => { process.exitCode = 1; }); }
  if (command === "doctor") { let at: string | undefined; try { at = findRoot(); } catch { /* not a connected folder */ } if (!(await doctor(at))) process.exitCode = 1; return; }
  if (command === "link") return void await link(args[0]);
  if (command === "mcp") { const { startMcp } = await import("./mcp.ts"); return startMcp(args[0] ? resolve(args[0]) : findRoot()); }

  if (command === "promises") { const { promises } = await import("./promises.ts"); if (!(await promises(args, opt))) process.exitCode = 1; return; }

  const root = findRoot(), local = loadLocal(root), api = new Api(local), ws = new Workspace(root, api);
  switch (command) {
    case "setup":
    case "start": {
      const { startDaemon } = await import("./client/daemon.ts"), d = await startDaemon(root);
      console.log(`Watching ${root}\nPress Ctrl+C to stop.`);
      const quit = () => void d.stop().then(() => process.exit(0));
      process.on("SIGINT", quit).on("SIGTERM", quit);
      return d.done.then(() => { process.exitCode = 1; });
    }
    case "open": { const url = `${local.server}/${local.org}/${local.slug}`; if (opt["no-open"]) console.log(url); else openBrowser(url); return; }
    case "chats": {
      const want = args[0];
      if (want === "on" || want === "off") {
        const { chats: _, ...rest } = local; saveLocal(root, want === "off" ? rest : { ...rest, chats: { since: local.chats?.since ?? Date.now(), shared: opt.share ?? false } });
        return console.log(want === "off" ? "Conversations are no longer kept. What was kept stays until you delete it under Chats." : `From now on, conversations with Claude Code, Codex and Gemini in this folder are kept${opt.share ? " and shared with the project" : ". Only you see them until you share one"}.\nKeys, passwords, email addresses and this project's secrets are taken out on this computer first. What tools print is never sent.\nThis works while counterpart start is running.`);
      }
      return console.log(local.chats ? `On, ${local.chats.shared ? "shared with the project" : "only for you"}. Since ${new Date(local.chats.since).toLocaleString()}.\n${local.server}/${local.org}/${local.slug}/chats` : "Off. To keep conversations with agents in this folder: counterpart chats on");
    }
    case "agents": {
      const [action, id = ""] = args;
      if (action === "connect") return console.log(`${AGENTS[id]?.name ?? id} can now use this project (${connect(root, id)}). Restart it to pick this up.`);
      if (action === "use") {
        if (!AGENTS[id]?.build) throw new Error(`Pick one of: ${Object.keys(AGENTS).filter((x) => AGENTS[x]!.build).join(", ")}. For anything else, set agentCommand in .counterpart/local.json (see docs/agents.md).`);
        if (!installed(id)) throw new Error(`${AGENTS[id]!.name} is not installed on this computer.`);
        const { agentCommand: _, ...rest } = local; saveLocal(root, { ...rest, agent: id });
        return console.log(`${AGENTS[id]!.name} now builds what teammates ask you for.`);
      }
      for (const [k, a] of Object.entries(AGENTS)) {
        const has = existsSync(join(root, a.file)) && readFileSync(join(root, a.file), "utf8").includes("counterpart");
        console.log(`${k.padEnd(10)} ${a.name.padEnd(20)} ${(a.bin ? (installed(k) ? "installed" : "not installed") : "editor").padEnd(14)} ${has ? "connected" : "not connected"}${builder(local) === k ? "   builds for teammates" : ""}`);
      }
      if (local.agentCommand) console.log(`custom     ${local.agentCommand}   builds for teammates`);
      return;
    }
    case "standin": {
      const { startStandin } = await import("./client/standin.ts");
      const s = await startStandin(api, Number(opt.port ?? 4800), opt.to);
      const calls = s.waiting().flatMap((r) => r.contract.map((c) => `  ${c.method} ${c.path}  #${r.id} ${r.title}`));
      console.log(`Point your app at http://127.0.0.1:${s.port}\n${calls.length ? `Standing in for:\n${[...new Set(calls)].join("\n")}` : "Nothing is waiting right now. New requests are picked up as they are made."}\nPress Ctrl+C to stop.`);
      process.on("SIGINT", () => void s.stop().then(() => process.exit(0)));
      return;
    }
    case "decisions": return console.log(await decisions(api, root, opt.write ?? false));
    case "vault": {
      const { addVault, saveVault } = await import("./vault.ts"), [action, folder] = args;
      if (action === "save" && folder) return console.log(`Saved ${await saveVault(api, folder)} pages to ${resolve(folder)}. In Obsidian: Open folder as vault.`);
      if (action === "add" && folder) { const only = opt["dry-run"], r = await addVault(api, folder, only), kept = r.kept.length ? `\nLeft alone, because these titles exist already: ${r.kept.join(", ")}` : "", wait = r.decisions.length ? `\n${r.decisions.length} of them ${r.decisions.length === 1 ? "is a decision and waits" : "are decisions and wait"} until a person accepts ${r.decisions.length === 1 ? "it" : "them"}: ${local.server}/${local.org}/${local.slug}/notes` : ""; return console.log(only ? `Would add ${r.added.length} notes${r.added.length ? `:\n${r.added.map((t) => `  ${t}`).join("\n")}` : "."}${wait}${kept}\nNothing was changed.` : `Added ${r.added.length} notes.${wait}${kept}`); }
      throw new Error("Use: counterpart vault save <folder>, or counterpart vault add <folder>");
    }
    case "goal": {
      const [title, ...rest] = args, need = rest.join(" ") || title;
      if (!title) throw new Error('Say what you want to reach: counterpart goal "Take payments" "Customers can pay by card and get a receipt"');
      const g = await api.post("goals", { title, need });
      return console.log(`Goal ${g.id} is set. Allow the planning, then approve the plan: ${local.server}/${local.org}/${local.slug}/goals/${g.id}`);
    }
    case "goals": {
      const all = await api.get("goals"), say: Record<string, string> = { asked: "waits for approval", planning: "is being planned", ready: "has a plan to approve", running: "is being built", done: "is finished", failed: "could not be planned", cancelled: "was cancelled" };
      return console.log(all.length ? all.map((g: any) => [`${g.id}. ${g.title} ${say[g.state]}`, ...g.parts.map((r: any) => `     #${r.id} ${r.title}: ${r.state}`)].join("\n")).join("\n") : "No goals yet.");
    }
    case "report": {
      const i = await api.get("insights"), time = (s: number | null) => (s === null ? "none yet" : s < 90 ? `${s} seconds` : s < 5400 ? `${Math.round(s / 6) / 10} minutes` : `${Math.round(s / 360) / 10} hours`);
      if (opt.csv) {
        const cols = ["id", "title", "from", "to", "state", "waitedForApproval", "approvalToWorking", "askToWorking", "builds", "fixes", "questions", "firstTry"];
        // A leading = + - or @ would run as a formula in a spreadsheet.
        const cell = (v: unknown) => { const t = String(v ?? ""); return `"${(typeof v === "string" && /^[=+\-@\t\r]/.test(t) ? `'${t}` : t).replaceAll('"', '""')}"`; };
        return console.log([cols.join(","), ...i.requests.map((r: any) => cols.map((c) => cell(r[c])).join(","))].join("\n"));
      }
      return console.log(`Requests working            ${i.working} of ${i.asked}\nWorked on the first try     ${i.firstTry} of ${i.working}\nAsk to working (middle)     ${time(i.typicalAskToWorking)}\n  waiting for approval      ${time(i.typicalWaitForApproval)}\n  approval to working       ${time(i.typicalApprovalToWorking)}\nStopped by promises         ${i.stoppedByPromises}\nStopped by other checks     ${i.stoppedByChecks}\nVersions shared             ${i.versions}\n\nFor a spreadsheet: counterpart report --csv > results.csv`);
    }
    case "status": {
      const b = await api.get("brief"), { manifest, big } = ws.scan(), dirty = ws.dirty(manifest), state = ws.state(), why = ws.guard();
      console.log(`${b.project}: you have version ${state.base ?? "none"}, newest is ${b.version ?? "none"}`);
      if (why) console.log(why);
      console.log(dirty.length ? `Not shared yet: ${dirty.slice(0, 20).join(", ")}${dirty.length > 20 ? ` and ${dirty.length - 20} more` : ""}` : "Everything here is shared.");
      if (big.length) console.log(`Larger than 5 MB, so not shared: ${big.join(", ")}`);
      for (const m of b.members as Member[]) console.log(`  ${m.name}${m.id === local.user ? " (you)" : ""}: ${m.doing ?? m.status.split("\n")[0]}`);
      for (const r of b.requests) if (r.state === "pending" && (r.assignee === local.user || (!r.assignee && r.requester !== local.user))) console.log(`Waiting for approval: #${r.id} ${r.title}`);
      for (const r of b.requests) if (r.state === "review" && r.assignee === local.user) console.log(`Waiting for you to read what was built: #${r.id} ${r.title}`);
      for (const r of b.requests) if (r.requester === local.user && r.state === "question") console.log(`Question for you: #${r.id} ${r.title}`);
      return;
    }
    case "share": case "publish": return share(args.join(" ") || "Update");
    case "pull": {
      const r = await ws.pull(opt.markers);
      if (r.conflicts.length && !opt.markers) throw new Error(`Nothing was changed. These files were edited here and by a teammate: ${r.conflicts.join(", ")}\nTo settle them in the files, run: counterpart pull --markers`);
      const side = Object.entries(ws.state().unsettled ?? {}).filter(([, s]) => existsSync(join(root, s)));
      console.log(r.to === r.from ? "Already up to date." : `Now at version ${r.to}. ${r.changed.length + r.merged.length} files updated.${r.conflicts.length ? ` Settle these by hand: ${r.conflicts.join(", ")}` : ""}`);
      for (const [path, s] of side) console.log(`${path} cannot be merged. Your teammate's version is ${s}. Keep the one you want as ${path}, then delete ${s}.`);
      return;
    }
    case "undo": {
      const r = await ws.undo();
      return console.log(r ? `Put back ${r.restored.length} files.${r.kept.length ? ` Kept your later edits in: ${r.kept.join(", ")}.` : ""} Syncing is paused until: counterpart resume\nTo take back something you shared, use: counterpart restore <version>` : "There is nothing to undo here. To bring back an earlier version for everyone: counterpart restore <version>");
    }
    case "restore": {
      const v = Number(args[0]);
      if (!Number.isInteger(v) || v < 1) throw new Error("Say which version, e.g. counterpart restore 12. The web app lists them under Versions.");
      const files = await ws.restore(v);
      if (!files.length) return console.log(`Version ${v} is the same as now.`);
      console.log(`${files.length} files are back as they were in version ${v}. Checking them before sharing.`);
      return share(`Go back to version ${v}`, true);
    }
    case "resume": ws.resume(); return console.log("Syncing again.");
    case "trust": {
      const config = projectConfig(root);
      console.log(`These commands will run on your computer:\n${JSON.stringify(config, null, 2)}`);
      saveLocal(root, { ...local, trusted: fingerprint(config) });
      return console.log("Accepted. You will be asked again if they change.");
    }
    case "secret": {
      const s = await import("./client/secrets.ts"), [action, name = "", to = ""] = args;
      if (action === "set") { const value = await askHidden(`Value for ${name} (hidden): `); if (!value) throw new Error("No value given."); await s.setSecret(api, local, name, value); return console.log(`Saved ${name}. Teammates who had the old value need it granted again.`); }
      if (action === "grant") { const d = await s.grantSecret(api, local, name, to); return console.log(`${to} can now use ${name} on: ${d.map((x) => x.name).join(", ")}. A computer they connect later needs its own grant.`); }
      if (action === "revoke") { await api.post(`secrets/${encodeURIComponent(name)}/revoke`, { user: (await s.findPerson(api, to)).id }); return console.log(`${to} no longer receives ${name}. They may still have the old value, so change it if that matters.`); }
      if (action === "list") {
        const b = await api.get("brief"), who = new Map(b.members.map((m: Member) => [m.id, m.name]));
        for (const x of b.secrets) console.log(`${x.name}  owner ${who.get(x.owner)}  ${x.access.map((a: any) => `${who.get(a.member)}${a.granted ? (a.computersMissing ? ` (${a.computersMissing} computer without it)` : "") : " (asking)"}`).join(", ")}`);
        return;
      }
      throw new Error("Use: counterpart secret set | grant | revoke | list");
    }
  }
  throw new Error(`Unknown command: ${command}\n\n${HELP}`);

  async function share(message: string, allowDeletes = opt["allow-deletes"]) {
    const { checkBeforeSharing } = await import("./client/check.ts"), config = trustedConfig(root, local);
    const r = await ws.publish(message, () => checkBeforeSharing(root, api, config), { allowDeletes });
    if (r.status === "published") return console.log(`Shared as version ${r.snapshot.id}${r.snapshot.checks === "passed" ? ", checks passed" : ". No checks are set up, so nothing was tested"}.`);
    if (r.status === "nothing") return console.log("Nothing new to share.");
    throw new Error(r.status === "conflict" ? `Changed here and by a teammate: ${r.detail}\nRun: counterpart pull --markers` : r.detail);
  }
}

main().catch((e) => { console.error((e as Error).message); process.exit(1); });

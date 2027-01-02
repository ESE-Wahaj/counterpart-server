import { existsSync, mkdirSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { connect, createServer, type Server } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { sha256 } from "../shared/crypto.ts";
import { isDependencyFile } from "../shared/paths.ts";
import type { BuildRequest } from "../shared/types.ts";
import { builderName } from "./agents.ts";
import { Api, ApiError } from "./api.ts";
import { build, checkDelivery, checkPull } from "./builder.ts";
import { planGoal } from "./planner.ts";
import { loadLocal, trustedConfig, Untrusted } from "./config.ts";
import { checkBeforeSharing } from "./check.ts";
import { run, tail } from "./run.ts";
import { Chats } from "./chats.ts";
import { mySecrets, reachNewComputers } from "./secrets.ts";
import { Workspace } from "./workspace.ts";

/** Agents mark when they start and stop working, so sharing waits for a finished piece of work. */
export const hold = {
  dir: (root: string) => join(root, ".counterpart", "working"),
  start(root: string, id: string) { mkdirSync(hold.dir(root), { recursive: true }); writeFileSync(join(hold.dir(root), id.replace(/[^\w-]/g, "").slice(0, 80) || "agent"), ""); },
  end(root: string, id: string) { rmSync(join(hold.dir(root), id.replace(/[^\w-]/g, "").slice(0, 80) || "agent"), { force: true }); },
  /** An agent that crashed must not hold sharing for ever: 15 minutes without an edit ends it. */
  active(root: string, lastEdit: number) {
    if (!existsSync(hold.dir(root))) return false;
    return readdirSync(hold.dir(root)).some((f) => { const at = statSync(join(hold.dir(root), f), { throwIfNoEntry: false })?.mtimeMs ?? 0; if (Date.now() - Math.max(at, lastEdit) < 900_000) return true; rmSync(join(hold.dir(root), f), { force: true }); return false; });
  },
};

/** The system frees this address when the program ends, however it ends, so a crash never blocks the next start. */
async function onlyOne(root: string): Promise<Server> {
  const id = sha256(root.toLowerCase()).slice(0, 24), at = process.platform === "win32" ? `\\\\.\\pipe\\counterpart-${id}` : join(tmpdir(), `counterpart-${id}.sock`);
  const open = () => new Promise<Server>((done, fail) => { const s = createServer((c) => c.destroy()); s.once("error", fail); s.listen(at, () => { s.unref(); done(s); }); });
  try { return await open(); } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== "EADDRINUSE") throw e;
    const answers = await new Promise<boolean>((done) => { const c = connect(at, () => { c.destroy(); done(true); }); c.on("error", () => done(false)); });
    if (answers || process.platform === "win32") throw new Error("Counterpart is already running for this folder.");
    rmSync(at, { force: true });
    return open();
  }
}

/** Runs on each developer's computer: keeps the folder current, shares working code, handles requests. */
export async function startDaemon(root: string, log: (s: string) => void = (s) => console.log(`${new Date().toLocaleTimeString()}  ${s}`), pollMs = 3000) {
  let local = loadLocal(root);
  const api = new Api(local), ws = new Workspace(root, api), lock = await onlyOne(ws.root);
  try { await api.get("brief"); } catch (e) { lock.close(); throw e; }
  rmSync(hold.dir(root), { recursive: true, force: true });

  const stop = new AbortController();
  let status = "in sync", said = "", heldSignature = "", signature = "", quietSince = Date.now(), wantPull = true, lastBeat = 0, sentBeat = "", checkRequests = true, lastLook = 0, install = false;
  const chats = new Chats(ws.root, api, async () => Object.values(await mySecrets(api, local))); let collecting = false, lastCollect = 0;
  const collect = () => {
    if (!local.chats || local.runner || collecting || Date.now() - lastCollect < 6000) return;
    collecting = true;
    chats.collect(local.chats.since, local.chats.shared).catch((e) => { if (!(e instanceof ApiError && e.status === 0)) report(`Conversations are not kept: ${(e as Error).message}`); }).finally(() => { collecting = false; lastCollect = Date.now(); });
  };
  // A teammate's new computer gets the secrets its owner may have on all of them.
  let reached = 0;
  const reach = () => { if (local.runner || Date.now() - reached < 60_000) return; reached = Date.now(); reachNewComputers(api, local).then((n) => { if (n) log(`Shared your secrets with ${n} new ${n === 1 ? "computer" : "computers"} of your teammates`); }, () => {}); };
  const working = new Map<number | string, Promise<void>>();
  const skipped = new Map<number, string>();
  const report = (s: string) => { status = s; const first = s.split("\n")[0]!; if (first !== said) { said = first; log(first); } };

  async function sync() {
    const why = ws.guard();
    if (why) { report(why); return ws.dirty(ws.scan(true).manifest); }
    if (/^(Paused|Waiting|You switched)/.test(status)) { report("In sync again"); wantPull = true; }
    if (wantPull) {
      const r = await ws.pull();
      wantPull = false;
      if (r.conflicts.length) report(`Needs you: ${r.conflicts.join(", ")} changed here and by a teammate. Run: counterpart pull --markers`);
      else if (r.to !== r.from) {
        heldSignature = "";
        const files = [...r.changed, ...r.merged];
        if (files.some(isDependencyFile)) install = true;
        report(`Updated to version ${r.to} (${files.length} ${files.length === 1 ? "file" : "files"}${r.merged.length ? `, ${r.merged.length} merged with your edits` : ""})`);
      }
    }
    if (install) {
      let config;
      try { config = trustedConfig(root, local); } catch (e) { if (!(e instanceof Untrusted)) throw e; }
      if (config) {
        install = false;
        if (config.setup) { report("Installing the packages a teammate added"); const r = await run(config.setup, root, { signal: stop.signal }); report(r.ok ? "Packages installed" : `Needs you: ${config.setup} failed.\n${tail(r.output)}`); }
      }
    }
    const { manifest, big, ignored } = ws.scan(true), base = ws.state().manifest, dirty = ws.dirty(manifest, base);
    const now = sha256(JSON.stringify([manifest, big]));
    if (now !== signature) {
      signature = now; quietSince = Date.now(); if (local.chats) chats.changed(dirty);
      const fresh = big.filter((p) => !base[p]);
      if (fresh.length) log(`Not shared, larger than 5 MB: ${fresh.slice(0, 5).join(", ")}`);
      if (ignored.length) log(`No longer shared because .gitignore covers them: ${ignored.slice(0, 5).join(", ")}. Teammates keep their copies.`);
    }
    const agent = hold.active(root, quietSince);
    if ((dirty.length || big.some((p) => base[p])) && local.autoShare && now !== heldSignature) {
      if (agent) { report("Your agent is working. Sharing waits until it finishes."); return dirty; }
      if (Date.now() - quietSince < local.quietSeconds * 1000) return dirty;
      report(`Checking ${dirty.length} changed file${dirty.length === 1 ? "" : "s"} before sharing`);
      let result;
      try {
        const config = trustedConfig(root, local);
        result = await ws.publish(`Update ${dirty.slice(0, 3).join(", ")}${dirty.length > 3 ? ` and ${dirty.length - 3} more` : ""}`, () => checkBeforeSharing(root, api, config), { auto: true });
      } catch (e) { if (!(e instanceof Untrusted)) throw e; report(`Needs you: ${e.message}`); return dirty; }
      if (result.status === "published" && result.notice) log(`Look at this: ${result.notice}`);
      if (result.status === "published") report(`Shared version ${result.snapshot.id}${result.snapshot.checks === "none" ? " (no checks are set up)" : ", checks passed"}`);
      else if (result.status === "nothing") report("In sync");
      else if (result.status === "busy") report(result.detail);
      else {
        heldSignature = now;
        if (result.status === "checks-failed") report(`Not shared yet. ${/^✗ (This breaks .*)$/m.exec(result.detail)?.[1] ?? "Checks are failing."}\n${result.detail}`);
        else report(result.status === "conflict" ? `Needs you: ${result.detail} changed here and by a teammate. Run: counterpart pull --markers` : `Not shared: ${result.detail}`);
      }
    } else if (status.startsWith("Your agent")) report("In sync");
    return dirty;
  }

  async function requests() {
    const room = local.runner ? local.parallel ?? 2 : 1;
    if (working.size >= room) return;
    checkRequests = false;
    const all = (await api.get<BuildRequest[]>("requests")).reverse(), once = (key: number, value: string, text: string) => { if (skipped.get(key) !== value) { skipped.set(key, value); log(text); } };
    for (const r of all) {
      if (r.state === "question" && r.requester === local.user) once(-r.id, String(r.updatedAt), `Needs you: there is a question about #${r.id} (${r.title}). Answer it in the web app or through your AI.`);
      if (r.state === "pending" && (r.assignee === local.user || (!r.assignee && r.requester !== local.user))) once(-r.id, String(r.updatedAt), `Needs you: #${r.id} (${r.title}) ${/\nAnswer: /.test(r.need) ? `got an answer to its AI's question, and waits for approval again: ${r.need.split("\nAnswer: ").at(-1)!.slice(0, 160)}` : "waits for approval"}. Run: counterpart open`);
    }
    const ready = all.filter((r) => !working.has(r.id) && skipped.get(r.id) !== `${r.updatedAt}:${local.trusted}` && ((r.state === "approved" && !r.byHand && r.assignee === local.user) || (r.state === "delivered" && r.requester === local.user)));
    /** Work that runs beside this loop, so the folder stays in sync meanwhile. */
    const begin = (key: number | string, work: Promise<void>, failed: (e: unknown) => void) => { working.set(key, work.catch(failed).finally(() => { working.delete(key); checkRequests = true; })); };
    for (const next of ready.slice(0, room - working.size)) {
      log(next.state === "approved" ? `#${next.id} building: ${next.title}` : `#${next.id} was built. Checking it on this computer`);
      begin(next.id, (next.state === "approved" ? build : checkDelivery)(root, api, local, next, log), (e) => {
        // Another of this person's computers may have taken it, and a lost connection is worth another try.
        if (e instanceof ApiError && (e.status === 0 || e.status === 409)) return;
        skipped.set(next.id, `${next.updatedAt}:${local.trusted}`); report(`Needs you for request #${next.id}: ${(e as Error).message}`);
      });
    }
    if (!local.runner || working.size >= room) return;
    try { trustedConfig(root, local); } catch { return; } // a person has to allow the commands first
    if (!working.has("goal")) {
      const goal = await api.post("goals/next");
      if (goal) { log(`Goal ${goal.id}: planning ${goal.title}`); begin("goal", planGoal(root, api, local, goal, log), (e) => report(`Trouble with goal ${goal.id}: ${(e as Error).message}`)); }
    }
    if (working.has("pull") || working.size >= room) return;
    const pull = await api.post("checks/next");
    if (!pull) return;
    log(`Testing pull request #${pull.number}: ${pull.title}`);
    begin("pull", checkPull(root, api, local, pull, log), (e) => report(`Trouble with pull request #${pull.number}: ${(e as Error).message}`));
  }

  api.watch((what) => { if (what === "code" || what === "hello") wantPull = true; if (what === "requests" || what === "goals" || what === "hello") checkRequests = true; }, stop.signal);

  const loop = (async () => {
    while (!stop.signal.aborted) {
      try {
        const next = loadLocal(root);
        if (next.trusted !== local.trusted) { checkRequests = true; heldSignature = ""; }
        local = next;
        const editing = await sync(); collect();
        if (status.startsWith("Trouble")) report("In sync again");
        if (Date.now() - lastLook > 30_000) { lastLook = Date.now(); checkRequests = wantPull = true; } // in case an announcement was missed
        if (checkRequests) await requests();
        const beat = JSON.stringify([status, editing]);
        reach();
        if (beat !== sentBeat || Date.now() - lastBeat > 30_000) { await api.post("presence", { status, editing, agent: builderName(local) }); sentBeat = beat; lastBeat = Date.now(); }
      } catch (e) {
        if (e instanceof ApiError && e.status === 401) { log("This computer was disconnected from the project. To connect it again: counterpart link"); stop.abort(); break; }
        if (!stop.signal.aborted) report(`Trouble: ${(e as Error).message}`);
        wantPull = true;
      }
      await new Promise((r) => setTimeout(r, pollMs));
    }
    lock.close();
  })();
  return { done: loop, stop: async () => { stop.abort(); await loop; await Promise.all(working.values()); } };
}

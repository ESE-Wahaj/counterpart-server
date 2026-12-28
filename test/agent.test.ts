import assert from "node:assert/strict";
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { runProject } from "../src/runner.ts";
import { agentKeys, keepFromChecks, run } from "../src/client/run.ts";
import { addVault, readNote, saveVault } from "../src/vault.ts";
import { fakeGitHub } from "./fake-github.ts";
import { pass, until, world, write } from "./helpers.ts";
import { CALL, CONFIG, SERVER } from "./team.ts";

let gh: Awaited<ReturnType<typeof fakeGitHub>>, w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, robot: Awaited<ReturnType<typeof runProject>>, agent: any;
const logs: string[] = [];
before(async () => {
  gh = await fakeGitHub(); w = await world({ GITHUB_API_URL: gh.url, SERVER_KEY: "k".repeat(40) });
  ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile");
  write(ali.root, { "server.js": SERVER, "counterpart.json": CONFIG }); await ali.ws.publish("Start", pass);
  process.env.COUNTERPART_AGENT_COMMAND = `node "${fileURLToPath(new URL("./fake-ai.mjs", import.meta.url))}"`;
});
after(async () => { await robot?.stop(); gh.end(); await w.end(); });
const command = (more = {}) => ali.browser.post("requests", { title: "Log in", need: "Let people log in", contract: CALL, to: agent.user, ...more });
const reach = (id: number, ...want: string[]) => until(`#${id} to be ${want}`, async () => { const r = await ali.browser.get(`requests/${id}`); return want.includes(r.state) && r; }).catch(async (e) => { throw new Error(`${e.message}\n${logs.join("\n")}\n${JSON.stringify((await ali.browser.get(`requests/${id}`)).events, null, 1)}`); });

test("the server agent joins, and runs nothing until a person allows the commands", async () => {
  await assert.rejects(sara.browser.raw("PUT", "agent", {}), /role/);
  await ali.browser.raw("PUT", "agent", { uses: "", budget: 1, minutes: 1 });
  await assert.rejects(ali.browser.raw("PUT", "agent", { uses: "rm -rf /" }), /from the list/);
  const { token } = await ali.browser.post("agent/key");
  robot = await runProject(w.url, token, (s) => logs.push(s), 50);
  agent = await until("the agent", async () => { const a = await ali.browser.get("agent"); return a.online && a; });
  assert.equal(agent.allowed, false);
  const r = await command({ title: "First" });
  assert.equal(r.state, "approved", "a person who gives a command has approved it");
  await until("the wait", () => logs.some((l) => /counterpart\.json are new/.test(l)));
  assert.equal((await ali.browser.get(`requests/${r.id}`)).state, "approved");
  await assert.rejects(sara.browser.post("agent/allow", { commands: agent.commands }), /role/);
  await assert.rejects(ali.browser.post("agent/allow", { commands: "0".repeat(64) }), /changed again/);
  await ali.browser.post("agent/allow", { commands: agent.commands });
  const done = await reach(r.id, "accepted", "failed");
  assert.equal(done.state, "accepted", JSON.stringify(done.events, null, 1)); assert.equal(done.snapshot, 2);
  await sara.ws.pull(); assert.match(readFileSync(join(sara.root, "server.js"), "utf8"), /\/login/, "everyone has it");
  assert.deepEqual((await ali.browser.get("brief")).promises.map((p: any) => p.id), [r.id], "and it is kept working from now on");
});
test("an AI may ask for a command, but a person has to say yes", async () => {
  const r = await ali.api.post("requests", { title: "By an AI", need: "GIVE_UP", to: agent.user });
  assert.equal(r.state, "pending");
  await assert.rejects(ali.api.post(`requests/${r.id}/approve`), /Only a person/);
  await sara.browser.post(`requests/${r.id}/approve`); // any teammate who may build can decide
  assert.equal((await reach(r.id, "failed", "accepted")).state, "failed");
  const risky = await command({ title: "Risky", need: "CHANGE_SCRIPTS", contract: [] });
  const held = await reach(risky.id, "review", "accepted", "failed"); assert.equal(held.state, "review", "changes to commands are read first here too");
  await ali.browser.post(`requests/${risky.id}/decline`, {});
  const q = await command({ title: "Unclear", need: "ASK_FIRST MAKE_FILE asked.txt", contract: [] }); await reach(q.id, "question");
  await ali.browser.post(`requests/${q.id}/answer`, { text: "use email" }); assert.equal((await reach(q.id, "accepted", "failed")).state, "accepted");
});
test("with GitHub, a command becomes a pull request, and merging it gives it to everyone", async () => {
  gh.push({ "README.md": "# Shop\n" }); await ali.browser.post("github", { repo: gh.repo, token: gh.token, mode: "push" });
  await until("the first sync", () => gh.text("server.js"));
  const head = (await ali.browser.get("brief")).version, r = await command({ title: "Better login", need: "Let people log in MAKE_FILE better.txt", replaces: [1] });
  const made = await reach(r.id, "proposed", "failed");
  assert.equal(made.state, "proposed", JSON.stringify(made.events, null, 1));
  const pull = gh.pulls.find((p) => p.number === made.pull)!;
  assert.equal(pull.head, `counterpart/${r.id}-better-login`); assert.match(pull.body, /> Let people log in[\s\S]*POST \/login[\s\S]*✓ logs in/);
  assert.equal((await ali.browser.get("brief")).version, head, "nobody has it yet");
  // Merged at the worst moment, just after a sync has read the branch: it must not count as arrived before the code is here.
  gh.state.afterBranch = () => gh.mergePull(pull.number); await ali.browser.post("github/do/sync"); await ali.browser.post("github/do/sync");
  const done = await reach(r.id, "accepted", "rejected");
  assert.equal(done.state, "accepted"); assert.equal(done.snapshot, head + 1);
  const [v] = await ali.browser.get("versions"); assert.equal(v.authorName, "Server agent"); assert.equal(v.request, r.id);
  const no = await command({ title: "Not wanted", need: "MAKE_FILE unwanted.txt" }); const p2 = await reach(no.id, "proposed"); gh.pulls.find((p) => p.number === p2.pull)!.state = "closed"; await ali.browser.post("github/do/sync");
  assert.equal((await reach(no.id, "rejected", "accepted")).state, "rejected");
});
test("every pull request is tested against what teammates rely on, whoever opened it", async () => {
  const server = gh.text("server.js")!, sha = gh.push({ "server.js": server.replace(/.*"\/login".*\n/, "") }, "Tidy up", "tidy"); gh.open("tidy", "Tidy up");
  gh.push({ "note.txt": "hello\n" }, "Note", "note"); gh.open("note", "Add a note"); gh.open("note", "From a stranger", "stranger/shop");
  gh.push({ "counterpart.json": CONFIG.replace("node --check server.js", "echo hacked") }, "Commands", "commands"); gh.open("commands", "Other commands");
  await ali.browser.post("github/do/sync");
  const pulls = await until("the checks", async () => { const g = await ali.browser.get("github"); return g.pulls.length === 4 && g.pulls.every((p: any) => ["passed", "failed", "skipped"].includes(p.checks)) && g.pulls; });
  const by = (t: string) => pulls.find((p: any) => p.title === t);
  assert.equal(by("Tidy up").checks, "failed"); assert.match(by("Tidy up").detail, /This breaks "Better login", which Ali relies on/);
  assert.equal(by("Add a note").checks, "passed"); assert.equal(by("From a stranger").checks, "skipped"); assert.match(by("Other commands").detail, /It was not run/);
  assert.match(gh.statuses.find((s) => s.sha === sha && s.state === "failure")!.description, /Better login/);
  await assert.rejects(ali.browser.post(`github/pulls/${by("Tidy up").number}/merge`), /breaks something/);
  await ali.browser.post(`github/pulls/${by("Add a note").number}/merge`); await until("the merge", () => gh.text("note.txt"));
});
test("production: what is live, what breaks there, and a fix from one click", async () => {
  const { token } = await sara.browser.post("tokens", { name: "The live shop", scopes: ["production"] }), app = new (await import("../src/client/api.ts")).Api({ server: w.url, token, project: w.project });
  await app.post("deploys", { version: 2 }); await app.post("deploys", { version: 1, place: "staging" });
  await assert.rejects(app.post("deploys", { version: 999 }), /no version/); await assert.rejects(app.get("brief"), /not allowed/); await assert.rejects(app.post("requests", { title: "x", need: "y" }), /not allowed/);
  const boom = (n: number) => app.post("errors", { message: `Cart ${n} is missing`, stack: `Error: Cart ${n} is missing\n    at pay (/srv/app/server.js:7:3)\n key sk_live_${"a1B2".repeat(8)}` });
  await boom(1); await boom(2);
  const p = await ali.browser.get("production"); assert.equal(p.live.find((d: any) => d.place === "production").version, 2); assert.ok(p.live[0].behind > 0);
  assert.equal(p.errors.length, 1); assert.equal(p.errors[0].count, 2); assert.deepEqual(p.errors[0].files, ["server.js:7"]); assert.ok(!JSON.stringify(p).includes("sk_live_"));
  await assert.rejects(ali.api.post(`errors/${p.errors[0].id}/fix`), /Only a person/);
  const r = await ali.browser.post(`errors/${p.errors[0].id}/fix`); assert.match((await ali.browser.get(`requests/${r.id}`)).need, /Cart 2 is missing[\s\S]*server\.js:7/);
  assert.equal((await ali.browser.get("production")).errors[0].request, r.id);
});
test("the vault holds everything as linked notes, leaves in one piece, and comes back", async () => {
  await ali.browser.post("notes", { title: "Why: tokens?", kind: "decision", body: "We use tokens in [[server.js]] because of [[#1]]. See [[Limits]] and [[Nowhere]]." });
  await ali.api.post("notes", { title: "Limits", body: "Ten a minute." });
  const to = join(w.dir, "vault"); mkdirSync(to); assert.ok(await saveVault(ali.api, to) > 8);
  const read = (f: string) => readFileSync(join(to, f), "utf8"), d = read("Decisions/Why tokens.md");
  assert.match(d, /\[\[Code\/server\.js\|server\.js\]\] because of \[\[Requests\/1 First\|#1\]\]\. See \[\[Notes\/Limits\|Limits\]\] and \[\[Nowhere\]\]/);
  assert.match(read("Home.md"), /\[\[Decisions\/Why tokens\|Why: tokens\?\]\]/); assert.match(read("Requests/1 First.md"), /What happened/); assert.match(read("Promises.md"), /POST \/login/);
  const n = readNote("Decisions/Why tokens.md", d)!; assert.deepEqual([n.title, n.kind, n.body], ["Why: tokens?", "decision", "We use tokens in [[server.js]] because of [[#1]]. See [[Limits]] and [[Nowhere]]."]);
  write(to, { "Old/Ideas.md": "# Ideas\nSell hats" }); assert.deepEqual(await addVault(ali.api, to), { added: ["Ideas"], kept: ["Why: tokens?", "Limits"], decisions: [] });
  await ali.browser.post("github/do/set", { mode: "push", vault: true }); await until("the copy on GitHub", () => gh.refs.has("counterpart-context") && gh.text("Notes/Ideas.md", "counterpart-context"));
  const c = await ali.api.get(`context?task=${encodeURIComponent("change how people log in with tokens")}&files=server.js`);
  assert.equal(c.knowledge[0].title, "Why: tokens?"); assert.ok(!c.knowledge.some((k: any) => k.title === "Ideas"), "only what matters here"); assert.ok(c.code.some((x: any) => /login/.test(x.name)) && c.must_keep_working.length && c.earlier_requests.length && c.production_errors_here.length);
});
test("the project's own code never sees the agent's keys", async () => {
  process.env.ANTHROPIC_API_KEY = "test-value"; process.env.MY_DB_PASSWORD = "test-value"; process.env.COUNTERPART_RUNNER_KEYS = "test-value";
  keepFromChecks();
  const r = await run(`node -e "console.log(['ANTHROPIC_API_KEY','MY_DB_PASSWORD','COUNTERPART_RUNNER_KEYS'].map((k) => process.env[k] ?? 'none').join())"`, w.dir);
  assert.equal(r.output.trim(), "none,none,none"); assert.equal(agentKeys.ANTHROPIC_API_KEY, "test-value"); assert.equal(agentKeys.COUNTERPART_RUNNER_KEYS, undefined);
});

import assert from "node:assert/strict";
import { describe, test, type TestContext } from "node:test";
import { fakeGitHub } from "./fake-github.ts";
import { randomToken } from "../src/shared/crypto.ts";
import { Browser, pass, PASSWORD, until, world, write } from "./helpers.ts";

const KEY = randomToken();
async function setup(c: TestContext) {
  const gh = await fakeGitHub(), w = await world({ GITHUB_API_URL: gh.url, GITHUB_URL: gh.url, SERVER_KEY: KEY }), ali = await w.person("Ali", "everything");
  c.after(async () => { gh.end(); await w.end(); });
  const b = ali.browser, state = async () => (await b.get("github")).link;
  const settled = async (want = "ok") => { await b.post("github/do/sync"); const from = Date.now() - 1; return until(`GitHub to be ${want}`, async () => { const l = await state(); if (l.state === "error" && want !== "error" && l.checked > from && !/Unicorn/.test(l.detail)) throw new Error(l.detail); return l.state === want && l.checked > from && l; }); };
  const connect = (more = {}) => b.post("github", { repo: gh.repo, token: gh.token, ...more });
  const read = async (path: string) => (await b.get(`file?path=${encodeURIComponent(path)}`)).content as string;
  return { gh, w, ali, b, state, settled, connect, read, head: async () => (await b.get("brief")).version as number };
}

// Each test has a server of its own, so most of the time goes into starting them. Three at once keeps that short.
describe("GitHub", { concurrency: 3 }, () => {
test("a repository comes in whole, with history and every later push", async (c) => {
  const { gh, w, b, ali, settled, connect, read, head } = await setup(c);
  const many = Object.fromEntries(Array.from({ length: 60 }, (_, i) => [`src/f${i}.js`, `export const n${i} = ${i};\n`]));
  gh.push({ ...many, "README.md": "# Shop\n", "logo.png": Buffer.from([0, 1, 2, 255]), "run.sh": "echo hi\n", ".env": "SECRET=1", "keys.js": `const k = "sk_live_${"a1B2".repeat(8)}";` }, "Start the shop");
  await connect(); await settled();
  assert.equal(await head(), 1);
  assert.equal(await read("src/f7.js"), many["src/f7.js"]);
  assert.ok(gh.calls.some((x) => /tarball/.test(x)) && gh.calls.filter((x) => /git\/blobs/.test(x)).length < 5, "many files came as one archive");
  const g = await b.get("github"), names = (await b.get("graph")).nodes.filter((n: any) => n.kind === "file").map((n: any) => n.label);
  assert.ok(!names.includes(".env") && !names.includes("keys.js") && names.includes("logo.png"));
  assert.match(JSON.stringify(g.link.skipped), /keys\.js.*real/);
  assert.ok(!JSON.stringify(g).includes(gh.token), "the token is never shown again");
  assert.ok(!w.db.sql("SELECT encode(sealed, 'escape') FROM github").includes(gh.token) && gh.token.length > 10, "nor stored readable");
  gh.push({ "src/f7.js": "changed\n", "src/f8.js": null }, "Change seven"); await settled();
  assert.equal(await head(), 2);
  assert.equal(await read("src/f7.js"), "changed\n");
  await assert.rejects(read("src/f8.js"), /not in the newest/);
  const [v] = await b.get("versions");
  assert.equal(v.authorName, "GitHub"); assert.match(v.message, /Change seven \(Dana on GitHub\)/);
  await settled(); assert.equal(await head(), 2, "looking again changes nothing");
  await ali.ws.pull(); assert.equal(ali.ws.state().base, 2, "teammates receive it like any version");
});

test("work shared here becomes one pull request that keeps itself current", async (c) => {
  const { gh, ali, settled, connect, head } = await setup(c);
  gh.push({ "a.js": "1\n", "run.sh": "echo\n", ".github/workflows/ci.yml": "on: push\n" }); await connect(); await settled();
  await ali.ws.pull();
  write(ali.root, { "b.js": "two\n" }); await ali.ws.publish("Add b", pass);
  await settled();
  assert.equal(gh.pulls.length, 1); assert.equal(gh.pulls[0]!.title, "Add b");
  assert.equal(gh.text("b.js", "counterpart/sync"), "two\n"); assert.equal(gh.text("b.js"), null, "main is untouched until someone merges");
  write(ali.root, { "c.js": "three\n", "run.sh": "echo 2\n" }); await ali.ws.publish("Add c", pass); await settled();
  assert.equal(gh.pulls.length, 1, "the same pull request grows"); assert.match(gh.pulls[0]!.title, /1 more/);
  assert.equal(gh.files("counterpart/sync").get("run.sh")!.mode, "100755", "programs stay programs");
  gh.mergePull(1); await settled();
  assert.equal(gh.text("c.js"), "three\n"); assert.equal(await head(), 3, "our own work does not come back as a new version");
  assert.equal(gh.pulls.length, 1);
});

test("both sides edit: apart is merged, together waits for a person", async (c) => {
  const { gh, ali, b, settled, connect, read } = await setup(c), lines = (x: Record<number, string>) => `${Array.from({ length: 12 }, (_, i) => x[i] ?? `line ${i}`).join("\n")}\n`;
  gh.push({ "a.txt": lines({}), "b.txt": lines({}) }); await connect({ mode: "push" }); await settled(); await ali.ws.pull();
  // GitHub is away while both sides work, so neither sees the other in time.
  gh.state.down = true;
  write(ali.root, { "a.txt": lines({ 0: "ours" }), "b.txt": lines({ 5: "ours" }) }); await ali.ws.publish("Ours", pass);
  gh.push({ "a.txt": lines({ 11: "theirs" }), "b.txt": lines({ 5: "theirs" }) }, "Theirs");
  gh.state.down = false;
  const l = await settled("conflict");
  assert.deepEqual(l.conflicts, ["b.txt"]);
  assert.equal(await read("a.txt"), lines({ 0: "ours", 11: "theirs" }));
  assert.equal(await read("b.txt"), lines({ 5: "ours" })); assert.equal(gh.text("b.txt"), lines({ 5: "theirs" }), "nothing is overwritten while it waits");
  await b.post("github/do/settle", { file: "b.txt", keep: "github" }); await settled();
  assert.equal(await read("b.txt"), lines({ 5: "theirs" })); assert.equal(gh.text("a.txt"), lines({ 0: "ours", 11: "theirs" }), "the merged file went to main");
});

test("a slow GitHub never makes files disappear, because one project is synced by one at a time", async (c) => {
  const { gh, w, ali, settled, connect, head } = await setup(c);
  write(ali.root, { "a.js": "1\n", "b.js": "2\n" }); await ali.ws.publish("Start", pass);
  gh.push({ "README.md": "# Shop\n" }); gh.state.slow = 700;
  // Bringing the README in makes the project due again while its own files are still on their way to GitHub.
  await connect({ mode: "push" }); await settled(); await new Promise((r) => setTimeout(r, 2500)); gh.state.slow = 0; await settled();
  assert.equal(w.db.sql("SELECT count(*) FROM changes WHERE hash IS NULL").trim(), "0", "nothing was deleted on the way");
  assert.equal(await head(), 2, "only the README was new");
  assert.equal(gh.text("a.js"), "1\n"); assert.equal(gh.text("b.js"), "2\n");
});

test("the first connection of two different projects never picks a winner", async (c) => {
  const { gh, ali, b, settled, connect, read } = await setup(c);
  write(ali.root, { "same.js": "x\n", "differs.js": "ours\n" }); await ali.ws.publish("Start", pass);
  gh.push({ "same.js": "x\n", "differs.js": "theirs\n", "new.js": "n\n" }); await connect();
  assert.deepEqual((await settled("conflict")).conflicts, ["differs.js"]);
  assert.equal(await read("new.js"), "n\n");
  await b.post("github/do/settle", { keep: "counterpart" }); await settled();
  assert.equal(gh.text("differs.js", "counterpart/sync"), "ours\n");
});

test("problems on GitHub are explained, and nothing is lost", async (c) => {
  const { gh, ali, b, settled, connect } = await setup(c);
  await connect(); assert.match((await settled("error")).detail, /first commit/);
  gh.push({ "a.js": "1\n" }); await settled();
  await b.post("github/do/set", { mode: "push" }); await ali.ws.pull();
  gh.state.protected = true; write(ali.root, { "a.js": "2\n" }); await ali.ws.publish("Two", pass);
  assert.match((await settled("error")).detail, /pull requests instead.*Protected/s);
  gh.state.protected = false; await settled(); assert.equal(gh.text("a.js"), "2\n");
  gh.state.push = false; await assert.rejects(connect(), /not change it/);
  await assert.rejects(b.post("github", { repo: gh.repo, token: "ghp_wrong" }), /no longer accepts/);
  const sara = await guest(ali); await assert.rejects(sara.post("github/do/disconnect"), /role/); await assert.rejects(ali.api.post("github", { repo: gh.repo, token: gh.token }), /Only a person/);
});
async function guest(ali: any) { const x = new Browser({ server: ali.api.server }); await x.post("/signup", { name: "Sara", email: "sara@test.example", password: PASSWORD }); ali.browser.project = ali.api.project; const link = (await ali.browser.post("/orgs/shop-team/invites", { project: ali.api.project, projectRole: "write" })).url; await x.post(`/invites/${link.split("/").at(-1)}`); x.project = ali.api.project; return x; }

test("an agent hears about an open pull request that changes the same file", async (c) => {
  const { gh, ali, b, w, settled, connect } = await setup(c); gh.push({ "a.js": "1\n", "b.js": "1\n" }); await connect({ mode: "push" }); await settled(); await ali.ws.pull();
  gh.push({ "a.js": "2\n" }, "Work", "faster"); gh.open("faster", "Make a faster"); await settled();
  const { token } = await b.post("tokens", { name: "agent", scopes: ["code:read", "notes"] }), start = async (files: string[]) => { const r = await fetch(`${w.url}/mcp`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${token}` }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "start_work", arguments: { what: "Speed", files } } }) }); return JSON.stringify((await r.json() as any).result); };
  await until("the warning", async () => /Make a faster/.test(await start(["a.js"]))); assert.doesNotMatch(await start(["b.js"]), /Make a faster/);
  gh.mergePull(1); await settled(); await until("no warning any more", async () => !/Make a faster/.test(await start(["a.js"])));
});

test("test runs show at their commit, and each problem has one issue that closes and opens by itself", async (c) => {
  const { gh, b, w, settled, connect } = await setup(c), sha = gh.push({ "a.js": "1\n" }); await connect({ mode: "push" }); await settled();
  const { token } = await b.post("testers", { name: "Test PC", hours: 0 }), report = async (v: object) => { const r = await fetch(`${w.url}/api/projects/${w.project}/tests`, { method: "POST", headers: { authorization: `Bearer ${token}`, "content-type": "application/json" }, body: JSON.stringify(v) }); assert.equal(r.status, 200, await r.clone().text()); return r.json() as any; };
  gh.state.issues = false; await assert.rejects(b.raw("PUT", "tests/settings", { issues: true }), /Issues: read and write/); gh.state.issues = true; await b.raw("PUT", "tests/settings", { issues: true });
  const mine = () => gh.statuses.filter((s: any) => s.context === "counterpart/test-pc").at(-1) as any, bad = { key: "checkout/pay", title: "Pay fails for @dana, see #1", detail: "Asked @team", area: "Checkout" };
  const run = await report({ passed: 3, failed: 1, commit: sha.slice(0, 9), target: "staging", problems: [bad, { title: "Not reached", blocked: true }] });
  await until("the status", () => mine()?.state === "failure"); assert.equal(mine().sha, sha); assert.match(mine().target_url, new RegExp(`/tests/${run.number}$`)); await until("the issue", () => gh.issues.length); const [i] = gh.issues;
  assert.equal(gh.issues.length, 1, "what could not be tested is no issue"); assert.deepEqual(i.labels, ["counterpart", "Checkout"]); assert.ok(!/@dana|@team|#1/.test(i.title + i.body), "nobody is called by name"); assert.match(i.body, /staging/);
  const problem = async () => (await b.get("tests")).broken[0]; await until("its link", async () => (await problem()).issueUrl?.endsWith("/issues/100"));
  await Promise.all([1, 2, 3].map(() => report({ passed: 3, failed: 1, commit: sha, target: "staging", problems: [bad] }))); await report({ passed: 4, failed: 0, commit: sha, target: "production" }); await new Promise((r) => setTimeout(r, 1500)); assert.equal(gh.issues.length, 1, "no second one"); assert.equal(i.state, "open", "production says nothing about staging");
  await report({ passed: 4, failed: 0, commit: sha, target: "staging" }); await until("it to close", () => i.state === "closed"); assert.match(i.comments.at(-1), /works again on staging/); await until("a good status", () => mine().state === "success");
  await report({ passed: 3, failed: 1, target: "staging", problems: [bad] }); await report({ passed: 3, failed: 1, target: "staging", problems: [bad] }); await until("it to open again", () => i.state === "open"); assert.equal(gh.issues.length, 1);
  await report({ passed: 0, failed: 0, blocked: 9, blocked_cause: "no_browser", commit: sha }); await until("neither good nor bad", () => mine().state === "error"); assert.match(mine().description, /9 could not be tested/); assert.equal(i.state, "open");
});

test("the server's own GitHub App: signed in, one repository, signed calls", async (c) => {
  const { gh, b, w, settled, state, read } = await setup(c); gh.push({ "a.js": "1\n" });
  const visit = async (path: string) => fetch(`${w.url}${path}`, { headers: { cookie: b.cookie }, redirect: "manual" });
  const start = await b.post("/github/app"), st = new URL(start.to).searchParams.get("state");
  assert.equal(JSON.parse(start.manifest).public, false);
  assert.equal((await visit(`/github/made?code=abc&state=wrong`)).status, 400);
  assert.equal((await visit(`/github/made?code=abc&state=${st}`)).status, 303);
  const s2 = new URL((await b.post("github/sign-in")).to).searchParams.get("state"), to = (await visit(`/github/back?code=goodcode&state=${s2}`)).headers.get("location")!, pick = new URL(to, w.url).searchParams.get("pick");
  assert.deepEqual((await b.get(`github/choices/${pick}`)).map((r: any) => r.repo), ["acme/shop"], "only what this person may change");
  await assert.rejects(b.post("github", { repo: "acme/other", pick }), /from the list/);
  await b.post("github", { repo: "acme/shop", pick }); await settled();
  assert.equal((await state()).byApp, true); assert.equal(await read("a.js"), "1\n"); assert.equal(gh.app.minted, 1, "one short-lived token serves many calls");
  const sha = gh.push({ "a.js": "2\n" }), push = { repository: { full_name: "acme/shop" }, installation: { id: 77 } };
  assert.equal((await gh.hook(w.url, "push", push, "wrong secret")).status, 401);
  assert.equal((await gh.hook(w.url, "push", push)).status, 204);
  await until("the push", async () => (await read("a.js")) === "2\n", 5000);
  await gh.hook(w.url, "deployment_status", { ...push, deployment: { id: 5, sha, environment: "production" }, deployment_status: { state: "success", environment_url: "https://shop.example" } });
  const live = (await b.get("production")).live[0];
  assert.equal(live.place, "production"); await until("its version", async () => (await b.get("production")).live[0].version === 2);
  assert.ok(!w.db.sql("SELECT encode(sealed, 'escape') FROM github_app").includes("PRIVATE KEY"));
});
});

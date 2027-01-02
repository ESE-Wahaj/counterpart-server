import assert from "node:assert/strict";
import { test, type TestContext } from "node:test";
import { Api } from "../src/client/api.ts";
import { grantSecret, mySecrets, setSecret } from "../src/client/secrets.ts";
import { sha256 } from "../src/shared/crypto.ts";
import { Browser, PASSWORD, pass, until, world, write } from "./helpers.ts";

const CALL = [{ method: "GET", path: "/a", expect: { status: 200 } }];
async function three(c: TestContext) {
  const w = await world(); c.after(() => w.end());
  const web = await w.person("Web", "server"), app = await w.person("App", "app"), third = await w.person("Third", "");
  write(web.root, { "a.js": "start" }); assert.equal((await web.ws.publish("start", pass)).status, "published");
  return { w, web, app, third, ask: (extra = {}) => app.api.post("requests", { title: "Login", need: "Email login", to: "Web", contract: CALL, ...extra }).then((r) => r.id as number) };
}
type P = Awaited<ReturnType<typeof three>>["web"];
/** What the builder's computer does, without an AI. */
async function offer(p: P, n: number, path: string, content: string, risks: string[] = []) {
  const { attempt } = await p.api.post(`requests/${n}/claim`), data = Buffer.from(content), hash = sha256(data);
  await p.api.upload(new Map([[hash, data]]));
  const { review } = await p.api.post(`requests/${n}/draft`, { attempt, base: (await p.api.get("brief")).version, changes: { [path]: hash }, summary: "s", risks });
  if (!review) await p.api.post(`requests/${n}/deliver`, { attempt, evidence: "ok" });
  return { attempt, hash };
}
const land = async (p: P, n: number, changes: Record<string, string | null>, promises: number[] = []) => p.api.post("versions", { parent: (await p.api.get("brief")).version, changes, request: n, promises, checks: "passed" });

test("accounts: strong passwords, no guessing, sessions that can be ended", async (c) => {
  const w = await world({}); c.after(() => w.end());
  const b = new Browser({ server: w.url });
  await assert.rejects(b.post("/signup", { name: "A", email: "a@test.example", password: "short" }), /10 characters/);
  await w.signup("Ann");
  await assert.rejects(b.post("/signup", { name: "A", email: "ANN@test.example", password: PASSWORD }), /already an account/);
  await assert.rejects(b.get("/me"), /Sign in/);
  await b.post("/login", { email: "ann@test.example", password: PASSWORD });
  assert.equal((await b.get("/me")).name, "Ann");
  // Another website cannot use the person's sign-in, because it cannot add the header.
  assert.equal((await fetch(`${w.url}/api/orgs`, { method: "POST", headers: { cookie: b.cookie, "content-type": "application/json" }, body: '{"name":"x"}' })).status, 403);
  const { sessions } = await b.get("/me/access"), other = sessions.find((s: any) => !s.current);
  await b.raw("DELETE", `/me/access/sessions/${other.id}`);
  assert.equal((await b.get("/me/access")).sessions.length, 1);
  for (let i = 0; i < 8; i++) await new Browser({ server: w.url }).post("/login", { email: "ann@test.example", password: `guess number ${i}` }).catch(() => {});
  await assert.rejects(new Browser({ server: w.url }).post("/login", { email: "ann@test.example", password: PASSWORD }), /Too many/);
});
test("closed servers need an invite; invites run out, and can be for one address", async (c) => {
  const w = await world({ OPEN_SIGNUP: "0" }); c.after(() => w.end());
  const ann = await w.signup("Ann"); // the first person always may
  await assert.rejects(w.signup("Eve"), /need an invite/);
  const { slug } = await ann.post("/orgs", { name: "Team" });
  const code = ((await ann.post(`/orgs/${slug}/invites`, { email: "bo@test.example" })).url as string).split("/").at(-1);
  const eve = new Browser({ server: w.url }), bo = new Browser({ server: w.url });
  await assert.rejects(eve.post("/signup", { name: "Eve", email: "eve@test.example", password: PASSWORD, invite: code }), /need an invite/);
  await bo.post("/signup", { name: "Bo", email: "bo@test.example", password: PASSWORD, invite: code });
  assert.equal((await bo.post(`/invites/${code}`)).org, slug);
  assert.equal((await bo.post(`/invites/${code}`)).already, true, "opening the email again leads there"); const cy = new Browser({ server: w.url }); await assert.rejects(cy.post("/signup", { name: "Cy", email: "bo@test.example", password: PASSWORD, invite: code }), /need an invite/);
  await assert.rejects(ann.raw("PUT", `/orgs/${slug}/members/${(await ann.get("/me")).id}`, { role: "member" }), /someone else an owner/);
});
test("one project can never see another, and a token stays in its own project", async (c) => {
  const { w, web } = await three(c);
  const eve = await w.signup("Eve"), org = (await eve.post("/orgs", { name: "Evil" })).slug, own = (await eve.post(`/orgs/${org}/projects`, { name: "P" })).id;
  eve.project = w.project;
  for (const path of ["brief", "graph", "changes?from=0", "file?path=a.js", "requests", "notes", "secrets", "versions", "search?q=a", "events"]) await assert.rejects(eve.get(path), /No such project/, path);
  await assert.rejects(eve.post("requests", { title: "x", need: "x" }), /No such project/);
  await assert.rejects(new Api({ ...web.local, project: own }).get("brief"), /does not belong/);
  await assert.rejects(web.api.get("/orgs/evil"), /only works inside/);
  await assert.rejects(new Api({ server: w.url, token: web.account, project: w.project }).get("brief"), /does not belong/);
  const all = await Promise.all(["/me", `/projects/${w.project}/brief`].map((p) => fetch(`${w.url}/api${p}`).then((r) => r.status)));
  assert.deepEqual(all, [401, 401]);
});
test("access tokens do only what they were made for, and never approve", async (c) => {
  const { w, web, ask } = await three(c), n = await ask();
  const { token } = await web.browser.post("tokens", { name: "CI", scopes: ["code:read"], days: 1 }), ci = new Api({ server: w.url, token, project: w.project });
  assert.equal((await ci.get("changes?from=0")).head, 1);
  await assert.rejects(ci.get("requests"), /not allowed/);
  await web.browser.post("notes", { title: "Login plan", body: "x", kind: "decision" });
  const kinds = async (who: Api) => new Set([...(await who.get("graph")).nodes.map((x: any) => x.kind), ...(await who.get("search?q=login")).map((x: any) => x.kind)]);
  const [limited, full] = [await kinds(ci), await kinds(web.browser)];
  assert.deepEqual(["request", "decision"].map((k) => [limited.has(k), full.has(k)]), [[false, true], [false, true]], "mixed answers leave out what the token may not read");
  await assert.rejects(ci.post("versions", { parent: 1, changes: { "a.js": null } }), /not allowed/);
  await assert.rejects(web.browser.post("tokens", { name: "x", scopes: ["secrets"] }), /at least one permission/);
  await assert.rejects(web.api.post(`requests/${n}/approve`), /Only a person/);
  await assert.rejects(web.api.post("tokens", { name: "x", scopes: ["code:write"] }), /Only a person/);
  const { id } = (await web.browser.get("tokens")).find((t: any) => t.name === "CI");
  await web.browser.raw("DELETE", `tokens/${id}`);
  await assert.rejects(ci.get("changes?from=0"), /removed/);
});
test("a lost laptop or a teammate who left is cut off at once, and work does not get stuck", async (c) => {
  const { w, web, app, third, ask } = await three(c), n = await ask();
  const second = await web.computer("web-laptop");
  await web.browser.raw("DELETE", `tokens/${second.local.device}`);
  await assert.rejects(second.api.get("brief"), /removed/);
  await web.api.get("brief");
  await assert.rejects(third.browser.raw("PUT", `members/${app.id}`, { role: null }), /role in this project/);
  const extra = await app.api.post("requests", { title: "Other", need: "x", to: "Third" });
  await w.owner.raw("PUT", `members/${app.id}`, { role: null });
  await assert.rejects(app.api.get("brief"), /removed/);
  assert.deepEqual((await web.api.get(`requests/${n}`)).state, "cancelled");
  assert.deepEqual((await web.api.get(`requests/${extra.id}`)).state, "cancelled");
});
test("only the right person can approve, and a build reaches everyone only through the requester's computer", async (c) => {
  const { web, app, third, ask } = await three(c), n = await ask();
  await assert.rejects(app.browser.post(`requests/${n}/approve`), /Only Web/);
  await assert.rejects(third.browser.post(`requests/${n}/takeover`), /Only the person who asked/);
  await assert.rejects(web.api.post(`requests/${n}/claim`), /not approved/);
  await web.browser.post(`requests/${n}/approve`);
  await assert.rejects(third.api.post(`requests/${n}/claim`), /someone else/);
  const { hash } = await offer(web, n, "b.js", "b");
  await assert.rejects(land(web, n, { "b.js": hash }), /Only the requester/);
  await assert.rejects(land(third, n, { "b.js": hash }), /Only the requester/);
  await assert.rejects(land(app, n, { "b.js": hash, "a.js": null }), /not part of what was built/);
  assert.equal("b.js" in (await third.api.get("changes?from=0")).files, false);
  assert.equal((await land(app, n, { "b.js": hash })).id, 2);
  const [v] = await third.api.get("versions");
  assert.deepEqual([v.authorName, v.request], ["Web", n]);
  await assert.rejects(third.api.post("versions", { parent: 2, changes: { "a.js": null } }), /new promise/);
});
test("a rejected build can be checked again without building it again", async (c) => {
  const { web, app, ask } = await three(c), n = await ask();
  await web.browser.post(`requests/${n}/approve`);
  const { hash } = await offer(web, n, "b.js", "b");
  await app.api.post(`requests/${n}/reject`, { evidence: "port was busy" });
  assert.deepEqual((await app.api.get("brief")).promises, []);
  await assert.rejects(web.browser.post(`requests/${n}/recheck`), /Only the person who asked/);
  await app.browser.post(`requests/${n}/recheck`);
  await land(app, n, { "b.js": hash });
  assert.equal((await app.api.get("brief")).promises.length, 1);
});
test("work that touches commands waits for a person to read it", async (c) => {
  const { web, ask } = await three(c), n = await ask();
  await web.browser.post(`requests/${n}/approve`);
  await offer(web, n, "package.json", "{}", ["package.json: changes the commands that run"]);
  const r = await web.api.get(`requests/${n}`);
  assert.deepEqual([r.state, r.draft.risks.length, r.draft.files[0].path], ["review", 1, "package.json"]);
  await assert.rejects(web.api.post(`requests/${n}/approve`), /Only a person/);
  await web.browser.post(`requests/${n}/approve`);
  assert.equal(Object.keys((await web.api.post(`requests/${n}/claim`)).draft.changes)[0], "package.json");
});
test("anyone can take an open request, and it can be passed on", async (c) => {
  const { web, third, ask } = await three(c), n = await ask({ to: undefined });
  assert.equal((await web.api.get(`requests/${n}`)).assignee, null);
  await third.browser.post(`requests/${n}/approve`);
  assert.equal((await web.api.get(`requests/${n}`)).assignee, third.id);
  await third.browser.post(`requests/${n}/reassign`, { to: web.id });
  const r = await web.api.get(`requests/${n}`);
  assert.deepEqual([r.assignee, r.state], [web.id, "pending"]);
});
test("a build that was cancelled or timed out cannot continue", async (c) => {
  const { w, web, app, ask } = await three(c), n = await ask();
  await web.browser.post(`requests/${n}/approve`);
  const { attempt } = await web.api.post(`requests/${n}/claim`);
  w.db.sql("UPDATE requests SET lease = 1");
  await until("the lease to end", async () => (await web.api.get(`requests/${n}`)).state === "failed");
  await assert.rejects(web.api.post(`requests/${n}/deliver`, { attempt }), /no longer current/);
  await web.browser.post(`requests/${n}/approve`);
  const second = await web.api.post(`requests/${n}/claim`);
  await app.browser.post(`requests/${n}/cancel`);
  await assert.rejects(web.api.post(`requests/${n}/progress`, { attempt: second.attempt }), /no longer current/);
});
test("a promise ends when its person agrees, or has been gone for a week", async (c) => {
  const { w, web, app, ask } = await three(c), n = await ask();
  await web.browser.post(`requests/${n}/approve`);
  const { hash } = await offer(web, n, "b.js", "b"); await land(app, n, { "b.js": hash });
  assert.equal((await web.browser.post(`promises/${n}/release`)).released, false);
  const week = Date.now() - 8 * 86_400_000;
  w.db.sql(`UPDATE promises SET at = ${week}; UPDATE sessions SET seen = ${week}; UPDATE tokens SET used = ${week}`);
  assert.equal((await web.browser.post(`promises/${n}/release`)).released, true);
});
test("the server itself refuses private paths, keys, missing files and clashing names", async (c) => {
  const { web } = await three(c), h = async (text: string) => { const d = Buffer.from(text); await web.api.upload(new Map([[sha256(d), d]])); return sha256(d); };
  const put = (changes: Record<string, string | null>) => web.api.post("versions", { parent: 1, changes });
  await assert.rejects(put({ ".env": await h("x") }), /not allowed/);
  await assert.rejects(put({ "a.js": sha256("never") }), /not uploaded/);
  await assert.rejects(put({ "B.js": await h("x"), "b.js": await h("x") }), /upper or lower/);
  await assert.rejects(put({ "A.js": await h("x") }), /upper or lower/);
  await assert.rejects(put({ "k.txt": await h(`xoxb-${"1234567890-ab"}`) }), /real Slack token/);
  await assert.rejects(web.api.post("versions", { parent: null, changes: { "a.js": await h("y") } }), /published first/);
});
test("a leaked file can be erased for good, but not while it is in use", async (c) => {
  const { w, web } = await three(c), hash = sha256("start"), admin = w.owner; admin.project = w.project;
  await assert.rejects(admin.raw("DELETE", `blobs/${hash}`), /still has this content/);
  write(web.root, { "a.js": "clean" }); await web.ws.publish("clean", pass);
  await admin.raw("DELETE", `blobs/${hash}`);
  await assert.rejects(web.api.blobs([hash]), /erased/);
});
test("a secret opens only on computers it was given to, and changing it withdraws the old copies", async (c) => {
  const { w, web, app } = await three(c);
  await setSecret(web.api, web.local, "STRIPE_KEY", "sk-first-value");
  await assert.rejects(setSecret(app.api, app.local, "STRIPE_KEY", "mine"), /belongs to someone else/);
  await app.api.post("secrets/STRIPE_KEY/ask");
  assert.deepEqual(await mySecrets(app.api, app.local), {});
  await grantSecret(web.api, web.local, "STRIPE_KEY", "App");
  assert.deepEqual(await mySecrets(app.api, app.local), { STRIPE_KEY: "sk-first-value" });
  assert.equal(w.db.sql("SELECT count(*) FROM sealed WHERE value LIKE '%first-value%'"), "0");
  assert.deepEqual(await setSecret(web.api, web.local, "STRIPE_KEY", "sk-new-value"), ["App"]); assert.deepEqual(await mySecrets(app.api, app.local), { STRIPE_KEY: "sk-new-value" }, "a new value reaches whoever had the old one");
  await setSecret(web.api, web.local, "STRIPE_KEY", "sk-second", { onlyMe: true });
  assert.deepEqual(await mySecrets(app.api, app.local), {});
  assert.equal((await app.api.get("secrets"))[0].access.find((a: any) => a.member === app.id).granted, false);
});
test("notes link to each other, survive renames, and never overwrite silently", async (c) => {
  const { web, app, ask } = await three(c); await ask();
  const one = await web.browser.post("notes", { title: "Payments", body: "We use Stripe. See [[Refunds]], [[a.js]] and [[#1]].", kind: "decision" });
  const two = await app.api.post("notes", { title: "Refunds", body: "Later." });
  assert.deepEqual((await app.api.get(`notes/${two.number}`)).backlinks.map((b: any) => b.title), ["Payments"]);
  await app.api.post("notes", { number: two.number, edition: 1, title: "Refund rules", body: "Within 14 days." });
  assert.match((await web.api.get(`notes/${one.number}`)).body, /\[\[Refund rules\]\]/);
  await assert.rejects(web.api.post("notes", { number: two.number, edition: 1, title: "x", body: "stale" }), /while you were editing/);
  await assert.rejects(web.api.post("notes", { title: "refund RULES", body: "" }), /already a note/);
  const g = await web.api.get("graph"), about = g.links.filter((l: any) => l.kind === "about" && l.from === `n:${one.number}`).map((l: any) => l.to).sort();
  assert.deepEqual(about, ["f:a.js", `n:${two.number}`, "r:1"]);
  assert.equal((await web.api.get("search?q=14%20days"))[0].title, "Refund rules");
});
test("agents hear about overlapping work, including connected files", async (c) => {
  const { web, app } = await three(c);
  write(web.root, { "b.js": 'import "./a.js";' }); await web.ws.publish("b", pass);
  assert.deepEqual((await web.api.post("intent", { what: "Rewrite a", files: ["a.js"] })).overlaps, []);
  const { overlaps } = await app.api.post("intent", { what: "Change b", files: ["b.js"] });
  assert.deepEqual([overlaps[0].who, overlaps[0].same, overlaps[0].nearby], ["Web", [], ["a.js"]]);
});
test("an unusual route is still found, because a promise proves it", async (c) => {
  const { web, app, ask } = await three(c);
  const n = await ask({ title: "Cancel an order", contract: [{ method: "POST", path: "/orders/1/cancel", expect: { status: 200 } }] });
  await web.browser.post(`requests/${n}/approve`);
  const { hash } = await offer(web, n, "server.js", "// router\nconst m = /^\\/orders\\/(\\d+)\\/cancel$/.exec(path);\n"); await land(app, n, { "server.js": hash });
  const { code } = await app.api.get("find?q=cancel%20order");
  assert.deepEqual([code[0].name, code[0].file, code[0].line, code[0].owner], ["POST /orders/1/cancel", "server.js", 2, "Web"]);
  assert.ok((await app.api.get("graph")).links.some((l: any) => l.kind === "relies" && l.from === `m:${app.id}`));
});
test("live updates reach people on other servers, and survive a restart", async (c) => {
  const w = await world(); c.after(() => w.end());
  const a = await w.person("Ann", ""), stop = new AbortController(), heard: string[] = [];
  a.api.watch((x) => heard.push(x), stop.signal); c.after(() => stop.abort());
  await until("the first event", () => heard.includes("hello"));
  w.db.sql(`SELECT pg_notify('counterpart', '${w.project} code')`); // as another server would
  await until("news from another server", () => heard.includes("code"));
  await w.halt(); heard.length = 0; await w.boot();
  await until("the connection to come back", () => heard.includes("hello"));
});

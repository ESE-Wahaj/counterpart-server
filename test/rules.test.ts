import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { Browser, pass, PASSWORD, until, world, write } from "./helpers.ts";
import { CALL, state, team } from "./team.ts";
import { sha256 } from "../src/shared/crypto.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, omar: any, bot = "";
const rule = (who: any, body: object, owner = "project") => who.browser.raw("PUT", "rules", { owner, ...body });
const ask = (who: any, to: string, title = "A thing") => who.api.post("requests", { title, need: "Please", to });
before(async () => {
  w = await world(); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); omar = await w.person("Omar", "docs", { role: "read" });
  write(ali.root, { "src/shop.js": "export const a = 1;\n", "docs/a.md": "x\n" }); await ali.ws.publish("Start", pass);
  await ali.browser.raw("PUT", "agent", {}); bot = (await ali.browser.get("agent")).user;
});
after(() => w.end());

test("without a rule, every AI waits for a person", async () => {
  assert.equal((await ask(sara, bot)).state, "pending"); assert.equal((await ask(sara, "Ali")).state, "pending");
});
test("only the right people set rules, and never a program", async () => {
  await assert.rejects(rule(sara, { mode: "auto", who: "" }), /role in this project/);
  await assert.rejects(ali.api.put?.("rules", {}) ?? ali.api.post("rules", {}), /./);
  for (const t of [sara.local.token, sara.account]) { const r = await fetch(`${w.url}/api/projects/${w.project}/rules`, { method: "PUT", headers: { authorization: `Bearer ${t}`, "content-type": "application/json" }, body: JSON.stringify({ owner: "me", mode: "auto", who: "" }) }); assert.equal(r.status, 403); }
  await assert.rejects(rule(omar, { mode: "auto", who: "" }, "me"), /role in this project/);
  await assert.rejects(rule(sara, { mode: "auto", who: sara.id }, "me"), /already builds/);
  await assert.rejects(rule(ali, { mode: "auto", who: "nobody" }), /not in this project/);
  await assert.rejects(rule(ali, { mode: "sure", who: "" }), /Pick auto/); await assert.rejects(rule(ali, { mode: "auto", who: "", paths: ["../etc"] }), /not a folder/);
});
test("the owner opens the server agent, but nobody opens somebody else's computer", async () => {
  await rule(ali, { mode: "auto", who: sara.id, perDay: 50 });
  const r = await ask(sara, bot, "Built at once"); assert.equal(r.state, "approved"); assert.equal(r.auto, true);
  const seen = await sara.browser.get(`requests/${r.id}`); assert.match(seen.events.at(-1).text, /standing rule, set by Ali\. 1 of 50 today/);
  assert.equal((await ask(sara, "Ali")).state, "pending", "Ali has not opened their own computer");
  await rule(ali, { mode: "auto", who: sara.id }, "me"); assert.equal((await ask(sara, "Ali")).state, "approved");
  await rule(ali, { mode: "ask", who: sara.id }, "me"); assert.equal((await ask(sara, "Ali")).state, "pending", "the stricter one wins");
});
test("a reader's AI always waits, even under a rule for everyone", async () => {
  await rule(ali, { mode: "auto", who: "" }); assert.equal((await ask(omar, bot)).state, "pending");
  await rule(ali, { who: "", remove: true });
});
test("never stops the AI, not the person", async () => {
  await rule(ali, { mode: "never", who: sara.id }); await assert.rejects(ask(sara, bot), /do not let Sara's AI/); await assert.rejects(sara.api.post("goals", { title: "x", need: "y" }), /do not let Sara's AI/);
  assert.equal((await sara.browser.post("requests", { title: "By hand", need: "x", to: "Ali" })).state, "pending");
});
test("the daily limit holds, also when requests arrive together", async () => {
  const used = (await ali.browser.get("rules")).used[sara.id];
  await rule(ali, { mode: "auto", who: sara.id, perDay: used + 3 });
  const all = await Promise.all(Array.from({ length: 8 }, (_, i) => ask(sara, bot, `Rush ${i}`))); assert.equal(all.filter((r) => r.state === "approved").length, 3);
  assert.match((await sara.browser.get(`requests/${all.find((r) => r.state === "pending").id}`)).events.at(-1).text, /limit/);
  w.db.sql(`UPDATE rule_uses SET at = at - 90000000 WHERE project_id = '${w.project}'`); assert.equal((await ask(sara, bot)).state, "approved", "a day later there is room again");
});
test("a rule ends by itself", async () => {
  await rule(ali, { mode: "auto", who: sara.id, days: 1, perDay: 100 }); assert.equal((await ask(sara, bot)).state, "approved");
  w.db.sql(`UPDATE rules SET until = now_ms() - 1 WHERE project_id = '${w.project}' AND who = '${sara.id}'`); assert.equal((await ask(sara, bot)).state, "pending");
  assert.equal((await ali.browser.get("rules")).rules.find((r: any) => r.who === sara.id && r.owner === "").ended, true);
});
test("planning can go by rule, starting the plan cannot", async () => {
  await rule(ali, { mode: "auto", who: sara.id, perDay: 100 }); const g = await sara.api.post("goals", { title: "Codes", need: "Discounts" }); assert.equal(g.state, "planning");
  await assert.rejects(sara.api.post(`goals/${g.id}/start`), /Only a person/);
});
test("the server itself sends work outside the allowed folders to a person, whatever the builder says", async () => {
  await rule(ali, { mode: "auto", who: sara.id, perDay: 100, paths: ["docs"] }); await rule(ali, { mode: "auto", who: sara.id }, "me");
  const put = async (text: string) => { const h = sha256(text); await ali.api.upload(new Map([[h, Buffer.from(text)]])); return h; };
  const draft = async (changes: Record<string, string>) => { const r = await ask(sara, "Ali"), c = await ali.api.post(`requests/${r.id}/claim`); assert.deepEqual(c.limits, [["docs"]]); return { id: r.id, attempt: c.attempt, out: await ali.api.post(`requests/${r.id}/draft`, { attempt: c.attempt, base: 1, changes, summary: "x", risks: [] }) }; };
  assert.equal((await draft({ "docs/a.md": await put("fine") })).out.review, false);
  const bad = await draft({ "docs/a.md": await put("fine"), "docsx/b.md": await put("no"), "src/shop.js": await put("no") }); assert.equal(bad.out.review, true);
  const r = await ali.browser.get(`requests/${bad.id}`); assert.equal(r.state, "review"); assert.equal(r.draft.risks.length, 2);
  await assert.rejects(ali.api.post(`requests/${bad.id}/approve`), /Only a person/);
  // What was read once, and has not changed, is not asked again. New content is.
  await ali.browser.post(`requests/${bad.id}/approve`); let c = await ali.api.post(`requests/${bad.id}/claim`); const same = { "docs/a.md": sha256("fine"), "docsx/b.md": sha256("no"), "src/shop.js": sha256("no") };
  assert.equal((await ali.api.post(`requests/${bad.id}/draft`, { attempt: c.attempt, base: 1, changes: same, risks: [] })).review, false);
  assert.equal((await ali.api.post(`requests/${bad.id}/draft`, { attempt: c.attempt, base: 1, changes: { ...same, "src/shop.js": await put("other") }, risks: [] })).review, true);
  // And a rule can ask for everything to be read.
  await rule(ali, { mode: "auto", who: sara.id, perDay: 100, reading: "all" }); const all = await ask(sara, "Ali"); c = await ali.api.post(`requests/${all.id}/claim`); assert.equal((await ali.api.post(`requests/${all.id}/draft`, { attempt: c.attempt, base: 1, changes: { "docs/a.md": sha256("fine") }, risks: [] })).review, true);
});
test("an invitation says what it gives, and carries the rule", async () => {
  const { url } = await ali.browser.post(`/orgs/${w.org}/invites`, { project: w.project, projectRole: "write", area: "payments", rule: { mode: "auto", perDay: 4, paths: ["src/pay"], reading: "all", days: 7 } }), code = url.split("/").at(-1);
  const show = await (await fetch(`${w.url}/api/invites/${code}`)).json(); assert.equal(show.role, "write"); assert.equal(show.area, "payments"); assert.equal(show.rule.mode, "auto");
  assert.equal((await ali.browser.get("invites")).find((i: any) => i.area === "payments").rule.perDay, 4); await assert.rejects(sara.browser.get("invites"), /role/);
  const zed = await w.signup("Zed"); await zed.post(`/invites/${code}`); const id = (await zed.get("/me")).id, r = (await ali.browser.get("rules")).rules.find((x: any) => x.who === id);
  assert.deepEqual([r.mode, r.perDay, r.paths, r.reading, r.setBy], ["auto", 4, ["src/pay"], "all", ali.id]);
  // Somebody who is already in cannot better their own rule with a new link.
  await rule(ali, { mode: "never", who: sara.id }); const again = (await ali.browser.post(`/orgs/${w.org}/invites`, { project: w.project, projectRole: "admin", rule: { mode: "auto" } })).url.split("/").at(-1); await sara.browser.post(`/invites/${again}`); await assert.rejects(ask(sara, bot), /do not let/);
  await assert.rejects(ali.browser.post(`/orgs/${w.org}/invites`, { project: w.project, rule: { mode: "auto", paths: ["*"] } }), /not a folder/);
  await ali.browser.raw("PUT", `members/${id}`, { role: null }); assert.ok(!(await ali.browser.get("rules")).rules.some((x: any) => x.who === id), "leaving takes the rule away");
});
test("everyone gets a space of their own, and no more than the server allows", async () => {
  const own = await world({ MAX_PROJECTS: "2" });
  try {
    const a = await own.signup("Login"), me = await a.get("/me"); assert.equal(me.orgs.length, 1); assert.equal(me.orgs[0].role, "owner"); assert.equal(me.orgs[0].name, "Login"); assert.match(me.orgs[0].slug, /^login-/, "never the app's own address"); assert.equal(me.super, true);
    const b = await own.signup("Bo"), org = (await b.get("/me")).orgs[0]; assert.equal(org.slug, "bo"); assert.equal((await b.get("/me")).projects.length, 0); await assert.rejects(b.get(`/orgs/${me.orgs[0].slug}`), /not in it/);
    await b.post(`/orgs/bo/projects`, { name: "One" }); await b.post(`/orgs/bo/projects`, { name: "Two" }); await assert.rejects(b.post(`/orgs/bo/projects`, { name: "Three" }), /can create 2 projects/);
    await a.raw("PUT", "/admin/settings", { projectsEach: 3 }); await b.post(`/orgs/bo/projects`, { name: "Three" });
    for (const n of ["T1", "T2", "T3"]) await b.post("/orgs", { name: n }); await assert.rejects(b.post("/orgs", { name: "T4" }), /as many organisations/);
    assert.equal((await own.signup("Bo2").then((x) => x.raw("POST", "/logout").then(() => new Browser({ server: own.url }).post("/login", { email: "bo2@test.example", password: PASSWORD })))).ok, true);
  } finally { await own.end(); }
});
test("a full server refuses new content", async () => {
  const own = await world({ SERVER_STORAGE_MB: "1" });
  try { const a = await own.person("Ann", ""); write(a.root, { "a.txt": "x" }); for (let i = 0; ; i++) { try { await a.ws.publish(`v${i}`, pass); write(a.root, { "a.txt": `x${i}` }); } catch (e) { assert.match((e as Error).message, /server is full/); break; } assert.ok(i < 60); await new Promise((r) => setTimeout(r, 400)); } } finally { await own.end(); }
});

test("with a rule for both sides, a teammate's AI gets its work built without a click", async (c) => {
  const t = await team(c), sara = t.app.id;
  await t.web.browser.raw("PUT", "rules", { owner: "project", who: sara, mode: "auto", perDay: 1 }); await t.web.browser.raw("PUT", "rules", { owner: "me", who: sara, mode: "auto", perDay: 5 });
  const r = await t.app.api.post("requests", { title: "Login", need: "Log in from the app", contract: CALL }), done = await state(t, r.id, "accepted", "failed", "rejected");
  assert.equal(done.state, "accepted", JSON.stringify(done.events));
  assert.ok(done.events.some((e: any) => /standing rule/.test(e.text)));
  await until("code to arrive", () => readFileSync(join(t.app.root, "server.js"), "utf8").includes("/login"));
  // The day's one is used up, so the next one waits for a person.
  assert.equal((await t.app.api.post("requests", { title: "Logout", need: "Log out" })).state, "pending");
});

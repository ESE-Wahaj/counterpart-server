// A team that asks everyone for two-step sign-in, and its log as a file.
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { after, before, test } from "node:test";
import { browser } from "./guide/browser.mjs";
import { until, world } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, saraId = "";
before(async () => { w = await world({ SERVER_KEY: "k".repeat(40) }); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); saraId = (await sara.browser.get("/me")).id; });
after(async () => { await w?.end(); });
/** How somebody turns it on is tested in second.test.ts. Here only whether it is on counts. */
const steps = (email: string, on: boolean) => w.db.sql(on ? `INSERT INTO second_steps (user_id, sealed, since) SELECT id, 'x', now_ms() FROM users WHERE email = '${email}'` : `DELETE FROM second_steps USING users WHERE id = user_id AND email = '${email}'`);
const org = () => `/orgs/${w.org}`, held = /asks everyone for two-step/;

test("only an owner asks for it, and only one who uses it", async () => {
  await assert.rejects(sara.browser.raw("PUT", org(), { twoSteps: true }), /Only an owner/);
  await assert.rejects(ali.browser.raw("PUT", org(), { twoSteps: true }), /yourself first/);
  steps("ali@test.example", true); await ali.browser.raw("PUT", org(), { twoSteps: true });
  const t = await ali.browser.get(org()); assert.equal(t.twoSteps, true); assert.deepEqual(t.members.map((m: any) => [m.name, m.twoSteps]).sort(), [["Ali", true], ["Sara", false]]);
});
test("who has it off is outside, with browser, computer and account, and sees why", async () => {
  await assert.rejects(sara.browser.get(org()), held); await assert.rejects(sara.browser.raw("GET", "brief"), held); await assert.rejects(sara.api.get("brief"), held);
  const program = await fetch(`${w.url}/api${org()}`, { headers: { authorization: `Bearer ${sara.account}` } }); assert.equal(program.status, 403); assert.match(await program.text(), held);
  assert.equal(w.db.sql(`SELECT in_project('${w.project}', '${saraId}')`).trim(), "f", "lists and searches over many projects leave it out too");
  assert.equal((await sara.browser.get("/me")).orgs.find((o: any) => o.slug === w.org).held, true); assert.ok((await ali.browser.raw("GET", "brief")).ok);
  await assert.rejects(sara.browser.raw("PUT", `${org()}/members/${saraId}`, { role: "admin" }), held);
});
test("the page says what to do", async () => {
  const b = await browser({ w: 1280, h: 860 }), shot = async (n: string) => { if (process.env.PICTURES) { mkdirSync(process.env.PICTURES, { recursive: true }); await b.shot(`${process.env.PICTURES}/${n}.png`); } }, as = async (p: any, to: string, sees: string) => { const [k, v] = p.browser.cookie.split(/=(.*)/s) as [string, string]; await b.cmd("Network.setCookie", { name: k, value: v, url: w.url }); await b.go(`${w.url}${to}`, 500); await until(sees, () => b.js(`document.body.innerText.includes(${JSON.stringify(sees)})`)); };
  try {
    await as(sara, "/home", "asks everyone for two-step sign-in"); await shot("t1-home"); await as(ali, `/org/${w.org}/settings`, "Sara cannot get in yet"); await shot("t2-settings"); await as(ali, `/org/${w.org}/log`, "Asked everyone for two-step sign-in"); await shot("t3-log");
    assert.equal(await b.js(`document.querySelector("a[download]").getAttribute("href")`), `/api${org()}/audit/file`);
  } finally { await b.end(); }
});
test("turning it on opens everything again, with the same computer", async () => {
  steps("sara@test.example", true); assert.ok(await sara.browser.get(org())); assert.ok(await sara.api.get("brief")); assert.equal(w.db.sql(`SELECT in_project('${w.project}', '${saraId}')`).trim(), "t");
});
test("somebody kept out can still leave, and the rule can be taken back", async () => {
  steps("sara@test.example", false); await sara.browser.raw("PUT", `${org()}/members/${saraId}`, { role: null }); assert.equal((await ali.browser.get(org())).members.length, 1);
  await ali.browser.raw("PUT", org(), { twoSteps: false }); assert.equal((await ali.browser.get(org())).twoSteps, false);
});
test("the log is a file with everything in it, and a name cannot become a formula", async () => {
  w.db.sql(`INSERT INTO audit (org_id, actor, action, detail) SELECT o.id, m.user_id, 'org.renamed', '=HYPERLINK("http://x.example","a")' FROM orgs o JOIN org_members m ON m.org_id = o.id WHERE o.slug = '${w.org}'`);
  w.db.sql(`INSERT INTO audit (org_id, actor, action, detail) SELECT o.id, 'x', 'org.renamed', 'n' || g FROM orgs o, generate_series(1, 300) g WHERE o.slug = '${w.org}'`);
  const r = await fetch(`${w.url}/api${org()}/audit/file`, { headers: { cookie: ali.browser.cookie } }), t = await r.text(), lines = t.trim().split("\r\n");
  assert.equal(r.status, 200); assert.match(r.headers.get("content-type")!, /text\/csv/); assert.match(r.headers.get("content-disposition")!, /audit-log\.csv"/); assert.ok(lines.length > 302, "more than the page shows");
  assert.ok(lines[0]!.endsWith("when,who,email,action,detail,project")); assert.ok(t.includes(`"'=HYPERLINK(""http://x.example"",""a"")"`)); assert.match(t, /"two-steps\.on"/); assert.match(t, /^"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ","Ali","ali@test\.example"/m);
  assert.match(JSON.stringify(await ali.browser.get(`${org()}/audit`)), /log\.saved/);
  assert.equal((await fetch(`${w.url}/api${org()}/audit/file`, { headers: { cookie: sara.browser.cookie } })).status, 404, "nobody outside the team");
});

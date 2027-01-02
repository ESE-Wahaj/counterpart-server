// Inviting somebody, from both sides: asking again, saying yes or no without the link, and everything that must not work.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fakeSupabase } from "./fake-supabase.ts";
import { Browser, PASSWORD, until, world } from "./helpers.ts";

const GMAIL = ["gmail", "com"].join(".");
let s: Awaited<ReturnType<typeof fakeSupabase>>, w: Awaited<ReturnType<typeof world>>, ali: Browser, org: string, shop: string, n = 0;
const fresh = () => new Browser({ server: w.url }), codeOf = (url: string) => url.split("/").at(-1)!;
/** An account with a confirmed address. */
const person = async (name: string, email = `${name.toLowerCase()}@test.example`) => {
  const b = fresh(), before = s.letters.length; await b.post("/signup", { name, email, password: PASSWORD });
  const l = await until("the letter", () => s.letters.slice(before).find((x) => x.to === email.toLowerCase() && x.type === "email")); await b.post("/auth/confirm", { type: "email", hash: l.hash }); return b;
};
const project = async (name = `Shop ${++n}`) => (await ali.post(`/orgs/${org}/projects`, { name })).id as string;
const invite = (more: object = {}, who = ali) => who.post(`/orgs/${org}/invites`, { project: shop, projectRole: "write", ...more });
const waiting = (p = shop, who = ali) => who.get(`/projects/${p}/invites`) as Promise<any[]>;
const mine = async (b: Browser) => (await b.get("/me")).invitations as any[];
const count = (sql: string) => String(w.db.sql(sql)).match(/\d+/)?.[0];
const says = (p: Promise<unknown>, code: number, why: RegExp) => assert.rejects(p, (e: any) => { assert.equal(e.status, code, e.message); assert.match(e.message, why); return true; });
before(async () => {
  s = await fakeSupabase(); w = await world({ ...s.env }); ali = await person("Ali"); org = (await ali.post("/orgs", { name: "Shop team" })).slug;
  w.db.sql(`INSERT INTO licences (id, org_id, holder, seats, issued, key) SELECT 'test', id, name, 50, 1, '' FROM orgs WHERE slug = '${org}'`);
});
after(async () => { await w?.end(); s?.end(); });

test("what somebody has not seen comes as one email, and only when it waited", async () => {
  const sara = await person("Reader"); shop = await project(); const a = await invite(); await sara.post(`/invites/${a.url.split("/").at(-1)}`); const m0 = s.mails.length, say = (text: string) => ali.post(`/projects/${shop}/talk`, { text }), old = () => w.db.sql("UPDATE news SET at = at - 180000 WHERE seen IS NULL AND mailed IS NULL");
  const name = (await sara.get("/me")).name; await say(`@${name} look at www.evil.example now`); await say(`@${name} the map is ready`); await new Promise((r) => setTimeout(r, 12000)); assert.equal(s.mails.length, m0, "nothing in the first two minutes");
  old(); const mail = await until("the email", () => s.mails[m0]); assert.match(mail.subject, /and 1 more$/); assert.match(mail.text, /the map is ready/); assert.doesNotMatch(mail.text + mail.subject, /evil/, "no address from somebody else's words"); assert.match(mail.text, new RegExp(`${w.url}/.+/talk/\\d+`));
  await say(`@${name} and this`); old(); await new Promise((r) => setTimeout(r, 12000)); assert.equal(s.mails.length, m0 + 1, "not again for half an hour");
  await sara.post("/me/news", { mail: false }); w.db.sql("UPDATE news SET mailed = mailed - 3600000"); await new Promise((r) => setTimeout(r, 12000)); assert.equal(s.mails.length, m0 + 1, "switched off is off"); assert.equal((await sara.get("/me/news")).mail, false);
});
test("asked again, the same person gets a new link, the old one stops, and nobody is in the list twice", async () => {
  shop = await project(); const m0 = s.mails.length, a = await invite({ email: "sara@test.example", send: true, area: "web" }); assert.deepEqual([a.mail, a.again], ["sent", false]);
  await until("the email", () => s.mails[m0]); const b = await invite({ email: " Sara@Test.Example", send: true, projectRole: "read", area: "design" }); assert.equal(b.again, true); assert.equal(b.id, a.id); assert.notEqual(b.url, a.url);
  const [i, ...more] = await waiting(); assert.equal(more.length, 0); assert.deepEqual([i.email, i.role, i.area, i.mails, i.state, i.uses], ["sara@test.example", "read", "design", 2, "open", 1]);
  const c = await ali.post(`/projects/${shop}/invites/${i.id}`, { send: true }); assert.equal(c.mail, "sent"); const last = await until("the third email", () => s.mails[m0 + 2]); assert.ok(last.text.includes(c.url)); assert.match(last.text, /replaces the link/);
  for (const old of [a, b]) await says(fresh().get(`/invites/${codeOf(old.url)}`), 404, /newer invitation replaced/);
  const sara = await person("Sara"); await says(sara.post(`/invites/${codeOf(a.url)}`), 403, /newer invitation replaced/); assert.equal((await sara.post(`/invites/${codeOf(c.url)}`)).already, false);
  assert.deepEqual(await waiting(), []); assert.equal((await sara.get("/me")).projects.find((p: any) => p.id === shop).role, "read");
  await says(invite({ email: "sara@test.example" }), 409, /Sara is already in/); await says(invite({ email: "ali@test.example" }), 409, /your own address/);
});
test("whoever signs in with the address sees the invitation, and joins without the link", async () => {
  shop = await project("Bakery"); await invite({ email: "omar@test.example", area: "payments", rule: { mode: "never" } }); const omar = await person("Omar"), eve = await person("Eve");
  const [i, ...more] = await mine(omar); assert.equal(more.length, 0); assert.deepEqual([i.from, i.project, i.org, i.role, i.area, i.rule.mode], ["Ali", "Bakery", "Shop team", "write", "payments", "never"]); assert.equal(JSON.stringify(i).includes("hash"), false);
  assert.deepEqual(await mine(eve), []); await says(eve.post(`/me/invitations/${i.id}`), 404, /does not exist/); await says(eve.raw("DELETE", `/me/invitations/${i.id}`), 404, /does not exist/); await says(fresh().post(`/me/invitations/${i.id}`), 401, /Sign in/);
  const r = await omar.post(`/me/invitations/${i.id}`); assert.deepEqual([r.org, r.project], [org, "bakery"]); assert.deepEqual(await mine(omar), []); const rules = (await ali.get(`/projects/${shop}/rules`)).rules; assert.equal(rules.find((x: any) => x.who === i.who || x.mode === "never").mode, "never");
});
test("saying no ends the link, the team sees it, and can ask again", async () => {
  shop = await project(); const { url } = await invite({ email: "nia@test.example" }), nia = await person("Nia"), [i] = await mine(nia); await nia.raw("DELETE", `/me/invitations/${i.id}`);
  assert.deepEqual(await mine(nia), []); assert.equal((await waiting())[0].state, "declined"); await says(nia.post(`/invites/${codeOf(url)}`), 403, /refused/); await says(nia.post(`/me/invitations/${i.id}`), 403, /refused/);
  await ali.post(`/projects/${shop}/invites/${i.id}`, { send: false }); assert.equal((await waiting())[0].state, "open"); assert.equal((await mine(nia)).length, 1);
  const log = (await ali.get(`/orgs/${org}/audit`)).map((a: any) => a.action); for (const a of ["invite.created", "invite.declined", "invite.renewed"]) assert.ok(log.includes(a), a); assert.doesNotMatch(JSON.stringify(await ali.get(`/orgs/${org}/audit`)), /nia@/);
  await ali.raw("DELETE", `/projects/${shop}/invites/${i.id}`); assert.deepEqual(await mine(nia), []); assert.ok((await ali.get(`/orgs/${org}/audit`)).some((a: any) => a.action === "invite.withdrawn"));
});
test("an invitation that ended stays in the list, and is sent again for seven new days", async () => {
  shop = await project(); const { id, url } = await invite({ email: "rami@test.example" }), rami = await person("Rami"); w.db.sql(`UPDATE invites SET expires = now_ms() - 1000 WHERE id = '${id}'`);
  assert.equal((await waiting())[0].state, "expired"); assert.deepEqual(await mine(rami), []); await says(rami.post(`/me/invitations/${id}`), 403, /expired/); await says(rami.get(`/invites/${codeOf(url)}`), 404, /expired/);
  await ali.post(`/projects/${shop}/invites/${id}`, {}); const i = (await waiting())[0]; assert.equal(i.state, "open"); assert.ok(i.expires > Date.now() + 6.9 * 864e5); await rami.post(`/me/invitations/${id}`); assert.ok((await rami.get("/me")).projects.some((p: any) => p.id === shop));
});
test("an address nobody checked shows no invitations", async () => {
  shop = await project(); await invite({ email: "vic@test.example" });
  // Made while the server did not check addresses. Whoever that is may have typed in the address of somebody else.
  await w.halt(); await w.boot({ SUPABASE_URL: "" }); const thief = fresh(); await thief.post("/signup", { name: "Thief", email: "vic@test.example", password: PASSWORD }); const me = await thief.get("/me"); assert.equal(me.confirmed, false); assert.deepEqual(me.invitations, []);
  const id = (await waiting())[0].id; await says(thief.post(`/me/invitations/${id}`), 404, /does not exist/); await w.halt(); await w.boot(); assert.deepEqual(await mine(thief), []);
});
test("Gmail dots make no difference, and another address is told so", async () => {
  shop = await project(); const { url } = await invite({ email: `lina.k@${GMAIL}` }); assert.equal((await invite({ email: `linak@${GMAIL}` })).again, true); assert.equal((await waiting()).length, 1);
  const lina = await person("Lina", `l.inak@${GMAIL}`), eve = fresh(); await eve.post("/login", { email: "eve@test.example", password: PASSWORD }); assert.equal((await mine(lina)).length, 1); assert.ok(url);
  const now = (await ali.post(`/projects/${shop}/invites/${(await waiting())[0].id}`, {})).url, see = await eve.get(`/invites/${codeOf(now)}`); assert.deepEqual([see.fits, see.inside], [false, false]); await says(eve.post(`/invites/${codeOf(now)}`), 403, /different email/); await says(eve.raw("DELETE", `/invites/${codeOf(now)}`), 403, /different email/);
  assert.equal((await lina.get(`/invites/${codeOf(now)}`)).fits, true); await lina.post(`/invites/${codeOf(now)}`); const again = await lina.get(`/invites/${codeOf(now)}`); assert.equal(again.inside, true); assert.equal((await lina.post(`/invites/${codeOf(now)}`)).already, true); await says(fresh().get(`/invites/${codeOf(now)}`), 404, /already used/);
});
test("somebody who is in does not use up a place on a link, and two clicks at once count as one", async () => {
  shop = await project(); const { url, id } = await invite({ uses: 3 }), kim = await person("Kim"), left = async () => (await waiting()).find((i) => i.id === id)?.uses;
  await Promise.all([1, 2, 3, 4].map(() => kim.post(`/invites/${codeOf(url)}`))); assert.equal(await left(), 2);
  for (let i = 0; i < 12; i++) { const many = await invite({ uses: 5 }), b = await person(`Fast${i}`); await Promise.all([1, 2, 3, 4].map(() => b.post(`/invites/${codeOf(many.url)}`))); assert.equal((await waiting()).find((x) => x.id === many.id).uses, 4, `round ${i}`); }
  await ali.post(`/invites/${codeOf(url)}`); assert.equal(await left(), 2);
  const one = await invite(), both = await Promise.allSettled([await person("Pia"), await person("Quin")].map((b) => b.post(`/invites/${codeOf(one.url)}`))); assert.equal(both.filter((r) => r.status === "fulfilled").length, 1);
  await says(kim.raw("DELETE", `/invites/${codeOf(url)}`), 400, /not only for you/); assert.equal((await invite({ email: "zed@test.example", uses: 40 })).url.length > 0, true); assert.equal((await waiting()).find((i) => i.email === "zed@test.example").uses, 1);
});
test("whoever was taken out does not come back with an old link", async () => {
  shop = await project(); const { url } = await invite({ uses: 9 }), max = await person("Max"), id = (await max.get("/me")).id; await max.post(`/invites/${codeOf(url)}`); await ali.raw("PUT", `/projects/${shop}/members/${id}`, { role: null });
  await says(max.post(`/invites/${codeOf(url)}`), 403, /taken out/); const other = await project(); await ali.post(`/orgs/${org}/invites`, { project: other, email: "max@test.example" }); assert.equal((await mine(max)).length, 1);
  await ali.raw("PUT", `/orgs/${org}/members/${id}`, { role: null }); assert.deepEqual(await mine(max), [], "removing somebody also withdraws what waits for them"); const wide = await ali.post(`/orgs/${org}/invites`, { project: other, uses: 5 }); await max.post(`/invites/${codeOf(wide.url)}`); assert.ok((await max.get("/me")).projects.some((p: any) => p.id === other), "a link from after that is a new decision");
});
test("an invitation counts only while its maker may invite, and only the right people manage it", async () => {
  shop = await project(); const lead = await person("Lead"), dev = await person("Dev"); await lead.post(`/invites/${codeOf((await invite({ projectRole: "admin" })).url)}`); await dev.post(`/invites/${codeOf((await invite()).url)}`); const id = (await lead.get("/me")).id;
  await invite({ email: "tom@test.example" }, lead); const tom = await person("Tom"), [i] = await mine(tom); assert.equal(i.from, "Lead");
  await says(waiting(shop, dev), 403, /role/); await says(dev.post(`/projects/${shop}/invites/${i.id}`), 403, /role/); await says(dev.raw("DELETE", `/projects/${shop}/invites/${i.id}`), 403, /role/); const far = await project(); await says(ali.post(`/projects/${far}/invites/${i.id}`), 404, /gone/); await ali.raw("DELETE", `/projects/${far}/invites/${i.id}`); assert.equal((await mine(tom)).length, 1);
  // One that also makes somebody an admin of the whole team is above a project's admin.
  const big = await invite({ email: "boss@test.example", role: "admin" }); await says(lead.post(`/projects/${shop}/invites/${big.id}`), 403, /owner or admin/); await says(invite({ email: "x@test.example", role: "admin" }, lead), 403, /Only an owner/);
  await ali.raw("PUT", `/projects/${shop}/members/${id}`, { role: "write" }); assert.deepEqual(await mine(tom), []); await says(tom.post(`/me/invitations/${i.id}`), 403, /cannot invite people here any more/); assert.equal((await waiting()).find((x) => x.id === i.id).state, "stopped");
  await ali.post(`/projects/${shop}/invites/${i.id}`, {}); assert.equal((await mine(tom))[0].from, "Ali"); await tom.post(`/me/invitations/${i.id}`);
});
test("one address gets only so many emails, and the link is still there to copy", async () => {
  shop = await project(); let r: any; const m0 = s.mails.length; const got: string[] = []; for (let i = 0; i < 6; i++) { r = await invite({ email: "busy@test.example", send: true }); got.push(r.mail); assert.ok(r.url); }
  assert.ok(got.filter((m) => m === "sent").length <= 5); assert.equal(got.at(-1), "wait"); assert.equal(r.mailed, false); assert.ok(s.mails.length - m0 <= 5);
  for (const email of ["nobody", "a@b", "a b@c.example", "a@b@c.example"]) await says(invite({ email }), 400, /full email/);
});
test("one person with two invitations needs one place, and a removed account leaves no address behind", async () => {
  const own = (await ali.post("/orgs", { name: "Tiny" })).slug, p = (await ali.post(`/orgs/${own}/projects`, { name: "Kit" })).id; await ali.post(`/orgs/${own}/invites`, { email: "yara@test.example" }); await ali.post(`/orgs/${own}/invites`, { email: "yara@test.example", project: p }); await ali.post(`/orgs/${own}/invites`, { uses: 2 });
  assert.equal((await ali.get(`/orgs/${own}/licence`)).invited, 3); const yara = await person("Yara"), id = (await yara.get("/me")).id; assert.equal((await mine(yara)).length, 2);
  await yara.post(`/me/invitations/${(await mine(yara)).find((i) => i.project).id}`); assert.deepEqual(await mine(yara), [], "in the project means in the team"); await ali.raw("PUT", `/orgs/${own}/members/${id}`, { role: null });
  await ali.post(`/orgs/${own}/invites`, { email: "yara@test.example" }); await ali.post(`/admin/people/${id}/remove`, { email: "yara@test.example", password: PASSWORD }); assert.equal(count("SELECT count(*) FROM invites WHERE email LIKE 'yara%'"), "0");
});
test("a full team keeps the invitation until there is a place", async () => {
  const own = (await ali.post("/orgs", { name: "Small" })).slug; w.db.sql(`INSERT INTO org_members (org_id, user_id, role) SELECT o.id, u.id, 'member' FROM orgs o, (SELECT id FROM users WHERE name IN ('Sara','Omar','Nia')) u WHERE o.slug = '${own}'`);
  await ali.post(`/orgs/${own}/invites`, { email: "uma@test.example" }); const uma = await person("Uma"), [i] = await mine(uma); await says(uma.post(`/me/invitations/${i.id}`), 402, /4 places/); assert.equal((await mine(uma)).length, 1);
  w.db.sql(`DELETE FROM org_members WHERE user_id = (SELECT id FROM users WHERE name = 'Nia') AND org_id = (SELECT id FROM orgs WHERE slug = '${own}')`); assert.equal((await uma.post(`/me/invitations/${i.id}`)).org, own);
});
test("on a closed server a proven address that was invited gets in, also without the link", async () => {
  shop = await project(); await invite({ email: "gast@test.example" }); await w.halt(); await w.boot({ OPEN_SIGNUP: "0" }); await until("the buttons", async () => (await fresh().get("/about")).ways.google);
  const come = async (email: string) => { const out = await fetch(`${w.url}/api/auth/go/google?next=%2Fhome`, { redirect: "manual" }), back = await fetch(s.agree(out.headers.get("location")!, email), { redirect: "manual", headers: { cookie: out.headers.get("set-cookie")!.split(";")[0]! } }), b = fresh(); b.cookie = back.headers.getSetCookie().find((c) => !c.startsWith("cp_trip"))?.split(";")[0] ?? ""; return { to: back.headers.get("location"), b }; };
  assert.equal((await come("nobody@test.example")).to, "/login?problem=closed"); const g = await come("gast@test.example"); assert.equal(g.to, "/home"); assert.equal((await mine(g.b)).length, 1);
});

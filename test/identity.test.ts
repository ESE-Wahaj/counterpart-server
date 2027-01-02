import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { after, before, test } from "node:test";
import { fakeSupabase } from "./fake-supabase.ts";
import { Browser, PASSWORD, until, world } from "./helpers.ts";

let s: Awaited<ReturnType<typeof fakeSupabase>>, w: Awaited<ReturnType<typeof world>>;
const NEW = "another long password";
before(async () => { s = await fakeSupabase(); w = await world({ ...s.env, PORTAL_KEY: "k".repeat(40) }); });
after(async () => { await w?.end(); s?.end(); });
const fresh = () => new Browser({ server: w.url }), count = (sql: string) => String(w.db.sql(sql)).match(/\d+/)?.[0];
const mail = (to: string, type: string) => until(`the ${type} email to ${to}`, () => s.letters.findLast((l) => l.to === to && l.type === type), 8000);
const join = async (name: string, more = {}) => { const b = fresh(), email = `${name.toLowerCase()}@test.example`; await b.post("/signup", { name, email, password: PASSWORD, ...more }); const l = await mail(email, "email"); return { b, email, next: (await b.post("/auth/confirm", { type: "email", hash: l.hash })).next }; };
/** Goes to Google or GitHub and comes back, like a browser. */
const trip = async (way: string, email: string, { next = "/home", meta = {}, confirmed = true, steal = false } = {}) => {
  const out = await fetch(`${w.url}/api/auth/go/${way}?next=${encodeURIComponent(next)}`, { redirect: "manual" }); assert.equal(out.status, 303);
  const cookie = out.headers.get("set-cookie")!; assert.match(cookie, /HttpOnly; SameSite=Lax; Max-Age=600/);
  const back = await fetch(s.agree(out.headers.get("location")!, email, meta, confirmed), { redirect: "manual", headers: steal ? {} : { cookie: cookie.split(";")[0]! } }), b = fresh();
  b.cookie = back.headers.getSetCookie().find((c) => !c.startsWith("cp_trip"))?.split(";")[0] ?? ""; return { to: back.headers.get("location"), b };
};

const GMAIL = ["gmail", "com"].join("."); // these people do not exist, so no whole address stands here
test("an account starts when the email address is confirmed, and the first one runs the server", async () => {
  const b = fresh(), r = await b.post("/signup", { name: "Ali", username: "ali", email: "ali@test.example", password: PASSWORD, next: "/invite/abc" }); assert.deepEqual(r, { check: "ali@test.example" });
  assert.equal(b.cookie, "", "not signed in yet"); assert.equal(count("SELECT count(*) FROM users"), "0"); await assert.rejects(b.post("/login", { email: "ali@test.example", password: PASSWORD }), /not confirmed/);
  const l = await mail("ali@test.example", "email"); assert.equal((await b.post("/auth/confirm", { type: "email", hash: l.hash })).next, "/invite/abc");
  const me = await b.get("/me"); assert.deepEqual([me.name, me.username, me.super], ["Ali", "ali", true]);
  await assert.rejects(b.post("/auth/confirm", { type: "email", hash: l.hash }), /already used/);
  assert.equal(String(w.db.sql("SELECT pass FROM users")).includes("argon2"), false, "no password is kept here");
});
test("signing in, a wrong password, a weak one, and an address that is taken", async () => {
  const b = fresh(); await b.post("/login", { email: "ALI@test.example", password: PASSWORD }); assert.equal((await b.get("/me")).name, "Ali");
  await assert.rejects(fresh().post("/login", { email: "ali@test.example", password: "wrong password" }), /do not match/); await assert.rejects(fresh().post("/login", { email: "nobody@test.example", password: PASSWORD }), /do not match/);
  await assert.rejects(fresh().post("/signup", { name: "X", email: "x@test.example", password: "password12" }), /too easy/); await assert.rejects(fresh().post("/signup", { name: "X", email: "ali@test.example", password: PASSWORD }), /already an account/);
  await assert.rejects(fresh().post("/signup", { name: "X", email: "x@test.example", password: "x".repeat(73) }), /72/);
});
test("Google and GitHub make an account or open the one with the same address, and lead on", async () => {
  const { to, b } = await trip("google", "sara@test.example", { next: "/invite/xyz", meta: { full_name: "Sara Khan" } }); assert.equal(to, "/invite/xyz"); assert.equal((await b.get("/me")).name, "Sara Khan");
  const again = await trip("github", "ali@test.example"); assert.equal((await again.b.get("/me")).username, "ali");
  assert.equal((await trip("github", "octo@test.example", { meta: { full_name: "Octo", user_name: "Octo-Cat" } }).then((r) => r.b.get("/me"))).username, "octo-cat");
  assert.equal((await fetch(`${w.url}/api/auth/go/facebook`, { redirect: "manual" })).status, 404); assert.deepEqual((await fresh().get("/about")).ways, { google: true, github: true });
});
test("signing in to the desktop app with Google: through the browser, and the app gets its own sign-in", async () => {
  const secret = randomBytes(32).toString("hex"), c = createHash("sha256").update(secret).digest("hex"), { to, b } = await trip("google", "sara@test.example", { next: `/app?c=${c}` }); assert.equal(to, `/app?c=${c}`, "back at the question");
  const app = fresh(); await app.post("/app/enter", { pass: (await b.post("/app/pass", { challenge: c })).pass, secret }); assert.equal((await app.get("/me")).email, "sara@test.example"); assert.notEqual(app.cookie, b.cookie);
});
test("a code from Google counts only in the browser that asked, only with a confirmed address, and never leads to another site", async () => {
  const stolen = await trip("google", "ali@test.example", { steal: true }); assert.equal(stolen.to, "/login?problem=late"); assert.equal(stolen.b.cookie, "");
  const open = await trip("github", "unsure@test.example", { confirmed: false }); assert.equal(open.to, "/login?problem=email"); assert.equal(open.b.cookie, "");
  for (const next of ["https://evil.example", "//evil.example", "/\\evil.example"]) assert.equal((await trip("google", "ali@test.example", { next })).to, "/home");
  const no = await fetch(`${w.url}/api/auth/back?error=access_denied`, { redirect: "manual", headers: { cookie: "cp_trip=a.L2hvbWU" } }); assert.equal(no.headers.get("location"), "/login?problem=refused");
});
test("someone from before Supabase signs in as always, and a proven address takes the account over", async () => {
  // Made while this server kept accounts itself.
  await w.halt(); await w.boot({ SUPABASE_URL: "" }); const old = fresh(); await old.post("/signup", { name: "Olga", email: "olga@test.example", password: PASSWORD }); const id = (await old.get("/me")).id; await w.halt(); await w.boot();
  await fresh().post("/login", { email: "olga@test.example", password: PASSWORD }); assert.equal((await old.get("/me")).id, id);
  await until("the buttons", async () => (await fresh().get("/about")).ways.google);
  const { b } = await trip("google", "olga@test.example"); assert.equal((await b.get("/me")).id, id, "the same account, with everything in it");
  await assert.rejects(old.get("/me"), /Sign in/, "who was in before the address was proven is out"); await assert.rejects(fresh().post("/login", { email: "olga@test.example", password: PASSWORD }), /signs in with Google/);
});
/** What the server answers, with the ways it offers. */
const said = async (path: string, body: object) => { const r = await fetch(`${w.url}/api${path}`, { method: "POST", headers: { "x-counterpart": "1", "content-type": "application/json", origin: w.url }, body: JSON.stringify(body) }); return { code: r.status, ...(await r.json() as { error?: string; ways?: string[] }) }; };
const users = (like: string) => count(`SELECT count(*) FROM users WHERE email LIKE '${like}'`);
test("one email, one account: Google first, then the password form, then a password for the same account", async () => {
  const email = "gina@test.example", { b } = await trip("google", email), id = (await b.get("/me")).id; assert.deepEqual((await b.get("/me")).ways, ["google"]);
  const wrong = await said("/login", { email, password: PASSWORD }); assert.equal(wrong.code, 403); assert.deepEqual(wrong.ways, ["google"]); assert.match(wrong.error!, /signs in with Google/);
  const again = await said("/signup", { name: "Gina", email, password: PASSWORD }); assert.equal(again.code, 409); assert.deepEqual(again.ways, ["google"]);
  // The link sets a password for the account that is there, and Google goes on opening it.
  const l0 = s.letters.length, m0 = s.mails.length; await fresh().post("/auth/forgot", { email }); const l = await until("the link", () => s.letters.slice(l0).find((x) => x.to === email && x.type === "recovery")), c = fresh(); await c.post("/auth/confirm", { type: "recovery", hash: l.hash, password: NEW });
  assert.equal((await c.get("/me")).id, id); assert.deepEqual((await c.get("/me")).ways.sort(), ["google", "password"]); assert.equal((await until("the news about it", () => s.mails[m0])).subject, "Your password was changed");
  const p = fresh(); await p.post("/login", { email, password: NEW }); assert.equal((await p.get("/me")).id, id); assert.equal((await (await trip("google", email)).b.get("/me")).id, id); assert.equal(users("gina%"), "1");
  const now = await said("/login", { email, password: "not the password" }); assert.equal(now.ways, undefined); assert.match(now.error!, /do not match/);
});
test("one email, one account: a password first, then Google and GitHub, and the owner is told", async () => {
  const { b, email } = await join("Hugo"), id = (await b.get("/me")).id, m0 = s.mails.length; assert.deepEqual((await b.get("/me")).ways, ["password"]);
  for (const way of ["google", "github", "google"]) assert.equal((await (await trip(way, email)).b.get("/me")).id, id);
  await fresh().post("/login", { email, password: PASSWORD }); assert.equal((await b.get("/me")).id, id, "nobody was signed out"); assert.equal(users("hugo%"), "1");
  await until("the news", () => s.mails.length >= m0 + 2); assert.deepEqual(s.mails.slice(m0).map((m) => m.subject).sort(), ["You can now sign in with GitHub", "You can now sign in with Google"]);
});
test("one Gmail inbox is one account, however its dots are written", async () => {
  const { b } = await trip("google", `ivy.lee@${GMAIL}`), id = (await b.get("/me")).id;
  for (const email of [`ivylee@${GMAIL}`, "I.v.y.Lee@googlemail.com"]) { assert.deepEqual((await said("/signup", { name: "Ivy", email, password: PASSWORD })).ways, ["google"]); assert.deepEqual((await said("/login", { email, password: PASSWORD })).ways, ["google"]); }
  assert.equal((await (await trip("github", `ivylee@${GMAIL}`)).b.get("/me")).id, id); assert.equal((await (await trip("github", `ivylee@${GMAIL}`)).b.get("/me")).id, id); assert.equal((await b.get("/me")).id, id);
  await fresh().post("/auth/forgot", { email: `ivylee@${GMAIL}` }); const l = await mail(`ivy.lee@${GMAIL}`, "recovery"); await fresh().post("/auth/confirm", { type: "recovery", hash: l.hash, password: NEW });
  const p = fresh(); await p.post("/login", { email: `IvyLee@${GMAIL}`, password: NEW }); assert.equal((await p.get("/me")).id, id); assert.equal(users("i%lee@%"), "1");
});
test("signing in with Google in two tabs at once makes one account", async () => {
  const both = await Promise.all([1, 2, 3].map(() => trip("google", "twin@test.example"))), ids = await Promise.all(both.map((x) => x.b.get("/me").then((m: any) => m.id))); assert.equal(new Set(ids).size, 1); assert.equal(users("twin%"), "1");
});
test("an unfinished sign-up by somebody else gives them nothing once the owner comes with Google", async () => {
  const email = "jane@test.example"; await fresh().post("/signup", { name: "Thief", email, password: PASSWORD }); await mail(email, "email");
  const { b } = await trip("google", email); assert.deepEqual((await b.get("/me")).ways, ["google"]); assert.deepEqual((await said("/login", { email, password: PASSWORD })).ways, ["google"]);
});
test("an address that Supabase knows but we do not still gets an email", async () => {
  s.people.push({ id: crypto.randomUUID(), email: "kurt@test.example", confirmed: true, meta: {}, by: ["google"] }); await fresh().post("/signup", { name: "Kurt", email: "kurt@test.example", password: PASSWORD });
  const l = await mail("kurt@test.example", "recovery"), b = fresh(); await b.post("/auth/confirm", { type: "recovery", hash: l.hash, password: NEW }); assert.equal((await b.get("/me")).email, "kurt@test.example");
});
test("someone signed in connects a GitHub account that has another address, and nobody else's", async () => {
  const { b, email } = await join("Lena"), id = (await b.get("/me")).id;
  const add = async (who: Browser, address: string, back = who) => { const out = await fetch(`${w.url}/api/auth/go/github?connect=1`, { redirect: "manual", headers: { cookie: who.cookie } }), trip = out.headers.get("set-cookie")?.split(";")[0]; if (!trip) return out.headers.get("location"); return (await fetch(s.agree(out.headers.get("location")!, address), { redirect: "manual", headers: { cookie: `${trip}; ${back.cookie}` } })).headers.get("location"); };
  assert.equal(await add(b, "lena-codes@other.example"), "/account?connected=1"); assert.deepEqual((await b.get("/me")).ways.sort(), ["github", "password"]);
  const g = await trip("github", "lena-codes@other.example"); assert.equal((await g.b.get("/me")).id, id); assert.equal((await g.b.get("/me")).email, email); assert.equal(users("lena%"), "1");
  await trip("github", "mona@test.example"); assert.equal(await add(b, "mona@test.example"), "/account?problem=taken"); assert.equal(await add(b, "hugo@test.example"), "/account?problem=taken");
  assert.equal(await add(fresh(), "x@other.example"), "/login"); const hugo = fresh(); await hugo.post("/login", { email: "hugo@test.example", password: PASSWORD }); assert.equal(await add(b, "new@other.example", hugo), "/account?problem=failed", "only for the person who pressed the button");
});
test("a forgotten password: the same answer for everyone, one link, and everything else is signed out", async () => {
  await w.halt(); await w.boot({ SUPABASE_URL: "" }); const old = fresh(); await old.post("/signup", { name: "Petra", email: "petra@test.example", password: PASSWORD }); await w.halt(); await w.boot();
  for (const email of ["ali@test.example", "petra@test.example"]) {
    const ali = fresh(); await ali.post("/login", { email, password: PASSWORD }); const l0 = s.letters.length; assert.deepEqual(await fresh().post("/auth/forgot", { email }), { ok: true });
    const l = await until("the link", () => s.letters.slice(l0).find((x) => x.type === "recovery")), b = fresh(); await assert.rejects(b.post("/auth/confirm", { type: "recovery", hash: l.hash, password: "short" }), /10 to 72/);
    await b.post("/auth/confirm", { type: "recovery", hash: l.hash, password: NEW }); assert.equal((await b.get("/me")).email, email); await assert.rejects(ali.get("/me"), /Sign in/);
    await assert.rejects(fresh().post("/login", { email, password: PASSWORD }), /do not match/); await fresh().post("/login", { email, password: NEW });
  }
  const n = s.letters.length; assert.deepEqual(await fresh().post("/auth/forgot", { email: "nobody@test.example" }), { ok: true }); await new Promise((r) => setTimeout(r, 300)); assert.equal(s.letters.length, n);
});
test("changing the password, and the control room's question for it", async () => {
  const ali = fresh(); await ali.post("/login", { email: "ali@test.example", password: NEW }); await assert.rejects(ali.raw("PATCH", "/me", { password: "wrong", newPassword: PASSWORD }), /not right/); await ali.raw("PATCH", "/me", { password: NEW, newPassword: PASSWORD });
  const sara = JSON.parse(JSON.stringify(await ali.get("/admin/people"))), who = (sara.people ?? sara).find((p: any) => p.email === "sara@test.example");
  await assert.rejects(ali.post(`/admin/people/${who.id}/reset`, { password: NEW }), /not your password/); const { url } = await ali.post(`/admin/people/${who.id}/reset`, { password: PASSWORD });
  await fresh().post("/reset", { code: url.split("/").at(-1), password: NEW }); const b = fresh(); await b.post("/login", { email: "sara@test.example", password: NEW }); assert.equal((await b.get("/me")).name, "Sara Khan");
  await ali.post(`/admin/people/${who.id}/pause`); await assert.rejects(fresh().post("/login", { email: "sara@test.example", password: NEW }), /paused/); assert.equal((await trip("google", "sara@test.example")).to, "/login?problem=paused"); await ali.post(`/admin/people/${who.id}/resume`);
});
test("closed for new accounts: only an invitation opens it, whichever way they sign in", async () => {
  const ali = fresh(); await ali.post("/login", { email: "ali@test.example", password: PASSWORD }); const org = (await ali.post("/orgs", { name: "Shop team" })).slug, code = async (more = {}) => (await ali.post(`/orgs/${org}/invites`, { uses: 5, ...more })).url.split("/").at(-1);
  w.db.sql("UPDATE server_settings SET open_signup = false"); await w.halt(); await w.boot({ OPEN_SIGNUP: "0" }); await until("the buttons", async () => (await fresh().get("/about")).ways.google);
  await assert.rejects(fresh().post("/signup", { name: "Eve", email: "eve@test.example", password: PASSWORD }), /need an invite/); assert.equal((await trip("google", "eve@test.example")).to, "/login?problem=closed"); assert.equal((await trip("google", "eve@test.example", { next: "/invite/wrong" })).to, "/login?problem=closed");
  const c = await code(); assert.equal((await trip("google", "eve@test.example", { next: `/invite/${c}` })).to, `/invite/${c}`); const omar = await join("Omar", { invite: c, next: `/invite/${c}` }); assert.equal(omar.next, `/invite/${c}`);
  const only = await code({ email: "zoya@test.example" }); assert.equal((await trip("github", "mallory@test.example", { next: `/invite/${only}` })).to, "/login?problem=closed");
  // An invitation by email, only when asked for, and a name cannot carry a link into it.
  const m0 = s.mails.length; await ali.raw("PATCH", "/me", { name: "Win at evil.example" }); const sent = await ali.post(`/orgs/${org}/invites`, { email: "zoya@test.example", send: true }); assert.equal(sent.mailed, true);
  const m = await until("the invitation", () => s.mails[m0]); assert.deepEqual(m.to, ["zoya@test.example"]); assert.equal(m.subject, "Someone invites you to Shop team"); assert.ok(m.html.includes(sent.url) && m.text.includes(sent.url)); assert.doesNotMatch(m.html, /evil/);
  w.db.sql("UPDATE server_settings SET open_signup = NULL");
});
test("without Confirm email, or when Supabase is away, nobody gets in by mistake", async () => {
  await w.halt(); await w.boot(); s.say.auto = true; await assert.rejects(fresh().post("/signup", { name: "Kim", email: "kim@test.example", password: PASSWORD }), /finish its settings/); s.say.auto = false; assert.equal(count("SELECT count(*) FROM users WHERE email = 'kim@test.example'"), "0");
  s.say.down = true; await assert.rejects(fresh().post("/login", { email: "ali@test.example", password: PASSWORD }), /does not work at the moment/); s.say.down = false; await fresh().post("/login", { email: "ali@test.example", password: PASSWORD });
});
test("the secret key goes only where it must, and never to a browser", async () => {
  const secret = s.seen.filter((x) => x.key === "secret-key"); assert.ok(secret.every((x) => x.ip || x.path.startsWith("/auth/v1/admin/") || x.path.startsWith("/rest/"))); assert.ok(!s.seen.some((x) => x.bearer.includes("secret-key")));
  assert.doesNotMatch(JSON.stringify(await fresh().get("/about")) + w.log(), /secret-key|mail-key/);
});
test("an invitation from the app on a computer leads through the website, never to 127.0.0.1", async () => {
  const cert = "ab".repeat(32), ali = fresh(); await w.halt(); await w.boot({ DESKTOP: "1", SUPABASE_URL: "" }); await ali.post("/signup", { name: "Dana", email: "dana@test.example", password: PASSWORD }); const org = (await ali.get("/me")).username;
  await assert.rejects(ali.post(`/orgs/${org}/invites`, {}), /only on this computer/); assert.deepEqual((({ desktop, sharing }) => [desktop, sharing])(await ali.get("/about")), [true, false]);
  await w.halt(); await w.boot({ DESKTOP: "1", SUPABASE_URL: "", SHARE_URL: "https://192.168.1.5:4758", SHARE_CERT: cert }); const { url } = await ali.post(`/orgs/${org}/invites`, {});
  assert.match(url, new RegExp(`^https://counter-part\\.org/join/#to=https://192\\.168\\.1\\.5:4758&at=/invite/[\\w-]+&cert=${cert}$`)); assert.equal((await ali.get(`/invites/${/invite\/([\w-]+)/.exec(url)![1]}`)).from, "Dana");
});
test("a removed account is gone at Supabase too, and if that fails nothing is changed", async () => {
  await w.halt(); await w.boot(); const { b, email } = await join("Vera"), id = (await b.get("/me")).id as string, remove = () => fetch(`${w.url}/api/admin/people/${id}/remove`, { method: "POST", headers: { "x-portal-key": "k".repeat(40), "x-portal-who": Buffer.from("Robin").toString("base64url"), "content-type": "application/json" }, body: JSON.stringify({ email }) }).then((r) => r.status);
  s.say.down = true; try { assert.equal(await remove(), 503); } finally { s.say.down = false; } assert.equal((await b.get("/me")).name, "Vera");
  assert.equal(await remove(), 200); assert.equal(s.people.some((p) => p.email === email), false); await assert.rejects(b.get("/me"));
  // The address is free again, for a new and empty account.
  const again = await join("Vera"); assert.notEqual((await again.b.get("/me")).id, id);
});

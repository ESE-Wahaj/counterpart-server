import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fakeSupabase } from "./fake-supabase.ts";
import { Browser, PASSWORD, until, world } from "./helpers.ts";

let s: Awaited<ReturnType<typeof fakeSupabase>>, w: Awaited<ReturnType<typeof world>>;
const NEW = "another long password";
before(async () => { s = await fakeSupabase(); w = await world(s.env); });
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
  await assert.rejects(old.get("/me"), /Sign in/, "who was in before the address was proven is out"); await assert.rejects(fresh().post("/login", { email: "olga@test.example", password: PASSWORD }), /do not match/);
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
  assert.equal(s.mails.length, 0); await ali.raw("PATCH", "/me", { name: "Win at evil.example" }); const sent = await ali.post(`/orgs/${org}/invites`, { email: "zoya@test.example", send: true }); assert.equal(sent.mailed, true);
  const m = await until("the invitation", () => s.mails[0]); assert.deepEqual(m.to, ["zoya@test.example"]); assert.equal(m.subject, "Someone invites you to Shop team"); assert.ok(m.html.includes(sent.url) && m.text.includes(sent.url)); assert.doesNotMatch(m.html, /evil/);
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

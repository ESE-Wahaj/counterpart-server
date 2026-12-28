import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { after, before, test } from "node:test";
import { Browser, pass, PASSWORD, world, write } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any;
const licences = () => w.db.sql("DELETE FROM licences"), page = async (cookie = "") => (await fetch(`${w.url}/`, { headers: { cookie } })).text();
const join = async (link: string, who: Browser) => who.post(`/invites/${link.split("/").at(-1)}`), link = async (more = {}) => (await ali.browser.post(`/orgs/${w.org}/invites`, { project: w.project, projectRole: "write", uses: 50, ...more })).url as string;
before(async () => { w = await world({ ...(process.env.LICENCE_SIGNING_KEY ? { LICENCE_SIGNING_KEY: process.env.LICENCE_SIGNING_KEY } : {}) }); assert.match(await page(), /<div id="root"><\/div>/, "a new server opens the app, to be set up"); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); write(ali.root, { "a.js": "1\n" }); await ali.ws.publish("One", pass); });
after(() => w.end());

test("a visitor sees the website first, a signed-in person their projects", async () => {
  /* a copy without the website shows the app at once */ assert.match(await page(), existsSync("app/dist/about/index.html") ? /How it works/ : /<div id="root"><\/div>/); assert.match(await page(ali.browser.cookie), /<div id="root"><\/div>/);
  const r = await fetch(`${w.url}/`); assert.equal(r.headers.get("vary")?.includes("cookie"), true); assert.equal(r.headers.get("cache-control"), "no-cache");
});
test("a username is the address of a person's own space, and one of a kind", async () => {
  const b = new Browser({ server: w.url }), body = { name: "Mina K", email: "mina@test.example", password: PASSWORD };
  for (const [username, why] of [["ali", /taken/], ["control", /kept for the app/], ["a--b", /small letters/], ["x", /2 to 40/], ["../x", /small letters/]] as const) await assert.rejects(b.post("/signup", { ...body, username }), why);
  await b.post("/signup", { ...body, username: "mina" }); const me = await b.get("/me");
  assert.equal(me.username, "mina"); assert.deepEqual(me.orgs.map((o: any) => [o.slug, o.name, o.own]), [["mina", "Mina K", true]]);
});
test("a profile is private until its owner opens it, and never names a project", async () => {
  const at = (await ali.browser.get("/me")).username; await ali.browser.post(`/orgs/${at}/projects`, { name: "Hidden plan" });
  await assert.rejects(sara.browser.get(`/profiles/${at}`), /Nobody shows/); await assert.rejects(new Browser({ server: w.url }).get(`/profiles/${at}`), /Sign in/);
  await assert.rejects(sara.browser.raw("PUT", `/orgs/${at}`, { about: "x" }), /not in it/); await assert.rejects(ali.browser.raw("PUT", `/orgs/${at}`, { link: "javascript:alert(1)" }), /https/);
  await ali.browser.raw("PUT", `/orgs/${at}`, { about: "I build the API", link: "https://example.com", open: true });
  const p = await sara.browser.get(`/profiles/${at}`); assert.equal(p.about, "I build the API"); assert.equal(p.members, null); assert.doesNotMatch(JSON.stringify(p), /Hidden|@/);
});
test("after a rename the old name still leads here, and nobody else can take it", async () => {
  await assert.rejects(sara.browser.raw("PUT", `/orgs/${w.org}`, { slug: "mine-now" }), /owner or admin/); await assert.rejects(ali.browser.raw("PUT", `/orgs/${w.org}`, { slug: "login" }), /kept/);
  const old = w.org; await ali.browser.raw("PUT", `/orgs/${old}`, { slug: "corner-shop" });
  assert.equal((await ali.browser.get(`/orgs/${old}`)).slug, "corner-shop"); const { token } = await ali.browser.post("tokens", { name: "Bot", scopes: ["code:read", "requests"] });
  const mcp = await fetch(`${w.url}/mcp/${old}/shop`, { method: "POST", headers: { authorization: `Bearer ${token}`, "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }) }); assert.equal(mcp.status, 200, "a connected agent notices nothing");
  await assert.rejects(new Browser({ server: w.url }).post("/signup", { name: "Eve", email: "eve@test.example", password: PASSWORD, username: old }), /taken/); assert.notEqual((await sara.browser.post("/orgs", { name: "Shop team" })).slug, old);
  await ali.browser.raw("PUT", `/orgs/corner-shop`, { slug: old }); assert.equal((await ali.browser.get(`/orgs/${old}`)).slug, old);
});
test("four people are free, the fifth needs a licence, and two cannot take one place", async () => {
  licences(); const to = await link(), more = await Promise.all(["Omar", "Zoya", "Lena", "Dan"].map((n) => w.signup(n)));
  await join(to, more[0]!); await join(to, more[1]!); await assert.rejects(join(to, more[2]!), /4 places and all of them are taken/); const l = await ali.browser.get(`/orgs/${w.org}/licence`); assert.deepEqual([l.free, l.seats, l.taken], [4, 4, 4]);
  await assert.rejects(ali.browser.raw("PUT", `/orgs/${w.org}/licence`, { key: "CPL1.e30.AAAA" }), /not made by|changed/); await assert.rejects(sara.browser.raw("PUT", `/orgs/${w.org}/licence`, { key: "x" }), /owner/);
  w.db.sql(`INSERT INTO licences (id, org_id, holder, seats, issued, key) SELECT 'five', id, name, 5, 1, 'k' FROM orgs WHERE slug = '${w.org}'`);
  const got = await Promise.allSettled(more.slice(2).map((b) => join(to, b))); assert.equal(got.filter((r) => r.status === "fulfilled").length, 1); assert.equal((await ali.browser.get(`/orgs/${w.org}/licence`)).taken, 5);
  assert.equal((await sara.browser.get(`/orgs/${w.org}/licence`)).licences[0].key, null, "only an owner sees the key");
});
test("when a licence ends nobody is locked out, only new people wait", async () => {
  const day = 86_400_000, to = await link(), eve = await w.signup("Eva"); w.db.sql(`UPDATE licences SET seats = 6, expires = ${Date.now() - 5 * day}`); await join(to, eve);
  w.db.sql(`UPDATE licences SET expires = ${Date.now() - 31 * day}`); await assert.rejects(join(to, await w.signup("Finn")), /places/);
  eve.project = w.project; assert.ok((await eve.get("brief")).members.length >= 4); write(sara.root, { "b.js": "2\n" }); await sara.ws.publish("Still works", pass); await join(to, eve);
});
test("whoever runs the server sees teams and places, but enters only when an owner opens the door", async () => {
  await assert.rejects(sara.browser.get("/admin/teams"), /admin of this server/); const bo = await w.signup("Bo"), team = (await bo.post("/orgs", { name: "Secret works" })).slug, p = await bo.post(`/orgs/${team}/projects`, { name: "Rocket" }); bo.project = p.id;
  const row = (await ali.browser.get("/admin/teams?q=secret")).at(0); assert.deepEqual([row.slug, row.taken, row.seats, row.projects, row.people[0].name], [team, 1, 4, 1, "Bo"]); assert.doesNotMatch(JSON.stringify(row), /Rocket/);
  const enter = () => ali.browser.post(`/admin/projects/${p.id}/enter`, { password: PASSWORD }); await assert.rejects(enter(), /has not let you in/);
  await bo.raw("PUT", `/orgs/${team}`, { support: true }); await enter(); const boss = new Browser({ server: w.url }); boss.cookie = ali.browser.cookie; boss.project = p.id; assert.equal((await boss.get("notes")).length, 0);
  assert.equal((await bo.get(`/orgs/${team}/licence`)).taken, 1, "a visit takes no place"); await boss.post("tokens", { name: "Later", scopes: ["code:read"] });
  await bo.raw("PUT", `/orgs/${team}`, { support: false }); await assert.rejects(boss.get("notes"), /No such|not/i); assert.equal(w.db.sql(`SELECT count(*) FROM tokens WHERE project_id = '${p.id}' AND name = 'Later'`).trim(), "0"); await assert.rejects(enter(), /has not let you in/);
});
test("a licence is asked for, paid, given, and a key for another server is a real one", { skip: process.env.LICENCE_SIGNING_KEY ? false : "needs the private signing key" }, async () => {
  const bo = await w.signup("Bea"), team = (await bo.post("/orgs", { name: "Buyers" })).slug; await bo.post(`/orgs/${team}/licence`, { seats: 10 }); await assert.rejects(bo.post(`/orgs/${team}/licence`, { seats: 10 }), /already an open order/);
  await assert.rejects(bo.get("/admin/licences"), /admin of this server/); const o = (await ali.browser.get("/admin/licences")).orders.find((x: any) => x.slug === team); await ali.browser.post("/admin/licences", { order: o.id, seats: 10, price: 25 });
  assert.equal((await bo.get(`/orgs/${team}/licence`)).seats, 10); await assert.rejects(ali.browser.post("/admin/licences", { order: o.id, seats: 10, price: 25 }), /already answered/); assert.equal((await ali.browser.get("/admin/licences")).sums.month, 25);
  const { key } = await ali.browser.post("/admin/licences", { holder: "Far away", seats: 7, price: 25 }), far = (await bo.post("/orgs", { name: "Far" })).slug, two = (await bo.post("/orgs", { name: "Two" })).slug;
  assert.equal((await (await bo.raw("PUT", `/orgs/${far}/licence`, { key: `${key.slice(0, 40)}\n${key.slice(40)}` })).json()).seats, 7); await assert.rejects(bo.raw("PUT", `/orgs/${two}/licence`, { key }), /already used/);
  await assert.rejects(bo.raw("PUT", `/orgs/${two}/licence`, { key: key.slice(0, -4) + "AAAA" }), /changed/);
});

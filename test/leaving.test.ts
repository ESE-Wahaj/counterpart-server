// A person takes their data with them, or goes. What belongs to others has to survive that.
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { after, before, test } from "node:test";
import { browser } from "./guide/browser.mjs";
import { Browser, PASSWORD, world } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any;
before(async () => { w = await world({ SERVER_KEY: "k".repeat(40) }); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); });
after(async () => { await w?.end(); });
const count = (sql: string) => Number(w.db.sql(`SELECT count(*) FROM ${sql}`));
const SURE = (who: string) => ({ email: `${who}@test.example`, password: PASSWORD });

test("the file has what the person wrote, and nothing of anybody else, and no keys", async () => {
  await sara.browser.raw("POST", "notes", { kind: "note", title: "Sara's own words", body: "About the phone" }); await ali.browser.raw("POST", "notes", { kind: "note", title: "Ali's private thought", body: "Nothing for her file" });
  const res = await sara.browser.raw("GET", "/me/data"); assert.match(res.headers.get("content-disposition")!, /counterpart-my-data\.json/); assert.equal(res.headers.get("cache-control"), "no-store"); const text = await res.text(), d = JSON.parse(text);
  assert.equal(d.account.email, "sara@test.example"); assert.ok(d.notes.some((n: any) => n.title === "Sara's own words")); assert.ok(d.teams.length >= 2); assert.ok(d.browsers.length >= 1); assert.ok(!text.includes("Ali's private thought") && !text.includes("ali@test.example"));
  for (const secret of [w.db.sql(`SELECT pass FROM users WHERE id = '${sara.id}'`), ...w.db.sql(`SELECT hash FROM sessions WHERE user_id = '${sara.id}' UNION ALL SELECT hash FROM tokens WHERE user_id = '${sara.id}'`).split("\n")].map((s: string) => s.trim()).filter(Boolean)) assert.ok(!text.includes(secret), "no password, no key");
  const program = await fetch(`${w.url}/api/me/data`, { headers: { authorization: `Bearer ${sara.account}` } }); assert.equal(program.status, 403, "a program never gets it");
});
test("whoever runs the server, or is a team's only owner, has to hand over first", async () => {
  assert.equal((await ali.browser.get("/me/leave")).runs, true); await assert.rejects(ali.browser.post("/me/leave", SURE("ali")), /You run this server/); assert.equal((await ali.browser.get("/me")).name, "Ali");
  const org = (await sara.browser.post("/orgs", { name: "Sara's shop" })).slug ?? w.db.sql("SELECT slug FROM orgs WHERE name = 'Sara''s shop'").trim(), id = w.db.sql(`SELECT id FROM orgs WHERE slug = '${org}'`).trim(); w.db.sql(`INSERT INTO org_members (org_id, user_id, role) VALUES ('${id}', '${ali.id}', 'member')`);
  assert.deepEqual((await sara.browser.get("/me/leave")).alone, ["Sara's shop"]); await assert.rejects(sara.browser.post("/me/leave", SURE("sara")), /You are the only owner of the team "Sara's shop"/); assert.equal(count(`org_members WHERE user_id = '${sara.id}'`) >= 2, true, "a refusal changes nothing"); assert.equal((await sara.browser.get("/me")).name, "Sara");
  w.db.sql(`UPDATE org_members SET role = 'owner' WHERE org_id = '${id}' AND user_id = '${ali.id}'`);
});
test("it needs the address, the password, and the phone if there is one", async () => {
  await assert.rejects(sara.browser.post("/me/leave", { ...SURE("sara"), email: "ali@test.example" }), /Type your email/); await assert.rejects(sara.browser.post("/me/leave", { email: "sara@test.example", password: "wrong" }), /not your password/);
  w.db.sql(`INSERT INTO second_steps (user_id, sealed, since, spare) VALUES ('${sara.id}', 'x', 1, ARRAY[encode(sha256('abcdefghjk'), 'hex')])`); assert.equal((await sara.browser.get("/me/leave")).code, true); await assert.rejects(sara.browser.post("/me/leave", { ...SURE("sara"), code: "no-such-code" }), /not right/);
  const program = await fetch(`${w.url}/api/me/leave`, { method: "POST", headers: { authorization: `Bearer ${sara.account}`, "content-type": "application/json" }, body: JSON.stringify(SURE("sara")) }); assert.equal(program.status, 403); assert.equal(count(`users WHERE id = '${sara.id}' AND paused IS NULL`), 1);
});
test("after it nothing says who it was, the team keeps the work, and the address is free again", async () => {
  const before = count(`notes WHERE author = '${sara.id}'`), p = await sara.browser.get("/me/leave"); assert.ok(p.stays.includes("Sara's shop") && p.stays.length >= 2); w.db.sql(`INSERT INTO push_devices (endpoint, user_id, name) VALUES ('https://push.example/x', '${sara.id}', 'phone')`);
  await sara.browser.post("/me/leave", { ...SURE("sara"), code: "abcde-fghjk" }); await assert.rejects(sara.browser.get("/me"), /Sign in/);
  const u = w.db.sql(`SELECT name || '|' || email || '|' || pass FROM users WHERE id = '${sara.id}'`).trim(); assert.equal(u, `Someone who left|removed-${sara.id}@removed.invalid|`); assert.equal(count(`notes WHERE author = '${sara.id}'`), before);
  for (const t of ["sessions", "tokens", "org_members", "project_members", "push_devices", "second_steps", "chats", "news"]) assert.equal(count(`${t} WHERE user_id = '${sara.id}'`), 0, t); assert.equal(count(`orgs WHERE person = '${sara.id}'`), 0);
  await assert.rejects(new Browser({ server: w.url }).post("/login", SURE("sara")), /do not match/); assert.match(w.db.sql("SELECT string_agg(action, ',') FROM admin_log"), /person\.left/);
  const again = new Browser({ server: w.url }); await again.post("/signup", { name: "Sara", ...SURE("sara") }).catch((e: Error) => assert.match(e.message, /invite/, "only the closed door, not the address"));
});
test("without a password or a phone, only a fresh sign-in counts", async () => {
  const ben = await w.person("Ben", "design"); w.db.sql(`UPDATE users SET pass = '' WHERE id = '${ben.id}'`); w.db.sql(`UPDATE sessions SET created = created - 3600000 WHERE user_id = '${ben.id}'`);
  assert.equal((await ben.browser.get("/me/leave")).password, false); await assert.rejects(ben.browser.post("/me/leave", { email: "ben@test.example" }), /within 15 minutes/); w.db.sql(`UPDATE sessions SET created = now_ms() WHERE user_id = '${ben.id}'`); await ben.browser.post("/me/leave", { email: "BEN@test.example" }); assert.equal(count(`users WHERE id = '${ben.id}' AND paused IS NOT NULL`), 1);
});
test("in a real browser: see what goes, and go", async (c) => {
  const eve = await w.person("Eve", "app"), b = await browser({ w: 1280, h: 900 }), pics = process.env.PICTURES; c.after(() => b.end()); if (pics) mkdirSync(pics, { recursive: true });
  const js = (x: string): Promise<any> => b.js(x), wait = (n: number) => new Promise((r) => setTimeout(r, n)), look = async (n: string) => { if (pics) { await wait(500); await b.shot(`${pics}/${n}.png`); } };
  const until = async (what: string, x: string) => { for (let i = 0; i < 60; i++) { if (await js(x).catch(() => false)) return; await wait(150); } assert.fail(`${what}: ${await js("document.body.innerText.slice(0, 600)")}`); };
  const press = (t: string) => until(`the button ${t}`, `(()=>{const f=[...document.querySelectorAll("button")].filter(x=>x.offsetParent&&!x.disabled&&x.textContent.trim()===${JSON.stringify(t)}).at(-1);f?.scrollIntoView({block:"center"});f?.click();return !!f})()`);
  const type = (name: string, v: string) => until(`the field ${name}`, `(()=>{const x=[...document.querySelectorAll("dialog input[name=${name}]")].at(-1);if(!x)return false;Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(x,${JSON.stringify(v)});x.dispatchEvent(new Event("input",{bubbles:true}));return true})()`);
  const [k, v] = eve.browser.cookie.split(/=(.*)/s) as [string, string]; await b.cmd("Network.setCookie", { name: k, value: v, url: w.url });
  await b.go(`${w.url}/account`, 900); await press("Delete my account"); await until("what goes", `/Goes for good/.test(document.querySelector("dialog")?.innerText??"")`); await look("5-leave"); await type("email", "eve@test.example"); await type("password", PASSWORD);
  await js(`document.querySelector("dialog form").requestSubmit()`); await until("goodbye", `location.pathname==="/login"&&/Your account is gone/.test(document.body.innerText)`); await look("6-gone"); assert.equal(count(`users WHERE id = '${eve.id}' AND paused IS NOT NULL`), 1);
});

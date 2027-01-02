// Two-step sign-in: what a password alone still opens, and what it does not.
import assert from "node:assert/strict";
import { createHmac } from "node:crypto";
import { mkdirSync } from "node:fs";
import { after, before, test } from "node:test";
import { browser } from "./guide/browser.mjs";
import { Browser, PASSWORD, world } from "./helpers.ts";

let w: Awaited<ReturnType<typeof world>>, ali: any, sara: any, key = "", spare: string[] = [], used = 0;
before(async () => { w = await world({ SERVER_KEY: "k".repeat(40) }); ali = await w.person("Ali", "web"); sara = await w.person("Sara", "mobile"); });
after(async () => { await w?.end(); });
const from32 = (s: string) => Buffer.from([...s].map((c) => "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".indexOf(c).toString(2).padStart(5, "0")).join("").match(/.{8}/g)!.map((b) => parseInt(b, 2)));
const at = (step: number) => { const m = createHmac("sha1", from32(key)).update(Buffer.from(step.toString(16).padStart(16, "0"), "hex")).digest(), o = m[19]! & 15; return String((m.readUInt32BE(o) & 0x7fffffff) % 1e6).padStart(6, "0"); };
/** A code that was not used yet. The server takes the next step too, so the test need not wait 30 seconds; after that, it is told to forget. */
const code = () => { const s = Math.max(Math.floor(Date.now() / 30_000), used + 1); if (s > Math.floor(Date.now() / 30_000) + 1) { w.db.sql("UPDATE second_steps SET last = 0"); used = Math.floor(Date.now() / 30_000); return at(used); } used = s; return at(s); };
const fresh = () => new Browser({ server: w.url }), login = async (b = fresh()) => ({ b, r: await b.post("/login", { email: "sara@test.example", password: PASSWORD }) });

test("it is off at first, and only a person who knows the password can begin", async () => {
  assert.deepEqual(await sara.browser.get("/me/second"), { on: false, since: null, left: null, password: true, can: true });
  await assert.rejects(sara.browser.post("/me/second", { password: "something else" }), /not your password/);
  const program = await fetch(`${w.url}/api/me/second`, { headers: { authorization: `Bearer ${sara.account}` } }); assert.equal(program.status, 403, "a program never");
  const begun = await sara.browser.post("/me/second", { password: PASSWORD }); key = begun.key;
  assert.equal(from32(key).length, 20); assert.match(begun.url, /^otpauth:\/\/totp\/Counterpart%20.+:sara%40test\.example\?secret=[A-Z2-7]{32}&issuer=Counterpart%20/);
  assert.equal((await login()).r.second, undefined, "without a first code, nothing changed");
});
test("the first code turns it on, and gives ten spare codes once", async () => {
  await assert.rejects(sara.browser.post("/me/second/on", { code: "12345" }), /not right/);
  spare = (await sara.browser.post("/me/second/on", { code: code() })).codes; assert.equal(new Set(spare).size, 10);
  const now = await sara.browser.get("/me/second"); assert.equal(now.on, true); assert.equal(now.left, 10); assert.ok(!JSON.stringify(now).includes(spare[0]!));
  await assert.rejects(sara.browser.post("/me/second", { password: PASSWORD }), /already on/);
  const kept = w.db.sql("SELECT encode(sealed, 'hex') || array_to_string(spare, ' ') FROM second_steps"); assert.ok(!String(kept).includes(from32(key).toString("hex")) && !String(kept).includes(spare[0]!), "the database has neither the key nor the spare codes");
});
test("a password alone opens nothing now", async () => {
  const { b, r } = await login(); assert.equal(r.second, true); assert.match(b.cookie, /^counterpart-half=/);
  await assert.rejects(b.get("/me"), /Sign in/); await assert.rejects(b.post("/app/pass", { challenge: "a".repeat(64) }), /Sign in/);
  const half = b.cookie.split("=")[1]!, try2 = fresh(); try2.cookie = `counterpart=${half}`; await assert.rejects(try2.get("/me"), /Sign in/, "the half is no session");
  await b.post("/login/second", { code: code() }); assert.equal((await b.get("/me")).name, "Sara");
});
test("no code works twice, and five wrong ones end the try", async () => {
  const c = code(), a = (await login()).b, b = (await login()).b; await a.post("/login/second", { code: c }); await assert.rejects(b.post("/login/second", { code: c }), /not right/);
  for (let i = 0; i < 4; i++) { await assert.rejects(b.post("/login/second", { code: "no-such-code" }), /not right/); }
  await assert.rejects(b.post("/login/second", { code: code() }), /Sign in again/);
  await assert.rejects(fresh().post("/login/second", { code: code() }), /Sign in again/, "without the first step there is no second");
});
test("trying on and on is slowed down, also with a new first step each time", async () => {
  let slowed = false; for (let i = 0; i < 4 && !slowed; i++) { const b = (await login()).b; for (let k = 0; k < 5 && !slowed; k++) await b.post("/login/second", { code: "no-such-code" }).catch((e: Error) => { slowed = /Too many/.test(e.message); }); } assert.ok(slowed);
});
test("whoever runs the server can turn it off for somebody, with their own password, and the person can turn it on again", async () => {
  await assert.rejects(ali.browser.post(`/admin/people/${sara.id}/second`, {}), /not your password/); await assert.rejects(sara.browser.post(`/admin/people/${ali.id}/second`, { password: PASSWORD }));
  assert.equal((await ali.browser.get("/admin/people")).find((p: any) => p.id === sara.id).second, true);
  await ali.browser.post(`/admin/people/${sara.id}/second`, { password: PASSWORD }); assert.equal((await login()).r.second, undefined); await assert.rejects(ali.browser.post(`/admin/people/${sara.id}/second`, { password: PASSWORD }), /does not use/);
});
test("spare codes work once, in any spelling, new ones replace them, and a code turns it off", async () => {
  // Ben begins with a quiet counter, because Sara's is used up by the test before.
  const ben = await w.person("Ben", "design"), enter = async () => { const b = fresh(); await b.post("/login", { email: "ben@test.example", password: PASSWORD }); return b; };
  key = (await ben.browser.post("/me/second", { password: PASSWORD })).key; used = 0; const first = (await ben.browser.post("/me/second/on", { code: code() })).codes;
  const a = await enter(); await a.post("/login/second", { code: ` ${first[0].toUpperCase().replace("-", " ")} ` }); assert.equal((await a.get("/me")).name, "Ben"); assert.equal((await a.get("/me/second")).left, 9);
  await assert.rejects((await enter()).post("/login/second", { code: first[0] }), /not right/);
  const second = (await a.post("/me/second/codes", { code: first[1] })).codes; await assert.rejects((await enter()).post("/login/second", { code: first[2] }), /not right/);
  w.db.sql("UPDATE orgs SET two_steps = true WHERE person = (SELECT id FROM users WHERE name = 'Ben')"); await assert.rejects(a.post("/me/second/off", { code: second[1] }), /asks everyone for two-step/, "not while a team asks for it"); w.db.sql("UPDATE orgs SET two_steps = false");
  await a.post("/me/second/off", { code: second[0] }); assert.equal((await (await enter()).get("/me")).name, "Ben");
});
test("a new password by link still asks for the phone, and a paused account stays closed", async () => {
  const mia = await w.person("Mia", "docs"); key = (await mia.browser.post("/me/second", { password: PASSWORD })).key; used = 0; const codes = (await mia.browser.post("/me/second/on", { code: code() })).codes;
  const { url } = await ali.browser.post(`/admin/people/${mia.id}/reset`, { password: PASSWORD }), b = fresh(), r = await b.post("/reset", { code: url.split("/").pop(), password: "another long password" }); assert.equal(r.second, true); await assert.rejects(b.get("/me"), /Sign in/);
  await ali.browser.post(`/admin/people/${mia.id}/pause`, {}); await assert.rejects(b.post("/login/second", { code: codes[0] }), /paused/);
});
test("an admin who lost everything gets back in from the computer of the server", async () => {
  key = (await ali.browser.post("/me/second", { password: PASSWORD })).key; used = 0; await ali.browser.post("/me/second/on", { code: code() });
  assert.match(w.admin("second-step-off", "ALI@test.example"), /off for Ali/); const b = fresh(); await b.post("/login", { email: "ali@test.example", password: PASSWORD }); assert.equal((await b.get("/me")).name, "Ali");
});
test("in a real browser: turn it on, sign out, and come back with the phone", async (c) => {
  const eve = await w.person("Eve", "app"), b = await browser({ w: 1280, h: 900 }), pics = process.env.PICTURES; c.after(() => b.end()); if (pics) mkdirSync(pics, { recursive: true });
  const js = (x: string): Promise<any> => b.js(x), wait = (n: number) => new Promise((r) => setTimeout(r, n)), look = async (n: string) => { if (pics) await b.shot(`${pics}/${n}.png`); };
  const until = async (what: string, x: string) => { for (let i = 0; i < 60; i++) { if (await js(x).catch(() => false)) return; await wait(150); } assert.fail(`${what}: ${await js("document.body.innerText.slice(0, 600)")}`); };
  const press = async (t: string) => { await until(`the button ${t}`, `(()=>{const f=[...document.querySelectorAll("button")].find(x=>x.offsetParent&&!x.disabled&&x.textContent.trim()===${JSON.stringify(t)});f?.click();return !!f})()`); };
  const type = (name: string, v: string) => until(`the field ${name}`, `(()=>{const x=[...document.querySelectorAll("input[name=${name}]")].filter(x=>x.offsetParent).at(-1);if(!x)return false;Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(x,${JSON.stringify(v)});x.dispatchEvent(new Event("input",{bubbles:true}));return true})()`);
  const [k, v] = eve.browser.cookie.split(/=(.*)/s) as [string, string]; await b.cmd("Network.setCookie", { name: k, value: v, url: w.url });
  await b.go(`${w.url}/account`, 900); await press("Turn on"); await type("password", PASSWORD); await press("Go on"); await until("the picture", `document.querySelector(".qr svg path")?.getAttribute("d").length>2000`); await look("1-scan");
  key = await js(`document.querySelector(".dialog details code").textContent`); assert.match(key, /^[A-Z2-7]{32}$/); used = 0; await type("code", code()); await press("Turn it on"); await until("ten spare codes", `document.querySelectorAll(".spare-codes li").length===10`); await look("2-spare");
  const one = await js(`document.querySelector(".spare-codes code").textContent`); await press("I have them"); await until("the card", `/10 spare codes are left/.test(document.body.innerText)`); await look("3-on");
  await press("Sign out"); await until("the sign-in page", `location.pathname==="/login"&&!!document.querySelector("input[name=email]")`); await type("email", "eve@test.example"); await type("password", PASSWORD); await press("Sign in");
  await until("the second step", `location.pathname==="/login/second"&&/One more step/.test(document.body.innerText)`); await look("4-second"); await type("code", "000-wrong"); await press("Sign in"); await until("what went wrong", `/not right/.test(document.body.innerText)`);
  await type("code", one); await press("Sign in"); await until("the first page", `location.pathname==="/home"`);
});
